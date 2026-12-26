//! The AK33 RGB's pages, on the layout of the other devices: the photo in
//! the middle with the switch under it, one panel on the right.

use super::link::State;
use super::preview::Preview;
use super::share::{self, Import};
use super::{Ak33, Event};
use crate::configurator::PREVIEW_HEIGHT;
use crate::configurator::ak33_rgb::PROFILE;
use crate::configurator::layout::{self, Part};
use crate::configurator::photo_view::{self, Mapping, PhotoView};
use crate::configurator::profile::Element;
use crate::keymaps::{key_capture, usage_name};
use crate::lighting::{led_light, light};
use crate::macro_page::{self, MacroPage};
use crate::share::{self as files, Picked, Share};
use crate::theme::palette;
use crate::ui_kit as kit;
use crate::virtual_keyboard;
use eframe::egui::{self, Color32, Pos2, RichText};
use hub_device::Snapshot;
use hub_i18n::tr;
use hub_protocol::ak33::{
    self as proto, Action, Config, Direction, Effect, KEYS, Key, LEVEL_MAX, Media, TeamColour,
};
use hub_protocol::ops::Rgb;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Configurator,
    Lighting,
    Macros,
    Profiles,
}

/// What the panel offers for a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Category {
    Default,
    Key,
    Media,
    Macro,
    Disabled,
    /// Something else, written with other software.
    Kept,
}

impl Category {
    const OFFERED: [Self; 5] = [
        Self::Default,
        Self::Key,
        Self::Media,
        Self::Macro,
        Self::Disabled,
    ];

