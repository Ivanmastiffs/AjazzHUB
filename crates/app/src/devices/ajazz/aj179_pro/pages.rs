//! The mouse's pages.

use super::actions::{self, Draft};
use super::photo::{self, DPI_BUTTON};
use super::{Event, Mouse};
use crate::configurator::callout::{Callout, Says};
use crate::configurator::layout::{self, Part};
use crate::configurator::photo_view::{self, PhotoView};
use crate::configurator::{
    PREVIEW_HEIGHT,
    profile::{DeviceProfile, Element},
};
use crate::macro_page::{self, MacroPage};
use crate::theme::palette;
use crate::ui_kit as kit;
use device::{Model, Snapshot};
use eframe::egui::{self, Pos2, RichText};
use i18n::tr;
use protocol::mouse::{self as proto, Action, Button, DpiLevel, DpiTable, ReportRate};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Configurator,
    Pointer,
    Macros,
    Profiles,
    Settings,
}

/// Page state kept between frames.
pub struct Pages {
    selected: Option<&'static str>,
    /// The panel's edit of the selected button, before Applica.
    draft: Option<((u8, Button, Draft), Draft)>,
    pub photo_rect: Option<egui::Rect>,
    pub hide_photo: bool,
    pub panel_slide: f32,
    macros: MacroPage,
    /// The active profile's name being typed on the Profili page.
    profile_name: Option<(u8, String)>,
    /// Import and export of the active profile.
    transfer: super::profiles::Transfer,
    /// A DPI value or slider being dragged: sent on release.
    dpi_drag: Option<(usize, u16)>,
    /// A colour being picked and when it last changed: sent once it settles.
    color_edit: Option<(usize, [u8; 3], f64)>,
    /// Debounce / scroll emulation being dragged.
    option_drag: Option<proto::Options>,
    confirm_reset: bool,
}

impl Default for Pages {
    fn default() -> Self {
        Self {
            selected: None,
            draft: None,
            photo_rect: None,
            hide_photo: false,
            panel_slide: 1.0,
            macros: MacroPage::default(),
            profile_name: None,
            transfer: Default::default(),
            dpi_drag: None,
            color_edit: None,
            option_drag: None,
            confirm_reset: false,
        }
    }
}

/// The colour picked is sent this long after the last change.
const COLOR_SETTLE: f64 = 0.4;

