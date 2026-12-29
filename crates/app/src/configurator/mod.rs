//! Photo configurator: the device's official photograph in the middle of the
//! page, one hotspot per physical element (keys, display, knob), and a single
//! configuration panel on the right whose content follows the selection.
//! The photo never leaves the page: selecting an element only changes the panel.
//!
//! - `profile`    — data model (photo, elements, normalised hotspots);
//! - `photo_view` — reusable photo widget (fit, hover, selection, zoom);
//! - `callout`    — the line and the box that present an element;
//! - `layout`     — page layout shared with the Luci page.
//!
//! The photo of each device is described in its folder (`crate::devices`).

pub mod callout;
pub mod layout;
pub mod photo_view;
pub mod profile;

use crate::devices::ajazz::ak820_pro::display::DisplayPage;
use crate::devices::ajazz::{aj179_pro, ak33_rgb, ak820_pro};
use crate::devices::elgato::stream_deck;
use crate::devices::logitech::{g435, k120, mx_vertical};
use crate::devices::tc_helicon::goxlr_mini;
use crate::keymaps::{self, KeymapEditor};
use crate::lighting;
use crate::ui_kit as panel;
use crate::virtual_keyboard;
use callout::{Callout, Says};
use device::{Model, Snapshot};
use eframe::egui::{self, Pos2};
use i18n::tr;
use layout::Part;
use photo_view::PhotoView;
use profile::{DeviceProfile, Element, ElementKind, PhotoAsset};
use protocol::ops::{KeyAction, Layer};

/// Every device that has a photo profile. A new device is one more entry.
/// Picks the colour `color` on every photo of `model`.
pub fn set_color(model: Model, color: &str) {
    for p in profiles().into_iter().chain([&*aj179_pro::photo::SIDE]) {
        if p.model == model {
            profile::set_color(&p.photo, color);
        }
    }
    if model == Model::GoxlrMini {
        profile::set_color(&goxlr_mini::PHOTO, color);
    }
    if model == Model::G435 {
        profile::set_color(&g435::PHOTO, color);
    }
}

pub fn profiles() -> [&'static DeviceProfile; 4] {
    [
        &ak820_pro::photo::PROFILE,
        &aj179_pro::photo::PROFILE,
        &ak33_rgb::photo::PROFILE,
        &k120::photo::PROFILE,
    ]
}

pub fn profile_for(model: Model) -> Option<&'static DeviceProfile> {
    profiles().into_iter().find(|p| p.model == model)
}

/// The photo that stands for `model` on the home screen and flies to its
/// page and back. Every device has one: a new model does not build without.
pub fn photo_of(model: Model) -> &'static PhotoAsset {
    match model {
        Model::Ak820Pro => &ak820_pro::photo::PROFILE.photo,
        Model::Aj179Pro => &aj179_pro::photo::PROFILE.photo,
        Model::Ak33Rgb => &ak33_rgb::photo::PROFILE.photo,
        Model::GoxlrMini => &goxlr_mini::PHOTO,
        Model::G435 => &g435::PHOTO,
        Model::StreamDeck => stream_deck::photo(),
        Model::MxVertical => &mx_vertical::PHOTO,
        Model::K120 => &k120::photo::PROFILE.photo,
    }
}

/// The same, cut out.
pub fn cutout_of(ctx: &egui::Context, model: Model) -> Option<photo_view::Cutout> {
    match model {
        // Their background is already transparent.
        Model::GoxlrMini => goxlr_mini::picture(ctx),
        Model::G435 => g435::picture(ctx),
        Model::StreamDeck => stream_deck::picture(ctx),
        _ => photo_view::cutout_texture(ctx, photo_of(model)),
    }
}

pub enum Event {
    Info(String),
    Error(String),
}

/// What the page needs from the rest of the app for one frame.
pub struct Inputs<'a> {
    pub snapshot: Option<&'a Snapshot>,
    pub writes_enabled: bool,
    pub display: &'a mut DisplayPage,
}

pub struct ConfiguratorPage {
    profile: &'static DeviceProfile,
    selected: Option<&'static str>,
    /// Selection shown by the panel and when it changed (panel fade-in).
    panel_shown: (Option<&'static str>, f64),
    pub keymaps: KeymapEditor,
    /// Where the photo was drawn last frame (end of the page transition).
    photo_rect: Option<egui::Rect>,
    /// The photo is not drawn: the page transition draws it in flight.
    pub hide_photo: bool,
    /// 0..1: the panel's content sliding in from the right; 1 = in place.
    pub panel_slide: f32,
}

impl ConfiguratorPage {
    pub fn new(keys: Option<config::KeyStore>) -> Self {
        Self {
            profile: &ak820_pro::photo::PROFILE,
            selected: None,
            panel_shown: (None, 0.0),
            keymaps: KeymapEditor::new(keys),
            photo_rect: None,
            hide_photo: false,
            panel_slide: 1.0,
        }
    }