    fn of(kb: &Ak33, key: &Key, action: Action) -> Self {
        match action {
            Action::Key(u) if u == key.usage => Self::Default,
            Action::Key(_) => Self::Key,
            Action::Media(_) => Self::Media,
            Action::Disabled => Self::Disabled,
            Action::Macro(n) if kb.macro_name(n).is_some() => Self::Macro,
            Action::Macro(_) | Action::Other(_) => Self::Kept,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Default => tr("Predefinita", "Default"),
            Self::Key => tr("Tasto", "Key"),
            Self::Media => tr("Multimedia", "Multimedia"),
            Self::Macro => tr("Macro", "Macro"),
            Self::Disabled => tr("Disattivato", "Disabled"),
            Self::Kept => tr("Impostata con altro software", "Set with other software"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Draft {
    /// Profile, key and what it did when the edit began.
    of: (u8, &'static str, Action),
    category: Category,
    action: Action,
    /// The key box was just opened: it takes the focus.
    fresh: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Effect,
    PerKey,
}

/// Page state kept between frames.
pub struct Pages {
    selected: Option<&'static str>,
    draft: Option<Draft>,
    pub photo_rect: Option<egui::Rect>,
    pub hide_photo: bool,
    pub panel_slide: f32,
    /// Page and time of the last frame drawn: a page opened again reads the
    /// lighting anew.
    seen: Option<(Page, f64)>,
    /// Key shown in the per-key colours panel.
    painted: Option<&'static str>,
    brush: [u8; 3],
    /// Lighting with a slider being dragged or a colour being picked, and
    /// when it last changed: sent once it settles.
    edit: Option<(Config, f64)>,
    /// A key's colour being picked, sent the same way.
    key_edit: Option<(&'static str, [u8; 3], f64)>,
    /// The effect to go back to from the per-key colours.
    last_effect: Effect,
    effects: Preview,
    /// Import and export of the active profile.
    transfer: Transfer,
    macros: MacroPage,
}

impl Default for Pages {
    fn default() -> Self {
        Self {
            selected: None,
            draft: None,
            photo_rect: None,
            hide_photo: false,
            panel_slide: 1.0,
            seen: None,
            painted: None,
            brush: [0, 255, 0],
            edit: None,
            key_edit: None,
            last_effect: Effect::Drift,
            effects: Preview::default(),
            transfer: Transfer::default(),
            macros: MacroPage::default(),
        }
    }
}

/// A slider or colour is sent this long after the last change.
const SETTLE: f64 = 0.4;

fn profile_name(index: u8) -> String {
    tr!("Profilo {}", "Profile {}", index + 1)
}

fn describe(kb: &Ak33, key: &Key, action: Action) -> String {
    match action {
        Action::Key(u) if u == key.usage => tr("Predefinita", "Default").into(),
        Action::Key(u) => usage_name(u),
        Action::Media(m) => m.name().into(),
        Action::Disabled => tr("Disattivato", "Disabled").into(),
        Action::Macro(n) if let Some(name) = kb.macro_name(n) => {
            tr!("Macro «{name}»", "Macro “{name}”")
        }
        Action::Macro(_) | Action::Other(_) => Category::Kept.label().into(),
    }
}

/// Keys of `map` that do something else than out of the box.
fn changed(map: &proto::KeyMap, default: &proto::KeyMap) -> usize {
    KEYS.iter()
        .filter(|k| {
            map.action(k, default)
                .is_some_and(|a| a != Action::Key(k.usage))
        })
        .count()
}

impl Pages {
    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        page: Page,
        kb: &mut Ak33,
        snapshot: Option<&Snapshot>,
    ) -> Option<Event> {
        let now = ui.input(|i| i.time);
        if self.seen.is_none_or(|(p, t)| p != page || now - t > 1.0) && !kb.busy() {
            kb.refresh();
        }
        self.seen = Some((page, now));
        self.settle(ui, kb, now);
        match page {
            Page::Configurator => self.configurator(ui, kb, snapshot),
            Page::Lighting => self.lighting(ui, kb, snapshot),
            Page::Macros => {
                return self.macros.ui(ui, kb, snapshot, true).map(|e| match e {
                    macro_page::Event::Info(t) => Event::Info(t),
                    macro_page::Event::Error(t) => Event::Error(t),
                });
            }
            Page::Profiles => return profiles(ui, kb, &mut self.transfer),
        }
        None
    }

    /// Sends what was being dragged or picked once it stops changing.
    fn settle(&mut self, ui: &egui::Ui, kb: &mut Ak33, now: f64) {
        if kb.state.is_none() {
            self.edit = None;
            self.key_edit = None;
            return;
        }
        let held = ui.input(|i| i.pointer.any_down());
        let ready = |at: f64| !held && now - at >= SETTLE;
        if let Some((config, at)) = self.edit {
            if ready(at) {
                kb.set_config(config);
                self.edit = None;
            } else {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(100));
            }
        }
        if let Some((id, rgb, at)) = self.key_edit {
            if ready(at) {
                paint(kb, id, rgb);
                self.key_edit = None;
            } else {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(100));
            }
        }
    }

    // -------------------------------------------------------- configurator

    fn configurator(&mut self, ui: &mut egui::Ui, kb: &mut Ak33, snapshot: Option<&Snapshot>) {
        layout::device_bar(ui, tr("Configuratore", "Configurator"), &PROFILE, snapshot);
        layout::split(
            ui,
            "ak33-configurator",
            PROFILE.photo.crop_aspect(),
            self.panel_slide,
            |ui, part| match part {
                Part::Panel => self.panel(ui, kb),
                Part::Photo => self.photo(ui, kb),
            },
        );
    }

    fn photo(&mut self, ui: &mut egui::Ui, kb: &mut Ak33) {
        let Some(mut area) = layout::photo_area(ui) else {
            return;
        };
        // The virtual keyboard takes the bottom of the page; the photo shrinks.
        let keyboard =
            virtual_keyboard::size(area.width(), area.height() * 0.5).map(|(unit, height)| {
                area.max.y -= height + 4.0;
                (unit, height)
            });
        let accent = palette(ui).accent;
        let hidden = self.hide_photo;
        let mut view = PhotoView::new("ak33-configurator");
        view.selected = self.selected;
        let state = kb.state.as_ref();
        let out = ui
            .scope(|ui| {
                if hidden {
                    ui.multiply_opacity(0.0);
                }
                // Badge on keys that do something else than out of the box.
                view.show(ui, &PROFILE, area, |painter, m, e| {
                    let changed = state.zip(proto::key(e.id)).is_some_and(|(s, k)| {
                        s.keymap()
                            .action(k, &s.default_keys)
                            .is_some_and(|a| a != Action::Key(k.usage))
                    });
                    if changed {
                        let b = m.bounds(e);
                        let r = (b.height() * 0.09).clamp(2.5, 5.0);
                        let c = Pos2::new(b.max.x - r * 2.0, b.min.y + r * 2.0);
                        painter.circle_filled(c, r + 1.0, Color32::WHITE);
                        painter.circle_filled(c, r, accent);
                    }
                })
            })
            .inner;
        self.photo_rect = Some(out.mapping.image_rect);
        if let Some(e) = out.clicked {
            self.select(Some(e.id));
        } else if out.response.clicked() {
            self.select(None);
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) && !ui.ctx().egui_wants_keyboard_input() {
            self.select(None);
        }

        self.profile_switch(ui, kb, out.mapping.image_rect);

        if let Some((unit, height)) = keyboard
            && !hidden
        {
            // Under the switch and its caption.
            let rect = egui::Rect::from_min_size(
                Pos2::new(area.min.x, out.mapping.image_rect.max.y + 84.0),
                egui::vec2(area.width(), height),
            );
            let target = self.draft.and_then(|d| match d.action {
                Action::Key(u) => Some((0, u)),
                _ => None,
            });
            if let Some((_, usage)) =
                virtual_keyboard::show(ui, rect, unit, target, self.draft.is_some(), false)
                && let Some(d) = &mut self.draft
            {
                d.action = Action::Key(usage);
                d.category = Category::Key;
            }
        }
    }

    /// The onboard profile, under the photo.
    fn profile_switch(&mut self, ui: &mut egui::Ui, kb: &mut Ak33, image: egui::Rect) {
        let Some(current) = kb.state.as_ref().map(|s| s.profile) else {
            return;
        };
        let mut chosen = current;
        let labels: Vec<String> = (1..=proto::PROFILES).map(|n| n.to_string()).collect();
        let options: Vec<(u8, &str)> = labels
            .iter()
            .enumerate()
            .map(|(i, l)| (i as u8, l.as_str()))
            .collect();
        layout::switch_under(
            ui,
            "ak33-profile",
            image,
            &mut chosen,
            &options,
            &[],
            tr(
                "Profilo attivo sulla periferica",
                "Profile active on the device",
            ),
        );
        if chosen != current && !kb.busy() {
            kb.switch_profile(chosen);
            self.draft = None;
        }
    }

    fn select(&mut self, id: Option<&'static str>) {
        if self.selected != id {
            self.selected = id;
            self.draft = None;
        }
    }

    fn panel(&mut self, ui: &mut egui::Ui, kb: &mut Ak33) {
        let Some((e, key)) = self
            .selected
            .and_then(|id| PROFILE.element(id).zip(proto::key(id)))
        else {
            self.draft = None;
            return overview(ui, kb);
        };
        let tag = kb.state.as_ref().map(|s| profile_name(s.profile));
        let tags: Vec<&str> = tag.iter().map(String::as_str).collect();
        kit::element_header(ui, e, &tags);
        photo_view::zoom(ui, &PROFILE, e, PREVIEW_HEIGHT, |_, _, _| {});
        ui.add_space(12.0);
        let Some(state) = &kb.state else {
            return;
        };
        let Some(current) = state.keymap().action(key, &state.default_keys) else {
            self.draft = None;
            kit::section(ui, tr("Modifica", "Edit"), |ui| {
                kit::note(ui, tr("Non rimappabile.", "Cannot be remapped."));
            });
            return;
        };
        let of = (state.profile, key.id, current);
        let mut draft = self.draft.filter(|d| d.of == of).unwrap_or(Draft {
            of,
            category: Category::of(kb, key, current),
            action: current,
            fresh: false,
        });
        kit::section(ui, tr("Funzione attuale", "Current function"), |ui| {
            ui.label(
                RichText::new(describe(kb, key, current))
                    .font(crate::theme::semibold(16.0))
                    .color(palette(ui).text),
            );
        });
        kit::section(ui, tr("Modifica", "Edit"), |ui| {
            edit_key(ui, key, &mut draft, &kb.playable())
        });
        let factory = Action::Key(key.usage);
        let idle = !kb.busy();
        ui.add_space(4.0);
        let reset = kit::auto_bar(
            ui,
            None,
            Some((
                tr("Ripristina", "Reset"),
                idle && (draft.action != factory || current != factory),
            )),
        );
        let apply = kit::auto_apply(ui, draft.action != current, idle);
        if reset.is_some_and(|r| r.clicked()) {
            draft.action = factory;
            draft.category = Category::Default;
            kb.set_key(key, factory);
        } else if apply {
            kb.set_key(key, draft.action);
        }
        self.draft = Some(draft);
        applying(ui, kb);
    }

    // ------------------------------------------------------------ lighting

    fn lighting(&mut self, ui: &mut egui::Ui, kb: &mut Ak33, snapshot: Option<&Snapshot>) {
        layout::device_bar(ui, tr("Luci", "Lighting"), &PROFILE, snapshot);
        layout::split(
            ui,
            "ak33-lighting",
            PROFILE.photo.crop_aspect(),
            1.0,
            |ui, part| match part {
                Part::Panel => self.lighting_panel(ui, kb),
                Part::Photo => self.lit_photo(ui, kb),
            },
        );
    }

    /// The lighting as edited: what is being dragged or picked, else what
    /// the keyboard has.
    fn shown(&self, kb: &Ak33) -> Option<Config> {
        let s = kb.state.as_ref()?;
        Some(self.edit.map_or(*s.config(), |(c, _)| c))
    }

    fn lit_photo(&mut self, ui: &mut egui::Ui, kb: &mut Ak33) {
        let Some(area) = layout::photo_area(ui) else {
            return;
        };
        let config = self.shown(kb);
        let per_key = config.is_some_and(|c| c.effect() == Some(Effect::PerKey));
        let t = ui.input(|i| i.time) as f32;
        if config
            .and_then(|c| c.effect())
            .is_some_and(Preview::animated)
        {
            ui.ctx().request_repaint();
        }
        let (clicked, secondary, background, image) = {
            let colors = |e: &Element| {
                let c = config.as_ref()?;
                if c.effect().is_some_and(Preview::animated) {
                    let lit = self.effects.light(c, e.id, t)?;
                    return (c.brightness() > 0).then(|| light(lit, c.brightness()));
                }
                still_light(kb, c, self.key_edit, e)
            };
            let mut view = PhotoView::new("ak33-lighting");
            let interactive = |_: &Element| per_key;
            view.interactive = &interactive;
            view.selected = if per_key { self.painted } else { None };
            // Light from under the keys: every glow first, then the caps on top.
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
                if let (Some(c), Some(tex)) = (colors(e), photo) {
                    photo_view::paint_lit_cap(painter, tex, m, e, c);
                }
            });
            (
                out.clicked.map(|e| e.id),
                out.secondary_clicked.map(|e| e.id),
                out.response.clicked(),
                out.mapping.image_rect,
            )
        };
        if per_key {
            if let Some(id) = secondary {
                paint(kb, id, [0; 3]);
                self.painted = Some(id);
            } else if let Some(id) = clicked {
                paint(kb, id, self.brush);
                self.painted = Some(id);
            } else if background {
                self.painted = None;
            }
        }
        let Some(mut c) = config else {
            return;
        };
        let before = if per_key { Kind::PerKey } else { Kind::Effect };
        let mut kind = before;
        layout::switch_under(
            ui,
            "ak33-lighting-kind",
            image,
            &mut kind,
            &[
                (Kind::Effect, tr("Effetto", "Effect")),
                (Kind::PerKey, tr("Colori per tasto", "Per-key colours")),
            ],
            &[],
            if per_key {
                tr(
                    "Clic per colorare · clic destro spegne",
                    "Click to colour · right click turns off",
                )
            } else {
                ""
            },
        );
        if kind != before {
            match kind {
                Kind::PerKey => {
                    self.last_effect = c.effect().unwrap_or(Effect::Drift);
                    c.set_effect(Effect::PerKey);
                }
                Kind::Effect => c.set_effect(self.last_effect),
            }
            self.edit = None;
            kb.set_config(c);
        }
    }

    fn lighting_panel(&mut self, ui: &mut egui::Ui, kb: &mut Ak33) {
        let Some(before) = self.shown(kb) else {
            return;
        };
        let mut c = before;
        // What moves with the pointer waits until it settles.
        let mut moving = false;
        if c.effect() == Some(Effect::PerKey) {
            self.per_key_panel(ui, kb);
        } else {
            effect_panel(ui, &mut c, &mut moving);
        }
        if c.effect().is_none_or(Effect::has_brightness) {
            kit::section(ui, tr("Luminosità", "Brightness"), |ui| {
                let mut v = c.brightness();
                if kit::slider(ui, egui::Slider::new(&mut v, 0..=LEVEL_MAX)).changed() {
                    c.set_brightness(v);
                    moving = true;
                }
            });
        }
        if c.effect() != Some(Effect::PerKey) {
            ui.add_space(4.0);
            let mut factory = c;
            factory.reset_lighting();
            let reset = kit::auto_bar(
                ui,
                None,
                Some((tr("Ripristina", "Reset"), !kb.busy() && c != factory)),
            );
            if reset.is_some_and(|r| r.clicked()) {
                c = factory;
                moving = false;
            }
        }
        if c != before {
            if moving {
                self.edit = Some((c, ui.input(|i| i.time)));
            } else {
                self.edit = None;
                kb.set_config(c);
            }
        }
        applying(ui, kb);
    }

    fn per_key_panel(&mut self, ui: &mut egui::Ui, kb: &mut Ak33) {
        let now = ui.input(|i| i.time);
        let level = self.shown(kb).map_or(0, |c| c.brightness());
        let selected = self
            .painted
            .and_then(|id| PROFILE.element(id).zip(proto::key(id)));
        match (selected, kb.state.as_ref().map(|s| s.colors.clone())) {
            (Some((e, key)), Some(colors)) => {
                kit::element_header(ui, e, &[]);
                let stored = colors.get(key);
                let current = match self.key_edit {
                    Some((id, rgb, _)) if id == e.id => rgb,
                    _ => stored,
                };
                let lit = level_light(current, level);
                let photo = photo_view::texture(ui.ctx(), &PROFILE.photo).map(|t| t.id());
                photo_view::zoom(ui, &PROFILE, e, PREVIEW_HEIGHT, |painter, m, e| {
                    if let (Some(c), Some(tex)) = (lit, photo) {
                        photo_view::paint_glow(painter, m, e, c);
                        photo_view::paint_lit_cap(painter, tex, m, e, c);
                    }
                });
                ui.add_space(12.0);
                kit::section(ui, tr("Colore del tasto", "Key colour"), |ui| {
                    ui.horizontal(|ui| {
                        let mut rgb = current;
                        if colour_button(ui, &mut rgb) {
                            self.key_edit = Some((e.id, rgb, now));
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add_enabled(
                                    current != [0; 3],
                                    egui::Button::new(tr("Spegni", "Turn off")),
                                )
                                .clicked()
                            {
                                self.key_edit = None;
                                paint(kb, e.id, [0; 3]);
                            }
                        });
                    });
                });
            }
            _ => {
                kit::header(ui, tr("Colori per tasto", "Per-key colours"), &[]);
                ui.add_space(10.0);
            }
        }
        kit::section(ui, tr("Pennello", "Brush"), |ui| {
            ui.horizontal(|ui| colour_button(ui, &mut self.brush));
            ui.add_space(4.0);
            // A write for each key: about seven seconds for all of them.
            ui.add_enabled_ui(!kb.busy(), |ui| {
                ui.horizontal(|ui| {
                    if ui.button(tr("Colora tutti", "Colour all")).clicked() {
                        paint_all(kb, self.brush);
                    }
                    if ui.button(tr("Spegni tutti", "Turn all off")).clicked() {
                        paint_all(kb, [0; 3]);
                    }
                });
            });
        });
    }
}