impl Pages {
    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        page: Page,
        mouse: &mut Mouse,
        snapshot: Option<&Snapshot>,
    ) -> Option<Event> {
        match page {
            Page::Configurator => self.configurator(ui, mouse, snapshot),
            Page::Pointer => {
                self.pointer(ui, mouse, snapshot);
                None
            }
            Page::Macros => self.macros.ui(ui, mouse, snapshot, true).map(|e| match e {
                macro_page::Event::Info(t) => Event::Info(t),
                macro_page::Event::Error(t) => Event::Error(t),
            }),
            Page::Profiles => {
                let (name, transfer) = (&mut self.profile_name, &mut self.transfer);
                super::profiles::ui(ui, mouse, name, transfer, snapshot)
            }
            Page::Settings => {
                self.settings(ui, mouse, snapshot);
                None
            }
        }
    }

    // -------------------------------------------------------- configurator

    fn configurator(
        &mut self,
        ui: &mut egui::Ui,
        mouse: &mut Mouse,
        snapshot: Option<&Snapshot>,
    ) -> Option<Event> {
        let profile = &*photo::PROFILE;
        layout::device_bar(ui, tr("Configuratore", "Configurator"), profile, snapshot);
        let mut event = None;
        let aspect = views_aspect();
        layout::split(
            ui,
            "mouse-configurator",
            aspect,
            self.panel_slide,
            |ui, part| match part {
                Part::Panel => {
                    if let Some(e) = self.panel(ui, mouse) {
                        event = Some(e);
                    }
                }
                Part::Photo => self.photo(ui, mouse),
            },
        );
        event
    }

    fn photo(&mut self, ui: &mut egui::Ui, mouse: &mut Mouse) {
        let Some(area) = layout::photo_area(ui) else {
            return;
        };
        // From above on the left, from the side on the right, as tall as
        // each other.
        let [top, side] = photo::views();
        let (ta, sa) = (top.photo.crop_aspect(), side.photo.crop_aspect());
        let h = area.height().min((area.width() - VIEW_GAP) / (ta + sa));
        let width = h * (ta + sa) + VIEW_GAP;
        let left = egui::Rect::from_min_size(
            Pos2::new(area.center().x - width / 2.0, area.center().y - h / 2.0),
            egui::vec2(h * ta, h),
        );
        let right = egui::Rect::from_min_size(
            Pos2::new(left.right() + VIEW_GAP, left.top()),
            egui::vec2(h * sa, h),
        );
        let hidden = self.hide_photo;
        let selected = self.selected;
        // The top view flies in from the home screen and back; the side
        // view, which has no flight of its own, comes in from behind it once
        // the flight lands and goes back behind it, fading with the page, on
        // the way home.
        let reveal = ui.ctx().animate_bool_with_time(
            egui::Id::unique("mouse-side-reveal"),
            !hidden,
            crate::theme::anim(0.32),
        );
        let gone = (1.0 - reveal).max(layout::panel_out(ui.ctx()));
        let shift = egui::vec2(-24.0 * gone, 0.0);
        let says = |e: &Element| {
            let button = photo::button(e.id)?;
            let keys = mouse.state.as_ref()?.keys();
            let changed = proto::action_of(keys, button) != button.default_action();
            let does = if changed {
                describe(mouse, button)
            } else {
                tr("Come in origine", "As usual").to_owned()
            };
            Some(Says { does, changed })
        };
        // The clicks are not to be changed: only put back, if the
        // original's software changed them.
        let interactive = |e: &Element| {
            !photo::button(e.id).is_some_and(Button::is_click)
                || says(e).is_some_and(|says| says.changed)
        };
        let show = |ui: &mut egui::Ui, id: &str, profile, rect, opacity: f32, flies: bool| {
            let mut view = PhotoView::new(id);
            view.interactive = &interactive;
            view.selected = selected;
            view.flies = flies;
            view.callout = Some(Callout {
                area: area.expand2(egui::vec2(8.0, 0.0)),
                says: &says,
            });
            ui.scope(|ui| {
                if opacity < 1.0 {
                    ui.multiply_opacity(opacity);
                }
                view.show(ui, profile, rect, |_, _, _| {})
            })
            .inner
        };
        // The side first, behind the top view as it slides out from it.
        let side_out = show(
            ui,
            "mouse-configurator-side",
            side,
            right.translate(shift),
            reveal,
            false,
        );
        let out = show(
            ui,
            "mouse-configurator",
            top,
            left,
            if hidden { 0.0 } else { 1.0 },
            true,
        );
        let put_back = selected
            .and_then(photo::element)
            .is_some_and(|(_, e)| !interactive(e));
        self.photo_rect = Some(out.mapping.image_rect);
        if let Some(e) = out.clicked.or(side_out.clicked) {
            self.select(Some(e.id));
        } else if out.response.clicked() || side_out.response.clicked() {
            self.select(None);
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) && !ui.ctx().egui_wants_keyboard_input() {
            self.select(None);
        }
        if put_back {
            self.select(None);
        }
        // Under both views where they rest, so the switch never follows
        // the side view sliding in.
        let under = out
            .mapping
            .image_rect
            .union(side_out.mapping.image_rect.translate(-shift));

        // The onboard profile, under the photo.
        if let Some(s) = &mouse.state {
            let current = s.options.profile();
            let mut chosen = current;
            let labels: Vec<String> = (1..=proto::PROFILES).map(|n| n.to_string()).collect();
            let options: Vec<(u8, &str)> = labels
                .iter()
                .enumerate()
                .map(|(i, l)| (i as u8, l.as_str()))
                .collect();
            layout::switch_under(
                ui,
                "mouse-profile",
                under,
                &mut chosen,
                &options,
                &[],
                tr(
                    "Profilo attivo sulla periferica",
                    "Profile active on the device",
                ),
            );
            if chosen != current && !mouse.busy() {
                mouse.switch_profile(chosen);
                self.draft = None;
            }
        }
    }

    fn select(&mut self, id: Option<&'static str>) {
        if self.selected != id {
            self.selected = id;
            self.draft = None;
        }
    }

    fn panel(&mut self, ui: &mut egui::Ui, mouse: &mut Mouse) -> Option<Event> {
        let element = self.selected.and_then(photo::element);
        match element {
            None => {
                overview(ui, mouse);
                None
            }
            Some((profile, e)) if e.id == DPI_BUTTON => {
                kit::element_header(ui, e, &[]);
                photo_view::zoom(ui, profile, e, PREVIEW_HEIGHT, |_, _, _| {});
                ui.add_space(12.0);
                kit::section(ui, tr("Funzione", "Function"), |ui| {
                    ui.label(
                        RichText::new(tr("Livello DPI successivo", "Next DPI level"))
                            .font(crate::theme::semibold(16.0))
                            .color(palette(ui).text),
                    );
                });
                None
            }
            Some((profile, e)) => {
                let button = photo::button(e.id)?;
                self.button_panel(ui, mouse, profile, e, button)
            }
        }
    }

    fn button_panel(
        &mut self,
        ui: &mut egui::Ui,
        mouse: &mut Mouse,
        profile: &DeviceProfile,
        e: &Element,
        button: Button,
    ) -> Option<Event> {
        let profile_tag = mouse
            .state
            .as_ref()
            .map(|s| tr!("Profilo {}", "Profile {}", s.options.profile() + 1));
        let tags: Vec<&str> = profile_tag.iter().map(String::as_str).collect();
        kit::element_header(ui, e, &tags);
        photo_view::zoom(ui, profile, e, PREVIEW_HEIGHT, |_, _, _| {});
        ui.add_space(12.0);
        let Some(state) = &mouse.state else {
            return None;
        };
        let current = proto::action_of(state.keys(), button);
        let current_repeat = match current {
            Action::Macro { slot, .. } => mouse.repeat_of(slot),
            _ => 1,
        };
        let saved = Draft {
            action: current,
            repeat: current_repeat,
        };
        let key = (state.options.profile(), button, saved);
        if self.draft.is_none_or(|(k, _)| k != key) {
            self.draft = Some((key, saved));
        }
        let (_, mut draft) = self.draft?;
        let macros = mouse.library.macros.clone();
        let slots = mouse.library.slots.clone();
        kit::section(ui, tr("Funzione attuale", "Current function"), |ui| {
            ui.label(
                RichText::new(actions::describe(current, &macros, &slots, current_repeat))
                    .font(crate::theme::semibold(16.0))
                    .color(palette(ui).text),
            );
        });
        if !button.is_click() {
            kit::section(ui, tr("Modifica", "Edit"), |ui| {
                actions::editor(ui, button, &mut draft, &macros, &slots);
            });
        }
        let pending = draft != saved;
        let valid = actions::valid(button, draft.action, &slots);
        let default = Draft {
            action: button.default_action(),
            repeat: 1,
        };
        let idle = !mouse.busy();
        ui.add_space(4.0);
        let reset = kit::auto_bar(
            ui,
            None,
            Some((
                tr("Ripristina", "Reset"),
                idle && (draft != default || saved != default),
            )),
        );
        let apply = kit::auto_apply(ui, pending && valid, idle);
        let mut event = None;
        if reset.is_some_and(|r| r.clicked()) {
            draft = default;
            if saved != default {
                event = apply_key(mouse, button, draft);
            }
        }
        if apply {
            event = apply_key(mouse, button, draft);
        }
        self.draft = Some((key, draft));
        if mouse.busy() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(tr("Applicazione in corso…", "Applying…"));
            });
        }
        event
    }

    // ------------------------------------------------------------- pointer

    fn pointer(&mut self, ui: &mut egui::Ui, mouse: &mut Mouse, snapshot: Option<&Snapshot>) {
        let title = tr("Puntatore", "Pointer");
        layout::model_bar(ui, title, Model::Aj179Pro, snapshot);
        let Some(state) = mouse.state.clone() else {
            self.dpi_drag = None;
            self.color_edit = None;
            return;
        };
        let variant = state.variant;
        let now = ui.input(|i| i.time);
        // A colour picked a moment ago is sent once it stops changing.
        if let Some((i, color, at)) = self.color_edit {
            if now - at >= COLOR_SETTLE {
                let mut t = state.dpi.clone();
                if let Some(l) = t.levels.get_mut(i) {
                    l.color = color;
                }
                mouse.set_dpi(t);
                self.color_edit = None;
            } else {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs_f64(COLOR_SETTLE));
            }
        }

        ui.scope(|ui| {
            ui.set_max_width(760.0);
            kit::panel(ui, |ui| {
                kit::section(ui, tr("Generale", "General"), |ui| {
                    kit::setting_row(ui, tr("Frequenza di polling", "Polling rate"), "", |ui| {
                        let before = state.options.report_rate().unwrap_or(ReportRate::Hz1000);
                        let mut rate = before;
                        let rates = protocol::mouse::receiver::rates(state.max_rate);
                        let labels: Vec<String> =
                            rates.iter().map(|r| format!("{} Hz", r.hz())).collect();
                        let options: Vec<(ReportRate, &str)> = rates
                            .iter()
                            .zip(&labels)
                            .map(|(r, l)| (*r, l.as_str()))
                            .collect();
                        kit::segmented(ui, &mut rate, &options);
                        if rate != before {
                            let mut o = state.options;
                            o.set_report_rate(rate);
                            mouse.set_options(o);
                        }
                    });
                });
                kit::section(ui, "DPI", |ui| {
                    let mut table = state.dpi.clone();
                    let mut commit = false;
                    for i in 0..variant.dpi_slots.min(table.levels.len()) {
                        if self.dpi_row(ui, &mut table, i, variant, now) {
                            commit = true;
                        }
                    }
                    ui.add_space(6.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .button(tr("Ripristina", "Reset"))
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            table = default_dpi(variant, &table);
                            commit = true;
                        }
                    });
                    if commit {
                        mouse.set_dpi(table);
                    }
                });
            });
        });
    }

    /// One DPI level: on/off, active, value, colour. True when the table
    /// changed and must be sent.
    fn dpi_row(
        &mut self,
        ui: &mut egui::Ui,
        table: &mut DpiTable,
        i: usize,
        variant: &proto::Variant,
        now: f64,
    ) -> bool {
        let p = palette(ui);
        let mut commit = false;
        let level = table.levels[i];
        let enabled = level.enabled();
        let active = usize::from(table.current) == i;
        let enabled_count = table.levels.iter().filter(|l| l.enabled()).count();
        ui.horizontal(|ui| {
            ui.set_min_height(34.0);
            // On / off: at least one level stays on.
            let mut on = enabled;
            let toggle = ui.add_enabled_ui(!(enabled && enabled_count == 1), |ui| {
                kit::toggle(ui, &mut on)
            });
            if toggle.inner.changed() {
                if on {
                    let default = variant.default_dpi.get(i).copied().unwrap_or(0);
                    let v = if default == 0 {
                        variant.dpi_min
                    } else {
                        default
                    };
                    table.levels[i].x = v;
                    table.levels[i].y = v;
                    table.current = i as u8;
                } else {
                    table.levels[i].x = 0;
                    table.levels[i].y = 0;
                    if active {
                        table.current =
                            table.levels.iter().position(DpiLevel::enabled).unwrap_or(0) as u8;
                    }
                }
                commit = true;
            }
            ui.add_space(6.0);
            // The level's name: click makes it the active one.
            let name = RichText::new(format!("DPI {}", i + 1)).color(if active {
                p.accent
            } else if enabled {
                p.text
            } else {
                p.text_muted
            });
            let label = ui
                .add_enabled(enabled, egui::Button::selectable(active, name))
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if label.clicked() && !active {
                table.current = i as u8;
                commit = true;
            }
            ui.add_space(6.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // Colour of the level.
                let shown = match self.color_edit {
                    Some((j, c, _)) if j == i => c,
                    _ => level.color,
                };
                let mut color = shown;
                let picker = ui.add_enabled_ui(enabled, |ui| {
                    egui::color_picker::color_edit_button_srgb(ui, &mut color)
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                });
                if picker.inner.changed() && color != shown {
                    self.color_edit = Some((i, color, now));
                }
                ui.add_space(8.0);
                // Value: sent when the slider is let go.
                let mut value = match self.dpi_drag {
                    Some((j, v)) if j == i => v,
                    _ => level.x,
                };
                if !enabled {
                    value = variant.dpi_min;
                }
                ui.spacing_mut().slider_width = (ui.available_width() - 70.0).max(80.0);
                let slider = ui.add_enabled_ui(enabled, |ui| {
                    kit::slider(
                        ui,
                        egui::Slider::new(&mut value, variant.dpi_min..=variant.dpi_max)
                            .clamping(egui::SliderClamping::Never)
                            .logarithmic(true)
                            .step_by(50.0),
                    )
                });
                let r = slider.inner;
                if r.changed() {
                    let v = snap_dpi(value, variant);
                    self.dpi_drag = Some((i, v));
                }
                if (r.drag_stopped() || (r.changed() && !r.dragged()))
                    && let Some((j, v)) = self.dpi_drag.take()
                    && j == i
                    && v != level.x
                {
                    table.levels[i].x = v;
                    table.levels[i].y = v;
                    commit = true;
                }
            });
        });
        commit
    }

    // ------------------------------------------------------------ settings

    fn settings(&mut self, ui: &mut egui::Ui, mouse: &mut Mouse, snapshot: Option<&Snapshot>) {
        let title = tr("Impostazioni", "Settings");
        layout::model_bar(ui, title, Model::Aj179Pro, snapshot);
        let Some(state) = mouse.state.clone() else {
            self.option_drag = None;
            return;
        };
        let variant = state.variant;
        let shown = self.option_drag.unwrap_or(state.options);
        let mut o = shown;
        let mut sliding = false;
        ui.scope(|ui| {
            ui.set_max_width(760.0);
            kit::panel(ui, |ui| {
                kit::section(ui, tr("Sensore", "Sensor"), |ui| {
                    kit::setting_row(
                        ui,
                        tr("Altezza di sollevamento", "Lift-off distance"),
                        "",
                        |ui| {
                            let mut index = o.lift_off();
                            let labels: Vec<String> = variant
                                .lift_off
                                .iter()
                                .map(|mm| format!("{mm} mm"))
                                .collect();
                            let options: Vec<(u8, &str)> = labels
                                .iter()
                                .enumerate()
                                .map(|(i, l)| (i as u8, l.as_str()))
                                .collect();
                            kit::segmented(ui, &mut index, &options);
                            if index != o.lift_off() {
                                o.set_lift_off(index);
                            }
                        },
                    );
                    kit::setting_row(
                        ui,
                        tr("Correzione rettilinea", "Angle snapping"),
                        "",
                        |ui| {
                            let mut on = o.angle_snap();
                            if kit::toggle(ui, &mut on).changed() {
                                o.set_angle_snap(on);
                            }
                        },
                    );
                    kit::setting_row(
                        ui,
                        tr("Correzione ondulazione", "Ripple control"),
                        "",
                        |ui| {
                            let mut on = o.ripple();
                            if kit::toggle(ui, &mut on).changed() {
                                o.set_ripple(on);
                            }
                        },
                    );
                });
                kit::section(ui, tr("Pulsanti", "Buttons"), |ui| {
                    kit::setting_row(ui, tr("Antirimbalzo", "Debounce"), "", |ui| {
                        let mut v = o.debounce();
                        let r = kit::slider(
                            ui,
                            egui::Slider::new(&mut v, 1..=10)
                                .clamping(egui::SliderClamping::Never)
                                .suffix(" ms"),
                        );
                        if v != o.debounce() {
                            o.set_debounce(v);
                        }
                        sliding |= r.dragged();
                    });
                    kit::setting_row(
                        ui,
                        tr("Emulazione scorrimento", "Scroll emulation"),
                        "",
                        |ui| {
                            let mut v = o.scroll_emulation();
                            let r = kit::slider(
                                ui,
                                egui::Slider::new(&mut v, 1..=255)
                                    .clamping(egui::SliderClamping::Never)
                                    .suffix(" ms"),
                            );
                            if v != o.scroll_emulation() {
                                o.set_scroll_emulation(v);
                            }
                            sliding |= r.dragged();
                        },
                    );
                });
                kit::section(ui, tr("Periferica", "Device"), |ui| {
                    // One sleep time for every wireless link, as on the
                    // keyboard: 2.4 GHz and Bluetooth get the same value.
                    kit::setting_row(ui, tr("Sospensione", "Sleep"), "", |ui| {
                        // Two different times (set elsewhere): none shown,
                        // so any choice writes both.
                        let current = if o.sleep_wireless() == o.sleep_bluetooth() {
                            o.sleep_wireless()
                        } else {
                            u16::MAX
                        };
                        let mut v = current;
                        kit::segmented(
                            ui,
                            &mut v,
                            &[
                                (0, tr("Mai", "Never")),
                                (120, "2 min"),
                                (300, "5 min"),
                                (1800, "30 min"),
                            ],
                        );
                        if v != current {
                            o.set_sleep_wireless(v);
                            o.set_sleep_bluetooth(v);
                        }
                    });
                    kit::row(ui, tr("Sensore", "Sensor"), variant.sensor);
                    kit::row(ui, "Firmware", firmware(state.firmware));
                    kit::setting_row(
                        ui,
                        tr("Impostazioni di fabbrica", "Factory settings"),
                        "",
                        |ui| {
                            if ui
                                .add_enabled(
                                    !mouse.busy(),
                                    egui::Button::new(tr("Ripristina", "Reset")),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                self.confirm_reset = true;
                            }
                        },
                    );
                });
            });
        });

        // Toggles and choices go at once; sliders when let go.
        if sliding {
            self.option_drag = Some(o);
        } else {
            self.option_drag = None;
            if o != state.options {
                mouse.set_options(o);
            }
        }

        if self.confirm_reset {
            match kit::confirm_dialog(
                ui,
                "mouse-factory-reset",
                tr(
                    "Ripristinare le impostazioni di fabbrica?",
                    "Restore the factory settings?",
                ),
                tr(
                    "Pulsanti, DPI e impostazioni della periferica tornano come all'acquisto.",
                    "Buttons, DPI and the device's settings go back to how it shipped.",
                ),
                tr("Ripristina", "Reset"),
            ) {
                Some(true) => {
                    self.confirm_reset = false;
                    mouse.factory_reset();
                }
                Some(false) => self.confirm_reset = false,
                None => {}
            }
        }
    }
}

