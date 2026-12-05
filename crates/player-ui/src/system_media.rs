#![allow(clippy::field_reassign_with_default)]
use super::PlayerWindow;
use player_render::Snapshot;
use player_ui::{
    Action, UiState,
    system_media_controls::{MediaCommand, action_for_command},
};
use playwire::{Capabilities, MediaControls, PlaybackState, PlayerConfig, Track};
use slint::ComponentHandle;
use std::{
    cell::RefCell,
    rc::Rc,
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

const ATTACH_RETRY_INTERVAL: Duration = Duration::from_secs(1);
#[cfg(target_os = "linux")]
const MPRIS_BUS_NAME: &str = "org.mpris.MediaPlayer2.Foxide";

#[cfg(target_os = "linux")]
fn mpris_name_has_owner(connection: &zbus::blocking::Connection) -> Result<bool, zbus::Error> {
    let proxy = zbus::blocking::Proxy::new(
        connection,
        "org.freedesktop.DBus",
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
    )?;
    proxy.call("NameHasOwner", &(MPRIS_BUS_NAME,))
}

pub(super) enum AttachOutcome {
    Attached(SystemMediaSession),
    RetryableNotReady,
    RetryableFailure(String),
    PermanentFailure(String),
}

enum AttachFailure {
    Retryable(String),
    Permanent(String),
}

fn classify_attach_error(error: playwire::Error) -> AttachFailure {
    match error {
        playwire::Error::Unavailable(message) | playwire::Error::Publish(message) => {
            AttachFailure::Retryable(message)
        }
        error => AttachFailure::Permanent(error.to_string()),
    }
}

pub(super) struct AttachRetry {
    next_attempt: Instant,
    finished: bool,
}

pub(super) struct SessionMonitor {
    lost_sessions: Receiver<()>,
    #[cfg(target_os = "linux")]
    stop_sender: mpsc::SyncSender<()>,
    #[cfg(all(test, target_os = "linux"))]
    observed_owner: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl SessionMonitor {
    #[cfg(target_os = "linux")]
    pub(super) fn start() -> Self {
        Self::start_with_interval(Duration::from_secs(1))
    }

    #[cfg(target_os = "linux")]
    fn start_with_interval(interval: Duration) -> Self {
        let (lost_sender, lost_sessions) = mpsc::sync_channel(1);
        let (stop_sender, stop_receiver) = mpsc::sync_channel(1);
        #[cfg(test)]
        let observed_owner = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        #[cfg(test)]
        let owner_state = observed_owner.clone();
        let worker = std::thread::Builder::new()
            .name("foxide-mpris-session-monitor".into())
            .spawn(move || {
                use zbus::blocking::Connection;

                let mut connection = Connection::session().ok();
                let mut was_registered = true;
                loop {
                    match stop_receiver.recv_timeout(interval) {
                        Ok(()) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                    }

                    if connection.is_none() {
                        connection = Connection::session().ok();
                    }
                    let owner = connection.as_ref().and_then(|connection| {
                        mpris_name_has_owner(connection).map_err(|_| ()).ok()
                    });
                    match owner {
                        Some(true) => {
                            was_registered = true;
                            #[cfg(test)]
                            owner_state.store(true, std::sync::atomic::Ordering::Release);
                        }
                        Some(false) => {
                            #[cfg(test)]
                            owner_state.store(false, std::sync::atomic::Ordering::Release);
                            if was_registered {
                                let _ = lost_sender.try_send(());
                                was_registered = false;
                            }
                        }
                        None => {
                            connection = None;
                            #[cfg(test)]
                            owner_state.store(false, std::sync::atomic::Ordering::Release);
                            if was_registered {
                                let _ = lost_sender.try_send(());
                                was_registered = false;
                            }
                        }
                    }
                }
            })
            .ok();
        drop(worker);
        Self {
            lost_sessions,
            stop_sender,
            #[cfg(test)]
            observed_owner,
        }
    }

    #[cfg(not(target_os = "linux"))]
    pub(super) fn start() -> Self {
        let (_sender, lost_sessions) = mpsc::channel();
        Self { lost_sessions }
    }

    pub(super) fn session_lost(&self) -> bool {
        self.lost_sessions.try_recv().is_ok()
    }

    #[cfg(all(test, target_os = "linux"))]
    fn observed_owner(&self) -> bool {
        self.observed_owner
            .load(std::sync::atomic::Ordering::Acquire)
    }
}

#[cfg(target_os = "linux")]
impl Drop for SessionMonitor {
    fn drop(&mut self) {
        let _ = self.stop_sender.try_send(());
    }
}

impl Default for AttachRetry {
    fn default() -> Self {
        Self {
            next_attempt: Instant::now(),
            finished: false,
        }
    }
}

impl AttachRetry {
    pub(super) fn due(&mut self, now: Instant) -> bool {
        if self.finished || now < self.next_attempt {
            return false;
        }
        self.next_attempt = now + ATTACH_RETRY_INTERVAL;
        true
    }

    pub(super) fn finish(&mut self) {
        self.finished = true;
    }

    pub(super) fn retry_now(&mut self, now: Instant) {
        self.finished = false;
        self.next_attempt = now;
    }

    pub(super) fn retry_after_session_error(
        &mut self,
        error: playwire::Error,
        now: Instant,
    ) -> bool {
        if matches!(
            error,
            playwire::Error::Unavailable(_) | playwire::Error::Publish(_)
        ) {
            self.finished = false;
            self.next_attempt = now + ATTACH_RETRY_INTERVAL;
            true
        } else {
            self.finish();
            false
        }
    }

    pub(super) fn observe(&mut self, outcome: &AttachOutcome) {
        match outcome {
            AttachOutcome::Attached(_) | AttachOutcome::PermanentFailure(_) => self.finish(),
            AttachOutcome::RetryableNotReady | AttachOutcome::RetryableFailure(_) => {}
        }
    }
}

pub(super) fn recover_session_after_publish_error<T>(
    session: &mut Option<T>,
    retry: &mut AttachRetry,
    error: playwire::Error,
    now: Instant,
) -> (bool, String) {
    *session = None;
    let detail = match &error {
        playwire::Error::Unavailable(detail) => detail.clone(),
        error => error.to_string(),
    };
    let message = format!("System media controls unavailable: {detail}");
    let retryable = retry.retry_after_session_error(error, now);
    (retryable, message)
}

fn drain_commands(receiver: &Receiver<MediaCommand>, mut apply: impl FnMut(Action)) {
    while let Ok(command) = receiver.try_recv() {
        if let Some(action) = action_for_command(command) {
            apply(action);
        }
    }
}

pub(super) struct SystemMediaSession {
    controls: MediaControls,
    identity: TrackIdentity,
    _command_timer: slint::Timer,
}

#[derive(Default)]
struct TrackIdentity {
    active: bool,
    source_path: String,
    sequence: u64,
}

impl TrackIdentity {
    fn id_for(&mut self, snapshot: &Snapshot, state: &UiState) -> String {
        let active = snapshot.loaded && state.loaded && snapshot.error.is_empty();
        if !active {
            self.active = false;
            return String::new();
        }
        if !self.active || self.source_path != snapshot.path {
            self.sequence = self.sequence.wrapping_add(1).max(1);
            self.source_path.clone_from(&snapshot.path);
        }
        self.active = true;
        format!("foxide_track_{}", self.sequence)
    }
}

impl SystemMediaSession {
    pub(super) fn publish(
        &mut self,
        snapshot: &Snapshot,
        state: &UiState,
    ) -> Result<(), playwire::Error> {
        let track_id = self.identity.id_for(snapshot, state);
        self.controls
            .set_state(&playback_state(snapshot, state, &track_id))
    }
}

pub(super) fn attach(
    ui: &PlayerWindow,
    state: &Rc<RefCell<UiState>>,
    engine: &Option<Rc<player_render::Engine>>,
) -> Result<AttachOutcome, String> {
    let Some(config) = platform_config(ui)? else {
        return Ok(AttachOutcome::RetryableNotReady);
    };
    let (sender, receiver) = mpsc::channel();
    let controls = match MediaControls::new(config, move |event| {
        let Some(command) = command_for_event(event) else {
            return;
        };
        let _ = sender.send(command);
    }) {
        Ok(controls) => controls,
        Err(error) => {
            return Ok(match classify_attach_error(error) {
                AttachFailure::Retryable(message) => AttachOutcome::RetryableFailure(message),
                AttachFailure::Permanent(message) => AttachOutcome::PermanentFailure(message),
            });
        }
    };
    let weak = ui.as_weak();
    let state = state.clone();
    let engine = engine.clone();
    let command_timer = slint::Timer::default();
    command_timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(50),
        move || {
            drain_commands(&receiver, |action| {
                if let Some(ui) = weak.upgrade() {
                    super::dispatch(&ui, &state, &engine, action);
                }
            });
        },
    );
    Ok(AttachOutcome::Attached(SystemMediaSession {
        controls,
        identity: TrackIdentity::default(),
        _command_timer: command_timer,
    }))
}

fn command_for_event(event: playwire::Event) -> Option<MediaCommand> {
    match event {
        playwire::Event::Play => Some(MediaCommand::Play),
        playwire::Event::Pause => Some(MediaCommand::Pause),
        playwire::Event::PlayPause => Some(MediaCommand::Toggle),
        playwire::Event::Stop => Some(MediaCommand::Stop),
        playwire::Event::Next => Some(MediaCommand::Next),
        playwire::Event::Previous => Some(MediaCommand::Previous),
        playwire::Event::SeekTo(position) => Some(MediaCommand::SeekTo(position.as_secs_f64())),
        playwire::Event::SeekBy(offset) => Some(MediaCommand::SeekBy(offset)),
        _ => None,
    }
}

fn playback_state(snapshot: &Snapshot, state: &UiState, track_id: &str) -> PlaybackState {
    let loaded = snapshot.loaded && state.loaded && snapshot.error.is_empty();
    let duration = loaded
        .then(|| seconds_to_duration(snapshot.duration))
        .flatten()
        .filter(|duration| !duration.is_zero());
    let position = if loaded {
        seconds_to_duration(snapshot.position)
            .unwrap_or_default()
            .min(duration.unwrap_or(Duration::MAX))
    } else {
        Duration::ZERO
    };
    let track = loaded.then(|| Track {
        id: track_id.to_owned(),
        title: if snapshot.title.is_empty() {
            "Unknown media".into()
        } else {
            snapshot.title.clone()
        },
        artists: if snapshot.artist.is_empty() {
            Vec::new()
        } else {
            vec![snapshot.artist.clone()]
        },
        album: snapshot.album.clone(),
        // Do not publish local paths or private media locations to the OS shell.
        artwork_url: String::new(),
        url: String::new(),
    });
    PlaybackState {
        track,
        playing: loaded && !snapshot.paused,
        position,
        duration,
        capabilities: Capabilities {
            can_go_next: loaded && state.selected + 1 < state.playlist.len(),
            can_go_previous: loaded && state.selected > 0,
            can_seek: loaded && duration.is_some(),
        },
        ..PlaybackState::default()
    }
}

fn seconds_to_duration(seconds: f64) -> Option<Duration> {
    (seconds.is_finite() && seconds >= 0.0)
        .then(|| Duration::try_from_secs_f64(seconds).ok())
        .flatten()
}

pub(super) fn platform_config(ui: &PlayerWindow) -> Result<Option<PlayerConfig>, String> {
    let config = PlayerConfig::new("Foxide");
    #[cfg(target_os = "windows")]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let slint_handle = ui.window().window_handle();
        let Ok(handle) = slint_handle.window_handle() else {
            return Ok(None);
        };
        let hwnd = match handle.as_raw() {
            RawWindowHandle::Win32(handle) => handle.hwnd.get() as u64,
            _ => return Ok(None),
        };
        Ok(Some(config.hwnd(hwnd)))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = ui;
        Ok(Some(config))
    }
}

