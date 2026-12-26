//! The GoXLR Mini's pages. Every control reads the settings by their place
//! and writes the new value there; the ranges are those of the board.

use super::keeper::{Action, Board};
use super::profiles::Kind;
use super::{Goxlr, lighting, mic_page, mixer_page, profiles_page, routing};
use crate::theme::palette;
use crate::ui_kit as kit;
use eframe::egui::{self, RichText};
use hub_goxlr::Program;
use hub_i18n::tr;
use serde_json::json;
use std::ops::RangeInclusive;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Mixer,
    Microphone,
    Routing,
    Lighting,
    Profiles,
}

/// What asks for 48 V.
enum Phantom {
    Type,
    Profile(String),
}

#[derive(Default)]
pub struct Pages {
    /// 48 V on the microphone input: a question waiting for its answer.
    ask_phantom: Option<Phantom>,
    profiles: profiles_page::ProfilesPage,
    lighting: lighting::Lighting,
    mixer: mixer_page::MixerPage,
}

pub(super) const FADERS: [&str; 4] = ["A", "B", "C", "D"];

pub(super) type Name = (&'static str, &'static str, &'static str);
pub(super) type Names = &'static [Name];

/// Utility's name, Italian, English.
pub(super) const CHANNELS: Names = &[
    ("Mic", "Microfono", "Microphone"),
    ("Chat", "Chat", "Chat"),
    ("Music", "Musica", "Music"),
    ("Game", "Gioco", "Game"),
    ("System", "Sistema", "System"),
    ("Console", "Console", "Console"),
    ("LineIn", "Line In", "Line In"),
    ("Sample", "Campioni", "Samples"),
    ("Headphones", "Cuffie", "Headphones"),
    ("MicMonitor", "Ascolto del microfono", "Mic monitor"),
    ("LineOut", "Line Out", "Line Out"),
];

/// What can be heard, in the order of the routing table.
pub(super) const INPUTS: Names = &[
    ("Microphone", "Microfono", "Microphone"),
    ("Chat", "Chat", "Chat"),
    ("Music", "Musica", "Music"),
    ("Game", "Gioco", "Game"),
    ("Console", "Console", "Console"),
    ("LineIn", "Line In", "Line In"),
    ("System", "Sistema", "System"),
    ("Samples", "Campioni", "Samples"),
];

/// Who can hear it.
pub(super) const OUTPUTS: Names = &[
    ("Headphones", "Cuffie", "Headphones"),
    ("BroadcastMix", "Stream Mix", "Stream Mix"),
    ("StreamMix2", "Stream Mix 2", "Stream Mix 2"),
    ("ChatMic", "Chat Mic", "Chat Mic"),
    ("Sampler", "Campionatore", "Sampler"),
    ("LineOut", "Line Out", "Line Out"),
];

pub(super) const MUTE: Names = &[
    ("All", "Silenzia tutto", "Mute everything"),
    ("ToStream", "Solo per lo stream", "Stream only"),
    ("ToVoiceChat", "Solo per la chat", "Voice chat only"),
    ("ToPhones", "Solo in cuffia", "Headphones only"),
    ("ToLineOut", "Solo su Line Out", "Line Out only"),
    ("ToStream2", "Solo per lo stream 2", "Stream 2 only"),
    ("ToStreams", "Per tutti gli stream", "All streams"),
];

/// 0..255 of the device as a percentage, and back.
pub(super) fn percent(volume: i64) -> i64 {
    (volume.clamp(0, 255) * 100 + 127) / 255
}

pub(super) fn volume(percent: i64) -> i64 {
    (percent.clamp(0, 100) * 255 + 50) / 100
}

pub(super) fn parse_colour(hex: &str) -> [u8; 3] {
    let n = u32::from_str_radix(hex, 16).unwrap_or_default();
    [(n >> 16) as u8, (n >> 8) as u8, n as u8]
}

impl Pages {
    /// The microphone profile chosen is waiting for this answer.
    pub fn ask_phantom(&mut self, profile: String) {
        self.ask_phantom = Some(Phantom::Profile(profile));
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, page: Page, g: &mut Goxlr) {
        let title = match page {
            Page::Mixer => "Mixer",
            Page::Microphone => tr("Microfono", "Microphone"),
            Page::Routing => tr("Instradamento", "Routing"),
            Page::Lighting => tr("Luci", "Lighting"),
            Page::Profiles => tr("Profili", "Profiles"),
        };
        kit::page_header(ui, title, Some(("GoXLR Mini", g.present())));
        egui::ScrollArea::vertical()
            .id_salt(("goxlr", page as u8))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let most = if matches!(page, Page::Lighting | Page::Mixer) {
                    1700.0
                } else {
                    1060.0
                };
                ui.set_max_width((ui.available_width() - 12.0).min(most));
                let Board::Ours { .. } = g.board else {
                    offer(ui, g);
                    return;
                };
                match page {
                    Page::Mixer => self.mixer.ui(ui, g),
                    Page::Microphone => match mic_page::ui(ui, g) {
                        Some("Condenser") => self.ask_phantom = Some(Phantom::Type),
                        Some(kind) => set_mic_type(g, kind),
                        None => {}
                    },
                    Page::Routing => routing::ui(ui, g),
                    Page::Lighting => self.lighting.ui(ui, g),
                    Page::Profiles => self.profiles.ui(ui, g),
                }
            });
        self.answer(ui, g);
    }

    /// The open question, over the page.
    fn answer(&mut self, ui: &mut egui::Ui, g: &mut Goxlr) {
        if self.ask_phantom.is_none() {
            return;
        }
        let answer = kit::confirm_dialog(
            ui,
            "goxlr-phantom",
            tr("Microfono a condensatore", "Condenser microphone"),
            tr(
                "Accende l'alimentazione a 48 V sull'ingresso XLR. Usala solo se il tuo microfono la richiede.",
                "Turns on 48 V power on the XLR input. Use it only if your microphone needs it.",
            ),
            tr("Attiva 48 V", "Turn on 48 V"),
        );
        if let Some(yes) = answer {
            match self.ask_phantom.take() {
                Some(Phantom::Type) if yes => set_mic_type(g, "Condenser"),
                Some(Phantom::Profile(name)) if yes => {
                    g.profile(
                        Kind::Mic,
                        Action::Use {
                            name,
                            phantom: true,
                        },
                    );
                }
                _ => {}
            }
        }
    }
}

