//! "Macro" page: the macro library. Macros are created, recorded and edited
//! here and written to the keyboard; the Configuratore only assigns them to
//! keys. The library lives in the [`KeymapEditor`], which also holds the key
//! layers, so deleting a macro can renumber the keys that use the later ones.

use crate::keymaps::{self, KeymapEditor, usage_name};
use crate::theme::{self, palette};
use crate::ui_kit::{self as kit, Icon};
use device::Snapshot;
use eframe::egui::{self, Key, RichText};
use i18n::tr;
use protocol::ops::{Macro, MacroEvent, MacroSet};
use std::ops::RangeInclusive;

/// Pause between two recorded or added steps when none is given.
const DEFAULT_DELAY_MS: u16 = 30;
/// Longest pause kept by the recorder; a longer wait is shortened to this.
const MAX_RECORDED_DELAY_MS: u16 = 5_000;
/// Pauses in milliseconds, unless the device says otherwise.
const PAUSES: RangeInclusive<u16> = protocol::ops::macros::MIN_DELAY_MS..=60_000;

pub enum Event {
    Info(String),
    Error(String),
}

#[derive(Default)]
pub struct MacroPage {
    selected: Option<usize>,
    recorder: Option<Recorder>,
    /// Key added by the "+ Tasto" button.
    add_usage: u8,
}

/// Live recording of the keys pressed while the window has focus.
struct Recorder {
    macro_index: usize,
    last: f64,
    /// Usages currently held, to pair presses with releases.
    held: Vec<u8>,
    modifiers: egui::Modifiers,
}