/// What a button does now, in words; empty before the mouse was read.
fn describe(mouse: &Mouse, button: Button) -> String {
    let Some(state) = &mouse.state else {
        return String::new();
    };
    let action = proto::action_of(state.keys(), button);
    let repeat = match action {
        Action::Macro { slot, .. } => mouse.repeat_of(slot),
        _ => 1,
    };
    let library = &mouse.library;
    actions::describe(action, &library.macros, &library.slots, repeat)
}

fn overview(ui: &mut egui::Ui, mouse: &Mouse) {
    let profile = &*photo::PROFILE;
    let Some(s) = &mouse.state else {
        kit::header(ui, profile.name, &[]);
        return;
    };
    kit::header(ui, profile.name, &[s.variant.sensor]);
    kit::section(ui, tr("Periferica", "Device"), |ui| {
        kit::row(
            ui,
            tr("Profilo attivo", "Active profile"),
            super::profiles::name(mouse, s.options.profile()),
        );
        let changed = Button::ALL
            .iter()
            .filter(|b| proto::action_of(s.keys(), **b) != b.default_action())
            .count();
        kit::row(
            ui,
            tr("Pulsanti modificati", "Changed buttons"),
            changed.to_string(),
        );
        if let Some(l) = s.dpi.levels.get(usize::from(s.dpi.current)) {
            kit::row(ui, "DPI", l.x.to_string());
        }
        if let Some(r) = s.options.report_rate() {
            kit::row(
                ui,
                tr("Frequenza di polling", "Polling rate"),
                format!("{} Hz", r.hz()),
            );
        }
    });
    kit::section(ui, tr("Macro", "Macros"), |ui| {
        kit::row(
            ui,
            tr("Nella libreria", "In the library"),
            mouse.library.macros.macros.len().to_string(),
        );
    });
}