#[cfg(test)]
mod tests {
    use super::{
        AttachOutcome, AttachRetry, MediaCommand, TrackIdentity, command_for_event, drain_commands,
        playback_state, recover_session_after_publish_error,
    };
    use player_render::Snapshot;
    use player_ui::{Action, UiState};
    use std::{
        path::PathBuf,
        time::{Duration, Instant},
    };

    #[test]
    fn unavailable_media_service_is_retryable_but_invalid_configuration_is_not() {
        assert!(matches!(
            super::classify_attach_error(playwire::Error::Unavailable(
                "session bus not ready".into()
            )),
            super::AttachFailure::Retryable(_)
        ));
        assert!(matches!(
            super::classify_attach_error(playwire::Error::Config("missing window handle".into())),
            super::AttachFailure::Permanent(_)
        ));
        assert!(matches!(
            super::classify_attach_error(playwire::Error::Unsupported),
            super::AttachFailure::Permanent(_)
        ));
    }

    #[test]
    fn retryable_window_not_ready_state_is_rate_limited() {
        let mut retry = AttachRetry::default();
        let start = Instant::now();

        assert!(retry.due(start));
        assert!(!retry.due(start + Duration::from_millis(50)));
        assert!(!retry.due(start + Duration::from_millis(999)));
        assert!(retry.due(start + Duration::from_secs(1)));
    }