impl MacroPage {
    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        editor: &mut dyn Library,
        snapshot: Option<&Snapshot>,
        writes_enabled: bool,
    ) -> Option<Event> {
        if self.add_usage == 0 {
            self.add_usage = 0x04;
        }
        let count = editor.macros().macros.len();
        if self.selected.is_some_and(|i| i >= count) {
            self.selected = count.checked_sub(1);
        }
        if let Some(r) = &self.recorder
            && r.macro_index >= count
        {
            self.recorder = None;
        }
        self.record(ui, editor);

        let title = tr("Macro", "Macros");
        crate::configurator::layout::model_bar(ui, title, editor.model(), snapshot);
        let mut event = None;
        let gap = 16.0;
        let list_width = 280.0_f32.min(ui.available_width() * 0.4);
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(list_width);
                // Library and actions in one card.
                kit::panel(ui, |ui| {
                    self.library(ui, editor);
                    if let Some(e) = self.apply_card(ui, editor, snapshot, writes_enabled) {
                        event = Some(e);
                    }
                });
            });
            ui.add_space(gap);
            ui.vertical(|ui| {
                ui.set_max_width(640.0);
                self.editor_card(ui, editor);
            });
        });
        event
    }

    // ------------------------------------------------------------- library

    fn library(&mut self, ui: &mut egui::Ui, editor: &mut dyn Library) {
        let p = palette(ui);
        kit::section(ui, tr("Libreria", "Library"), |ui| {
            let count = editor.macros().macros.len();
            if count == 0 {
                kit::note(ui, tr("Nessuna macro.", "No macros."));
                ui.add_space(6.0);
            }
            egui::ScrollArea::vertical()
                .id_salt("macro-list")
                .max_height(360.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for (i, m) in editor.macros().macros.iter().enumerate() {
                        let selected = self.selected == Some(i);
                        let used = editor.users(i);
                        if list_row(ui, m, &used, selected).clicked() {
                            self.selected = Some(i);
                        }
                    }
                });
            ui.add_space(8.0);
            let max = editor.capacity();
            let full = count >= max;
            if ui
                .add_enabled(
                    !full && self.recorder.is_none(),
                    egui::Button::new(tr("+  Nuova macro", "+  New macro"))
                        .min_size(egui::vec2(ui.available_width(), 30.0)),
                )
                .clicked()
            {
                editor.macros_mut().macros.push(Macro {
                    name: format!("Macro {}", count + 1),
                    events: Vec::new(),
                });
                self.selected = Some(count);
            }
            if full {
                ui.label(
                    RichText::new(tr!("Massimo {max} macro.", "At most {max} macros."))
                        .small()
                        .color(p.text_muted),
                );
            }
        });
    }

    fn apply_card(
        &mut self,
        ui: &mut egui::Ui,
        editor: &mut dyn Library,
        snapshot: Option<&Snapshot>,
        writes_enabled: bool,
    ) -> Option<Event> {
        let mut event = None;
        // No card: the action row sits right under the last card.
        {
            let blocked = editor.blocked(snapshot);
            let device = blocked.is_none();
            let pending = editor.pending();
            let busy = editor.busy();
            let idle = !busy && self.recorder.is_none();
            let ready = writes_enabled && device && pending && idle;
            if kit::auto_apply(ui, pending, ready)
                && let Some(e) = editor.apply(snapshot)
            {
                event = Some(e);
            }
            if busy {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(tr("Applicazione in corso…", "Applying…"));
                });
            } else if !writes_enabled {
                kit::note(
                    ui,
                    tr(
                        "Scritture disattivate: abilitale in Impostazioni.",
                        "Writes are off: turn them on in Settings.",
                    ),
                );
            } else if let Some(reason) = blocked.or_else(|| editor.note()) {
                kit::note(ui, &reason);
            }
        }
        event
    }

    // -------------------------------------------------------------- editor

    fn editor_card(&mut self, ui: &mut egui::Ui, editor: &mut dyn Library) {
        let Some(index) = self.selected else {
            kit::card(ui, |ui| {
                kit::note(
                    ui,
                    tr("Seleziona o crea una macro.", "Select or create a macro."),
                );
            });
            return;
        };
        let used = editor.users(index);
        let recording = self
            .recorder
            .as_ref()
            .is_some_and(|r| r.macro_index == index);
        let mut delete = false;
        let pauses = editor.pauses();
        let loose = editor.loose_pauses();
        let mut times = editor.times(index).copied();
        kit::card(ui, |ui| {
            let p = palette(ui);
            let Some(m) = editor.macros_mut().macros.get_mut(index) else {
                return;
            };
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut m.name)
                        .font(theme::semibold(16.0))
                        .desired_width(ui.available_width() - 44.0)
                        .char_limit(40),
                );
                if kit::icon_button(
                    ui,
                    Icon::Trash,
                    tr("Elimina la macro", "Delete the macro"),
                    !recording,
                    false,
                )
                .clicked()
                {
                    delete = true;
                }
            });
            ui.add_space(2.0);
            let summary = summary(m, &pauses);
            ui.label(RichText::new(summary).small().color(p.text_secondary));
            if !used.is_empty() {
                ui.label(
                    RichText::new(tr!("Assegnata a: {}", "Assigned to: {}", used.join(", ")))
                        .small()
                        .color(p.text_secondary),
                );
            }
            kit::divider(ui);

            // Recording.
            ui.horizontal(|ui| {
                if recording {
                    if ui
                        .add(kit::primary_button(
                            ui,
                            tr("Ferma registrazione", "Stop recording"),
                        ))
                        .clicked()
                    {
                        self.recorder = None;
                    }
                    kit::dot(ui, p.accent);
                    ui.label(
                        RichText::new(tr(
                            "Registrazione: premi i tasti",
                            "Recording: press the keys",
                        ))
                        .color(p.text),
                    );
                } else if ui
                    .add_enabled(
                        self.recorder.is_none(),
                        egui::Button::new(tr("Registra", "Record")),
                    )
                    .on_hover_text(tr(
                        "Sostituisce gli eventi con i tasti che premi",
                        "Replaces the events with the keys you press",
                    ))
                    .clicked()
                {
                    m.events.clear();
                    self.recorder = Some(Recorder {
                        macro_index: index,
                        last: ui.input(|i| i.time),
                        held: Vec::new(),
                        modifiers: ui.input(|i| i.modifiers),
                    });
                }
                if let Some(times) = &mut times {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_enabled(!recording, egui::DragValue::new(times).range(1..=255));
                        ui.label(
                            RichText::new(tr("Ripetizioni", "Repeats")).color(p.text_secondary),
                        );
                    });
                }
            });
            kit::divider(ui);

            // Events.
            kit::section_title(ui, tr("Eventi", "Events"));
            if m.events.is_empty() {
                kit::note(ui, tr("Nessun evento.", "No events."));
            }
            let mut remove = None;
            egui::ScrollArea::vertical()
                .id_salt(("macro-events", index))
                .max_height(340.0)
                .auto_shrink([false, true])
                .stick_to_bottom(recording)
                .show(ui, |ui| {
                    for (i, e) in m.events.iter_mut().enumerate() {
                        if event_row(ui, i, e, recording, &pauses) {
                            remove = Some(i);
                        }
                    }
                });
            if let Some(i) = remove {
                m.events.remove(i);
            }
            ui.add_space(6.0);
            ui.add_enabled_ui(!recording, |ui| {
                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_salt("macro-add-key")
                        .width(150.0)
                        .height(320.0)
                        .selected_text(usage_name(self.add_usage))
                        .show_ui(ui, |ui| {
                            for (u, name) in keymaps::target_keys() {
                                let on = self.add_usage == u;
                                if crate::ui_kit::combo_item(ui, on, &name).clicked() {
                                    self.add_usage = u;
                                }
                            }
                        })
                        .response
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    if ui
                        .button(tr("+ Tasto", "+ Key"))
                        .on_hover_text(tr(
                            "Premi e rilascia il tasto scelto",
                            "Press and release the key you want",
                        ))
                        .clicked()
                    {
                        let usage = self.add_usage;
                        m.events.push(MacroEvent::KeyDown {
                            usage,
                            delay_ms: DEFAULT_DELAY_MS,
                        });
                        m.events.push(MacroEvent::KeyUp {
                            usage,
                            delay_ms: DEFAULT_DELAY_MS,
                        });
                    }
                    if loose && ui.button(tr("+ Pausa", "+ Delay")).clicked() {
                        m.events.push(MacroEvent::Delay { ms: 100 });
                    }
                    if ui
                        .add_enabled(
                            !m.events.is_empty(),
                            egui::Button::new(tr("Svuota", "Clear")),
                        )
                        .clicked()
                    {
                        m.events.clear();
                    }
                });
            });
        });
        if let (Some(new), Some(old)) = (times, editor.times(index)) {
            *old = new;
        }
        if delete {
            editor.delete(index);
            self.selected = if editor.macros().macros.is_empty() {
                None
            } else {
                Some(index.saturating_sub(1))
            };
        }
    }

    // ------------------------------------------------------------ recorder

    /// Turns this frame's key events into macro steps and keeps them from
    /// reaching the rest of the window (Space must not press a button).
    fn record(&mut self, ui: &mut egui::Ui, editor: &mut dyn Library) {
        let Some(rec) = self.recorder.as_mut() else {
            return;
        };
        let Some(m) = editor.macros_mut().macros.get_mut(rec.macro_index) else {
            self.recorder = None;
            return;
        };
        let now = ui.input(|i| i.time);
        let mut steps: Vec<(u8, bool)> = Vec::new();
        ui.input_mut(|i| {
            i.events.retain(|e| {
                let egui::Event::Key {
                    key,
                    physical_key,
                    pressed,
                    repeat,
                    ..
                } = e
                else {
                    return true;
                };
                if !repeat && let Some(u) = hid_usage(physical_key.unwrap_or(*key)) {
                    steps.push((u, *pressed));
                }
                false
            });
            // Modifiers arrive as state, not always as key events.
            let before = rec.modifiers;
            let after = i.modifiers;
            for (was, is, usage) in [
                (before.ctrl, after.ctrl, 0xE0),
                (before.shift, after.shift, 0xE1),
                (before.alt, after.alt, 0xE2),
            ] {
                if was != is && rec.held.contains(&usage) != is {
                    steps.push((usage, is));
                }
            }
            rec.modifiers = after;
        });
        for (usage, pressed) in steps {
            if pressed == rec.held.contains(&usage) {
                continue; // duplicate press or release
            }
            let elapsed = ((now - rec.last) * 1000.0)
                .round()
                .clamp(0.0, f64::from(MAX_RECORDED_DELAY_MS));
            if let Some(prev) = m.events.last_mut() {
                set_delay(prev, elapsed as u16);
            }
            rec.last = now;
            if pressed {
                rec.held.push(usage);
                m.events.push(MacroEvent::KeyDown {
                    usage,
                    delay_ms: DEFAULT_DELAY_MS,
                });
            } else {
                rec.held.retain(|u| *u != usage);
                m.events.push(MacroEvent::KeyUp {
                    usage,
                    delay_ms: DEFAULT_DELAY_MS,
                });
            }
        }
        ui.ctx().request_repaint();
    }
}

