//! Updates: a new version of AJAZZ HUB (the repository's latest GitHub
//! release) and new firmware of the connected devices. Their drivers are
//! looked at too: missing, or with a problem in Device Manager.
//!
//! All is looked for at every start and from the settings page. Requests
//! carry nothing about the user: GitHub is asked for the latest release, the
//! manufacturer's server for the latest firmware of a model number, GoXLR
//! Utility's for that of the GoXLR (TC-Helicon's own is no longer there).
//!
//! The app updates itself: the release's setup is downloaded, checked
//! against the SHA-256 GitHub publishes for it, and started with `--update`
//! (see `setup/install.rs`) while the app closes. Firmware is only reported:
//! AJAZZ HUB never flashes a device. The GoXLR's driver is the only one
//! installed, when missing: see `goxlr/driver_setup.rs`.

use crate::goxlr::driver_setup::{DriverSetup, Outcome};
use crate::http;
use crate::ui_kit;
use eframe::egui;
use hub_core::VERSION;
use hub_i18n::tr;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

const LATEST_RELEASE: &str = "https://api.github.com/repos/Ivanmastiffs/AjazzHUB/releases/latest";
/// Only files of the project's own releases are ever downloaded.
const DOWNLOADS: &str = "https://github.com/Ivanmastiffs/AjazzHUB/releases/download/";
/// Where the original mouse app asks for the firmware (`get_fw_version`,
/// read in AJAZZ Driver (R) 3.2.20). The keyboard's original app has an
/// empty update address: nothing to ask for it.
const FIRMWARE: &str = "https://api2.rongyuan.tech:3816/api/v2/get_fw_version";

/// Copy of TC-Helicon's list of firmware that GoXLR Utility 1.2.4 reads.
const GOXLR_FIRMWARE: &str =
    "https://utility.frostycoolslug.com/update-site/stable/UpdateManifest_v3.xml";

/// Key, among what was announced, of the driver tried on its own.
const DRIVER_TRIED: &str = "goxlr-driver";

/// Started by the setup after an update, or after one that failed.
const ARG_UPDATED: &str = "--updated";
const ARG_FAILED: &str = "--update-failed";

/// Waits before each automatic attempt: when Windows has just started, the
/// network may not be up yet.
const ATTEMPTS: [u64; 4] = [0, 20, 60, 300];

const JSON_LIMIT: usize = 4 * 1024 * 1024;
const SETUP_LIMIT: usize = 256 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    url: String,
    size: usize,
    sha256: String,
}

#[derive(Debug, Clone, PartialEq)]
enum App {
    Unknown,
    Checking,
    Latest,
    Available(Release),
    /// Fraction downloaded.
    Downloading(Release, f32),
    /// Setup started: the app is closing.
    Restarting,
    Failed(String),
}

/// What the manufacturer publishes for a model.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Published {
    Checking,
    /// The server has no firmware for this model.
    Nothing,
    Version(Version),
    Failed,
}

enum Message {
    Release(Result<Option<Release>, String>),
    Progress(f32),
    Ready(Result<PathBuf, String>),
    Firmware(Source, Published),
}

/// Versions of the same source compare by age.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Version {
    /// `0x0301` is 3.01.
    Bcd(u16),
    Parts([u32; 4]),
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Bcd(v) => write!(f, "{:X}.{:02X}", v >> 8, v & 0xFF),
            Self::Parts([a, b, c, d]) => write!(f, "{a}.{b}.{c}.{d}"),
        }
    }
}

/// Who publishes a model's firmware.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Source {
    /// The model's number on the AJAZZ server.
    Ajazz(u32),
    GoxlrMini,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Driver {
    /// One that comes with Windows, working.
    Inbox,
    /// The manufacturer's, working.
    Version(String),
    /// Device Manager's code.
    Problem(u32),
    Missing,
}

/// What is installed for a connected device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    pub title: &'static str,
    /// `None` while the device does not tell it.
    pub firmware: Option<Version>,
    pub source: Option<Source>,
    pub driver: Option<Driver>,
}

pub enum Event {
    Info(String),
    Error(String),
    /// The setup is waiting for the app to close.
    Quit,
}

