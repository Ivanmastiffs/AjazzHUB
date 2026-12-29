//! What the buttons and the wheel do, for all programs and for each one, as
//! it is saved.

use crate::devices::elgato::stream_deck::model::{Media, Shortcut, choices};
use i18n::tr;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// The buttons whose work a program can take over. The other two always
/// click.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Button {
    Middle,
    Back,
    Forward,
    /// Under the wheel, on the metal: it changes the speed by itself.
    Top,
}

impl Button {
    pub const ALL: [Self; 4] = [Self::Middle, Self::Forward, Self::Back, Self::Top];

    /// Its number in the device.
    pub fn control(self) -> u16 {
        match self {
            Self::Middle => 0x52,
            Self::Back => 0x53,
            Self::Forward => 0x56,
            Self::Top => 0xFD,
        }
    }

    /// Its name on the pictures.
    pub fn id(self) -> &'static str {
        match self {
            Self::Middle => "Middle",
            Self::Back => "Back",
            Self::Forward => "Forward",
            Self::Top => "Top",
        }
    }

    /// What it does when nobody takes it over.
    pub fn usual(self) -> &'static str {
        match self {
            Self::Middle => tr("Clic centrale", "Middle click"),
            Self::Back => tr("Indietro", "Back"),
            Self::Forward => tr("Avanti", "Forward"),
            Self::Top => tr("Cambia velocità", "Changes the speed"),
        }
    }
}

choices! {
    Click {
        Left = "Clic sinistro" / "Left click",
        Right = "Clic destro" / "Right click",
        Middle = "Clic centrale" / "Middle click",
        Back = "Indietro" / "Back",
        Forward = "Avanti" / "Forward",
        Double = "Doppio clic" / "Double click",
    }
}

choices! {
    /// What Windows and most programs do with some keys.
    Preset {
        Copy = "Copia" / "Copy",
        Paste = "Incolla" / "Paste",
        Cut = "Taglia" / "Cut",
        Undo = "Annulla" / "Undo",
        Redo = "Ripeti" / "Redo",
        SelectAll = "Seleziona tutto" / "Select all",
        Find = "Trova" / "Find",
        Save = "Salva" / "Save",
        TaskView = "Visualizzazione attività" / "Task view",
        SwitchApp = "Cambia finestra" / "Switch window",
        ShowDesktop = "Mostra desktop" / "Show desktop",
        DesktopLeft = "Desktop a sinistra" / "Desktop on the left",
        DesktopRight = "Desktop a destra" / "Desktop on the right",
        Maximise = "Ingrandisci finestra" / "Maximise window",
        Minimise = "Riduci finestra" / "Minimise window",
        CloseWindow = "Chiudi finestra" / "Close window",
        NewTab = "Nuova scheda" / "New tab",
        CloseTab = "Chiudi scheda" / "Close tab",
        ReopenTab = "Riapri scheda" / "Reopen tab",
        Refresh = "Aggiorna pagina" / "Refresh",
        FullScreen = "Schermo intero" / "Full screen",
        ZoomIn = "Ingrandisci" / "Zoom in",
        ZoomOut = "Rimpicciolisci" / "Zoom out",
        ZoomReset = "Dimensione normale" / "Actual size",
        Snip = "Cattura una parte dello schermo" / "Screen snip",
        Screenshot = "Salva una schermata" / "Save a screenshot",
        Start = "Menu Start" / "Start menu",
        Search = "Cerca in Windows" / "Search Windows",
        Explorer = "Esplora file" / "File Explorer",
        Settings = "Impostazioni di Windows" / "Windows settings",
        Notifications = "Notifiche" / "Notifications",
        Emoji = "Emoji" / "Emoji",
        Dictation = "Dettatura" / "Dictation",
        Calculator = "Calcolatrice" / "Calculator",
        Lock = "Blocca il PC" / "Lock the PC",
    }
}

const CTRL: u8 = 1;
const SHIFT: u8 = 2;
const ALT: u8 = 4;
const WIN: u8 = 8;