fn from_editor(e: keymaps::Event) -> Event {
    match e {
        keymaps::Event::Info(t) => Event::Info(t),
        keymaps::Event::Error(t) => Event::Error(t),
    }
}

/// A device's macro library, as the page edits it.
pub trait Library {
    /// The device the macros are for.
    fn model(&self) -> device::Model;
    fn macros(&self) -> &MacroSet;
    fn macros_mut(&mut self) -> &mut MacroSet;
    /// Names of what uses the macro (keys, buttons).
    fn users(&self, index: usize) -> Vec<String>;
    fn delete(&mut self, index: usize);
    /// Most macros the device holds.
    fn capacity(&self) -> usize;
    /// Edits not on the device yet.
    fn pending(&self) -> bool;
    fn busy(&self) -> bool;
    /// Why the edits cannot be sent now.
    fn blocked(&self, snapshot: Option<&Snapshot>) -> Option<String>;
    fn apply(&mut self, snapshot: Option<&Snapshot>) -> Option<Event>;
    /// How many times the macro is played, where the macro itself says it.
    fn times(&mut self, _index: usize) -> Option<&mut u8> {
        None
    }
    /// Pause after a step, in milliseconds.
    fn pauses(&self) -> RangeInclusive<u16> {
        PAUSES
    }
    /// A pause can be a step of its own.
    fn loose_pauses(&self) -> bool {
        true
    }
    /// Something to know about what is on the device.
    fn note(&self) -> Option<String> {
        None
    }
}