    #[test]
    fn lost_mpris_owner_retries_immediately_after_a_successful_attach() {
        let mut retry = AttachRetry::default();
        let attached_at = Instant::now();
        retry.finish();
        assert!(!retry.due(attached_at + Duration::from_secs(10)));

        let lost_at = attached_at + Duration::from_secs(20);
        retry.retry_now(lost_at);

        assert!(retry.due(lost_at));
        assert!(!retry.due(lost_at + Duration::from_millis(50)));
    }

    #[test]
    fn attach_outcomes_keep_transient_failures_retryable_and_stop_permanent_failures() {
        let mut retry = AttachRetry::default();
        let start = Instant::now();
        assert!(retry.due(start));

        let transient = match super::classify_attach_error(playwire::Error::Unavailable(
            "session bus not ready".into(),
        )) {
            super::AttachFailure::Retryable(message) => AttachOutcome::RetryableFailure(message),
            super::AttachFailure::Permanent(message) => {
                panic!("temporary service failure was classified as permanent: {message}")
            }
        };
        retry.observe(&transient);
        assert!(retry.due(start + Duration::from_secs(1)));

        let permanent = match super::classify_attach_error(playwire::Error::Unsupported) {
            super::AttachFailure::Permanent(message) => AttachOutcome::PermanentFailure(message),
            super::AttachFailure::Retryable(message) => {
                panic!("unsupported platform was classified as retryable: {message}")
            }
        };
        retry.observe(&permanent);
        assert!(!retry.due(start + Duration::from_secs(60)));
    }

