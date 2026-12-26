//! The GoXLR Mini's pages. Every control reads the settings by their place
//! and writes the new value there; the ranges are those of the board.

use super::keeper::{Action, Board};
use super::profiles::Kind;
use super::utility_look::{BETWEEN, EDGE, GAP, PANEL_HEIGHT, Sheet, VOLUME};
use super::{Goxlr, lighting, picture, profiles_page, routing, utility};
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
    Settings,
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
}

pub(super) const FADERS: [&str; 4] = ["A", "B", "C", "D"];

type Name = (&'static str, &'static str, &'static str);
type Names = &'static [Name];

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

/// Names and order of GoXLR Utility.
pub(super) const INPUTS: Names = &[
    ("Microphone", "Mic", "Mic"),
    ("Chat", "Chat", "Chat"),
    ("Music", "Musica", "Music"),
    ("Game", "Gioco", "Game"),
    ("Console", "Console", "Console"),
    ("LineIn", "Line In", "Line In"),
    ("System", "Sistema", "System"),
    ("Samples", "Campioni", "Samples"),
];

pub(super) const OUTPUTS: Names = &[
    ("Headphones", "Cuffie", "Headphones"),
    ("BroadcastMix", "Mix Diretta", "Stream Mix"),
    ("StreamMix2", "Mix Diretta 2", "Stream Mix 2"),
    ("ChatMic", "Mic Chat", "Chat Mic"),
    ("Sampler", "Campionatore", "Sampler"),
    ("LineOut", "Line Out", "Line Out"),
];
const MUTE: Names = &[
    ("All", "Silenzia tutto", "Mute everything"),
    ("ToStream", "Solo per lo stream", "Stream only"),
    ("ToVoiceChat", "Solo per la chat", "Voice chat only"),
    ("ToPhones", "Solo in cuffia", "Headphones only"),
    ("ToLineOut", "Solo su Line Out", "Line Out only"),
    ("ToStream2", "Solo per lo stream 2", "Stream 2 only"),
    ("ToStreams", "Per tutti gli stream", "All streams"),
];

const MIC_TYPES: Names = &[
    ("Dynamic", "Dinamico (XLR)", "Dynamic (XLR)"),
    (
        "Condenser",
        "Condensatore (XLR, 48 V)",
        "Condenser (XLR, 48 V)",
    ),
    ("Jack", "Jack 3,5 mm", "3.5 mm jack"),
];

const EQ: [(&str, &str); 6] = [
    ("Equalizer90Hz", "90 Hz"),
    ("Equalizer250Hz", "250 Hz"),
    ("Equalizer500Hz", "500 Hz"),
    ("Equalizer1KHz", "1 kHz"),
    ("Equalizer3KHz", "3 kHz"),
    ("Equalizer8KHz", "8 kHz"),
];

/// The utility sends and takes these as the place in the list.
const GATE_TIMES: [u16; 46] = [
    10, 20, 30, 40, 50, 60, 70, 80, 90, 100, 110, 120, 130, 140, 150, 160, 170, 180, 190, 200, 250,
    300, 350, 400, 450, 500, 550, 600, 650, 700, 750, 800, 850, 900, 950, 1000, 1100, 1200, 1300,
    1400, 1500, 1600, 1700, 1800, 1900, 2000,
];
const RATIOS: [&str; 15] = [
    "1:1", "1.1:1", "1.2:1", "1.4:1", "1.6:1", "1.8:1", "2:1", "2.5:1", "3.2:1", "4:1", "5.6:1",
    "8:1", "16:1", "32:1", "64:1",
];
const COMP_ATTACK: [u16; 20] = [
    0, 2, 3, 4, 5, 6, 7, 8, 9, 10, 12, 14, 16, 18, 20, 23, 26, 30, 35, 40,
];
const COMP_RELEASE: [u16; 20] = [
    0, 15, 25, 35, 45, 55, 65, 75, 85, 100, 115, 140, 170, 230, 340, 680, 1000, 1500, 2000, 3000,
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
            Page::Settings => tr("Impostazioni", "Settings"),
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
                    Page::Mixer => mixer(ui, g),
                    Page::Microphone => self.microphone(ui, g),
                    Page::Routing => routing::ui(ui, g),
                    Page::Lighting => self.lighting.ui(ui, g),
                    Page::Profiles => self.profiles.ui(ui, g),
                    Page::Settings => settings(ui, g),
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

    fn microphone(&mut self, ui: &mut egui::Ui, g: &mut Goxlr) {
        halves(ui, g, |ui, g, left| {
            if left {
                kit::panel(ui, |ui| {
                    kit::section(ui, tr("Ingresso", "Input"), |ui| {
                        let current = g.text("/mic_status/mic_type").to_owned();
                        let chosen = kit::with_label(ui, tr("Tipo", "Type"), |ui| {
                            choice(ui, "goxlr-mic-type", &current, MIC_TYPES)
                        });
                        match chosen {
                            Some("Condenser") => self.ask_phantom = Some(Phantom::Type),
                            Some(kind) => set_mic_type(g, kind),
                            None => {}
                        }
                        let at = format!("/mic_status/mic_gains/{current}");
                        range(ui, g, tr("Guadagno", "Gain"), &at, 0..=72, " dB");
                    });
                    kit::section(ui, tr("Riduzione delle sibilanti", "De-esser"), |ui| {
                        range(
                            ui,
                            g,
                            tr("Intensità", "Amount"),
                            "/levels/deess",
                            0..=100,
                            "%",
                        );
                    });
                });
                kit::panel(ui, |ui| {
                    kit::section(ui, tr("Equalizzatore", "Equaliser"), |ui| {
                        for (key, label) in EQ {
                            let at = format!("/mic_status/equaliser_mini/gain/{key}");
                            range(ui, g, label, &at, -9..=9, " dB");
                        }
                    });
                });
            } else {
                kit::panel(ui, |ui| gate(ui, g));
                kit::panel(ui, |ui| compressor(ui, g));
            }
        });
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
                "Un solo programma alla volta può comandare la scheda. Se continui, le impostazioni che usi ora vengono copiate qui e GoXLR Utility viene chiuso.",
                "Only one program at a time can control the device. If you go on, the settings in use are copied here and GoXLR Utility is closed.",
            ),
        ),
        (Some(Program::Utility), true) => (
            tr("GoXLR Utility è aperto", "GoXLR Utility is open"),
            tr(
                "Un solo programma alla volta può comandare la scheda. Se continui, GoXLR Utility viene chiuso e tornano le impostazioni che avevi qui.",
                "Only one program at a time can control the device. If you go on, GoXLR Utility is closed and the settings you had here come back.",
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
fn choice(ui: &mut egui::Ui, id: &str, current: &str, names: &[Name]) -> Option<&'static str> {
    let options: Vec<(&'static str, &str)> =
        names.iter().map(|(k, it, en)| (*k, tr(it, en))).collect();
    let mut value = names
        .iter()
        .find(|(k, _, _)| *k == current)
        .map_or("", |(k, _, _)| *k);
    kit::dropdown(ui, id, &mut value, &options).then_some(value)
}

/// Slider on the integer `at`, under its name.
fn range(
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

fn wide_slider(ui: &mut egui::Ui, v: &mut i64, limits: RangeInclusive<i64>, unit: &str) -> bool {
    ui.scope(|ui| {
        ui.spacing_mut().slider_width = (ui.available_width() - 76.0).max(60.0);
        // Out of range on the device: shown as it is, not corrected.
        let slider = egui::Slider::new(v, limits)
            .suffix(unit)
            .clamping(egui::SliderClamping::Edits);
        kit::slider(ui, slider).changed()
    })
    .inner
}

/// Drop-down of a value kept as its place in `labels`.
fn listed(ui: &mut egui::Ui, g: &mut Goxlr, name: &str, at: &str, labels: &[String]) {
    let mut v = g.number(at);
    let options: Vec<(i64, &str)> = (0..).zip(labels.iter().map(String::as_str)).collect();
    if kit::with_label(ui, name, |ui| kit::dropdown(ui, at, &mut v, &options)) {
        g.set(at, json!(v));
    }
}

fn milliseconds(times: &[u16]) -> Vec<String> {
    times.iter().map(|t| format!("{t} ms")).collect()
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

// ------------------------------------------------------------------- mixer

/// Names and order of GoXLR Utility.
const INPUT_VOLUMES: Names = &[
    ("Mic", "Mic", "Microphone"),
    ("Chat", "Chat Vocale", "Voice Chat"),
    ("Music", "Musica", "Music"),
    ("Game", "Gioco", "Game"),
    ("Console", "Console", "Console"),
    ("LineIn", "Line In", "Line In"),
    ("System", "Sistema", "System"),
    ("Sample", "Campioni", "Samples"),
];
const OUTPUT_VOLUMES: Names = &[
    ("LineOut", "Line Out", "Line Out"),
    ("Headphones", "Cuffie", "Headphones"),
    ("MicMonitor", "Monitor Mic", "Mic Monitor"),
];

/// As in GoXLR Utility: the board above, every volume below.
fn mixer(ui: &mut egui::Ui, g: &mut Goxlr) {
    // The words under the panels, and the space around them.
    const MORE: f32 = 80.0;
    let space = ui.available_size();
    let height = (space.y - PANEL_HEIGHT - MORE).clamp(240.0, 620.0);
    let board = picture::fit(egui::vec2(space.x, height));
    ui.vertical_centered(|ui| picture::ui(ui, g, board));
    ui.add_space(12.0);
    let groups = [
        (tr("Ingressi", "Inputs"), INPUT_VOLUMES),
        (tr("Uscite", "Outputs"), OUTPUT_VOLUMES),
    ];
    let width = |names: Names| names.len() as f32 * (VOLUME + GAP) - GAP + 2.0 * EDGE;
    let whole = width(INPUT_VOLUMES) + BETWEEN + width(OUTPUT_VOLUMES);
    let mut sheet = Sheet::new(ui, egui::vec2(whole, PANEL_HEIGHT));
    let mut left = 0.0;
    for (title, names) in groups {
        sheet.panel(left, 0.0, width(names), title);
        for (i, (channel, it, en)) in names.iter().enumerate() {
            let x = left + EDGE + i as f32 * (VOLUME + GAP);
            let at = format!("/levels/volumes/{channel}");
            if let Some(new) = sheet.volume(x, channel, tr(it, en), g.number(&at)) {
                g.set(&at, json!(new));
            }
        }
        left += width(names) + BETWEEN;
    }
    ui.vertical_centered(|ui| {
        kit::note(
            ui,
            tr(
                "I cursori del GoXLR Mini non hanno il motore: se cambi il volume da qui, quello sulla scheda resta fermo e riprende il controllo quando lo riporti a quel punto.",
                "The GoXLR Mini's faders have no motor: when you change a volume here, the one on the device stays put and takes over again once you move it to that point.",
            ),
        );
    });
}
// -------------------------------------------------------------- microphone

fn set_mic_type(g: &mut Goxlr, kind: &str) {
    g.set("/mic_status/mic_type", json!(kind));
}

fn gate(ui: &mut egui::Ui, g: &mut Goxlr) {
    const AT: &str = "/mic_status/noise_gate";
    kit::section(ui, tr("Riduzione del rumore", "Noise gate"), |ui| {
        let at = format!("{AT}/enabled");
        let mut on = g.on(&at);
        if kit::with_label(ui, tr("Attiva", "On"), |ui| {
            kit::toggle(ui, &mut on).changed()
        }) {
            g.set(&at, json!(on));
        }
        range(
            ui,
            g,
            tr("Soglia", "Threshold"),
            &format!("{AT}/threshold"),
            -59..=0,
            " dB",
        );
        range(
            ui,
            g,
            tr("Attenuazione", "Attenuation"),
            &format!("{AT}/attenuation"),
            0..=100,
            "%",
        );
        let times = milliseconds(&GATE_TIMES);
        listed(
            ui,
            g,
            tr("Attacco", "Attack"),
            &format!("{AT}/attack"),
            &times,
        );
        listed(
            ui,
            g,
            tr("Rilascio", "Release"),
            &format!("{AT}/release"),
            &times,
        );
    });
}

fn compressor(ui: &mut egui::Ui, g: &mut Goxlr) {
    const AT: &str = "/mic_status/compressor";
    kit::section(ui, tr("Compressore", "Compressor"), |ui| {
        range(
            ui,
            g,
            tr("Soglia", "Threshold"),
            &format!("{AT}/threshold"),
            -40..=0,
            " dB",
        );
        range(
            ui,
            g,
            tr("Guadagno in uscita", "Make-up gain"),
            &format!("{AT}/makeup_gain"),
            -6..=24,
            " dB",
        );
        listed(
            ui,
            g,
            tr("Rapporto", "Ratio"),
            &format!("{AT}/ratio"),
            &RATIOS.map(str::to_owned),
        );
        listed(
            ui,
            g,
            tr("Attacco", "Attack"),
            &format!("{AT}/attack"),
            &milliseconds(&COMP_ATTACK),
        );
        listed(
            ui,
            g,
            tr("Rilascio", "Release"),
            &format!("{AT}/release"),
            &milliseconds(&COMP_RELEASE),
        );
    });
}

// ---------------------------------------------------------------- settings

fn settings(ui: &mut egui::Ui, g: &mut Goxlr) {
    kit::panel(ui, |ui| {
        kit::section(
            ui,
            tr("Tasto muto del microfono", "Mic mute button"),
            |ui| {
                let mut hold = !g.on("/cough_button/is_toggle");
                kit::setting_row(
                    ui,
                    tr("Solo finché lo tieni premuto", "Only while held"),
                    tr(
                        "Spento: un tocco silenzia, un altro riattiva.",
                        "Off: one press mutes, another unmutes.",
                    ),
                    |ui| {
                        if kit::toggle(ui, &mut hold).changed() {
                            g.set("/cough_button/is_toggle", json!(!hold));
                        }
                    },
                );
                let kind = g.text("/cough_button/mute_type").to_owned();
                kit::setting_row(ui, tr("Agisce", "Acts"), "", |ui| {
                    if let Some(new) = choice(ui, "goxlr-cough", &kind, &available(g, MUTE, &kind))
                    {
                        g.set("/cough_button/mute_type", json!(new));
                    }
                });
            },
        );
        kit::section(
            ui,
            tr("Tasti muto dei cursori", "Fader mute buttons"),
            |ui| {
                for fader in FADERS {
                    let at = format!("/fader_status/{fader}");
                    let channel = label(CHANNELS, g.text(&format!("{at}/channel")));
                    let at = format!("{at}/mute_type");
                    let kind = g.text(&at).to_owned();
                    kit::setting_row(ui, channel, "", |ui| {
                        let names = available(g, MUTE, &kind);
                        let id = format!("goxlr-mute-{fader}");
                        if let Some(new) = choice(ui, &id, &kind, &names) {
                            g.set(&at, json!(new));
                        }
                    });
                }
            },
        );
        kit::section(ui, tr("Tasto censura", "Bleep button"), |ui| {
            range(
                ui,
                g,
                tr("Volume del suono", "Sound volume"),
                "/levels/bleep",
                -34..=0,
                " dB",
            );
        });
        kit::section(ui, tr("Comportamento", "Behaviour"), |ui| {
            let monitor = g.text("/levels/output_monitor").to_owned();
            kit::setting_row(
                ui,
                tr("Ascolta in cuffia", "Listen on the headphones"),
                tr(
                    "Per sentire quello che sentono gli altri.",
                    "To hear what the others hear.",
                ),
                |ui| {
                    if let Some(new) = choice(
                        ui,
                        "goxlr-monitor",
                        &monitor,
                        &available(g, OUTPUTS, &monitor),
                    ) {
                        g.set("/levels/output_monitor", json!(new));
                    }
                },
            );
            switch(
                ui,
                g,
                tr(
                    "Il muto della chat vale anche per il microfono",
                    "Muting to voice chat also mutes the chat mic",
                ),
                "/settings/vc_mute_also_mute_cm",
            );
        });
        // Only where GoXLR Utility starts, or did, with Windows.
        if let Some(mut on) = utility::starts_with_windows(&g.folder) {
            kit::section(ui, tr("Avvio", "Start-up"), |ui| {
                kit::setting_row(
                    ui,
                    tr(
                        "Avvia GoXLR Utility con Windows",
                        "Start GoXLR Utility with Windows",
                    ),
                    tr(
                        "Quando è aperto, la scheda la comanda lui e non questa app.",
                        "While it is open, it controls the device and this app does not.",
                    ),
                    |ui| {
                        if kit::toggle(ui, &mut on).changed()
                            && let Err(e) = utility::start_with_windows(&g.folder, on)
                        {
                            tracing::warn!(error = %e, "GoXLR Utility start-up not changed");
                            g.trouble = Some(tr!(
                                "avvio di GoXLR Utility non cambiato ({e})",
                                "GoXLR Utility start-up not changed ({e})"
                            ));
                        }
                    },
                );
            });
        }
    });
    kit::note(
        ui,
        tr(
            "Le modifiche restano salvate in questa app. Il firmware della scheda si aggiorna solo con GoXLR Utility.",
            "Changes are kept in this app. The device's firmware is updated only with GoXLR Utility.",
        ),
    );
}

fn switch(ui: &mut egui::Ui, g: &mut Goxlr, name: &str, at: &str) {
    let mut on = g.on(at);
    kit::setting_row(ui, name, "", |ui| {
        if kit::toggle(ui, &mut on).changed() {
            g.set(at, json!(on));
        }
    });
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

    /// Every volume of the page is moved by a click on its own slider.
    #[test]
    fn every_volume_has_its_slider() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let mut g = Goxlr::with(super::super::keeper::Worker::idle());
        g.adopt(
            0,
            Board::Ours { stream2: false },
            Some(super::super::settings::default()),
        );
        let names = [INPUT_VOLUMES, OUTPUT_VOLUMES].concat();
        let volumes = |g: &Goxlr| -> Vec<i64> {
            let at = |(key, _, _): &Name| g.number(&format!("/levels/volumes/{key}"));
            names.iter().map(at).collect()
        };
        let mut pages = Pages::default();
        let mut moved = vec![false; names.len()];
        for x in (0..1360).step_by(20) {
            let at = egui::pos2(x as f32, 700.0);
            let button = |pressed| egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            let before = volumes(&g);
            for events in [
                vec![egui::Event::PointerMoved(at)],
                // As quick as a click can be.
                vec![button(true), button(false)],
                vec![egui::Event::PointerGone],
            ] {
                let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0));
                let input = egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                };
                let _ = ctx.run_ui(input, |ui| pages.ui(ui, Page::Mixer, &mut g));
            }
            let after = volumes(&g);
            let changed: Vec<usize> = (0..names.len())
                .filter(|i| before[*i] != after[*i])
                .collect();
            assert!(changed.len() <= 1, "{changed:?} at {x}");
            for i in changed {
                moved[i] = true;
            }
        }
        assert!(moved.iter().all(|m| *m), "{moved:?}");
    }

    #[test]
    fn colours_are_read_as_the_utility_writes_them() {
        assert_eq!(parse_colour("FF00F6"), [0xFF, 0, 0xF6]);
        assert_eq!(parse_colour("?"), [0, 0, 0]);
    }
}