impl Library for KeymapEditor {
    fn model(&self) -> device::Model {
        device::Model::Ak820Pro
    }

    fn macros(&self) -> &MacroSet {
        KeymapEditor::macros(self)
    }
    fn macros_mut(&mut self) -> &mut MacroSet {
        KeymapEditor::macros_mut(self)
    }
    fn users(&self, index: usize) -> Vec<String> {
        self.keys_using_macro(index)
    }
    fn delete(&mut self, index: usize) {
        self.delete_macro(index);
    }
    fn capacity(&self) -> usize {
        protocol::ops::macros::MAX_MACROS
    }
    fn pending(&self) -> bool {
        self.macros_pending()
    }
    fn busy(&self) -> bool {
        KeymapEditor::busy(self)
    }
    fn blocked(&self, snapshot: Option<&Snapshot>) -> Option<String> {
        keymaps::find_device(snapshot)
            .is_none()
            .then(|| crate::devices::cable_required_reason(snapshot))
    }
    fn apply(&mut self, snapshot: Option<&Snapshot>) -> Option<Event> {
        self.apply_macros(snapshot).map(from_editor)
    }
}

/// One entry of the library list: name, then steps and the keys using it.
fn list_row(ui: &mut egui::Ui, m: &Macro, used: &[String], selected: bool) -> egui::Response {
    let detail = if used.is_empty() {
        steps_label(m)
    } else {
        format!("{}  ·  {}", steps_label(m), used.join(", "))
    };
    kit::list_row(ui, &m.name, &detail, None, selected)
}

