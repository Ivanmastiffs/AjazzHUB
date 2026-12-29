//! The options of the chosen key: its looks, its title, and what its action
//! needs.

use super::actions::{DELAY, GROUPS, SIGNS};
use super::draw::{self, Pictures};
use super::engine::State;
use super::model::{
    Action, Alarm, Align, Bright, Fade, Hold, Look, MODIFIERS, Media, Mixer, PlayMode, Shortcut,
};
use super::package::Plugin;
use super::page::{Desk, Files, Recording, Want};
use super::{pc, transfer};
use crate::theme::{self, palette};
use crate::ui_kit::{self as kit, Icon};
use eframe::egui::{self, Color32, Id, RichText, ScrollArea, Sense, Vec2, vec2};
use i18n::tr;
use std::sync::Arc;
use std::time::Duration;

/// Room for the names of the fields.
const LABEL: f32 = 128.0;

/// What the options of an action need to know of the rest.
struct Around {
    /// Of the key.
    key: u64,
    /// Profiles by id and name, with how many pages each has.
    profiles: Vec<(u64, String, usize)>,
    /// Pages of the profile in view.
    pages: usize,
    plugins: Vec<Arc<Plugin>>,
}

/// A field with its name on the left.
fn row<R>(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let p = palette(ui);
    ui.horizontal(|ui| {
        ui.set_min_height(30.0);
        let (rect, _) = ui.allocate_exact_size(vec2(LABEL, 30.0), Sense::hover());
        let font = egui::FontId::proportional(13.5);
        let words = ui
            .painter()
            .layout(label.to_owned(), font, p.text_secondary, LABEL - 8.0);
        let top = rect.center().y - words.size().y / 2.0;
        ui.painter()
            .galley(egui::pos2(rect.left(), top), words, p.text_secondary);
        add(ui)
    })
    .inner
}

pub fn choice<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    id: &str,
    value: &mut T,
    all: &[T],
    name: fn(T) -> &'static str,
) {
    let options: Vec<(T, &str)> = all.iter().map(|v| (*v, name(*v))).collect();
    kit::dropdown(ui, id, value, &options);
}

fn switch(ui: &mut egui::Ui, label: &str, on: &mut bool) {
    row(ui, label, |ui| kit::toggle(ui, on));
}

fn percent(ui: &mut egui::Ui, value: &mut u8) {
    ui.spacing_mut().slider_width = (ui.available_width() - 70.0).clamp(80.0, 260.0);
    kit::slider(ui, egui::Slider::new(value, 0..=100).suffix("%"));
}

fn text_field(ui: &mut egui::Ui, text: &mut String, hint: &str) -> egui::Response {
    let field = egui::TextEdit::singleline(text)
        .hint_text(hint)
        .margin(vec2(8.0, 6.0))
        .desired_width(ui.available_width() - 4.0);
    ui.add(field)
}

