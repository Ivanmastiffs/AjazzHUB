//! "Luci" page, laid out like the configurator: the official photo lit as
//! configured in the middle, the on-board effect or per-key colours in the
//! panel on the right with Apply, and the mode switch
//! under the photo.
//!
//! Apply is the only path from the window to the keyboard. It needs the
//! user's switch in Impostazioni and then goes through `hub_device::write`,
//! which repeats every check (AK820 Pro on USB, AJAZZ app closed, only
//! commands confirmed on this keyboard; no opt-ins are passed from here).

use crate::configurator::PREVIEW_HEIGHT;
use crate::configurator::ak820_pro::PROFILE;
use crate::configurator::layout::{self, Part};
use crate::configurator::photo_view::{self, Mapping, PhotoView, Screen};
use crate::configurator::profile::{Element, ElementKind};
use crate::effect_preview::{EffectPreview, KeyPos};
use crate::live::{KeySet, LiveRun, Settings, dongle_preview};
use crate::theme::palette;
use crate::ui_kit;
use eframe::egui::{self, Color32, RichText};
use hub_config::Lighting;
use hub_device::write::{self, Refusal};
use hub_device::{DetectedDevice, Snapshot};
use hub_i18n::tr;
use hub_protocol::ops::effects::{BANDS, Engine, MusicStyle, PcEffect, STATIC_ON};
use hub_protocol::ops::lighting::ColourMode;
use hub_protocol::ops::music::{MUSIC_BANDS, MusicColour, music_level};
use hub_protocol::ops::realtime;
use hub_protocol::ops::{Direction, LightingEffect, LightingMode, PerKeyColors, Rgb};
use hub_protocol::{Operation, Timing};
use std::sync::mpsc::{Receiver, channel};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    OnBoard,
    PerKey,
    /// "Real-time Lighting" of the original app: effects computed on the PC
    /// and streamed (phase 11).
    Live,
    /// "Music Rhythm" of the original app: streamed, following the sound.
    Music,
}

impl Kind {
    /// The kinds streamed from the PC rather than applied once.
    fn streams(self) -> bool {
        matches!(self, Kind::Live | Kind::Music)
    }
}

/// Something the main window must persist.
pub enum Event {
    Applied(Lighting),
    Info(String),
    Error(String),
}

pub struct LightingPage {
    kind: Kind,
    effect: LightingEffect,
    colors: PerKeyColors,
    brightness: u8,
    brush: [u8; 3],
    /// Animation of the on-board effects on the photo.
    effects: EffectPreview,
    /// Key shown in the panel (per-key mode): the last one painted or clicked.
    selected_key: Option<&'static str>,
    job: Option<Receiver<Result<(), String>>>,
    pending: Option<Lighting>,
    loaded_applied: bool,
    /// The kind the page saves and applies while a streamed kind is shown.
    stored_kind: Kind,
    live_settings: Settings,
    live: Option<LiveRun>,
    /// Preview of the streamed effect while nothing is streamed.
    live_preview: Option<(Engine, f64)>,
    live_shown: PerKeyColors,
    /// The music page goes through the 2.4 GHz receiver: the keyboard draws
    /// the bars, with the settings of the original app's page for it.
    music24: bool,
}

impl LightingPage {
    pub fn new() -> Self {
        Self {
            kind: Kind::OnBoard,
            effect: LightingEffect::default(),
            colors: PerKeyColors::default(),
            brightness: 4,
            brush: [0, 255, 0],
            effects: effect_keys(),
            selected_key: None,
            job: None,
            pending: None,
            loaded_applied: false,
            stored_kind: Kind::OnBoard,
            live_settings: Settings {
                effect: PcEffect::StaticOn,
                colour: STATIC_ON,
                colourful: true,
                speed: realtime::SPEED_MAX,
                music: MusicStyle::default(),
                keys: KeySet::ALL,
            },
            live: None,
            live_preview: None,
            live_shown: PerKeyColors::default(),
            music24: false,
        }
    }

    /// The lighting being edited.
    pub fn current(&self) -> Lighting {
        self.lighting()
    }

    /// Shows a lighting applied from elsewhere (a profile) as the one being edited.
    pub fn show_applied(&mut self, l: &Lighting) {
        self.set_lighting(l);
        self.loaded_applied = true;
    }

    fn lighting(&self) -> Lighting {
        match self.stored_kind {
            Kind::OnBoard | Kind::Live | Kind::Music => Lighting::OnBoard {
                effect: self.effect,
            },
            Kind::PerKey => Lighting::PerKey {
                colors: self.colors.clone(),
                brightness: self.brightness,
            },
        }
    }

