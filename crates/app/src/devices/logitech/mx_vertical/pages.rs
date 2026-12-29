//! The pages of the mouse.

use super::fields::{self, Level, computers};
use super::model::{Action, Button, Config, Program, SCROLL, Setup, Speed};
use super::worker::Link;
use super::{Ask, MxVertical, Page, panel, photo};
use crate::battery;
use crate::configurator::callout::{Callout, Says};
use crate::configurator::layout::{self, Part};
use crate::configurator::photo_view::{self, PhotoView};
use crate::configurator::{PREVIEW_HEIGHT, profile::Element};
use crate::share::{self as files, Picked};
use crate::theme::palette;
use crate::ui_kit::{self as kit, Icon};
use device::Model;
use eframe::egui::{
    self, Align2, FontId, Id, Rect, RichText, Sense, Stroke, StrokeKind, Vec2, pos2, vec2,
};
use i18n::tr;
use protocol::hidpp::DpiValues;
use std::time::Instant;

/// Those of the MX Vertical, for when it has not told its own yet.
const VALUES: DpiValues = DpiValues::Range {
    min: 400,
    max: 4000,
    step: 50,
};

/// Space between the two views of the mouse.
const VIEW_GAP: f32 = 28.0;

/// Programs that fit in the switch under the pictures.
const IN_SWITCH: usize = 3;

/// The device in the files exported.
const FILE: &str = "MX Vertical";

fn dpi_slider(ui: &mut egui::Ui, value: &mut u16, values: &DpiValues) -> bool {
    let (min, max) = values.limits();
    let slider = egui::Slider::new(value, min..=max).suffix(" DPI");
    let changed = kit::slider(ui, slider).changed();
    if changed {
        *value = values.nearest(*value);
    }
    changed
}

/// A name with its slider under it, as wide as the panel beside the pictures.
fn slider_under(ui: &mut egui::Ui, name: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.label(name);
    ui.horizontal(|ui| {
        // The rest is for the value.
        ui.spacing_mut().slider_width = (ui.available_width() - 100.0).max(80.0);
        add(ui);
    });
    ui.add_space(6.0);
}

impl MxVertical {
    pub fn page_ui(&mut self, ui: &mut egui::Ui, page: Page) {
        self.seen = Some(Instant::now());
        let title = match page {
            Page::Configurator => tr("Configuratore", "Configurator"),
            Page::Pointer => tr("Puntatore", "Pointer"),
            Page::Profiles => tr("Profili", "Profiles"),
            Page::Settings => tr("Impostazioni", "Settings"),
        };
        let there = self.present() && !self.is_asleep();
        // Only this page names the device, as for the other mice.
        let device = (page == Page::Configurator).then_some((Model::MxVertical.name(), there));
        kit::page_header_with(ui, title, device, |ui| {
            let state = battery::State::new(self.charging(), self.battery());
            if let Some((state, label)) = state.zip(self.battery_label())
                && page == Page::Configurator
            {
                battery::tag(ui, state, label, self.charging());
            }
        });
        self.banner(ui);
        // One taken away meanwhile.
        self.program = self.program.filter(|i| *i < self.config.programs.len());
        match page {
            Page::Configurator => self.buttons_page(ui),
            Page::Pointer => kit::page_scroll(ui, |ui| self.pointer_page(ui)),
            Page::Profiles => kit::page_scroll(ui, |ui| self.profiles_page(ui)),
            Page::Settings => kit::page_scroll(ui, |ui| self.settings_page(ui)),
        }
        self.confirm(ui);
        if kit::auto_apply(ui, self.config != self.given, true)
            && let Some(e) = self.give()
        {
            self.tools.said = Some(e);
        }
    }

