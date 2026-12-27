//! The actions a key can have: their groups, names and signs. The signs are
//! those of the symbol typeface of Windows, read and not shipped.

use super::model::{Action, Alarm, Bright, Hold, Media, Mixer, Shortcut, Sound};
use hub_i18n::tr;

pub struct Item {
    it: &'static str,
    en: &'static str,
    pub glyph: u32,
    pub make: fn() -> Action,
}

pub struct Group {
    it: &'static str,
    en: &'static str,
    pub glyph: u32,
    pub items: &'static [Item],
}

impl Item {
    pub fn name(&self) -> &'static str {
        tr(self.it, self.en)
    }
}

impl Group {
    pub fn name(&self) -> &'static str {
        tr(self.it, self.en)
    }
}

const fn item(it: &'static str, en: &'static str, glyph: u32, make: fn() -> Action) -> Item {
    Item {
        it,
        en,
        glyph,
        make,
    }
}

pub static GROUPS: &[Group] = &[
    Group {
        it: "Azioni multiple",
        en: "Multi Action",
        glyph: 0xE81E,
        items: &[
            item("Azione multipla", "Multi Action", 0xE81E, || {
                Action::Multi { steps: Vec::new() }
            }),
            item(
                "Azione multipla alternata",
                "Multi Action Switch",
                0xE8AB,
                || Action::MultiSwitch {
                    steps: Default::default(),
                },
            ),
            item("Azione a caso", "Random Action", 0xE9CE, || {
                Action::Random { steps: Vec::new() }
            }),
            item("Logica del tasto", "Key Logic", 0xE7C9, || Action::Logic {
                steps: Default::default(),
            }),
        ],
    },
    Group {
        it: "Navigazione",
        en: "Navigation",
        glyph: 0xE8B7,
        items: &[
            item("Crea cartella", "Create Folder", 0xE8B7, || {
                Action::Folder { id: 0 }
            }),
            item("Cambia profilo", "Switch Profile", 0xE77B, || {
                Action::Profile { id: 0, page: None }
            }),
            item("Pagina precedente", "Previous Page", 0xE76B, || {
                Action::PreviousPage
            }),
            item("Pagina successiva", "Next Page", 0xE76C, || {
                Action::NextPage
            }),
            item("Vai alla pagina", "Go to Page", 0xE8AD, || {
                Action::GoToPage { page: 0 }
            }),
            item("Indicatore di pagina", "Page Indicator", 0xE7C3, || {
                Action::PageIndicator
            }),
        ],
    },
    Group {
        it: "Suoni",
        en: "Soundboard",
        glyph: 0xE8D6,
        items: &[
            item("Riproduci audio", "Play Audio", 0xE8D6, || {
                Action::PlayAudio(Sound {
                    fade_len: 2.0,
                    ..Sound::default()
                })
            }),
            item("Ferma audio", "Stop Audio", 0xE71A, || Action::StopAudio),
        ],
    },
    Group {
        it: "Stream Deck",
        en: "Stream Deck",
        glyph: 0xE80A,
        items: &[
            item("Timer", "Timer", 0xE916, || Action::Timer {
                seconds: 300,
                alarm: Alarm::Bell,
                file: String::new(),
            }),
            item("Luminosità", "Brightness", 0xE706, || Action::Brightness {
                to: Bright::Up,
            }),
            item("Sospendi", "Sleep", 0xE708, || Action::Sleep),
            item(
                "Mostra Stream Deck virtuale",
                "Toggle Virtual Stream Deck",
                0xE78B,
                || Action::VirtualDeck,
            ),
        ],
    },
    Group {
        it: "Sistema",
        en: "System",
        glyph: 0xE770,
        items: &[
            item("Sito web", "Website", 0xE774, || Action::Website {
                url: String::new(),
                browser: true,
            }),
            item("Scorciatoia alternata", "Hotkey Switch", 0xE8EE, || {
                Action::HotkeySwitch {
                    keys: Default::default(),
                }
            }),
            item("Scorciatoia da tastiera", "Hotkey", 0xE765, || {
                Action::Hotkey {
                    keys: vec![Shortcut::default()],
                }
            }),
            item("Apri", "Open", 0xE8E5, || Action::Open {
                path: String::new(),
                arguments: String::new(),
            }),
            item("Apri applicazione", "Open Application", 0xE71D, || {
                Action::OpenApp {
                    name: String::new(),
                    id: String::new(),
                    exe: String::new(),
                    front: true,
                    hold: Hold::None,
                }
            }),
            item("Chiudi", "Close", 0xE8BB, || Action::Close {
                path: String::new(),
                force: false,
            }),
            item("Testo", "Text", 0xE8D2, || Action::Text {
                text: String::new(),
                paste: false,
                enter: false,
            }),
            item("Multimedia", "Multimedia", 0xE768, || Action::Multimedia {
                key: Media::PlayPause,
            }),
        ],
    },
    Group {
        it: "Musica in ascolto",
        en: "Now playing",
        glyph: 0xE93C,
        items: &[
            item("Copertina", "Cover", 0xE93C, || Action::Cover),
            item("Casuale", "Shuffle", 0xE8B1, || Action::Shuffle),
            item("Ripeti", "Repeat", 0xE8EE, || Action::Repeat),
        ],
    },
    Group {
        it: "I tuoi dispositivi",
        en: "Your devices",
        glyph: 0xE772,
        items: &[
            item("Muto del GoXLR", "GoXLR mute", 0xE720, || {
                Action::MixerMute { what: Mixer::Mic }
            }),
            item("Usa le cuffie", "Use the headset", 0xE7F6, || {
                Action::HeadsetUse
            }),
            item(
                "Muto del microfono delle cuffie",
                "Headset microphone mute",
                0xE720,
                || Action::HeadsetMute,
            ),
        ],
    },
];