    fn set_lighting(&mut self, l: &Lighting) {
        match l {
            Lighting::OnBoard { effect } => {
                self.stored_kind = Kind::OnBoard;
                self.effect = *effect;
            }
            Lighting::PerKey { colors, brightness } => {
                self.stored_kind = Kind::PerKey;
                self.colors = colors.clone();
                self.brightness = *brightness;
            }
        }
        if !self.kind.streams() {
            self.kind = self.stored_kind;
        }
    }

    /// Ends a running stream for other lighting about to be applied.
    pub fn end_stream(&mut self) {
        if let Some(run) = self.live.take() {
            run.replace();
        }
    }

    /// Drains the background write, if one finished.
    pub fn poll(&mut self) -> Option<Event> {
        if let Some(result) = self.live.as_ref().and_then(LiveRun::finished) {
            self.live = None;
            return Some(match result {
                Ok(m) => Event::Info(m),
                Err(e) => Event::Error(e),
            });
        }
        let rx = self.job.as_ref()?;
        let result = rx.try_recv().ok()?;
        self.job = None;
        let lighting = self.pending.take()?;
        Some(match result {
            Ok(()) => Event::Applied(lighting),
            Err(e) => Event::Error(tr!("Applicazione non riuscita: {e}", "Apply failed: {e}")),
        })
    }

    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        snapshot: Option<&Snapshot>,
        writes_enabled: bool,
        applied: Option<&Lighting>,
        screen: Screen,
    ) -> Option<Event> {
        if !self.loaded_applied {
            // Start from what is on the keyboard, as far as AJAZZ HUB knows.
            if let Some(l) = applied {
                self.set_lighting(l);
            }
            self.loaded_applied = true;
        }
        let mut event = None;
        layout::device_bar(ui, tr("Luci", "Lighting"), &PROFILE, snapshot);
        layout::split(
            ui,
            "lighting",
            PROFILE.photo.crop_aspect(),
            1.0,
            |ui, part| match part {
                Part::Photo => self.photo(ui, screen, snapshot),
                Part::Panel => {
                    if let Some(e) = self.panel(ui, snapshot, writes_enabled, applied) {
                        event = Some(e);
                    }
                }
            },
        );
        event
    }

    /// The photo lit as configured: the effect's colours on every key, or
    /// the per-key colours, painted with the brush by click or drag.
    fn photo(&mut self, ui: &mut egui::Ui, screen: Screen, snapshot: Option<&Snapshot>) {
        let Some(area) = layout::photo_area(ui) else {
            return;
        };
        let per_key = self.kind == Kind::PerKey;
        let t = ui.input(|i| i.time) as f32;
        if self.kind == Kind::OnBoard && EffectPreview::animated(self.effect.mode) {
            ui.ctx().request_repaint();
        }
        if self.kind.streams() {
            self.step_live(f64::from(t));
            ui.ctx()
                .request_repaint_after(hub_protocol::ops::stream::FRAME_INTERVAL);
        }
        // What happened on the photo, copied out so the borrow of `self` by
        // the colour closure ends before the page is changed.
        let (secondary, painted, background_click, image) = {
            let mut view = PhotoView::new("lighting");
            let only_keys = |e: &Element| e.kind == ElementKind::Key;
            let nothing = |_: &Element| false;
            // Keys are clicked to colour them, or to choose the ones the
            // real-time effect lights.
            let clickable = per_key || self.kind == Kind::Live;
            view.interactive = if clickable { &only_keys } else { &nothing };
            view.selected = if per_key { self.selected_key } else { None };
            // Light from under the keys: every glow first, then the caps on top.
            let colors = self.preview_colors(t);
            let glows = |painter: &egui::Painter, m: &Mapping| {
                for e in &PROFILE.elements {
                    if let Some(c) = colors(e) {
                        photo_view::paint_glow(painter, m, e, c);
                    }
                }
            };
            view.underlay = Some(&glows);
            let photo = photo_view::texture(ui.ctx(), &PROFILE.photo).map(|t| t.id());
            let out = view.show(ui, &PROFILE, area, |painter, m, e| {
                if e.kind == ElementKind::Display {
                    photo_view::paint_screen(painter, m, e, screen);
                }
                if let (Some(c), Some(tex)) = (colors(e), photo) {
                    photo_view::paint_lit_cap(painter, tex, m, e, c);
                }
            });
            (
                out.secondary_clicked.map(|e| e.id),
                out.clicked.map(|e| e.id),
                out.response.clicked(),
                out.mapping.image_rect,
            )
        };
        if per_key {
            if let Some(id) = secondary {
                self.colors.keys.remove(id);
                self.selected_key = Some(id);
            } else if let Some(id) = painted {
                let [r, g, b] = self.brush;
                self.colors.keys.insert(id.to_owned(), Rgb(r, g, b));
                self.selected_key = Some(id);
            } else if background_click {
                self.selected_key = None;
            }
        }
        if self.kind == Kind::Live
            && let Some(id) = painted
        {
            self.live_settings.keys.toggle(id);
        }

        // Real-time lighting needs the cable: greyed out otherwise, and
        // left if it was open when the cable went away.
        let live_off = crate::devices::unavailable(snapshot, crate::devices::Needs::Cable);
        if live_off.is_some() && self.kind == Kind::Live {
            self.kind = self.stored_kind;
        }
        let caption = match self.kind {
            Kind::OnBoard => "",
            Kind::PerKey => tr(
                "Clic per colorare · clic destro spegne",
                "Click to colour · right click turns off",
            ),
            Kind::Live => tr(
                "Clic su un tasto per includerlo o escluderlo",
                "Click a key to include or leave it out",
            ),
            Kind::Music => "",
        };
        layout::switch_under(
            ui,
            "lighting-kind",
            image,
            &mut self.kind,
            &[
                (Kind::OnBoard, tr("Effetto", "Effect")),
                (Kind::PerKey, tr("Colori per tasto", "Per-key colours")),
                (Kind::Live, tr("Luci in tempo reale", "Real-time lighting")),
                (Kind::Music, tr("Ritmo musicale", "Music rhythm")),
            ],
            live_off
                .map(|r| vec![(Kind::Live, r)])
                .unwrap_or_default()
                .as_slice(),
            caption,
        );
        if !self.kind.streams() {
            self.stored_kind = self.kind;
        } else if self.live_settings.effect.on_music_page() != (self.kind == Kind::Music) {
            // Each page lists only its own effects, as in the original app.
            self.live_settings.effect = if self.kind == Kind::Music {
                PcEffect::Music
            } else {
                PcEffect::StaticOn
            };
        }
    }

    /// What the photo shows for a streamed kind: the frame on the keyboard while
    /// streaming, otherwise a local run of the effect (music: simulated bars).
    fn step_live(&mut self, t: f64) {
        // A change not applied yet is previewed, as on the other pages.
        if let Some(run) = &self.live
            && run.settings() == Some(self.live_settings)
        {
            if let Some(f) = run.frame() {
                self.live_shown = f;
            }
            self.live_preview = None;
            return;
        }
        let s = self.live_settings;
        if self.kind == Kind::Music && self.music24 {
            // Simulated sound, drawn as the keyboard draws it.
            let levels: [u8; MUSIC_BANDS] = std::array::from_fn(|b| {
                let b = b as f64;
                let v = 0.45 + 0.4 * (t * 2.3 + b * 0.7).sin() * (t * 0.9 + b * 0.31).cos();
                music_level(v as f32, s.music.amplitude)
            });
            self.live_preview = None;
            self.live_shown = dongle_preview(&s.music, &levels, t);
            return;
        }
        let stale = self
            .live_preview
            .as_ref()
            .is_none_or(|(e, _)| e.effect() != s.effect);
        if stale {
            self.live_preview = Some((Engine::new(s.effect, 0x5EED), t));
        }
        let Some((engine, last)) = &mut self.live_preview else {
            return;
        };
        if !stale && t - *last < hub_protocol::ops::stream::FRAME_INTERVAL.as_secs_f64() {
            return;
        }
        *last = t;
        engine.set_colour(s.colour);
        engine.set_colourful(s.colourful);
        engine.set_speed(s.speed);
        engine.set_music(s.music);
        if s.effect.needs_screen()
            && let Some(cells) = crate::screen::grid()
        {
            engine.set_screen(cells);
        }
        let levels: [f32; BANDS] = std::array::from_fn(|b| {
            let b = b as f64;
            (0.45 + 0.4 * (t * 2.3 + b * 0.7).sin() * (t * 0.9 + b * 0.31).cos()) as f32
        });
        self.live_shown = engine.frame(t, &levels);
        if !s.effect.on_music_page() {
            s.keys.apply(&mut self.live_shown);
        }
    }

    /// Colour each key shows in the preview at `t` seconds, `None` when it
    /// is off: the per-key colours, or the effect's animation.
    fn preview_colors(&self, t: f32) -> impl Fn(&Element) -> Option<Color32> + '_ {
        move |e: &Element| {
            if e.kind != ElementKind::Key {
                return None;
            }
            match self.kind {
                Kind::PerKey => {
                    let c = led_light(*self.colors.keys.get(e.id)?)?;
                    (self.brightness > 0).then(|| light(c, self.brightness))
                }
                Kind::OnBoard => {
                    let c = self.effects.light(&self.effect, e.id, t)?;
                    (self.effect.brightness > 0).then(|| light(c, self.effect.brightness))
                }
                Kind::Live | Kind::Music => led_light(*self.live_shown.keys.get(e.id)?),
            }
        }
    }

    /// The right panel: what the photo cannot show, then Apply. Profiles
    /// (lighting with keys and macros) have their own page.
    fn panel(
        &mut self,
        ui: &mut egui::Ui,
        snapshot: Option<&Snapshot>,
        writes_enabled: bool,
        applied: Option<&Lighting>,
    ) -> Option<Event> {
        match self.kind {
            Kind::OnBoard => self.effect_panel(ui),
            Kind::PerKey => self.per_key_panel(ui),
            Kind::Live | Kind::Music => {
                return self.live_panel(ui, snapshot, writes_enabled, applied);
            }
        }
        // No card: the action row sits right under the last card.
        self.apply_bar(ui, snapshot, writes_enabled, applied)
    }

    fn effect_panel(&mut self, ui: &mut egui::Ui) {
        let e = &mut self.effect;
        ui_kit::section(ui, tr("Effetto", "Effect"), |ui| {
            egui::ComboBox::from_id_salt("mode")
                .selected_text(e.mode.name())
                .width(ui.available_width())
                .show_ui(ui, |ui| {
                    for m in LightingMode::ALL {
                        if ui_kit::combo_item(ui, e.mode == m, m.name()).clicked() {
                            e.mode = m;
                        }
                    }
                })
                .response
                .on_hover_cursor(egui::CursorIcon::PointingHand);
        });
        ui_kit::section(ui, tr("Colore", "Colour"), |ui| {
            ui_kit::segmented(
                ui,
                &mut e.colour_mode,
                &[
                    (ColourMode::Fixed, tr("Fisso", "Fixed")),
                    (ColourMode::Rainbow, tr("Arcobaleno", "Rainbow")),
                ],
            );
            if e.colour_mode == ColourMode::Fixed {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    egui::color_picker::color_edit_button_srgb(ui, &mut e.color);
                    let [r, g, b] = e.color;
                    ui.label(
                        RichText::new(format!("#{r:02X}{g:02X}{b:02X}"))
                            .color(palette(ui).text_secondary),
                    );
                });
            }
        });
        ui_kit::section(ui, tr("Luminosità", "Brightness"), |ui| {
            // 1–5, as in the original app.
            ui_kit::slider(
                ui,
                egui::Slider::new(&mut e.brightness, 1..=5).show_value(true),
            );
        });
        ui_kit::section(ui, tr("Movimento", "Motion"), |ui| {
            ui.add_enabled_ui(e.mode.has_speed(), |ui| {
                ui.label(RichText::new(tr("Velocità", "Speed")).color(palette(ui).text_secondary));
                ui_kit::slider(ui, egui::Slider::new(&mut e.speed, 1..=5));
                // Only the directions the original app offers for this
                // effect; without any, it sends 0, as AJAZZ HUB does.
                let offered = e.mode.directions();
                if !offered.contains(&e.direction) {
                    e.direction = offered.first().copied().unwrap_or(Direction::Right);
                }
                if !offered.is_empty() {
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(tr("Direzione", "Direction"))
                            .color(palette(ui).text_secondary),
                    );
                    let choices: Vec<_> = offered
                        .iter()
                        .map(|d| match d {
                            Direction::Left => {
                                (*d, ui_kit::Icon::ArrowLeft, tr("Verso sinistra", "Left"))
                            }
                            Direction::Up => (*d, ui_kit::Icon::ArrowUp, tr("Verso l'alto", "Up")),
                            Direction::Down => {
                                (*d, ui_kit::Icon::ArrowDown, tr("Verso il basso", "Down"))
                            }
                            Direction::Right => {
                                (*d, ui_kit::Icon::ArrowRight, tr("Verso destra", "Right"))
                            }
                        })
                        .collect();
                    ui_kit::icon_choice(ui, &mut e.direction, &choices);
                }
            });
        });
    }

    fn per_key_panel(&mut self, ui: &mut egui::Ui) {
        match self.selected_key.and_then(|id| PROFILE.element(id)) {
            Some(e) => {
                ui_kit::element_header(ui, e, &[]);
                let current = self.colors.keys.get(e.id).copied();
                let photo = photo_view::texture(ui.ctx(), &PROFILE.photo).map(|t| t.id());
                let level = self.brightness;
                photo_view::zoom(ui, &PROFILE, e, PREVIEW_HEIGHT, |painter, m, e| {
                    if let (Some(c), Some(tex)) = (current, photo)
                        && level > 0
                    {
                        let c = light(Color32::from_rgb(c.0, c.1, c.2), level);
                        photo_view::paint_glow(painter, m, e, c);
                        photo_view::paint_lit_cap(painter, tex, m, e, c);
                    }
                });
                ui.add_space(12.0);
                ui_kit::section(ui, tr("Colore del tasto", "Key colour"), |ui| {
                    ui.horizontal(|ui| {
                        let mut rgb = current.map_or([0, 0, 0], |c| [c.0, c.1, c.2]);
                        if egui::color_picker::color_edit_button_srgb(ui, &mut rgb).changed() {
                            self.colors
                                .keys
                                .insert(e.id.to_owned(), Rgb(rgb[0], rgb[1], rgb[2]));
                        }
                        ui.label(match current {
                            Some(c) => RichText::new(format!("#{:02X}{:02X}{:02X}", c.0, c.1, c.2))
                                .color(palette(ui).text_secondary),
                            None => {
                                RichText::new(tr("Spento", "Off")).color(palette(ui).text_muted)
                            }
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add_enabled(
                                    current.is_some(),
                                    egui::Button::new(tr("Spegni", "Turn off")),
                                )
                                .clicked()
                            {
                                self.colors.keys.remove(e.id);
                            }
                        });
                    });
                });
            }
            None => {
                ui_kit::header(ui, tr("Colori per tasto", "Per-key colours"), &[]);
                ui.add_space(10.0);
            }
        }
        ui_kit::section(ui, tr("Pennello", "Brush"), |ui| {
            ui.horizontal(|ui| {
                egui::color_picker::color_edit_button_srgb(ui, &mut self.brush);
                let [r, g, b] = self.brush;
                ui.label(
                    RichText::new(format!("#{r:02X}{g:02X}{b:02X}"))
                        .color(palette(ui).text_secondary),
                );
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.button(tr("Colora tutti", "Colour all")).clicked() {
                    let [r, g, b] = self.brush;
                    self.colors = PerKeyColors::filled(Rgb(r, g, b));
                }
                if ui.button(tr("Spegni tutti", "Turn all off")).clicked() {
                    self.colors = PerKeyColors::default();
                }
            });
        });
        ui_kit::section(ui, tr("Luminosità", "Brightness"), |ui| {
            ui_kit::slider(ui, egui::Slider::new(&mut self.brightness, 0..=5));
        });
    }

    /// "Real-time Lighting" and "Music Rhythm": the effects of the original app
    /// pages, rebuilt from its capture, with Start and Stop.
    fn live_panel(
        &mut self,
        ui: &mut egui::Ui,
        snapshot: Option<&Snapshot>,
        writes_enabled: bool,
        applied: Option<&Lighting>,
    ) -> Option<Event> {
        let music = self.kind == Kind::Music;
        let sample = Operation::StreamFrames {
            frames: vec![PerKeyColors::default()],
            interval: hub_protocol::ops::stream::FRAME_INTERVAL,
        };
        // The cable streams the colours of every key; through the receiver
        // only the music rhythm exists, drawn by the keyboard.
        let mut target = target(snapshot, &sample);
        let receiver = match (&target, music) {
            (Err(_), true) => receiver_target(snapshot),
            _ => None,
        };
        if let Some(d) = receiver {
            target = Ok(d);
        }
        self.music24 = music
            && self
                .live
                .as_ref()
                .map_or(receiver.is_some(), LiveRun::through_receiver);

        let s = &mut self.live_settings;
        if music {
            // Through the receiver the keyboard draws the bars: no screen.
            if self.music24 && s.effect == PcEffect::Ambilight {
                s.effect = PcEffect::Music;
            }
            let backgrounds: &[MusicColour] = if self.music24 {
                &MusicColour::BACKGROUND
            } else {
                &MusicStyle::CABLE_BACKGROUND
            };
            music_panel(ui, &mut s.effect, &mut s.music, backgrounds, !self.music24);
        } else {
            live_effect_panel(ui, s);
        }
        let mut event = None;
        // Same logic as the other pages: the choice is previewed on the photo
        // and goes to the device with Applica; it runs until other lighting
        // is applied.
        ui.vertical(|ui| {
            let running = self.live.as_ref().map(LiveRun::settings);
            let pending = running.is_none_or(|s| s != Some(self.live_settings));
            // The running stream takes the new settings only on the same link:
            // through the receiver there is just the music rhythm.
            let fits = self
                .live
                .as_ref()
                .is_some_and(|r| r.through_receiver() == self.music24);
            let ready = writes_enabled && self.job.is_none() && pending && (fits || target.is_ok());
            let apply = ui_kit::auto_apply(ui, pending, ready);
            if let Some(w) = self.live.as_ref().and_then(|run| run.warning()) {
                ui.colored_label(ui.visuals().warn_fg_color, w);
            }
            if !writes_enabled {
                ui.label(
                    RichText::new(tr(
                        "Scritture disattivate: abilitale in Impostazioni per applicare.",
                        "Writes are off: turn them on in Settings to apply.",
                    ))
                    .weak(),
                );
            } else if !fits && let Err(reason) = &target {
                ui.colored_label(ui.visuals().warn_fg_color, reason);
            }
            if !apply {
                return;
            }
            if fits {
                if let Some(run) = &self.live {
                    run.set(self.live_settings);
                }
                return;
            }
            if let Ok(d) = target {
                // A stream on the other link is replaced; the lighting to
                // restore when the app closes stays the last applied.
                if let Some(run) = self.live.take() {
                    run.replace();
                }
                self.live = Some(LiveRun::start(
                    d.clone(),
                    self.live_settings,
                    applied.map(to_operation),
                    ui.ctx().clone(),
                ));
                event = Some(Event::Info(
                    if music {
                        tr("Ritmo musicale avviato", "Music rhythm started")
                    } else {
                        tr("Luci in tempo reale avviate", "Real-time lighting started")
                    }
                    .into(),
                ));
            }
        });
        event
    }

    fn apply_bar(
        &mut self,
        ui: &mut egui::Ui,
        snapshot: Option<&Snapshot>,
        writes_enabled: bool,
        applied: Option<&Lighting>,
    ) -> Option<Event> {
        let lighting = self.lighting();
        let operation = to_operation(&lighting);
        let target = target(snapshot, &operation);
        let mut event = None;

        // Only a pending change is worth a note, left of the button.
        // A running stream is replaced only by Applica.
        let pending = self.live.is_some() || applied.is_some_and(|a| *a != lighting);
        ui.vertical(|ui| {
            let busy = self.job.is_some();
            let ready = writes_enabled && target.is_ok() && !busy;
            let apply = ui_kit::auto_apply(ui, pending, ready);
            if busy {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(tr("Applicazione in corso…", "Applying…"));
                });
            } else if !writes_enabled {
                ui.label(
                    RichText::new(tr(
                        "Scritture disattivate: abilitale in Impostazioni per applicare.",
                        "Writes are off: turn them on in Settings to apply.",
                    ))
                    .weak(),
                );
            } else {
                if let Err(reason) = &target {
                    ui.colored_label(ui.visuals().warn_fg_color, reason);
                }
            }
            if apply && let Ok(d) = &target {
                // The applied lighting replaces a running stream.
                if let Some(run) = self.live.take() {
                    run.replace();
                }
                let device = (*d).clone();
                let (tx, rx) = channel();
                let ctx = ui.ctx().clone();
                std::thread::spawn(move || {
                    let result = match write::send(&device, &operation, &[], &Timing::default()) {
                        Ok(report) => report.result.map_err(|e| e.to_string()),
                        Err(refusal) => Err(refusal.to_string()),
                    };
                    let _ = tx.send(result);
                    ctx.request_repaint();
                });
                self.job = Some(rx);
                self.pending = Some(lighting.clone());
                event = Some(Event::Info(
                    tr("Invio alla periferica…", "Sending to the device…").into(),
                ));
            }
        });
        event
    }
}

