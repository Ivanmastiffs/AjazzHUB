//! Main window.

use crate::brand;
use crate::configurator::{self, ConfiguratorPage};
use crate::device_settings;
use crate::devices::ajazz::aj179_pro::{self, Mouse};
use crate::devices::ajazz::ak33_rgb::{self, Ak33};
use crate::devices::ajazz::ak820_pro::display::DisplayPage;
use crate::devices::elgato::stream_deck::{self, StreamDeck};
use crate::devices::logitech::g435::Headset;
use crate::devices::logitech::k120;
use crate::devices::logitech::mx_vertical::{self, MxVertical};
use crate::devices::tc_helicon::goxlr_mini::{self, Goxlr};
use crate::devices::{self, DevicesState};
use crate::launcher::{self, Launcher};
use crate::lighting::{self, LightingPage};
use crate::macro_page::{self, MacroPage};
use crate::profiles_page::{self, ProfilesPage};
use crate::theme::{self, palette};
use crate::tray::{Tray, TrayCommand};
use crate::ui_kit::{self, Icon};
use anyhow::{Result, anyhow};
use common::{APP_NAME, AppPaths, LICENSE, VERSION};
use config::{
    AppConfig, CloseAction, ConfigStore, KeyStore, Language, Loaded, LogLevel, ProfileStore, Theme,
};
use device::Model;
use eframe::egui::{self, Frame, Margin, RichText, ViewportCommand};
use i18n::tr;
use std::path::Path;
use std::sync::Arc;

/// Opens the main window and runs until it is closed.
pub fn run(paths: AppPaths, store: ConfigStore, loaded: Loaded) -> Result<()> {
    let icon_size = 128;
    // Proportions of the design screen on any monitor (see theme::fit_to_monitor).
    let zoom = theme::primary_screen_zoom();
    let hidden = starts_hidden(&loaded.config);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(APP_NAME)
            .with_visible(!hidden)
            .with_inner_size([1280.0 * zoom, 800.0 * zoom])
            .with_min_inner_size([720.0 * zoom, 480.0 * zoom])
            .with_icon(Arc::new(egui::IconData {
                rgba: brand::app_icon_rgba(icon_size),
                width: icon_size,
                height: icon_size,
            })),
        persist_window: true,
        persistence_path: Some(paths.window_state_file()),
        ..Default::default()
    };
    eframe::run_native(
        APP_NAME,
        options,
        Box::new(move |cc| Ok(Box::new(CygnusApp::new(&cc.egui_ctx, paths, store, loaded)))),
    )
    .map_err(|e| anyhow!("window system error: {e}"))
}

/// Started with Windows and asked to: only the notification-area icon.
fn starts_hidden(config: &AppConfig) -> bool {
    config.start_minimized && crate::autostart::launched_at_sign_in()
}

/// Categories of the settings page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SettingsTab {
    General,
    Appearance,
    Notifications,
    Updates,
    Diagnostics,
    About,
}

impl SettingsTab {
    const ALL: [Self; 6] = [
        Self::General,
        Self::Appearance,
        Self::Notifications,
        Self::Updates,
        Self::Diagnostics,
        Self::About,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::General => tr("Generali", "General"),
            Self::Appearance => tr("Aspetto", "Appearance"),
            Self::Notifications => tr("Notifiche", "Notifications"),
            Self::Updates => tr("Aggiornamenti", "Updates"),
            Self::Diagnostics => tr("Diagnostica", "Diagnostics"),
            Self::About => tr("Informazioni", "About"),
        }
    }

    fn icon(self) -> Icon {
        match self {
            Self::General => Icon::Sliders,
            Self::Appearance => Icon::Contrast,
            Self::Notifications => Icon::Bell,
            Self::Updates => Icon::Download,
            Self::Diagnostics => Icon::Pulse,
            Self::About => Icon::Info,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Launcher,
    Configurator,
    Macros,
    Lighting,
    Profiles,
    /// DPI levels and polling rate (mouse).
    Pointer,
    /// Microphone and routing of the sound (GoXLR Mini).
    Microphone,
    Routing,
    /// Plugins of the keys (Stream Deck).
    Plugins,
    /// Settings of the device (in the device bar).
    DeviceSettings,
    /// Settings of the app, from the home screen's gear: no device bar.
    Settings,
}

/// First page. Development builds accept `CYGNUS_PAGE=macro|configuratore|luci|profili`
/// to open a device page directly (UI checks); release builds always start home.
fn start_page() -> Option<Page> {
    if !cfg!(debug_assertions) {
        return None;
    }
    match std::env::var("CYGNUS_PAGE").as_deref() {
        Ok("macro") => Some(Page::Macros),
        Ok("configuratore") => Some(Page::Configurator),
        Ok("luci") => Some(Page::Lighting),
        Ok("profili") => Some(Page::Profiles),
        Ok("impostazioni") => Some(Page::DeviceSettings),
        Ok("plugin") => Some(Page::Plugins),
        _ => None,
    }
}

impl Page {
    /// Pages about the connected device: reachable only while it is
    /// connected (cable, receiver or Bluetooth).
    /// The display is configured in the Configuratore (click the LCD).
    /// Same order on every device: the configurator, the device's own page
    /// (Luci, Puntatore), then Macro, Profili and Impostazioni, so the shared
    /// pages sit in the same place whatever the device.
    const DEVICE: [Page; 5] = [
        Page::Configurator,
        Page::Lighting,
        Page::Macros,
        Page::Profiles,
        Page::DeviceSettings,
    ];

    /// The pages of the mouse.
    const MOUSE: [Page; 5] = [
        Page::Configurator,
        Page::Pointer,
        Page::Macros,
        Page::Profiles,
        Page::DeviceSettings,
    ];

    /// The pages of the AK33 RGB.
    const AK33: [Page; 4] = [
        Page::Configurator,
        Page::Lighting,
        Page::Macros,
        Page::Profiles,
    ];

    /// The pages of the GoXLR Mini; its configurator is the mixer.
    const GOXLR: [Page; 5] = [
        Page::Configurator,
        Page::Microphone,
        Page::Routing,
        Page::Lighting,
        Page::Profiles,
    ];

    /// The pages of the Stream Deck.
    const STREAMDECK: [Page; 4] = [
        Page::Configurator,
        Page::Plugins,
        Page::Profiles,
        Page::DeviceSettings,
    ];

    /// The pages of the MX Vertical.
    const VERTICAL: [Page; 4] = [
        Page::Configurator,
        Page::Pointer,
        Page::Profiles,
        Page::DeviceSettings,
    ];

    /// The pages of `model`.
    fn of(model: Model) -> &'static [Page] {
        match model {
            Model::Ak820Pro => &Self::DEVICE,
            Model::Ak33Rgb => &Self::AK33,
            Model::Aj179Pro => &Self::MOUSE,
            Model::GoxlrMini => &Self::GOXLR,
            // Volumes and battery, on one page.
            Model::G435 => &[Page::Configurator],
            Model::StreamDeck => &Self::STREAMDECK,
            Model::MxVertical => &Self::VERTICAL,
            // Only to be seen.
            Model::K120 => &[Page::Configurator],
        }
    }

    fn needs_device(self) -> bool {
        Self::DEVICE.contains(&self) || Self::MOUSE.contains(&self) || Self::GOXLR.contains(&self)
    }

    fn mouse_page(self) -> Option<aj179_pro::Page> {
        Some(match self {
            Page::Configurator => aj179_pro::Page::Configurator,
            Page::Pointer => aj179_pro::Page::Pointer,
            Page::Macros => aj179_pro::Page::Macros,
            Page::Profiles => aj179_pro::Page::Profiles,
            Page::DeviceSettings => aj179_pro::Page::Settings,
            _ => return None,
        })
    }

    fn vertical_page(self) -> Option<mx_vertical::Page> {
        Some(match self {
            Page::Configurator => mx_vertical::Page::Configurator,
            Page::Pointer => mx_vertical::Page::Pointer,
            Page::Profiles => mx_vertical::Page::Profiles,
            Page::DeviceSettings => mx_vertical::Page::Settings,
            _ => return None,
        })
    }

    fn ak33_page(self) -> Option<ak33_rgb::Page> {
        Some(match self {
            Page::Configurator => ak33_rgb::Page::Configurator,
            Page::Lighting => ak33_rgb::Page::Lighting,
            Page::Macros => ak33_rgb::Page::Macros,
            Page::Profiles => ak33_rgb::Page::Profiles,
            _ => return None,
        })
    }

    fn goxlr_page(self) -> Option<goxlr_mini::Page> {
        Some(match self {
            Page::Configurator => goxlr_mini::Page::Mixer,
            Page::Microphone => goxlr_mini::Page::Microphone,
            Page::Routing => goxlr_mini::Page::Routing,
            Page::Lighting => goxlr_mini::Page::Lighting,
            Page::Profiles => goxlr_mini::Page::Profiles,
            _ => return None,
        })
    }

    fn streamdeck_page(self) -> Option<stream_deck::Page> {
        Some(match self {
            Page::Configurator => stream_deck::Page::Keys,
            Page::Plugins => stream_deck::Page::Plugins,
            Page::Profiles => stream_deck::Page::Profiles,
            Page::DeviceSettings => stream_deck::Page::Settings,
            _ => return None,
        })
    }

    fn icon(self, model: Model) -> Icon {
        match self {
            Page::Launcher => Icon::Devices,
            Page::Configurator if matches!(model, Model::Aj179Pro | Model::MxVertical) => {
                Icon::Mouse
            }
            Page::Configurator if matches!(model, Model::GoxlrMini | Model::G435) => Icon::Sliders,
            Page::Configurator if model == Model::StreamDeck => Icon::Grid,
            Page::Configurator => Icon::Keyboard,
            Page::Microphone => Icon::Pulse,
            Page::Routing => Icon::Grid,
            Page::Macros => Icon::Macro,
            Page::Plugins => Icon::Plug,
            Page::Lighting => Icon::Light,
            Page::Profiles => Icon::Profiles,
            Page::Pointer => Icon::Pointer,
            Page::DeviceSettings | Page::Settings => Icon::Sliders,
        }
    }

    /// The name in the device bar of `model`.
    fn label_for(self, model: Model) -> &'static str {
        match self {
            Page::Configurator if model == Model::GoxlrMini => "Mixer",
            Page::Configurator if model == Model::G435 => "Audio",
            Page::Configurator if model == Model::K120 => tr("Tastiera", "Keyboard"),
            Page::Configurator if model == Model::StreamDeck => tr("Tasti", "Keys"),
            _ => self.label(),
        }
    }

    fn label(self) -> &'static str {
        match self {
            Page::Launcher => tr("Dispositivi", "Devices"),
            Page::Configurator => tr("Configuratore", "Configurator"),
            Page::Macros => tr("Macro", "Macros"),
            Page::Plugins => tr("Plugin", "Plugins"),
            Page::Lighting => tr("Luci", "Lighting"),
            Page::Profiles => tr("Profili", "Profiles"),
            Page::Pointer => tr("Puntatore", "Pointer"),
            Page::Microphone => tr("Microfono", "Microphone"),
            Page::Routing => tr("Instradamento", "Routing"),
            Page::DeviceSettings | Page::Settings => tr("Impostazioni", "Settings"),
        }
    }
}