fn steps_label(m: &Macro) -> String {
    match m.events.len() {
        0 => tr("vuota", "empty").into(),
        1 => tr("1 passo", "1 step").into(),
        n => tr!("{n} passi", "{n} steps"),
    }
}

/// Steps and total duration.
fn summary(m: &Macro, pauses: &RangeInclusive<u16>) -> String {
    if m.events.is_empty() {
        return steps_label(m);
    }
    let total: u32 = m.events.iter().map(|e| u32::from(delay(e, pauses))).sum();
    tr!(
        "{}  ·  durata circa {} ms",
        "{}  ·  about {} ms long",
        steps_label(m),
        total
    )
}

/// One event: what it does and its pause, editable. Returns true when the
/// delete button was clicked.
fn event_row(
    ui: &mut egui::Ui,
    i: usize,
    e: &mut MacroEvent,
    recording: bool,
    pauses: &RangeInclusive<u16>,
) -> bool {
    let p = palette(ui);
    let mut remove = false;
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format!("{:>2}", i + 1))
                .small()
                .color(p.text_muted),
        );
        let (verb, what) = match *e {
            MacroEvent::KeyDown { usage, .. } => (tr("Premi", "Press"), usage_name(usage)),
            MacroEvent::KeyUp { usage, .. } => (tr("Rilascia", "Release"), usage_name(usage)),
            MacroEvent::MouseDown { button, .. } => (tr("Premi", "Press"), mouse_name(button)),
            MacroEvent::MouseUp { button, .. } => (tr("Rilascia", "Release"), mouse_name(button)),
            MacroEvent::Delay { .. } => (tr("Pausa", "Delay"), String::new()),
            MacroEvent::Other { down, .. } => (
                if down {
                    tr("Premi", "Press")
                } else {
                    tr("Rilascia", "Release")
                },
                tr("Altro comando", "Other command").into(),
            ),
        };
        ui.label(RichText::new(verb).color(p.text_secondary));
        if !what.is_empty() {
            kit::tag(ui, &what);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if kit::icon_button(
                ui,
                Icon::Trash,
                tr("Elimina il passo", "Delete the step"),
                !recording,
                false,
            )
            .clicked()
            {
                remove = true;
            }
            let mut ms = delay(e, pauses);
            let label = if matches!(e, MacroEvent::Delay { .. }) {
                "ms"
            } else {
                tr("ms dopo", "ms after")
            };
            ui.label(RichText::new(label).small().color(p.text_muted));
            if ui
                .add_enabled(
                    !recording,
                    egui::DragValue::new(&mut ms)
                        .range(pauses.clone())
                        .speed(5.0),
                )
                .changed()
            {
                set_delay(e, ms);
            }
        });
    });
    remove
}

fn mouse_name(button: u8) -> String {
    match button {
        1 => tr("Clic sinistro", "Left click").into(),
        2 => tr("Clic destro", "Right click").into(),
        4 => tr("Clic centrale", "Middle click").into(),
        b => tr!("Pulsante {b}", "Button {b}"),
    }
}

/// Pause after a step, as the device will play it.
fn delay(e: &MacroEvent, pauses: &RangeInclusive<u16>) -> u16 {
    let ms = match *e {
        MacroEvent::KeyDown { delay_ms, .. }
        | MacroEvent::KeyUp { delay_ms, .. }
        | MacroEvent::MouseDown { delay_ms, .. }
        | MacroEvent::MouseUp { delay_ms, .. }
        | MacroEvent::Other { delay_ms, .. } => delay_ms,
        MacroEvent::Delay { ms } => ms,
    };
    ms.clamp(*pauses.start(), *pauses.end())
}