/// Those of plugins say their own names.
static PLUGIN: Item = item("Azione di un plugin", "Plugin action", 0xEA86, || {
    Action::Plugin(Default::default())
});
static BACK: Item = item("Torna indietro", "Parent Folder", 0xE72B, || Action::Back);
pub static DELAY: Item = item("Ritardo", "Delay", 0xE823, || Action::Delay { ms: 1000 });

/// Every action, those that are not in the list included.
pub fn all() -> impl Iterator<Item = &'static Item> {
    let listed = GROUPS.iter().flat_map(|g| g.items);
    listed.chain([&BACK, &DELAY, &PLUGIN])
}

impl Action {
    pub fn item(&self) -> &'static Item {
        let kind = std::mem::discriminant(self);
        all()
            .find(|i| std::mem::discriminant(&(i.make)()) == kind)
            .expect("every action is in the list")
    }

    pub fn name(&self) -> &str {
        match self {
            Action::Plugin(p) if !p.name.is_empty() => &p.name,
            _ => self.item().name(),
        }
    }

    /// The group it is listed in.
    pub fn group(&self) -> &str {
        let item = self.item();
        if let Action::Plugin(p) = self
            && !p.from.is_empty()
        {
            return &p.from;
        }
        let of = |g: &&Group| g.items.iter().any(|i| std::ptr::eq(i, item));
        let group = GROUPS.iter().find(of).unwrap_or(&GROUPS[1]);
        group.name()
    }

    /// It looks different after each press, or as the thing it acts on is.
    pub fn has_two_states(&self) -> bool {
        matches!(
            self,
            Action::MultiSwitch { .. }
                | Action::HotkeySwitch { .. }
                | Action::Shuffle
                | Action::Repeat
                | Action::MixerMute { .. }
                | Action::HeadsetUse
                | Action::HeadsetMute
        ) || matches!(
            self,
            Action::Multimedia {
                key: Media::PlayPause
            }
        )
    }

    /// What its states are, when it has more than one.
    pub fn state_names(&self) -> Vec<String> {
        let two = match self {
            Action::MixerMute { .. } | Action::HeadsetMute => {
                [tr("Attivo", "On"), tr("Muto", "Muted")]
            }
            Action::Multimedia { .. } => [tr("In pausa", "Paused"), tr("In ascolto", "Playing")],
            Action::Shuffle | Action::Repeat | Action::HeadsetUse => {
                [tr("Spento", "Off"), tr("Acceso", "On")]
            }
            _ => {
                let word = tr("Stato", "State");
                let all = 1..=self.states().max(2);
                return all.map(|i| format!("{word} {i}")).collect();
            }
        };
        two.map(str::to_owned).to_vec()
    }

    /// Its sign in the state `state`.
    pub fn glyph(&self, state: usize) -> u32 {
        match self {
            Action::Multimedia { key } => match key {
                Media::PlayPause if state == 1 => 0xE769,
                Media::PlayPause => 0xE768,
                Media::Previous => 0xE892,
                Media::Next => 0xE893,
                Media::Stop => 0xE71A,
                Media::Mute => 0xE74F,
                Media::VolumeUp => 0xE995,
                Media::VolumeDown => 0xE993,
            },
            Action::MixerMute { what: Mixer::Mic } | Action::HeadsetMute if state == 1 => 0xEC54,
            Action::MixerMute { what } if *what != Mixer::Mic => {
                if state == 1 {
                    0xE74F
                } else {
                    0xE767
                }
            }
            _ => self.item().glyph,
        }
    }

    /// May be a step of another action.
    pub fn is_step(&self) -> bool {
        if let Action::Plugin(p) = self {
            return p.in_multi;
        }
        !matches!(
            self,
            Action::Multi { .. }
                | Action::MultiSwitch { .. }
                | Action::Random { .. }
                | Action::Logic { .. }
                | Action::Folder { .. }
                | Action::Back
                | Action::PreviousPage
                | Action::NextPage
                | Action::GoToPage { .. }
                | Action::PageIndicator
                | Action::Cover
                | Action::Timer { .. }
        )
    }
}