/// Message shown in the status bar.
enum Status {
    Info(String),
    Error(String),
}

struct CygnusApp {
    paths: AppPaths,
    store: ConfigStore,
    config: AppConfig,
    page: Page,
    status: Option<Status>,
    tray: Option<Tray>,
    /// Started with Windows in the notification area: the window is hidden
    /// again on the first frame, because eframe shows it after painting
    /// that frame whatever the viewport asked for.
    start_hidden: bool,
    /// Started hidden and not opened yet: the window is cloaked (see
    /// crate::veil).
    veiled: bool,
    /// Another launch of the app while it runs: show the window.
    activation: Option<std::sync::mpsc::Receiver<()>>,
    /// Look for what this copy was started with.
    just_started: bool,
    /// The page of the plugins is wanted, once the Stream Deck is there.
    to_plugins: bool,
    devices: DevicesState,
    clock_sync: crate::devices::ajazz::ak820_pro::clock_sync::ClockSync,
    updates: crate::updates::Updates,
    lighting: LightingPage,
    display: DisplayPage,
    configurator: ConfiguratorPage,
    macros: MacroPage,
    mouse: Mouse,
    ak33: Ak33,
    goxlr: Goxlr,
    headset: Headset,
    vertical: MxVertical,
    streamdeck: StreamDeck,
    /// The device the pages are about (opened from the home screen).
    focused: Model,
    profiles: ProfilesPage,
    /// Device page to open once the device is detected (development builds).
    start_page: Option<Page>,
    launcher: Launcher,
    quitting: bool,
    /// Text of the status message on screen and when it appeared (for the fade).
    status_shown: Option<(String, f64)>,
    /// Home → configurator transition in progress.
    flight: Option<Flight>,
    /// Category shown on the settings page.
    settings_tab: SettingsTab,
    /// When the side and bottom bars started entering (home screen left).
    chrome_since: Option<f64>,
    /// When the panel of the device page began to come in: with the bars,
    /// or alone when going from a device straight to another.
    panel_since: f64,
    /// When the bars last entered: names the selection drop, kept while
    /// they leave so that the drop runs to the item clicked.
    bars_entered: f64,
    /// When the bars started leaving (back to the home screen).
    leaving: Option<f64>,
    /// The device page left for the home screen, fading out over it while
    /// the bars leave.
    ghost: Option<Page>,
    /// Time of the page animations (see `ui`), in seconds.
    anim_clock: f64,
    device_settings: device_settings::DeviceSettingsPage,
    /// Windows starts Cygnus at sign-in (read from the registry at start).
    autostart: bool,
    /// Zoom and window size fitted to the monitor (see `theme::fit_to_monitor`).
    fitted: bool,
    /// Opacity of the settings while their sidebar slides in.
    settings_fade: f32,
}

/// Duration of the bars sliding in, in seconds.
const CHROME_SLIDE: f64 = 0.5;

/// The device photo moving from the home screen to its place in the
/// configurator, while the rest of the page fades in.
#[derive(Clone, Copy)]
struct Flight {
    from: egui::Rect,
    start: f64,
    /// From the configurator back to the home screen.
    back: bool,
    /// Not from its other place (a page without the photo, or another
    /// device): it comes forward, fading in.
    appear: bool,
}

impl Flight {
    const SECONDS: f64 = 0.55;

    /// 0..1, linear in time.
    fn progress(&self, now: f64) -> f32 {
        ((now - self.start) / Self::SECONDS).clamp(0.0, 1.0) as f32
    }
}

/// Where a device page sits: the window without the bars and the margins.
fn ghost_rect(ctx: &egui::Context) -> egui::Rect {
    let screen = ctx.content_rect();
    egui::Rect::from_min_max(
        egui::pos2(screen.left() + 212.0 + 24.0, screen.top() + 18.0),
        egui::pos2(screen.right() - 16.0, screen.bottom() - 30.0 - 8.0),
    )
}

/// The layer of the device page fading out over the home screen: under
/// the leaving bars and the photo, click-through.
fn ghost_area(rect: egui::Rect) -> egui::Area {
    egui::Area::new(egui::Id::unique("leaving-page"))
        .order(egui::Order::Middle)
        .constrain(false)
        .interactable(false)
        .fade_in(false)
        .fixed_pos(rect.min)
}

/// Opacity of the device page left for the home screen: gone by half of
/// the way back.
fn page_out(t: f32) -> f32 {
    let x = (t / 0.5).clamp(0.0, 1.0);
    1.0 - x * x * (3.0 - 2.0 * x)
}