    pub fn poll(&mut self) -> Option<Event> {
        self.keymaps.poll().map(|e| match e {
            keymaps::Event::Info(t) => Event::Info(t),
            keymaps::Event::Error(t) => Event::Error(t),
        })
    }

    /// Where the photo sits on the page, once the page has been laid out.
    pub fn photo_rect(&self) -> Option<egui::Rect> {
        self.photo_rect
    }

    fn selected_element(&self) -> Option<&'static Element> {
        let id = self.selected?;
        self.profile.element(id)
    }

    /// The selected key, when it can be remapped on the current layer.
    fn remappable_key(&self) -> Option<&'static str> {
        let e = self.selected_element()?;
        let locked = e.id == "Fn"
            || (self.keymaps.layer == Layer::Fn && protocol::layout::fn_layer_locked(e.id));
        (e.kind == ElementKind::Key && protocol::layout::key(e.id).is_some() && !locked)
            .then_some(e.id)
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, mut inputs: Inputs<'_>) -> Option<Event> {
        let mut event = None;
        let screen = inputs.display.screen(ui);
        layout::device_bar(
            ui,
            tr("Configuratore", "Configurator"),
            self.profile,
            inputs.snapshot,
        );
        let slide = self.panel_slide;
        let aspect = self.profile.photo.crop_aspect();
        layout::split(ui, "configurator", aspect, slide, |ui, part| match part {
            Part::Panel => {
                if let Some(e) = self.faded_panel(ui, &mut inputs) {
                    event = Some(e);
                }
            }
            Part::Photo => self.photo(ui, screen),
        });
        event
    }

    /// The panel, fading in briefly when the selection changes.
    fn faded_panel(&mut self, ui: &mut egui::Ui, inputs: &mut Inputs<'_>) -> Option<Event> {
        let fade = f64::from(crate::theme::anim(0.14)).max(1e-3);
        let now = ui.input(|i| i.time);
        if self.panel_shown.0 != self.selected {
            self.panel_shown = (self.selected, now);
        }
        let t = ((now - self.panel_shown.1) / fade).clamp(0.0, 1.0) as f32;
        if t < 1.0 {
            ui.ctx().request_repaint();
        }
        ui.scope(|ui| {
            ui.multiply_opacity(0.35 + 0.65 * t);
            self.panel(ui, inputs)
        })
        .inner
    }

    /// The photo with its hotspots, filling the space left of the panel,
    /// and the layer switch centred under the keyboard. On the Fn layer the
    /// keys it cannot remap are highlighted, as in the original app.
    fn photo(&mut self, ui: &mut egui::Ui, screen: photo_view::Screen) {
        let Some(whole) = layout::photo_area(ui) else {
            return;
        };
        let mut area = layout::under_box(whole);
        // The virtual keyboard takes the bottom of the page; the photo shrinks.
        let keyboard =
            virtual_keyboard::size(area.width(), area.height() * 0.5).map(|(unit, height)| {
                area.max.y -= height + 4.0;
                (unit, height)
            });
        let fn_layer = ui.ctx().animate_bool_with_time(
            egui::Id::unique("configurator-fn-marks"),
            self.keymaps.layer == Layer::Fn,
            crate::theme::anim(0.18),
        );

        let keymaps = &self.keymaps;
        let mut view = PhotoView::new("configurator");
        view.selected = self.selected;
        view.marked = &protocol::layout::FN_LAYER_LOCKED;
        view.marked_strength = fn_layer;
        let says = |e: &Element| {
            if e.kind != ElementKind::Key {
                return None;
            }
            let action = keymaps.action(e.id);
            Some(Says {
                does: keymaps.describe(action),
                changed: action != KeyAction::Default,
            })
        };
        view.callout = Some(Callout {
            area: whole.expand2(egui::vec2(8.0, 0.0)),
            says: &says,
        });
        let hidden = self.hide_photo;
        let out = ui
            .scope(|ui| {
                if hidden {
                    ui.multiply_opacity(0.0);
                }
                view.show(ui, self.profile, area, |painter, m, e| {
                    // The display always shows its content, never the photo's.
                    if e.kind == ElementKind::Display {
                        photo_view::paint_screen(painter, m, e, screen);
                    }
                })
            })
            .inner;
        self.photo_rect = Some(out.mapping.image_rect);

        if let Some(e) = out.clicked {
            self.selected = Some(e.id);
        } else if out.response.clicked() {
            // Click on the photo outside any element: back to the device overview.
            self.selected = None;
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) && !ui.ctx().egui_wants_keyboard_input() {
            self.selected = None;
        }

        let caption = match self.keymaps.layer {
            Layer::Base => tr(
                "Cosa fa ogni tasto quando lo premi da solo",
                "What each key does when pressed on its own",
            ),
            Layer::Fn => tr(
                "Cosa fa ogni tasto mentre tieni premuto Fn",
                "What each key does while Fn is held",
            ),
        };
        layout::switch_under(
            ui,
            "configurator-layer",
            out.mapping.image_rect,
            &mut self.keymaps.layer,
            &[
                (Layer::Base, tr("Livello base", "Base layer")),
                (Layer::Fn, tr("Livello Fn", "Fn layer")),
            ],
            &[],
            caption,
        );

        if let Some((unit, height)) = keyboard
            && !hidden
        {
            // Under the switch and its caption.
            let rect = egui::Rect::from_min_size(
                Pos2::new(area.min.x, out.mapping.image_rect.max.y + 84.0),
                egui::vec2(area.width(), height),
            );
            let key = self.remappable_key();
            let target = key.and_then(|id| match self.keymaps.action(id) {
                KeyAction::Key { modifiers, usage } => Some((modifiers, usage)),
                _ => None,
            });
            if let Some((modifiers, usage)) =
                virtual_keyboard::show(ui, rect, unit, target, key.is_some(), true)
                && let Some(id) = key
            {
                self.keymaps.set_key_target(id, modifiers, usage);
            }
        }
    }

    /// The single configuration panel: same frame, content by selection.
    fn panel(&mut self, ui: &mut egui::Ui, inputs: &mut Inputs<'_>) -> Option<Event> {
        match self.selected_element() {
            None => self.overview_panel(ui, inputs),
            Some(e) => match e.kind {
                ElementKind::Key => self.key_panel(ui, e, inputs),
                ElementKind::Display => {
                    panel::element_header(ui, e, &[tr("Schermo a colori", "Colour screen")]);
                    let screen = inputs.display.screen(ui);
                    photo_view::zoom(ui, self.profile, e, PREVIEW_HEIGHT, |painter, m, e| {
                        photo_view::paint_screen(painter, m, e, screen);
                    });
                    ui.add_space(12.0);
                    // The display needs the cable: otherwise the whole
                    // section stays in view, greyed out.
                    let off =
                        crate::devices::unavailable(inputs.snapshot, crate::devices::Needs::Cable);
                    crate::ui_kit::unavailable(ui, off, |ui| {
                        let preview = inputs.display.preview_ui(ui);
                        inputs
                            .display
                            .panel_ui(ui, inputs.snapshot, inputs.writes_enabled)
                            .or(preview)
                    })
                    .and_then(from_lighting)
                }
                ElementKind::Knob => {
                    knob_panel(ui, self.profile, e);
                    None
                }
                // Mouse buttons have their own page (`crate::devices::ajazz::aj179_pro`).
                ElementKind::Button => None,
            },
        }
    }

    fn overview_panel(&mut self, ui: &mut egui::Ui, inputs: &mut Inputs<'_>) -> Option<Event> {
        let keys = self
            .profile
            .elements
            .iter()
            .filter(|e| e.kind == ElementKind::Key)
            .count();
        panel::header(ui, self.profile.name, &[self.profile.variant]);
        panel::section(
            ui,
            tr("Elementi interattivi", "Interactive elements"),
            |ui| {
                panel::row(ui, tr("Tasti", "Keys"), keys.to_string());
                panel::row(ui, tr("Display LCD", "LCD display"), "128×128");
                panel::row(ui, tr("Manopola", "Knob"), "1");
                let changed = self.keymaps.customised_count();
                panel::row(
                    ui,
                    match self.keymaps.layer {
                        Layer::Base => {
                            tr("Modificati nel livello base", "Changed in the base layer")
                        }
                        Layer::Fn => tr("Modificati nel livello Fn", "Changed in the Fn layer"),
                    },
                    changed.to_string(),
                );
            },
        );
        panel::section(ui, tr("Macro", "Macros"), |ui| {
            let n = self.keymaps.macros().macros.len();
            panel::row(ui, tr("Nella libreria", "In the library"), n.to_string());
        });
        // Applica only for changes left pending from a key: otherwise there
        // is nothing to apply here.
        if self.keymaps.layer_pending() {
            return self.apply(ui, inputs, None);
        }
        None
    }

    fn key_panel(
        &mut self,
        ui: &mut egui::Ui,
        e: &'static Element,
        inputs: &mut Inputs<'_>,
    ) -> Option<Event> {
        let layer = match self.keymaps.layer {
            Layer::Base => tr("Livello base", "Base layer"),
            Layer::Fn => tr("Livello Fn", "Fn layer"),
        };
        panel::element_header(ui, e, &[layer]);
        photo_view::zoom(ui, self.profile, e, PREVIEW_HEIGHT, |_, _, _| {});
        ui.add_space(12.0);
        let Some(key) = protocol::layout::key(e.id) else {
            panel::note(ui, tr("Non configurabile.", "Not configurable."));
            return None;
        };
        self.keymaps.key_sections(ui, key);
        self.apply(ui, inputs, self.remappable_key())
    }

    /// Applica, and Ripristina for `key` (a remappable key) on its left.
    fn apply(
        &mut self,
        ui: &mut egui::Ui,
        inputs: &Inputs<'_>,
        key: Option<&str>,
    ) -> Option<Event> {
        // No card of its own: the button follows the sections above.
        ui.add_space(4.0);
        self.keymaps
            .apply_section(ui, inputs.snapshot, inputs.writes_enabled, key)
            .map(|e| match e {
                keymaps::Event::Info(t) => Event::Info(t),
                keymaps::Event::Error(t) => Event::Error(t),
            })
    }
}