impl Preset {
    /// The keys that do it; none for the lock, which no key can ask for.
    pub fn keys(self) -> Option<Shortcut> {
        let letter = u16::from;
        let (modifiers, key) = match self {
            Self::Copy => (CTRL, letter(b'C')),
            Self::Paste => (CTRL, letter(b'V')),
            Self::Cut => (CTRL, letter(b'X')),
            Self::Undo => (CTRL, letter(b'Z')),
            Self::Redo => (CTRL, letter(b'Y')),
            Self::SelectAll => (CTRL, letter(b'A')),
            Self::Find => (CTRL, letter(b'F')),
            Self::Save => (CTRL, letter(b'S')),
            Self::TaskView => (WIN, 0x09),
            Self::SwitchApp => (ALT, 0x09),
            Self::ShowDesktop => (WIN, letter(b'D')),
            Self::DesktopLeft => (CTRL | WIN, 0x25),
            Self::DesktopRight => (CTRL | WIN, 0x27),
            Self::Maximise => (WIN, 0x26),
            Self::Minimise => (WIN, 0x28),
            Self::CloseWindow => (ALT, 0x73),
            Self::NewTab => (CTRL, letter(b'T')),
            Self::CloseTab => (CTRL, letter(b'W')),
            Self::ReopenTab => (CTRL | SHIFT, letter(b'T')),
            Self::Refresh => (0, 0x74),
            Self::FullScreen => (0, 0x7A),
            Self::ZoomIn => (CTRL, 0xBB),
            Self::ZoomOut => (CTRL, 0xBD),
            Self::ZoomReset => (CTRL, letter(b'0')),
            Self::Snip => (WIN | SHIFT, letter(b'S')),
            Self::Screenshot => (WIN, 0x2C),
            Self::Start => (WIN, 0),
            Self::Search => (WIN, letter(b'S')),
            Self::Explorer => (WIN, letter(b'E')),
            Self::Settings => (WIN, letter(b'I')),
            Self::Notifications => (WIN, letter(b'N')),
            Self::Emoji => (WIN, 0xBE),
            Self::Dictation => (WIN, letter(b'H')),
            Self::Calculator => (0, 0xB7),
            Self::Lock => return None,
        };
        Some(Shortcut { modifiers, key })
    }
}

choices! {
    Sideways {
        Left = "A sinistra" / "Left",
        Right = "A destra" / "Right",
    }
}

