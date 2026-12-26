//! The page of the plugins: those there are, and how to add more.

use super::engine::{Engine, State};
use super::host::{self, Status};
use super::links::{self, Link};
use super::package::{self, Code, Plugin, Unpacked};
use super::page::{Arrival, Desk, Files, Sign, Want};
use super::pc;
use super::prefs::columns;
use super::takeover;
use crate::theme::{self, palette};
use crate::ui_kit::{self as kit, Icon};
use eframe::egui::{self, RichText, Sense, Vec2, vec2};
use hub_i18n::tr;
use serde_json::json;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const STORE: &str = "https://marketplace.elgato.com/stream-deck/plugins";

#[derive(Default)]
pub struct Shelf {
    /// Looked at, waiting for the user's word.
    pub new: Option<Unpacked>,
    /// To remove once confirmed: its id and its name.
    remove: Option<(String, String)>,
    pub busy: bool,
    /// Those of Elgato's program; none until they are read.
    pub theirs: Option<Vec<Plugin>>,
    pub asked: bool,
    /// The store's links come here; none until it is read.
    taken: Option<bool>,
    /// One is coming from the store: true gives it up.
    pub awaited: Option<Arc<AtomicBool>>,
    /// The page has something to show.
    pub calls: bool,
    /// Words for plugins that may still be starting.
    mail: Vec<(Link, Instant)>,
    pub store: super::store::Store,
}

fn status_words(status: &Status) -> &str {
    match status {
        Status::Off => tr("Spento", "Off"),
        Status::Waiting => tr(
            "Fermo: Stream Deck non in uso",
            "Idle: Stream Deck not in use",
        ),
        Status::Starting => tr("In avvio…", "Starting…"),
        Status::Running => tr("In funzione", "Running"),
        Status::OnlyPictures => tr("Solo icone", "Icons only"),
        Status::Failed(_) => tr("Non funziona", "Not working"),
    }
}

impl Desk {
    /// A link or a file handed over by Windows.
    pub fn receive(&mut self, link: Link, engine: &Engine) {
        self.said = None;
        match link {
            Link::File(file) => self.unpack(file, engine),
            Link::Install(link) => self.fetch(link, engine),
            Link::Message { ref plugin, .. }
                if (engine.shared.host.folder)
                    .join(format!("{plugin}.sdPlugin"))
                    .is_dir() =>
            {
                self.shelf.mail.push((link, Instant::now()));
            }
            Link::Message { whole, .. } | Link::Other(whole) => links::pass_on(&whole),
        }
    }

    /// Gives plugins the words that came for them. One that is not running
    /// here may be with Elgato's program.
    pub fn deliver(&mut self, engine: &Engine) {
        self.shelf.mail.retain(|(link, since)| {
            let Link::Message {
                plugin,
                rest,
                whole,
            } = link
            else {
                return false;
            };
            let news = json!({"event": "didReceiveDeepLink", "payload": {"url": rest}});
            if engine.shared.host.send(plugin, &news) {
                return false;
            }
            let wait = since.elapsed() < Duration::from_secs(15);
            if !wait {
                links::pass_on(whole);
            }
            wait
        });
        if !self.shelf.mail.is_empty() {
            self.ctx.request_repaint_after(Duration::from_millis(300));
        }
    }

    /// Has a plugin of the store come here.
    fn fetch(&mut self, link: String, engine: &Engine) {
        let stop = Arc::new(AtomicBool::new(false));
        if let Some(older) = self.shelf.awaited.replace(stop.clone()) {
            older.store(true, Ordering::Relaxed);
        }
        let shared = engine.shared.clone();
        self.work(move || {
            let new = links::fetch(&link, &shared.host.folder, &stop);
            new.transpose().map(Arrival::Fetched)
        });
    }

    /// Copies or unpacks a plugin, to be looked at.
    pub fn unpack(&mut self, from: PathBuf, engine: &Engine) {
        if std::mem::replace(&mut self.shelf.busy, true) {
            return;
        }
        let shared = engine.shared.clone();
        self.work(move || {
            let new = package::unpack(&from, &shared.host.folder);
            Some(Arrival::Unpacked(new.map(Box::new)))
        });
    }

    fn install(&mut self, new: Unpacked, engine: &Engine) {
        self.shelf.busy = true;
        let shared = engine.shared.clone();
        self.work(move || {
            pc::start_thread();
            let id = new.plugin.id.clone();
            shared.host.hold(&id);
            let done = package::install(&new, &shared.host.folder);
            host::load(&shared);
            shared.host.let_go(&id);
            Some(Arrival::Shelved(done))
        });
    }

    fn remove(&mut self, id: String, engine: &Engine) {
        self.shelf.busy = true;
        let shared = engine.shared.clone();
        self.work(move || {
            pc::start_thread();
            shared.host.hold(&id);
            let folder = shared.host.folder.join(format!("{id}.sdPlugin"));
            let done = std::fs::remove_dir_all(folder).map_err(|e| e.to_string());
            host::load(&shared);
            shared.host.let_go(&id);
            Some(Arrival::Shelved(done))
        });
    }