/// The home screen coming back: in the second half, once the page is gone.
fn home_in(t: f32) -> f32 {
    let x = ((t - 0.5) / 0.5).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Slow start, slow end.
fn ease_in_out_cubic(t: f32) -> f32 {
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

/// A photo that becomes a drawing on its page, `home` (1..0) of the way from
/// there: how much it leans, then the opacity of the drawing over it and its
/// own. It is straight before the drawing shows, and goes only once covered.
fn into_drawing(home: f32) -> (f32, f32, f32) {
    let smooth = |x: f32| {
        let x = x.clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    };
    (
        smooth((home - 0.5) / 0.5),
        smooth((0.5 - home) / 0.4),
        (home / 0.1).clamp(0.0, 1.0),
    )
}

/// Brings the window up: from the notification area, the taskbar or behind
/// other windows.
fn show_window(ctx: &egui::Context) {
    ctx.send_viewport_cmd(ViewportCommand::Visible(true));
    ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
    ctx.send_viewport_cmd(ViewportCommand::Focus);
}

/// Opacity of the page around the moving photo: it appears in the second
/// part of the flight.
fn page_fade(t: f32) -> f32 {
    let x = ((t - 0.3) / 0.7).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

impl CygnusApp {
    fn new(ctx: &egui::Context, paths: AppPaths, store: ConfigStore, loaded: Loaded) -> Self {
        // First: some of what follows keeps the names it is made with.
        i18n::set_english(loaded.config.language == Language::English);
        let mut start_hidden = starts_hidden(&loaded.config);
        let tray = match Tray::create(ctx) {
            Ok(tray) => Some(tray),
            Err(e) => {
                tracing::warn!(error = %e, "notification-area icon unavailable");
                // No icon to show the window from: keep it shown.
                start_hidden = false;
                None
            }
        };
        if start_hidden {
            tracing::info!("started with Windows: notification-area icon only");
            crate::veil::set(true);
        }
        // A Run value from an older version starts without the argument
        // that keeps the window hidden: bring it up to date.
        crate::autostart::refresh();
        let status = loaded.problem.as_ref().map(|problem| {
            Status::Error(match &loaded.quarantined {
                Some(moved) => tr!(
                    "Impostazioni non valide, ripristinati i valori predefiniti. Copia del file: {}", "Invalid settings, defaults restored. Copy of the file: {}",
                    moved.display()
                ),
                None => tr!("Impostazioni non utilizzabili, uso i valori predefiniti: {problem}", "Settings unusable, using the defaults: {problem}"),
            })
        });
        let devices =
            DevicesState::start(ctx, &paths.data_dir, loaded.config.battery_notifications);
        let notices = devices.notices();
        let updates =
            crate::updates::Updates::new(ctx, &paths.data_dir, loaded.config.check_updates);
        let mut app = Self {
            updates,
            lighting: LightingPage::new(),
            profiles: ProfilesPage::new(
                ProfileStore::new(paths.profiles_dir()),
                paths.display_media_dir(),
            ),
            display: DisplayPage::new(ctx, paths.display_media_dir()),
            configurator: ConfiguratorPage::new(Some(KeyStore::new(paths.keys_file()))),
            macros: MacroPage::default(),
            mouse: Mouse::new(ctx, Some(config::MouseStore::new(paths.mouse_file()))),
            ak33: Ak33::new(ctx),
            goxlr: Goxlr::new(ctx, paths.goxlr_file(), paths.goxlr_profiles_file()),
            headset: Headset::new(ctx, notices.clone()),
            vertical: MxVertical::new(ctx, paths.mx_vertical_file(), notices),
            streamdeck: StreamDeck::new(ctx, &paths),
            focused: Model::Ak820Pro,
            launcher: Launcher::default(),
            flight: None,
            settings_tab: SettingsTab::General,
            chrome_since: None,
            panel_since: 0.0,
            bars_entered: 0.0,
            leaving: None,
            ghost: None,
            anim_clock: 0.0,
            device_settings: Default::default(),
            autostart: crate::autostart::enabled(),
            fitted: false,
            settings_fade: 1.0,
            paths,
            store,
            config: loaded.config,
            page: Page::Launcher,
            start_page: start_page(),
            status,
            tray,
            start_hidden,
            veiled: start_hidden,
            activation: crate::activation::listen(ctx.clone()),
            just_started: true,
            to_plugins: false,
            devices,
            clock_sync: Default::default(),
            quitting: false,
            status_shown: None,
        };
        if let Some(tray) = &app.tray {
            tray.retranslate();
        }
        theme::install(ctx);
        theme::set_animations(ctx, app.config.animations);
        let models = configurator::profiles().map(|p| p.model);
        for model in models.into_iter().chain([Model::GoxlrMini]) {
            if let Some(color) = app.config.device_colors.get(&format!("{model:?}")) {
                configurator::set_color(model, color);
            }
        }
        app.apply_theme(ctx);
        if !app.config.autostart_default_applied {
            app.autostart = crate::autostart::apply_default(&mut app.config);
            app.save_config();
        }
        app
    }

    fn apply_theme(&self, ctx: &egui::Context) {
        theme::set_oled(ctx, self.config.theme == Theme::Oled);
        ctx.set_theme(match self.config.theme {
            Theme::System => egui::ThemePreference::System,
            Theme::Light => egui::ThemePreference::Light,
            Theme::Dark | Theme::Oled => egui::ThemePreference::Dark,
        });
    }

    fn handle_lighting_event(&mut self, event: lighting::Event) {
        match event {
            lighting::Event::Applied(l) => {
                tracing::info!("lighting applied");
                self.config.applied_lighting = Some(l);
                self.save_config();
                self.status = Some(Status::Info(
                    tr("Luci applicate", "Lighting applied").into(),
                ));
            }
            lighting::Event::Info(t) => self.status = Some(Status::Info(t)),
            lighting::Event::Error(t) => {
                tracing::warn!(error = %t, "lighting page");
                self.status = Some(Status::Error(t));
            }
        }
    }

    fn handle_mouse_event(&mut self, event: aj179_pro::Event) {
        match event {
            aj179_pro::Event::Info(t) => self.status = Some(Status::Info(t)),
            aj179_pro::Event::Error(t) => {
                tracing::warn!(error = %t, "mouse");
                self.status = Some(Status::Error(t));
            }
        }
    }

    fn handle_ak33_event(&mut self, event: ak33_rgb::Event) {
        match event {
            ak33_rgb::Event::Info(t) => self.status = Some(Status::Info(t)),
            ak33_rgb::Event::Error(t) => {
                tracing::warn!(error = %t, "ak33");
                self.status = Some(Status::Error(t));
            }
        }
    }

    fn handle_goxlr_event(&mut self, event: goxlr_mini::Event) {
        match event {
            goxlr_mini::Event::Info(t) => self.status = Some(Status::Info(t)),
            goxlr_mini::Event::Error(t) => {
                tracing::warn!(error = %t, "goxlr");
                self.status = Some(Status::Error(t));
            }
        }
    }

    /// The device of the pages is connected.
    fn device_ready(&self) -> bool {
        match self.focused {
            Model::GoxlrMini => self.goxlr.present(),
            Model::G435 => self.headset.present(),
            Model::StreamDeck => self.streamdeck.present(),
            Model::MxVertical => self.vertical.present(),
            model => launcher::model_present(self.devices.snapshot(), model),
        }
    }

    /// The device named in the status bar.
    fn connected_summary(&self) -> Option<String> {
        if self.focused == Model::GoxlrMini && self.goxlr.present() {
            let link = device::Connection::UsbCable;
            return Some(format!("{} · {link}", Model::GoxlrMini.name()));
        }
        if self.focused == Model::StreamDeck && self.streamdeck.present() {
            let link = device::Connection::UsbCable;
            return Some(format!("{} · {link}", stream_deck::title()));
        }
        if self.focused == Model::G435
            && let Some(link) = self.headset.connection()
        {
            return Some(format!("{} · {link}", Model::G435.name()));
        }
        if self.focused == Model::MxVertical
            && let Some(link) = self.vertical.connection()
        {
            return Some(format!("{} · {link}", Model::MxVertical.name()));
        }
        self.devices.connected_summary(self.focused)
    }

    fn handle_configurator_event(&mut self, event: configurator::Event) {
        match event {
            configurator::Event::Info(t) => self.status = Some(Status::Info(t)),
            configurator::Event::Error(t) => {
                tracing::warn!(error = %t, "configurator");
                self.status = Some(Status::Error(t));
            }
        }
    }

    fn handle_profile_event(&mut self, ctx: &egui::Context, event: profiles_page::Event) {
        match event {
            profiles_page::Event::Info(t) => self.status = Some(Status::Info(t)),
            profiles_page::Event::Error(t) => {
                tracing::warn!(error = %t, "profiles page");
                self.status = Some(Status::Error(t));
            }
            profiles_page::Event::ActiveRenamed(name) => {
                self.config.active_profile = name;
                self.save_config();
                self.status = Some(Status::Info(
                    tr("Profili aggiornati", "Profiles updated").into(),
                ));
            }
            profiles_page::Event::Applied(applied) => {
                // Record whatever reached the keyboard, even after a failure.
                let keys_saved = if applied.key_writes.is_empty() {
                    Ok(())
                } else {
                    self.configurator.keymaps.adopt(applied.key_writes)
                };
                if let Some(l) = applied.lighting {
                    self.lighting.show_applied(&l);
                    self.config.applied_lighting = Some(l);
                }
                if let Some((path, fit, image)) = applied.display {
                    self.display.record_sent(ctx, path, fit, image);
                }
                let ok = applied.error.is_none();
                self.config.active_profile = ok.then(|| applied.name.clone());
                self.save_config();
                self.status = Some(match (applied.error, keys_saved) {
                    (Some(e), _) => {
                        tracing::warn!(error = %e, profile = %applied.name, "profile not fully applied");
                        Status::Error(tr!(
                            "Profilo «{}» applicato solo in parte. Errore in {e}",
                            "Profile “{}” applied only in part. Error in {e}",
                            applied.name
                        ))
                    }
                    (None, Err(e)) => Status::Error(tr!(
                        "Profilo «{}» applicato, ma tasti non salvati sul PC: {e}",
                        "Profile “{}” applied, but keys not saved on the PC: {e}",
                        applied.name
                    )),
                    (None, Ok(())) => {
                        tracing::info!(profile = %applied.name, "profile applied");
                        Status::Info(tr!(
                            "Profilo «{}» applicato",
                            "Profile “{}” applied",
                            applied.name
                        ))
                    }
                });
            }
        }
    }

    /// Firmware and driver of the connected devices, as far as they are known.
    fn installed(&self) -> Vec<crate::updates::Installed> {
        use crate::updates::{Driver, Installed, Source, Version};
        let mut out: Vec<Installed> = Vec::new();
        let connected = self
            .devices
            .snapshot()
            .into_iter()
            .flat_map(|s| s.recognised().filter(|d| devices::connection_present(d)));
        for d in connected {
            let Some(model) = d.recognition.as_ref().and_then(|r| r.model) else {
                continue;
            };
            let mut new = Installed {
                title: model.name(),
                firmware: None,
                source: None,
                driver: None,
            };
            new.firmware = d
                .telemetry
                .as_ref()
                .and_then(|t| t.firmware)
                .filter(|f| f.component == device::FirmwareComponent::Keyboard)
                .map(|f| Version::Bcd(f.raw));
            if model == Model::Aj179Pro
                && let Some((version, id)) = self.mouse.firmware()
            {
                new.firmware = (version != 0).then_some(Version::Bcd(version));
                new.source = Some(Source::Ajazz(id));
            }
            let interfaces = d.device.interfaces.iter();
            let drivers: Vec<_> = interfaces
                .filter_map(|i| i.function_driver.as_ref())
                .collect();
            let problem = drivers.iter().filter_map(|d| d.problem_code);
            new.driver = match problem.max() {
                Some(code) if code != 0 => Some(Driver::Problem(code)),
                _ if !drivers.is_empty() && drivers.iter().all(|d| d.is_inbox()) => {
                    Some(Driver::Inbox)
                }
                _ => None,
            };
            // The same device can be connected in two ways.
            match out.iter_mut().find(|i| i.title == new.title) {
                Some(old) => {
                    old.firmware = old.firmware.or(new.firmware);
                    old.source = old.source.or(new.source);
                }
                None => out.push(new),
            }
        }
        out.extend(self.goxlr.installed());
        out
    }

    fn poll_updates(&mut self, ctx: &egui::Context) {
        let installed = self.installed();
        let before = self.config.announced_versions.clone();
        let event = self.updates.poll(
            &installed,
            self.config.check_updates,
            &mut self.config.announced_versions,
        );
        if before != self.config.announced_versions
            && let Err(e) = self.store.save(&self.config)
        {
            tracing::warn!(error = %e, "announced versions not saved");
        }
        match event {
            Some(crate::updates::Event::Info(t)) => self.status = Some(Status::Info(t)),
            Some(crate::updates::Event::Error(t)) => self.status = Some(Status::Error(t)),
            Some(crate::updates::Event::Quit) => self.quit(ctx),
            None => {}
        }
    }

    fn quit(&mut self, ctx: &egui::Context) {
        self.quitting = true;
        // A hidden window does not act on Close.
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }

    fn save_config(&mut self) {
        match self.store.save(&self.config) {
            Ok(()) => {
                tracing::debug!(config = ?self.config, "settings saved");
                self.status = Some(Status::Info(
                    tr("Impostazioni salvate", "Settings saved").into(),
                ));
            }
            Err(e) => {
                tracing::error!(error = %e, "cannot save settings");
                self.status = Some(Status::Error(tr!(
                    "Impossibile salvare le impostazioni: {e}",
                    "Cannot save the settings: {e}"
                )));
            }
        }
    }

    /// Shows the window, uncloaked the first time after a hidden start.
    fn show(&mut self, ctx: &egui::Context) {
        if std::mem::take(&mut self.veiled) {
            crate::veil::set(false);
        }
        show_window(ctx);
    }

    fn handle_tray(&mut self, ctx: &egui::Context) {
        let opened = (self.activation.as_ref()).is_some_and(|rx| rx.try_iter().count() > 0);
        if std::mem::take(&mut self.just_started) || opened {
            // Opened by a link: the window comes only if it is needed.
            let needed = self.streamdeck.collect();
            self.to_plugins |= needed == Some(true);
            if needed.unwrap_or(opened) {
                self.show(ctx);
            }
        }
        if self.streamdeck.calls() {
            self.to_plugins = true;
            self.show(ctx);
        }
        let Some(tray) = &self.tray else { return };
        let commands: Vec<_> = tray.commands.try_iter().collect();
        for cmd in commands {
            tracing::debug!(?cmd, "tray command");
            match cmd {
                TrayCommand::Show => self.show(ctx),
                TrayCommand::Quit => self.quit(ctx),
            }
        }
    }

    fn handle_close(&mut self, ctx: &egui::Context) {
        let (close_requested, minimized) =
            ctx.input(|i| (i.viewport().close_requested(), i.viewport().minimized));
        if self.tray.is_none() || self.quitting {
            return;
        }
        if close_requested && self.config.on_close == CloseAction::Tray {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            tracing::info!("window hidden to the notification area");
        }
        // Minimised to the notification area: hidden, and restored (not
        // minimised) when it is shown again from the icon.
        if minimized == Some(true) && self.config.minimize_to_tray {
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        }
    }

    fn navigation(&mut self, ui: &mut egui::Ui, device_ready: bool) {
        if nav_logo(ui) {
            self.page = Page::Launcher;
        }
        ui.spacing_mut().item_spacing.y = 2.0;
        let mut pages = vec![Page::Launcher];
        if device_ready {
            pages.extend(Page::of(self.focused));
        }
        // The selection flows from the old item to the new one. A new id
        // each time the bars come in, so it starts in place.
        let slot = ui.painter().add(egui::Shape::Noop);
        let mut selected = None;
        let shown = self.page;
        for page in pages {
            let item = ui_kit::nav_item(
                ui,
                page.icon(self.focused),
                page.label_for(self.focused),
                shown == page,
            );
            if page == shown {
                selected = Some(item.rect);
            }
            if item.clicked() {
                self.page = page;
            }
        }
        if let Some(target) = selected {
            let id = egui::Id::unique(("nav-highlight", self.bars_entered.to_bits()));
            ui_kit::nav_highlight(ui, slot, id, target);
        }
        if device_ready {
            self.companion_arrow(ui);
        }
    }

    /// The settings' sidebar: back to the devices, then the categories, laid
    /// out as the device pages' one.
    fn settings_navigation(&mut self, ui: &mut egui::Ui) {
        if nav_logo(ui) {
            self.page = Page::Launcher;
        }
        ui.spacing_mut().item_spacing.y = 2.0;
        if ui_kit::nav_item(ui, Icon::Devices, Page::Launcher.label(), false).clicked() {
            self.page = Page::Launcher;
        }
        let slot = ui.painter().add(egui::Shape::Noop);
        let mut selected = None;
        for tab in SettingsTab::ALL {
            let item = ui_kit::nav_item(ui, tab.icon(), tab.label(), self.settings_tab == tab);
            if tab == self.settings_tab {
                selected = Some(item.rect);
            }
            if item.clicked() {
                self.settings_tab = tab;
            }
        }
        if let Some(target) = selected {
            let id = egui::Id::unique(("settings-highlight", self.bars_entered.to_bits()));
            ui_kit::nav_highlight(ui, slot, id, target);
        }
    }

    /// Status line: latest message (confirmations fade out after a few
    /// seconds, errors stay) and, on the right, the connected device.
    fn status_bar(&mut self, ui: &mut egui::Ui) {
        let p = palette(ui);
        let now = ui.input(|i| i.time);
        let (text, color, is_error) = match &self.status {
            Some(Status::Info(t)) => (Some(t.clone()), p.success, false),
            Some(Status::Error(t)) => (Some(t.clone()), p.error, true),
            None => (None, p.text_muted, false),
        };
        if text.as_ref() != self.status_shown.as_ref().map(|(t, _)| t) {
            self.status_shown = text.clone().map(|t| (t, now));
        }
        const VISIBLE: f64 = 5.0;
        let fade = f64::from(theme::anim(0.6)).max(1e-3);
        let opacity = match (&self.status_shown, is_error) {
            (Some(_), true) => 1.0,
            (Some((_, since)), false) => {
                let age = now - since;
                if age < VISIBLE {
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_secs_f64(VISIBLE - age));
                }
                if age > VISIBLE && age < VISIBLE + fade {
                    ui.ctx().request_repaint();
                }
                (1.0 - ((age - VISIBLE) / fade).clamp(0.0, 1.0)) as f32
            }
            (None, _) => 0.0,
        };

        ui.horizontal_centered(|ui| {
            if let Some(t) = &text
                && opacity > 0.0
            {
                ui.scope(|ui| {
                    ui.multiply_opacity(opacity);
                    ui_kit::dot(ui, color);
                    ui.label(RichText::new(t).small().color(if is_error {
                        p.error
                    } else {
                        p.text_secondary
                    }));
                });
            } else {
                ui_kit::dot(ui, p.text_muted.gamma_multiply(0.6));
                ui.label(
                    RichText::new(tr("Pronto", "Ready"))
                        .small()
                        .color(p.text_muted),
                );
            }
            ui.with_layout(
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| match self.connected_summary() {
                    Some(summary) => {
                        ui.label(RichText::new(summary).small().color(p.text_secondary));
                        ui_kit::dot(ui, p.success);
                    }
                    None => {
                        ui.label(
                            RichText::new(tr("Nessuna periferica connessa", "No device connected"))
                                .small()
                                .color(p.text_muted),
                        );
                        ui_kit::dot(ui, p.text_muted);
                    }
                },
            );
        });
    }

    fn handle_device_settings_event(&mut self, event: device_settings::Event) {
        match event {
            device_settings::Event::Info(t) => self.status = Some(Status::Info(t)),
            device_settings::Event::Error(t) => {
                tracing::warn!(error = %t, "device settings");
                self.status = Some(Status::Error(t));
            }
            device_settings::Event::Applied(t) => {
                self.save_config();
                self.status = Some(Status::Info(t));
            }
        }
    }

    /// Settings of the app, from the gear on the home screen: the chosen
    /// category, picked in the settings' own sidebar.
    fn settings_page(&mut self, ui: &mut egui::Ui) {
        let before = self.config.clone();
        let mut open_logs = false;
        let tab = self.settings_tab;
        ui_kit::page_header(ui, tab.label(), None);
        egui::ScrollArea::vertical()
            .id_salt(("settings", tab as u8))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_max_width(820.0);
                match tab {
                    SettingsTab::General => self.settings_general(ui),
                    SettingsTab::Appearance => self.settings_appearance(ui),
                    SettingsTab::Notifications => ui_kit::panel(ui, |ui| {
                        ui_kit::setting_row(ui, tr("Batteria scarica", "Low battery"), tr("Un avviso di Windows quando la batteria di una periferica senza fili sta per esaurirsi.", "A Windows notification when the battery of a wireless device is running low."), |ui| {
                            ui_kit::toggle(ui, &mut self.config.battery_notifications);
                        });
                    }),
                    SettingsTab::Updates => {
                        let installed = self.installed();
                        self.updates
                            .page(ui, &installed, &mut self.config.check_updates);
                    }
                    SettingsTab::Diagnostics => ui_kit::panel(ui, |ui| {
                        ui_kit::setting_row(ui, tr("Livello di log", "Log level"), tr("Quanti dettagli scrivere nei file di log: alzalo solo per indagare su un problema.", "How much detail to write in the log files: raise it only to look into a problem."), |ui| {
                            ui_kit::dropdown(
                                ui,
                                "log_level",
                                &mut self.config.log_level,
                                &LogLevel::ALL.map(|level| (level, log_level_label(level))),
                            );
                        });
                        ui_kit::divider(ui);
                        ui_kit::row(
                            ui,
                            tr("Impostazioni", "Settings"),
                            self.store.path().display().to_string(),
                        );
                        ui_kit::row(ui, "Log", self.paths.log_dir.display().to_string());
                        ui.add_space(8.0);
                        open_logs = ui
                            .button(tr("Apri cartella dei log", "Open the log folder"))
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked();
                    }),
                    SettingsTab::About => {
                        ui_kit::panel(ui, |ui| {
                            ui_kit::row(ui, tr("Versione", "Version"), VERSION);
                            ui_kit::row(ui, tr("Licenza", "Licence"), LICENSE);
                        });
                        ui_kit::note(
                            ui,
                            tr(
                                "Cygnus è un progetto indipendente, non affiliato né approvato dai produttori delle \
                                 periferiche. Marchi, nomi e fotografie dei prodotti sono di proprietà \
                                 dei rispettivi titolari e sono usati solo per identificare le periferiche.",
                                "Cygnus is an independent project, not affiliated with or endorsed by the \
                                 makers of the devices. Trademarks, product names and photographs are the \
                                 property of their respective owners and are used only to identify the devices.",
                            ),
                        );
                    }
                }
            });

        if open_logs {
            self.open_folder(&self.paths.log_dir.clone());
        }
        if self.config != before {
            if self.config.theme != before.theme {
                self.apply_theme(ui.ctx());
            }
            if self.config.language != before.language {
                i18n::set_english(self.config.language == Language::English);
                if let Some(tray) = &self.tray {
                    tray.retranslate();
                }
            }
            if self.config.animations != before.animations {
                theme::set_animations(ui.ctx(), self.config.animations);
            }
            self.save_config();
        }
    }

    /// Language, start and window.
    fn settings_general(&mut self, ui: &mut egui::Ui) {
        let tray_available = self.tray.is_some();
        ui_kit::panel(ui, |ui| {
            ui_kit::section(ui, "", |ui| {
                ui_kit::setting_row(
                    ui,
                    tr("Lingua", "Language"),
                    tr(
                        "La lingua dei testi dell'app.",
                        "The language of the app's texts.",
                    ),
                    |ui| {
                        ui_kit::dropdown(
                            ui,
                            "language",
                            &mut self.config.language,
                            &[
                                (Language::English, "English"),
                                (Language::Italian, "Italiano"),
                            ],
                        );
                    },
                );
            });
            ui_kit::section(ui, tr("Avvio", "Start-up"), |ui| {
                ui_kit::setting_row(
                    ui,
                    tr("Avvia con Windows", "Start with Windows"),
                    tr(
                        "Apre Cygnus all'accesso a Windows, così le impostazioni delle periferiche sono attive da subito.",
                        "Opens Cygnus when you sign in to Windows, so your devices' settings are active from the start.",
                    ),
                    |ui| {
                        let mut on = self.autostart;
                        if ui_kit::toggle(ui, &mut on).changed() {
                            match crate::autostart::set(on) {
                                Ok(()) => self.autostart = on,
                                Err(e) => self.status = Some(Status::Error(e)),
                            }
                        }
                    },
                );
                // Everything about the notification area needs its icon.
                let off = (!tray_available).then_some(tr("Non disponibile", "Not available"));
                ui_kit::unavailable(ui, off, |ui| {
                    ui_kit::setting_row(
                        ui,
                        tr("Avvia ridotta a icona", "Start minimised"),
                        tr(
                            "All'avvio con Windows resta nell'area di notifica, senza aprire la finestra.",
                            "When started with Windows it stays in the notification area, without opening the window.",
                        ),
                        |ui| {
                            ui.add_enabled_ui(self.autostart, |ui| {
                                ui_kit::toggle(ui, &mut self.config.start_minimized);
                            });
                        },
                    );
                });
            });
            ui_kit::section(ui, tr("Finestra", "Window"), |ui| {
                let off = (!tray_available).then_some(tr("Non disponibile", "Not available"));
                ui_kit::unavailable(ui, off, |ui| {
                    ui_kit::setting_row(
                        ui,
                        tr("Chiudendo la finestra", "When closing the window"),
                        tr(
                            "Ridotta a icona l'app resta attiva: effetti in tempo reale, orologio e notifiche continuano a funzionare.",
                            "Minimised, the app keeps running: real-time effects, the clock and notifications keep working.",
                        ),
                        |ui| {
                            ui_kit::dropdown(
                                ui,
                                "on_close",
                                &mut self.config.on_close,
                                &[
                                    (CloseAction::Tray, tr("Riduci a icona", "Minimise to tray")),
                                    (CloseAction::Quit, tr("Esci", "Quit")),
                                ],
                            );
                        },
                    );
                    ui_kit::setting_row(
                        ui,
                        tr(
                            "Riduci a icona nell'area di notifica",
                            "Minimise to the notification area",
                        ),
                        tr(
                            "Riducendo la finestra, l'app va nell'area di notifica invece che nella barra delle applicazioni.",
                            "Minimising the window moves the app to the notification area instead of the taskbar.",
                        ),
                        |ui| {
                            ui_kit::toggle(ui, &mut self.config.minimize_to_tray);
                        },
                    );
                });
            });
        });
    }

    /// Theme and animations.
    fn settings_appearance(&mut self, ui: &mut egui::Ui) {
        ui_kit::panel(ui, |ui| {
            ui_kit::setting_row(
                ui,
                tr("Tema", "Theme"),
                tr(
                    "I colori dell'app: scuri, neri per schermi OLED, chiari o come Windows.",
                    "The app's colours: dark, black for OLED screens, light or as Windows.",
                ),
                |ui| {
                    ui_kit::dropdown(
                        ui,
                        "theme",
                        &mut self.config.theme,
                        &[
                            (Theme::Dark, tr("Scuro", "Dark")),
                            (Theme::Oled, "OLED"),
                            (Theme::Light, tr("Chiaro", "Light")),
                            (Theme::System, tr("Sistema", "System")),
                        ],
                    );
                },
            );
            ui_kit::setting_row(
                ui,
                tr("Animazioni", "Animations"),
                tr(
                    "Le transizioni tra le pagine e gli effetti di movimento.",
                    "Transitions between pages and motion effects.",
                ),
                |ui| {
                    ui_kit::toggle(ui, &mut self.config.animations);
                },
            );
        });
    }

    fn open_folder(&mut self, dir: &Path) {
        let result = std::fs::create_dir_all(dir)
            .and_then(|()| std::process::Command::new("explorer").arg(dir).spawn());
        if let Err(e) = result {
            tracing::warn!(error = %e, dir = %dir.display(), "cannot open folder");
            self.status = Some(Status::Error(tr!(
                "Impossibile aprire {}: {e}",
                "Cannot open {}: {e}",
                dir.display()
            )));
        }
    }
}

