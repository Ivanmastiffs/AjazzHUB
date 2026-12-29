//! The pages of the mouse.

use super::fields::{self, Files, Level, computers};
use super::model::{Action, Button, Config, Program, SCROLL, Setup};
use super::photo::Side;
use super::worker::Link;
use super::{Ask, MxVertical, Page, panel};
use crate::configurator::layout::{self, Part};
use crate::configurator::photo_view;
use crate::theme::palette;
use crate::ui_kit::{self as kit, Icon};
use device::Model;
use eframe::egui::{
    self, Align2, Color32, FontId, Id, Rect, Sense, Shape, Stroke, StrokeKind, Vec2, pos2, vec2,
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

impl MxVertical {
    pub fn page_ui(&mut self, ui: &mut egui::Ui, page: Page) {
        self.seen = Some(Instant::now());
        let title = match page {
            Page::Configurator => tr("Configuratore", "Configurator"),
            Page::Pointer => tr("Puntatore", "Pointer"),
            Page::Profiles => tr("Profili", "Profiles"),
            Page::Settings => tr("Impostazioni", "Settings"),
        };
        let device = (
            Model::MxVertical.name(),
            self.present() && !self.is_asleep(),
        );
        kit::page_header_with(ui, title, Some(device), |ui| {
            if let Some(label) = self.battery_label() {
                kit::tag(ui, &label);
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
            Link::Ours | Link::Absent => match self.tools.said.clone() {
                Some(words) => {
                    kit::card(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(words);
                            if ui.button("OK").clicked() {
                                self.tools.said = None;
                            }
                        });
                    });
                    ui.add_space(8.0);
                    return;
                }
                None => return,
            },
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
        layout::split(ui, "mx-vertical", 0.9, 1.0, |ui, part| match part {
            Part::Photo => self.photo(ui),
            Part::Panel => self.buttons_panel(ui),
        });
    }

    fn select(&mut self, button: Button) {
        self.selected = Some(button);
        self.side = Side::of(button);
    }

    fn photo(&mut self, ui: &mut egui::Ui) {
        let Some(area) = layout::photo_area(ui) else {
            return;
        };
        let side = self.side;
        let rect = side.fit(area);
        if side == Side::Above {
            photo_view::remember_page_photo(ui.ctx(), rect);
        }
        if !photo_view::photo_hidden(ui.ctx()) {
            self.picture_and_labels(ui, side, rect);
        }
        let below = Rect::from_min_max(pos2(area.left(), area.top()), area.max);
        layout::switch_under(
            ui,
            "mx-side",
            below,
            &mut self.side,
            &[Side::Above, Side::Thumb].map(|s| (s, s.label())),
            &[],
            tr(
                "Clicca un tasto per cambiare cosa fa",
                "Click a button to change what it does",
            ),
        );
    }

    fn picture_and_labels(&mut self, ui: &mut egui::Ui, side: Side, rect: Rect) {
        let p = palette(ui);
        if let Some(cut) = side.picture(ui.ctx()) {
            let whole = Rect::from_min_max(egui::Pos2::ZERO, pos2(1.0, 1.0));
            ui.painter()
                .image(cut.texture.id(), rect, whole, Color32::WHITE);
        }
        let hand = ui.interact(rect, Id::unique("mx-photo"), Sense::click());
        let over = hand.hover_pos();
        for spot in side.spots() {
            let hit = over.is_some_and(|at| spot.hit(side, rect, at));
            // The label is a button too.
            let summary = self.setup().action(spot.button).summary();
            let is_usual = self.setup().action(spot.button).is_usual();
            let summary = if is_usual {
                spot.button.usual().to_owned()
            } else {
                summary
            };
            let title = ui.painter().layout_no_wrap(
                spot.button.label().to_owned(),
                crate::theme::semibold(13.0),
                p.text,
            );
            let mut job = egui::text::LayoutJob::simple_singleline(
                summary,
                FontId::proportional(12.0),
                if is_usual { p.text_muted } else { p.accent },
            );
            job.wrap = egui::text::TextWrapping::truncate_at_width(150.0);
            let detail = ui.painter().layout_job(job);
            let size = vec2(title.size().x.max(detail.size().x) + 22.0, 46.0);
            let (at, is_left) = spot.label;
            let at = side.point(rect, at);
            let min = pos2(
                if is_left { at.x } else { at.x - size.x },
                at.y - size.y / 2.0,
            );
            let label = Rect::from_min_size(min, size);
            let id = Id::unique(("mx-label", spot.button));
            let response = ui
                .interact(label, id, Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, true, spot.button.label())
            });
            let hot = hit || response.hovered();
            let on = self.selected == Some(spot.button);
            let line = if on || hot { p.accent } else { p.border };
            let painter = ui.painter();
            let outline = spot.outline(side, rect);
            if on || hot {
                let soft = p.accent.gamma_multiply(if on { 0.32 } else { 0.18 });
                painter.add(Shape::convex_polygon(
                    outline,
                    soft,
                    Stroke::new(1.5, p.accent),
                ));
            }
            painter.line_segment([at, spot.middle(side, rect)], Stroke::new(1.0, line));
            painter.circle_filled(spot.middle(side, rect), 3.0, line);
            let fill = if on { p.accent_soft } else { p.surface };
            painter.rect(label, 9.0, fill, Stroke::new(1.0, line), StrokeKind::Inside);
            painter.galley(label.min + vec2(11.0, 5.0), title, p.text);
            painter.galley(label.min + vec2(11.0, 24.0), detail, p.text);
            if hit {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if response.clicked() || (hit && hand.clicked()) {
                self.select(spot.button);
            }
        }
    }

    fn buttons_panel(&mut self, ui: &mut egui::Ui) {
        self.program_row(ui);
        let Some(button) = self.selected else {
            kit::section(ui, tr("Tasti", "Buttons"), |ui| {
                for button in Button::ALL {
                    let action = self.setup().action(button);
                    let summary = if action.is_usual() {
                        button.usual().to_owned()
                    } else {
                        action.summary()
                    };
                    if kit::list_row(ui, button.label(), &summary, None, false).clicked() {
                        self.select(button);
                    }
                }
            });
            kit::section(ui, "", |ui| {
                kit::note(
                    ui,
                    tr(
                        "I tasti cambiati funzionano finché Cygnus è aperta, anche ridotta a icona. Nelle finestre aperte come amministratore Windows non li lascia passare.",
                        "Changed buttons work while Cygnus is open, minimised too. Windows does not let them through to windows opened as administrator.",
                    ),
                );
            });
            return;
        };
        let hosts = self.status.hosts.clone();
        let id = Id::unique(("mx-action", self.program, button));
        kit::section(ui, button.label(), |ui| {
            let setup = match self.program {
                Some(i) => &mut self.config.programs[i].setup,
                None => &mut self.config.all,
            };
            let action = setup.action_mut(button);
            fields::action(ui, &mut self.tools, &hosts, id, action, Level::Button);
            if action.is_usual() {
                kit::note(ui, button.usual());
            }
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
        if let Some(back) =
            kit::auto_bar(ui, None, Some((tr("Tutti i tasti", "All buttons"), true)))
            && back.clicked()
        {
            self.selected = None;
        }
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
        ui.set_max_width(820.0);
        let values = self.status.values.clone().unwrap_or(VALUES);
        let (min, max) = values.limits();
        let own = self.status.dpi.unwrap_or(1000);
        kit::panel(ui, |ui| {
            self.program_row(ui);
            kit::section(ui, tr("Velocità", "Speed"), |ui| {
                let slider = |ui: &mut egui::Ui, value: &mut u16| {
                    ui.spacing_mut().slider_width = 240.0;
                    let slider = egui::Slider::new(value, min..=max).suffix(" DPI");
                    let changed = kit::slider(ui, slider).changed();
                    if changed {
                        *value = values.nearest(*value);
                    }
                    changed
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
            kit::section(ui, tr("Rotella", "Wheel"), |ui| {
                let setup = self.setup_mut();
                kit::setting_row(
                    ui,
                    tr("Velocità di scorrimento", "Scrolling speed"),
                    tr(
                        "Quanto scorre a ogni scatto.",
                        "How far each notch scrolls.",
                    ),
                    |ui| {
                        ui.spacing_mut().slider_width = 240.0;
                        let slider = egui::Slider::new(&mut setup.scroll, SCROLL).step_by(5.0);
                        kit::slider(ui, slider.suffix("%"));
                    },
                );
                kit::setting_row(
                    ui,
                    tr("Scorrimento fluido", "Smooth scrolling"),
                    tr(
                        "La pagina scivola invece di andare a scatti.",
                        "The page glides instead of jumping.",
                    ),
                    |ui| {
                        kit::toggle(ui, &mut setup.smooth);
                    },
                );
                kit::setting_row(
                    ui,
                    tr("Direzione invertita", "Inverted direction"),
                    tr(
                        "La pagina segue la rotella, come sui telefoni.",
                        "The page follows the wheel, as on phones.",
                    ),
                    |ui| {
                        kit::toggle(ui, &mut setup.inverted);
                    },
                );
                if setup.takes_wheel() {
                    kit::note(
                        ui,
                        tr(
                            "Con queste modifiche la rotella passa da Cygnus: nelle finestre aperte come amministratore non scorre.",
                            "With these changes the wheel goes through Cygnus: it does not scroll windows opened as administrator.",
                        ),
                    );
                }
            });
        });
    }

    fn profiles_page(&mut self, ui: &mut egui::Ui) {
        ui.set_max_width(820.0);
        kit::panel(ui, |ui| {
            kit::section(
                ui,
                tr(
                    "App con impostazioni proprie",
                    "Apps with their own settings",
                ),
                |ui| {
                    kit::note(
                        ui,
                        tr(
                            "Quando una di queste app è in primo piano, tasti, velocità e rotella cambiano da soli. Scegli l'app da modificare, poi vai in Configuratore o Puntatore.",
                            "While one of these apps is in front, buttons, speed and wheel change by themselves. Choose the app to edit, then go to Configurator or Pointer.",
                        ),
                    );
                    ui.add_space(6.0);
                    let in_use = tr("In modifica", "Editing");
                    let tag = |on: bool| on.then_some(in_use);
                    let on = self.program.is_none();
                    let words = tr(
                        "Dove non c'è un'app qui sotto",
                        "Wherever no app below applies",
                    );
                    if kit::list_row(ui, tr("Tutte le app", "All apps"), words, tag(on), on)
                        .clicked()
                    {
                        self.program = None;
                    }
                    let programs = self.config.programs.iter().map(|p| (&p.name, &p.exe));
                    for (i, (name, exe)) in programs.enumerate() {
                        let on = self.program == Some(i);
                        if kit::list_row(ui, name, exe, tag(on), on).clicked() {
                            self.program = Some(i);
                        }
                    }
                },
            );
            kit::section(ui, "", |ui| {
                ui.horizontal(|ui| {
                    ui.label(tr("Aggiungi un'app", "Add an app"));
                    if let Some(new) = self.tools.app(ui, "mx-add-program", "") {
                        self.add_program(new.name, new.exe);
                    }
                    if let Some(i) = self.program
                        && ui.button(tr("Togli questa", "Remove this one")).clicked()
                    {
                        self.ask = Some(Ask::Remove(i));
                    }
                });
            });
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
        ui.set_max_width(820.0);
        let file = Id::unique("mx-file");
        kit::panel(ui, |ui| {
            kit::section(ui, "", |ui| {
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
            kit::section(ui, tr("Impostazioni salvate", "Saved settings"), |ui| {
                ui.horizontal(|ui| {
                    if ui.button(tr("Esporta…", "Export…")).clicked() {
                        self.tools.choose(file.with("save"), Files::Save);
                    }
                    if ui.button(tr("Importa…", "Import…")).clicked() {
                        self.tools.choose(file.with("open"), Files::Open);
                    }
                    if ui.button(tr("Ripristina", "Reset")).clicked() {
                        self.ask = Some(Ask::Reset);
                    }
                });
            });
            kit::section(ui, tr("Informazioni", "About"), |ui| {
                let unknown = || "—".to_owned();
                let link = self.connection().map_or_else(unknown, |c| c.to_string());
                kit::row(ui, tr("Collegamento", "Connection"), link);
                let firmware = self.status.firmware.clone();
                kit::row(ui, "Firmware", firmware.unwrap_or_else(unknown));
            });
        });
        if let Some(to) = self.tools.chosen(file.with("save"))
            && let Err(e) = self.config.save(&to)
        {
            self.tools.said = Some(tr!("File non salvato: {e}", "File not saved: {e}"));
        }
        if let Some(from) = self.tools.chosen(file.with("open")) {
            let read = std::fs::read_to_string(from).map_err(|e| e.to_string());
            let read = read.and_then(|t| Config::from_text(&t).map_err(|e| e.to_string()));
            match read {
                Ok(config) => {
                    self.config = config;
                    self.program = None;
                    if let Some(e) = self.give() {
                        self.tools.said = Some(e);
                    }
                }
                Err(e) => {
                    self.tools.said = Some(tr!("File non letto: {e}", "File not read: {e}"));
                }
            }
        }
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
        };
        let Some(yes) = kit::confirm_dialog(ui, "mx-vertical", title, &message, action) else {
            return;
        };
        self.ask = None;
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