/// Category, then the choice it needs.
fn edit_key(ui: &mut egui::Ui, key: &Key, draft: &mut Draft, macros: &[(u8, String)]) {
    let before = draft.category;
    egui::ComboBox::from_id_salt(("ak33-key-category", key.id))
        .width(ui.available_width())
        .selected_text(draft.category.label())
        .show_ui(ui, |ui| {
            for c in Category::OFFERED {
                if kit::combo_item(ui, draft.category == c, c.label()).clicked() {
                    draft.category = c;
                }
            }
        })
        .response
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if draft.category != before {
        draft.fresh = draft.category == Category::Key;
        draft.action = match draft.category {
            Category::Default | Category::Key => Action::Key(key.usage),
            Category::Media => Action::Media(Media::PlayPause),
            // Without macros the key stays as it is.
            Category::Macro => macros
                .first()
                .map_or(draft.of.2, |(n, _)| Action::Macro(*n)),
            Category::Disabled => Action::Disabled,
            Category::Kept => draft.action,
        };
    }
    ui.add_space(6.0);
    match (draft.category, &mut draft.action) {
        (Category::Key, Action::Key(usage)) => {
            let mut none = 0;
            key_capture(ui, key.id, &mut none, usage, draft.fresh, false);
            draft.fresh = false;
        }
        (Category::Media, Action::Media(media)) => {
            let options = Media::ALL.map(|m| (m, m.name()));
            kit::dropdown(ui, "ak33-key-media", media, &options);
        }
        (Category::Macro, _) if macros.is_empty() => {
            kit::note(ui, tr("Nessuna macro.", "No macros."));
        }
        (Category::Macro, Action::Macro(n)) => {
            let options: Vec<(u8, &str)> = macros.iter().map(|(i, l)| (*i, l.as_str())).collect();
            kit::dropdown(ui, "ak33-key-macro", n, &options);
        }
        _ => {}
    }
}

