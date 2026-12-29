//! How an action is chosen: its kind, then what that kind needs.

use super::model::{Action, Click, Gestures, Preset, Sideways, Speed, Step, is_simple};
use crate::devices::elgato::stream_deck::model::{Media, Shortcut};
use crate::devices::elgato::stream_deck::{Recording, app_choice, pc, shortcut_field};
use crate::ui_kit::{self as kit, Icon};
use device::hidpp::Host;
use eframe::egui::{self, Id};
use i18n::tr;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};

/// What comes from the threads that work beside the pages.
enum Arrival {
    Apps(Vec<pc::App>),
    /// For the field that asked for it.
    File(Id, Option<PathBuf>),
    Failed(String),
    Closed,
}

/// What the fields need between a frame and the next.
pub struct Tools {
    ctx: egui::Context,
    recording: Option<Recording>,
    filter: String,
    apps: Option<Vec<pc::App>>,
    choosing: bool,
    /// A file chosen, until its field takes it.
    file: Option<(Id, PathBuf)>,
    /// Logitech's program is being closed.
    pub closing: bool,
    /// Something went wrong, to be told.
    pub said: Option<String>,
    /// What was told when Logitech's program did not close.
    pub refused: Option<String>,
    tx: Sender<Arrival>,
    rx: Receiver<Arrival>,
}

impl Tools {
    pub fn new(ctx: egui::Context) -> Self {
        let (tx, rx) = channel();
        Self {
            ctx,
            recording: None,
            filter: String::new(),
            apps: None,
            choosing: false,
            file: None,
            closing: false,
            said: None,
            refused: None,
            tx,
            rx,
        }
    }

    fn work(&self, job: impl FnOnce() -> Arrival + Send + 'static) {
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(job());
            ctx.request_repaint();
        });
    }

    /// Takes in what the threads brought; what went wrong, in words.
    pub fn poll(&mut self) -> Option<String> {
        let mut told = None;
        while let Ok(arrival) = self.rx.try_recv() {
            match arrival {
                Arrival::Apps(apps) => self.apps = Some(apps),
                Arrival::File(id, file) => {
                    self.choosing = false;
                    self.file = file.map(|f| (id, f));
                }
                Arrival::Failed(e) => {
                    self.closing = false;
                    self.refused = Some(e.clone());
                    told = Some(e);
                }
                Arrival::Closed => self.closing = false,
            }
        }
        told.or_else(|| self.said.take())
    }

    /// The file chosen for a field, once.
    fn chosen(&mut self, id: Id) -> Option<PathBuf> {
        self.file.take_if(|(for_, _)| *for_ == id).map(|(_, f)| f)
    }

    /// Opens the file chooser of Windows, beside the page.
    fn choose(&mut self, id: Id) {
        if std::mem::replace(&mut self.choosing, true) {
            return;
        }
        self.work(move || {
            pc::start_window_thread();
            let file = rfd::FileDialog::new().pick_file();
            Arrival::File(id, file)
        });
    }

    /// Asks Logitech's programs to quit, as Windows does before an update.
    /// They may refuse (seen with Logi Options+): then they are ended, as
    /// the user wants them closed.
    pub fn close_theirs(&mut self) {
        self.closing = true;
        self.work(|| {
            let running = || -> Vec<u32> {
                let found = device::hidpp::other_programs();
                found.into_iter().map(|p| p.pid).collect()
            };
            if pc::quit(&running()) || pc::end(&running()) {
                return Arrival::Closed;
            }
            let words = tr(
                "Il programma Logitech non si è chiuso: chiudilo dal suo menu.",
                "Logitech's program did not close: quit it from its own menu.",
            );
            Arrival::Failed(words.to_owned())
        });
    }

    pub fn app(&mut self, ui: &mut egui::Ui, id: &str, now: &str) -> Option<pc::App> {
        let mut fetch = false;
        let apps = self.apps.as_deref();
        let out = app_choice(ui, id, now, &mut self.filter, apps, &mut fetch);
        if fetch {
            self.work(|| {
                pc::start_thread();
                Arrival::Apps(pc::apps().unwrap_or_default())
            });
        }
        out
    }
}

/// What an action can be, where it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Button,
    /// Within the gestures.
    Gesture,
    /// A step, or a place of the quick actions.
    Simple,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Usual,
    Nothing,
    Click,
    Preset,
    Media,
    Keys,
    Scroll,
    Speed,
    App,
    File,
    Website,
    Text,
    Sequence,
    Gestures,
    Panel,
    Computer,
}

impl Kind {
    const ALL: [Self; 16] = [
        Self::Usual,
        Self::Nothing,
        Self::Gestures,
        Self::Panel,
        Self::Click,
        Self::Preset,
        Self::Keys,
        Self::Media,
        Self::Scroll,
        Self::Speed,
        Self::App,
        Self::File,
        Self::Website,
        Self::Text,
        Self::Sequence,
        Self::Computer,
    ];