    #[test]
    fn an_unavailable_attached_session_is_dropped_and_retried_after_backoff() {
        let start = Instant::now();
        let mut retry = AttachRetry::default();
        retry.finish();

        assert!(retry.retry_after_session_error(
            playwire::Error::Unavailable("session bus disconnected".into()),
            start,
        ));
        assert!(!retry.due(start));
        assert!(!retry.due(start + Duration::from_millis(999)));
        assert!(retry.due(start + Duration::from_secs(1)));
    }

    #[test]
    fn transient_publish_failure_clears_the_stale_session_before_retrying() {
        let start = Instant::now();
        let mut session = Some("stale controls");
        let mut retry = AttachRetry::default();
        retry.finish();

        let (retryable, message) = recover_session_after_publish_error(
            &mut session,
            &mut retry,
            playwire::Error::Unavailable("session bus disconnected".into()),
            start,
        );

        assert!(retryable);
        assert_eq!(
            message,
            "System media controls unavailable: session bus disconnected"
        );
        assert!(session.is_none());
        assert!(!retry.due(start));
        assert!(retry.due(start + Duration::from_secs(1)));
    }

    #[test]
    fn permanent_attached_session_errors_do_not_restart_attachment_attempts() {
        let start = Instant::now();
        let mut retry = AttachRetry::default();
        retry.finish();

        assert!(!retry.retry_after_session_error(playwire::Error::Unsupported, start,));
        assert!(!retry.due(start + Duration::from_secs(60)));
    }