/// In place of the pages while the board is not driven from here.
fn offer(ui: &mut egui::Ui, g: &mut Goxlr) {
    let Board::Free { other, saved } = g.board else {
        return;
    };
    let (title, text) = match (other, saved) {
        (Some(Program::Official), _) => (
            tr("GoXLR App è aperta", "GoXLR App is open"),
            tr(
                "Un solo programma alla volta può comandare la scheda: chiudi GoXLR App per usarla da qui.",
                "Only one program at a time can control the device: close GoXLR App to use it from here.",
            ),
        ),
        (Some(Program::Utility), false) => (
            tr("GoXLR Utility è aperto", "GoXLR Utility is open"),
            tr(
                "Un solo programma alla volta può comandare la scheda. Se continui, le impostazioni che usi ora vengono copiate qui e GoXLR Utility viene chiuso e non parte più con Windows.",
                "Only one program at a time can control the device. If you go on, the settings in use are copied here and GoXLR Utility is closed and no longer starts with Windows.",
            ),
        ),
        (Some(Program::Utility), true) => (
            tr("GoXLR Utility è aperto", "GoXLR Utility is open"),
            tr(
                "Un solo programma alla volta può comandare la scheda. Se continui, GoXLR Utility viene chiuso, non parte più con Windows e tornano le impostazioni che avevi qui.",
                "Only one program at a time can control the device. If you go on, GoXLR Utility is closed, no longer starts with Windows and the settings you had here come back.",
            ),
        ),
        (None, _) => (
            tr("Usa il GoXLR Mini da qui", "Use the GoXLR Mini from here"),
            tr(
                "Volumi, microfono, instradamento e luci si comandano da questa app, senza altri programmi.",
                "Volumes, microphone, routing and lighting are controlled from this app, with no other program.",
            ),
        ),
    };
    kit::panel(ui, |ui| {
        kit::section(ui, title, |ui| {
            ui.label(RichText::new(text).color(palette(ui).text_secondary));
        });
        if other != Some(Program::Official) {
            let label = if g.starting {
                tr("Un attimo…", "One moment…")
            } else {
                tr("Usa questa app", "Use this app")
            };
            if kit::primary_action(ui, !g.starting, label).clicked() {
                g.take_over();
            }
        }
    });
    kit::note(
        ui,
        tr(
            "I tasti della scheda funzionano finché questa app resta aperta, anche ridotta a icona.",
            "The device's buttons work as long as this app stays open, even minimised.",
        ),
    );
}