fn log_level_label(level: LogLevel) -> &'static str {
    match level {
        LogLevel::Error => tr("Errori", "Errors"),
        LogLevel::Warn => tr("Avvisi", "Warnings"),
        LogLevel::Info => tr("Informazioni", "Information"),
        LogLevel::Debug => tr("Debug", "Debug"),
        LogLevel::Trace => tr("Traccia completa", "Full trace"),
    }
}

impl eframe::App for CygnusApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // eframe shows the window right after the first frame is painted and
        // only then carries out this frame's commands: it is hidden again,
        // still cloaked.
        if std::mem::take(&mut self.start_hidden) {
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        }
        if !self.fitted {
            self.fitted =
                theme::fit_to_monitor(ctx, egui::vec2(1280.0, 800.0), egui::vec2(720.0, 480.0));
        }
        self.devices
            .set_battery_notifications(self.config.battery_notifications);
        self.devices.poll();
        if let Some(message) = self.clock_sync.poll(ctx, self.devices.snapshot()) {
            self.status = Some(Status::Info(message));
        }
        if let Some(event) = self.lighting.poll() {
            self.handle_lighting_event(event);
        }
        if let Some(event) = self.display.poll(ctx) {
            self.handle_lighting_event(event);
        }
        if let Some(event) = self.configurator.poll() {
            self.handle_configurator_event(event);
        }
        if let Some(event) = self.mouse.poll(self.devices.snapshot()) {
            self.handle_mouse_event(event);
        }
        if let Some(event) = self.ak33.poll(self.devices.snapshot()) {
            self.handle_ak33_event(event);
        }
        if let Some(event) = self.goxlr.poll() {
            self.handle_goxlr_event(event);
        }
        if let Some(e) = self.headset.poll() {
            tracing::warn!(error = %e, "headset");
            self.status = Some(Status::Error(e));
        }
        if let Some(e) = self.vertical.poll(ctx) {
            tracing::warn!(error = %e, "mx vertical");
            self.status = Some(Status::Error(e));
        }
        if let Some(old) = self.vertical.solved()
            && matches!(&self.status, Some(Status::Error(e)) if *e == old)
        {
            self.status = None;
        }
        // Its keys act on the other devices too.
        for ask in self.streamdeck.asks() {
            match ask {
                stream_deck::Ask::Mixer(what) => self.goxlr.toggle_mute(what),
                stream_deck::Ask::HeadsetUse => self.headset.toggle_use(),
                stream_deck::Ask::HeadsetMute => self.headset.toggle_microphone(),
            }
        }
        self.streamdeck.tell(stream_deck::Others {
            mixer: self.goxlr.mutes(),
            headset_in_use: self.headset.in_use(),
            headset_muted: self.headset.microphone_muted(),
        });
        if let Some(e) = self.streamdeck.poll(ctx) {
            tracing::warn!(error = %e, "stream deck");
            self.status = Some(Status::Error(e));
        }
        if let Some(event) = self.profiles.poll() {
            self.handle_profile_event(ctx, event);
        }
        if let Some(event) = self.device_settings.poll(&mut self.config) {
            self.handle_device_settings_event(event);
        }
        self.poll_updates(ctx);
        self.handle_tray(ctx);
        self.handle_close(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if self.to_plugins && self.streamdeck.present() {
            self.to_plugins = false;
            let deck = Model::StreamDeck;
            self.launcher.focus_on(self.devices.snapshot(), deck);
            self.focused = deck;
            self.page = Page::Plugins;
        }
        // A device page without a connected device goes back home.
        let device_ready = self.device_ready();
        if device_ready && let Some(page) = self.start_page.take() {
            self.page = page;
        }
        if !device_ready && self.page.needs_device() {
            self.page = Page::Launcher;
        }
        self.goxlr.set_open(match self.page {
            // Its faders move there too.
            Page::Launcher => true,
            page => self.focused == Model::GoxlrMini && page.needs_device(),
        });
        self.headset
            .set_open(self.focused == Model::G435 && self.page.needs_device());
        let shown = self.page;
        // Pages without the device bars: home and the app settings.
        let launcher = matches!(self.page, Page::Launcher | Page::Settings);
        // Clock of the page animations: at most 1/30 s per frame, so a slow
        // frame (a picture decoded the first time a page opens) slows the
        // animation down instead of skipping it.
        self.anim_clock += f64::from(ui.input(|i| i.stable_dt).clamp(0.0, 1.0 / 30.0));
        let now = self.anim_clock;
        // A flight ends when its page is no longer shown.
        if self
            .flight
            .is_some_and(|f| f.back != (self.page == Page::Launcher))
            || (self.flight.is_some_and(|f| !f.back) && self.page != Page::Configurator)
        {
            self.flight = None;
        }
        let progress = self.flight.map(|f| f.progress(now));
        if progress == Some(1.0) {
            self.flight = None;
        }
        let fade = match self.flight {
            Some(f) if !f.back => page_fade(progress.unwrap_or(1.0)),
            _ => 1.0,
        };
        self.configurator.hide_photo = self.flight.is_some_and(|f| !f.back);
        self.mouse
            .set_hide_photo(self.flight.is_some_and(|f| !f.back));
        self.ak33
            .set_hide_photo(self.flight.is_some_and(|f| !f.back));
        // Leaving a device page: the bars slide out over the home screen.
        let leave = self
            .leaving
            .map(|since| ((now - since) / Flight::SECONDS) as f32);
        if leave.is_some_and(|t| t >= 1.0) || self.page != Page::Launcher {
            self.leaving = None;
        }
        if self.leaving.is_none() {
            self.ghost = None;
        }
        // The home screen and its backdrop name come in once the page has
        // gone, so the two never overlap.
        let home = match (self.flight, self.leaving) {
            (Some(f), _) if f.back => Some(home_in(progress.unwrap_or(1.0))),
            (_, Some(_)) => Some(home_in(leave.unwrap_or(1.0))),
            _ => None,
        };
        self.launcher.returning = home;
        self.launcher.rise = home;
        self.launcher.hidden = self.flight.filter(|f| f.back).map(|_| self.focused);
        // Bars entering from their own side when the home screen is left.
        if shown == Page::Launcher {
            self.chrome_since = None;
        } else if self.chrome_since.is_none() {
            self.chrome_since = Some(now);
            self.bars_entered = now;
            self.panel_since = now;
        }
        let come_in = |since: f64| {
            let t = ((now - since) / CHROME_SLIDE) as f32;
            if t < 1.0 {
                ui.ctx().request_repaint();
            }
            ui_kit::ease_out_cubic(t)
        };
        let [slide, panel_slide] = match self.chrome_since {
            Some(since) if theme::animations() => [since, self.panel_since].map(come_in),
            _ => [1.0; 2],
        };
        self.configurator.panel_slide = panel_slide;
        self.mouse.set_panel_slide(panel_slide);
        self.ak33.set_panel_slide(panel_slide);
        self.settings_fade = slide;
        let p = palette(ui);
        if !launcher {
            let canvas = p.canvas;
            let chrome = p.chrome;
            egui::Panel::bottom("status")
                .exact_size(30.0)
                .show_separator_line(false)
                .frame(Frame::new().fill(canvas))
                .show(ui, |ui| {
                    let offset = egui::vec2(0.0, (1.0 - slide) * ui.max_rect().height());
                    ui_kit::slid(ui, offset, |ui| {
                        Frame::new()
                            .fill(chrome)
                            .inner_margin(Margin::symmetric(16, 0))
                            .show(ui, |ui| {
                                ui.set_min_size(ui.available_size());
                                self.status_bar(ui)
                            });
                        edge(ui, ui.max_rect(), Edge::Top);
                    });
                });
            egui::Panel::left("navigation")
                .resizable(false)
                .exact_size(212.0)
                .show_separator_line(false)
                .frame(Frame::new().fill(canvas))
                .show(ui, |ui| {
                    let offset = egui::vec2(-(1.0 - slide) * ui.max_rect().width(), 0.0);
                    ui_kit::slid(ui, offset, |ui| {
                        Frame::new()
                            .fill(chrome)
                            .inner_margin(Margin::symmetric(12, 8))
                            .show(ui, |ui| {
                                ui.set_min_size(ui.available_size());
                                self.navigation(ui, device_ready)
                            });
                        edge(ui, ui.max_rect(), Edge::Right);
                    });
                });
        }
        if shown == Page::Settings {
            let canvas = p.canvas;
            let chrome = p.chrome;
            egui::Panel::left("settings-navigation")
                .resizable(false)
                .exact_size(212.0)
                .show_separator_line(false)
                .frame(Frame::new().fill(canvas))
                .show(ui, |ui| {
                    let offset = egui::vec2(-(1.0 - slide) * ui.max_rect().width(), 0.0);
                    ui_kit::slid(ui, offset, |ui| {
                        Frame::new()
                            .fill(chrome)
                            .inner_margin(Margin::symmetric(12, 8))
                            .show(ui, |ui| {
                                ui.set_min_size(ui.available_size());
                                self.settings_navigation(ui)
                            });
                        edge(ui, ui.max_rect(), Edge::Right);
                    });
                });
        }
        // Back to the home screen from the navigation this frame: the reverse
        // of the way in, the same from every page.
        if self.page == Page::Launcher && shown != Page::Launcher && theme::animations() {
            self.leaving = Some(now);
            self.ghost = Some(shown);
            self.launcher.returning = Some(0.0);
            self.launcher.rise = Some(0.0);
            // The photo flies back to its place on the home screen, the way
            // it came in, from where the page left it; from a page without
            // it, it comes forward from a little behind its place.
            let page_photo = configurator::photo_view::last_page_photo(ui.ctx());
            let behind = || {
                let to = self.launcher.photo_rect(self.focused)?;
                Some(to.scale_from_center(0.82).translate(egui::vec2(0.0, 36.0)))
            };
            if let Some(from) = page_photo.or_else(behind) {
                self.flight = Some(Flight {
                    from,
                    start: now,
                    back: true,
                    appear: page_photo.is_none(),
                });
            }
        }
        let launcher = self.page == Page::Launcher;
        let content_margin = if launcher {
            Margin::ZERO
        } else {
            // The same margins on every page, so the title never moves.
            Margin {
                left: 24,
                right: 16,
                top: 18,
                bottom: 8,
            }
        };
        // Without a configuration channel (Bluetooth) the device pages stay
        // in view, greyed out and not clickable, with the reason on the right
        // of the title.
        let blocked: Option<String> = match self.focused {
            _ if !self.page.needs_device() => None,
            Model::Aj179Pro => self.mouse.blocked(self.devices.snapshot()),
            Model::Ak33Rgb => self.ak33.blocked(self.devices.snapshot()),
            // Their pages close when they leave.
            Model::GoxlrMini
            | Model::G435
            | Model::StreamDeck
            | Model::MxVertical
            | Model::K120 => None,
            Model::Ak820Pro => {
                devices::unavailable(self.devices.snapshot(), devices::Needs::Channel)
                    .map(str::to_owned)
            }
        };
        egui::CentralPanel::default()
            .frame(Frame::new().fill(p.canvas).inner_margin(content_margin))
            .show(ui, |ui| {
                let area = ui.max_rect();
                // The three first devices have their own switches (above);
                // any other page is told here that it is arriving.
                let told = !matches!(
                    self.focused,
                    Model::Aj179Pro | Model::Ak33Rgb | Model::Ak820Pro
                ) && !launcher;
                let ctx = ui.ctx().clone();
                if told {
                    let flying = self.flight.is_some_and(|f| !f.back);
                    configurator::photo_view::set_photo_hidden(&ctx, flying);
                    configurator::layout::set_panel_out(&ctx, 1.0 - panel_slide);
                }
                let mut page = |ui: &mut egui::Ui| self.page_ui(ui, now, fade);
                match blocked {
                    Some(reason) => {
                        ui_kit::unavailable_area(ui, page);
                        ui_kit::page_notice(ui, area, &reason);
                    }
                    None => page(ui),
                }
                if told {
                    configurator::photo_view::set_photo_hidden(&ctx, false);
                    configurator::layout::set_panel_out(&ctx, 0.0);
                }
            });
        if let (Some(page), Some(since)) = (self.ghost, self.leaving) {
            // The way in reversed: the page fades out around the photo.
            let t = ((now - since) / Flight::SECONDS).clamp(0.0, 1.0) as f32;
            let out = ease_in_out_cubic((t / 0.5).min(1.0));
            self.paint_ghost(ui, page, page_out(t), out, now);
        }
        if let Some(since) = self.leaving {
            // The bars are gone with the page, by half of the way back,
            // before the home screen comes in.
            let settings = self.ghost == Some(Page::Settings);
            self.paint_leaving_bars(
                ui,
                device_ready,
                settings,
                ((now - since) / (Flight::SECONDS * 0.5)) as f32,
            );
        }
        if !launcher {
            // Shown empty while a device page is open, so that it has its
            // size when the page is left: a new area stays invisible for a
            // frame.
            let ctx = ui.ctx().clone();
            let rect = ghost_rect(&ctx);
            ghost_area(rect).show(&ctx, |ui| ui.set_min_size(rect.size()));
        }
        if let Some(flight) = self.flight {
            self.paint_flight(ui, flight, progress.unwrap_or(0.0));
        }
        // The settings' own category shows the same, without the card.
        if self.page != Page::Settings {
            self.updates.card(ui.ctx());
        }
    }
}