fn effect_panel(ui: &mut egui::Ui, c: &mut Config, moving: &mut bool) {
    let effect = c.effect();
    kit::section(ui, tr("Effetto", "Effect"), |ui| {
        egui::ComboBox::from_id_salt("ak33-effect")
            .selected_text(effect.map_or("—", Effect::name))
            .width(ui.available_width())
            .show_ui(ui, |ui| {
                for e in Effect::ALL.into_iter().filter(|e| *e != Effect::PerKey) {
                    if kit::combo_item(ui, effect == Some(e), e.name()).clicked() {
                        c.set_effect(e);
                    }
                }
            })
            .response
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if c.effect().is_some_and(Effect::answers_to_keys) {
            ui.add_space(4.0);
            kit::note(
                ui,
                tr(
                    "Si accende quando premi un tasto. Nella foto i tocchi sono simulati.",
                    "Lights up when you press a key. The presses on the photo are simulated.",
                ),
            );
        }
    });
    let Some(effect) = c.effect() else {
        return;
    };
    if effect.has_colour() || effect.has_team() {
        kit::section(ui, tr("Colore", "Colour"), |ui| {
            if effect.has_team() {
                let mut team = c.team();
                kit::segmented(ui, &mut team, &TeamColour::ALL.map(|t| (t, t.name())));
                if team != c.team() {
                    c.set_team(team);
                }
                return;
            }
            if effect.has_multicolour() {
                let mut multi = c.multicolour();
                kit::segmented(
                    ui,
                    &mut multi,
                    &[
                        (false, tr("Fisso", "Fixed")),
                        (true, tr("Multicolore", "Multicolour")),
                    ],
                );
                if multi != c.multicolour() {
                    c.set_multicolour(multi);
                }
                if multi {
                    return;
                }
                ui.add_space(6.0);
            }
            ui.horizontal(|ui| {
                let mut rgb = c.colour();
                if colour_button(ui, &mut rgb) {
                    c.set_colour(rgb);
                    *moving = true;
                }
            });
        });
    }
    if effect.has_speed() || effect.has_direction() {
        kit::section(ui, tr("Movimento", "Motion"), |ui| {
            if effect.has_speed() {
                ui.label(RichText::new(tr("Velocità", "Speed")).color(palette(ui).text_secondary));
                let mut v = c.speed();
                if kit::slider(ui, egui::Slider::new(&mut v, 0..=LEVEL_MAX)).changed() {
                    c.set_speed(v);
                    *moving = true;
                }
            }
            if effect.has_direction() {
                ui.add_space(6.0);
                ui.label(
                    RichText::new(tr("Direzione", "Direction")).color(palette(ui).text_secondary),
                );
                let mut d = c.direction();
                kit::segmented(
                    ui,
                    &mut d,
                    &[
                        (Direction::First, tr("Predefinita", "Default")),
                        (Direction::Second, tr("Inversa", "Reversed")),
                    ],
                );
                if d != c.direction() {
                    c.set_direction(d);
                }
            }
        });
    }
}