pub(super) fn label(names: Names, key: &str) -> &'static str {
    names
        .iter()
        .find(|(k, _, _)| *k == key)
        .map_or("", |(_, it, en)| tr(it, en))
}

/// Those of `names` that the firmware has, and the one in use.
pub(super) fn available(g: &Goxlr, names: Names, current: &str) -> Vec<Name> {
    let second = |key: &str| matches!(key, "StreamMix2" | "ToStream2" | "ToStreams");
    names
        .iter()
        .filter(|(key, _, _)| g.has_stream2() || !second(key) || *key == current)
        .copied()
        .collect()
}

/// Drop-down over `names`; the option chosen now, if it changed.
pub(super) fn choice(
    ui: &mut egui::Ui,
    id: &str,
    current: &str,
    names: &[Name],
) -> Option<&'static str> {
    let options: Vec<(&'static str, &str)> =
        names.iter().map(|(k, it, en)| (*k, tr(it, en))).collect();
    let mut value = names
        .iter()
        .find(|(k, _, _)| *k == current)
        .map_or("", |(k, _, _)| *k);
    kit::dropdown(ui, id, &mut value, &options).then_some(value)
}

/// Slider on the integer `at`, under its name.
pub(super) fn range(
    ui: &mut egui::Ui,
    g: &mut Goxlr,
    name: &str,
    at: &str,
    limits: RangeInclusive<i64>,
    unit: &str,
) {
    let mut v = g.number(at);
    ui.label(RichText::new(name).color(palette(ui).text_secondary));
    if wide_slider(ui, &mut v, limits, unit) {
        g.set(at, json!(v));
    }
    ui.add_space(4.0);
}

pub(super) use super::mixer_page::beside;

pub(super) fn wide_slider(
    ui: &mut egui::Ui,
    v: &mut i64,
    limits: RangeInclusive<i64>,
    unit: &str,
) -> bool {
    ui.scope(|ui| {
        ui.spacing_mut().slider_width = (ui.available_width() - 76.0).max(60.0);
        // Out of range on the device: shown as it is, not corrected.
        let slider = egui::Slider::new(v, limits)
            .suffix(unit)
            .clamping(egui::SliderClamping::Edits);
        kit::slider(ui, slider)
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .changed()
    })
    .inner
}

/// Two columns side by side, or one under the other in a narrow window.
/// `draw` gets `true` for the first.
pub(super) fn halves(
    ui: &mut egui::Ui,
    g: &mut Goxlr,
    mut draw: impl FnMut(&mut egui::Ui, &mut Goxlr, bool),
) {
    if ui.available_width() < 620.0 {
        draw(ui, g, true);
        draw(ui, g, false);
    } else {
        ui.columns(2, |c| {
            draw(&mut c[0], g, true);
            draw(&mut c[1], g, false);
        });
    }
}

// -------------------------------------------------------------- microphone

fn set_mic_type(g: &mut Goxlr, kind: &str) {
    g.set("/mic_status/mic_type", json!(kind));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_percentage_survives_the_round_trip() {
        for p in 0..=100 {
            assert_eq!(percent(volume(p)), p);
        }
        assert_eq!((volume(0), volume(100)), (0, 255));
        assert_eq!(percent(1), 0);
    }

    #[test]
    fn colours_are_read_as_the_utility_writes_them() {
        assert_eq!(parse_colour("FF00F6"), [0xFF, 0, 0xF6]);
        assert_eq!(parse_colour("?"), [0, 0, 0]);
    }
}