fn set_delay(e: &mut MacroEvent, ms: u16) {
    match e {
        MacroEvent::KeyDown { delay_ms, .. }
        | MacroEvent::KeyUp { delay_ms, .. }
        | MacroEvent::MouseDown { delay_ms, .. }
        | MacroEvent::MouseUp { delay_ms, .. }
        | MacroEvent::Other { delay_ms, .. } => *delay_ms = ms,
        MacroEvent::Delay { ms: d } => *d = ms,
    }
}

/// HID usage of a key reported by the window (physical position, US names).
pub(crate) fn hid_usage(key: Key) -> Option<u8> {
    use Key::*;
    const LETTERS: [Key; 26] = [
        A, B, C, D, E, F, G, H, I, J, K, L, M, N, O, P, Q, R, S, T, U, V, W, X, Y, Z,
    ];
    const DIGITS: [Key; 10] = [Num1, Num2, Num3, Num4, Num5, Num6, Num7, Num8, Num9, Num0];
    const FKEYS: [Key; 12] = [F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12];
    if let Some(i) = LETTERS.iter().position(|k| *k == key) {
        return Some(0x04 + i as u8);
    }
    if let Some(i) = DIGITS.iter().position(|k| *k == key) {
        return Some(0x1E + i as u8);
    }
    if let Some(i) = FKEYS.iter().position(|k| *k == key) {
        return Some(0x3A + i as u8);
    }
    Some(match key {
        Enter => 0x28,
        Escape => 0x29,
        Backspace => 0x2A,
        Tab => 0x2B,
        Space => 0x2C,
        Minus => 0x2D,
        Equals => 0x2E,
        OpenBracket => 0x2F,
        CloseBracket => 0x30,
        Backslash => 0x31,
        Semicolon => 0x33,
        Quote => 0x34,
        Backtick => 0x35,
        Comma => 0x36,
        Period => 0x37,
        Slash => 0x38,
        CapsLock => 0x39,
        PrintScreen => 0x46,
        ScrollLock => 0x47,
        Pause => 0x48,
        Insert => 0x49,
        Home => 0x4A,
        PageUp => 0x4B,
        Delete => 0x4C,
        End => 0x4D,
        PageDown => 0x4E,
        ArrowRight => 0x4F,
        ArrowLeft => 0x50,
        ArrowDown => 0x51,
        ArrowUp => 0x52,
        IntlBackslash => 0x64,
        Menu => 0x65,
        ControlLeft => 0xE0,
        ShiftLeft => 0xE1,
        AltLeft => 0xE2,
        SuperLeft => 0xE3,
        ControlRight => 0xE4,
        ShiftRight => 0xE5,
        AltRight => 0xE6,
        SuperRight => 0xE7,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn physical_keys_map_to_hid_usages() {
        assert_eq!(hid_usage(Key::A), Some(0x04));
        assert_eq!(hid_usage(Key::Z), Some(0x1D));
        assert_eq!(hid_usage(Key::Num1), Some(0x1E));
        assert_eq!(hid_usage(Key::Num0), Some(0x27));
        assert_eq!(hid_usage(Key::F12), Some(0x45));
        assert_eq!(hid_usage(Key::Space), Some(0x2C));
        assert_eq!(hid_usage(Key::ShiftLeft), Some(0xE1));
        assert_eq!(hid_usage(Key::Copy), None);
    }

    #[test]
    fn delays_have_the_keyboard_minimum() {
        let mut e = MacroEvent::KeyDown {
            usage: 4,
            delay_ms: 0,
        };
        assert_eq!(delay(&e, &PAUSES), 10);
        assert_eq!(delay(&e, &(0..=100)), 0);
        set_delay(&mut e, 250);
        assert_eq!(delay(&e, &PAUSES), 250);
        assert_eq!(delay(&e, &(0..=100)), 100);
    }
}