/// Signs to choose from for a key of one's own.
pub const SIGNS: &[u32] = &[
    0xE80F, 0xE774, 0xE715, 0xE8BD, 0xE717, 0xE714, 0xE722, 0xE720, 0xEC54, 0xE767, 0xE74F, 0xE7F6,
    0xE768, 0xE769, 0xE71A, 0xE892, 0xE893, 0xE8B1, 0xE8EE, 0xE8D6, 0xE93C, 0xE7FC, 0xE765, 0xE962,
    0xE772, 0xE7F4, 0xE701, 0xE702, 0xE83F, 0xE7E8, 0xE708, 0xE706, 0xE713, 0xE90F, 0xE72E, 0xE785,
    0xE721, 0xE8B7, 0xE8E5, 0xE7C3, 0xE74D, 0xE70F, 0xE8C8, 0xE77F, 0xE74E, 0xE896, 0xE898, 0xE72C,
    0xE710, 0xE738, 0xE73E, 0xE711, 0xE734, 0xE735, 0xEB51, 0xEB52, 0xE8E1, 0xE76E, 0xE946, 0xE7BA,
    0xE787, 0xE823, 0xE916, 0xE707, 0xE753, 0xE719, 0xE7BF, 0xE77B, 0xE716, 0xE8F1, 0xE7BE, 0xE756,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_action_is_known_by_its_kind() {
        for i in all() {
            let action = (i.make)();
            assert!(std::ptr::eq(action.item(), i), "{}", i.en);
            assert!(!action.group().is_empty());
            assert!(action.glyph(0) != 0 && action.glyph(1) != 0);
        }
    }

    #[test]
    fn nothing_that_leads_away_is_a_step() {
        assert!((DELAY.make)().is_step());
        assert!(!Action::NextPage.is_step());
        assert!(!Action::Multi { steps: Vec::new() }.is_step());
        assert!(Action::Profile { id: 0, page: None }.is_step());
    }
}