pub(crate) fn to_operation(l: &Lighting) -> Operation {
    match l {
        Lighting::OnBoard { effect } => Operation::SetLighting(*effect),
        Lighting::PerKey { colors, brightness } => Operation::SetPerKey {
            colors: colors.clone(),
            brightness: *brightness,
        },
    }
}

/// The one keyboard the operation can be written to, or why there is none.
pub(crate) fn target<'a>(
    snapshot: Option<&'a Snapshot>,
    operation: &Operation,
) -> Result<&'a DetectedDevice, String> {
    let snapshot = snapshot.ok_or(tr("Rilevamento in corso…", "Detecting…"))?;
    let app_running = !snapshot.ajazz_app.is_empty();
    if app_running {
        return Err(Refusal::AjazzAppRunning.to_string());
    }
    let candidates: Vec<_> = snapshot
        .devices
        .iter()
        .filter(|d| d.recognition.as_ref().is_some_and(|r| r.model.is_some()))
        .map(|d| (d, write::check(d, operation, &[], app_running)))
        .collect();
    let mut ok: Vec<&DetectedDevice> = candidates
        .iter()
        .filter(|(_, c)| c.is_ok())
        .map(|(d, _)| *d)
        .collect();
    // The receiver usually stays plugged in while the cable is connected:
    // the cable carries everything, so it wins.
    let by_cable = |d: &&DetectedDevice| {
        d.recognition
            .as_ref()
            .is_some_and(|r| r.connection == hub_device::Connection::UsbCable)
    };
    if ok.iter().any(by_cable) {
        ok.retain(by_cable);
    }
    match ok.as_slice() {
        [d] => Ok(d),
        [] => Err(candidates
            .iter()
            .find_map(|(_, c)| match c {
                Err(Refusal::Invalid(e)) => Some(tr!("Dati non validi: {e}", "Invalid data: {e}")),
                _ => None,
            })
            .unwrap_or_else(|| crate::devices::cable_required_reason(Some(snapshot)))),
        _ => Err(tr(
            "Più periferiche scrivibili collegate: lasciane una sola.",
            "More than one writable device connected: leave only one.",
        )
        .into()),
    }
}

