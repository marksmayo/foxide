//! Optional service jobs. No network work runs on the UI thread.
use crate::UiState;
use crate::{PlayerWindow, RadioRow, SubtitleRow, UpnpRow, WebDavRow};
use player_services::{
    CurlClient, HttpClient, RadioDirectory, SubtitleProvider, SubtitleResult, WebDavCredentials,
    WebDavDirectory,
};
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread::JoinHandle,
};

type Jobs = Rc<RefCell<Vec<JoinHandle<()>>>>;

pub struct SystemHttp;
impl HttpClient for SystemHttp {
    fn get(&self, url: &player_services::Url, cancel: &AtomicBool) -> Result<Vec<u8>, String> {
        CurlClient::system()?.get(url, cancel)
    }

    fn propfind(
        &self,
        url: &player_services::Url,
        body: &[u8],
        cancel: &AtomicBool,
    ) -> Result<Vec<u8>, String> {
        CurlClient::system()?.propfind(url, body, cancel)
    }

    fn propfind_authenticated(
        &self,
        url: &player_services::Url,
        body: &[u8],
        credentials: Option<&WebDavCredentials>,
        cancel: &AtomicBool,
    ) -> Result<Vec<u8>, String> {
        CurlClient::system()?.propfind_authenticated(url, body, credentials, cancel)
    }
    fn get_bounded(
        &self,
        url: &player_services::Url,
        max_bytes: usize,
        cancel: &AtomicBool,
    ) -> Result<Vec<u8>, String> {
        CurlClient::system()?.get_bounded(url, max_bytes, cancel)
    }

    fn get_with_headers(
        &self,
        url: &player_services::Url,
        headers: &[(&str, &str)],
        cancel: &AtomicBool,
    ) -> Result<Vec<u8>, String> {
        CurlClient::system()?.get_with_headers(url, headers, cancel)
    }

    fn post_json(
        &self,
        url: &player_services::Url,
        headers: &[(&str, &str)],
        body: &[u8],
        cancel: &AtomicBool,
    ) -> Result<Vec<u8>, String> {
        CurlClient::system()?.post_json(url, headers, body, cancel)
    }
}

pub struct WebDavController {
    active: Arc<RefCell<Option<Arc<AtomicBool>>>>,
    generation: Arc<AtomicU64>,
    jobs: Jobs,
}

impl Drop for WebDavController {
    fn drop(&mut self) {
        self.generation.fetch_add(1, Ordering::AcqRel);
        if let Some(cancel) = self.active.borrow().as_ref() {
            cancel.store(true, Ordering::Release);
        }
        for job in self.jobs.borrow_mut().drain(..) {
            let _ = job.join();
        }
    }
}

pub fn install_webdav(ui: &PlayerWindow) -> WebDavController {
    install_webdav_with_client(ui, Arc::new(SystemHttp))
}

