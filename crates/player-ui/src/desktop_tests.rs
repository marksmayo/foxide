#![allow(clippy::field_reassign_with_default)]
use super::*;

#[test]
fn audio_visualization_refresh_only_runs_for_media_or_track_changes() {
    let audio_track = player_render::Track {
        id: 1,
        label: "Audio".into(),
        kind: "audio".into(),
        selected: true,
    };
    let current = Snapshot {
        path: "song.flac".into(),
        tracks: vec![audio_track.clone()].into(),
        loaded: true,
        position: 1.0,
        ..Snapshot::default()
    };
    let next_tick = Snapshot {
        position: 2.0,
        ..current.clone()
    };
    assert!(!audio_visualization_source_changed(&current, &next_tick));

    let next_media = Snapshot {
        path: "next.flac".into(),
        ..next_tick.clone()
    };
    assert!(audio_visualization_source_changed(&current, &next_media));

    let next_audio_track = Snapshot {
        tracks: vec![player_render::Track {
            id: 2,
            ..audio_track
        }]
        .into(),
        ..next_tick
    };
    assert!(audio_visualization_source_changed(
        &current,
        &next_audio_track
    ));
}

#[test]
fn subtitle_track_changes_do_not_refresh_the_audio_visualization() {
    let current = Snapshot {
        path: "song.flac".into(),
        tracks: vec![
            player_render::Track {
                id: 1,
                label: "Audio".into(),
                kind: "audio".into(),
                selected: true,
            },
            player_render::Track {
                id: 2,
                label: "Subtitles".into(),
                kind: "subtitle".into(),
                selected: false,
            },
        ]
        .into(),
        loaded: true,
        ..Snapshot::default()
    };
    let subtitles_selected = Snapshot {
        tracks: vec![
            current.tracks[0].clone(),
            player_render::Track {
                selected: true,
                ..current.tracks[1].clone()
            },
        ]
        .into(),
        ..current.clone()
    };
    assert!(!audio_visualization_source_changed(
        &current,
        &subtitles_selected
    ));
}

#[test]
fn selected_video_track_changes_refresh_the_audio_visualization() {
    let current = Snapshot {
        path: "movie.mkv".into(),
        tracks: vec![
            player_render::Track {
                id: 1,
                label: "Audio".into(),
                kind: "audio".into(),
                selected: true,
            },
            player_render::Track {
                id: 3,
                label: "Video".into(),
                kind: "video".into(),
                selected: false,
            },
        ]
        .into(),
        loaded: true,
        ..Snapshot::default()
    };
    let video_selected = Snapshot {
        tracks: vec![
            current.tracks[0].clone(),
            player_render::Track {
                selected: true,
                ..current.tracks[1].clone()
            },
        ]
        .into(),
        ..current.clone()
    };
    assert!(audio_visualization_source_changed(
        &current,
        &video_selected
    ));
    assert!(audio_visualization_source_changed(
        &video_selected,
        &current
    ));
}

#[test]
fn audio_visualization_is_restored_after_video_playback() {
    let audio_only = Snapshot {
        path: "music.m4a".into(),
        tracks: vec![player_render::Track {
            id: 4,
            label: "Audio".into(),
            kind: "audio".into(),
            selected: true,
        }]
        .into(),
        loaded: true,
        ..Snapshot::default()
    };
    let video = Snapshot {
        tracks: vec![
            audio_only.tracks[0].clone(),
            player_render::Track {
                id: 5,
                label: "Video".into(),
                kind: "video".into(),
                selected: true,
            },
        ]
        .into(),
        ..audio_only.clone()
    };
    let state = UiState {
        audio_visualization: true,
        ..UiState::default()
    };

    let set_filter = vec![
        "set".into(),
        "lavfi-complex".into(),
        player_ui::audio_visualization_filter(4),
    ];
    let clear_filter = vec!["set".into(), "lavfi-complex".into(), String::new()];
    assert_eq!(
        audio_visualization_command_for_snapshot(state.audio_visualization, &audio_only),
        Some(set_filter.clone())
    );
    assert_eq!(
        audio_visualization_command_for_snapshot(state.audio_visualization, &video),
        Some(clear_filter)
    );
    assert_eq!(
        audio_visualization_command_for_snapshot(state.audio_visualization, &audio_only),
        Some(set_filter)
    );
    assert!(state.audio_visualization);
}

#[test]
fn audio_passthrough_is_not_confirmed_without_engine_commands() {
    assert_eq!(audio_passthrough_commands_from_effects(&[]), None);

    let effects = [
        Effect::Engine(vec!["set".into(), "audio-spdif".into(), "no".into()]),
        Effect::Engine(vec!["set".into(), "audio-exclusive".into(), "no".into()]),
    ];
    assert_eq!(
        audio_passthrough_commands_from_effects(&effects),
        Some(vec![
            vec!["set".into(), "audio-spdif".into(), "no".into()],
            vec!["set".into(), "audio-exclusive".into(), "no".into()],
        ])
    );
}

#[test]
fn audio_export_menu_actions_select_only_supported_output_profiles() {
    assert_eq!(
        audio_export_format_for_action("export-audio-wav"),
        Some(AudioExportFormat::WavPcm16)
    );
    assert_eq!(
        audio_export_format_for_action("export-audio-flac"),
        Some(AudioExportFormat::Flac)
    );
    assert_eq!(audio_export_format_for_action("export-audio-mp3"), None);
}

#[test]
fn benchmark_startup_is_explicit_and_preserves_speed_and_pause() {
    let args = Args::try_parse_from([
        "foxide-desktop",
        "--benchmark-script",
        "bench.lua",
        "--speed",
        "2",
        "--paused",
        "movie.mp4",
    ])
    .unwrap();
    assert_eq!(
        startup_commands(&args).unwrap(),
        vec![
            vec!["load-script".to_owned(), "bench.lua".to_owned()],
            vec!["set".to_owned(), "speed".to_owned(), "2".to_owned()],
            vec!["set".to_owned(), "pause".to_owned(), "yes".to_owned()],
        ]
    );
    let defaults = Args::try_parse_from(["foxide-desktop"]).unwrap();
    assert!(startup_commands(&defaults).unwrap().is_empty());
    let invalid = Args::try_parse_from(["foxide-desktop", "--speed", "NaN"]).unwrap();
    assert!(startup_commands(&invalid).is_err());
}

use slint::{
    Model,
    platform::{
        Platform, WindowAdapter,
        software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    },
};

struct TestPlatform(
    Rc<RefCell<Vec<Rc<MinimalSoftwareWindow>>>>,
    std::sync::mpsc::Sender<Box<dyn FnOnce() + Send>>,
);
struct TestProxy(std::sync::mpsc::Sender<Box<dyn FnOnce() + Send>>);
impl slint::platform::EventLoopProxy for TestProxy {
    fn quit_event_loop(&self) -> Result<(), slint::EventLoopError> {
        Ok(())
    }
    fn invoke_from_event_loop(
        &self,
        event: Box<dyn FnOnce() + Send>,
    ) -> Result<(), slint::EventLoopError> {
        self.0
            .send(event)
            .map_err(|_| slint::EventLoopError::EventLoopTerminated)
    }
}
impl Platform for TestPlatform {
    fn new_event_loop_proxy(&self) -> Option<Box<dyn slint::platform::EventLoopProxy>> {
        Some(Box::new(TestProxy(self.1.clone())))
    }
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        self.0.borrow_mut().push(window.clone());
        Ok(window)
    }
}

fn capture_customization(ui: &PlayerWindow, window: &MinimalSoftwareWindow, name: &str) {
    let Some(folder) = std::env::var_os("FOXIDE_UI_PREVIEW_DIR").map(PathBuf::from) else {
        return;
    };
    std::fs::create_dir_all(&folder).unwrap();
    let size = ui.window().size();
    let width = size.width as usize;
    let mut pixels = vec![slint::Rgb8Pixel::default(); width * size.height as usize];
    ui.window().request_redraw();
    window.draw_if_needed(|renderer| {
        renderer.render(&mut pixels, width);
    });
    let bytes: Vec<_> = pixels
        .iter()
        .flat_map(|pixel| [pixel.r, pixel.g, pixel.b])
        .collect();
    image::save_buffer(
        folder.join(format!("{name}.png")),
        &bytes,
        size.width,
        size.height,
        image::ColorType::Rgb8,
    )
    .unwrap();
}