pub struct Updates {
    ctx: egui::Context,
    dir: PathBuf,
    icon: PathBuf,
    tx: Sender<Message>,
    rx: Receiver<Message>,
    app: App,
    published: BTreeMap<Source, Published>,
    /// Models found to have no published firmware, also while asking again.
    without: BTreeSet<Source>,
    /// Devices whose driver problem was already told.
    told: Vec<&'static str>,
    setup: DriverSetup,
    setup_dir: PathBuf,
    /// "Later" pressed: no card until the next start.
    dismissed: bool,
    greeting: Option<Event>,
}

impl Updates {
    pub fn new(ctx: &egui::Context, data_dir: &Path, automatic: bool) -> Self {
        let (tx, rx) = channel();
        let dir = data_dir.join("update");
        let args: Vec<String> = std::env::args().collect();
        let greeting = if args.iter().any(|a| a == ARG_UPDATED) {
            Some(Event::Info(tr!(
                "AJAZZ HUB aggiornata alla versione {VERSION}",
                "AJAZZ HUB updated to version {VERSION}"
            )))
        } else if args.iter().any(|a| a == ARG_FAILED) {
            Some(Event::Error(
                tr(
                    "Aggiornamento non riuscito: la versione precedente è ancora installata.",
                    "Update failed: the previous version is still installed.",
                )
                .into(),
            ))
        } else {
            None
        };
        let mut updates = Self {
            ctx: ctx.clone(),
            dir,
            icon: data_dir.join("notification-icon.png"),
            tx,
            rx,
            app: App::Unknown,
            published: BTreeMap::new(),
            without: BTreeSet::new(),
            told: Vec::new(),
            setup: DriverSetup::default(),
            setup_dir: data_dir.join("goxlr-driver"),
            dismissed: false,
            greeting,
        };
        updates.remove_old_download();
        if automatic {
            updates.check_app(true);
        }
        updates
    }