impl Desk {
    pub fn inspector(&mut self, ui: &mut egui::Ui, state: &mut State, pictures: &Pictures) {
        let p = palette(ui);
        let area = ui.available_rect_before_wrap();
        ui.painter().rect_filled(area, 10.0, p.surface);
        let mut inner =
            ui.new_child(egui::UiBuilder::new().max_rect(area.shrink2(vec2(16.0, 12.0))));
        let ui = &mut inner;
        let place = state.place.clone();
        let chosen = self
            .selected
            .filter(|s| state.config.key(&place, *s).is_some());
        let Some(slot) = chosen else {
            let words = if self.selected.is_some() {
                tr(
                    "Tasto vuoto: trascinaci un'azione, o cliccala nell'elenco.",
                    "Empty key: drag an action on it, or click one in the list.",
                )
            } else {
                tr(
                    "Scegli un tasto per impostare la sua azione.",
                    "Select a key to configure its action.",
                )
            };
            ui.centered_and_justified(|ui| ui.label(RichText::new(words).color(p.text_muted)));
            return;
        };
        let around = {
            let profiles = state.config.profiles.iter();
            Around {
                key: 0,
                profiles: profiles
                    .map(|p| (p.id, p.name.clone(), p.pages.len()))
                    .collect(),
                pages: state.config.profile(place.profile).pages.len(),
                plugins: state.plugins.clone(),
            }
        };
        let Some(mut key) = state.config.key_mut(&place, slot).map(|k| k.clone()) else {
            return;
        };
        let around = Around {
            key: key.id,
            ..around
        };
        let mut delete = false;
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("{}: {}", key.action.group(), key.action.name()))
                    .font(theme::semibold(14.5))
                    .color(p.text),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let words = tr("Elimina il tasto", "Delete the key");
                delete = kit::icon_button(ui, Icon::Trash, words, true, false).clicked();
            });
        });
        ui.add_space(4.0);
        let states = key.looks.len();
        self.look = self.look.min(states - 1);
        let look = self.look;
        let mut face = state.face_in(slot, Some(look));
        ScrollArea::vertical()
            .id_salt(("deck-options", key.id))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_max_width(ui.available_width() - 10.0);
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(104.0);
                        let texture = self.texture(&mut face, pictures);
                        let image = egui::Image::from_texture(&texture)
                            .corner_radius(14)
                            .fit_to_exact_size(Vec2::splat(92.0))
                            .sense(Sense::click());
                        let image = ui
                            .add(image)
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(tr("Icona del tasto", "Key icon"));
                        image.widget_info(|| {
                            let words = tr("Icona del tasto", "Key icon");
                            egui::WidgetInfo::labeled(egui::Role::Button, true, words)
                        });
                        self.icon_menu(&image, &mut key.looks[look], around.key, look, pictures);
                        ui.add_space(4.0);
                        let words = ui.button(tr("Icona ⏷", "Icon ⏷"));
                        self.icon_menu(&words, &mut key.looks[look], around.key, look, pictures);
                    });
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 6.0;
                        if states > 1 {
                            let names = key.action.state_names();
                            row(ui, tr("Stato", "State"), |ui| {
                                let names = names.iter().map(String::as_str);
                                let options: Vec<(usize, &str)> = names.enumerate().collect();
                                if states > 2 {
                                    kit::dropdown(ui, "deck-state", &mut self.look, &options);
                                } else {
                                    kit::segmented(ui, &mut self.look, &options);
                                }
                            });
                        }
                        row(ui, tr("Titolo", "Title"), |ui| {
                            let width = ui.available_width() - 52.0;
                            ui.add(
                                egui::TextEdit::multiline(&mut key.looks[look].title)
                                    .desired_rows(1)
                                    .margin(vec2(8.0, 6.0))
                                    .desired_width(width),
                            );
                            let more = ui.button("T ⏷");
                            title_menu(&more, &mut key.looks[look], "key");
                        });
                        self.options(ui, &mut key.action, &around, Id::unique(("deck", key.id)));
                    });
                });
            });
        if delete {
            state.config.take(&place, slot);
        } else if let Some(old) = state.config.key_mut(&place, slot)
            && *old != key
        {
            *old = key;
            // Play and pause has two looks, the others one.
            state.config.mend();
        }
    }

    fn icon_menu(
        &mut self,
        button: &egui::Response,
        look: &mut Look,
        key: u64,
        state: usize,
        pictures: &Pictures,
    ) {
        let menu =
            egui::Popup::menu(button).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
        menu.show(|ui| {
            ui.set_width(300.0);
            if ui.button(tr("Scegli da file…", "Set from File…")).clicked() {
                self.choose(Want::Image(key, state), Files::Pictures, "");
                ui.close();
            }
            if ui
                .button(tr("Incolla dagli appunti", "Paste from Clipboard"))
                .clicked()
            {
                let copied = pc::copied_picture().map(|i| pictures.add_image(&i));
                match copied {
                    Some(Ok(name)) => look.image = Some(name),
                    _ => {
                        let words = tr(
                            "Negli appunti non c'è un'immagine.",
                            "There is no picture on the clipboard.",
                        );
                        self.said = Some((words.to_owned(), false));
                    }
                }
                ui.close();
            }
            if ui
                .button(tr("Torna a quella dell'azione", "Reset to Default"))
                .clicked()
            {
                let plain = Look::default();
                look.image = None;
                look.glyph = None;
                look.ink = plain.ink;
                look.background = plain.background;
                ui.close();
            }
            ui.separator();
            ui.label(RichText::new(tr("Crea un'icona", "Create an icon")).strong());
            ui.horizontal(|ui| {
                ui.label(tr("Segno", "Sign"));
                egui::color_picker::color_edit_button_srgb(ui, &mut look.ink);
                ui.add_space(10.0);
                ui.label(tr("Sfondo", "Background"));
                egui::color_picker::color_edit_button_srgb(ui, &mut look.background);
            });
            let p = palette(ui);
            ScrollArea::vertical().max_height(150.0).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::splat(2.0);
                    for glyph in SIGNS {
                        let on = look.glyph == Some(*glyph) && look.image.is_none();
                        let (rect, r) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::click());
                        if on || r.hovered() {
                            let fill = if on { p.accent_soft } else { p.hover };
                            ui.painter().rect_filled(rect, 6.0, fill);
                        }
                        let mut inside =
                            ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink(7.0)));
                        self.sign(&mut inside, *glyph, 18.0, p.text);
                        if r.clicked() {
                            look.glyph = Some(*glyph);
                            look.image = None;
                        }
                    }
                });
            });
        });
    }

    fn options(&mut self, ui: &mut egui::Ui, action: &mut Action, around: &Around, id: Id) {
        let name = format!("{id:?}");
        match action {
            Action::Plugin(p) => {
                let mut all = around.plugins.iter();
                let found = all.find_map(|x| x.action(&p.action));
                let Some(about) = found else {
                    kit::note(
                        ui,
                        &tr!(
                            "Per usare questo tasto installa il plugin «{}» dalla pagina Plugin.",
                            "To use this key install the plugin \"{}\" from the Plugins page.",
                            if p.from.is_empty() {
                                &p.plugin
                            } else {
                                &p.from
                            }
                        ),
                    );
                    return;
                };
                if !about.tooltip.is_empty() {
                    kit::note(ui, &about.tooltip);
                }
                // The key itself chooses its state above.
                if p.states > 1 && id != Id::unique(("deck", around.key)) {
                    let word = tr("Stato", "State");
                    let names: Vec<String> =
                        (1..=p.states).map(|i| format!("{word} {i}")).collect();
                    let options: Vec<(usize, &str)> =
                        names.iter().map(String::as_str).enumerate().collect();
                    row(ui, tr("Porta allo stato", "Bring to state"), |ui| {
                        kit::dropdown(ui, &format!("{name}-wanted"), &mut p.wanted, &options);
                    });
                }
                if about.property_inspector_path.is_empty() {
                    let words = tr("Non ha impostazioni.", "It has no settings.");
                    kit::note(ui, words);
                } else {
                    row(ui, tr("Impostazioni", "Settings"), |ui| {
                        if ui.button(tr("Apri…", "Open…")).clicked() {
                            self.open_window = Some(p.id);
                        }
                    });
                }
            }
            Action::Multi { steps } => self.steps(ui, steps, around, id, 0),
            Action::Random { steps } => {
                kit::note(
                    ui,
                    tr(
                        "Ogni volta ne fa una sola, a caso.",
                        "Each press does one, at random.",
                    ),
                );
                self.steps(ui, steps, around, id, 0);
            }
            Action::MultiSwitch { steps } => {
                kit::note(
                    ui,
                    tr(
                        "Una pressione fa le azioni dello stato 1, la successiva quelle dello stato 2.",
                        "One press does the actions of state 1, the next those of state 2.",
                    ),
                );
                let group = self.look.min(1);
                self.steps(ui, &mut steps[group], around, id, group);
            }
            Action::Logic { steps } => {
                let names = [
                    tr("Una pressione", "Press"),
                    tr("Due pressioni", "Double press"),
                    tr("Tieni premuto", "Press and hold"),
                ];
                for (i, step) in steps.iter_mut().enumerate() {
                    self.logic_step(ui, step, names[i], around, id.with(i), i);
                }
            }
            Action::Delay { ms } => {
                row(ui, tr("Attesa", "Wait"), |ui| {
                    ui.add(
                        egui::DragValue::new(ms)
                            .range(0..=600_000)
                            .speed(10)
                            .suffix(" ms"),
                    );
                });
            }
            Action::Folder { .. } => kit::note(
                ui,
                tr(
                    "Doppio clic sul tasto per aprire la cartella e riempirla.",
                    "Double-click the key to open the folder and fill it.",
                ),
            ),
            Action::Profile { id, page } => {
                let options: Vec<(u64, &str)> = around
                    .profiles
                    .iter()
                    .map(|(id, n, _)| (*id, n.as_str()))
                    .collect();
                row(ui, tr("Profilo", "Profile"), |ui| {
                    kit::dropdown(ui, &format!("{name}-profile"), id, &options);
                });
                let pages = around
                    .profiles
                    .iter()
                    .find(|p| p.0 == *id)
                    .map_or(1, |p| p.2);
                row(ui, tr("Pagina", "Page"), |ui| {
                    page_choice(ui, &name, page, pages)
                });
            }
            Action::GoToPage { page } => {
                let mut to = Some(*page);
                row(ui, tr("Pagina", "Page"), |ui| {
                    page_choice(ui, &name, &mut to, around.pages);
                });
                *page = to.unwrap_or(0);
            }
            Action::PlayAudio(sound) => {
                self.file_row(
                    ui,
                    "File",
                    &mut sound.path,
                    id.with("file"),
                    Files::Sounds,
                    true,
                );
                row(ui, tr("Se lo ripremi", "Action"), |ui| {
                    choice(
                        ui,
                        &format!("{name}-mode"),
                        &mut sound.mode,
                        PlayMode::ALL,
                        PlayMode::label,
                    );
                });
                row(ui, tr("Dissolvenza", "Fade"), |ui| {
                    choice(
                        ui,
                        &format!("{name}-fade"),
                        &mut sound.fade,
                        Fade::ALL,
                        Fade::label,
                    );
                    if sound.fade != Fade::None {
                        let len = egui::DragValue::new(&mut sound.fade_len);
                        ui.add(len.range(0.1..=30.0).speed(0.1).suffix(" s"));
                    }
                });
                row(ui, tr("Uscita", "Output"), |ui| {
                    self.output_choice(ui, &name, &mut sound.device)
                });
                let mut volume = sound.volume.unwrap_or(50);
                row(ui, "Volume", |ui| percent(ui, &mut volume));
                if volume != sound.volume.unwrap_or(50) {
                    sound.volume = Some(volume);
                }
            }
            Action::Timer {
                seconds,
                alarm,
                file,
            } => {
                row(ui, tr("Durata", "Duration"), |ui| {
                    let (mut h, mut m, mut s) =
                        (*seconds / 3600, *seconds / 60 % 60, *seconds % 60);
                    ui.add(egui::DragValue::new(&mut h).range(0..=23).suffix(" h"));
                    ui.add(egui::DragValue::new(&mut m).range(0..=59).suffix(" min"));
                    ui.add(egui::DragValue::new(&mut s).range(0..=59).suffix(" s"));
                    *seconds = (h * 3600 + m * 60 + s).max(1);
                });
                row(ui, tr("Suono alla fine", "Sound at the end"), |ui| {
                    choice(
                        ui,
                        &format!("{name}-alarm"),
                        alarm,
                        Alarm::ALL,
                        Alarm::label,
                    );
                });
                if *alarm == Alarm::Custom {
                    self.file_row(ui, "File", file, id.with("file"), Files::Sounds, false);
                }
                kit::note(
                    ui,
                    tr(
                        "Premi per avviare o fermare, tieni premuto per ricominciare.",
                        "Press to start or pause, hold to reset.",
                    ),
                );
            }
            Action::Brightness { to } => {
                row(ui, tr("Luminosità", "Brightness"), |ui| {
                    choice(
                        ui,
                        &format!("{name}-bright"),
                        to,
                        Bright::ALL,
                        Bright::label,
                    );
                });
            }
            Action::Website { url, browser } => {
                row(ui, "URL", |ui| text_field(ui, url, "https://"));
                switch(ui, tr("Apri nel browser", "Open in browser"), browser);
                if !*browser {
                    kit::note(
                        ui,
                        tr(
                            "L'indirizzo viene chiamato senza aprire nulla (richiesta GET).",
                            "The address is called without opening anything (GET request).",
                        ),
                    );
                }
            }
            Action::Hotkey { keys } => {
                let n = keys.len();
                let mut drop = None;
                for (i, keys) in keys.iter_mut().enumerate() {
                    let label = if n > 1 {
                        format!("{} {}", tr("Scorciatoia", "Hotkey"), i + 1)
                    } else {
                        tr("Scorciatoia", "Hotkey").to_owned()
                    };
                    row(ui, &label, |ui| {
                        self.shortcut_field(ui, keys, id.with(i));
                        let words = tr("Togli", "Remove");
                        if n > 1 && kit::icon_button(ui, Icon::Minus, words, true, false).clicked()
                        {
                            drop = Some(i);
                        }
                    });
                }
                if let Some(i) = drop {
                    keys.remove(i);
                }
                let more = tr("+ Un'altra di seguito", "+ Another one after it");
                if n < 8 && ui.button(more).clicked() {
                    keys.push(Shortcut::default());
                }
            }
            Action::HotkeySwitch { keys } => {
                for (i, keys) in keys.iter_mut().enumerate() {
                    let label = format!("{} {}", tr("Scorciatoia", "Hotkey"), i + 1);
                    row(ui, &label, |ui| self.shortcut_field(ui, keys, id.with(i)));
                }
            }
            Action::Open { path, arguments } => {
                let label = tr("File o cartella", "File or folder");
                if self.file_row(ui, label, path, id.with("file"), Files::Any, true) {
                    self.fetch_icon(around.key, path.clone());
                }
                row(ui, tr("Argomenti", "Arguments"), |ui| {
                    text_field(ui, arguments, "")
                });
            }
            Action::OpenApp {
                name: app,
                id: of,
                exe,
                front,
                hold,
            } => {
                row(ui, tr("Applicazione", "Application"), |ui| {
                    if let Some(new) = self.app_choice(ui, &name, app) {
                        *app = new.name;
                        *exe = new.exe;
                        *of = new.id;
                        self.fetch_icon(around.key, pc::app_path(of));
                    }
                });
                switch(ui, tr("Porta in primo piano", "Bring to front"), front);
                row(ui, tr("Se tieni premuto", "Long press"), |ui| {
                    choice(ui, &format!("{name}-hold"), hold, Hold::ALL, Hold::label);
                });
            }
            Action::Close { path, force } => {
                row(ui, tr("Applicazione", "Application"), |ui| {
                    let shown = std::path::Path::new(path.as_str()).file_stem();
                    let shown = shown
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    if let Some(new) = self.app_choice(ui, &name, &shown) {
                        *path = new.exe;
                    }
                });
                self.file_row(
                    ui,
                    tr("Programma", "Program"),
                    path,
                    id.with("file"),
                    Files::Programs,
                    false,
                );
                switch(ui, tr("Forza la chiusura", "Force quit"), force);
            }
            Action::Text { text, paste, enter } => {
                row(ui, tr("Testo", "Text"), |ui| {
                    ui.add(
                        egui::TextEdit::multiline(text)
                            .desired_rows(3)
                            .margin(vec2(8.0, 6.0))
                            .desired_width(ui.available_width() - 4.0),
                    );
                });
                row(ui, tr("Come scriverlo", "Typing mode"), |ui| {
                    let options = [
                        (false, tr("Lettera per lettera", "Type")),
                        (true, tr("Incolla", "Paste")),
                    ];
                    kit::segmented(ui, paste, &options);
                });
                switch(ui, tr("Invio alla fine", "Press Enter after"), enter);
            }
            Action::Multimedia { key } => {
                row(ui, tr("Azione", "Action"), |ui| {
                    choice(ui, &format!("{name}-media"), key, Media::ALL, Media::label);
                });
            }
            Action::MixerMute { what } => {
                row(ui, tr("Canale", "Channel"), |ui| {
                    choice(ui, &format!("{name}-mixer"), what, Mixer::ALL, Mixer::label);
                });
                kit::note(
                    ui,
                    tr(
                        "Funziona quando il GoXLR Mini è comandato da questa app.",
                        "Works while the GoXLR Mini is driven by this app.",
                    ),
                );
            }
            Action::HeadsetUse => kit::note(
                ui,
                tr(
                    "Passa alle cuffie G435, e poi di nuovo ai dispositivi di prima.",
                    "Switches to the G435 headset, and back to the devices of before.",
                ),
            ),
            Action::Cover => kit::note(
                ui,
                tr(
                    "Mostra la copertina del brano in ascolto; una pressione mette in pausa.",
                    "Shows the cover of what is playing; a press pauses it.",
                ),
            ),
            Action::VirtualDeck => kit::note(
                ui,
                tr(
                    "Apre o chiude i tasti in una finestrella sullo schermo.",
                    "Opens or closes the keys in a small window on the screen.",
                ),
            ),
            _ => {}
        }
    }

    fn logic_step(
        &mut self,
        ui: &mut egui::Ui,
        step: &mut Option<Box<Action>>,
        label: &str,
        around: &Around,
        id: Id,
        i: usize,
    ) {
        let mut remove = false;
        row(ui, label, |ui| match step {
            None => {
                let add = ui.button(tr("+ Scegli un'azione", "+ Choose an action"));
                if let Some(new) = self.step_menu(&add, false, around) {
                    *step = Some(Box::new(new));
                    self.step = Some((i, 0));
                }
            }
            Some(action) => {
                let open = self.step == Some((i, 0));
                if ui.selectable_label(open, action.name()).clicked() {
                    self.step = (!open).then_some((i, 0));
                }
                let words = tr("Togli", "Remove");
                remove = kit::icon_button(ui, Icon::Trash, words, true, false).clicked();
            }
        });
        if remove {
            *step = None;
        }
        if self.step == Some((i, 0))
            && let Some(action) = step
        {
            ui.indent(id, |ui| {
                self.options(ui, action, around, id.with("options"))
            });
        }
    }

    /// The list of what an action made of others does.
    fn steps(
        &mut self,
        ui: &mut egui::Ui,
        steps: &mut Vec<Action>,
        around: &Around,
        id: Id,
        group: usize,
    ) {
        let p = palette(ui);
        let n = steps.len();
        let (mut remove, mut swap) = (None, None);
        for (i, action) in steps.iter_mut().enumerate() {
            let open = self.step == Some((group, i));
            egui::Frame::new()
                .fill(if open { p.raised } else { Color32::TRANSPARENT })
                .stroke(egui::Stroke::new(1.0, p.border))
                .corner_radius(8)
                .inner_margin(egui::Margin::symmetric(8, 4))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        self.sign(ui, action.item().glyph, 16.0, p.text_secondary);
                        let words = format!("{}. {}", i + 1, action.name());
                        let name = egui::Label::new(RichText::new(words).color(p.text))
                            .truncate()
                            .sense(Sense::click());
                        let width = (ui.available_width() - 122.0).max(60.0);
                        let name = ui
                            .allocate_ui(vec2(width, 26.0), |ui| {
                                ui.set_width(width);
                                ui.add(name)
                            })
                            .inner
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        if name.clicked() {
                            self.step = (!open).then_some((group, i));
                        }
                        let up = tr("Prima", "Earlier");
                        if kit::icon_button(ui, Icon::ChevronUp, up, i > 0, false).clicked() {
                            swap = Some((i, i - 1));
                        }
                        let down = tr("Dopo", "Later");
                        if kit::icon_button(ui, Icon::ChevronDown, down, i + 1 < n, false).clicked()
                        {
                            swap = Some((i, i + 1));
                        }
                        let words = tr("Togli", "Remove");
                        if kit::icon_button(ui, Icon::Trash, words, true, false).clicked() {
                            remove = Some(i);
                        }
                    });
                    if open {
                        ui.add_space(4.0);
                        let id = id.with((group, i));
                        self.options(ui, action, around, id);
                    }
                });
        }
        if let Some((a, b)) = swap {
            steps.swap(a, b);
            self.step = None;
        }
        if let Some(i) = remove {
            steps.remove(i);
            self.step = None;
        }
        let add = ui.button(tr("+ Aggiungi un'azione", "+ Add an action"));
        if let Some(new) = self.step_menu(&add, true, around) {
            steps.push(new);
            self.step = Some((group, steps.len() - 1));
        }
    }

    fn step_menu(
        &mut self,
        button: &egui::Response,
        delay: bool,
        around: &Around,
    ) -> Option<Action> {
        let mut out = None;
        egui::Popup::menu(button).show(|ui| {
            ui.set_width(250.0);
            ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                if delay && ui.button(DELAY.name()).clicked() {
                    out = Some((DELAY.make)());
                }
                for group in GROUPS {
                    let items: Vec<_> = group
                        .items
                        .iter()
                        .filter(|i| (i.make)().is_step())
                        .collect();
                    if items.is_empty() {
                        continue;
                    }
                    ui.add_space(4.0);
                    kit::note(ui, group.name());
                    for item in items {
                        if ui.button(item.name()).clicked() {
                            out = Some((item.make)());
                        }
                    }
                }
                for plugin in &around.plugins {
                    let made = plugin.listed().map(|a| plugin.make(a));
                    let made: Vec<Action> = made.filter(Action::is_step).collect();
                    if made.is_empty() {
                        continue;
                    }
                    ui.add_space(4.0);
                    kit::note(ui, &plugin.category);
                    for action in made {
                        if ui.button(action.name()).clicked() {
                            out = Some(action);
                        }
                    }
                }
            });
        });
        out
    }

    /// Whether the user has just chosen another file.
    fn file_row(
        &mut self,
        ui: &mut egui::Ui,
        label: &str,
        path: &mut String,
        id: Id,
        files: Files,
        folders: bool,
    ) -> bool {
        row(ui, label, |ui| {
            let buttons = if folders { 84.0 } else { 44.0 };
            let field = egui::TextEdit::singleline(path)
                .margin(vec2(8.0, 6.0))
                .desired_width(ui.available_width() - buttons);
            ui.add(field);
            let words = tr("Scegli un file", "Choose a file");
            if kit::icon_button(ui, Icon::Plus, words, true, false).clicked() {
                self.choose(Want::Field(id), files, "");
            }
            let words = tr("Scegli una cartella", "Choose a folder");
            if folders && kit::icon_button(ui, Icon::Devices, words, true, false).clicked() {
                self.choose(Want::Field(id), Files::Folder, "");
            }
        });
        match self.chosen.remove(&id) {
            Some(file) => {
                *path = file.to_string_lossy().into_owned();
                true
            }
            None => false,
        }
    }

    pub fn app_choice(&mut self, ui: &mut egui::Ui, id: &str, now: &str) -> Option<pc::App> {
        let mut fetch = false;
        let out = app_choice(
            ui,
            id,
            now,
            &mut self.filter,
            self.apps.as_deref(),
            &mut fetch,
        );
        if fetch {
            self.fetch_apps();
        }
        out
    }

    fn output_choice(&mut self, ui: &mut egui::Ui, id: &str, device: &mut String) {
        let usual = tr("Predefinita di Windows", "Windows default");
        let shown = if device.is_empty() {
            usual
        } else {
            device.as_str()
        };
        let combo = egui::ComboBox::from_id_salt((id, "output"))
            .width(230.0)
            .truncate()
            .selected_text(shown.to_owned())
            .show_ui(ui, |ui| {
                if kit::combo_item(ui, device.is_empty(), usual).clicked() {
                    device.clear();
                }
                for name in self.outputs.iter().flatten() {
                    if kit::combo_item(ui, device == name, name).clicked() {
                        device.clone_from(name);
                    }
                }
            });
        if combo.response.clicked() {
            self.fetch_outputs();
        }
    }

    fn shortcut_field(&mut self, ui: &mut egui::Ui, keys: &mut Shortcut, id: Id) {
        shortcut_field(ui, &mut self.recording, keys, id);
    }
}