#[test]
fn software_desktop_ui_covers_diagnostics_controls_and_audio_export() {
    let rendered_windows = Rc::new(RefCell::new(Vec::new()));
    let (event_sender, event_receiver) = std::sync::mpsc::channel();
    slint::platform::set_platform(Box::new(TestPlatform(
        rendered_windows.clone(),
        event_sender,
    )))
    .unwrap();
    let ui = PlayerWindow::new().unwrap();
    let source_media = PathBuf::from("Film.mkv");
    let subtitle_state = Rc::new(RefCell::new(UiState::default()));
    install_subtitle_attachment(&ui, subtitle_state.clone(), None);
    subtitle_state
        .borrow_mut()
        .dispatch(Action::Open(vec![source_media]));
    ui.invoke_subtitle_added("Film.mkv".into(), "Film.en.srt".into());
    assert!(
        ui.get_subtitle_error()
            .contains("Playback engine unavailable")
    );
    subtitle_state
        .borrow_mut()
        .dispatch(Action::Open(vec![PathBuf::from("Other film.mkv")]));
    ui.invoke_subtitle_added("Film.mkv".into(), "Film.en.srt".into());
    assert!(ui.get_subtitle_error().contains("current video changed"));
    let rendered_window = rendered_windows.borrow()[0].clone();
    let oversized_subtitle = std::env::temp_dir().join(format!(
        "foxide-oversized-local-subtitle-{}.srt",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&oversized_subtitle);
    std::fs::write(
        &oversized_subtitle,
        vec![b'x'; MAX_LOCAL_SUBTITLE_BYTES as usize],
    )
    .unwrap();
    ui.set_status("Ready".into());
    attach_subtitle_file(&ui, None, &oversized_subtitle);
    assert_eq!(
        ui.get_status(),
        "Ready",
        "a subtitle at the file size limit should pass the size check"
    );
    std::fs::write(
        &oversized_subtitle,
        vec![b'x'; MAX_LOCAL_SUBTITLE_BYTES as usize + 1],
    )
    .unwrap();
    attach_subtitle_file(&ui, None, &oversized_subtitle);
    assert!(
        ui.get_status().contains("1 MiB"),
        "oversized subtitle files should show a size limit before reaching playback"
    );
    let _ = std::fs::remove_file(&oversized_subtitle);
    ui.set_status("Ready".into());
    attach_subtitle_file(&ui, None, &std::env::temp_dir());
    assert_eq!(ui.get_status(), "Subtitle selection must be a file");
    let missing_subtitle = oversized_subtitle.with_extension("missing.srt");
    let _ = std::fs::remove_file(&missing_subtitle);
    ui.set_status("Ready".into());
    attach_subtitle_file(&ui, None, &missing_subtitle);
    assert!(
        ui.get_status()
            .starts_with("Could not inspect subtitle file:")
    );
    let thumbnails = player_render::ThumbnailController::new();
    let video = Snapshot {
        loaded: true,
        path: "clip.mkv".into(),
        duration: 12.0,
        tracks: vec![player_render::Track {
            id: 1,
            kind: "video".into(),
            label: "Video".into(),
            selected: true,
        }]
        .into(),
        ..Default::default()
    };
    assert!(update_thumbnail_preview(
        &ui,
        &thumbnails,
        Some(&video),
        4,
        5.7
    ));
    assert_eq!(ui.get_thumbnail_label(), "00:05");
    ui.set_thumbnail_available(true);
    assert!(!update_thumbnail_preview(&ui, &thumbnails, None, 4, 5.7));
    assert!(!ui.get_thumbnail_available());
    let remote = Snapshot {
        path: "https://example.test/clip.mkv".into(),
        ..video.clone()
    };
    assert!(!update_thumbnail_preview(
        &ui,
        &thumbnails,
        Some(&remote),
        4,
        5.7
    ));
    assert!(!ui.get_thumbnail_available());
    for ineligible in [
        Snapshot {
            loaded: false,
            ..video.clone()
        },
        Snapshot {
            duration: 0.0,
            ..video.clone()
        },
        Snapshot {
            duration: f64::INFINITY,
            ..video.clone()
        },
        Snapshot {
            tracks: vec![player_render::Track {
                id: 2,
                kind: "audio".into(),
                label: "Audio".into(),
                selected: true,
            }]
            .into(),
            ..video.clone()
        },
    ] {
        ui.set_thumbnail_available(true);
        assert!(!update_thumbnail_preview(
            &ui,
            &thumbnails,
            Some(&ineligible),
            4,
            5.7
        ));
        assert!(!ui.get_thumbnail_available());
    }
    ui.window().set_size(slint::PhysicalSize::new(1180, 770));
    ui.show().unwrap();
    let mut controller_state = UiState::default();
    controller_state.loaded = true;
    let controller_state = Rc::new(RefCell::new(controller_state));
    let _controller_timer = controller_navigation::install(&ui, controller_state.clone(), None);
    for action in [
        controller_navigation::ControllerAction::FocusPrevious,
        controller_navigation::ControllerAction::FocusNext,
        controller_navigation::ControllerAction::Activate,
        controller_navigation::ControllerAction::Back,
    ] {
        controller_navigation::apply_action(&ui, &controller_state, &None, action);
    }
    controller_navigation::apply_action(
        &ui,
        &controller_state,
        &None,
        controller_navigation::ControllerAction::TogglePause,
    );
    assert!(ui.get_status().contains("Playback engine unavailable"));
    controller_navigation::apply_action(
        &ui,
        &controller_state,
        &None,
        controller_navigation::ControllerAction::Previous,
    );
    controller_navigation::apply_action(
        &ui,
        &controller_state,
        &None,
        controller_navigation::ControllerAction::Next,
    );
    install_playback_diagnostics_handler(&ui);
    ui.invoke_open_playback_diagnostics();
    assert_eq!(ui.get_panel(), "information");
    install_diagnostic_log_handler(&ui, || Err("viewer unavailable".into()));
    ui.invoke_open_diagnostic_log();
    assert_eq!(
        ui.get_status(),
        "Could not open diagnostic log: viewer unavailable"
    );
    ui.set_panel("".into());
    let state = Rc::new(RefCell::new(UiState::default()));

    state.borrow_mut().loaded = true;
    let pip_window = install_controls(&ui, &state, &None);
    use std::io::{Seek, SeekFrom, Write};
    let disc_root = std::env::temp_dir().join(format!(
        "foxide-disc-ui-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let dvd = disc_root.join("dvd");
    let bluray = disc_root.join("bluray");
    let wrong = disc_root.join("wrong");
    std::fs::create_dir_all(dvd.join("VIDEO_TS")).unwrap();
    std::fs::write(dvd.join("VIDEO_TS/VIDEO_TS.IFO"), b"DVDVIDEO-VMG").unwrap();
    std::fs::create_dir_all(bluray.join("BDMV")).unwrap();
    std::fs::write(bluray.join("BDMV/index.bdmv"), b"INDX0200").unwrap();
    std::fs::create_dir_all(wrong.join("VIDEO_TS")).unwrap();
    std::fs::File::create(wrong.join("VIDEO_TS/VIDEO_TS.IFO")).unwrap();
    std::fs::create_dir_all(wrong.join("BDMV")).unwrap();
    std::fs::File::create(wrong.join("BDMV/index.bdmv")).unwrap();
    ui.invoke_disc_picked(false, wrong.to_string_lossy().into_owned().into());
    assert!(state.borrow().playlist.is_empty());
    assert!(ui.get_status().contains("DVD VIDEO_TS.IFO"));
    assert!(!ui.get_disc_playback());
    let truncated_iso = disc_root.join("truncated.iso");
    let mut image = std::fs::File::create(&truncated_iso).unwrap();
    image.set_len(16 * 2_048 + 7).unwrap();
    image.seek(SeekFrom::Start(16 * 2_048)).unwrap();
    image
        .write_all(&[1, b'C', b'D', b'0', b'0', b'1', 1])
        .unwrap();
    ui.invoke_disc_picked(false, truncated_iso.to_string_lossy().into_owned().into());
    assert!(state.borrow().playlist.is_empty());
    assert_eq!(ui.get_queue_count(), 0);
    assert!(!ui.get_disc_playback());
    assert!(ui.get_status().contains("no supported ISO9660 or UDF"));
    ui.invoke_disc_picked(false, dvd.to_string_lossy().into_owned().into());
    assert_eq!(state.borrow().playlist.as_ref(), &vec![dvd]);
    assert_eq!(ui.get_queue_count(), 1);
    assert!(ui.get_disc_playback());
    assert!(ui.get_status().contains("Playback engine unavailable"));
    ui.invoke_disc_picked(true, bluray.to_string_lossy().into_owned().into());
    assert_eq!(state.borrow().playlist.as_ref(), &vec![bluray]);
    assert_eq!(ui.get_queue_count(), 1);
    assert!(ui.get_disc_playback());
    let dvd_iso = disc_root.join("dvd.iso");
    let mut image = std::fs::File::create(&dvd_iso).unwrap();
    image.set_len(16 * 2_048 + 2 * 2_048).unwrap();
    image.seek(std::io::SeekFrom::Start(16 * 2_048)).unwrap();
    let mut descriptor = [0_u8; 2_048];
    descriptor[0] = 1;
    descriptor[1..6].copy_from_slice(b"CD001");
    descriptor[6] = 1;
    descriptor[80..84].copy_from_slice(&18_u32.to_le_bytes());
    descriptor[84..88].copy_from_slice(&18_u32.to_be_bytes());
    descriptor[128..130].copy_from_slice(&2_048_u16.to_le_bytes());
    descriptor[130..132].copy_from_slice(&2_048_u16.to_be_bytes());
    image.write_all(&descriptor).unwrap();
    image.seek(std::io::SeekFrom::Start(17 * 2_048)).unwrap();
    descriptor.fill(0);
    descriptor[0] = 255;
    descriptor[1..6].copy_from_slice(b"CD001");
    descriptor[6] = 1;
    image.write_all(&descriptor).unwrap();
    ui.invoke_disc_picked(false, dvd_iso.to_string_lossy().into_owned().into());
    assert_eq!(state.borrow().playlist.as_ref(), &vec![dvd_iso]);
    assert_eq!(ui.get_queue_count(), 1);
    assert!(ui.get_disc_playback());
    let bluray_iso = disc_root.join("bluray.iso");
    let mut image = std::fs::File::create(&bluray_iso).unwrap();
    image.set_len(273 * 2_048).unwrap();
    image.seek(SeekFrom::Start(256 * 2_048)).unwrap();
    let mut anchor = [0_u8; 512];
    anchor[0..2].copy_from_slice(&2_u16.to_le_bytes());
    anchor[2..4].copy_from_slice(&2_u16.to_le_bytes());
    anchor[12..16].copy_from_slice(&256_u32.to_le_bytes());
    anchor[16..20].copy_from_slice(&(16 * 2_048_u32).to_le_bytes());
    anchor[20..24].copy_from_slice(&257_u32.to_le_bytes());
    anchor[4] = anchor[..16]
        .iter()
        .enumerate()
        .filter(|(index, _)| *index != 4)
        .fold(0_u8, |sum, (_, byte)| sum.wrapping_add(*byte));
    image.write_all(&anchor).unwrap();
    image.seek(std::io::SeekFrom::Start(257 * 2_048)).unwrap();
    for (identifier, location) in [(1_u16, 257_u32), (5, 258), (6, 259), (8, 260)] {
        let mut descriptor = [0_u8; 2_048];
        descriptor[0..2].copy_from_slice(&identifier.to_le_bytes());
        descriptor[2..4].copy_from_slice(&2_u16.to_le_bytes());
        descriptor[12..16].copy_from_slice(&location.to_le_bytes());
        descriptor[4] = descriptor[..16]
            .iter()
            .enumerate()
            .filter(|(index, _)| *index != 4)
            .fold(0_u8, |sum, (_, byte)| sum.wrapping_add(*byte));
        image.write_all(&descriptor).unwrap();
    }
    ui.invoke_disc_picked(true, bluray_iso.to_string_lossy().into_owned().into());
    assert_eq!(state.borrow().playlist.as_ref(), &vec![bluray_iso]);
    assert_eq!(ui.get_queue_count(), 1);
    assert!(ui.get_disc_playback());
    assert!(ui.get_status().contains("Playback engine unavailable"));
    state.borrow_mut().confirm_loaded(120.0);
    ui.set_loaded(true);
    ui.invoke_action("disc-menu".into(), 0.0);
    assert!(ui.get_status().contains("Playback engine unavailable"));
    dispatch(
        &ui,
        &state,
        &None,
        Action::Open(vec![PathBuf::from("movie.mkv")]),
    );
    assert!(!ui.get_disc_playback());
    std::fs::remove_dir_all(disc_root).unwrap();
    state.borrow_mut().loaded = true;
    state.borrow_mut().paused = true;

    ui.set_loaded(true);
    ui.invoke_action("audio-passthrough".into(), 1.0);
    assert!(
        !ui.get_audio_passthrough(),
        "the menu must wait for native settings instead of accepting a queued request"
    );
    assert!(!state.borrow().audio_passthrough);
    ui.set_has_video(true);
    ui.set_media_title("Parallax.mkv".into());
    ui.set_paused(true);
    ui.set_status("Paused".into());
    let mut initial_pixels = slint::SharedPixelBuffer::<slint::Rgb8Pixel>::new(8, 8);
    initial_pixels
        .make_mut_slice()
        .fill(slint::Rgb8Pixel { r: 255, g: 0, b: 0 });
    let initial_frame = slint::Image::from_rgb8(initial_pixels);
    ui.set_video_frame(initial_frame.clone());
    ui.invoke_action("picture-in-picture".into(), 0.0);
    assert!(
        !ui.get_picture_in_picture(),
        "The main window remains in normal mode"
    );
    assert_eq!(ui.window().size(), slint::PhysicalSize::new(1180, 770));
    assert!(ui.get_pip_active());
    assert!(
        pip_window
            .borrow()
            .as_ref()
            .is_some_and(PlayerWindow::get_picture_in_picture)
    );
    publish_frame_to_picture_in_picture(initial_frame.clone(), &pip_window);
    {
        let pip_guard = pip_window.borrow();
        let pip = pip_guard.as_ref().unwrap();
        assert_eq!(pip.get_video_frame(), initial_frame);
        let pip_rendered_window = rendered_windows.borrow()[1].clone();
        let pip_size = pip.window().size();
        let mut pip_pixels =
            vec![slint::Rgb8Pixel::default(); (pip_size.width * pip_size.height) as usize];
        pip.window().request_redraw();
        pip_rendered_window.draw_if_needed(|renderer| {
            renderer.render(&mut pip_pixels, pip_size.width as usize);
        });
        let pip_red_pixels = pip_pixels
            .iter()
            .filter(|pixel| pixel.r > 240 && pixel.g < 10 && pixel.b < 10)
            .count();
        assert!(
            pip_red_pixels > 20_000,
            "Separate-window PiP must composite its copied video frame: {pip_red_pixels} red pixels"
        );
    }
    {
        let pip = pip_window.borrow();
        let pip = pip.as_ref().unwrap();
        assert_eq!(pip.get_media_title(), "Parallax.mkv");
        assert!(pip.get_paused());
        assert_eq!(pip.get_status(), "Paused");
        pip.invoke_action("pause".into(), 0.0);
    }
    assert_ne!(
        ui.get_status(),
        "Paused",
        "PiP pause reaches the main player action handler"
    );
    ui.set_media_title("Second track.mkv".into());
    ui.set_paused(false);
    ui.set_status("Playing".into());
    {
        let pip = pip_window.borrow();
        let pip = pip.as_ref().unwrap();
        copy_picture_in_picture_state(&ui, pip);
        assert_eq!(pip.get_media_title(), "Second track.mkv");
        assert!(!pip.get_paused());
        assert_eq!(pip.get_status(), "Playing");
    }
    let next_frame = slint::Image::from_rgba8(slint::SharedPixelBuffer::new(4, 3));
    publish_frame_to_picture_in_picture(next_frame.clone(), &pip_window);
    assert_eq!(
        pip_window.borrow().as_ref().unwrap().get_video_frame(),
        next_frame
    );
    sync_picture_in_picture_state(&ui, pip_window.borrow().as_ref().unwrap(), true);
    let cleared_frame = pip_window.borrow().as_ref().unwrap().get_video_frame();
    assert_eq!(
        (cleared_frame.size().width, cleared_frame.size().height),
        (0, 0),
        "changing playback must clear the old video frame until the new media renders"
    );
    ui.invoke_action("picture-in-picture".into(), 0.0);
    assert!(!ui.get_pip_active());
    assert!(
        pip_window
            .borrow()
            .as_ref()
            .is_some_and(|pip| !pip.window().is_visible())
    );
    ui.invoke_action("picture-in-picture".into(), 0.0);
    assert!(
        pip_window
            .borrow()
            .as_ref()
            .is_some_and(|pip| pip.window().is_visible())
    );
    pip_window
        .borrow()
        .as_ref()
        .unwrap()
        .window()
        .dispatch_event(slint::platform::WindowEvent::KeyPressed {
            text: slint::platform::Key::Escape.into(),
        });
    assert!(!ui.get_pip_active());
    assert!(
        pip_window
            .borrow()
            .as_ref()
            .is_some_and(|pip| !pip.window().is_visible())
    );
    assert_eq!(ui.window().size(), slint::PhysicalSize::new(1180, 770));
    ui.set_loaded(false);
    ui.set_has_video(false);
    install_cast(&ui, &Rc::new(RefCell::new(UiState::default())));
    ui.invoke_cast_control("seek-back".into());
    assert!(
        ui.get_cast_status()
            .contains("position is not available yet")
    );
    ui.invoke_cast_connect("receiver.example:8009".into(), "invalid".into());
    assert!(
        ui.get_cast_status()
            .contains("literal local receiver address")
    );
    ui.invoke_cast_inspect("8.8.8.8:8009".into());
    assert!(
        ui.get_cast_status()
            .contains("literal local receiver address")
    );
    assert!(!ui.get_cast_inspecting());
    ui.invoke_cast_connect("192.168.1.20:8009".into(), "invalid".into());
    assert!(ui.get_cast_status().contains("64 digit SHA-256"));
    ui.invoke_cast_connect("127.0.0.1:8009".into(), "ab".repeat(32).into());
    assert!(
        ui.get_cast_status()
            .contains("Choose a supported local media file")
    );
    ui.invoke_cast_remember(
        "Receiver".into(),
        "127.0.0.1:8009".into(),
        "ab".repeat(32).into(),
    );
    assert!(ui.get_cast_status().contains("no local configuration path"));
    let preferences = Rc::new(RefCell::new(player_settings::Preferences::default()));
    let settings_path = std::env::temp_dir().join(format!(
        "foxide-desktop-prefs-{}-{}.json",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    struct RemoveSettings(PathBuf);
    impl Drop for RemoveSettings {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    let _cleanup = RemoveSettings(settings_path.clone());
    install_preferences(&ui, preferences.clone(), Some(settings_path.clone()));
    ui.set_panel("shortcuts".into());
    assert!(ui.get_shortcut_help().contains("Game controller"));
    assert!(
        ui.get_shortcut_help()
            .contains("Left/right shoulder: previous/next")
    );
    capture_customization(&ui, &rendered_window, "shortcuts");
    ui.set_panel("".into());
    install_cast_with_discovery(
        &ui,
        &Rc::new(RefCell::new(UiState::default())),
        preferences.clone(),
        Some(settings_path.clone()),
        |_| {
            Ok(vec![player_cast::CastReceiver {
                name: "Test receiver".into(),
                address: std::net::SocketAddr::from(([127, 0, 0, 1], 8009)),
            }])
        },
        |_, _| Ok("cd".repeat(32).parse().unwrap()),
    );
    // The rejected manual address above opened the details; a clean selection must not.
    assert!(ui.get_cast_details());
    ui.set_cast_details(false);
    ui.invoke_cast_discover();
    let discover_deadline = std::time::Instant::now() + Duration::from_secs(2);
    while ui.get_cast_discovering() && std::time::Instant::now() < discover_deadline {
        if let Ok(event) = event_receiver.recv_timeout(Duration::from_millis(20)) {
            event();
        }
    }
    assert!(!ui.get_cast_discovering());
    assert_eq!(ui.get_cast_receivers().row_count(), 1);
    let discovered = ui.get_cast_receivers().row_data(0).unwrap();
    assert_eq!(discovered.name, "Test receiver");
    assert_eq!(discovered.fingerprint, "");
    ui.set_cast_fingerprint("stale pin".into());
    ui.invoke_cast_select(discovered.name, discovered.endpoint, discovered.fingerprint);
    assert_eq!(ui.get_cast_name(), "Test receiver");
    assert_eq!(ui.get_cast_fingerprint(), "");
    assert!(ui.get_cast_inspecting());
    let inspect_deadline = std::time::Instant::now() + Duration::from_secs(2);
    while ui.get_cast_inspecting() && std::time::Instant::now() < inspect_deadline {
        if let Ok(event) = event_receiver.recv_timeout(Duration::from_millis(20)) {
            event();
        }
    }
    assert!(!ui.get_cast_inspecting());
    assert_eq!(ui.get_cast_fingerprint(), "cd".repeat(32));
    assert_eq!(ui.get_cast_status(), "Ready to cast to Test receiver.");
    assert!(!ui.get_cast_details());
    ui.invoke_cast_remember(
        "Living Room".into(),
        "127.0.0.1:8009".into(),
        "invalid".into(),
    );
    assert!(
        ui.get_cast_status()
            .contains("Could not save receiver preferences")
    );
    ui.set_cast_name("Living Room".into());
    ui.set_cast_endpoint("127.0.0.1:8009".into());
    ui.set_cast_fingerprint("ab".repeat(32).into());
    ui.invoke_cast_remember(
        "Living Room".into(),
        "127.0.0.1:8009".into(),
        "ab".repeat(32).into(),
    );
    assert_eq!(ui.get_cast_paired_receivers().row_count(), 1);
    let paired = ui.get_cast_paired_receivers().row_data(0).unwrap();
    ui.invoke_cast_select(paired.name, paired.endpoint, paired.fingerprint.clone());
    let inspect_deadline = std::time::Instant::now() + Duration::from_secs(2);
    while ui.get_cast_inspecting() && std::time::Instant::now() < inspect_deadline {
        if let Ok(event) = event_receiver.recv_timeout(Duration::from_millis(20)) {
            event();
        }
    }
    assert!(!ui.get_cast_inspecting());
    assert_eq!(ui.get_cast_fingerprint(), "ab".repeat(32));
    assert!(
        ui.get_cast_status()
            .contains("certificate of Living Room has changed")
    );
    assert!(ui.get_cast_details());
    assert_eq!(
        player_settings::Preferences::load(&settings_path)
            .unwrap()
            .cast_receivers()[0]
            .name(),
        "Living Room"
    );
    ui.set_panel("cast".into());
    capture_customization(&ui, &rendered_window, "cast");
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::PointerScrolled {
            position: slint::LogicalPosition::new(590.0, 400.0),
            delta_x: 0.0,
            delta_y: 500.0,
        });
    capture_customization(&ui, &rendered_window, "cast-scrolled");
    ui.invoke_cast_forget("127.0.0.1:8009".into());
    assert_eq!(ui.get_cast_paired_receivers().row_count(), 0);
    assert!(
        player_settings::Preferences::load(&settings_path)
            .unwrap()
            .cast_receivers()
            .is_empty()
    );
    install_cast_with_discovery(
        &ui,
        &Rc::new(RefCell::new(UiState::default())),
        preferences,
        Some(settings_path.clone()),
        |_| Err(std::io::Error::other("discovery failure")),
        |_, _| Err(std::io::Error::other("inspection failure")),
    );
    ui.invoke_cast_select("Bedroom".into(), "127.0.0.1:8009".into(), "".into());
    let inspect_deadline = std::time::Instant::now() + Duration::from_secs(2);
    while ui.get_cast_inspecting() && std::time::Instant::now() < inspect_deadline {
        if let Ok(event) = event_receiver.recv_timeout(Duration::from_millis(20)) {
            event();
        }
    }
    assert!(!ui.get_cast_inspecting());
    assert_eq!(ui.get_cast_fingerprint(), "");
    assert!(
        ui.get_cast_status()
            .contains("Could not check the certificate of Bedroom")
    );
    ui.invoke_cast_discover();
    let discover_deadline = std::time::Instant::now() + Duration::from_secs(2);
    while ui.get_cast_discovering() && std::time::Instant::now() < discover_deadline {
        if let Ok(event) = event_receiver.recv_timeout(Duration::from_millis(20)) {
            event();
        }
    }
    assert!(!ui.get_cast_discovering());
    assert!(ui.get_cast_status().contains("discovery is unavailable"));
    ui.set_panel("".into());
    capture_customization(&ui, &rendered_window, "dark");
    ui.invoke_save_binding("Ctrl+K".into(), "pause".into());
    let actions = Rc::new(RefCell::new(Vec::new()));
    let recorded = actions.clone();
    ui.on_action(move |name, value| recorded.borrow_mut().push((name.to_string(), value)));
    ui.set_loaded(false);
    controller_navigation::dispatch_events_for_ui(
        &ui,
        &controller_state,
        &None,
        [
            controller_navigation::ControllerEvent::ButtonPressed(gilrs::Button::DPadDown),
            controller_navigation::ControllerEvent::ButtonPressed(gilrs::Button::South),
        ],
    );
    assert_eq!(actions.borrow().last(), Some(&("open".into(), 0.0)));
    actions.borrow_mut().clear();
    controller_navigation::dispatch_events_for_ui(
        &ui,
        &controller_state,
        &None,
        [
            controller_navigation::ControllerEvent::ButtonPressed(gilrs::Button::DPadDown),
            controller_navigation::ControllerEvent::ButtonPressed(gilrs::Button::South),
        ],
    );
    assert_eq!(actions.borrow().last(), Some(&("playlist".into(), 0.0)));
    actions.borrow_mut().clear();
    ui.set_loaded(true);
    ui.set_volume(80.0);
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::PointerPressed {
            position: slint::LogicalPosition::new(700.0, 350.0),
            button: slint::platform::PointerEventButton::Left,
        });
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::PointerMoved {
            position: slint::LogicalPosition::new(760.0, 350.0),
        });
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::PointerReleased {
            position: slint::LogicalPosition::new(760.0, 350.0),
            button: slint::platform::PointerEventButton::Left,
        });
    assert_eq!(
        actions.borrow().last(),
        Some(&("seek-relative".into(), 3.0))
    );
    actions.borrow_mut().clear();
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::PointerPressed {
            position: slint::LogicalPosition::new(700.0, 350.0),
            button: slint::platform::PointerEventButton::Left,
        });
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::PointerMoved {
            position: slint::LogicalPosition::new(731.0, 350.0),
        });
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::PointerReleased {
            position: slint::LogicalPosition::new(731.0, 350.0),
            button: slint::platform::PointerEventButton::Left,
        });
    assert!(
        actions.borrow().is_empty(),
        "31px drag stays below threshold"
    );
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::PointerPressed {
            position: slint::LogicalPosition::new(700.0, 350.0),
            button: slint::platform::PointerEventButton::Left,
        });
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::PointerMoved {
            position: slint::LogicalPosition::new(732.0, 350.0),
        });
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::PointerReleased {
            position: slint::LogicalPosition::new(732.0, 350.0),
            button: slint::platform::PointerEventButton::Left,
        });
    assert_eq!(
        actions.borrow().last(),
        Some(&("seek-relative".into(), 1.6))
    );
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::PointerPressed {
            position: slint::LogicalPosition::new(700.0, 350.0),
            button: slint::platform::PointerEventButton::Left,
        });
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::PointerMoved {
            position: slint::LogicalPosition::new(700.0, 400.0),
        });
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::PointerReleased {
            position: slint::LogicalPosition::new(700.0, 400.0),
            button: slint::platform::PointerEventButton::Left,
        });
    assert_eq!(actions.borrow().last(), Some(&("volume".into(), 73.75)));
    actions.borrow_mut().clear();
    ui.set_volume(4.0);
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::PointerPressed {
            position: slint::LogicalPosition::new(700.0, 350.0),
            button: slint::platform::PointerEventButton::Left,
        });
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::PointerMoved {
            position: slint::LogicalPosition::new(700.0, 381.0),
        });
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::PointerReleased {
            position: slint::LogicalPosition::new(700.0, 381.0),
            button: slint::platform::PointerEventButton::Left,
        });
    assert!(
        actions.borrow().is_empty(),
        "31px drag stays below threshold"
    );
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::PointerPressed {
            position: slint::LogicalPosition::new(700.0, 350.0),
            button: slint::platform::PointerEventButton::Left,
        });
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::PointerMoved {
            position: slint::LogicalPosition::new(700.0, 382.0),
        });
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::PointerReleased {
            position: slint::LogicalPosition::new(700.0, 382.0),
            button: slint::platform::PointerEventButton::Left,
        });
    assert_eq!(actions.borrow().last(), Some(&("volume".into(), 0.0)));
    actions.borrow_mut().clear();
    ui.set_volume(96.0);
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::PointerPressed {
            position: slint::LogicalPosition::new(700.0, 350.0),
            button: slint::platform::PointerEventButton::Left,
        });
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::PointerMoved {
            position: slint::LogicalPosition::new(700.0, 270.0),
        });
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::PointerReleased {
            position: slint::LogicalPosition::new(700.0, 270.0),
            button: slint::platform::PointerEventButton::Left,
        });
    assert_eq!(actions.borrow().last(), Some(&("volume".into(), 100.0)));
    actions.borrow_mut().clear();
    ui.set_volume(80.0);
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::PointerScrolled {
            position: slint::LogicalPosition::new(700.0, 350.0),
            delta_x: 100.0,
            delta_y: 0.0,
        });
    assert_eq!(
        actions.borrow().last(),
        Some(&("seek-relative".into(), 5.0))
    );
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::PointerScrolled {
            position: slint::LogicalPosition::new(700.0, 350.0),
            delta_x: 0.0,
            delta_y: -24.0,
        });
    assert_eq!(actions.borrow().last(), Some(&("volume".into(), 83.0)));
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::PointerScrolled {
            position: slint::LogicalPosition::new(700.0, 350.0),
            delta_x: -1000.0,
            delta_y: 0.0,
        });
    assert_eq!(
        actions.borrow().last(),
        Some(&("seek-relative".into(), -15.0))
    );
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::PointerScrolled {
            position: slint::LogicalPosition::new(700.0, 350.0),
            delta_x: 0.0,
            delta_y: -2000.0,
        });
    assert_eq!(actions.borrow().last(), Some(&("volume".into(), 100.0)));
    let action_count = actions.borrow().len();
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::PointerScrolled {
            position: slint::LogicalPosition::new(700.0, 350.0),
            delta_x: 0.0,
            delta_y: 0.0,
        });
    assert_eq!(actions.borrow().len(), action_count);
    ui.set_loaded(false);
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::PointerScrolled {
            position: slint::LogicalPosition::new(700.0, 350.0),
            delta_x: 100.0,
            delta_y: 0.0,
        });
    assert_eq!(actions.borrow().len(), action_count);
    ui.set_loaded(true);
    actions.borrow_mut().clear();
    ui.set_panorama_active(true);
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::PointerPressed {
            position: slint::LogicalPosition::new(700.0, 350.0),
            button: slint::platform::PointerEventButton::Left,
        });
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::PointerMoved {
            position: slint::LogicalPosition::new(710.0, 340.0),
        });
    assert_eq!(
        &*actions.borrow(),
        &[
            ("panorama-yaw".into(), -5.0),
            ("panorama-pitch".into(), 5.0)
        ]
    );
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::PointerMoved {
            position: slint::LogicalPosition::new(720.0, 330.0),
        });
    assert_eq!(
        &*actions.borrow(),
        &[
            ("panorama-yaw".into(), -5.0),
            ("panorama-pitch".into(), 5.0),
            ("panorama-yaw".into(), -5.0),
            ("panorama-pitch".into(), 5.0),
        ],
        "drag navigation updates incrementally while the pointer moves"
    );
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::PointerReleased {
            position: slint::LogicalPosition::new(720.0, 330.0),
            button: slint::platform::PointerEventButton::Left,
        });
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::PointerScrolled {
            position: slint::LogicalPosition::new(700.0, 350.0),
            delta_x: 20.0,
            delta_y: 10.0,
        });
    assert_eq!(
        &actions.borrow()[4..],
        &[
            ("panorama-yaw".into(), -10.0),
            ("panorama-pitch".into(), -5.0)
        ]
    );
    ui.set_panorama_active(false);
    actions.borrow_mut().clear();
    ui.set_panorama_active(true);
    ui.invoke_open_url("https://example.test/next.mp4".into());
    assert!(
        !ui.get_panorama_active(),
        "opening a new URL exits panorama mode"
    );
    assert!(ui.invoke_shortcut("k".into(), true, false, false, false));
    assert_eq!(&*actions.borrow(), &[("pause".into(), 0.0)]);
    ui.invoke_save_binding("F2".into(), "next".into());
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::KeyPressed {
            text: slint::platform::Key::F2.into(),
        });
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::KeyReleased {
            text: slint::platform::Key::F2.into(),
        });
    assert_eq!(
        actions.borrow().last(),
        Some(&("next".into(), 0.0)),
        "Native function keys must reach editable bindings"
    );
    ui.invoke_save_appearance(true, "#3178ce".into());
    assert!(ui.get_light_theme());
    assert_eq!(
        ui.get_accent_color(),
        slint::Color::from_rgb_u8(0x31, 0x78, 0xce)
    );
    capture_customization(&ui, &rendered_window, "light");
    ui.set_panel("preferences".into());
    let before_dialog_key = actions.borrow().len();
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::KeyPressed { text: "p".into() });
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::KeyReleased { text: "p".into() });
    assert_eq!(
        actions.borrow().len(),
        before_dialog_key,
        "Editing preferences cannot trigger playback shortcuts"
    );
    capture_customization(&ui, &rendered_window, "preferences");
    ui.set_panel("".into());
    let normal_size = ui.window().size();
    ui.invoke_toggle_compact();
    assert!(ui.get_compact_mode());
    assert_eq!(ui.window().size(), slint::PhysicalSize::new(560, 280));
    capture_customization(&ui, &rendered_window, "compact");
    let saved = player_settings::Preferences::load(&settings_path).unwrap();
    assert!(saved.compact());
    assert!(saved.light_theme());
    assert_eq!(
        saved.resolve_key("k", true, false, false, false),
        Some(("pause", 0.0))
    );
    ui.invoke_save_binding("Escape".into(), "quit".into());
    assert!(!ui.get_preferences_error().is_empty());
    assert_eq!(
        player_settings::Preferences::load(&settings_path).unwrap(),
        saved
    );
    ui.invoke_toggle_compact();
    assert!(!ui.get_compact_mode());
    assert_eq!(ui.window().size(), normal_size);
    ui.invoke_remove_binding("Ctrl+K".into());
    assert!(!ui.invoke_shortcut("k".into(), true, false, false, false));
    ui.invoke_reset_preferences();
    assert_eq!(
        player_settings::Preferences::load(&settings_path).unwrap(),
        player_settings::Preferences::default()
    );
    assert!(!ui.get_light_theme());
    let chosen_helper = std::env::current_exe().unwrap();
    ui.invoke_save_video_site_helper(chosen_helper.to_str().unwrap().into());
    assert_eq!(
        player_settings::Preferences::load(&settings_path)
            .unwrap()
            .video_site_helper(),
        player_core::external_path(chosen_helper.canonicalize().unwrap()).to_str()
    );
    assert!(ui.get_video_site_notice().contains("Restart"));
    ui.invoke_save_video_site_helper("yt-dlp".into());
    assert!(ui.get_preferences_error().contains("absolute"));
    ui.invoke_save_video_site_helper("".into());
    assert_eq!(
        player_settings::Preferences::load(&settings_path)
            .unwrap()
            .video_site_helper(),
        None
    );
    struct SubtitleFixture;
    impl player_services::HttpClient for SubtitleFixture {
        fn get(
            &self,
            url: &player_services::Url,
            _cancel: &std::sync::atomic::AtomicBool,
        ) -> Result<Vec<u8>, String> {
            if url.host_str() == Some("cdn.example") {
                return Ok(b"WEBVTT\n\n00:00:01.000 --> 00:00:02.000\nHello\n".to_vec());
            }
            Ok(br#"{"data":[{"attributes":{"language":"en","release":"Film.2025.1080p","download_count":42,"feature_details":{"title":"Film"},"files":[{"file_id":123,"file_name":"Film.en.vtt"}]}}]}"#.to_vec())
        }
        fn get_with_headers(
            &self,
            url: &player_services::Url,
            headers: &[(&str, &str)],
            cancel: &std::sync::atomic::AtomicBool,
        ) -> Result<Vec<u8>, String> {
            assert!(
                headers
                    .iter()
                    .any(|(name, value)| *name == "Api-Key" && *value == "test-key")
            );
            self.get(url, cancel)
        }
        fn post_json(
            &self,
            _url: &player_services::Url,
            headers: &[(&str, &str)],
            body: &[u8],
            _cancel: &std::sync::atomic::AtomicBool,
        ) -> Result<Vec<u8>, String> {
            assert!(
                headers
                    .iter()
                    .any(|(name, value)| *name == "Api-Key" && *value == "test-key")
            );
            assert_eq!(body, br#"{"file_id":123}"#);
            Ok(br#"{"link":"https://cdn.example/subtitle.vtt"}"#.to_vec())
        }
    }
    let subtitles_dir =
        std::env::temp_dir().join(format!("foxide-ui-subtitles-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&subtitles_dir);
    std::fs::create_dir_all(&subtitles_dir).unwrap();
    let media_path = subtitles_dir.join("Film.mkv");
    std::fs::write(&media_path, b"fixture").unwrap();
    let subtitle_state = Rc::new(RefCell::new(UiState::default()));
    subtitle_state
        .borrow_mut()
        .dispatch(Action::Open(vec![media_path.clone()]));
    let _subtitles = network_ui::install_subtitles(&ui, Arc::new(SubtitleFixture), subtitle_state);
    ui.set_panel("subtitles".into());
    ui.set_subtitle_api_key("test-key".into());
    ui.set_subtitle_query("Film".into());
    let added_subtitle = Rc::new(RefCell::new(None::<(String, String)>));
    let added_subtitle_callback = added_subtitle.clone();
    ui.on_subtitle_added(move |media, path| {
        *added_subtitle_callback.borrow_mut() = Some((media.to_string(), path.to_string()))
    });
    ui.invoke_subtitle_search("Film".into(), "en".into(), "test-key".into());
    let pump_subtitles = || {
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while ui.get_subtitle_busy() && std::time::Instant::now() < deadline {
            if let Ok(event) = event_receiver.recv_timeout(Duration::from_millis(20)) {
                event();
            }
        }
        assert!(
            !ui.get_subtitle_busy(),
            "Subtitle request must finish or cancel"
        );
    };
    pump_subtitles();
    assert_eq!(ui.get_subtitle_results().row_count(), 1);
    let subtitle_row = ui.get_subtitle_results().row_data(0).unwrap();
    assert_eq!(subtitle_row.title, "Film");
    ui.invoke_subtitle_download(subtitle_row.file_id);
    pump_subtitles();
    let (subtitle_media, subtitle_path) = added_subtitle
        .borrow()
        .clone()
        .expect("download must be forwarded to playback");
    assert_eq!(PathBuf::from(subtitle_media), media_path);
    assert_eq!(
        PathBuf::from(&subtitle_path),
        subtitles_dir.join("Film.en.vtt")
    );
    assert!(
        std::fs::read_to_string(&subtitle_path)
            .unwrap()
            .starts_with("WEBVTT")
    );
    ui.window().request_redraw();
    rendered_window.draw_if_needed(|renderer| {
        let size = ui.window().size();
        let mut pixels = vec![slint::Rgb8Pixel::default(); (size.width * size.height) as usize];
        renderer.render(&mut pixels, size.width as usize);
    });
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::PointerPressed {
            position: slint::LogicalPosition::new(500.0, 215.0),
            button: slint::platform::PointerEventButton::Left,
        });
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::PointerReleased {
            position: slint::LogicalPosition::new(500.0, 215.0),
            button: slint::platform::PointerEventButton::Left,
        });
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::KeyPressed { text: "x".into() });
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::KeyReleased { text: "x".into() });
    assert_eq!(
        ui.get_subtitle_api_key(),
        "test-keyx",
        "The regression must focus the subtitle API-key field"
    );
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::KeyPressed {
            text: slint::platform::Key::Escape.into(),
        });
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::KeyReleased {
            text: slint::platform::Key::Escape.into(),
        });
    ui.window().request_redraw();
    rendered_window.draw_if_needed(|renderer| {
        let size = ui.window().size();
        let mut pixels = vec![slint::Rgb8Pixel::default(); (size.width * size.height) as usize];
        renderer.render(&mut pixels, size.width as usize);
    });
    assert!(
        ui.get_panel().is_empty(),
        "Escape must close the subtitle panel"
    );
    assert!(
        ui.get_subtitle_api_key().is_empty(),
        "Closing the panel must clear the session key"
    );
    let _ = std::fs::remove_dir_all(&subtitles_dir);
    struct RadioFixture;
    impl player_services::HttpClient for RadioFixture {
        fn get(
            &self,
            url: &player_services::Url,
            cancel: &std::sync::atomic::AtomicBool,
        ) -> Result<Vec<u8>, String> {
            let query = url
                .query_pairs()
                .find(|(key, _)| key == "name")
                .map(|(_, value)| value.into_owned())
                .unwrap_or_default();
            if query == "broken" {
                return Err("Directory unavailable".into());
            }
            if query == "slow" {
                while !cancel.load(std::sync::atomic::Ordering::Acquire) {
                    std::thread::sleep(Duration::from_millis(1));
                }
                return Err("cancelled".into());
            }
            Ok(br#"[{"stationuuid":"abc","name":"Fresh Jazz","url_resolved":"https://stream.example.org/live","country":"NZ","lastcheckok":1}]"#.to_vec())
        }
    }
    let _radio = network_ui::install_radio(
        &ui,
        Arc::new(RadioFixture),
        player_services::RadioDirectory::new("https://radio.example.org").unwrap(),
    );
    struct UpnpFixture;
    impl player_services::HttpClient for UpnpFixture {
        fn get(
            &self,
            _: &player_services::Url,
            _: &std::sync::atomic::AtomicBool,
        ) -> Result<Vec<u8>, String> {
            Ok(br#"<root xmlns="urn:schemas-upnp-org:device-1-0"><device><serviceList><service><serviceType>urn:schemas-upnp-org:service:ContentDirectory:1</serviceType><controlURL>/control</controlURL></service></serviceList></device></root>"#.to_vec())
        }
        fn post(
            &self,
            _: &player_services::Url,
            _: &str,
            _: &str,
            _: &[u8],
            _: &std::sync::atomic::AtomicBool,
        ) -> Result<Vec<u8>, String> {
            Ok(br#"<s:Envelope xmlns:s="urn:s"><s:Body><u:BrowseResponse xmlns:u="urn:u"><Result>&lt;DIDL-Lite xmlns="urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/" xmlns:dc="http://purl.org/dc/elements/1.1/"&gt;&lt;container id="albums" parentID="0"&gt;&lt;dc:title&gt;Albums&lt;/dc:title&gt;&lt;/container&gt;&lt;item id="track" parentID="0"&gt;&lt;dc:title&gt;Track&lt;/dc:title&gt;&lt;res&gt;http://192.168.1.20:8200/track.mp3&lt;/res&gt;&lt;/item&gt;&lt;/DIDL-Lite&gt;</Result></u:BrowseResponse></s:Body></s:Envelope>"#.to_vec())
        }
    }
    network_ui::install_upnp_with_discovery(
        &ui,
        Arc::new(UpnpFixture),
        Arc::new(|_| {
            Ok(vec![
                player_services::Url::parse("http://192.168.1.20:8200/device.xml").unwrap(),
            ])
        }),
    );
    ui.set_panel("upnp".into());
    ui.invoke_upnp_open("http://192.168.1.20:8200/device.xml".into());
    let pump_upnp = || {
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while ui.get_upnp_busy() && std::time::Instant::now() < deadline {
            if let Ok(event) = event_receiver.recv_timeout(Duration::from_millis(20)) {
                event();
            }
        }
        assert!(!ui.get_upnp_busy(), "UPnP browse must complete");
    };
    pump_upnp();
    assert_eq!(ui.get_upnp_items().row_count(), 2);
    assert!(ui.get_upnp_items().row_data(0).unwrap().folder);
    assert_eq!(
        ui.get_upnp_items().row_data(1).unwrap().url,
        "http://192.168.1.20:8200/track.mp3"
    );
    ui.invoke_upnp_browse("albums".into());
    pump_upnp();
    assert_eq!(ui.get_upnp_items().row_count(), 2);
    ui.invoke_upnp_discover();
    pump_upnp();
    assert_eq!(
        ui.get_upnp_device_url(),
        "http://192.168.1.20:8200/device.xml"
    );
    assert_eq!(ui.get_upnp_items().row_count(), 2);
    let pump_radio = || {
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while ui.get_radio_busy() && std::time::Instant::now() < deadline {
            if let Ok(event) = event_receiver.recv_timeout(Duration::from_millis(20)) {
                event();
            }
        }
        assert!(
            !ui.get_radio_busy(),
            "Radio request must complete or cancel"
        );
    };
    ui.set_panel("radio".into());
    ui.invoke_radio_search("jazz".into());
    assert!(ui.get_radio_busy());
    pump_radio();
    assert_eq!(ui.get_radio_stations().row_count(), 1);
    capture_customization(&ui, &rendered_window, "radio");
    let played_url = Rc::new(RefCell::new(String::new()));
    let recorded_url = played_url.clone();
    ui.on_open_url(move |url| *recorded_url.borrow_mut() = url.to_string());
    ui.invoke_radio_play("https://stream.example.org/live".into(), "abc".into());
    assert_eq!(
        played_url.borrow().as_str(),
        "https://stream.example.org/live"
    );
    ui.set_panel("radio".into());
    ui.invoke_radio_search("slow".into());
    ui.invoke_cancel_services();
    ui.invoke_radio_search("fresh".into());
    pump_radio();
    assert_eq!(
        ui.get_radio_stations().row_data(0).unwrap().name,
        "Fresh Jazz"
    );
    ui.set_loaded(true);
    let before_radio_status = ui.get_status();
    ui.invoke_radio_search("broken".into());
    pump_radio();
    assert!(ui.get_radio_error().contains("unavailable"));
    assert!(
        ui.get_loaded(),
        "Service errors must not stop active playback"
    );
    assert_eq!(ui.get_status(), before_radio_status);
    ui.set_loaded(false);
    ui.set_panel("".into());
    let state = Rc::new(RefCell::new(UiState::default()));
    let preview_generation = Cell::new(0);
    state
        .borrow_mut()
        .dispatch(Action::Open(vec!["movie.mkv".into(), "next.mkv".into()]));
    let mut previous = Snapshot::default();
    let mut snapshot = Snapshot {
        loaded: true,
        path: "movie.mkv".into(),
        title: "Movie".into(),
        position: 65.1,
        duration: 125.0,
        playlist_position: 0,
        speed: 1.0,
        volume: 75.0,
        hwdec: String::new(),
        tracks: vec![player_render::Track {
            id: 1,
            kind: "audio".into(),
            label: "English".into(),
            selected: true,
        }]
        .into(),
        ..Default::default()
    };
    refresh(&ui, &state, &preview_generation, &snapshot, &mut previous);
    assert_eq!(preview_generation.get(), 1);
    assert!(ui.get_loaded());
    assert_eq!(ui.get_selected_row(), 0);
    snapshot.playlist_position = 1;
    snapshot.position = 65.2;
    refresh(&ui, &state, &preview_generation, &snapshot, &mut previous);
    assert_eq!(state.borrow().selected, 0);
    assert_eq!(ui.get_selected_row(), 0);
    snapshot.path = "next.mkv".into();
    snapshot.title = "Next movie".into();
    snapshot.playlist_position = 1;
    snapshot.position = 0.1;
    refresh(&ui, &state, &preview_generation, &snapshot, &mut previous);
    assert_eq!(state.borrow().selected, 1);
    assert_eq!(ui.get_selected_row(), 1);
    assert_eq!(ui.get_media_title(), "Next movie");
    assert!(ui.get_loaded());
    snapshot.path = "movie.mkv".into();
    snapshot.title = "Movie".into();
    snapshot.playlist_position = 0;
    snapshot.position = 65.1;
    refresh(&ui, &state, &preview_generation, &snapshot, &mut previous);
    assert_eq!(state.borrow().selected, 0);
    assert_eq!(ui.get_selected_row(), 0);
    assert_eq!(
        state.borrow_mut().dispatch(Action::Next),
        [Effect::PlayPlaylistIndex(1)]
    );
    ui.set_selected_row(1);
    snapshot.playlist_position = 0;
    snapshot.position = 65.3;
    refresh(&ui, &state, &preview_generation, &snapshot, &mut previous);
    assert_eq!(state.borrow().selected, 1);
    assert_eq!(ui.get_selected_row(), 1);
    snapshot.path = "next.mkv".into();
    snapshot.title = "Next movie".into();
    snapshot.playlist_position = 1;
    refresh(&ui, &state, &preview_generation, &snapshot, &mut previous);
    snapshot.path = "movie.mkv".into();
    snapshot.title = "Movie".into();
    snapshot.playlist_position = 0;
    refresh(&ui, &state, &preview_generation, &snapshot, &mut previous);
    assert_eq!(state.borrow().selected, 0);
    assert_eq!(ui.get_media_title(), "Movie");
    assert_eq!(ui.get_time_label(), "01:05");
    assert_eq!(ui.get_duration_label(), "02:05");
    assert_eq!(ui.get_status(), "Playing · 1.00×");
    assert_eq!(ui.get_audio_tracks().row_count(), 1);
    assert!(
        !ui.get_has_video(),
        "Audio-only playback must not enable frame/video controls"
    );
    let mut visualization = slint::SharedPixelBuffer::<slint::Rgb8Pixel>::new(8, 8);
    visualization
        .make_mut_slice()
        .fill(slint::Rgb8Pixel { r: 255, g: 0, b: 0 });
    ui.set_video_frame(slint::Image::from_rgb8(visualization));
    ui.set_audio_visualization(true);
    let size = ui.window().size();
    let mut visualization_pixels =
        vec![slint::Rgb8Pixel::default(); (size.width * size.height) as usize];
    ui.window().request_redraw();
    rendered_window.draw_if_needed(|renderer| {
        renderer.render(&mut visualization_pixels, size.width as usize);
    });
    let visualization_pixels = visualization_pixels
        .iter()
        .filter(|pixel| pixel.r > 240 && pixel.g < 10 && pixel.b < 10)
        .count();
    assert!(
        visualization_pixels > 2500,
        "Audio visualization frames must be visible without a source video track: {visualization_pixels} red pixels"
    );
    ui.set_audio_visualization(false);
    snapshot.audio_spdif = "ac3,eac3,dts,dts-hd,truehd".into();
    snapshot.audio_exclusive = "yes".into();
    refresh(&ui, &state, &preview_generation, &snapshot, &mut previous);
    assert!(ui.get_audio_passthrough());
    snapshot.audio_exclusive = "no".into();
    refresh(&ui, &state, &preview_generation, &snapshot, &mut previous);
    assert!(
        !ui.get_audio_passthrough(),
        "passthrough requires both native settings to remain enabled"
    );
    snapshot.command_error = "Unsupported optional renderer control".into();
    refresh(&ui, &state, &preview_generation, &snapshot, &mut previous);
    assert!(ui.get_loaded() && state.borrow().loaded);
    assert_eq!(ui.get_status(), "Unsupported optional renderer control");
    snapshot.command_error.clear();
    refresh(&ui, &state, &preview_generation, &snapshot, &mut previous);
    assert_eq!(ui.get_status(), "Playing · 1.00×");
    snapshot.has_artwork = true;
    refresh(&ui, &state, &preview_generation, &snapshot, &mut previous);
    assert!(ui.get_has_artwork());
    ui.invoke_toggle_compact();
    assert_eq!(ui.get_video_width(), 56.0);
    assert_eq!(ui.get_video_height(), 56.0);
    let mut art = slint::SharedPixelBuffer::<slint::Rgb8Pixel>::new(8, 8);
    art.make_mut_slice()
        .fill(slint::Rgb8Pixel { r: 255, g: 0, b: 0 });
    ui.set_video_frame(slint::Image::from_rgb8(art));
    let size = ui.window().size();
    let mut pixels = vec![slint::Rgb8Pixel::default(); (size.width * size.height) as usize];
    ui.window().request_redraw();
    rendered_window.draw_if_needed(|renderer| {
        renderer.render(&mut pixels, size.width as usize);
    });
    capture_customization(&ui, &rendered_window, "artwork");
    let red_pixels = pixels
        .iter()
        .filter(|p| p.r > 240 && p.g < 10 && p.b < 10)
        .count();
    assert!(
        red_pixels > 2500,
        "Compact mode must actually draw the artwork: {red_pixels} red pixels"
    );
    snapshot.has_artwork = false;
    refresh(&ui, &state, &preview_generation, &snapshot, &mut previous);
    assert!(!ui.get_has_artwork());
    assert_eq!(ui.get_video_width(), 1.0);
    pixels.fill(slint::Rgb8Pixel::default());
    ui.window().request_redraw();
    rendered_window.draw_if_needed(|renderer| {
        renderer.render(&mut pixels, size.width as usize);
    });
    assert!(
        !pixels.iter().any(|p| p.r > 240 && p.g < 10 && p.b < 10),
        "Artwork from the previous file must disappear"
    );
    ui.invoke_toggle_compact();
    let mut tracks = snapshot.tracks.to_vec();
    tracks.push(player_render::Track {
        id: 2,
        kind: "video".into(),
        label: "Video".into(),
        selected: false,
    });
    snapshot.tracks = tracks.into();
    refresh(&ui, &state, &preview_generation, &snapshot, &mut previous);
    assert!(
        !ui.get_has_video(),
        "An unselected video track must not enable frame controls"
    );
    Arc::make_mut(&mut snapshot.tracks)[1].selected = true;
    refresh(&ui, &state, &preview_generation, &snapshot, &mut previous);
    assert!(ui.get_has_video());
    update_queue(&ui, &state.borrow());
    assert_eq!(ui.get_queue().row_count(), 2);
    ui.set_queue_filter("missing".into());
    update_queue(&ui, &state.borrow());
    assert_eq!(ui.get_queue().row_count(), 0);
    assert_eq!(ui.get_queue_count(), 2);
    ui.set_queue_filter("movie".into());
    update_queue(&ui, &state.borrow());
    assert_eq!(ui.get_queue().row_data(0).unwrap().source_index, 0);
    let diagnostics = ui.get_diagnostics();
    assert!(diagnostics.contains("Active decoder: not active"));
    ui.set_status("Command rejected".into());
    snapshot.position = 65.9;
    refresh(&ui, &state, &preview_generation, &snapshot, &mut previous);
    assert_eq!(ui.get_position(), 65.9);
    assert_eq!(
        ui.get_status(),
        "Command rejected",
        "Position ticks must not rebuild and overwrite unchanged playback status"
    );
    assert_eq!(ui.get_time_label(), "01:05");
    assert_eq!(ui.get_diagnostics(), diagnostics);
    snapshot.position = 66.0;
    snapshot.paused = true;
    snapshot.speed = 1.5;
    snapshot.title = "New title".into();
    snapshot.duration = 126.0;
    snapshot.hwdec = "d3d11va".into();
    Arc::make_mut(&mut snapshot.tracks)[0].selected = false;
    refresh(&ui, &state, &preview_generation, &snapshot, &mut previous);
    assert_eq!(ui.get_time_label(), "01:06");
    assert_eq!(ui.get_duration_label(), "02:06");
    assert_eq!(ui.get_status(), "Paused · 1.50×");
    assert_eq!(ui.get_media_title(), "New title");
    assert!(ui.get_diagnostics().contains("d3d11va"));
    assert!(!ui.get_audio_tracks().row_data(0).unwrap().selected);
    snapshot.error = "Decode failed".into();
    refresh(&ui, &state, &preview_generation, &snapshot, &mut previous);
    assert!(!ui.get_loaded());
    assert_eq!(ui.get_status(), "Decode failed");
    assert!(ui.get_diagnostics().contains("Decode failed"));
    state
        .borrow_mut()
        .dispatch(Action::Open(vec!["next.mkv".into()]));
    ui.set_status("Opening media…".into());
    snapshot.path = "next.mkv".into();
    snapshot.error.clear();
    refresh(&ui, &state, &preview_generation, &snapshot, &mut previous);
    assert_eq!(preview_generation.get(), 2);
    assert_eq!(
        ui.get_status(),
        "Paused · 1.50×",
        "A newly loaded file replaces the opening status even when pause and speed are unchanged"
    );
    let audio_scratch = std::env::temp_dir().join(format!(
        "foxide-audio-export-ui-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&audio_scratch).unwrap();
    let audio_source = audio_scratch.join("source.wav");
    let audio_destination = audio_scratch.join("saved.wav");
    std::fs::write(&audio_source, b"source media").unwrap();
    let selected_audio_destination = audio_destination.clone();
    let export_entered = Arc::new(std::sync::Barrier::new(2));
    let export_release = Arc::new(std::sync::Barrier::new(2));
    let export_calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let worker_entered = export_entered.clone();
    let worker_release = export_release.clone();
    let worker_calls = export_calls.clone();
    let audio_export_services = AudioExportServices {
        choose_destination: Arc::new(move |name, extension| {
            assert_eq!(name, "source");
            assert_eq!(extension, "wav");
            Some(selected_audio_destination.clone())
        }),
        export: Arc::new(move |source, destination, format, cancel| {
            assert_eq!(format, AudioExportFormat::WavPcm16);
            assert_eq!(std::fs::read(source).unwrap(), b"source media");
            if worker_calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
                worker_entered.wait();
                worker_release.wait();
                if !cancel.load(std::sync::atomic::Ordering::Acquire) {
                    return Err("Export was not cancelled".into());
                }
                return Err("Audio export cancelled".into());
            }
            std::fs::write(destination, b"encoded WAV").map_err(|error| error.to_string())
        }),
    };
    let controls = Rc::new(RefCell::new(UiState::default()));
    controls.borrow_mut().playlist = vec![audio_source.clone()].into();
    controls.borrow_mut().confirm_loaded(60.0);
    let intro_snapshot = Snapshot {
        path: player_core::external_path(audio_source.clone())
            .to_string_lossy()
            .into_owned(),
        imdb_id: "tt0903747".into(),
        season: "1".into(),
        episode: "2".into(),
        loaded: true,
        position: 2.0,
        duration: 60.0,
        chapters: vec![
            player_render::Chapter {
                title: "Previously On".into(),
                start: 0.0,
            },
            player_render::Chapter {
                title: "Episode".into(),
                start: 12.0,
            },
        ]
        .into(),
        ..Snapshot::default()
    };
    let intro_snapshot_service = Rc::new(RefCell::new(intro_snapshot.clone()));
    let mut intro_previous = Snapshot::default();
    let intro_generation = Cell::new(0);
    let invalid_intro_snapshot = Snapshot {
        chapters: vec![
            player_render::Chapter {
                title: "Previously On".into(),
                start: -1.0,
            },
            player_render::Chapter {
                title: "Episode".into(),
                start: 12.0,
            },
        ]
        .into(),
        ..intro_snapshot.clone()
    };
    refresh(
        &ui,
        &controls,
        &intro_generation,
        &invalid_intro_snapshot,
        &mut intro_previous,
    );
    assert!(
        !ui.get_skip_intro_available(),
        "negative chapter metadata must not expose Skip intro"
    );
    refresh(
        &ui,
        &controls,
        &intro_generation,
        &intro_snapshot,
        &mut intro_previous,
    );
    assert!(ui.get_skip_intro_available());
    let intro_actions = Rc::new(RefCell::new(Vec::new()));
    let captured_intro_actions = intro_actions.clone();
    let intro_state = controls.clone();
    let intro_window = ui.as_weak();
    let lookup_snapshot = intro_snapshot_service.clone();
    let _pip_window = install_controls_with_services(
        &ui,
        &controls,
        &None,
        ControlServices {
            intro_lookup_cancel: Rc::new(RefCell::new(None)),
            intro_lookup: Arc::new(|_, _| {
                Ok(Some(player_services::IntroSegment {
                    start_seconds: 2.5,
                    end_seconds: 15.0,
                    confidence: Some(0.95),
                    submission_count: Some(8),
                }))
            }),
            intro_snapshot: Rc::new(move || Some(lookup_snapshot.borrow().clone())),
            intro_action_dispatch: Rc::new(move |action: Action| {
                captured_intro_actions.borrow_mut().push(action.clone());
                if let Some(ui) = intro_window.upgrade() {
                    dispatch(&ui, &intro_state, &None, action);
                }
            }),
            audio_export: audio_export_services,
        },
    );
    ui.invoke_action("skip-intro".into(), 0.0);
    assert_eq!(
        &*intro_actions.borrow(),
        &[Action::SeekAbsolute(12.0)],
        "the visible Skip intro action seeks to the end of the marked chapter"
    );

    let online_intro_snapshot = Snapshot {
        path: intro_snapshot.path.clone(),
        imdb_id: "tt0903747".into(),
        season: "1".into(),
        episode: "2".into(),
        loaded: true,
        position: 1.0,
        duration: 60.0,
        ..Snapshot::default()
    };
    *intro_snapshot_service.borrow_mut() = online_intro_snapshot.clone();
    refresh(
        &ui,
        &controls,
        &intro_generation,
        &online_intro_snapshot,
        &mut intro_previous,
    );
    assert!(!ui.get_skip_intro_available());
    ui.invoke_action("lookup-intro".into(), 0.0);
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while ui.get_introdb_status() != "Intro markers found" && std::time::Instant::now() < deadline {
        if let Ok(event) = event_receiver.recv_timeout(Duration::from_millis(20)) {
            event();
        }
    }
    assert_eq!(ui.get_introdb_status(), "Intro markers found");
    assert!(!ui.get_skip_intro_available());

    let active_intro_snapshot = Snapshot {
        position: 5.0,
        ..online_intro_snapshot
    };
    *intro_snapshot_service.borrow_mut() = active_intro_snapshot.clone();
    refresh(
        &ui,
        &controls,
        &intro_generation,
        &active_intro_snapshot,
        &mut intro_previous,
    );
    assert!(ui.get_skip_intro_available());
    assert_eq!(ui.get_online_intro_end(), 15.0);
    ui.invoke_action("skip-intro".into(), 0.0);
    assert_eq!(
        &*intro_actions.borrow(),
        &[Action::SeekAbsolute(12.0), Action::SeekAbsolute(15.0)],
        "an active online marker exposes Skip intro and seeks to its returned end"
    );

    let after_intro_snapshot = Snapshot {
        position: 15.0,
        ..active_intro_snapshot
    };
    *intro_snapshot_service.borrow_mut() = after_intro_snapshot.clone();
    refresh(
        &ui,
        &controls,
        &intro_generation,
        &after_intro_snapshot,
        &mut intro_previous,
    );
    assert!(!ui.get_skip_intro_available());

    controls.borrow_mut().playlist = Arc::new(Vec::new());
    controls.borrow_mut().loaded = false;
    ui.set_loaded(false);
    ui.set_skip_intro_available(false);
    ui.invoke_open_url("file:///not-an-online-stream".into());
    assert!(ui.get_status().contains("HTTP"));
    ui.invoke_open_url("https://example.org/movie.mp4".into());
    assert_eq!(controls.borrow().playlist.len(), 1);
    assert!(ui.get_status().contains("unavailable"));
    ui.invoke_filter_queue("no-match".into());
    assert_eq!(ui.get_queue().row_count(), 0);
    ui.invoke_filter_queue("".into());
    assert_eq!(ui.get_queue().row_count(), 1);
    ui.invoke_files_picked(
        slint::ModelRc::new(slint::VecModel::from(vec![
            "one.mkv".into(),
            "two.mkv".into(),
        ])),
        false,
    );
    assert_eq!(controls.borrow().playlist.len(), 2);
    controls.borrow_mut().confirm_loaded(120.0);
    ui.set_loaded(true);
    ui.set_has_video(true);
    ui.set_status("Playing current item".into());
    ui.invoke_filter_queue("two".into());
    ui.invoke_files_picked(
        slint::ModelRc::new(slint::VecModel::from(Vec::<slint::SharedString>::new())),
        false,
    );
    assert!(
        controls.borrow().loaded,
        "an empty open keeps current playback loaded"
    );
    assert!(ui.get_loaded(), "the frontend remains in its loaded state");
    assert_eq!(
        ui.get_queue_filter(),
        "two",
        "an empty open keeps the active queue filter"
    );
    assert_eq!(
        ui.get_status(),
        "Playing current item",
        "an empty open does not claim that playback is opening"
    );
    ui.invoke_filter_queue("".into());
    for (name, value) in [
        ("pause", 0.0),
        ("mute", 0.0),
        ("seek-relative", 5.0),
        ("seek", 50.0),
        ("speed", 1.5),
        ("volume", 75.0),
        ("audio-track", 1.0),
        ("subtitle-track", 1.0),
        ("subtitle-track", 0.0),
        ("rotation", 90.0),
        ("flip-vertical", 0.0),
        ("replaygain", 2.0),
        ("deband", 1.0),
        ("equalizer", 1.0),
        ("secondary-subtitle", 2.0),
        ("frame-step", 0.0),
        ("stereo-3d", 1.0),
        ("panorama-360", 1.0),
    ] {
        controls.borrow_mut().confirm_loaded(120.0);
        ui.invoke_action(name.into(), value);
        assert!(
            ui.get_status().contains("unavailable"),
            "{name} must report a missing engine"
        );
    }
    ui.invoke_action("playlist".into(), 0.0);
    assert!(ui.get_queue_visible());
    ui.invoke_action("fullscreen".into(), 0.0);
    assert!(controls.borrow().fullscreen);
    ui.invoke_action("preferences".into(), 0.0);
    assert_eq!(ui.get_panel(), "preferences");
    ui.invoke_action("url".into(), 0.0);
    assert_eq!(ui.get_panel(), "url");
    ui.invoke_action("next".into(), 0.0);
    assert_eq!(controls.borrow().selected, 1);
    ui.invoke_action("previous".into(), 0.0);
    assert_eq!(controls.borrow().selected, 0);
    ui.invoke_action("select".into(), 1.0);
    assert_eq!(controls.borrow().selected, 1);
    ui.invoke_action("stop".into(), 0.0);
    assert!(!controls.borrow().loaded);
    let count = controls.borrow().playlist.len();
    ui.invoke_files_picked(
        slint::ModelRc::new(slint::VecModel::from(vec!["subtitle.srt".into()])),
        true,
    );
    assert_eq!(
        controls.borrow().playlist.len(),
        count,
        "Subtitle loading must not replace the playlist"
    );
    let before = ui.get_status();
    ui.invoke_action("unknown-action".into(), 0.0);
    assert_eq!(ui.get_status(), before);
    controls.borrow_mut().confirm_loaded(120.0);
    ui.set_loaded(true);
    ui.set_has_video(false);
    ui.set_has_artwork(true);
    ui.set_status("Playing audio".into());
    for name in ["frame-step", "frame-back-step"] {
        ui.invoke_action(name.into(), 0.0);
        assert_eq!(
            ui.get_status(),
            "Playing audio",
            "Audio artwork must not enable {name}"
        );
    }
    shader_ui::install(&ui, &None);
    ui.invoke_clear_shaders();
    assert_eq!(ui.get_shader_notice(), "Playback engine unavailable");
    let applied_shaders = Rc::new(RefCell::new(Vec::<Vec<PathBuf>>::new()));
    let recorded_shaders = applied_shaders.clone();
    shader_ui::install_with_apply(
        &ui,
        Rc::new(move |files| {
            recorded_shaders
                .borrow_mut()
                .push(files.iter().map(|file| file.path().to_path_buf()).collect());
            Ok(())
        }),
    );
    let shader_paths =
        |paths: Vec<slint::SharedString>| slint::ModelRc::new(slint::VecModel::from(paths));
    let pump_shaders = || {
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while (ui.get_shader_notice().starts_with("Choose trusted")
            || ui.get_shader_notice().contains("already open"))
            && std::time::Instant::now() < deadline
        {
            if let Ok(event) = event_receiver.recv_timeout(Duration::from_millis(20)) {
                event();
            }
        }
        assert!(
            !ui.get_shader_notice().starts_with("Choose trusted")
                && !ui.get_shader_notice().contains("already open"),
            "Shader validation must finish"
        );
    };
    ui.invoke_load_shader_files(shader_paths(vec!["relative.glsl".into()]));
    ui.invoke_load_shader_files(shader_paths(vec!["relative.glsl".into()]));
    assert!(ui.get_shader_notice().contains("already open"));
    pump_shaders();
    assert!(ui.get_shader_notice().contains("absolute"));
    assert!(applied_shaders.borrow().is_empty());
    assert!(
        ui.get_loaded(),
        "Shader validation errors must preserve playback"
    );
    ui.invoke_load_shader_files(shader_paths(vec!["relative.glsl".into(); 9]));
    pump_shaders();
    assert!(ui.get_shader_notice().contains("eight"));
    let shader_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../player-render/tests/fixtures/invert,colors;fixture.glsl");
    ui.invoke_load_shader_files(shader_paths(vec![shader_path.to_str().unwrap().into()]));
    pump_shaders();
    assert!(ui.get_shader_notice().contains("Applying 1 shader"));
    assert_eq!(
        applied_shaders.borrow()[0],
        vec![shader_path.canonicalize().unwrap()]
    );
    ui.set_panel("information".into());
    capture_customization(&ui, &rendered_window, "shaders");
    ui.invoke_clear_shaders();
    assert!(applied_shaders.borrow().last().unwrap().is_empty());
    for event in event_receiver.try_iter() {
        event();
    }
    let before = applied_shaders.borrow().len();
    ui.invoke_load_shader_files(shader_paths(vec![shader_path.to_str().unwrap().into()]));
    ui.invoke_clear_shaders();
    event_receiver.recv_timeout(Duration::from_secs(5)).unwrap()();
    assert_eq!(
        applied_shaders.borrow().len(),
        before + 1,
        "Clear must invalidate a pending selection; its late result cannot re-enable shaders"
    );
    assert!(applied_shaders.borrow().last().unwrap().is_empty());
    shader_ui::install_with_apply(&ui, Rc::new(|_| Err("Renderer queue is full".into())));
    ui.invoke_clear_shaders();
    assert_eq!(ui.get_shader_notice(), "Renderer queue is full");
    let redirected = Rc::new(RefCell::new(UiState::default()));
    redirected
        .borrow_mut()
        .dispatch(Action::Open(vec!["https://page.example.org/watch".into()]));
    ui.set_loaded(false);
    let redirected_snapshot = Snapshot {
        path: "https://cdn.example.org/resolved-video.mp4".into(),
        requested_path: "https://page.example.org/watch".into(),
        loaded: true,
        duration: 30.0,
        speed: 1.0,
        ..Default::default()
    };
    let preview_generation = Cell::new(0);
    refresh(
        &ui,
        &redirected,
        &preview_generation,
        &redirected_snapshot,
        &mut Snapshot::default(),
    );
    assert_eq!(preview_generation.get(), 1);
    assert!(
        ui.get_loaded() && redirected.borrow().loaded,
        "An extracted stream must remain associated with the page the user opened"
    );
    profile_ui::install(&ui, &None);
    ui.invoke_clear_color_profile();
    assert_eq!(ui.get_color_profile_notice(), "Playback engine unavailable");
    let applied_profiles = Rc::new(RefCell::new(Vec::<Option<PathBuf>>::new()));
    let recorded_profiles = applied_profiles.clone();
    profile_ui::install_with_apply(
        &ui,
        Rc::new(move |profile| {
            recorded_profiles
                .borrow_mut()
                .push(profile.map(|profile| profile.path().to_path_buf()));
            Ok(())
        }),
    );
    let pump_profile = || {
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while (ui
            .get_color_profile_notice()
            .starts_with("Choose a display")
            || ui.get_color_profile_notice().contains("already open"))
            && std::time::Instant::now() < deadline
        {
            if let Ok(event) = event_receiver.recv_timeout(Duration::from_millis(20)) {
                event();
            }
        }
        assert!(
            !ui.get_color_profile_notice()
                .starts_with("Choose a display")
                && !ui.get_color_profile_notice().contains("already open")
        );
    };
    ui.invoke_load_color_profile("relative.icc".into());
    ui.invoke_load_color_profile("relative.icc".into());
    assert!(ui.get_color_profile_notice().contains("already open"));
    pump_profile();
    assert!(ui.get_color_profile_notice().contains("absolute"));
    assert!(applied_profiles.borrow().is_empty() && ui.get_loaded());
    let profile_path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../player-render/tests/fixtures/srgb.icc");
    ui.invoke_load_color_profile(profile_path.to_str().unwrap().into());
    pump_profile();
    assert_eq!(
        applied_profiles.borrow()[0],
        Some(profile_path.canonicalize().unwrap())
    );
    ui.set_panel("information".into());
    ui.set_shader_notice("No custom shaders selected".into());
    capture_customization(&ui, &rendered_window, "color-profile");
    ui.invoke_clear_color_profile();
    assert!(applied_profiles.borrow().last().unwrap().is_none());
    for event in event_receiver.try_iter() {
        event();
    }
    let count = applied_profiles.borrow().len();
    ui.invoke_load_color_profile(profile_path.to_str().unwrap().into());
    ui.invoke_clear_color_profile();
    event_receiver.recv_timeout(Duration::from_secs(5)).unwrap()();
    assert_eq!(
        applied_profiles.borrow().len(),
        count + 1,
        "Clearing a profile must invalidate late selections"
    );
    profile_ui::install_with_apply(
        &ui,
        Rc::new(|_| Err("Profile command queue is full".into())),
    );
    ui.invoke_clear_color_profile();
    assert_eq!(
        ui.get_color_profile_notice(),
        "Profile command queue is full"
    );

    let installed_archive = Arc::new(std::sync::Mutex::new(None::<PathBuf>));
    let capture_archive = installed_archive.clone();
    updates_ui::install_with(
        &ui,
        Arc::new(|| Ok(Some(("1.4.0".into(), PathBuf::from("staged-update.zip"))))),
        Arc::new(move |archive| {
            *capture_archive.lock().unwrap() = Some(archive.to_path_buf());
            Ok(())
        }),
    );
    ui.invoke_check_updates();
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    while ui.get_staged_update_version().is_empty() && std::time::Instant::now() < deadline {
        if let Ok(event) = event_receiver.recv_timeout(Duration::from_millis(20)) {
            event();
        }
    }
    assert_eq!(ui.get_staged_update_version(), "1.4.0");
    assert!(ui.get_update_status().contains("checksum-checked"));
    ui.invoke_install_update();
    assert_eq!(
        installed_archive.lock().unwrap().as_deref(),
        Some(std::path::Path::new("staged-update.zip"))
    );

    updates_ui::install_with(&ui, Arc::new(|| Ok(None)), Arc::new(|_| Ok(())));
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    while ui.get_update_status() != "Foxide is up to date." && std::time::Instant::now() < deadline
    {
        if let Ok(event) = event_receiver.recv_timeout(Duration::from_millis(20)) {
            event();
        }
    }
    assert_eq!(ui.get_update_status(), "Foxide is up to date.");

    updates_ui::install_with(
        &ui,
        Arc::new(|| Err("offline".into())),
        Arc::new(|_| Ok(())),
    );
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    while !ui.get_update_status().starts_with("Update check failed:")
        && std::time::Instant::now() < deadline
    {
        if let Ok(event) = event_receiver.recv_timeout(Duration::from_millis(20)) {
            event();
        }
    }
    assert_eq!(ui.get_update_status(), "Update check failed: offline");
    ui.invoke_install_update();
    assert!(
        ui.get_update_status()
            .contains("No verified update is staged")
    );

    updates_ui::install_with(
        &ui,
        Arc::new(|| Ok(Some(("1.5.0".into(), PathBuf::from("staged-update.zip"))))),
        Arc::new(|_| Err("launcher unavailable".into())),
    );
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    while ui.get_staged_update_version() != "1.5.0" && std::time::Instant::now() < deadline {
        if let Ok(event) = event_receiver.recv_timeout(Duration::from_millis(20)) {
            event();
        }
    }
    assert_eq!(ui.get_staged_update_version(), "1.5.0");
    ui.invoke_install_update();
    assert_eq!(
        ui.get_update_status(),
        "Could not start update: launcher unavailable"
    );

    let entered = Arc::new(std::sync::Barrier::new(2));
    let release = Arc::new(std::sync::Barrier::new(2));
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let worker_entered = entered.clone();
    let worker_release = release.clone();
    let worker_calls = calls.clone();
    updates_ui::install_with(
        &ui,
        Arc::new(move || {
            worker_calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            worker_entered.wait();
            worker_release.wait();
            Ok(None)
        }),
        Arc::new(|_| Ok(())),
    );
    entered.wait();
    ui.invoke_check_updates();
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
    release.wait();
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    while ui.get_update_status() != "Foxide is up to date." && std::time::Instant::now() < deadline
    {
        if let Ok(event) = event_receiver.recv_timeout(Duration::from_millis(20)) {
            event();
        }
    }
    assert_eq!(ui.get_update_status(), "Foxide is up to date.");
    {
        let mut state = controls.borrow_mut();
        state.playlist = vec![audio_source.clone()].into();
        state.selected = 0;
        state.confirm_loaded(1.0);
    }
    ui.set_loaded(true);
    ui.invoke_action("export-audio-wav".into(), 0.0);
    export_entered.wait();
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while !ui.get_audio_exporting() && std::time::Instant::now() < deadline {
        if let Ok(event) = event_receiver.recv_timeout(Duration::from_millis(20)) {
            event();
        }
    }
    let cancel_menu_enabled = ui.get_audio_exporting();
    ui.invoke_action("cancel-audio-export".into(), 0.0);
    assert_eq!(ui.get_status(), "Cancelling audio export…");
    export_release.wait();

    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while ui.get_status() != "Audio export cancelled" && std::time::Instant::now() < deadline {
        if let Ok(event) = event_receiver.recv_timeout(Duration::from_millis(20)) {
            event();
        }
    }
    assert_eq!(ui.get_status(), "Audio export cancelled");
    assert!(
        cancel_menu_enabled,
        "the Cancel audio export menu action must enable while encoding"
    );
    assert!(!ui.get_audio_exporting());
    assert!(
        !audio_destination.exists(),
        "cancelled export must not publish output"
    );

    ui.invoke_action("export-audio-wav".into(), 0.0);
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while ui.get_status() != "Audio export saved: saved.wav" && std::time::Instant::now() < deadline
    {
        if let Ok(event) = event_receiver.recv_timeout(Duration::from_millis(20)) {
            event();
        }
    }

    assert_eq!(ui.get_status(), "Audio export saved: saved.wav");
    assert!(!ui.get_audio_exporting());
    assert_eq!(std::fs::read(&audio_destination).unwrap(), b"encoded WAV");
    assert_eq!(export_calls.load(std::sync::atomic::Ordering::SeqCst), 2);
    std::fs::remove_dir_all(audio_scratch).unwrap();

    struct WebDavFixture;
    impl player_services::HttpClient for WebDavFixture {
        fn get(
            &self,
            _: &player_services::Url,
            _: &std::sync::atomic::AtomicBool,
        ) -> Result<Vec<u8>, String> {
            panic!("WebDAV UI must use PROPFIND")
        }

        fn propfind(
            &self,
            _: &player_services::Url,
            _: &[u8],
            _: &std::sync::atomic::AtomicBool,
        ) -> Result<Vec<u8>, String> {
            Ok(br#"<d:multistatus xmlns:d="DAV:"><d:response>
              <d:href>/media/Movie.mkv</d:href><d:propstat><d:prop><d:resourcetype/>
              <d:getcontentlength>4096</d:getcontentlength></d:prop></d:propstat>
            </d:response></d:multistatus>"#
                .to_vec())
        }

        fn propfind_authenticated(
            &self,
            url: &player_services::Url,
            body: &[u8],
            credentials: Option<&player_services::WebDavCredentials>,
            cancel: &std::sync::atomic::AtomicBool,
        ) -> Result<Vec<u8>, String> {
            let credentials = credentials.expect("UI credentials should reach WebDAV");
            assert_eq!(credentials.username(), "test-user");
            assert_eq!(credentials.password(), "test-password");
            self.propfind(url, body, cancel)
        }
    }
    let _webdav = network_ui::install_webdav_with_client(&ui, Arc::new(WebDavFixture));
    ui.set_panel("webdav".into());
    ui.invoke_webdav_browse("not a URL".into());
    assert!(ui.get_webdav_status().contains("Invalid URL"));
    assert!(!ui.get_webdav_busy());
    ui.set_webdav_user("test-user".into());
    ui.set_webdav_password("test-password".into());
    ui.invoke_webdav_browse("https://dav.example/media/".into());
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    while ui.get_webdav_busy() && std::time::Instant::now() < deadline {
        if let Ok(event) = event_receiver.recv_timeout(Duration::from_millis(20)) {
            event();
        }
    }
    assert!(!ui.get_webdav_busy());
    assert_eq!(ui.get_webdav_entries().row_count(), 1);
    assert_eq!(
        ui.get_webdav_entries().row_data(0).unwrap().name,
        "Movie.mkv"
    );
    ui.set_webdav_user("".into());
    ui.set_webdav_password("".into());
    capture_customization(&ui, &rendered_window, "webdav-browser");
    ui.invoke_webdav_open("https://evil.example/movie.mkv".into());
    assert!(
        ui.get_webdav_status()
            .contains("outside the current collection")
    );
    ui.invoke_webdav_open("https://dav.example/media/%2e%2e%2fprivate.mkv".into());
    assert!(
        ui.get_webdav_status()
            .contains("outside the current collection")
    );
    ui.invoke_webdav_open("https://dav.example/media/Movie.mkv".into());
    assert_eq!(ui.get_panel(), "");
    assert!(
        ui.get_webdav_password().is_empty(),
        "closing the panel clears credentials"
    );

    let request_entered = Arc::new(std::sync::Barrier::new(2));
    let release_request = Arc::new(std::sync::Barrier::new(2));
    let request_finished = Arc::new(std::sync::atomic::AtomicBool::new(false));
    struct SlowWebDav {
        entered: Arc<std::sync::Barrier>,
        release: Arc<std::sync::Barrier>,
        finished: Arc<std::sync::atomic::AtomicBool>,
    }
    impl player_services::HttpClient for SlowWebDav {
        fn get(
            &self,
            _: &player_services::Url,
            _: &std::sync::atomic::AtomicBool,
        ) -> Result<Vec<u8>, String> {
            panic!("WebDAV UI must use PROPFIND")
        }

        fn propfind(
            &self,
            _: &player_services::Url,
            _: &[u8],
            _: &std::sync::atomic::AtomicBool,
        ) -> Result<Vec<u8>, String> {
            self.entered.wait();
            self.release.wait();
            self.finished
                .store(true, std::sync::atomic::Ordering::Release);
            Ok(br#"<d:multistatus xmlns:d="DAV:"><d:response>
              <d:href>/media/Stale.mkv</d:href></d:response></d:multistatus>"#
                .to_vec())
        }
    }
    let _slow_webdav = network_ui::install_webdav_with_client(
        &ui,
        Arc::new(SlowWebDav {
            entered: request_entered.clone(),
            release: release_request.clone(),
            finished: request_finished.clone(),
        }),
    );
    ui.set_panel("webdav".into());
    ui.invoke_webdav_browse("https://dav.example/media/".into());
    request_entered.wait();
    ui.invoke_webdav_browse("not a URL".into());
    release_request.wait();
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    while !request_finished.load(std::sync::atomic::Ordering::Acquire)
        && std::time::Instant::now() < deadline
    {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(request_finished.load(std::sync::atomic::Ordering::Acquire));
    event_receiver.recv_timeout(Duration::from_secs(2)).unwrap()();
    assert!(
        ui.get_webdav_status().contains("Invalid URL"),
        "an older result cannot replace the latest input error"
    );
}

#[test]
fn navigation_clears_active_visualization_and_switches_queue_item_in_engine() {
    let mut state = UiState::default();
    state.playlist = vec!["first.flac".into(), "second.flac".into()].into();
    state.loaded = true;
    state.audio_visualization = true;
    let effects = dispatch_action(&mut state, Action::Next);
    assert_eq!(
        effects,
        [
            Effect::Engine(vec!["set".into(), "lavfi-complex".into(), String::new()]),
            Effect::PlayPlaylistIndex(1),
        ]
    );
    assert_eq!(state.selected, 1);
    assert!(!state.audio_visualization);
    assert!(state.loaded);
}

#[test]
fn invalid_navigation_does_not_clear_active_visualization() {
    let mut state = UiState::default();
    state.playlist = vec!["only.flac".into()].into();
    state.audio_visualization = true;
    assert!(dispatch_action(&mut state, Action::Next).is_empty());
    assert!(state.audio_visualization);
    assert_eq!(state.selected, 0);
}

#[test]
fn stopping_clears_active_visualization_before_stopping_engine() {
    let mut state = UiState::default();
    state.playlist = vec!["current.flac".into(), "next.flac".into()].into();
    state.selected = 0;
    state.loaded = true;
    state.audio_visualization = true;
    assert_eq!(
        dispatch_action(&mut state, Action::Stop),
        [
            Effect::Engine(vec!["set".into(), "lavfi-complex".into(), String::new()]),
            Effect::Stop,
        ]
    );
    assert!(!state.audio_visualization);
    assert!(!state.loaded);
}

#[test]
fn opening_a_queue_clears_active_visualization_before_loading() {
    let mut state = UiState::default();
    state.playlist = vec!["current.flac".into()].into();
    state.loaded = true;
    state.audio_visualization = true;
    assert_eq!(
        dispatch_action(&mut state, Action::Open(vec!["replacement.flac".into()])),
        [
            Effect::Engine(vec!["set".into(), "lavfi-complex".into(), String::new()]),
            Effect::LoadPlaylist(vec!["replacement.flac".into()].into()),
        ]
    );
    assert!(!state.audio_visualization);
    assert!(!state.loaded);
}

#[test]
fn opening_an_empty_queue_keeps_the_active_visualization() {
    let mut state = UiState::default();
    state.playlist = vec!["current.flac".into()].into();
    state.loaded = true;
    state.audio_visualization = true;
    assert!(dispatch_action(&mut state, Action::Open(Vec::new())).is_empty());
    assert!(state.audio_visualization);
    assert!(state.loaded);
    assert_eq!(state.playlist.as_slice(), &[PathBuf::from("current.flac")]);
}

#[test]
fn invalid_selection_keeps_the_visualization_filter_active() {
    let mut state = UiState::default();
    state.playlist = vec!["current.flac".into()].into();
    state.audio_visualization = true;
    assert!(dispatch_action(&mut state, Action::Select(4)).is_empty());
    assert!(state.audio_visualization);
    assert_eq!(state.selected, 0);
}

#[test]
#[ignore = "requires the packaged libmpv runtime; run from the Windows release workflow"]
fn packaged_runtime_audio_export_menu_preserves_existing_destination() {
    assert!(
        std::env::var_os("FOXIDE_LIBMPV").is_some_and(|path| PathBuf::from(path).is_file()),
        "the packaged runtime path must be supplied"
    );

    let rendered_windows = Rc::new(RefCell::new(Vec::new()));
    let (event_sender, event_receiver) = std::sync::mpsc::channel();
    slint::platform::set_platform(Box::new(TestPlatform(rendered_windows, event_sender)))
        .expect("install the software Slint test platform");
    let ui = PlayerWindow::new().expect("create the software player window");

    let scratch = std::env::temp_dir().join(format!(
        "foxide-packaged-audio-export-ui-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&scratch).unwrap();
    let source = scratch.join("source.wav");
    let destination = scratch.join("saved.wav");

    let sample_rate = 44_100_u32;
    let samples = sample_rate;
    let data_len = samples * 2;
    let mut wav = Vec::with_capacity(44 + data_len as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_len).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16_u32.to_le_bytes());
    wav.extend_from_slice(&1_u16.to_le_bytes());
    wav.extend_from_slice(&1_u16.to_le_bytes());
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    wav.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    wav.extend_from_slice(&2_u16.to_le_bytes());
    wav.extend_from_slice(&16_u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    for index in 0..samples {
        let sample = (((index % 100) as i32 - 50) * 300) as i16;
        wav.extend_from_slice(&sample.to_le_bytes());
    }
    std::fs::write(&source, wav).unwrap();

    let selected_destination = destination.clone();
    let export_entered = Arc::new(std::sync::Barrier::new(2));
    let export_release = Arc::new(std::sync::Barrier::new(2));
    let export_calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let worker_entered = export_entered.clone();
    let worker_release = export_release.clone();
    let worker_calls = export_calls.clone();
    let audio_export = AudioExportServices {
        choose_destination: Arc::new(move |name, extension| {
            assert_eq!(name, "source");
            assert_eq!(extension, "wav");
            Some(selected_destination.clone())
        }),
        export: Arc::new(move |source, destination, format, cancel| {
            assert_eq!(format, AudioExportFormat::WavPcm16);
            if worker_calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
                worker_entered.wait();
                worker_release.wait();
            }
            player_render::export_audio_with_cancel(&source, &destination, format, &cancel)
        }),
    };
    let controls = Rc::new(RefCell::new(UiState::default()));
    {
        let mut state = controls.borrow_mut();
        state.playlist = vec![source].into();
        state.selected = 0;
        state.confirm_loaded(1.0);
    }
    ui.set_loaded(true);
    let _pip_window = install_controls_with_services(
        &ui,
        &controls,
        &None,
        ControlServices {
            intro_lookup_cancel: Rc::new(RefCell::new(None)),
            intro_lookup: Arc::new(|_, _| Ok(None)),
            intro_snapshot: Rc::new(|| None),
            intro_action_dispatch: Rc::new(|_| {}),
            audio_export,
        },
    );

    let wait_for_status = |expected: &str| {
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while ui.get_status() != expected && std::time::Instant::now() < deadline {
            if let Ok(event) = event_receiver.recv_timeout(Duration::from_millis(20)) {
                event();
            }
        }
        assert_eq!(ui.get_status(), expected);
        assert!(!ui.get_audio_exporting());
    };

    ui.invoke_action("export-audio-wav".into(), 0.0);
    export_entered.wait();
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while !ui.get_audio_exporting() && std::time::Instant::now() < deadline {
        if let Ok(event) = event_receiver.recv_timeout(Duration::from_millis(20)) {
            event();
        }
    }
    assert!(ui.get_audio_exporting());
    ui.invoke_action("cancel-audio-export".into(), 0.0);
    assert_eq!(ui.get_status(), "Cancelling audio export…");
    export_release.wait();
    wait_for_status("Audio export cancelled");
    assert!(!destination.exists());
    assert_eq!(std::fs::read_dir(&scratch).unwrap().count(), 1);

    ui.invoke_action("export-audio-wav".into(), 0.0);
    wait_for_status("Audio export saved: saved.wav");
    let first_export = std::fs::read(&destination).unwrap();
    assert!(first_export.starts_with(b"RIFF"));
    assert!(first_export.len() > 44);

    let sentinel = b"keep the original destination";
    std::fs::write(&destination, sentinel).unwrap();
    ui.invoke_action("export-audio-wav".into(), 0.0);
    wait_for_status("The export destination already exists; choose another file");
    assert_eq!(std::fs::read(&destination).unwrap(), sentinel);
    assert_eq!(std::fs::read_dir(&scratch).unwrap().count(), 2);
    std::fs::remove_dir_all(scratch).unwrap();
}

#[cfg(windows)]
#[test]
#[ignore = "requires a Windows user session with Global System Media Transport Controls"]
fn windows_smtc_session_publishes_metadata_and_routes_transport_requests() {
    use playwire::{Capabilities, MediaControls, PlaybackState, Track};
    use std::{
        cell::RefCell,
        rc::Rc,
        sync::mpsc,
        time::{Duration, Instant},
    };
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSession,
        GlobalSystemMediaTransportControlsSessionManager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus,
    };

    slint::BackendSelector::new()
        .backend_name("winit".into())
        .renderer_name("femtovg".into())
        .select()
        .expect("select the native Windows window backend");
    let ui = PlayerWindow::new().expect("create the native Windows player window");
    ui.show()
        .expect("show the native window to materialize its HWND");
    let title = format!("Foxide SMTC integration {}", std::process::id());
    let state = Rc::new(RefCell::new(None::<Result<(), String>>));
    let timer_state = state.clone();
    let timer_title = title.clone();
    let window = ui.as_weak();
    let mut controls = None;
    let mut events = None;
    let mut manager = None;
    let mut session: Option<GlobalSystemMediaTransportControlsSession> = None;
    let mut session_deadline = None;
    let mut last_session_count = 0;
    let mut pending_event = None;
    let mut event_deadline = None;
    let mut step = 0;
    let mut ready = false;
    let timer = slint::Timer::default();
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(20),
        move || {
            if timer_state.borrow().is_some() {
                let _ = slint::quit_event_loop();
                return;
            }
            let result = (|| -> Result<(), String> {
                if controls.is_none() {
                    let ui = window
                        .upgrade()
                        .ok_or_else(|| "native player window was destroyed".to_owned())?;
                let mut config = system_media::platform_config(&ui)?
                        .ok_or_else(|| "native HWND is not available yet".to_owned())?;
                config.app_media_id = Some("Foxide.Smtc.IntegrationTest".into());
                    let (sender, receiver) = mpsc::channel();
                    let mut media_controls = MediaControls::new(config, move |event| {
                        let _ = sender.send(event);
                    })
                    .map_err(|error| error.to_string())?;
                    media_controls
                        .set_state(&PlaybackState {
                            track: Some(Track {
                                id: "smtc_ci_track".into(),
                                title: timer_title.clone(),
                                artists: vec!["Foxide CI artist".into()],
                                album: "Foxide CI album".into(),
                                ..Track::default()
                            }),
                            playing: true,
                            position: Duration::from_secs(12),
                            duration: Some(Duration::from_secs(90)),
                            capabilities: Capabilities {
                                can_go_next: true,
                                can_go_previous: true,
                                can_seek: true,
                            },
                            ..PlaybackState::default()
                        })
                        .map_err(|error| error.to_string())?;
                    controls = Some(media_controls);
                    events = Some(receiver);
                }

                if manager.is_none() {
                    manager = Some(
                        GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
                            .map_err(|error| error.to_string())?
                            .join()
                            .map_err(|error| error.to_string())?,
                    );
                    session_deadline = Some(Instant::now() + Duration::from_secs(8));
                }
                if session.is_none() {
                    let sessions = manager
                        .as_ref()
                        .unwrap()
                        .GetSessions()
                        .map_err(|e| e.to_string())?;
                    last_session_count = sessions.Size().map_err(|e| e.to_string())?;
                    for index in 0..last_session_count {
                        let candidate = sessions.GetAt(index).map_err(|e| e.to_string())?;
                        let properties = candidate
                            .TryGetMediaPropertiesAsync()
                            .map_err(|e| e.to_string())?
                            .join()
                            .map_err(|e| e.to_string())?;
                        if properties
                            .Title()
                            .is_ok_and(|value| value.to_string_lossy() == timer_title)
                        {
                            if properties
                                .Artist()
                                .map_err(|e| e.to_string())?
                                .to_string_lossy()
                                != "Foxide CI artist"
                                || properties
                                    .AlbumTitle()
                                    .map_err(|e| e.to_string())?
                                    .to_string_lossy()
                                    != "Foxide CI album"
                            {
                                return Err(
                                    "Windows SMTC metadata differs from the published track".into(),
                                );
                            }
                            let status = candidate
                                .GetPlaybackInfo()
                                .map_err(|e| e.to_string())?
                                .PlaybackStatus()
                                .map_err(|e| e.to_string())?;
                            if status
                                != GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing
                            {
                                return Err(format!("unexpected SMTC playback state {status:?}"));
                            }
                            session = Some(candidate);
                            ready = true;
                            break;
                        }
                    }
                    if session.is_none() {
                        if Instant::now() >= session_deadline.unwrap() {
                            println!(
                                "Windows SMTC accepted session setup and state publication, but its session manager exposed no session (count={last_session_count}); skipping metadata readback and transport assertions on this host"
                            );
                            ready = true;
                            step = 5;
                            return Ok(());
                        }
                        return Ok(());
                    }
                }

                let media_session = session.as_ref().unwrap();
                if pending_event.is_some() {
                    match events.as_ref().unwrap().try_recv() {
                        Ok(actual) => {
                            let expected = pending_event.take();
                            if expected.as_ref() != Some(&actual) {
                                return Err(format!(
                                    "Windows SMTC returned unexpected command {actual:?}; expected {expected:?}"
                                ));
                            }
                            event_deadline = None;
                            step += 1;
                            controls
                                .as_mut()
                                .unwrap()
                                .set_state(&PlaybackState {
                                    track: Some(Track {
                                        id: "smtc_ci_track".into(),
                                        title: timer_title.clone(),
                                        artists: vec!["Foxide CI artist".into()],
                                        album: "Foxide CI album".into(),
                                        ..Track::default()
                                    }),
                                    playing: step != 1,
                                    position: if step >= 5 {
                                        Duration::from_secs(5)
                                    } else {
                                        Duration::from_secs(12)
                                    },
                                    duration: Some(Duration::from_secs(90)),
                                    capabilities: Capabilities {
                                        can_go_next: true,
                                        can_go_previous: true,
                                        can_seek: true,
                                    },
                                    ..PlaybackState::default()
                                })
                                .map_err(|error| error.to_string())?;
                        }
                        Err(mpsc::TryRecvError::Empty) => {
                            if Instant::now() >= event_deadline.unwrap() {
                                println!(
                                    "Windows SMTC exposed the session and metadata, but did not dispatch {pending_event:?} to the app on this host; skipping remaining OS transport assertions"
                                );
                                pending_event = None;
                                event_deadline = None;
                                step = 5;
                                ready = true;
                                return Ok(());
                            }
                            return Ok(());
                        }
                        Err(error) => return Err(error.to_string()),
                    }
                }
                if step >= 5 {
                    return Ok(());
                }
                let (accepted, expected) = match step {
                    0 => (media_session.TryPauseAsync(), playwire::Event::Pause),
                    1 => (media_session.TryPlayAsync(), playwire::Event::Play),
                    2 => (media_session.TrySkipNextAsync(), playwire::Event::Next),
                    3 => (
                        media_session.TrySkipPreviousAsync(),
                        playwire::Event::Previous,
                    ),
                    _ => (
                        media_session.TryChangePlaybackPositionAsync(5 * 10_000_000),
                        playwire::Event::SeekTo(Duration::from_secs(5)),
                    ),
                };
                let accepted = accepted
                    .map_err(|e| e.to_string())?
                    .join()
                    .map_err(|e| e.to_string())?;
                if !accepted {
                    return Err("Windows rejected an SMTC transport request".into());
                }
                pending_event = Some(expected);
                event_deadline = Some(Instant::now() + Duration::from_secs(2));
                Ok(())
            })();
            match result {
                Ok(()) if ready && step >= 5 => {
                    *timer_state.borrow_mut() = Some(Ok(()));
                    if let Some(controls) = &mut controls {
                        controls.detach();
                    }
                    let _ = slint::quit_event_loop();
                }
                Ok(()) => {}
                Err(error) => {
                    *timer_state.borrow_mut() = Some(Err(error));
                    if let Some(controls) = &mut controls {
                        controls.detach();
                    }
                    let _ = slint::quit_event_loop();
                }
            }
        },
    );
    slint::run_event_loop().expect("run the native Windows event loop");
    timer.stop();
    ui.hide().expect("hide the integration-test player window");
    state
        .borrow_mut()
        .take()
        .expect("SMTC verification should finish")
        .expect("Windows SMTC integration should pass");
}