/// Colour picker with its code; true when the colour changed.
fn colour_button(ui: &mut egui::Ui, rgb: &mut [u8; 3]) -> bool {
    let changed = egui::color_picker::color_edit_button_srgb(ui, rgb)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .changed();
    let [r, g, b] = *rgb;
    ui.label(RichText::new(format!("#{r:02X}{g:02X}{b:02X}")).color(palette(ui).text_secondary));
    changed
}

fn paint(kb: &mut Ak33, id: &str, rgb: [u8; 3]) {
    if let Some((mut colors, key)) = kb
        .state
        .as_ref()
        .map(|s| s.colors.clone())
        .zip(proto::key(id))
    {
        colors.set(key, rgb);
        kb.set_colors(colors);
    }
}

fn paint_all(kb: &mut Ak33, rgb: [u8; 3]) {
    if let Some(mut colors) = kb.state.as_ref().map(|s| s.colors.clone()) {
        for k in &KEYS {
            colors.set(k, rgb);
        }
        kb.set_colors(colors);
    }
}

fn level_light([r, g, b]: [u8; 3], level: u8) -> Option<Color32> {
    (level > 0)
        .then(|| led_light(Rgb(r, g, b)))
        .flatten()
        .map(|c| light(c, level))
}

/// The light of a key on the photo when nothing moves: its own colour, or
/// the effect's.
fn still_light(
    kb: &Ak33,
    c: &Config,
    editing: Option<(&'static str, [u8; 3], f64)>,
    e: &Element,
) -> Option<Color32> {
    let effect = c.effect()?;
    let rgb = match effect {
        Effect::Off => return None,
        Effect::PerKey => match editing {
            Some((id, rgb, _)) if id == e.id => rgb,
            _ => kb.state.as_ref()?.colors.get(proto::key(e.id)?),
        },
        Effect::Unity => match c.team() {
            TeamColour::Red => [255, 0, 0],
            TeamColour::Yellow => [255, 255, 0],
            TeamColour::Green => [0, 255, 0],
            TeamColour::Blue => [0, 0, 255],
        },
        _ if effect.has_colour() && !(effect.has_multicolour() && c.multicolour()) => c.colour(),
        _ => {
            let b = e.shape.bounds(PROFILE.photo.aspect());
            let hue = (b.x0 + b.x1) / 2.0;
            let c = Color32::from(egui::ecolor::Hsva::new(hue, 1.0, 1.0, 1.0));
            [c.r(), c.g(), c.b()]
        }
    };
    level_light(rgb, c.brightness())
}

fn applying(ui: &mut egui::Ui, kb: &Ak33) {
    if kb.busy() {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(tr("Applicazione in corso…", "Applying…"));
        });
    }
}