    #[test]
    fn transient_publish_errors_retry_after_the_session_backoff() {
        let start = Instant::now();
        let publish_error = playwire::Error::Publish("session bus disconnected".into());
        let mut retry = AttachRetry::default();
        retry.finish();

        let outcome = match super::classify_attach_error(publish_error) {
            super::AttachFailure::Retryable(message) => AttachOutcome::RetryableFailure(message),
            super::AttachFailure::Permanent(message) => AttachOutcome::PermanentFailure(message),
        };
        retry.observe(&outcome);

        assert!(retry.retry_after_session_error(
            playwire::Error::Publish("session bus disconnected".into()),
            start,
        ));
        assert!(!retry.due(start));
        assert!(retry.due(start + Duration::from_secs(1)));
    }

    #[test]
    fn idle_session_can_attach_and_success_disables_future_retries() {
        let mut retry = AttachRetry::default();
        let start = Instant::now();

        // Session readiness is independent of whether a media track has loaded.
        assert!(retry.due(start));
        retry.finish();
        assert!(!retry.due(start + Duration::from_secs(60)));
    }

    #[test]
    fn publishes_current_track_metadata_and_transport_capabilities() {
        let mut state = UiState::default();
        state.playlist = std::sync::Arc::new(vec![
            PathBuf::from("first.mp3"),
            PathBuf::from("current.mp3"),
            PathBuf::from("next.mp3"),
        ]);
        state.selected = 1;
        state.confirm_loaded(90.0);
        let snapshot = Snapshot {
            path: "C:/private/current.mp3".into(),
            title: "The Current Song".into(),
            artist: "Fox Artist".into(),
            album: "Fox Album".into(),
            loaded: true,
            paused: false,
            position: 13.5,
            duration: 90.0,
            ..Snapshot::default()
        };

        let published = playback_state(&snapshot, &state, "foxide_track_2");
        let track = published
            .track
            .expect("loaded media should publish a track");
        assert_eq!(track.id, "foxide_track_2");
        assert_eq!(track.title, "The Current Song");
        assert_eq!(track.artists, ["Fox Artist"]);
        assert_eq!(track.album, "Fox Album");
        assert!(track.url.is_empty(), "local media paths stay private");
        assert!(published.playing);
        assert_eq!(published.position, Duration::from_millis(13_500));
        assert_eq!(published.duration, Some(Duration::from_secs(90)));
        assert!(published.capabilities.can_go_previous);
        assert!(published.capabilities.can_go_next);
        assert!(published.capabilities.can_seek);
    }

    #[test]
    fn stopped_playback_clears_metadata_and_disables_transport() {
        let state = UiState::default();
        let snapshot = Snapshot {
            title: "Old title".into(),
            artist: "Old artist".into(),
            loaded: false,
            ..Snapshot::default()
        };

        let published = playback_state(&snapshot, &state, "foxide_track_1");
        assert!(published.track.is_none());
        assert!(!published.playing);
        assert_eq!(published.position, Duration::ZERO);
        assert_eq!(published.duration, None);
        assert!(!published.capabilities.can_go_next);
        assert!(!published.capabilities.can_go_previous);
        assert!(!published.capabilities.can_seek);
    }

    #[test]
    fn live_streams_do_not_publish_a_seek_bar() {
        let mut state = UiState::default();
        state.confirm_loaded(0.0);
        let snapshot = Snapshot {
            title: "Live stream".into(),
            loaded: true,
            position: f64::INFINITY,
            duration: f64::NAN,
            ..Snapshot::default()
        };

        let published = playback_state(&snapshot, &state, "foxide_track_1");
        assert!(published.track.is_some());
        assert_eq!(published.duration, None);
        assert_eq!(published.position, Duration::ZERO);
        assert!(!published.capabilities.can_seek);
    }

