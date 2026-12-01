//! Optional service jobs. No network work runs on the UI thread.
use crate::{PlayerWindow, RadioRow, UpnpRow};
use player_services::{CurlClient, HttpClient, RadioDirectory};
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use std::{
    cell::RefCell,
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
                                    "{} · {} · {} kbps",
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