fn overview(ui: &mut egui::Ui, kb: &Ak33) {
    kit::header(ui, PROFILE.name, &[PROFILE.variant]);
    let Some(s) = &kb.state else {
        return;
    };
    kit::section(ui, tr("Periferica", "Device"), |ui| {
        kit::row(
            ui,
            tr("Profilo attivo", "Active profile"),
            profile_name(s.profile),
        );
        kit::row(
            ui,
            tr("Tasti modificati", "Changed keys"),
            changed(s.keymap(), &s.default_keys).to_string(),
        );
        if let Some(e) = s.config().effect() {
            kit::row(ui, tr("Luci", "Lighting"), e.name());
        }
    });
}

/// Import and export of the active profile.
#[derive(Default)]
struct Transfer {
    share: Share,
    /// Read from a file, waiting for the user's yes.
    import: Option<Import>,
}

impl Transfer {
    fn ui(&mut self, ui: &mut egui::Ui, kb: &Ak33, state: &State) -> Option<Event> {
        let active = profile_name(state.profile);
        let picked = files::section(ui, &mut self.share, !kb.busy(), Some(&active));
        match picked? {
            Picked::Import(file) => self.read(&file),
            Picked::Export(file) => {
                let (content, left) = share::export(state);
                Some(match files::write(&file, share::DEVICE, &active, content) {
                    Ok(()) => Event::Info(
                        files::exported(&active, &file)
                            + &files::left_out(left, tr("Tasti", "Keys")),
                    ),
                    Err(e) => Event::Error(files::export_failed(e)),
                })
            }
        }
    }