    pub fn plugins_page(&mut self, ui: &mut egui::Ui, state: &mut State, engine: &Engine) {
        self.header(ui, state, tr("Plugin", "Plugins"));
        if !std::mem::replace(&mut self.shelf.asked, true) {
            self.work(|| {
                let folder = package::elgato_folder()?;
                Some(Arrival::Theirs(package::read_all(&folder).0))
            });
        }
        if let Some((words, _)) = self.said.clone() {
            kit::card(ui, |ui| ui.label(words));
            ui.add_space(8.0);
        }
        columns(ui, |ui, left| {
            if left {
                kit::section(ui, tr("Installati", "Installed"), |ui| {
                    self.shelf_list(ui, state, engine)
                });
                ui.add_space(14.0);
                self.shelf_add(ui, state, engine);
            } else {
                self.store(ui, state, engine);
            }
        });
        self.shelf_questions(ui, state, engine);
        // Plugins start and stop on their own.
        ui.ctx().request_repaint_after(Duration::from_millis(500));
    }

    fn shelf_list(&mut self, ui: &mut egui::Ui, state: &mut State, engine: &Engine) {
        let p = palette(ui);
        if state.plugins.is_empty() && state.unusable.is_empty() {
            kit::note(
                ui,
                tr(
                    "Ancora nessuno. Le azioni dei plugin installati appaiono nella pagina Tasti, in fondo all'elenco.",
                    "None yet. The actions of installed plugins appear in the Keys page, at the end of the list.",
                ),
            );
        }
        let wanted = state.runs_plugins();
        for plugin in state.plugins.clone() {
            let off = state.config.plugins_off.contains(&plugin.id);
            let status = engine.shared.host.status(&plugin, off, wanted);
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::hover());
                let icon = Sign::File(plugin.icon.as_deref());
                self.paint_sign(ui.painter(), rect.shrink(2.0), icon, p.text);
                ui.add_space(4.0);
                let width = (ui.available_width() - 96.0).max(80.0);
                ui.allocate_ui(vec2(width, 40.0), |ui| {
                    ui.set_width(width);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        let name = RichText::new(&plugin.name)
                            .font(theme::semibold(14.0))
                            .color(p.text);
                        ui.add(egui::Label::new(name).truncate());
                        let color = match status {
                            Status::Running => p.success,
                            Status::Failed(_) => p.error,
                            _ => p.text_muted,
                        };
                        let words = format!("{} · {}", status_words(&status), plugin.version);
                        ui.add(
                            egui::Label::new(RichText::new(words).small().color(color)).truncate(),
                        );
                    });
                });
                if plugin.code != Code::None {
                    let mut on = !off;
                    if kit::toggle(ui, &mut on).changed() {
                        state.config.plugins_off.retain(|i| *i != plugin.id);
                        if on {
                            engine.shared.host.retry(&plugin.id);
                        } else {
                            state.config.plugins_off.push(plugin.id.clone());
                        }
                    }
                }
                let words = tr("Togli il plugin", "Remove the plugin");
                if kit::icon_button(ui, Icon::Trash, words, !self.shelf.busy, false).clicked() {
                    self.shelf.remove = Some((plugin.id.clone(), plugin.name.clone()));
                }
            });
            if !plugin.description.is_empty() {
                kit::note(ui, &plugin.description);
            }
            if let Status::Failed(why) = &status {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(why).small().color(p.error));
                    if ui.small_button(tr("Riprova", "Try again")).clicked() {
                        engine.shared.host.retry(&plugin.id);
                    }
                });
            }
            kit::divider(ui);
        }
        for (id, why) in state.unusable.clone() {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.set_width((ui.available_width() - 44.0).max(80.0));
                    ui.label(RichText::new(&id).color(p.text));
                    ui.label(RichText::new(&why).small().color(p.error));
                });
                let words = tr("Togli il plugin", "Remove the plugin");
                if kit::icon_button(ui, Icon::Trash, words, !self.shelf.busy, false).clicked() {
                    self.shelf.remove = Some((id.clone(), id.clone()));
                }
            });
            kit::divider(ui);
        }
    }

    fn shelf_add(&mut self, ui: &mut egui::Ui, state: &State, engine: &Engine) {
        kit::section(ui, tr("Aggiungi", "Add"), |ui| {
            kit::note(
                ui,
                tr(
                    "Funzionano i plugin fatti per lo Stream Deck, tranne quelli protetti da Elgato.",
                    "Plugins made for the Stream Deck work here, except those protected by Elgato.",
                ),
            );
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                let words = if self.shelf.busy {
                    tr("Un momento…", "One moment…")
                } else {
                    tr("Installa da un file…", "Install from a file…")
                };
                let button = kit::primary_button(ui, words);
                if ui.add_enabled(!self.shelf.busy, button).clicked() {
                    self.said = None;
                    self.choose(Want::Plugin, Files::Plugins, "");
                }
                if ui
                    .button(tr("Apri il negozio Elgato", "Open Elgato's store"))
                    .on_hover_text(tr("Si apre nel browser", "It opens in the browser"))
                    .clicked()
                    && let Err(e) = pc::website(STORE, true)
                {
                    self.said = Some((e, false));
                }
            });
            ui.add_space(10.0);
            self.store_switch(ui);
            if let Some(stop) = self.shelf.awaited.clone() {
                ui.add_space(8.0);
                kit::note(
                    ui,
                    tr(
                        "Sto aspettando il plugin dal negozio. Se il programma Elgato chiede di accedere o di confermare, fallo lì: poi il plugin arriva qui da solo.",
                        "Waiting for the plugin from the store. If Elgato's program asks you to sign in or to confirm, do it there: the plugin then comes here by itself.",
                    ),
                );
                if ui.button(tr("Annulla", "Cancel")).clicked() {
                    stop.store(true, Ordering::Relaxed);
                    self.shelf.awaited = None;
                }
            }
        });
        let theirs = self.shelf.theirs.iter().flatten();
        let missing = |p: &&Plugin| {
            p.code != Code::None
                && !p.id.starts_with("com.elgato.tutorial")
                && state.plugins.iter().all(|o| o.id != p.id)
        };
        let theirs: Vec<Plugin> = theirs.filter(missing).cloned().collect();
        if theirs.is_empty() {
            return;
        }
        ui.add_space(14.0);
        let title = tr("Dal programma Elgato", "From Elgato's program");
        kit::section(ui, title, |ui| {
            kit::note(
                ui,
                tr(
                    "Plugin che hai già: ne viene fatta una copia, l'originale non cambia.",
                    "Plugins you already have: they are copied, the originals do not change.",
                ),
            );
            ui.add_space(4.0);
            for plugin in theirs {
                kit::setting_row(ui, &plugin.name, &plugin.author, |ui| {
                    let button = egui::Button::new(tr("Copia", "Copy"));
                    if ui.add_enabled(!self.shelf.busy, button).clicked() {
                        self.unpack(plugin.folder.clone(), engine);
                    }
                });
            }
        });
    }

    /// Whether the store's plugins come here or go to Elgato's program.
    fn store_switch(&mut self, ui: &mut egui::Ui) {
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        let mut on = *(self.shelf.taken).get_or_insert_with(|| takeover::is_on(&exe));
        kit::setting_row(
            ui,
            tr(
                "Apri qui i plugin del negozio Elgato",
                "Open the plugins of Elgato's store here",
            ),
            tr(
                "Quando prendi un plugin nel browser si apre AJAZZ HUB. Il programma Elgato serve ancora per scaricarlo.",
                "When you get a plugin in the browser, AJAZZ HUB opens. Elgato's program is still needed to download it.",
            ),
            |ui| {
                if kit::toggle(ui, &mut on).changed() {
                    self.said = takeover::set(&exe, on).err().map(|e| (e, false));
                    self.shelf.taken = None;
                }
            },
        );
    }

    fn shelf_questions(&mut self, ui: &egui::Ui, state: &mut State, engine: &Engine) {
        if let Some(new) = &self.shelf.new {
            let p = &new.plugin;
            let author = if p.author.is_empty() {
                tr("autore sconosciuto", "unknown author")
            } else {
                &p.author
            };
            let mut words = format!("{} {} · {author}\n\n", p.name, p.version);
            words.push_str(tr(
                "Un plugin è un programma e sul PC può fare tutto quello che può fare un programma. Installalo solo se ti fidi di chi l'ha fatto.",
                "A plugin is a program and can do on this PC all that a program can. Install it only if you trust who made it.",
            ));
            let answer = kit::confirm_dialog(
                ui,
                "deck-plugin-new",
                tr("Installare il plugin?", "Install the plugin?"),
                &words,
                tr("Installa", "Install"),
            );
            if let (Some(answer), Some(new)) = (
                answer,
                answer.is_some().then(|| self.shelf.new.take()).flatten(),
            ) && answer
            {
                state.config.plugins_off.retain(|i| *i != new.plugin.id);
                self.install(new, engine);
            }
        }
        if let Some((id, name)) = self.shelf.remove.clone() {
            let answer = kit::confirm_dialog(
                ui,
                "deck-plugin-remove",
                tr("Togliere il plugin?", "Remove the plugin?"),
                &tr!(
                    "«{name}» sarà eliminato da questa app. I tasti che lo usano restano, ma non fanno nulla finché non lo reinstalli.",
                    "\"{name}\" will be deleted from this app. The keys that use it stay, but do nothing until you install it again."
                ),
                tr("Togli", "Remove"),
            );
            if answer == Some(true) {
                self.remove(id, engine);
            }
            if answer.is_some() {
                self.shelf.remove = None;
            }
        }
    }
}