pub fn install_webdav_with_client<C: HttpClient + 'static>(
    ui: &PlayerWindow,
    client: Arc<C>,
) -> WebDavController {
    let active = Arc::new(RefCell::new(None::<Arc<AtomicBool>>));
    let generation = Arc::new(AtomicU64::new(0));
    let jobs: Jobs = Rc::new(RefCell::new(Vec::new()));

    let (weak, current, generations) = (ui.as_weak(), active.clone(), generation.clone());
    ui.on_webdav_cancel(move || {
        let was_active = if let Some(cancel) = current.borrow_mut().take() {
            cancel.store(true, Ordering::Release);
            true
        } else {
            false
        };
        generations.fetch_add(1, Ordering::AcqRel);
        if was_active && let Some(ui) = weak.upgrade() {
            ui.set_webdav_busy(false);
            ui.set_webdav_status("Browse cancelled".into());
        }
    });

    let (weak, current, generations, tasks, http) = (
        ui.as_weak(),
        active.clone(),
        generation.clone(),
        jobs.clone(),
        client,
    );
    ui.on_webdav_browse(move |text| {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        if let Some(old) = current.borrow_mut().take() {
            old.store(true, Ordering::Release);
        }
        let request_id = generations.fetch_add(1, Ordering::AcqRel) + 1;
        let directory = match WebDavDirectory::new(text.as_str()) {
            Ok(directory) => directory,
            Err(error) => {
                ui.set_webdav_busy(false);
                ui.set_webdav_entries(ModelRc::new(VecModel::from(Vec::<WebDavRow>::new())));
                ui.set_webdav_status(error.into());
                return;
            }
        };
        let username = ui.get_webdav_user();
        let password = ui.get_webdav_password();
        let credentials = match (username.is_empty(), password.is_empty()) {
            (true, true) => None,
            (false, false) => match WebDavCredentials::new(username.as_str(), password.as_str()) {
                Ok(credentials) => Some(credentials),
                Err(error) => {
                    ui.set_webdav_busy(false);
                    ui.set_webdav_entries(ModelRc::new(VecModel::from(Vec::<WebDavRow>::new())));
                    ui.set_webdav_status(error.into());
                    return;
                }
            },
            _ => {
                ui.set_webdav_busy(false);
                ui.set_webdav_entries(ModelRc::new(VecModel::from(Vec::<WebDavRow>::new())));
                ui.set_webdav_status(
                    "Enter both a username and password, or leave both blank".into(),
                );
                return;
            }
        };
        let cancel = Arc::new(AtomicBool::new(false));
        *current.borrow_mut() = Some(cancel.clone());
        ui.set_webdav_url(text.clone());
        ui.set_webdav_busy(true);
        ui.set_webdav_status("Connecting to WebDAVâ€¦".into());
        ui.set_webdav_entries(ModelRc::new(VecModel::from(Vec::<WebDavRow>::new())));
        reap(&tasks);
        let (weak, generations, http) = (weak.clone(), generations.clone(), http.clone());
        tasks.borrow_mut().push(std::thread::spawn(move || {
            let result =
                directory.browse_with_credentials(http.as_ref(), &cancel, credentials.as_ref());
            let _ = weak.upgrade_in_event_loop(move |ui| {
                if generations.load(Ordering::Acquire) != request_id {
                    return;
                }
                ui.set_webdav_busy(false);
                match result {
                    Ok(entries) => {
                        let count = entries.len();
                        let rows = entries
                            .into_iter()
                            .map(|entry| WebDavRow {
                                name: entry.name.into(),
                                href: entry.href.to_string().into(),
                                collection: entry.is_collection,
                                detail: if entry.is_collection {
                                    "Folder".into()
                                } else {
                                    entry
                                        .size_bytes
                                        .map(format_bytes)
                                        .unwrap_or_default()
                                        .into()
                                },
                            })
                            .collect::<Vec<_>>();
                        ui.set_webdav_entries(ModelRc::new(VecModel::from(rows)));
                        ui.set_webdav_status(if count == 0 {
                            "This folder is empty".into()
                        } else {
                            format!("{count} item(s)").into()
                        });
                    }
                    Err(error) => ui.set_webdav_status(error.into()),
                }
            });
        }));
    });

    let weak = ui.as_weak();
    ui.on_webdav_open(move |text| {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        let result = WebDavDirectory::new(ui.get_webdav_url().as_str())
            .and_then(|directory| {
                player_services::public_http_url(text.as_str()).map(|url| (directory, url))
            })
            .and_then(|(directory, url)| {
                if !directory.contains_item(&url) {
                    return Err("WebDAV item is outside the current collection".to_owned());
                }
                Ok((directory, url))
            });
        match result {
            Ok((_directory, url)) => {
                ui.set_webdav_password("".into());
                ui.invoke_open_url(url.to_string().into());
                ui.set_panel("".into());
            }
            Err(error) => ui.set_webdav_status(error.into()),
        }
    });

    WebDavController {
        active,
        generation,
        jobs,
    }
}