fn from_lighting(e: lighting::Event) -> Option<Event> {
    match e {
        lighting::Event::Info(t) => Some(Event::Info(t)),
        lighting::Event::Error(t) => Some(Event::Error(t)),
        lighting::Event::Applied(_) => None,
    }
}

/// Height of the enlarged element preview at the top of the panel.
pub(crate) const PREVIEW_HEIGHT: f32 = 150.0;

/// The knob has no AJAZZ configuration command: the keyboard itself
/// switches it between the display menu and the PC volume with Fn + press
/// (user-confirmed 2026-12-11), so the panel only shows that shortcut.
fn knob_panel(ui: &mut egui::Ui, profile: &DeviceProfile, e: &Element) {
    panel::element_header(ui, e, &[]);
    photo_view::zoom(ui, profile, e, PREVIEW_HEIGHT, |_, _, _| {});
    ui.add_space(12.0);
    panel::section(ui, tr("Funzione", "Function"), |ui| {
        panel::row(
            ui,
            tr("Modalità", "Mode"),
            tr("Menu del display · Volume", "Display menu · Volume"),
        );
        panel::row(
            ui,
            tr("Cambia modalità", "Change mode"),
            tr("Fn + pressione", "Fn + press"),
        );
    });
}

#[cfg(test)]
mod color_tests {
    use super::{aj179_pro, photo_view, profile};

    /// Every colour, scaled onto the main photo, is cut out where the main
    /// photo is: the hotspots stay on the parts.
    #[test]
    fn every_colour_lands_on_the_main_product() {
        for p in super::profiles()
            .into_iter()
            .chain([&*aj179_pro::photo::SIDE])
        {
            for c in p.photo.colors {
                profile::set_color(&p.photo, c.id);
                let mut full = photo_view::load_photo(&p.photo).expect("decodes");
                let (cut, [x, y]) =
                    photo_view::cutout(&mut full, p.photo.body_radius).expect("product");
                let [pw, ph] = p.photo.size.map(|v| v as f32);
                let k = p.photo.crop;
                let want = [k.x0 * pw, k.y0 * ph, k.x1 * pw, k.y1 * ph];
                let got = [x, y, x + cut.width(), y + cut.height()].map(|v| v as f32);
                for (g, w) in got.iter().zip(want) {
                    assert!(
                        (g - w).abs() <= 6.0,
                        "{} {}: {got:?} vs {want:?}",
                        p.name,
                        c.id
                    );
                }
            }
            if let Some(first) = p.photo.colors.first() {
                profile::set_color(&p.photo, first.id);
            }
        }
    }
}