fn apply_key(mouse: &mut Mouse, button: Button, draft: Draft) -> Option<Event> {
    match mouse.set_key(button, draft.action, draft.repeat) {
        Ok(()) => Some(Event::Info(
            tr("Invio alla periferica…", "Sending to the device…").into(),
        )),
        Err(e) => Some(Event::Error(super::capitalise(&e))),
    }
}

/// The original's steps: 50 DPI, 100 from the model's threshold up.
pub(super) fn snap_dpi(v: u16, variant: &proto::Variant) -> u16 {
    let step = if v >= variant.dpi_double_from {
        100
    } else {
        50
    };
    let snapped = ((u32::from(v) + step / 2) / step * step) as u16;
    snapped.clamp(variant.dpi_min, variant.dpi_max)
}

/// The model's levels as shipped, as many as the mouse has; colours kept.
fn default_dpi(variant: &proto::Variant, current: &DpiTable) -> DpiTable {
    DpiTable {
        current: variant.default_current,
        levels: (0..current.levels.len())
            .map(|i| {
                let v = variant.default_dpi.get(i).copied().unwrap_or(0);
                DpiLevel {
                    x: v,
                    y: v,
                    color: current
                        .levels
                        .get(i)
                        .map_or(proto::DEFAULT_DPI_COLORS[i % 8], |l| l.color),
                }
            })
            .collect(),
    }
}

/// `0x0301` as "3.01".
fn firmware(v: u16) -> String {
    format!("{:X}.{:02X}", v >> 8, v & 0xFF)
}

/// Space between the two views of the mouse.
const VIEW_GAP: f32 = 28.0;

/// Width / height of both views side by side, gap included at a typical size.
fn views_aspect() -> f32 {
    let [top, side] = photo::views();
    top.photo.crop_aspect() + side.photo.crop_aspect() + 0.05
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dpi_steps_follow_the_model() {
        let v = &proto::PAW3395;
        assert_eq!(snap_dpi(824, v), 800);
        assert_eq!(snap_dpi(826, v), 850);
        assert_eq!(snap_dpi(16_040, v), 16_000);
        assert_eq!(snap_dpi(16_060, v), 16_100);
        assert_eq!(snap_dpi(10, v), 50);
    }

    #[test]
    fn firmware_reads_as_the_original() {
        assert_eq!(firmware(0x0301), "3.01");
    }
}