fn format_bytes(size: u64) -> String {
    if size < 1024 {
        format!("{size} B")
    } else if size < 1024 * 1024 {
        format!("{:.1} KiB", size as f64 / 1024.0)
    } else {
        format!("{:.1} MiB", size as f64 / (1024.0 * 1024.0))
    }
}

pub struct SubtitleController {
    active: Rc<RefCell<Option<Arc<AtomicBool>>>>,
    jobs: Jobs,
}

impl Drop for SubtitleController {
    fn drop(&mut self) {
        if let Some(active) = self.active.borrow().as_ref() {
            active.store(true, Ordering::Release);
        }
        for job in self.jobs.borrow_mut().drain(..) {
            let _ = job.join();
        }
    }
}
pub struct RadioController {
    active: Rc<RefCell<Option<Arc<AtomicBool>>>>,
    click_cancel: Arc<AtomicBool>,
    jobs: Jobs,
}
impl Drop for RadioController {
    fn drop(&mut self) {
        if let Some(active) = self.active.borrow().as_ref() {
            active.store(true, Ordering::Release);
        }
        self.click_cancel.store(true, Ordering::Release);
        for job in self.jobs.borrow_mut().drain(..) {
            let _ = job.join();
        }
    }
}
fn reap(jobs: &Jobs) {
    let mut jobs = jobs.borrow_mut();
    let mut index = 0;
    while index < jobs.len() {
        if jobs[index].is_finished() {
            let _ = jobs.swap_remove(index).join();
        } else {
            index += 1;
        }
    }
}

pub fn install_radio<C: HttpClient + 'static>(
    ui: &PlayerWindow,
    client: Arc<C>,
    directory: RadioDirectory,
) -> RadioController {
    let active: Rc<RefCell<Option<Arc<AtomicBool>>>> = Rc::new(RefCell::new(None));
    let sequence = Arc::new(AtomicU64::new(0));
    let jobs: Jobs = Rc::new(RefCell::new(Vec::new()));
    let click_cancel = Arc::new(AtomicBool::new(false));
    let clicking = Arc::new(AtomicBool::new(false));
    let (weak, current, generations) = (ui.as_weak(), active.clone(), sequence.clone());
    ui.on_cancel_services(move || {
        generations.fetch_add(1, Ordering::AcqRel);
        if let Some(old) = current.borrow_mut().take() {
            old.store(true, Ordering::Release);
        }
        if let Some(ui) = weak.upgrade() {
            ui.set_radio_busy(false);
            ui.set_radio_error("Search cancelled".into());
        }
    });
    let (weak, current, generations, tasks, http, api) = (
        ui.as_weak(),
        active.clone(),
        sequence.clone(),
        jobs.clone(),
        client.clone(),
        directory.clone(),
    );
    ui.on_radio_search(move |query| {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        if let Some(old) = current.borrow_mut().take() {
            old.store(true, Ordering::Release);
        }
        let cancel = Arc::new(AtomicBool::new(false));
        *current.borrow_mut() = Some(cancel.clone());
        let request_id = generations.fetch_add(1, Ordering::AcqRel) + 1;
        ui.set_radio_busy(true);
        ui.set_radio_error("".into());
        ui.set_radio_stations(ModelRc::new(VecModel::from(Vec::<RadioRow>::new())));
        reap(&tasks);
        let (weak, generations, http, api) =
            (weak.clone(), generations.clone(), http.clone(), api.clone());
        tasks.borrow_mut().push(std::thread::spawn(move || {
            let result = api.search(http.as_ref(), query.as_str(), &cancel);
            let _ = weak.upgrade_in_event_loop(move |ui| {
                if generations.load(Ordering::Acquire) != request_id {
                    return;
                }
                ui.set_radio_busy(false);
                match result {
                    Ok(stations) => {
                        let rows: Vec<_> = stations
                            .into_iter()
                            .map(|station| RadioRow {
                                id: station.id.into(),
                                name: station.name.into(),
                                url: station.url.as_str().into(),
                                detail: format!(
                                    "{} Â· {} Â· {} kbps",
                                    station.country, station.codec, station.bitrate
                                )
                                .into(),
                            })
                            .collect();
                        if rows.is_empty() {
                            ui.set_radio_error("No matching stations".into());
                        }
                        ui.set_radio_stations(ModelRc::new(VecModel::from(rows)));
                    }
                    Err(error) => ui.set_radio_error(error.into()),
                }
            });
        }));
    });
    let (weak, tasks, http, api, cancel, in_flight) = (
        ui.as_weak(),
        jobs.clone(),
        client,
        directory,
        click_cancel.clone(),
        clicking,
    );
    ui.on_radio_play(move |url, id| {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        let row = ui
            .get_radio_stations()
            .iter()
            .find(|row| row.id == id && row.url == url);
        let Some(row) = row else {
            ui.set_radio_error("Station list changed; select a current result".into());
            return;
        };
        if player_services::public_http_url(url.as_str()).is_err() {
            ui.set_radio_error("Invalid station URL".into());
            return;
        }
        ui.set_active_radio_url(url.clone());
        ui.set_active_radio_name(row.name.clone());
        ui.invoke_open_url(url);
        ui.set_media_title(row.name);
        ui.set_panel("".into());
        if in_flight
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            reap(&tasks);
            let (http, api, cancel, done) =
                (http.clone(), api.clone(), cancel.clone(), in_flight.clone());
            tasks.borrow_mut().push(std::thread::spawn(move || {
                let _ = api.click(http.as_ref(), id.as_str(), &cancel);
                done.store(false, Ordering::Release);
            }));
        }
    });
    RadioController {
        active,
        click_cancel,
        jobs,
    }
}