    #[test]
    fn media_events_map_to_supported_player_commands() {
        assert_eq!(
            command_for_event(playwire::Event::Play),
            Some(MediaCommand::Play)
        );
        assert_eq!(
            command_for_event(playwire::Event::Pause),
            Some(MediaCommand::Pause)
        );
        assert_eq!(
            command_for_event(playwire::Event::PlayPause),
            Some(MediaCommand::Toggle)
        );
        assert_eq!(
            command_for_event(playwire::Event::Next),
            Some(MediaCommand::Next)
        );
        assert_eq!(
            command_for_event(playwire::Event::Previous),
            Some(MediaCommand::Previous)
        );
        assert_eq!(
            command_for_event(playwire::Event::SeekTo(Duration::from_secs(8))),
            Some(MediaCommand::SeekTo(8.0))
        );
        assert_eq!(
            command_for_event(playwire::Event::SeekBy(-10.0)),
            Some(MediaCommand::SeekBy(-10.0))
        );
        assert_eq!(command_for_event(playwire::Event::SetVolume(0.5)), None);
    }

    #[test]
    fn track_ids_change_per_loaded_item_without_exposing_its_path() {
        let mut identity = TrackIdentity::default();
        let mut state = UiState::default();
        state.confirm_loaded(30.0);
        let first = Snapshot {
            path: "C:/private/first.mp3".into(),
            loaded: true,
            ..Snapshot::default()
        };
        let first_id = identity.id_for(&first, &state);
        assert_eq!(first_id, "foxide_track_1");
        assert_eq!(identity.id_for(&first, &state), first_id);

        let second = Snapshot {
            path: "C:/private/second.mp3".into(),
            loaded: true,
            ..Snapshot::default()
        };
        assert_eq!(identity.id_for(&second, &state), "foxide_track_2");
        assert!(!identity.id_for(&second, &state).contains("private"));
    }