/// A program of the start menu, looked for by name; `fetch` when the list
/// is wanted and not there yet.
pub fn app_choice(
    ui: &mut egui::Ui,
    id: &str,
    now: &str,
    filter: &mut String,
    apps: Option<&[pc::App]>,
    fetch: &mut bool,
) -> Option<pc::App> {
    let shown = if now.is_empty() {
        tr("Scegli…", "Choose…")
    } else {
        now
    };
    let button = ui.button(format!("{shown} ⏷"));
    if button.clicked() {
        filter.clear();
        *fetch = apps.is_none();
    }
    let mut out = None;
    egui::Popup::menu(&button)
        .id(Id::unique(("deck-apps", id)))
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_width(300.0);
            let field = text_field(ui, filter, tr("Cerca", "Search"));
            if button.clicked() {
                field.request_focus();
            }
            let Some(apps) = apps else {
                ui.spinner();
                return;
            };
            let filter = filter.to_lowercase();
            ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                let fits = apps
                    .iter()
                    .filter(|a| a.name.to_lowercase().contains(&filter));
                for app in fits {
                    if ui.button(&app.name).clicked() {
                        out = Some(app.clone());
                        ui.close();
                    }
                }
            });
        });
    out
}

/// The keys are pressed to be written there.
pub fn shortcut_field(ui: &mut egui::Ui, now: &mut Option<Recording>, keys: &mut Shortcut, id: Id) {
    let recording = now.as_ref().is_some_and(|r| r.field == id);
    let shown = match &*now {
        Some(r) if recording && !r.keys.is_empty() => pc::shortcut_name(r.keys),
        _ if recording => tr("Premi i tasti…", "Press the keys…").to_owned(),
        _ if keys.is_empty() => tr("Clicca e premi i tasti", "Click and press the keys").to_owned(),
        _ => pc::shortcut_name(*keys),
    };
    let width = (ui.available_width() - 130.0).clamp(120.0, 260.0);
    let button = egui::Button::selectable(recording, shown).min_size(vec2(width, 28.0));
    let button = ui.add(button);
    if button.clicked() {
        *now = Some(Recording {
            field: id,
            keys: Shortcut::default(),
            ready: false,
        });
        // A key pressed here is not for the button.
        button.surrender_focus();
    } else if button.clicked_elsewhere() && recording {
        *now = None;
    }
    if let Some(r) = now
        && r.field == id
    {
        let held = pc::held();
        if !r.ready {
            r.ready = held.is_empty();
        } else if held.key != 0 {
            *keys = held;
            *now = None;
        } else if held.is_empty() && !r.keys.is_empty() {
            // Only modifiers, now released.
            *keys = r.keys;
            *now = None;
        } else {
            r.keys.modifiers |= held.modifiers;
        }
        ui.ctx().request_repaint_after(Duration::from_millis(15));
    }
    let more = ui.button("⏷");
    egui::Popup::menu(&more)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_width(230.0);
            for pair in MODIFIERS.chunks(2) {
                ui.horizontal(|ui| {
                    for (bit, _, name) in pair {
                        let mut on = keys.modifiers & bit != 0;
                        if ui.checkbox(&mut on, *name).changed() {
                            keys.modifiers ^= bit;
                        }
                    }
                });
            }
            ui.separator();
            ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                // Those many keyboards do not have.
                let rare = (0x7C..=0x87).chain([0x2C, 0x91, 0x13, 0x5D, 0x90]);
                for vk in rare.chain(0x70..=0x7B).chain(0x60..=0x6F) {
                    let on = keys.key == vk;
                    if ui.selectable_label(on, pc::key_name(vk)).clicked() {
                        keys.key = vk;
                    }
                }
            });
        });
    let words = tr("Svuota", "Clear");
    if !keys.is_empty() && kit::icon_button(ui, Icon::Eraser, words, true, false).clicked() {
        *keys = Shortcut::default();
    }
}