impl CygnusApp {
    /// The device page just left, drawn where it was over the home screen
    /// at `opacity`, without its photo (the photo flies on its own), its
    /// panel `out` of the way to the right edge, as the bars leave.
    fn paint_ghost(&mut self, ui: &mut egui::Ui, page: Page, opacity: f32, out: f32, now: f64) {
        if opacity <= 0.0 {
            return;
        }
        let ctx = ui.ctx().clone();
        let rect = ghost_rect(&ctx);
        // Pages without the photo leave whole towards the right, as the
        // panel of the others.
        let photo = matches!(page, Page::Configurator | Page::Lighting);
        let shift = if photo {
            0.0
        } else {
            out * rect.width() * 0.35
        };
        ghost_area(rect)
            .current_pos(rect.min + egui::vec2(shift, 0.0))
            .show(&ctx, |ui| {
                ui.set_min_size(rect.size());
                ui.set_max_size(rect.size());
                ui.multiply_opacity(opacity);
                configurator::photo_view::set_photo_hidden(&ctx, true);
                configurator::layout::set_panel_out(&ctx, out);
                let home = std::mem::replace(&mut self.page, page);
                self.page_ui(ui, now, 1.0);
                self.page = home;
                configurator::photo_view::set_photo_hidden(&ctx, false);
                configurator::layout::set_panel_out(&ctx, 0.0);
            });
        ctx.request_repaint();
    }