pub fn install_upnp<C: HttpClient + 'static>(ui: &PlayerWindow, client: Arc<C>) {
    install_upnp_with_discovery(ui, client, Arc::new(player_services::upnp::discover));
}

pub fn install_upnp_with_discovery<C, F>(ui: &PlayerWindow, client: Arc<C>, discover: Arc<F>)
where
    C: HttpClient + 'static,
    F: Fn(std::time::Duration) -> Result<Vec<player_services::Url>, String> + Send + Sync + 'static,
{
    let directory: Arc<std::sync::Mutex<Option<player_services::upnp::ContentDirectory>>> =
        Arc::new(std::sync::Mutex::new(None));
    let generation = Arc::new(AtomicU64::new(0));
    let (weak, generation_state, discovery) = (ui.as_weak(), generation.clone(), discover.clone());
    ui.on_upnp_discover(move || {
        let Some(ui) = weak.upgrade() else { return };
        let request = generation_state.fetch_add(1, Ordering::AcqRel) + 1;
        ui.set_upnp_busy(true);
        ui.set_upnp_status("Searching the local network for UPnP media servers (up to five seconds)…".into());
        let window = weak.clone();
        let (generations, discovery) = (generation_state.clone(), discovery.clone());
        std::thread::spawn(move || {
            let result = discovery(std::time::Duration::from_secs(5));
            let _ = window.upgrade_in_event_loop(move |ui| {
                if generations.load(Ordering::Acquire) != request { return; }
                ui.set_upnp_busy(false);
                match result {
                    Ok(mut locations) if !locations.is_empty() => {
                        let url = locations.remove(0).to_string();
                        ui.set_upnp_device_url(url.clone().into());
                        ui.invoke_upnp_open(url.into());
                    }
                    Ok(_) => ui.set_upnp_status("No local UPnP servers replied. Enter a device description URL to try manually.".into()),
                    Err(_) => ui.set_upnp_status("UPnP discovery is unavailable on this network. Enter a local device description URL to try manually.".into()),
                }
            });
        });
    });
    let (weak, directory_state, generation_state, http) = (
        ui.as_weak(),
        directory.clone(),
        generation.clone(),
        client.clone(),
    );
    ui.on_upnp_open(move |url| {
        let Some(ui) = weak.upgrade() else { return };
        let request = generation_state.fetch_add(1, Ordering::AcqRel) + 1;
        ui.set_upnp_busy(true);
        ui.set_upnp_status("Reading the device description and browsing its library…".into());
        ui.set_upnp_items(ModelRc::new(VecModel::from(Vec::<UpnpRow>::new())));
        if let Ok(mut active) = directory_state.lock() { *active = None; }
        let (window, state, generations, http) = (weak.clone(), directory_state.clone(), generation_state.clone(), http.clone());
        std::thread::spawn(move || {
            let result = (|| {
                let url = player_services::Url::parse(url.as_str()).map_err(|_| "Enter a valid local HTTP device description URL".to_owned())?;
                let description = http.get_local(&url, &AtomicBool::new(false))?;
                if description.len() > 2 * 1024 * 1024 { return Err("Device description is too large".to_owned()); }
                let xml = std::str::from_utf8(&description).map_err(|_| "Device description is not UTF-8".to_owned())?;
                let api = player_services::upnp::ContentDirectory::from_description(url.as_str(), xml)?;
                let items = api.browse(http.as_ref(), "0", &AtomicBool::new(false))?;
                Ok((api, items))
            })();
            let _ = window.upgrade_in_event_loop(move |ui| {
                if generations.load(Ordering::Acquire) != request { return; }
                ui.set_upnp_busy(false);
                match result {
                    Ok((api, items)) => {
                        if let Ok(mut active) = state.lock() { *active = Some(api); }
                        let rows = upnp_rows(items);
                        ui.set_upnp_status(if rows.is_empty() { "The device library is empty.".into() } else { format!("{} item(s) found. Folders open in place; playable tracks open in Foxide.", rows.len()).into() });
                        ui.set_upnp_items(ModelRc::new(VecModel::from(rows)));
                    }
                    Err(error) => ui.set_upnp_status(error.into()),
                }
            });
        });
    });
    let (weak, directory_state, generation_state, http) =
        (ui.as_weak(), directory, generation, client);
    ui.on_upnp_browse(move |id| {
        let Some(ui) = weak.upgrade() else { return };
        let api = directory_state.lock().ok().and_then(|value| value.clone());
        let Some(api) = api else {
            ui.set_upnp_status("Open a network media device first.".into());
            return;
        };
        let request = generation_state.fetch_add(1, Ordering::AcqRel) + 1;
        ui.set_upnp_busy(true);
        ui.set_upnp_status("Browsing folder…".into());
        let (window, generations, http) = (weak.clone(), generation_state.clone(), http.clone());
        std::thread::spawn(move || {
            let result = api.browse(http.as_ref(), id.as_str(), &AtomicBool::new(false));
            let _ = window.upgrade_in_event_loop(move |ui| {
                if generations.load(Ordering::Acquire) != request {
                    return;
                }
                ui.set_upnp_busy(false);
                match result {
                    Ok(items) => {
                        let rows = upnp_rows(items);
                        ui.set_upnp_status(format!("{} item(s) in folder.", rows.len()).into());
                        ui.set_upnp_items(ModelRc::new(VecModel::from(rows)));
                    }
                    Err(error) => ui.set_upnp_status(error.into()),
                }
            });
        });
    });
}