    fn read(&mut self, file: &std::path::Path) -> Option<Event> {
        let read = files::read(file, share::DEVICE);
        match read.and_then(|(name, content)| share::read(name, &content)) {
            Ok(import) => {
                self.import = Some(import);
                None
            }
            Err(e) => Some(Event::Error(files::import_failed(e))),
        }
    }

    /// The question before the profile on the keyboard is replaced.
    fn confirm(&mut self, ui: &egui::Ui, kb: &mut Ak33) -> Option<Event> {
        let (Some(import), Some(state)) = (&self.import, &kb.state) else {
            return None;
        };
        let mut text = tr!(
            "«{}» prende il posto di «{}»: luci e tasti verranno sostituiti.",
            "“{}” takes the place of “{}”: lighting and keys will be replaced.",
            import.name,
            profile_name(state.profile)
        );
        if import.has_colors() {
            text += tr(
                " I colori per tasto cambiano in tutti i profili.",
                " The per-key colours change in every profile.",
            );
        }
        let answer = kit::confirm_dialog(
            ui,
            "import-ak33-profile",
            tr("Importare il profilo?", "Import the profile?"),
            &text,
            tr("Importa", "Import"),
        );
        if let Some(yes) = answer
            && let Some(import) = self.import.take()
            && yes
        {
            return kb.import(&import).err();
        }
        None
    }
}