    /// The setup of the last update, once it has ended.
    fn remove_old_download(&self) {
        let dir = self.dir.clone();
        if dir.exists() {
            // Before any download: the button cannot be reached this early.
            std::thread::spawn(move || {
                for _ in 0..5 {
                    if std::fs::remove_dir_all(&dir).is_ok() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(400));
                }
            });
        }
    }

    fn check_app(&mut self, automatic: bool) {
        if matches!(
            self.app,
            App::Checking | App::Downloading(..) | App::Restarting
        ) {
            return;
        }
        self.app = App::Checking;
        let (tx, ctx, icon) = (self.tx.clone(), self.ctx.clone(), self.icon.clone());
        std::thread::spawn(move || {
            let result = attempts(automatic, latest_release);
            if automatic && let Ok(Some(release)) = &result {
                notify(
                    &icon,
                    &tr!(
                        "AJAZZ HUB {} disponibile",
                        "AJAZZ HUB {} available",
                        release.version
                    ),
                    tr(
                        "Apri AJAZZ HUB per aggiornare.",
                        "Open AJAZZ HUB to update.",
                    ),
                );
            }
            let _ = tx.send(Message::Release(result));
            ctx.request_repaint();
        });
    }

    fn check_firmware(&mut self, id: Source, automatic: bool) {
        if self.published.get(&id) == Some(&Published::Checking) {
            return;
        }
        self.published.insert(id, Published::Checking);
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let found = attempts(automatic, || published_firmware(id)).unwrap_or_else(|e| {
                tracing::warn!(error = %e, ?id, "firmware check");
                Published::Failed
            });
            tracing::info!(?id, ?found, "firmware check");
            let _ = tx.send(Message::Firmware(id, found));
            ctx.request_repaint();
        });
    }

    /// Everything again, asked by the user.
    fn check_all(&mut self, devices: &[Installed]) {
        self.dismissed = false;
        self.check_app(false);
        for id in devices.iter().filter_map(|d| d.source) {
            self.check_firmware(id, false);
        }
    }

    /// Downloads and starts the setup, whatever copy this is: see
    /// [`folder_to_update`].
    fn install(&mut self, release: Release) {
        self.app = App::Downloading(release.clone(), 0.0);
        let (tx, ctx, dir) = (self.tx.clone(), self.ctx.clone(), self.dir.clone());
        std::thread::spawn(move || {
            let result = download(&release, &dir, |fraction| {
                let _ = tx.send(Message::Progress(fraction));
                ctx.request_repaint();
            });
            let _ = tx.send(Message::Ready(result));
            ctx.request_repaint();
        });
    }

    /// Follows the running checks. Firmware of a device is looked for the
    /// first time the device is seen, when `automatic`. `notified` keeps, per
    /// model, the firmware already announced: it is announced once.
    pub fn poll(
        &mut self,
        devices: &[Installed],
        automatic: bool,
        notified: &mut BTreeMap<String, String>,
    ) -> Option<Event> {
        if automatic {
            for id in devices.iter().filter_map(|d| d.source) {
                if !self.published.contains_key(&id) {
                    self.check_firmware(id, true);
                }
            }
        }
        while let Ok(message) = self.rx.try_recv() {
            match message {
                Message::Release(Ok(Some(release))) => {
                    tracing::info!(version = %release.version, "update available");
                    self.app = App::Available(release);
                }
                Message::Release(Ok(None)) => self.app = App::Latest,
                Message::Release(Err(e)) => {
                    tracing::warn!(error = %e, "update check");
                    self.app = App::Failed(
                        tr("Controllo non riuscito", "Could not check for updates").into(),
                    );
                }
                Message::Progress(fraction) => {
                    if let App::Downloading(_, f) = &mut self.app {
                        *f = fraction;
                    }
                }
                Message::Ready(result) => {
                    match result.and_then(|setup| start_setup(&setup)) {
                        Ok(()) => {
                            tracing::info!("setup started: closing to update");
                            self.app = App::Restarting;
                            return Some(Event::Quit);
                        }
                        Err(e) => {
                            tracing::warn!(error = %e, "update");
                            // The release stays available, to try again.
                            if let App::Downloading(release, _) = &self.app {
                                self.app = App::Available(release.clone());
                            }
                            return Some(Event::Error(tr!(
                                "Aggiornamento non riuscito: {e}",
                                "Update failed: {e}"
                            )));
                        }
                    }
                }
                Message::Firmware(id, found) => {
                    match found {
                        Published::Nothing => _ = self.without.insert(id),
                        Published::Version(_) => _ = self.without.remove(&id),
                        _ => {}
                    }
                    self.published.insert(id, found);
                }
            }
        }
        if automatic {
            for d in devices {
                match d.driver {
                    // On its own once: who refuses is not asked at every
                    // start, and has the button.
                    Some(Driver::Missing) if !notified.contains_key(DRIVER_TRIED) => {
                        notified.insert(DRIVER_TRIED.into(), "1".into());
                        self.told.push(d.title);
                        notify(
                            &self.icon,
                            d.title,
                            tr(
                                "Installo il driver del produttore: Windows chiederà il permesso.",
                                "Installing the manufacturer's driver: Windows will ask for permission.",
                            ),
                        );
                        self.setup.start(&self.ctx, self.setup_dir.clone());
                    }
                    Some(Driver::Version(_)) => _ = notified.remove(DRIVER_TRIED),
                    _ => {}
                }
                if let Some(new) = self.newer(d)
                    && notified.get(d.title) != Some(&new.to_string())
                {
                    notified.insert(d.title.to_owned(), new.to_string());
                    notify(&self.icon, d.title, &firmware_text(new));
                }
                if let Some(driver @ (Driver::Problem(_) | Driver::Missing)) = &d.driver
                    && !self.told.contains(&d.title)
                {
                    self.told.push(d.title);
                    notify(&self.icon, d.title, &driver_text(driver));
                }
            }
        }
        if let Some(outcome) = self.setup.poll() {
            return Some(setup_event(outcome));
        }
        self.greeting.take()
    }

    /// The published firmware, when newer than the device's.
    fn newer(&self, device: &Installed) -> Option<Version> {
        let installed = device.firmware?;
        match self.published.get(&device.source?)? {
            Published::Version(v) if *v > installed => Some(*v),
            _ => None,
        }
    }

    /// The settings category: automatic check, app and devices.
    pub fn page(&mut self, ui: &mut egui::Ui, devices: &[Installed], automatic: &mut bool) {
        ui_kit::panel(ui, |ui| {
            ui_kit::section(ui, "", |ui| {
                ui_kit::setting_row(
                    ui,
                    tr("Controllo automatico", "Automatic check"),
                    tr(
                        "A ogni avvio cerca nuove versioni di AJAZZ HUB e controlla firmware e driver delle periferiche collegate.",
                        "At every start, looks for new versions of AJAZZ HUB and checks firmware and drivers of the connected devices.",
                    ),
                    |ui| {
                        ui_kit::toggle(ui, automatic);
                    },
                );
                let checking = self.app == App::Checking
                    || devices
                        .iter()
                        .filter_map(|d| d.source)
                        .any(|id| self.published.get(&id) == Some(&Published::Checking));
                let busy = checking || matches!(self.app, App::Downloading(..) | App::Restarting);
                ui_kit::setting_row(
                    ui,
                    tr("Controlla aggiornamenti", "Check for updates"),
                    "",
                    |ui| {
                        let text = if checking {
                            tr("Controllo…", "Checking…")
                        } else {
                            tr("Controlla ora", "Check now")
                        };
                        if ui
                            .add_enabled(!busy, egui::Button::new(text))
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            self.check_all(devices);
                        }
                    },
                );
            });
            ui_kit::section(ui, "AJAZZ HUB", |ui| {
                ui_kit::row(ui, tr("Versione installata", "Installed version"), VERSION);
                match self.app.clone() {
                    App::Available(release) => {
                        let title = tr!(
                            "Versione {} disponibile",
                            "Version {} available",
                            release.version
                        );
                        ui_kit::setting_row(ui, &title, "", |ui| {
                            if update_button(ui) {
                                self.install(release);
                            }
                        });
                    }
                    other => {
                        ui_kit::row(ui, tr("Stato", "Status"), app_text(&other));
                    }
                }
            });
            for d in devices {
                let firmware = self.firmware_state(d);
                if firmware.is_none() && d.driver.is_none() {
                    continue;
                }
                ui_kit::section(ui, d.title, |ui| {
                    if let Some(firmware) = firmware {
                        ui_kit::row(ui, "Firmware", firmware);
                    }
                    if d.driver == Some(Driver::Missing) {
                        self.missing_driver(ui);
                    } else if let Some(driver) = &d.driver {
                        ui_kit::row(ui, "Driver", driver_text(driver));
                    }
                });
            }
        });
        if devices.iter().any(|d| self.newer(d).is_some()) {
            ui_kit::note(
                ui,
                tr(
                    "Il firmware si aggiorna solo con il software ufficiale del produttore.",
                    "Firmware can only be updated with the manufacturer's official software.",
                ),
            );
        }
    }

    fn missing_driver(&mut self, ui: &mut egui::Ui) {
        if let Some(doing) = self.setup.doing() {
            ui_kit::row(ui, "Driver", doing);
            return;
        }
        ui_kit::setting_row(ui, "Driver", &driver_text(&Driver::Missing), |ui| {
            let button = ui_kit::primary_button(ui, tr("Installa", "Install"));
            if ui
                .add(button)
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                self.setup.start(&self.ctx, self.setup_dir.clone());
            }
        });
    }

    /// `None` for a model without firmware to look for: nothing to show.
    fn firmware_state(&self, device: &Installed) -> Option<String> {
        let id = device.source.filter(|id| !self.without.contains(id))?;
        let state = self.device_text(device, id);
        Some(match device.firmware {
            Some(version) => format!("{version} · {state}"),
            None => state,
        })
    }

    fn device_text(&self, device: &Installed, id: Source) -> String {
        if let Some(new) = self.newer(device) {
            return tr!("{} disponibile", "{} available", new);
        }
        if device.firmware.is_none() {
            return "—".into();
        }
        match self.published.get(&id) {
            None | Some(Published::Nothing) => "—".into(),
            Some(Published::Checking) => tr("controllo…", "checking…").into(),
            Some(Published::Version(_)) => tr("aggiornato", "up to date").into(),
            Some(Published::Failed) => tr("controllo non riuscito", "could not check").into(),
        }
    }

    /// The card over every page while an update waits or downloads.
    pub fn card(&mut self, ctx: &egui::Context) {
        let (release, progress) = match &self.app {
            App::Available(r) if !self.dismissed => (r.clone(), None),
            App::Downloading(r, f) => (r.clone(), Some(*f)),
            _ => return,
        };
        egui::Area::new(egui::Id::unique("update-card"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::RIGHT_BOTTOM, [-20.0, -46.0])
            .show(ctx, |ui| {
                ui.set_max_width(300.0);
                ui_kit::card(ui, |ui| {
                    ui.label(
                        egui::RichText::new(tr!(
                            "AJAZZ HUB {} disponibile",
                            "AJAZZ HUB {} available",
                            release.version
                        ))
                        .color(crate::theme::palette(ui).text),
                    );
                    ui.add_space(10.0);
                    match progress {
                        Some(f) => {
                            ui.add(egui::ProgressBar::new(f).desired_height(6.0));
                        }
                        None => {
                            ui.horizontal(|ui| {
                                if update_button(ui) {
                                    self.install(release);
                                }
                                if ui
                                    .button(tr("Più tardi", "Later"))
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .clicked()
                                {
                                    self.dismissed = true;
                                }
                            });
                        }
                    }
                });
            });
    }
}