    /// Mouse and keyboard are used together: at the foot of the menu of one,
    /// a small photo of the other over an arrow goes to it, if it is
    /// connected.
    fn companion_arrow(&mut self, ui: &mut egui::Ui) {
        let others: &[Model] = match self.focused {
            Model::Aj179Pro | Model::MxVertical => &[Model::Ak820Pro, Model::Ak33Rgb, Model::K120],
            Model::Ak820Pro | Model::Ak33Rgb | Model::K120 => &[Model::Aj179Pro, Model::MxVertical],
            Model::GoxlrMini | Model::G435 | Model::StreamDeck => return,
        };
        let snapshot = self.devices.snapshot();
        let present = |model: &&Model| match model {
            Model::MxVertical => self.vertical.present(),
            model => launcher::model_present(snapshot, **model),
        };
        let Some(&other) = others.iter().find(present) else {
            return;
        };
        let name = if matches!(other, Model::Aj179Pro | Model::MxVertical) {
            "Mouse"
        } else {
            tr("Tastiera", "Keyboard")
        };
        let menu = ui.max_rect();
        let place = egui::Rect::from_center_size(
            egui::pos2(menu.center().x, menu.bottom() - 58.0),
            egui::vec2(120.0, 92.0),
        );
        let response = ui
            .interact(place, ui.scope_id().with("companion"), egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
        let hover = ui.ctx().animate_bool_with_time(
            response.id,
            response.hovered() || response.has_focus(),
            theme::anim(0.12),
        );
        let p = palette(ui);
        let painter = ui.painter();
        painter.rect_filled(place, 8.0, p.raised.gamma_multiply(hover * 0.7));
        let color = ui_kit::lerp_color(p.text_secondary, p.text, hover);
        let middle = place.center() - egui::vec2(0.0, 11.0);
        if let Some(cut) = configurator::cutout_of(ui.ctx(), other) {
            let size = cut.texture.resolution_vec2();
            let size = size * (100.0 / size.x).min(54.0 / size.y);
            painter.image(
                cut.texture.id(),
                egui::Rect::from_center_size(middle, size),
                egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                egui::Color32::from_gray((205.0 + 50.0 * hover) as u8),
            );
        } else {
            painter.text(
                middle,
                egui::Align2::CENTER_CENTER,
                name,
                egui::FontId::proportional(14.0),
                color,
            );
        }
        let arrow = egui::Rect::from_center_size(
            place.center() + egui::vec2(0.0, 33.0),
            egui::Vec2::splat(20.0),
        );
        ui_kit::paint_icon(painter, arrow, Icon::ChevronDown, color);
        // The menu is also drawn while it leaves.
        if response.clicked() && self.page != Page::Launcher {
            self.launcher.focus_on(self.devices.snapshot(), other);
            self.focused = other;
            self.page = Page::Configurator;
            self.panel_since = self.anim_clock;
            if theme::animations() {
                self.flight = Some(Flight {
                    from: place,
                    start: self.anim_clock,
                    back: false,
                    appear: true,
                });
            }
        }
    }

    /// The page in view, `fade` its opacity (the configurator fading in
    /// around the photo flying in).
    fn page_ui(&mut self, ui: &mut egui::Ui, now: f64, fade: f32) {
        // Changes apply on their own after the user's edits in the page.
        crate::ui_kit::note_edits(ui);
        if self.focused == Model::Aj179Pro
            && let Some(page) = self.page.mouse_page()
        {
            if page == aj179_pro::Page::Configurator {
                ui.multiply_opacity(fade);
            }
            if let Some(e) = self.mouse.page_ui(ui, page, self.devices.snapshot()) {
                self.handle_mouse_event(e);
            }
            return;
        }
        if self.focused == Model::Ak33Rgb
            && let Some(page) = self.page.ak33_page()
        {
            if page == ak33_rgb::Page::Configurator {
                ui.multiply_opacity(fade);
            }
            if let Some(e) = self.ak33.page_ui(ui, page, self.devices.snapshot()) {
                self.handle_ak33_event(e);
            }
            return;
        }
        if self.focused == Model::MxVertical
            && let Some(page) = self.page.vertical_page()
        {
            if page == mx_vertical::Page::Configurator {
                ui.multiply_opacity(fade);
            }
            self.vertical.page_ui(ui, page);
            return;
        }
        if self.focused == Model::K120 && self.page == Page::Configurator {
            ui.multiply_opacity(fade);
            k120::page_ui(ui, self.devices.snapshot());
            return;
        }
        if self.focused == Model::GoxlrMini
            && let Some(page) = self.page.goxlr_page()
        {
            if page == goxlr_mini::Page::Mixer {
                ui.multiply_opacity(fade);
            }
            self.goxlr.page_ui(ui, page);
            return;
        }
        if self.focused == Model::G435 && self.page == Page::Configurator {
            ui.multiply_opacity(fade);
            self.headset.page_ui(ui);
            return;
        }
        if self.focused == Model::StreamDeck
            && let Some(page) = self.page.streamdeck_page()
        {
            if page == stream_deck::Page::Keys {
                ui.multiply_opacity(fade);
            }
            self.streamdeck.page_ui(ui, page);
            return;
        }
        match self.page {
            Page::Launcher => {
                let screen = self.display.screen(ui);
                let deck = self.streamdeck.shown();
                match self.launcher.ui(
                    ui,
                    self.devices.snapshot(),
                    &self.goxlr,
                    &self.headset,
                    &self.vertical,
                    deck.as_ref(),
                    screen,
                ) {
                    Some(launcher::Action::Configure(from, model)) => {
                        self.focused = model;
                        self.page = Page::Configurator;
                        if theme::animations() {
                            self.flight = Some(Flight {
                                from,
                                start: now,
                                back: false,
                                appear: false,
                            });
                        }
                    }
                    Some(launcher::Action::Settings) => self.page = Page::Settings,
                    Some(launcher::Action::Request(vendor, product)) => {
                        let others = self.vertical.others();
                        let address = self.devices.snapshot().and_then(|s| {
                            s.unsupported()
                                .into_iter()
                                .chain(others.iter().map(device::ask_for))
                                .find(|u| {
                                    (u.device.vendor_id, u.device.product_id) == (vendor, product)
                                })
                                .map(|u| crate::requests::address(&u))
                        });
                        if let Some(address) = address
                            && let Err(e) = stream_deck::website(&address, true)
                        {
                            self.status = Some(Status::Error(e));
                        }
                    }
                    Some(launcher::Action::Color(model, color)) => {
                        configurator::set_color(model, color);
                        self.config
                            .device_colors
                            .insert(format!("{model:?}"), color.to_owned());
                        self.save_config();
                    }
                    None => {}
                }
            }
            Page::Configurator => {
                ui.multiply_opacity(fade);
                let inputs = configurator::Inputs {
                    snapshot: self.devices.snapshot(),
                    writes_enabled: true,
                    display: &mut self.display,
                };
                if let Some(e) = self.configurator.ui(ui, inputs) {
                    self.handle_configurator_event(e);
                }
            }
            Page::Lighting => {
                let screen = self.display.screen(ui);
                let event = self.lighting.ui(
                    ui,
                    self.devices.snapshot(),
                    true,
                    self.config.applied_lighting.as_ref(),
                    screen,
                );
                if let Some(e) = event {
                    self.handle_lighting_event(e);
                }
            }
            Page::Macros => {
                let event = self.macros.ui(
                    ui,
                    &mut self.configurator.keymaps,
                    self.devices.snapshot(),
                    true,
                );
                if let Some(e) = event {
                    self.handle_configurator_event(match e {
                        macro_page::Event::Info(t) => configurator::Event::Info(t),
                        macro_page::Event::Error(t) => configurator::Event::Error(t),
                    });
                }
            }
            Page::Profiles => {
                let inputs = profiles_page::Inputs {
                    snapshot: self.devices.snapshot(),
                    writes_enabled: true,
                    lighting: self
                        .config
                        .applied_lighting
                        .clone()
                        .unwrap_or_else(|| self.lighting.current()),
                    lighting_applied: self.config.applied_lighting.is_some(),
                    keys: &self.configurator.keymaps,
                    display: &self.display,
                    active: self.config.active_profile.as_deref(),
                };
                let was_busy = self.profiles.busy();
                let event = self.profiles.ui(ui, &inputs);
                // A profile brings its own lighting: a running stream
                // ends, as when other lighting is applied.
                if !was_busy && self.profiles.busy() {
                    self.lighting.end_stream();
                }
                if let Some(e) = event {
                    let ctx = ui.ctx().clone();
                    self.handle_profile_event(&ctx, e);
                }
            }
            Page::DeviceSettings => {
                let event = self
                    .device_settings
                    .ui(ui, self.devices.snapshot(), &mut self.config);
                if let Some(e) = event {
                    self.handle_device_settings_event(e);
                }
            }
            // Only some devices have them (handled above).
            Page::Pointer | Page::Microphone | Page::Routing | Page::Plugins => {}
            Page::Settings => {
                ui.multiply_opacity(self.settings_fade);
                self.settings_page(ui);
            }
        }
    }

    /// The navigation bar leaving to the left and the status bar leaving
    /// downwards, drawn over the home screen (which already has the whole
    /// window): the way in, reversed.
    fn paint_leaving_bars(
        &mut self,
        ui: &mut egui::Ui,
        device_ready: bool,
        settings: bool,
        t: f32,
    ) {
        let ctx = ui.ctx().clone();
        let out = ease_in_out_cubic(t.clamp(0.0, 1.0));
        let screen = ctx.content_rect();
        let chrome = palette(ui).chrome;
        let status = egui::Rect::from_min_max(
            egui::pos2(screen.left(), screen.bottom() - 30.0),
            screen.max,
        );
        // The settings have no status bar: their sidebar is full height.
        let bottom = if settings {
            screen.bottom()
        } else {
            status.top()
        };
        let nav = egui::Rect::from_min_max(screen.min, egui::pos2(screen.left() + 212.0, bottom));
        if !settings {
            egui::Area::new(egui::Id::unique("leaving-status"))
                .order(egui::Order::Foreground)
                .constrain(false)
                .interactable(false)
                .fade_in(false)
                .fixed_pos(status.min + egui::vec2(0.0, out * status.height()))
                .show(&ctx, |ui| {
                    let bar = Frame::new()
                        .fill(chrome)
                        .inner_margin(Margin::symmetric(16, 0))
                        .show(ui, |ui| {
                            let size = status.size() - egui::vec2(32.0, 0.0);
                            ui.set_min_size(size);
                            ui.set_max_size(size);
                            self.status_bar(ui)
                        })
                        .response
                        .rect;
                    edge(ui, bar, Edge::Top);
                });
        }
        egui::Area::new(egui::Id::unique("leaving-navigation"))
            .order(egui::Order::Foreground)
            .constrain(false)
            .interactable(false)
            .fade_in(false)
            .fixed_pos(nav.min - egui::vec2(out * nav.width(), 0.0))
            .show(&ctx, |ui| {
                let bar = Frame::new()
                    .fill(chrome)
                    .inner_margin(Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        let size = nav.size() - egui::vec2(24.0, 16.0);
                        ui.set_min_size(size);
                        ui.set_max_size(size);
                        if settings {
                            self.settings_navigation(ui);
                        } else {
                            self.navigation(ui, device_ready);
                        }
                    })
                    .response
                    .rect;
                edge(ui, bar, Edge::Right);
            });
        ctx.request_repaint();
    }