/// The controls of the "Real-time Lighting" page: the effect, Colorful or
/// the colour chosen, and Lighting Speed, each where the effect has it.
fn live_effect_panel(ui: &mut egui::Ui, s: &mut Settings) {
    ui_kit::section(ui, tr("Effetto", "Effect"), |ui| {
        egui::ComboBox::from_id_salt("live-effect")
            .selected_text(s.effect.name())
            .width(ui.available_width())
            .show_ui(ui, |ui| {
                for effect in PcEffect::ALL.into_iter().filter(|e| !e.on_music_page()) {
                    if ui_kit::combo_item(ui, s.effect == effect, effect.name()).clicked() {
                        s.effect = effect;
                    }
                }
            })
            .response
            .on_hover_cursor(egui::CursorIcon::PointingHand);
    });
    let colourful = s.effect.has_colourful();
    if colourful || s.effect.uses_colour(s.colourful) {
        ui_kit::section(ui, tr("Colore", "Colour"), |ui| {
            if colourful {
                ui_kit::segmented(
                    ui,
                    &mut s.colourful,
                    &[
                        (false, tr("Fisso", "Fixed")),
                        (true, tr("Multicolore", "Colorful")),
                    ],
                );
            }
            if s.effect.uses_colour(s.colourful) {
                if colourful {
                    ui.add_space(6.0);
                }
                ui.horizontal(|ui| {
                    egui::color_picker::color_edit_button_srgb(ui, &mut s.colour)
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    let [r, g, b] = s.colour;
                    ui.label(
                        RichText::new(format!("#{r:02X}{g:02X}{b:02X}"))
                            .color(palette(ui).text_secondary),
                    );
                });
            }
        });
    }
    if s.effect.has_speed() {
        ui_kit::section(ui, tr("Movimento", "Motion"), |ui| {
            ui.label(RichText::new(tr("Velocità", "Speed")).color(palette(ui).text_secondary));
            ui_kit::slider(
                ui,
                egui::Slider::new(&mut s.speed, realtime::SPEED_MIN..=realtime::SPEED_MAX),
            );
        });
    }
    ui_kit::section(ui, tr("Tasti", "Keys"), |ui| {
        // A group shows as chosen while the keys are exactly that group;
        // keys clicked on the photo leave every group unmarked.
        ui_kit::segmented(
            ui,
            &mut s.keys,
            &[
                (KeySet::ALL, tr("Tutti", "All")),
                (KeySet::numeric(), tr("Numeri", "Numbers")),
                (KeySet::wasd(), "WASD"),
            ],
        );
    });
}