    #[test]
    fn queued_system_commands_reach_the_shared_playback_actions() {
        let (sender, receiver) = std::sync::mpsc::channel();
        sender.send(MediaCommand::Play).unwrap();
        sender.send(MediaCommand::Next).unwrap();
        sender.send(MediaCommand::SeekTo(5.0)).unwrap();
        drop(sender);
        let mut actions = Vec::new();

        drain_commands(&receiver, |action| actions.push(action));

        assert_eq!(
            actions,
            vec![
                Action::SetPaused(false),
                Action::Next,
                Action::SeekAbsolute(5.0)
            ]
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "requires dbus-run-session"]
    fn mpris_session_monitor_recovers_after_the_registered_owner_disappears() {
        use super::{SessionMonitor, mpris_name_has_owner};
        use playwire::{MediaControls, PlayerConfig};

        fn wait_for_owner(expected: bool) {
            let deadline = Instant::now() + Duration::from_secs(3);
            loop {
                let connection = zbus::blocking::Connection::session()
                    .expect("private D-Bus session should be available");
                if mpris_name_has_owner(&connection).expect("NameHasOwner should succeed")
                    == expected
                {
                    return;
                }
                assert!(
                    Instant::now() < deadline,
                    "MPRIS owner did not become {expected}"
                );
                std::thread::sleep(Duration::from_millis(10));
            }
        }

        let controls = MediaControls::new(PlayerConfig::new("Foxide"), |_| {})
            .expect("the private session should allow MPRIS registration");
        let monitor = SessionMonitor::start_with_interval(Duration::from_millis(20));
        drop(controls);

        let deadline = Instant::now() + Duration::from_secs(3);
        while !monitor.session_lost() {
            assert!(
                Instant::now() < deadline,
                "MPRIS owner loss was not reported"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        wait_for_owner(false);

        let recovered_controls = MediaControls::new(PlayerConfig::new("Foxide"), |_| {})
            .expect("Foxide should be able to reclaim its MPRIS name");
        wait_for_owner(true);
        let deadline = Instant::now() + Duration::from_secs(3);
        while !monitor.observed_owner() {
            assert!(
                Instant::now() < deadline,
                "monitor did not observe the recovered owner"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        drop(recovered_controls);
        let deadline = Instant::now() + Duration::from_secs(3);
        while !monitor.session_lost() {
            assert!(
                Instant::now() < deadline,
                "monitor did not re-arm after recovery"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "requires dbus-run-session"]
    fn mpris_session_publishes_metadata_and_routes_real_dbus_controls() {
        use super::{SystemMediaSession, command_for_event};
        use player_ui::system_media_controls::action_for_command;
        use playwire::{MediaControls, PlayerConfig};
        use std::{
            process::Command,
            sync::mpsc::{Receiver, channel},
        };

        const BUS: &str = "org.mpris.MediaPlayer2.FoxideMprisCi";
        const OBJECT: &str = "/org/mpris/MediaPlayer2";
        const PLAYER: &str = "org.mpris.MediaPlayer2.Player";

        fn call(method: &str, args: &[&str]) -> String {
            let output = Command::new("gdbus")
                .args([
                    "call",
                    "--session",
                    "--dest",
                    BUS,
                    "--object-path",
                    OBJECT,
                    "--method",
                    method,
                ])
                .args(args)
                .output()
                .expect("gdbus must be installed by the native-controls workflow");
            assert!(
                output.status.success(),
                "gdbus {method} failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            String::from_utf8_lossy(&output.stdout).into_owned()
        }

        fn next_action(receiver: &Receiver<Action>) -> Action {
            receiver
                .recv_timeout(Duration::from_secs(2))
                .expect("MPRIS command should reach the Foxide action path")
        }

        let (action_sender, action_receiver) = channel();
        let controls = MediaControls::new(PlayerConfig::new("FoxideMprisCi"), move |event| {
            if let Some(command) = command_for_event(event)
                && let Some(action) = action_for_command(command)
            {
                let _ = action_sender.send(action);
            }
        })
        .expect("the private D-Bus session should allow MPRIS registration");

        let mut state = UiState::default();
        state.playlist = vec![
            PathBuf::from("first.mp3"),
            PathBuf::from("private/current.mp3"),
            PathBuf::from("next.mp3"),
        ]
        .into();
        state.selected = 1;
        state.confirm_loaded(90.0);
        let snapshot = Snapshot {
            path: "C:/private/current.mp3".into(),
            title: "MPRIS CI title".into(),
            artist: "MPRIS CI artist".into(),
            album: "MPRIS CI album".into(),
            loaded: true,
            paused: false,
            position: 13.5,
            duration: 90.0,
            ..Snapshot::default()
        };
        let mut session = SystemMediaSession {
            controls,
            identity: TrackIdentity::default(),
            _command_timer: slint::Timer::default(),
        };
        session
            .publish(&snapshot, &state)
            .expect("current track metadata should publish to MPRIS");

        let playback_status = call(
            "org.freedesktop.DBus.Properties.Get",
            &["'org.mpris.MediaPlayer2.Player'", "'PlaybackStatus'"],
        );
        assert!(playback_status.contains("Playing"));
        let metadata = call(
            "org.freedesktop.DBus.Properties.Get",
            &["'org.mpris.MediaPlayer2.Player'", "'Metadata'"],
        );
        for expected in ["MPRIS CI title", "MPRIS CI artist", "MPRIS CI album"] {
            assert!(
                metadata.contains(expected),
                "missing {expected}: {metadata}"
            );
        }
        assert!(
            !metadata.contains("private"),
            "local media paths stay private"
        );

        let can_go_next = call(
            "org.freedesktop.DBus.Properties.Get",
            &["'org.mpris.MediaPlayer2.Player'", "'CanGoNext'"],
        );
        let can_go_previous = call(
            "org.freedesktop.DBus.Properties.Get",
            &["'org.mpris.MediaPlayer2.Player'", "'CanGoPrevious'"],
        );
        let can_seek = call(
            "org.freedesktop.DBus.Properties.Get",
            &["'org.mpris.MediaPlayer2.Player'", "'CanSeek'"],
        );
        assert!(can_go_next.contains("true"));
        assert!(can_go_previous.contains("true"));
        assert!(can_seek.contains("true"));

        for (method, expected) in [
            ("Play", Action::SetPaused(false)),
            ("Pause", Action::SetPaused(true)),
            ("PlayPause", Action::TogglePause),
            ("Next", Action::Next),
            ("Previous", Action::Previous),
        ] {
            call(&format!("{PLAYER}.{method}"), &[]);
            assert_eq!(next_action(&action_receiver), expected, "{method}");
        }
        call(&format!("{PLAYER}.Seek"), &["5000000"]);
        assert_eq!(next_action(&action_receiver), Action::Seek(5.0));
    }
}