    /// The photo between its place on the home screen and its place in the
    /// configurator (known once the configurator has been laid out), above
    /// everything else.
    fn paint_flight(&mut self, ui: &mut egui::Ui, flight: Flight, t: f32) {
        let ctx = ui.ctx().clone();
        let asset = configurator::photo_of(self.focused);
        let Some(cut) = configurator::cutout_of(&ctx, self.focused) else {
            return;
        };
        let place = if flight.back {
            self.launcher.photo_rect(self.focused)
        } else {
            match self.focused {
                Model::Aj179Pro => self.mouse.photo_rect(),
                Model::Ak33Rgb => self.ak33.photo_rect(),
                Model::Ak820Pro => self.configurator.photo_rect(),
                // Any other device: where its page says it is.
                _ => configurator::photo_view::last_page_photo(&ctx),
            }
        };
        let to = place.unwrap_or(flight.from);
        let from = if flight.appear && !flight.back {
            to.scale_from_center(0.9).translate(egui::vec2(0.0, 70.0))
        } else {
            flight.from
        };
        // Coming forward, it waits for the page to be gone.
        let e = if flight.appear {
            ui_kit::ease_out_cubic(((t - 0.5) / 0.5).clamp(0.0, 1.0))
        } else {
            ease_in_out_cubic(t)
        };
        let rect = egui::Rect::from_min_max(from.min.lerp(to.min, e), from.max.lerp(to.max, e));
        // On the way in the backdrop name sinks behind the device and fades,
        // under the flying photo.
        if !flight.back
            && !flight.appear
            && let Some(backdrop) = self.launcher.backdrop(self.focused)
        {
            let gone = (t / 0.45).clamp(0.0, 1.0);
            let back = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Middle,
                egui::Id::unique("page-flight-backdrop"),
            ));
            backdrop.paint(
                &back,
                palette(ui).text,
                gone * gone,
                1.0 - ui_kit::ease_out_cubic(gone),
            );
        }
        let layer = egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("page-flight"));
        let mut painter = ctx.layer_painter(layer);
        // Leaning as on the home screen, straight on the page.
        let home = if flight.back { e } else { 1.0 - e };
        let mut lean = home;
        let mut drawing = 0.0;
        let drawn = self.focused == Model::GoxlrMini && self.goxlr.is_drawn();
        if flight.appear {
            painter.set_opacity(home_in(t));
        } else if place.is_none() {
            // The page has nowhere for it.
            painter.set_opacity(home);
        } else if self.focused == Model::GoxlrMini && !drawn {
            // Its page has the board drawn: near the page
            // the photo turns into it, once straight.
            let photo;
            (lean, drawing, photo) = into_drawing(home);
            painter.set_opacity(photo);
        }
        let tilt = crate::tilt::current(&ctx).scaled(lean);
        if drawn {
            self.goxlr.paint(&painter, rect, tilt, !flight.appear);
        } else {
            tilt.photo(
                &painter,
                cut.texture.id(),
                rect,
                asset.body(),
                !flight.appear,
                egui::Color32::WHITE,
            );
        }
        if drawing > 0.0 {
            let mut over = painter.clone();
            over.set_opacity(drawing);
            let straight = crate::tilt::Tilt::default();
            self.goxlr.paint(&over, rect, straight, false);
        }
        // So do the keys of the Stream Deck, which its page shows too.
        if self.focused == Model::StreamDeck
            && let Some(keys) = self.streamdeck.shown()
        {
            keys.paint(&painter, rect, tilt);
        }
        // The display keeps showing its content during the flight.
        let screen = self.display.screen(ui);
        let m = cut.mapping(asset, rect);
        for e in configurator::profile_for(self.focused)
            .into_iter()
            .flat_map(|profile| profile.elements.iter())
            .filter(|e| e.kind == configurator::profile::ElementKind::Display)
        {
            configurator::photo_view::paint_leaning_screen(&painter, &m, e, screen, tilt);
        }
        ctx.request_repaint();
    }
}