    fn of(action: &Action) -> Self {
        match action {
            Action::Usual => Self::Usual,
            Action::Nothing => Self::Nothing,
            Action::Click(_) => Self::Click,
            Action::Preset(_) => Self::Preset,
            Action::Media(_) => Self::Media,
            Action::Keys(_) => Self::Keys,
            Action::Scroll(_) => Self::Scroll,
            Action::Speed(_) => Self::Speed,
            Action::App { .. } => Self::App,
            Action::File(_) => Self::File,
            Action::Website(_) => Self::Website,
            Action::Text(_) => Self::Text,
            Action::Sequence(_) => Self::Sequence,
            Action::Gestures(_) => Self::Gestures,
            Action::Panel => Self::Panel,
            Action::Computer(_) => Self::Computer,
        }
    }

    fn make(self) -> Action {
        match self {
            Self::Usual => Action::Usual,
            Self::Nothing => Action::Nothing,
            Self::Click => Action::Click(Click::default()),
            Self::Preset => Action::Preset(Preset::default()),
            Self::Media => Action::Media(Media::default()),
            Self::Keys => Action::Keys(Shortcut::default()),
            Self::Scroll => Action::Scroll(Sideways::default()),
            Self::Speed => Action::Speed(Speed::default()),
            Self::App => Action::App {
                id: String::new(),
                name: String::new(),
                exe: String::new(),
            },
            Self::File => Action::File(String::new()),
            Self::Website => Action::Website(String::new()),
            Self::Text => Action::Text(String::new()),
            Self::Sequence => Action::Sequence(Vec::new()),
            Self::Gestures => Action::Gestures(Box::<Gestures>::default()),
            Self::Panel => Action::Panel,
            Self::Computer => Action::Computer(0),
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Usual => tr("Come in origine", "As usual"),
            Self::Nothing => tr("Niente", "Nothing"),
            Self::Click => tr("Clic", "Click"),
            Self::Preset => tr("Comandi di Windows", "Windows commands"),
            Self::Media => tr("Musica e volume", "Music and volume"),
            Self::Keys => tr("Scorciatoia da tastiera", "Keyboard shortcut"),
            Self::Scroll => tr("Scorrimento orizzontale", "Horizontal scroll"),
            Self::Speed => tr("Velocità del puntatore", "Pointer speed"),
            Self::App => tr("Apri un'app", "Open an app"),
            Self::File => tr("Apri un file", "Open a file"),
            Self::Website => tr("Apri un sito", "Open a website"),
            Self::Text => tr("Scrivi un testo", "Write a text"),
            Self::Sequence => tr("Sequenza di azioni", "Sequence of actions"),
            Self::Gestures => tr("Gesti", "Gestures"),
            Self::Panel => tr("Azioni rapide", "Quick actions"),
            Self::Computer => tr("Cambia computer", "Switch computer"),
        }
    }

    fn fits(self, level: Level) -> bool {
        match level {
            Level::Button => true,
            Level::Gesture => !matches!(self, Self::Usual | Self::Gestures),
            Level::Simple => is_simple(&self.make()),
        }
    }
}

/// A menu as wide as the panel, as those of the other mice.
fn choice<T: Copy + PartialEq>(ui: &mut egui::Ui, id: Id, value: &mut T, options: &[(T, &str)]) {
    let now = options.iter().find(|(option, _)| option == value);
    egui::ComboBox::from_id_salt(id)
        .width(ui.available_width())
        .height(420.0)
        .selected_text(now.map_or("", |(_, label)| *label))
        .show_ui(ui, |ui| {
            for (option, label) in options {
                if kit::combo_item(ui, option == value, label).clicked() {
                    *value = *option;
                }
            }
        })
        .response
        .on_hover_cursor(egui::CursorIcon::PointingHand);
}

fn one_of<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    id: Id,
    value: &mut T,
    all: &[T],
    name: fn(T) -> &'static str,
) {
    let options: Vec<(T, &str)> = all.iter().map(|v| (*v, name(*v))).collect();
    choice(ui, id, value, &options);
}

fn text(ui: &mut egui::Ui, value: &mut String, hint: &str) {
    ui.add(
        egui::TextEdit::singleline(value)
            .hint_text(hint)
            .margin(egui::vec2(8.0, 6.0))
            .desired_width(ui.available_width() - 4.0),
    );
}