fn update_button(ui: &mut egui::Ui) -> bool {
    let button = ui_kit::primary_button(ui, tr("Aggiorna", "Update"));
    ui.add(button)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

fn app_text(app: &App) -> String {
    match app {
        App::Unknown => "—".into(),
        App::Checking => tr("Controllo…", "Checking…").into(),
        App::Latest => tr("Aggiornata", "Up to date").into(),
        App::Available(r) => r.version.clone(),
        App::Downloading(_, f) => tr!("Download {:.0}%", "Downloading {:.0}%", f * 100.0),
        App::Restarting => tr("Riavvio…", "Restarting…").into(),
        App::Failed(e) => e.clone(),
    }
}

fn setup_event(outcome: Outcome) -> Event {
    match outcome {
        Outcome::Installed => Event::Info(
            tr(
                "Driver del GoXLR installato. Se il mixer non compare, scollegalo e ricollegalo.",
                "GoXLR driver installed. If the mixer does not appear, unplug it and plug it in again.",
            )
            .into(),
        ),
        Outcome::Cancelled => Event::Error(
            tr(
                "Driver del GoXLR non installato. Puoi riprovare da Impostazioni → Aggiornamenti.",
                "GoXLR driver not installed. You can try again from Settings → Updates.",
            )
            .into(),
        ),
        Outcome::Failed(e) => Event::Error(tr!(
            "Driver del GoXLR non installato: {e}",
            "GoXLR driver not installed: {e}"
        )),
    }
}

fn driver_text(driver: &Driver) -> String {
    match driver {
        Driver::Inbox => tr(
            "incluso in Windows, funzionante",
            "part of Windows, working",
        )
        .into(),
        Driver::Version(v) => tr!("{v} · funzionante", "{v} · working"),
        Driver::Problem(code) => tr!(
            "Il driver ha un problema (codice {code} in Gestione dispositivi).",
            "The driver has a problem (code {code} in Device Manager)."
        ),
        Driver::Missing => tr(
            "Il driver del produttore non è installato.",
            "The manufacturer's driver is not installed.",
        )
        .into(),
    }
}

fn firmware_text(new: Version) -> String {
    tr!(
        "Nuovo firmware {} disponibile. Si installa con il software ufficiale.",
        "New firmware {} available. Install it with the official software.",
        new
    )
}

fn notify(icon: &Path, title: &str, message: &str) {
    let toast = tauri_winrt_notification::Toast::new(hub_core::APP_ID)
        .title(title)
        .text1(message)
        .icon(
            icon,
            tauri_winrt_notification::IconCrop::Square,
            hub_core::APP_NAME,
        );
    if let Err(e) = toast.show() {
        tracing::warn!(error = %e, "update notification not shown");
    }
}

/// Runs `check`, again after a while when it fails and nobody is waiting.
fn attempts<T>(automatic: bool, check: impl Fn() -> Result<T, String>) -> Result<T, String> {
    let waits = if automatic { &ATTEMPTS[..] } else { &[0] };
    let mut last = Err(String::new());
    for wait in waits {
        std::thread::sleep(Duration::from_secs(*wait));
        last = check();
        if last.is_ok() {
            break;
        }
    }
    last
}

/// The latest release when newer than this build.
fn latest_release() -> Result<Option<Release>, String> {
    let r = http::get(LATEST_RELEASE, JSON_LIMIT, |_| {})?;
    if r.status != 200 {
        return Err(format!("HTTP {}", r.status));
    }
    let release = parse_release(&r.body)?;
    Ok(is_newer(&release.version, VERSION).then_some(release))
}

fn parse_release(body: &[u8]) -> Result<Release, String> {
    let json: Value = serde_json::from_slice(body).map_err(|e| e.to_string())?;
    let tag = json["tag_name"].as_str().ok_or("release without a tag")?;
    let version = tag.trim_start_matches('v').to_owned();
    parse_version(&version).ok_or("release tag is not a version")?;
    let name = format!("AJAZZ-HUB-Setup-{version}.exe");
    let asset = json["assets"]
        .as_array()
        .and_then(|a| a.iter().find(|a| a["name"].as_str() == Some(&name)))
        .ok_or("release without the setup")?;
    let url = asset["browser_download_url"]
        .as_str()
        .filter(|u| u.starts_with(DOWNLOADS))
        .ok_or("unexpected download address")?;
    let sha256 = asset["digest"]
        .as_str()
        .and_then(|d| d.strip_prefix("sha256:"))
        .filter(|d| d.len() == 64)
        .ok_or("setup without a checksum")?;
    Ok(Release {
        version,
        url: url.to_owned(),
        size: asset["size"].as_u64().unwrap_or(0) as usize,
        sha256: sha256.to_ascii_lowercase(),
    })
}

fn parse_version(v: &str) -> Option<[u32; 3]> {
    let mut parts = v.split('.').map(|p| p.parse().ok());
    let out = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(out)
}

fn is_newer(candidate: &str, current: &str) -> bool {
    matches!(
        (parse_version(candidate), parse_version(current)),
        (Some(a), Some(b)) if a > b
    )
}

/// Saves the setup in `dir`, only once its checksum is right.
fn download(
    release: &Release,
    dir: &Path,
    mut progress: impl FnMut(f32),
) -> Result<PathBuf, String> {
    let mut shown = 0.0;
    let r = http::get(&release.url, SETUP_LIMIT, |bytes| {
        let fraction = (bytes as f32 / release.size.max(1) as f32).min(1.0);
        if fraction - shown > 0.01 {
            shown = fraction;
            progress(fraction);
        }
    })?;
    if r.status != 200 {
        return Err(format!("HTTP {}", r.status));
    }
    if sha256(&r.body)? != release.sha256 {
        return Err(tr("file danneggiato", "damaged file").into());
    }
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!("AJAZZ-HUB-Setup-{}.exe", release.version));
    std::fs::write(&path, &r.body).map_err(|e| e.to_string())?;
    Ok(path)
}