fn upnp_rows(items: Vec<player_services::upnp::MediaItem>) -> Vec<UpnpRow> {
    items
        .into_iter()
        .map(|item| UpnpRow {
            id: item.id.into(),
            title: item.title.into(),
            artist: item.artist.into(),
            folder: item.is_container,
            url: item
                .url
                .map(|url| url.as_str().to_owned())
                .unwrap_or_default()
                .into(),
        })
        .collect()
}

pub fn install_subtitles<C: HttpClient + 'static>(
    ui: &PlayerWindow,
    client: Arc<C>,
    state: Rc<RefCell<UiState>>,
) -> SubtitleController {
    let active: Rc<RefCell<Option<Arc<AtomicBool>>>> = Rc::new(RefCell::new(None));
    let generations = Arc::new(AtomicU64::new(0));
    let jobs: Jobs = Rc::new(RefCell::new(Vec::new()));
    let current_results = Arc::new(std::sync::Mutex::new(Vec::<SubtitleResult>::new()));
    let active_key = Rc::new(RefCell::new(String::new()));
    let query_media = Rc::new(RefCell::new(None::<PathBuf>));

    let (weak, current, generation_cancel, results_cancel, key, searched_media) = (
        ui.as_weak(),
        active.clone(),
        generations.clone(),
        current_results.clone(),
        active_key.clone(),
        query_media.clone(),
    );
    ui.on_cancel_subtitle_jobs(move || {
        generation_cancel.fetch_add(1, Ordering::AcqRel);
        if let Some(old) = current.borrow_mut().take() {
            old.store(true, Ordering::Release);
        }
        *key.borrow_mut() = String::new();
        if let Ok(mut results) = results_cancel.lock() {
            results.clear();
        }
        *searched_media.borrow_mut() = None;
        if let Some(ui) = weak.upgrade() {
            ui.set_subtitle_busy(false);
            ui.set_subtitle_api_key(String::new().into());
            ui.set_subtitle_results(ModelRc::new(VecModel::from(Vec::<SubtitleRow>::new())));
        }
    });

    let (
        weak,
        current,
        generation_search,
        results_search,
        key,
        searched_media,
        tasks,
        http,
        search_state,
    ) = (
        ui.as_weak(),
        active.clone(),
        generations.clone(),
        current_results.clone(),
        active_key.clone(),
        query_media.clone(),
        jobs.clone(),
        client.clone(),
        state.clone(),
    );
    ui.on_subtitle_search(move |query, language, api_key| {
        let Some(ui) = weak.upgrade() else { return };
        let media_path = {
            let state = search_state.borrow();
            state
                .playlist
                .get(state.selected)
                .filter(|path| path.is_file())
                .cloned()
        };
        let Some(media_path) = media_path else {
            ui.set_subtitle_error("Open a local video file before searching for subtitles".into());
            return;
        };
        if let Some(old) = current.borrow_mut().take() {
            old.store(true, Ordering::Release);
        }
        let cancel = Arc::new(AtomicBool::new(false));
        *current.borrow_mut() = Some(cancel.clone());
        *key.borrow_mut() = api_key.to_string();
        *searched_media.borrow_mut() = Some(media_path);
        let request_id = generation_search.fetch_add(1, Ordering::AcqRel) + 1;
        ui.set_subtitle_busy(true);
        ui.set_subtitle_error("".into());
        if let Ok(mut results) = results_search.lock() {
            results.clear();
        }
        ui.set_subtitle_results(ModelRc::new(VecModel::from(Vec::<SubtitleRow>::new())));
        reap(&tasks);
        let (weak, generations, results, http, cancel) = (
            weak.clone(),
            generation_search.clone(),
            results_search.clone(),
            http.clone(),
            cancel.clone(),
        );
        tasks.borrow_mut().push(std::thread::spawn(move || {
            let result = SubtitleProvider::opensubtitles().search(
                http.as_ref(),
                api_key.as_str(),
                query.as_str(),
                language.as_str(),
                &cancel,
            );
            let _ = weak.upgrade_in_event_loop(move |ui| {
                if generations.load(Ordering::Acquire) != request_id {
                    return;
                }
                ui.set_subtitle_busy(false);
                match result {
                    Ok(found) => {
                        let rows: Vec<_> = found
                            .iter()
                            .map(|subtitle| SubtitleRow {
                                file_id: subtitle.file_id.clone().into(),
                                file_name: subtitle.file_name.clone().into(),
                                title: subtitle.title.clone().into(),
                                release: subtitle.release.clone().into(),
                                language: subtitle.language.clone().into(),
                                downloads: subtitle.download_count.to_string().into(),
                            })
                            .collect();
                        if rows.is_empty() {
                            ui.set_subtitle_error("No matching subtitles".into());
                        }
                        if let Ok(mut results) = results.lock() {
                            *results = found;
                        }
                        ui.set_subtitle_results(ModelRc::new(VecModel::from(rows)));
                    }
                    Err(error) => ui.set_subtitle_error(error.into()),
                }
            });
        }));
    });

    let (weak, current, generations, results, key, searched_media, tasks, http, state) = (
        ui.as_weak(),
        active.clone(),
        generations.clone(),
        current_results.clone(),
        active_key.clone(),
        query_media.clone(),
        jobs.clone(),
        client,
        state,
    );
    ui.on_subtitle_download(move |file_id| {
        let Some(ui) = weak.upgrade() else { return };
        let selected_result = results.lock().ok().and_then(|items| {
            items
                .iter()
                .find(|item| item.file_id == file_id.as_str())
                .cloned()
        });
        let Some(subtitle) = selected_result else {
            ui.set_subtitle_error("Subtitle results changed; search again".into());
            return;
        };
        let media = {
            let state = state.borrow();
            state
                .playlist
                .get(state.selected)
                .filter(|path| path.is_file())
                .cloned()
        };
        let Some(media) = media else {
            ui.set_subtitle_error("The current item is not a local media file".into());
            return;
        };
        if media.to_str().is_none() {
            ui.set_subtitle_error("The current media path cannot be represented safely".into());
            return;
        }
        if searched_media.borrow().as_ref() != Some(&media) {
            ui.set_subtitle_error("Media changed after the search; search again".into());
            return;
        }
        let Some(directory) = media.parent().map(Path::to_path_buf) else {
            ui.set_subtitle_error("Could not find the media folder".into());
            return;
        };
        let api_key = key.borrow().clone();
        if api_key.is_empty() {
            ui.set_subtitle_error("Enter an application API key and search again".into());
            return;
        }
        if let Some(old) = current.borrow_mut().take() {
            old.store(true, Ordering::Release);
        }
        let cancel = Arc::new(AtomicBool::new(false));
        *current.borrow_mut() = Some(cancel.clone());
        let request_id = generations.fetch_add(1, Ordering::AcqRel) + 1;
        ui.set_subtitle_busy(true);
        ui.set_subtitle_error("Downloading and validating subtitleâ€¦".into());
        reap(&tasks);
        let (weak, generations, http, key, cancel, media) = (
            weak.clone(),
            generations.clone(),
            http.clone(),
            api_key,
            cancel,
            media,
        );
        tasks.borrow_mut().push(std::thread::spawn(move || {
            let result = SubtitleProvider::opensubtitles().download_to(
                http.as_ref(),
                &key,
                &subtitle,
                &directory,
                &cancel,
            );
            let _ = weak.upgrade_in_event_loop(move |ui| {
                if generations.load(Ordering::Acquire) != request_id {
                    return;
                }
                ui.set_subtitle_busy(false);
                match result {
                    Ok(path) => {
                        if let Some(path) = path.to_str() {
                            ui.invoke_subtitle_added(
                                media.to_string_lossy().to_string().into(),
                                path.into(),
                            );
                        } else {
                            ui.set_subtitle_error(
                                "Downloaded subtitle path is not valid Unicode".into(),
                            );
                        }
                    }
                    Err(error) => ui.set_subtitle_error(error.into()),
                }
            });
        }));
    });
    SubtitleController { active, jobs }
}