/// The kind of an action and its options, one under the other.
pub fn action(
    ui: &mut egui::Ui,
    tools: &mut Tools,
    hosts: &[Host],
    id: Id,
    value: &mut Action,
    level: Level,
) {
    let mut kind = Kind::of(value);
    let kinds: Vec<Kind> = Kind::ALL.into_iter().filter(|k| k.fits(level)).collect();
    one_of(ui, id.with("kind"), &mut kind, &kinds, Kind::label);
    if kind != Kind::of(value) {
        *value = kind.make();
    }
    let more = id.with("more");
    match value {
        Action::Usual | Action::Nothing | Action::Panel => {}
        Action::Click(v) => one_of(ui, more, v, Click::ALL, Click::label),
        Action::Preset(v) => one_of(ui, more, v, Preset::ALL, Preset::label),
        Action::Media(v) => one_of(ui, more, v, Media::ALL, Media::label),
        Action::Scroll(v) => one_of(ui, more, v, Sideways::ALL, Sideways::label),
        Action::Speed(v) => one_of(ui, more, v, Speed::ALL, Speed::label),
        Action::Keys(keys) => {
            ui.horizontal(|ui| shortcut_field(ui, &mut tools.recording, keys, more));
        }
        Action::App { id, name, exe } => {
            if let Some(new) = tools.app(ui, &format!("{more:?}"), name) {
                (*id, *name, *exe) = (new.id, new.name, new.exe);
            }
        }
        Action::File(path) => {
            if let Some(new) = tools.chosen(more) {
                *path = new.to_string_lossy().into_owned();
            }
            ui.horizontal(|ui| {
                if ui.button(tr("Sfoglia…", "Browse…")).clicked() {
                    tools.choose(more);
                }
                text(ui, path, tr("Percorso del file", "Path of the file"));
            });
        }
        Action::Website(url) => text(ui, url, "https://"),
        Action::Text(words) => {
            ui.add(
                egui::TextEdit::multiline(words)
                    .desired_rows(3)
                    .margin(egui::vec2(8.0, 6.0))
                    .desired_width(ui.available_width() - 4.0),
            );
        }
        Action::Sequence(steps) => sequence(ui, tools, hosts, more, steps),
        Action::Gestures(gestures) => {
            kit::note(
                ui,
                tr(
                    "Tieni premuto il tasto e muovi il mouse.",
                    "Hold the button and move the mouse.",
                ),
            );
            let Gestures {
                click,
                up,
                down,
                left,
                right,
            } = &mut **gestures;
            for (i, (label, one)) in [
                (tr("Senza muovere", "Without moving"), click),
                (tr("Verso l'alto", "Upwards"), up),
                (tr("Verso il basso", "Downwards"), down),
                (tr("A sinistra", "To the left"), left),
                (tr("A destra", "To the right"), right),
            ]
            .into_iter()
            .enumerate()
            {
                ui.add_space(6.0);
                ui.label(egui::RichText::new(label).strong());
                action(ui, tools, hosts, more.with(i), one, Level::Gesture);
            }
        }
        Action::Computer(host) => {
            let names: Vec<String> = computers(hosts);
            let options: Vec<(u8, &str)> = (0..)
                .zip(names.iter())
                .map(|(i, name)| (i, name.as_str()))
                .collect();
            choice(ui, more, host, &options);
            kit::note(
                ui,
                tr(
                    "Per tornare qui usa il tasto sotto il mouse.",
                    "To come back here use the button under the mouse.",
                ),
            );
        }
    }
}

/// "1 · DESKTOP", or that nothing is paired there.
pub fn computers(hosts: &[Host]) -> Vec<String> {
    let one = |(i, host): (usize, &Host)| {
        let name = match (host.paired, host.name.as_str()) {
            (false, _) => tr("non associato", "not paired"),
            (true, "") => tr("senza nome", "no name"),
            (true, name) => name,
        };
        format!("{} · {name}", i + 1)
    };
    if hosts.is_empty() {
        return (1..=3).map(|i: u8| i.to_string()).collect();
    }
    hosts.iter().enumerate().map(one).collect()
}

fn sequence(ui: &mut egui::Ui, tools: &mut Tools, hosts: &[Host], id: Id, steps: &mut Vec<Step>) {
    let (mut remove, mut up) = (None, None);
    let mut n = 0;
    for (i, step) in steps.iter_mut().enumerate() {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(format!("{}.", i + 1)).strong());
            if let Step::Wait(ms) = step {
                ui.label(tr("Attendi", "Wait"));
                let field = egui::DragValue::new(ms).range(10..=60_000).speed(10);
                ui.add(field.suffix(" ms"));
            }
            let words = tr("Sposta su", "Move up");
            if kit::icon_button(ui, Icon::ChevronUp, words, i > 0, false).clicked() {
                up = Some(i);
            }
            let words = tr("Togli", "Remove");
            if kit::icon_button(ui, Icon::Trash, words, true, false).clicked() {
                remove = Some(i);
            }
        });
        if let Step::Do(one) = step {
            action(ui, tools, hosts, id.with(i), one, Level::Simple);
        }
        n += 1;
    }
    if let Some(i) = up.filter(|i| *i > 0) {
        steps.swap(i, i - 1);
    }
    if let Some(i) = remove {
        steps.remove(i);
    }
    ui.add_space(6.0);
    ui.add_enabled_ui(n < 30, |ui| {
        ui.horizontal(|ui| {
            if ui.button(tr("Aggiungi azione", "Add action")).clicked() {
                steps.push(Step::Do(Action::Preset(Preset::default())));
            }
            if ui.button(tr("Aggiungi attesa", "Add wait")).clicked() {
                steps.push(Step::Wait(200));
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kind_makes_what_it_is() {
        for kind in Kind::ALL {
            assert_eq!(Kind::of(&kind.make()), kind);
        }
        assert!(!Kind::Gestures.fits(Level::Gesture));
        assert!(!Kind::Sequence.fits(Level::Simple) && Kind::Text.fits(Level::Simple));
    }
}