pub(crate) fn sha256(data: &[u8]) -> Result<String, String> {
    use windows_sys::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};
    let mut hash = [0u8; 32];
    let len = u32::try_from(data.len()).map_err(|e| e.to_string())?;
    // SAFETY: Windows' own SHA-256 provider, buffers with their exact sizes.
    let status = unsafe {
        BCryptHash(
            BCRYPT_SHA256_ALG_HANDLE,
            std::ptr::null(),
            0,
            data.as_ptr(),
            len,
            hash.as_mut_ptr(),
            hash.len() as u32,
        )
    };
    if status != 0 {
        return Err(format!("SHA-256: {status:#x}"));
    }
    Ok(hash.iter().map(|b| format!("{b:02x}")).collect())
}

/// The folder the setup works on: this program's, when the setup put it
/// there; for any other copy the one of the installed app or, without one,
/// the usual folder, where the setup installs it.
fn folder_to_update(own: &Path, installed: Option<PathBuf>, usual: PathBuf) -> PathBuf {
    if own.join("uninstall.exe").exists() {
        return own.to_path_buf();
    }
    installed
        .filter(|dir| dir.join("ajazz-hub.exe").exists())
        .unwrap_or(usual)
}

/// Where the setup wrote that it installed the app.
fn installed_dir() -> Option<PathBuf> {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let key = wide(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\AjazzHub");
    let name = wide("InstallLocation");
    let mut text = [0u16; 1024];
    let mut size = size_of_val(&text) as u32;
    // SAFETY: texts ending in zero, and a live buffer with its size in bytes.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            text.as_mut_ptr().cast(),
            &mut size,
        )
    };
    let end = text.iter().position(|c| *c == 0)?;
    (status == 0 && end > 0).then(|| String::from_utf16_lossy(&text[..end]).into())
}