/// The controls of the "Music Rhythm" page: the bars' colour, the
/// background (`backgrounds` after Off: the receiver takes only solid
/// colours) and the amplitude. Over the cable the rhythm list ends with
/// Ambilight (`ambilight`), which has no other setting.
fn music_panel(
    ui: &mut egui::Ui,
    effect: &mut PcEffect,
    m: &mut MusicStyle,
    backgrounds: &[MusicColour],
    ambilight: bool,
) {
    if m.background.is_some_and(|c| !backgrounds.contains(&c)) {
        m.background = None;
    }
    let combo = |ui: &mut egui::Ui, id: &str, shown: &str, add: &mut dyn FnMut(&mut egui::Ui)| {
        egui::ComboBox::from_id_salt(id)
            .selected_text(shown)
            .width(ui.available_width())
            .show_ui(ui, |ui| add(ui))
            .response
            .on_hover_cursor(egui::CursorIcon::PointingHand);
    };
    ui_kit::section(ui, tr("Ritmo", "Rhythm"), |ui| {
        let shown = if *effect == PcEffect::Ambilight {
            PcEffect::Ambilight.name()
        } else {
            m.rhythm.name()
        };
        combo(ui, "music24-rhythm", shown, &mut |ui| {
            for c in MusicColour::RHYTHM {
                let on = *effect == PcEffect::Music && m.rhythm == c;
                if ui_kit::combo_item(ui, on, c.name()).clicked() {
                    m.rhythm = c;
                    *effect = PcEffect::Music;
                }
            }
            if ambilight {
                let on = *effect == PcEffect::Ambilight;
                if ui_kit::combo_item(ui, on, PcEffect::Ambilight.name()).clicked() {
                    *effect = PcEffect::Ambilight;
                }
            }
        });
    });
    if *effect == PcEffect::Ambilight {
        return;
    }
    ui_kit::section(ui, tr("Sfondo", "Background"), |ui| {
        let shown = m.background.map_or(tr("Spento", "Off"), MusicColour::name);
        combo(ui, "music24-background", shown, &mut |ui| {
            if ui_kit::combo_item(ui, m.background.is_none(), tr("Spento", "Off")).clicked() {
                m.background = None;
            }
            for &c in backgrounds {
                if ui_kit::combo_item(ui, m.background == Some(c), c.name()).clicked() {
                    m.background = Some(c);
                }
            }
        });
        ui.add_space(6.0);
        ui.add_enabled_ui(m.background.is_some(), |ui| {
            ui.label(
                RichText::new(tr("Luminosità", "Brightness")).color(palette(ui).text_secondary),
            );
            ui_kit::slider(
                ui,
                egui::Slider::new(&mut m.background_brightness, 0..=100).suffix(" %"),
            );
        });
    });
    ui_kit::section(ui, tr("Ampiezza", "Amplitude"), |ui| {
        ui_kit::slider(
            ui,
            egui::Slider::new(&mut m.amplitude, 0..=100).suffix(" %"),
        );
    });
}