fn page_choice(ui: &mut egui::Ui, id: &str, page: &mut Option<usize>, pages: usize) {
    let names: Vec<String> = (1..=pages).map(|n| n.to_string()).collect();
    let options: Vec<(Option<usize>, &str)> = names
        .iter()
        .enumerate()
        .map(|(i, n)| (Some(i), n.as_str()))
        .collect();
    let mut now = Some(page.unwrap_or(0).min(pages.saturating_sub(1)));
    if kit::dropdown(ui, &format!("{id}-page"), &mut now, &options) {
        *page = now;
    }
}

/// How a title is written.
pub fn title_menu(button: &egui::Response, look: &mut Look, id: &str) {
    egui::Popup::menu(button)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_width(330.0);
            title_options(ui, look, id);
        });
}

pub fn title_options(ui: &mut egui::Ui, look: &mut Look, id: &str) {
    ui.horizontal(|ui| {
        kit::toggle(ui, &mut look.show_title);
        ui.label(tr("Mostra il titolo", "Show Title"));
    });
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let options = Align::ALL
            .iter()
            .map(|a| (*a, a.label()))
            .collect::<Vec<_>>();
        kit::segmented(ui, &mut look.align, &options);
        let words = tr("Torna a come era", "Reset");
        if kit::icon_button(ui, Icon::Undo, words, true, false).clicked() {
            look.write_as(&Look::default());
        }
    });
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let usual = tr("Carattere predefinito", "Default font");
        let shown = if look.font.is_empty() {
            usual
        } else {
            &look.font
        };
        egui::ComboBox::from_id_salt((id, "font"))
            .width(190.0)
            .truncate()
            .selected_text(shown.to_owned())
            .show_ui(ui, |ui| {
                if kit::combo_item(ui, look.font.is_empty(), usual).clicked() {
                    look.font.clear();
                }
                for name in draw::fonts() {
                    if kit::combo_item(ui, look.font == *name, name).clicked() {
                        look.font.clone_from(name);
                    }
                }
            });
        ui.add(
            egui::DragValue::new(&mut look.size)
                .range(6..=40)
                .suffix(" px"),
        );
    });
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.toggle_value(&mut look.bold, RichText::new(tr(" G ", " B ")).strong());
        ui.toggle_value(&mut look.italic, RichText::new(tr(" C ", " I ")).italics());
        ui.toggle_value(
            &mut look.underline,
            RichText::new(tr(" S ", " U ")).underline(),
        );
        ui.add_space(8.0);
        egui::color_picker::color_edit_button_srgb(ui, &mut look.color);
    });
}

/// There are keys of Elgato's program to copy.
pub fn has_elgato() -> bool {
    transfer::elgato_folder().is_some()
}