    /// Why the mouse is not doing what the pages say.
    fn banner(&mut self, ui: &mut egui::Ui) {
        let words = match self.status.link {
            Link::Theirs => tr(
                "Il programma Logitech è aperto e comanda lui il mouse. Qui puoi già preparare tutto.",
                "Logitech's program is open and drives the mouse. You can already prepare everything here.",
            ),
            Link::Off => tr(
                "Il mouse non è comandato da questa app.",
                "The mouse is not driven by this app.",
            ),
            Link::Asleep => tr(
                "Il mouse è spento o a riposo: le modifiche arrivano quando si risveglia.",
                "The mouse is off or asleep: changes reach it when it wakes up.",
            ),
            Link::Ours | Link::Absent => return,
        };
        kit::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(words);
                match self.status.link {
                    Link::Theirs => {
                        let text = if self.tools.closing {
                            tr("Chiusura…", "Closing…")
                        } else {
                            tr("Chiudilo e usa questa app", "Quit it and use this app")
                        };
                        let button = kit::primary_button(ui, text);
                        if ui.add_enabled(!self.tools.closing, button).clicked() {
                            self.tools.close_theirs();
                        }
                    }
                    Link::Off => {
                        let button = kit::primary_button(ui, tr("Usa questa app", "Use this app"));
                        if ui.add(button).clicked() {
                            self.config.enabled = true;
                        }
                    }
                    _ => {}
                }
            });
        });
        ui.add_space(8.0);
    }

    fn setup(&self) -> &Setup {
        match self.program {
            Some(i) => &self.config.programs[i].setup,
            None => &self.config.all,
        }
    }

    fn setup_mut(&mut self) -> &mut Setup {
        match self.program {
            Some(i) => &mut self.config.programs[i].setup,
            None => &mut self.config.all,
        }
    }

    /// Which programs the page is about, once there is a choice.
    fn program_row(&mut self, ui: &mut egui::Ui) {
        if self.config.programs.is_empty() {
            return;
        }
        let names: Vec<String> = self
            .config
            .programs
            .iter()
            .map(|p| p.name.clone())
            .collect();
        let mut options = vec![(None, tr("Tutte le app", "All apps"))];
        options.extend(names.iter().enumerate().map(|(i, n)| (Some(i), n.as_str())));
        kit::section(ui, "", |ui| {
            kit::with_label(ui, tr("Vale per", "Applies to"), |ui| {
                kit::dropdown(ui, "mx-program", &mut self.program, &options);
            });
        });
    }

    fn buttons_page(&mut self, ui: &mut egui::Ui) {
        let [above, side] = photo::views();
        let aspect = above.photo.crop_aspect() + side.photo.crop_aspect() + 0.05;
        layout::split(ui, "mx-vertical", aspect, 1.0, |ui, part| match part {
            Part::Photo => self.photo(ui),
            Part::Panel => self.buttons_panel(ui),
        });
    }

    fn photo(&mut self, ui: &mut egui::Ui) {
        let Some(area) = layout::photo_area(ui) else {
            return;
        };
        // From above on the left, from the thumb's side on the right, as
        // tall as each other: as the other mice.
        let [above, side] = photo::views();
        let (a, s) = (above.photo.crop_aspect(), side.photo.crop_aspect());
        let h = area.height().min((area.width() - VIEW_GAP) / (a + s));
        let whole = Rect::from_center_size(area.center(), vec2(h * (a + s) + VIEW_GAP, h));
        let left = Rect::from_min_size(whole.min, vec2(h * a, h));
        let right = Rect::from_min_max(pos2(left.right() + VIEW_GAP, whole.top()), whole.max);
        let selected = self.selected.map(Button::id);
        // The first view flies in from the home; the other comes out from
        // behind it once it has landed.
        let hidden = photo_view::photo_hidden(ui.ctx());
        let reveal = ui.ctx().animate_bool_with_time(
            Id::unique("mx-side-reveal"),
            !hidden,
            crate::theme::anim(0.32),
        );
        let gone = (1.0 - reveal).max(layout::panel_out(ui.ctx()));
        let shift = vec2(-24.0 * gone, 0.0);
        let setup = self.setup();
        let says = |e: &Element| {
            let button = Button::ALL.into_iter().find(|b| b.id() == e.id)?;
            let action = setup.action(button);
            Some(Says {
                does: action.summary(),
                changed: !action.is_usual(),
            })
        };
        let show = |ui: &mut egui::Ui, id: &str, profile, rect, opacity: f32, flies: bool| {
            let mut view = PhotoView::new(id);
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
        let place = right.translate(shift);
        let beside = show(ui, "mx-side", side, place, reveal, false);
        let seen = if hidden { 0.0 } else { 1.0 };
        let first = show(ui, "mx-above", above, left, seen, true);
        if let Some(e) = first.clicked.or(beside.clicked) {
            self.selected = Button::ALL.into_iter().find(|b| b.id() == e.id);
        } else if first.response.clicked() || beside.response.clicked() {
            self.selected = None;
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) && !ui.ctx().egui_wants_keyboard_input() {
            self.selected = None;
        }
        self.program_switch(ui, whole);
    }

    /// Which programs the buttons are for, where the other mice have their
    /// profiles: only once one has its own settings. Too many to fit are
    /// chosen in the panel.
    fn program_switch(&mut self, ui: &mut egui::Ui, under: Rect) {
        if !(1..=IN_SWITCH).contains(&self.config.programs.len()) {
            return;
        }
        let names: Vec<String> = self
            .config
            .programs
            .iter()
            .map(|p| kit::shorten(&p.name, 16))
            .collect();
        let mut options = vec![(None, tr("Tutte le app", "All apps"))];
        options.extend(names.iter().enumerate().map(|(i, n)| (Some(i), n.as_str())));
        let caption = tr("App a cui valgono i pulsanti", "Apps the buttons are for");
        layout::switch_under(
            ui,
            "mx-program-switch",
            under,
            &mut self.program,
            &options,
            &[],
            caption,
        );
    }

    fn program_name(&self) -> &str {
        match self.program {
            Some(i) => &self.config.programs[i].name,
            None => tr("Tutte le app", "All apps"),
        }
    }

    fn dpi_words(&self) -> String {
        let dpi = self.setup().dpi.or(self.status.dpi);
        dpi.map_or_else(|| "—".to_owned(), |v| v.to_string())
    }

    fn overview(&mut self, ui: &mut egui::Ui) {
        kit::header(ui, Model::MxVertical.name(), &[]);
        if self.config.programs.len() > IN_SWITCH {
            self.program_row(ui);
        }
        kit::section(ui, tr("Periferica", "Device"), |ui| {
            if !self.config.programs.is_empty() {
                let name = self.program_name();
                kit::row(ui, tr("Impostazioni per", "Settings for"), name);
            }
            let changed = self.setup().changed().to_string();
            kit::row(ui, tr("Pulsanti modificati", "Changed buttons"), changed);
            kit::row(ui, "DPI", self.dpi_words());
            if let Some(battery) = self.battery_label() {
                kit::row(ui, tr("Batteria", "Battery"), battery);
            }
        });
        kit::section(ui, "", |ui| {
            kit::note(
                ui,
                tr(
                    "I pulsanti modificati funzionano finché Cygnus è aperto, anche ridotto a icona. Nelle finestre aperte come amministratore Windows non li lascia passare.",
                    "Changed buttons work while Cygnus is open, minimised too. Windows does not let them through to windows opened as administrator.",
                ),
            );
        });
    }

    fn buttons_panel(&mut self, ui: &mut egui::Ui) {
        let place = self.selected.and_then(|b| Some((b, photo::element(b)?)));
        let Some((button, (profile, element))) = place else {
            self.overview(ui);
            return;
        };
        let tags: &[&str] = match self.config.programs.is_empty() {
            true => &[],
            false => &[self.program_name()],
        };
        kit::element_header(ui, element, tags);
        photo_view::zoom(ui, profile, element, PREVIEW_HEIGHT, |_, _, _| {});
        ui.add_space(12.0);
        kit::section(ui, tr("Funzione attuale", "Current function"), |ui| {
            ui.label(
                RichText::new(self.setup().summary(button))
                    .font(crate::theme::semibold(16.0))
                    .color(palette(ui).text),
            );
        });
        let hosts = self.status.hosts.clone();
        let id = Id::unique(("mx-action", self.program, button));
        kit::section(ui, tr("Modifica", "Edit"), |ui| {
            let setup = match self.program {
                Some(i) => &mut self.config.programs[i].setup,
                None => &mut self.config.all,
            };
            let action = setup.action_mut(button);
            fields::action(ui, &mut self.tools, &hosts, id, action, Level::Button);
        });
        let uses_panel = match self.setup().action(button) {
            Action::Panel => true,
            Action::Gestures(g) => {
                let all = [&g.click, &g.up, &g.down, &g.left, &g.right];
                all.contains(&&Action::Panel)
            }
            _ => false,
        };
        if uses_panel {
            self.quick_actions(ui);
        }
        if self.setup().action(button) == &Action::Speed(Speed::Swap) {
            let values = self.status.values.clone().unwrap_or(VALUES);
            kit::section(ui, "DPI", |ui| {
                slider_under(ui, tr("Seconda velocità", "Second speed"), |ui| {
                    dpi_slider(ui, &mut self.setup_mut().other_dpi, &values);
                });
            });
        }
        let wheel = button == Button::Middle;
        if wheel {
            self.wheel(ui);
        }
        ui.add_space(4.0);
        let setup = self.setup();
        let changed = !setup.action(button).is_usual() || (wheel && setup.takes_wheel());
        let reset = kit::auto_bar(ui, None, Some((tr("Ripristina", "Reset"), changed)));
        if reset.is_some_and(|r| r.clicked()) {
            let setup = self.setup_mut();
            *setup.action_mut(button) = Action::Usual;
            if wheel {
                setup.usual_wheel();
            }
        }
    }

    /// How the wheel scrolls, with what its click does.
    fn wheel(&mut self, ui: &mut egui::Ui) {
        let setup = self.setup_mut();
        kit::section(ui, tr("Scorrimento", "Scrolling"), |ui| {
            slider_under(ui, tr("Velocità", "Speed"), |ui| {
                let slider = egui::Slider::new(&mut setup.scroll, SCROLL).step_by(5.0);
                kit::slider(ui, slider.suffix("%"));
            });
            kit::setting_row(ui, tr("Scorrimento fluido", "Smooth scrolling"), "", |ui| {
                kit::toggle(ui, &mut setup.smooth);
            });
            let title = tr("Direzione invertita", "Inverted direction");
            kit::setting_row(ui, title, "", |ui| {
                kit::toggle(ui, &mut setup.inverted);
            });
            if setup.takes_wheel() {
                kit::note(
                    ui,
                    tr(
                        "Così la rotella passa da Cygnus: nelle finestre aperte come amministratore non scorre.",
                        "This way the wheel goes through Cygnus: it does not scroll windows opened as administrator.",
                    ),
                );
            }
        });
    }

    fn quick_actions(&mut self, ui: &mut egui::Ui) {
        const GAP: f32 = 6.0;
        let title = tr("Azioni rapide", "Quick actions");
        kit::section(ui, title, |ui| {
            kit::note(
                ui,
                tr(
                    "Compaiono accanto al puntatore. Sono le stesse per tutti i tasti.",
                    "They show at the pointer. They are the same for every button.",
                ),
            );
            ui.add_space(6.0);
            let p = palette(ui);
            let cell = vec2((ui.available_width() - 2.0 * GAP) / 3.0, 48.0);
            let whole = vec2(ui.available_width(), cell.y * 3.0 + GAP * 2.0);
            let (area, _) = ui.allocate_exact_size(whole, Sense::hover());
            for i in 0..9 {
                let Some(place) = panel::place(i) else {
                    continue;
                };
                let step = vec2((i % 3) as f32, (i / 3) as f32) * (cell + Vec2::splat(GAP));
                let rect = Rect::from_min_size(area.min + step, cell);
                let id = ui.scope_id().with(("mx-quick", place));
                let response = ui
                    .interact(rect, id, Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                let on = self.place == place;
                let fill = if on { p.accent_soft } else { p.raised };
                let line = if on || response.hovered() {
                    p.accent
                } else {
                    p.border
                };
                ui.painter()
                    .rect(rect, 8.0, fill, Stroke::new(1.0, line), StrokeKind::Inside);
                let mut job = egui::text::LayoutJob::simple(
                    self.config.panel[place].summary(),
                    FontId::proportional(11.5),
                    p.text,
                    cell.x - 10.0,
                );
                job.halign = egui::Align::Center;
                job.wrap.max_rows = 2;
                let galley = ui.painter().layout_job(job);
                let top = Align2::CENTER_CENTER
                    .anchor_size(rect.center(), galley.size())
                    .top();
                ui.painter()
                    .galley(pos2(rect.center().x, top), galley, p.text);
                if response.clicked() {
                    self.place = place;
                }
            }
            ui.add_space(8.0);
            let id = Id::unique(("mx-quick-action", self.place));
            let action = &mut self.config.panel[self.place];
            fields::action(ui, &mut self.tools, &[], id, action, Level::Simple);
        });
    }

    fn pointer_page(&mut self, ui: &mut egui::Ui) {
        ui.set_max_width(760.0);
        let values = self.status.values.clone().unwrap_or(VALUES);
        let own = self.status.dpi.unwrap_or(1000);
        kit::panel(ui, |ui| {
            self.program_row(ui);
            kit::section(ui, "DPI", |ui| {
                let slider = |ui: &mut egui::Ui, value: &mut u16| {
                    ui.spacing_mut().slider_width = 240.0;
                    dpi_slider(ui, value, &values)
                };
                kit::setting_row(
                    ui,
                    tr("Velocità del puntatore", "Pointer speed"),
                    tr(
                        "Più è alta, più il puntatore va lontano con lo stesso movimento.",
                        "The higher it is, the further the pointer goes with the same movement.",
                    ),
                    |ui| {
                        let chosen = self.setup().dpi;
                        let words = tr("Lascia quella del mouse", "Leave the mouse's own");
                        if chosen.is_some()
                            && kit::icon_button(ui, Icon::Undo, words, true, false).clicked()
                        {
                            self.setup_mut().dpi = None;
                        }
                        let mut dpi = chosen.unwrap_or(own);
                        if slider(ui, &mut dpi) {
                            self.setup_mut().dpi = Some(dpi);
                        }
                    },
                );
                kit::setting_row(
                    ui,
                    tr("Seconda velocità", "Second speed"),
                    tr(
                        "Quella a cui passa un tasto con «Velocità del puntatore».",
                        "The one a button set to “Pointer speed” switches to.",
                    ),
                    |ui| {
                        slider(ui, &mut self.setup_mut().other_dpi);
                    },
                );
            });
        });
    }

    /// Laid out like the profiles of the other mice: the list on the left,
    /// what the chosen one holds on the right.
    fn profiles_page(&mut self, ui: &mut egui::Ui) {
        let list_width = 280.0_f32.min(ui.available_width() * 0.4);
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(list_width);
                kit::panel(ui, |ui| self.programs(ui));
            });
            ui.add_space(16.0);
            ui.vertical(|ui| {
                ui.set_max_width(640.0);
                self.program_detail(ui);
            });
        });
        if let Some(file) = files::dropped(ui).first() {
            self.read(file);
        }
    }

    fn programs(&mut self, ui: &mut egui::Ui) {
        kit::section(ui, "App", |ui| {
            let count = |setup: &Setup| match setup.changed() {
                0 => tr("Pulsanti predefiniti", "Default buttons").to_owned(),
                1 => tr("1 pulsante modificato", "1 button changed").to_owned(),
                n => tr!("{n} pulsanti modificati", "{n} buttons changed"),
            };
            let tag = |on: bool| on.then_some(tr("in modifica", "editing"));
            let on = self.program.is_none();
            let words = count(&self.config.all);
            if kit::list_row(ui, tr("Tutte le app", "All apps"), &words, tag(on), on).clicked() {
                self.program = None;
            }
            for (i, one) in self.config.programs.iter().enumerate() {
                let on = self.program == Some(i);
                if kit::list_row(ui, &one.name, &count(&one.setup), tag(on), on).clicked() {
                    self.program = Some(i);
                }
            }
        });
        kit::section(ui, tr("Aggiungi un'app", "Add an app"), |ui| {
            if let Some(new) = self.tools.app(ui, "mx-add-program", "") {
                self.add_program(new.name, new.exe);
            }
        });
        match files::section(ui, &mut self.share, true, Some(FILE)) {
            Some(Picked::Import(file)) => self.read(&file),
            Some(Picked::Export(file)) => {
                if let Err(e) = self.config.save(&file) {
                    self.tools.said = Some(tr!("File non salvato: {e}", "File not saved: {e}"));
                }
            }
            None => {}
        }
    }

    /// Reads settings from a file, to be confirmed.
    fn read(&mut self, file: &std::path::Path) {
        let text = std::fs::read_to_string(file).map_err(|e| e.to_string());
        match text.and_then(|t| Config::from_text(&t).map_err(|e| e.to_string())) {
            Ok(config) => {
                self.import = Some(config);
                self.ask = Some(Ask::Import);
            }
            Err(e) => self.tools.said = Some(tr!("File non letto: {e}", "File not read: {e}")),
        }
    }

    fn program_detail(&mut self, ui: &mut egui::Ui) {
        let p = palette(ui);
        kit::card(ui, |ui| {
            ui.label(
                RichText::new(self.program_name())
                    .font(crate::theme::semibold(16.0))
                    .color(p.text),
            );
            ui.add_space(2.0);
            let words = match self.program {
                None => tr(
                    "Dove non c'è un'app con impostazioni proprie",
                    "Wherever no app has its own settings",
                ),
                Some(_) => tr(
                    "Attivo da solo quando l'app è in primo piano",
                    "Active by itself while the app is in front",
                ),
            };
            ui.label(RichText::new(words).small().color(p.text_secondary));
            kit::divider(ui);
            kit::section_title(ui, tr("Contenuto", "Contents"));
            kit::row(ui, "DPI", self.dpi_words());
            let setup = self.setup();
            let scroll = format!("{}%", setup.scroll);
            kit::row(ui, tr("Velocità di scorrimento", "Scrolling speed"), scroll);
            for button in Button::ALL {
                if let Some((_, element)) = photo::element(button) {
                    kit::row(ui, element.label(), setup.summary(button));
                }
            }
            if let Some(i) = self.program {
                kit::divider(ui);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let button = ui
                        .button(tr("Togli questa app", "Remove this app"))
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    if button.clicked() {
                        self.ask = Some(Ask::Remove(i));
                    }
                });
            }
        });
    }

    /// With the setup of all the others, to start from.
    fn add_program(&mut self, name: String, exe: String) {
        if exe.is_empty() {
            let words = tr(
                "Windows non dice quale programma apre: scegline un altro.",
                "Windows does not tell which program it opens: choose another.",
            );
            self.tools.said = Some(words.to_owned());
            return;
        }
        let programs = &mut self.config.programs;
        let there = programs
            .iter()
            .position(|p| p.exe.eq_ignore_ascii_case(&exe));
        self.program = there.or_else(|| {
            programs.push(Program {
                name,
                exe,
                setup: self.config.all.clone(),
            });
            Some(programs.len() - 1)
        });
    }

    fn settings_page(&mut self, ui: &mut egui::Ui) {
        ui.set_max_width(760.0);
        kit::panel(ui, |ui| {
            kit::section(ui, tr("Generale", "General"), |ui| {
                kit::setting_row(
                    ui,
                    tr("Usa questa app", "Use this app"),
                    tr(
                        "Se la spegni, il mouse torna com'era e Cygnus non lo tocca più.",
                        "Off, the mouse goes back to how it was and Cygnus leaves it alone.",
                    ),
                    |ui| {
                        kit::toggle(ui, &mut self.config.enabled);
                    },
                );
                kit::setting_row(
                    ui,
                    tr("Avviso di batteria scarica", "Low battery notice"),
                    tr(
                        "Una notifica di Windows quando sta per esaurirsi.",
                        "A Windows notification when it is running low.",
                    ),
                    |ui| {
                        kit::toggle(ui, &mut self.config.battery_notices);
                    },
                );
                kit::setting_row(
                    ui,
                    tr("Scambia i due clic", "Swap the two clicks"),
                    tr(
                        "Il destro diventa il principale. È un'impostazione di Windows e vale per tutti i mouse.",
                        "The right one becomes the main one. It is a Windows setting and applies to every mouse.",
                    ),
                    |ui| {
                        let mut on = is_swapped();
                        if kit::toggle(ui, &mut on).changed() && !swap(on) {
                            let words =
                                tr("Windows non l'ha accettato.", "Windows did not accept it.");
                            self.tools.said = Some(words.to_owned());
                        }
                    },
                );
            });
            kit::section(ui, "Computer", |ui| {
                kit::note(
                    ui,
                    tr(
                        "Il mouse può passare da un computer all'altro. Per tornare qui usa il tasto sotto il mouse.",
                        "The mouse can go from one computer to another. To come back here use the button under the mouse.",
                    ),
                );
                let names = computers(&self.status.hosts);
                for (i, host) in (0u8..).zip(self.status.hosts.clone()) {
                    kit::with_label(ui, &names[usize::from(i)], |ui| {
                        if i == self.status.here {
                            kit::tag(ui, tr("Questo", "This one"));
                        } else {
                            let can = host.paired && !self.is_asleep();
                            let button = egui::Button::new(tr("Passa a questo", "Switch to it"));
                            if ui.add_enabled(can, button).clicked() {
                                self.ask = Some(Ask::GoTo(i));
                            }
                        }
                    });
                }
            });
            kit::section(ui, tr("Periferica", "Device"), |ui| {
                let unknown = || "—".to_owned();
                let link = self.connection().map_or_else(unknown, |c| c.to_string());
                kit::row(ui, tr("Collegamento", "Connection"), link);
                let firmware = self.status.firmware.clone();
                kit::row(ui, "Firmware", firmware.unwrap_or_else(unknown));
                let title = tr("Impostazioni di partenza", "Initial settings");
                kit::setting_row(ui, title, "", |ui| {
                    let button = ui
                        .button(tr("Ripristina", "Reset"))
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    if button.clicked() {
                        self.ask = Some(Ask::Reset);
                    }
                });
            });
        });
    }

    fn confirm(&mut self, ui: &egui::Ui) {
        let Some(ask) = self.ask else { return };
        let (title, message, action) = match ask {
            Ask::GoTo(host) => (
                tr(
                    "Passare all'altro computer?",
                    "Switch to the other computer?",
                ),
                tr!(
                    "Il mouse smette di funzionare qui e va al computer {}. Per tornare usa il tasto sotto il mouse.",
                    "The mouse stops working here and goes to computer {}. To come back use the button under the mouse.",
                    host + 1
                ),
                tr("Passa", "Switch"),
            ),
            Ask::Remove(i) => (
                tr("Togliere l'app?", "Remove the app?"),
                tr!(
                    "Le impostazioni di «{}» saranno eliminate.",
                    "The settings of “{}” will be deleted.",
                    self.config.programs.get(i).map_or("", |p| p.name.as_str())
                ),
                tr("Togli", "Remove"),
            ),
            Ask::Reset => (
                tr("Ripristinare tutto?", "Reset everything?"),
                tr(
                    "Tasti, velocità, rotella e app tornano come all'inizio.",
                    "Buttons, speed, wheel and apps go back to how they were at first.",
                )
                .to_owned(),
                tr("Ripristina", "Reset"),
            ),
            Ask::Import => (
                tr("Importare le impostazioni?", "Import the settings?"),
                tr(
                    "Pulsanti, velocità, rotella e app verranno sostituiti.",
                    "Buttons, speed, wheel and apps will be replaced.",
                )
                .to_owned(),
                tr("Importa", "Import"),
            ),
        };
        let Some(yes) = kit::confirm_dialog(ui, "mx-vertical", title, &message, action) else {
            return;
        };
        self.ask = None;
        let import = self.import.take();
        if !yes {
            return;
        }
        match ask {
            Ask::GoTo(host) => self.worker.shared.lock().go_to = Some(host),
            Ask::Remove(i) if i < self.config.programs.len() => {
                self.config.programs.remove(i);
                self.program = None;
            }
            Ask::Remove(_) => {}
            Ask::Import => {
                if let Some(config) = import {
                    self.config = config;
                    self.program = None;
                    if let Some(e) = self.give() {
                        self.tools.said = Some(e);
                    }
                }
            }
            Ask::Reset => {
                self.config = Config::default();
                self.program = None;
                self.selected = None;
            }
        }
    }
}

/// The main button of the mice is the right one, for Windows.
fn is_swapped() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_SWAPBUTTON};
    // SAFETY: plain call.
    unsafe { GetSystemMetrics(SM_SWAPBUTTON) != 0 }
}

/// Kept by Windows for this user.
fn swap(on: bool) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SPI_SETMOUSEBUTTONSWAP, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SystemParametersInfoW,
    };
    let flags = SPIF_UPDATEINIFILE | SPIF_SENDCHANGE;
    // SAFETY: this setting is given in the number; there is no buffer.
    unsafe {
        SystemParametersInfoW(
            SPI_SETMOUSEBUTTONSWAP,
            on.into(),
            std::ptr::null_mut(),
            flags,
        ) != 0
    }
}