/// The one keyboard linked through a 2.4 GHz receiver that can take the
/// music rhythm, if there is exactly one.
fn receiver_target(snapshot: Option<&Snapshot>) -> Option<&DetectedDevice> {
    let snapshot = snapshot?;
    if !snapshot.ajazz_app.is_empty() {
        return None;
    }
    let mut found = snapshot
        .devices
        .iter()
        .filter(|d| write::check_music(d, false).is_ok());
    let d = found.next()?;
    found.next().is_none().then_some(d)
}

/// A LED colour at brightness `level` (1..=5) as drawn on the photo.
/// The light of an LED sent `c`: its hue, as strong as its brightness, so
/// a dim key fades into the photo instead of casting a dark halo.
pub(crate) fn led_light(c: Rgb) -> Option<Color32> {
    let m = c.0.max(c.1).max(c.2);
    (m > 0).then(|| Color32::from_rgba_premultiplied(c.0, c.1, c.2, m))
}

pub(crate) fn light(color: Color32, level: u8) -> Color32 {
    color.gamma_multiply(0.45 + 0.55 * f32::from(level.min(5)) / 5.0)
}

/// Key centres of the AK820 Pro photo, relative to the keyboard crop.
fn effect_keys() -> EffectPreview {
    let photo = &PROFILE.photo;
    let crop = photo.crop;
    EffectPreview::new(
        PROFILE
            .elements
            .iter()
            .filter(|e| e.kind == ElementKind::Key)
            .map(|e| {
                let b = e.shape.bounds(photo.aspect());
                let pos = KeyPos {
                    x: ((b.x0 + b.x1) / 2.0 - crop.x0) / crop.width(),
                    y: ((b.y0 + b.y1) / 2.0 - crop.y0) / crop.height(),
                };
                (e.id, pos)
            }),
        photo.crop_aspect(),
    )
}