fn start_setup(setup: &Path) -> Result<(), String> {
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let own = exe.parent().ok_or("no folder")?;
    let local = std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA")?;
    let usual = Path::new(&local).join("Programs").join("AJAZZ HUB");
    let dir = folder_to_update(own, installed_dir(), usual);
    std::process::Command::new(setup)
        .arg("--update")
        .arg(dir)
        .arg(std::process::id().to_string())
        .creation_flags(DETACHED_PROCESS)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

fn published_firmware(source: Source) -> Result<Published, String> {
    let id = match source {
        Source::Ajazz(id) => id,
        Source::GoxlrMini => {
            let r = http::get(GOXLR_FIRMWARE, JSON_LIMIT, |_| {})?;
            if r.status != 200 {
                return Err(format!("HTTP {}", r.status));
            }
            return parse_goxlr(&r.body);
        }
    };
    let r = http::post_json(FIRMWARE, &format!("{{\"dev_id\":{id}}}"), JSON_LIMIT)?;
    parse_firmware(r.status, &r.body)
}

/// The attribute `miniVersion="1.2.1.49"` of the list.
fn parse_goxlr(body: &[u8]) -> Result<Published, String> {
    let text = String::from_utf8_lossy(body);
    let mut parts = text
        .split_once("miniVersion=\"")
        .and_then(|(_, rest)| rest.split_once('"'))
        .ok_or("list without the Mini's version")?
        .0
        .split('.')
        .map(|p| p.parse().ok());
    let mut next = || parts.next().flatten().ok_or("not a version");
    let version = [next()?, next()?, next()?, next()?];
    Ok(Published::Version(Version::Parts(version)))
}

/// `{"code":0,"data":{"version_str":"v108_oledv104",…}}`, or an error 500
/// "Record not found" for a model without published firmware.
fn parse_firmware(status: u32, body: &[u8]) -> Result<Published, String> {
    if status != 200 {
        return if body.starts_with(b"Record not found") {
            Ok(Published::Nothing)
        } else {
            Err(format!("HTTP {status}"))
        };
    }
    let json: Value = serde_json::from_slice(body).map_err(|e| e.to_string())?;
    if json["code"].as_i64() != Some(0) {
        return Err(format!("code {}", json["code"]));
    }
    json["data"]["version_str"]
        .as_str()
        .and_then(main_version)
        .map(|v| Published::Version(Version::Bcd(v)))
        .ok_or_else(|| "firmware without a version".into())
}

/// The main chip's version, the first part: its digits read as hexadecimal,
/// as the original app compares them.
fn main_version(text: &str) -> Option<u16> {
    let digits: String = text
        .split('_')
        .find(|p| !p.is_empty())?
        .chars()
        .filter(char::is_ascii_digit)
        .collect();
    u16::from_str_radix(&digits, 16).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release_json(tag: &str, name: &str, url: &str, digest: &str) -> Vec<u8> {
        serde_json::json!({
            "tag_name": tag,
            "assets": [{ "name": name, "browser_download_url": url, "digest": digest }],
        })
        .to_string()
        .into_bytes()
    }

    #[test]
    fn every_copy_has_a_folder_to_update() {
        let root = std::env::temp_dir().join(format!("hub-update-{}", std::process::id()));
        let [own, there, usual] = ["own", "there", "usual"].map(|n| root.join(n));
        for dir in [&own, &there] {
            std::fs::create_dir_all(dir).unwrap();
        }
        let to = |installed| folder_to_update(&own, installed, usual.clone());
        assert_eq!(to(None), usual);
        assert_eq!(to(Some(there.clone())), usual, "it is not there any more");
        std::fs::write(there.join("ajazz-hub.exe"), "").unwrap();
        assert_eq!(to(Some(there.clone())), there);
        std::fs::write(own.join("uninstall.exe"), "").unwrap();
        assert_eq!(to(Some(there)), own);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn versions_compare_as_numbers() {
        assert!(is_newer("1.10.0", "1.9.0"));
        assert!(is_newer("2.0.0", "1.9.9"));
        assert!(!is_newer("1.0.0", "1.0.0"));
        assert!(!is_newer("0.9.0", "1.0.0"));
        assert!(!is_newer("1.1", "1.0.0"));
        assert!(!is_newer("1.1.0-beta", "1.0.0"));
    }

    #[test]
    fn only_the_projects_setup_with_a_checksum_is_accepted() {
        let name = "AJAZZ-HUB-Setup-1.2.0.exe";
        let url = format!("{DOWNLOADS}v1.2.0/{name}");
        let digest = format!("sha256:{}", "a".repeat(64));
        let ok = parse_release(&release_json("v1.2.0", name, &url, &digest)).unwrap();
        assert_eq!(ok.version, "1.2.0");
        for (tag, name, url, digest) in [
            ("v1.2.0", name, "https://example.com/x.exe", digest.as_str()),
            ("v1.2.0", name, url.as_str(), ""),
            ("v1.2.0", "other.exe", url.as_str(), digest.as_str()),
            ("nightly", name, url.as_str(), digest.as_str()),
        ] {
            assert!(parse_release(&release_json(tag, name, url, digest)).is_err());
        }
    }

    #[test]
    fn sha256_of_a_known_text() {
        assert_eq!(
            sha256(b"abc").unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn firmware_answers() {
        let ok = br#"{"code":0,"data":{"version_str":"v108_oledv104"}}"#;
        assert_eq!(
            parse_firmware(200, ok),
            Ok(Published::Version(Version::Bcd(0x0108)))
        );
        assert_eq!(
            parse_firmware(500, b"Record not found"),
            Ok(Published::Nothing)
        );
        assert!(parse_firmware(500, b"oops").is_err());
        assert!(parse_firmware(200, b"{}").is_err());
        assert!(main_version("v302").unwrap() > 0x0301);
        assert_eq!(main_version("v"), None);
    }

    #[test]
    fn firmware_is_shown_only_when_there_is_one_to_look_for() {
        let ctx = egui::Context::default();
        let mut updates = Updates::new(&ctx, &std::env::temp_dir().join("hub-no-updates"), false);
        let id = Source::Ajazz(1);
        let mut device = Installed {
            title: "Test",
            firmware: Some(Version::Bcd(0x0114)),
            source: None,
            driver: None,
        };
        assert_eq!(updates.firmware_state(&device), None);
        device.source = Some(id);
        let mut answer = |found| {
            updates.tx.send(Message::Firmware(id, found)).unwrap();
            updates.poll(&[], false, &mut BTreeMap::new());
            updates.firmware_state(&device)
        };
        assert!(answer(Published::Failed).is_some());
        assert_eq!(answer(Published::Nothing), None);
        assert_eq!(answer(Published::Checking), None, "asked again");
        let version = Published::Version(Version::Bcd(0x0114));
        assert!(answer(version).unwrap().starts_with("1.14"));
    }

    #[test]
    fn goxlr_list() {
        let list = br#"<UpdateManifest version="1.4.3.110" miniVersion="1.2.1.49" />"#;
        let Ok(Published::Version(v)) = parse_goxlr(list) else {
            panic!("no version");
        };
        assert_eq!(v.to_string(), "1.2.1.49");
        assert!(v < Version::Parts([1, 3, 1, 50]) && v > Version::Parts([1, 1, 8, 90]));
        assert!(parse_goxlr(b"<html>").is_err());
        assert!(parse_goxlr(br#"miniVersion="1.2""#).is_err());
        assert_eq!(Version::Bcd(0x0301).to_string(), "3.01");
    }

    /// Asks the real servers: `cargo test -p hub-app -- --ignored online`.
    #[test]
    #[ignore]
    fn online_checks_and_download() {
        let version = Version::Bcd(0x0108);
        assert_eq!(
            published_firmware(Source::Ajazz(1379)),
            Ok(Published::Version(version))
        );
        assert!(matches!(
            published_firmware(Source::GoxlrMini),
            Ok(Published::Version(_))
        ));
        assert!(matches!(
            published_firmware(Source::Ajazz(1851)),
            Ok(Published::Nothing | Published::Version(_))
        ));
        let r = http::get(LATEST_RELEASE, JSON_LIMIT, |_| {}).unwrap();
        let release = parse_release(&r.body).unwrap();
        let dir = std::env::temp_dir().join("ajazz-hub-update-test");
        let path = download(&release, &dir, |_| {}).unwrap();
        assert!(std::fs::read(&path).unwrap().ends_with(b"AJZHUBPK"));
        let wrong = Release {
            sha256: "0".repeat(64),
            ..release
        };
        assert!(download(&wrong, &dir, |_| {}).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