/// "Profili" page: the onboard profiles, laid out like the other devices'.
fn profiles(ui: &mut egui::Ui, kb: &mut Ak33, transfer: &mut Transfer) -> Option<Event> {
    kit::page_header(ui, tr("Profili", "Profiles"), None);
    let Some(state) = kb.state.clone() else {
        transfer.import = None;
        return None;
    };
    let mut event = None;
    if let Some(file) = files::dropped(ui).first()
        && !kb.busy()
    {
        event = transfer.read(file);
    }
    let list_width = 280.0_f32.min(ui.available_width() * 0.4);
    kit::page_scroll(ui, |ui| {
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(list_width);
                kit::panel(ui, |ui| {
                    kit::section(ui, tr("Sulla periferica", "On the device"), |ui| {
                        let mut clicked = None;
                        for i in 0..proto::PROFILES {
                            let n = changed(&state.keys[usize::from(i)], &state.default_keys);
                            let detail = if n == 0 {
                                tr("Tasti predefiniti", "Default keys").to_owned()
                            } else {
                                tr!("{n} tasti modificati", "{n} keys changed")
                            };
                            let active = i == state.profile;
                            let tag = active.then_some(tr("attivo", "active"));
                            if kit::list_row(ui, &profile_name(i), &detail, tag, active).clicked() {
                                clicked = Some(i);
                            }
                        }
                        if let Some(i) = clicked
                            && !kb.busy()
                        {
                            kb.switch_profile(i);
                        }
                    });
                    if let Some(e) = transfer.ui(ui, kb, &state) {
                        event = Some(e);
                    }
                });
            });
            ui.add_space(16.0);
            ui.vertical(|ui| {
                ui.set_max_width(640.0);
                kit::card(ui, |ui| {
                    let p = palette(ui);
                    ui.label(
                        RichText::new(profile_name(state.profile))
                            .font(crate::theme::semibold(16.0))
                            .color(p.text),
                    );
                    ui.add_space(2.0);
                    ui.horizontal(|ui| {
                        kit::dot(ui, p.success);
                        ui.label(
                            RichText::new(tr("Attivo sulla periferica", "Active on the device"))
                                .small()
                                .color(p.text_secondary),
                        );
                    });
                    kit::divider(ui);
                    kit::section_title(ui, tr("Contenuto", "Contents"));
                    let c = state.config();
                    if let Some(e) = c.effect() {
                        kit::row(ui, tr("Luci", "Lighting"), e.name());
                    }
                    kit::row(
                        ui,
                        tr("Luminosità", "Brightness"),
                        c.brightness().to_string(),
                    );
                    kit::row(
                        ui,
                        tr("Tasti modificati", "Changed keys"),
                        changed(state.keymap(), &state.default_keys).to_string(),
                    );
                });
            });
        })
    });
    transfer.confirm(ui, kb).or(event)
}