/// The logo at the top of a sidebar, centred. True when clicked: it goes home.
fn nav_logo(ui: &mut egui::Ui) -> bool {
    ui.add_space(18.0);
    let (row, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 28.0), egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let left = row.center().x - brand::logo_width(ui, 26.0) / 2.0;
    brand::paint_logo(ui, left, row.center().y, 26.0);
    let clicked = response
        .on_hover_text(format!("{APP_NAME} v{VERSION}"))
        .clicked();
    ui.add_space(26.0);
    clicked
}

/// Side of a bar that borders the page.
#[derive(Clone, Copy)]
enum Edge {
    Top,
    Right,
}

/// The thin line between a bar and the page, drawn with the bar so it moves
/// with it (egui's own separator stays put while the bar slides).
fn edge(ui: &egui::Ui, rect: egui::Rect, side: Edge) {
    let stroke = ui.visuals().widgets.noninteractive.bg_stroke;
    let painter = ui.painter();
    match side {
        Edge::Top => painter.hline(rect.x_range(), rect.top() + 0.5, stroke),
        Edge::Right => painter.vline(rect.right() - 0.5, rect.y_range(), stroke),
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_photo_is_covered_before_it_goes() {
        assert_eq!(into_drawing(1.0), (1.0, 0.0, 1.0));
        assert_eq!(into_drawing(0.0), (0.0, 1.0, 0.0));
        for i in 0..=100 {
            let (lean, drawing, photo) = into_drawing(i as f32 / 100.0);
            assert!(lean == 0.0 || drawing == 0.0);
            assert!(photo == 1.0 || drawing == 1.0);
        }
    }
}