choices! {
    Speed {
        Swap = "Passa all'altra velocità" / "Switch to the other speed",
        Up = "Più veloce" / "Faster",
        Down = "Più lento" / "Slower",
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub enum Action {
    /// Left to the mouse.
    #[default]
    Usual,
    Nothing,
    Click(Click),
    Preset(Preset),
    Media(Media),
    Keys(Shortcut),
    Scroll(Sideways),
    Speed(Speed),
    App {
        id: String,
        name: String,
        exe: String,
    },
    File(String),
    Website(String),
    Text(String),
    Sequence(Vec<Step>),
    Gestures(Box<Gestures>),
    /// Shows the quick actions at the pointer.
    Panel,
    /// To another computer, by its place in the mouse.
    Computer(u8),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Step {
    Do(Action),
    /// Milliseconds.
    Wait(u32),
}

/// What holding a button and moving does; `click`: without moving.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Gestures {
    pub click: Action,
    pub up: Action,
    pub down: Action,
    pub left: Action,
    pub right: Action,
}

impl Default for Gestures {
    fn default() -> Self {
        Self {
            click: Action::Preset(Preset::TaskView),
            up: Action::Preset(Preset::Maximise),
            down: Action::Preset(Preset::ShowDesktop),
            left: Action::Preset(Preset::DesktopLeft),
            right: Action::Preset(Preset::DesktopRight),
        }
    }
}

impl Gestures {
    /// The one for a movement (right, down) long enough.
    pub fn towards(&self, x: i32, y: i32) -> &Action {
        match (x.abs() > y.abs(), x > 0, y > 0) {
            (true, true, _) => &self.right,
            (true, false, _) => &self.left,
            (false, _, true) => &self.down,
            (false, _, false) => &self.up,
        }
    }
}

impl Action {
    /// Goes on for as long as the button is held or the hand moves.
    pub fn repeats(&self) -> bool {
        matches!(
            self,
            Self::Media(Media::VolumeUp | Media::VolumeDown)
                | Self::Preset(Preset::ZoomIn | Preset::ZoomOut)
                | Self::Scroll(_)
        )
    }

    pub fn is_usual(&self) -> bool {
        *self == Self::Usual
    }

    /// In a few words.
    pub fn summary(&self) -> String {
        use crate::devices::elgato::stream_deck::pc;
        let or = |text: &str, empty: &str| {
            let text = if text.is_empty() { empty } else { text };
            text.chars().take(40).collect::<String>()
        };
        let file = |path: &str| {
            let name = Path::new(path).file_name();
            name.map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        match self {
            Self::Usual => tr("Come in origine", "As usual").into(),
            Self::Nothing => tr("Niente", "Nothing").into(),
            Self::Click(c) => c.label().into(),
            Self::Preset(p) => p.label().into(),
            Self::Media(m) => m.label().into(),
            Self::Keys(k) => or(
                &pc::shortcut_name(*k),
                tr("Scorciatoia da scegliere", "Shortcut to choose"),
            ),
            Self::Scroll(Sideways::Left) => tr("Scorri a sinistra", "Scroll left").into(),
            Self::Scroll(Sideways::Right) => tr("Scorri a destra", "Scroll right").into(),
            Self::Speed(s) => s.label().into(),
            Self::App { name, .. } => or(name, tr("App da scegliere", "App to choose")),
            Self::File(path) => or(&file(path), tr("File da scegliere", "File to choose")),
            Self::Website(url) => or(url, tr("Sito da scrivere", "Website to write")),
            Self::Text(text) => or(text, tr("Testo da scrivere", "Text to write")),
            Self::Sequence(steps) => tr!("Sequenza · {}", "Sequence · {}", steps.len()),
            Self::Gestures(_) => tr("Gesti", "Gestures").into(),
            Self::Panel => tr("Azioni rapide", "Quick actions").into(),
            Self::Computer(n) => tr!("Vai al computer {}", "Go to computer {}", n + 1),
        }
    }
}

/// How the mouse is with a program.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Setup {
    pub middle: Action,
    pub back: Action,
    pub forward: Action,
    pub top: Action,
    /// Speed of the pointer; `None`: the one the mouse has.
    pub dpi: Option<u16>,
    /// The one [`Speed::Swap`] goes to.
    pub other_dpi: u16,
    pub inverted: bool,
    /// Of the scrolling, in percent.
    pub scroll: u16,
    pub smooth: bool,
}

pub const SCROLL: std::ops::RangeInclusive<u16> = 25..=400;

impl Default for Setup {
    fn default() -> Self {
        Self {
            middle: Action::Usual,
            back: Action::Usual,
            forward: Action::Usual,
            top: Action::Usual,
            dpi: None,
            other_dpi: 400,
            inverted: false,
            scroll: 100,
            smooth: false,
        }
    }
}

impl Setup {
    /// Buttons that do something else than out of the box.
    pub fn changed(&self) -> usize {
        let changed = |b: &&Button| !self.action(**b).is_usual();
        Button::ALL.iter().filter(changed).count()
    }

    /// What a button does now, in words.
    pub fn summary(&self, button: Button) -> String {
        let action = self.action(button);
        if action.is_usual() {
            button.usual().to_owned()
        } else {
            action.summary()
        }
    }

    pub fn action(&self, button: Button) -> &Action {
        match button {
            Button::Middle => &self.middle,
            Button::Back => &self.back,
            Button::Forward => &self.forward,
            Button::Top => &self.top,
        }
    }

    pub fn action_mut(&mut self, button: Button) -> &mut Action {
        match button {
            Button::Middle => &mut self.middle,
            Button::Back => &mut self.back,
            Button::Forward => &mut self.forward,
            Button::Top => &mut self.top,
        }
    }

    /// Whether the presses of a button have to come here, and the movements.
    pub fn diverted(&self, button: Button) -> (bool, bool) {
        let action = self.action(button);
        let moves = matches!(action, Action::Gestures(_));
        (!action.is_usual(), moves)
    }

    /// Whether the turns of the wheel have to.
    pub fn takes_wheel(&self) -> bool {
        self.inverted || self.smooth || self.scroll != 100
    }

    /// The wheel scrolls as Windows says again.
    pub fn usual_wheel(&mut self) {
        (self.inverted, self.smooth, self.scroll) = (false, false, 100);
    }
}

/// A program with a setup of its own.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Program {
    pub name: String,
    pub exe: String,
    pub setup: Setup,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// The mouse is left alone otherwise.
    pub enabled: bool,
    pub all: Setup,
    pub programs: Vec<Program>,
    /// The quick actions.
    pub panel: Vec<Action>,
    pub battery_notices: bool,
}

/// Places in the panel of the quick actions.
pub const PANEL: usize = 8;

impl Default for Config {
    fn default() -> Self {
        Self {
            enabled: true,
            all: Setup::default(),
            programs: Vec::new(),
            panel: [
                Action::Preset(Preset::Copy),
                Action::Preset(Preset::Paste),
                Action::Preset(Preset::Snip),
                Action::Media(Media::Previous),
                Action::Media(Media::PlayPause),
                Action::Media(Media::Next),
                Action::Preset(Preset::ShowDesktop),
                Action::Preset(Preset::Lock),
            ]
            .to_vec(),
            battery_notices: true,
        }
    }
}

impl Config {
    /// The setup for the program in front.
    pub fn for_program(&self, exe: Option<&str>) -> &Setup {
        let own =
            |p: &&Program| exe.is_some_and(|e| !e.is_empty() && p.exe.eq_ignore_ascii_case(e));
        self.programs
            .iter()
            .find(own)
            .map_or(&self.all, |p| &p.setup)
    }

    pub fn from_text(text: &str) -> Result<Self, serde_json::Error> {
        let mut config: Self = serde_json::from_str(text)?;
        config.mend();
        Ok(config)
    }

    /// What the rest counts on, whatever was in the file.
    fn mend(&mut self) {
        self.panel.resize(PANEL, Action::Nothing);
        self.panel.iter_mut().for_each(only_simple);
        let programs = self.programs.iter_mut().map(|p| &mut p.setup);
        for setup in programs.chain([&mut self.all]) {
            setup.scroll = setup.scroll.clamp(*SCROLL.start(), *SCROLL.end());
            for button in Button::ALL {
                match setup.action_mut(button) {
                    Action::Gestures(g) => {
                        let g = &mut **g;
                        for a in [
                            &mut g.click,
                            &mut g.up,
                            &mut g.down,
                            &mut g.left,
                            &mut g.right,
                        ] {
                            if matches!(a, Action::Gestures(_)) {
                                *a = Action::Nothing;
                            }
                            mend_steps(a);
                        }
                    }
                    a => mend_steps(a),
                }
            }
        }
    }

    pub fn load(file: &Path) -> Self {
        let Ok(text) = std::fs::read_to_string(file) else {
            return Self::default();
        };
        Self::from_text(&text).unwrap_or_else(|e| {
            tracing::warn!(error = %e, "mx vertical settings put aside");
            let _ = std::fs::rename(file, file.with_extension("json.invalid"));
            Self::default()
        })
    }

    pub fn save(&self, file: &Path) -> std::io::Result<()> {
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let part = file.with_extension("json.tmp");
        std::fs::write(&part, serde_json::to_string_pretty(self)?)?;
        std::fs::rename(part, file)
    }
}

/// No action within itself without end.
fn mend_steps(action: &mut Action) {
    if let Action::Sequence(steps) = action {
        for step in steps {
            if let Step::Do(a) = step {
                only_simple(a);
            }
        }
    }
}

/// Those a step or a place of the panel can have.
pub fn is_simple(action: &Action) -> bool {
    !matches!(
        action,
        Action::Usual
            | Action::Sequence(_)
            | Action::Gestures(_)
            | Action::Panel
            | Action::Speed(_)
            | Action::Computer(_)
    )
}

fn only_simple(action: &mut Action) {
    if !is_simple(action) {
        *action = Action::Nothing;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_mouse_is_left_alone() {
        let config = Config::default();
        assert!(
            Button::ALL
                .iter()
                .all(|b| config.all.diverted(*b) == (false, false))
        );
        assert!(!config.all.takes_wheel() && config.all.dpi.is_none());
        let mut fast = Setup {
            scroll: 200,
            smooth: true,
            ..Setup::default()
        };
        assert!(fast.takes_wheel());
        fast.usual_wheel();
        assert_eq!(fast, Setup::default());
    }

    #[test]
    fn a_program_has_its_own_setup() {
        let mut config = Config::default();
        let setup = Setup {
            inverted: true,
            ..Setup::default()
        };
        config.programs.push(Program {
            name: "A".into(),
            exe: r"C:\A.exe".into(),
            setup,
        });
        assert!(config.for_program(Some(r"c:\a.EXE")).inverted);
        assert!(!config.for_program(Some(r"C:\B.exe")).inverted);
        assert!(!config.for_program(None).inverted);
    }

    #[test]
    fn it_is_saved_and_mended() {
        let mut config = Config::default();
        let within = Action::Sequence(vec![Step::Do(Action::Panel), Step::Wait(5)]);
        config.all.back = Action::Gestures(Box::new(Gestures {
            up: Action::Gestures(Box::default()),
            left: within,
            ..Gestures::default()
        }));
        config.all.scroll = 9000;
        config.panel = vec![Action::Panel];
        let text = serde_json::to_string(&config).unwrap();
        let back = Config::from_text(&text).unwrap();
        let Action::Gestures(g) = &back.all.back else {
            panic!("gestures");
        };
        assert_eq!(g.up, Action::Nothing);
        let steps = vec![Step::Do(Action::Nothing), Step::Wait(5)];
        assert_eq!(g.left, Action::Sequence(steps));
        assert_eq!(g.right, Action::Preset(Preset::DesktopRight));
        assert_eq!(back.all.scroll, 400);
        assert_eq!(back.panel, vec![Action::Nothing; PANEL]);
        let again = serde_json::to_string(&back).unwrap();
        assert_eq!(Config::from_text(&again).unwrap(), back);
        assert_eq!(Config::from_text("{}").unwrap(), Config::default());
    }

    #[test]
    fn the_longer_side_of_a_movement_counts() {
        let g = Gestures::default();
        assert_eq!(g.towards(50, -20), &g.right);
        assert_eq!(g.towards(-50, 20), &g.left);
        assert_eq!(g.towards(5, -60), &g.up);
        assert_eq!(g.towards(5, 60), &g.down);
    }

    #[test]
    fn every_preset_but_the_lock_has_keys() {
        for p in Preset::ALL {
            assert_eq!(p.keys().is_none(), *p == Preset::Lock);
        }
    }
}
