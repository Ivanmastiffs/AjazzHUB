//! Phase 9 keymap and macro editor, shown in the configurator panel when a
//! key is selected on the photo. Writes go through `hub_device::write`. The
//! editor starts from the keymaps and macros last applied to the keyboard
//! (`hub_config::KeyStore`) and records every successful write there.

use crate::ui_kit as panel;
use eframe::egui::{self, RichText};
use hub_config::{AppliedKeys, KeyStore};
use hub_device::write::{self, Refusal};
use hub_device::{Connection, Snapshot};
use hub_i18n::tr;
use hub_protocol::layout::{ANSI, KeyDef};
use hub_protocol::ops::keymap::modifier;
use hub_protocol::ops::{KeyAction, Keymap, Layer, MacroMode, MacroSet};
use hub_protocol::{Operation, Timing};
use std::sync::mpsc::{Receiver, channel};

pub enum Event {
    Info(String),
    Error(String),
}

/// Category of a key assignment, as shown in the panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Category {
    Default,
    Key,
    Mouse,
    Macro,
    Disabled,
}

impl Category {
    const ALL: [Category; 5] = [
        Category::Default,
        Category::Key,
        Category::Mouse,
        Category::Macro,
        Category::Disabled,
    ];

    fn of(action: KeyAction) -> Self {
        match action {
            KeyAction::Default => Category::Default,
            KeyAction::Key { .. } => Category::Key,
            KeyAction::Mouse { .. } => Category::Mouse,
            KeyAction::Macro { .. } => Category::Macro,
            KeyAction::Disabled => Category::Disabled,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Category::Default => tr("Predefinita", "Default"),
            Category::Key => tr("Tasto / scorciatoia", "Key / shortcut"),
            Category::Mouse => tr("Pulsante del mouse", "Mouse button"),
            Category::Macro => tr("Macro", "Macro"),
            Category::Disabled => tr("Disattivato", "Disabled"),
        }
    }
}

fn mouse_buttons() -> [(u8, &'static str); 3] {
    [
        (1, tr("Sinistro", "Left")),
        (2, tr("Destro", "Right")),
        (4, tr("Centrale", "Middle")),
    ]
}

/// Outcome of each operation of a write job, in order.
type JobResults = Vec<(Operation, Result<(), String>)>;

pub struct KeymapEditor {
    pub layer: Layer,
    base: Keymap,
    fn_layer: Keymap,
    macros: MacroSet,
    /// What the keyboard holds, as last applied by AJAZZ HUB or hub-probe.
    applied: AppliedKeys,
    store: Option<KeyStore>,
    store_problem: Option<String>,
    job: Option<Receiver<JobResults>>,
}

impl KeymapEditor {
    /// Starts from the keymaps and macros last applied to the keyboard, so a new
    /// write keeps the user's earlier changes (each write replaces a whole layer).
    pub fn new(store: Option<KeyStore>) -> Self {
        let (applied, store_problem) = match store.as_ref().map(KeyStore::load) {
            Some(Ok(a)) => (a, None),
            Some(Err(e)) => (AppliedKeys::default(), Some(e.to_string())),
            None => (AppliedKeys::default(), None),
        };
        Self {
            layer: Layer::Base,
            base: applied.base.clone(),
            fn_layer: applied.fn_layer.clone(),
            macros: applied.macros.clone(),
            applied,
            store,
            store_problem,
            job: None,
        }
    }

    pub fn poll(&mut self) -> Option<Event> {
        let rx = self.job.as_ref()?;
        let results = rx.try_recv().ok()?;
        self.job = None;
        let mut failure = None;
        for (operation, result) in results {
            match result {
                Ok(()) => self.record_applied(operation),
                Err(e) => failure = Some(e),
            }
        }
        let saved = self.save_applied();
        Some(match (failure, saved) {
            (Some(e), _) => {
                Event::Error(tr!("Applicazione non riuscita: {e}", "Apply failed: {e}"))
            }
            (None, Err(e)) => Event::Error(tr!(
                "Applicato alla periferica, ma non salvato sul PC: {e}",
                "Applied to the device, but not saved on the PC: {e}"
            )),
            (None, Ok(())) => {
                Event::Info(tr("Applicato alla periferica", "Applied to the device").into())
            }
        })
    }

    /// What the keyboard holds, as last applied.
    pub fn applied(&self) -> &AppliedKeys {
        &self.applied
    }

    /// Something not yet applied in the layers or the macro library.
    pub fn anything_pending(&self) -> bool {
        self.layers_pending() || self.macros_pending()
    }

    /// Records keymap and macro writes made by someone else (a profile being
    /// applied) and starts editing from the result: unapplied edits are dropped.
    pub fn adopt(&mut self, operations: Vec<Operation>) -> Result<(), String> {
        for operation in operations {
            self.record_applied(operation);
        }
        self.base = self.applied.base.clone();
        self.fn_layer = self.applied.fn_layer.clone();
        self.macros = self.applied.macros.clone();
        self.save_applied()
    }

    /// A write is running.
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    /// The macro library being edited (what the Macro page shows).
    pub fn macros(&self) -> &MacroSet {
        &self.macros
    }

    pub fn macros_mut(&mut self) -> &mut MacroSet {
        &mut self.macros
    }

    /// Keys (on either layer) that play macro `index`, as "F12" or "Fn+F12".
    pub fn keys_using_macro(&self, index: usize) -> Vec<String> {
        let mut out = Vec::new();
        for (layer, map) in [(Layer::Base, &self.base), (Layer::Fn, &self.fn_layer)] {
            for (id, action) in &map.keys {
                if matches!(action, KeyAction::Macro { index: i, .. } if *i as usize == index) {
                    out.push(match layer {
                        Layer::Base => key_label(id),
                        Layer::Fn => format!("Fn+{}", key_label(id)),
                    });
                }
            }
        }
        out
    }

    /// Removes macro `index`. Keys that played it go back to their default;
    /// keys that played a later macro follow it to its new number.
    pub fn delete_macro(&mut self, index: usize) {
        if index >= self.macros.macros.len() {
            return;
        }
        self.macros.macros.remove(index);
        for map in [&mut self.base, &mut self.fn_layer] {
            map.keys.retain(
                |_, a| !matches!(a, KeyAction::Macro { index: i, .. } if *i as usize == index),
            );
            for a in map.keys.values_mut() {
                if let KeyAction::Macro { index: i, .. } = a
                    && *i as usize > index
                {
                    *i -= 1;
                }
            }
        }
    }

    /// Writes the macro library, then any key layer with changes not yet
    /// applied (deleting a macro renumbers the keys that use the later ones).
    pub fn apply_macros(&mut self, snapshot: Option<&Snapshot>) -> Option<Event> {
        let mut ops = vec![Operation::SetMacros(self.macros.clone())];
        for layer in [Layer::Base, Layer::Fn] {
            let map = match layer {
                Layer::Base => &self.base,
                Layer::Fn => &self.fn_layer,
            };
            if *map != *self.applied.layer(layer) {
                ops.push(Operation::SetKeymap {
                    layer,
                    map: map.clone(),
                });
            }
        }
        self.start_job(snapshot, ops)
    }

    /// Key layers with changes not yet applied, other than the current one.
    pub fn layers_pending(&self) -> bool {
        self.base != self.applied.base || self.fn_layer != self.applied.fn_layer
    }

    fn record_applied(&mut self, operation: Operation) {
        match operation {
            Operation::SetKeymap { layer, map } => *self.applied.layer_mut(layer) = map,
            Operation::SetKeys { layer, keys } => {
                let applied = &mut self.applied.layer_mut(layer).keys;
                for (id, action) in keys {
                    if action == KeyAction::Default {
                        applied.remove(&id);
                    } else {
                        applied.insert(id, action);
                    }
                }
            }
            Operation::SetMacros(m) => self.applied.macros = m,
            _ => {}
        }
    }

    fn save_applied(&self) -> Result<(), String> {
        match &self.store {
            Some(s) => s.save(&self.applied).map_err(|e| e.to_string()),
            None => Ok(()),
        }
    }

    /// The current layer differs from what the keyboard holds.
    pub fn layer_pending(&self) -> bool {
        *self.current_map() != *self.applied.layer(self.layer)
    }

    /// The macro library differs from what the keyboard holds.
    pub fn macros_pending(&self) -> bool {
        self.macros != self.applied.macros
    }

    fn current_map(&self) -> &Keymap {
        match self.layer {
            Layer::Base => &self.base,
            Layer::Fn => &self.fn_layer,
        }
    }

    fn current_map_mut(&mut self) -> &mut Keymap {
        match self.layer {
            Layer::Base => &mut self.base,
            Layer::Fn => &mut self.fn_layer,
        }
    }

    /// Assignment of a key on the current layer.
    pub fn action(&self, id: &str) -> KeyAction {
        self.current_map()
            .keys
            .get(id)
            .copied()
            .unwrap_or(KeyAction::Default)
    }

    /// Sets a key's target from the virtual keyboard (experiment).
    pub fn set_key_target(&mut self, id: &str, modifiers: u8, usage: u8) {
        self.set_action(id, KeyAction::Key { modifiers, usage });
    }

    fn set_action(&mut self, id: &str, action: KeyAction) {
        let keys = &mut self.current_map_mut().keys;
        if action == KeyAction::Default {
            keys.remove(id);
        } else {
            keys.insert(id.to_owned(), action);
        }
    }

    /// Number of keys changed on the current layer.
    pub fn customised_count(&self) -> usize {
        self.current_map().keys.len()
    }

    /// Text for an assignment.
    pub fn describe(&self, action: KeyAction) -> String {
        match action {
            KeyAction::Default => tr("Funzione predefinita", "Default function").into(),
            KeyAction::Disabled => tr("Disattivato", "Disabled").into(),
            KeyAction::Key { modifiers, usage } => {
                let mut parts: Vec<&str> = Vec::new();
                for (mask, name) in MODIFIERS {
                    if modifiers & mask != 0 {
                        parts.push(name);
                    }
                }
                let target = usage_name(usage);
                parts.push(&target);
                parts.join(" + ")
            }
            KeyAction::Mouse { button } => format!(
                "Mouse: {}",
                mouse_buttons()
                    .iter()
                    .find(|(b, _)| *b == button)
                    .map_or("?", |(_, n)| n)
            ),
            KeyAction::Macro { index, mode } => {
                let name = match self.macros.macros.get(index as usize) {
                    Some(m) => tr!("Macro «{}»", "Macro “{}”", m.name),
                    None => tr!(
                        "Macro n. {} (non definita)",
                        "Macro no. {} (not defined)",
                        index + 1
                    ),
                };
                format!("{name}, {}", mode_label(mode))
            }
        }
    }

    /// Panel sections for one key: what it does now, then editing. The
    /// layer is chosen under the photo, not here.
    pub fn key_sections(&mut self, ui: &mut egui::Ui, key: &KeyDef) {
        let action = self.action(key.id);
        let title = match self.layer {
            Layer::Base => tr("Premuto da solo", "Pressed on its own"),
            Layer::Fn => tr("Premuto insieme a Fn", "Pressed with Fn"),
        };
        panel::section(ui, title, |ui| {
            ui.label(
                RichText::new(self.describe(action))
                    .font(crate::theme::semibold(16.0))
                    .color(crate::theme::palette(ui).text),
            );
        });

        if key.id == "Fn"
            || (self.layer == Layer::Fn && hub_protocol::layout::fn_layer_locked(key.id))
        {
            panel::section(ui, tr("Modifica", "Edit"), |ui| {
                panel::note(ui, tr("Non rimappabile.", "Cannot be remapped."));
            });
            return;
        }

        panel::section(ui, tr("Modifica", "Edit"), |ui| self.edit_action(ui, key));
    }

    fn edit_action(&mut self, ui: &mut egui::Ui, key: &KeyDef) {
        let action = self.action(key.id);
        let mut category = Category::of(action);
        egui::ComboBox::from_id_salt(("key-category", key.id))
            .width(ui.available_width())
            .selected_text(category.label())
            .show_ui(ui, |ui| {
                for c in Category::ALL {
                    if crate::ui_kit::combo_item(ui, category == c, c.label()).clicked() {
                        category = c;
                    }
                }
            })
            .response
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let mut new_action = if category == Category::of(action) {
            action
        } else {
            match category {
                Category::Default => KeyAction::Default,
                Category::Key => KeyAction::Key {
                    modifiers: 0,
                    usage: key.usage,
                },
                Category::Mouse => KeyAction::Mouse { button: 1 },
                Category::Macro => KeyAction::Macro {
                    index: 0,
                    mode: MacroMode::Once,
                },
                Category::Disabled => KeyAction::Disabled,
            }
        };
        ui.add_space(6.0);

        match &mut new_action {
            KeyAction::Key { modifiers, usage } => {
                let just_chosen = Category::of(action) != Category::Key;
                key_capture(ui, key.id, modifiers, usage, just_chosen, true);
            }
            KeyAction::Mouse { button } => {
                ui.label(tr("Pulsante", "Button"));
                ui.horizontal(|ui| {
                    for (b, name) in mouse_buttons() {
                        ui.selectable_value(button, b, name)
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                    }
                });
            }
            KeyAction::Macro { index, mode } => {
                if self.macros.macros.is_empty() {
                    panel::note(ui, tr("Nessuna macro.", "No macros."));
                } else {
                    let selected = self
                        .macros
                        .macros
                        .get(*index as usize)
                        .map_or_else(|| tr("Seleziona", "Select").to_owned(), |m| m.name.clone());
                    egui::ComboBox::from_id_salt(("key-macro", key.id))
                        .width(ui.available_width())
                        .selected_text(selected)
                        .show_ui(ui, |ui| {
                            for (i, m) in self.macros.macros.iter().enumerate() {
                                let on = *index == i as u8;
                                if crate::ui_kit::combo_item(ui, on, &m.name).clicked() {
                                    *index = i as u8;
                                }
                            }
                        })
                        .response
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    egui::ComboBox::from_id_salt(("key-macro-mode", key.id))
                        .width(ui.available_width())
                        .selected_text(mode_label(*mode))
                        .show_ui(ui, |ui| {
                            for m in [
                                MacroMode::Once,
                                MacroMode::Times(2),
                                MacroMode::UntilPressedAgain,
                                MacroMode::WhileHeld,
                            ] {
                                let same =
                                    std::mem::discriminant(mode) == std::mem::discriminant(&m);
                                if crate::ui_kit::combo_item(ui, same, &mode_label(m)).clicked()
                                    && !same
                                {
                                    *mode = m;
                                }
                            }
                        })
                        .response
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    if let MacroMode::Times(n) = mode {
                        panel::slider(ui, egui::Slider::new(n, 1..=255).text("ripetizioni"));
                    }
                }
            }
            KeyAction::Disabled | KeyAction::Default => {}
        }

        if new_action != action {
            self.set_action(key.id, new_action);
        }
    }

    /// Apply buttons, with the same gates as before (switch, opt-ins, USB device).
    pub fn apply_section(
        &mut self,
        ui: &mut egui::Ui,
        snapshot: Option<&Snapshot>,
        writes_enabled: bool,
        key: Option<&str>,
    ) -> Option<Event> {
        let mut event = None;
        let busy = self.job.is_some();
        let target = find_device(snapshot);
        let device = target.is_some();
        if let Some(problem) = &self.store_problem {
            panel::note(
                ui,
                &tr!(
                    "Stato salvato non leggibile, si parte da zero: {problem}",
                    "Saved state not readable, starting from scratch: {problem}"
                ),
            );
        }
        let keymap_ready = writes_enabled && device && !busy;
        // Ripristina (the selected key back to its default) on the left.
        let reset = key.map(|id| {
            (
                tr("Ripristina", "Reset"),
                self.action(id) != KeyAction::Default,
            )
        });
        let reset_button = crate::ui_kit::auto_bar(ui, None, reset);
        let apply = crate::ui_kit::auto_apply(ui, self.layer_pending(), keymap_ready);
        if let (Some(b), Some(id)) = (reset_button, key)
            && b.clicked()
        {
            self.set_action(id, KeyAction::Default);
        }
        if apply {
            event = self.start_job(
                snapshot,
                vec![Operation::SetKeymap {
                    layer: self.layer,
                    map: self.current_map().clone(),
                }],
            );
        }
        if busy {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(tr("Applicazione in corso…", "Applying…"));
            });
        } else if !writes_enabled {
            panel::note(
                ui,
                tr(
                    "Scritture disattivate: abilitale in Impostazioni.",
                    "Writes are off: turn them on in Settings.",
                ),
            );
        } else if !device {
            panel::note(ui, &crate::devices::cable_required_reason(snapshot));
        }
        event
    }

    fn start_job(
        &mut self,
        snapshot: Option<&Snapshot>,
        operations: Vec<Operation>,
    ) -> Option<Event> {
        let Some(device) = find_device(snapshot).cloned() else {
            return Some(Event::Error(
                tr(
                    "Periferica configurabile non trovata",
                    "No configurable device found",
                )
                .into(),
            ));
        };
        let operations: Vec<Operation> = if is_receiver(&device) {
            operations
                .into_iter()
                .filter_map(|op| for_receiver(op, &self.applied))
                .collect()
        } else {
            operations
        };
        if operations.is_empty() {
            return Some(Event::Info(tr("Già applicato", "Already applied").into()));
        }
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            // In order; stop at the first failure.
            let mut results = Vec::new();
            for operation in operations {
                let result = match write::send(&device, &operation, &[], &Timing::default()) {
                    Ok(report) => report.result.map_err(|e| e.to_string()),
                    Err(refusal) => Err(refusal_message(refusal)),
                };
                let failed = result.is_err();
                results.push((operation, result));
                if failed {
                    break;
                }
            }
            let _ = tx.send(results);
        });
        self.job = Some(rx);
        Some(Event::Info(
            tr(
                "Applicazione keymap/macro in corso…",
                "Applying keymap/macros…",
            )
            .into(),
        ))
    }
}

const MODIFIERS: [(u8, &str); 4] = [
    (modifier::CTRL, "Ctrl"),
    (modifier::SHIFT, "Shift"),
    (modifier::ALT, "Alt"),
    (modifier::WIN, "Win"),
];

/// Text for a key combination, as "Ctrl + Shift + A".
fn combo_text(modifiers: u8, usage: u8) -> String {
    let mut parts: Vec<String> = MODIFIERS
        .iter()
        .filter(|(mask, _)| modifiers & mask != 0)
        .map(|(_, name)| (*name).to_owned())
        .collect();
    parts.push(usage_name(usage));
    parts.join(" + ")
}

/// Modifier bit of a HID usage (left and right modifiers alike).
fn modifier_bit(usage: u8) -> Option<u8> {
    match usage {
        0xE0 | 0xE4 => Some(modifier::CTRL),
        0xE1 | 0xE5 => Some(modifier::SHIFT),
        0xE2 | 0xE6 => Some(modifier::ALT),
        0xE3 | 0xE7 => Some(modifier::WIN),
        _ => None,
    }
}

/// Modifiers held, as bits, from egui's modifier state (Win only arrives as
/// key events).
fn state_bits(m: egui::Modifiers) -> u8 {
    let mut bits = 0;
    if m.ctrl {
        bits |= modifier::CTRL;
    }
    if m.shift {
        bits |= modifier::SHIFT;
    }
    if m.alt {
        bits |= modifier::ALT;
    }
    bits
}

/// At most `MAX_COMBO_KEYS - 1` modifiers, the lowest codes first (as the
/// original app orders a combination).
fn clamp_modifiers(bits: u8) -> u8 {
    let mut out = 0;
    let mut left = hub_protocol::ops::keymap::MAX_COMBO_KEYS - 1;
    for (mask, _) in MODIFIERS {
        if bits & mask != 0 && left > 0 {
            out |= mask;
            left -= 1;
        }
    }
    out
}

/// What the capture box remembers between frames while it has focus.
#[derive(Clone, Copy, Default)]
struct CaptureState {
    /// Modifier bits held so far (key events and egui's state together).
    held: u8,
}

/// A box like a text field: click it (or pick «Tasto / scorciatoia») and
/// press a key or a combination; a modifier pressed and released alone is
/// taken as that key. Every key event goes to the box while it has focus, so
/// Space, Enter, Tab and Esc are captured instead of acting on the window.
/// Without `combos` only one key is taken.
pub(crate) fn key_capture(
    ui: &mut egui::Ui,
    salt: &str,
    modifiers: &mut u8,
    usage: &mut u8,
    focus: bool,
    combos: bool,
) {
    let p = crate::theme::palette(ui);
    let id = ui.make_persistent_id(("key-capture", salt));
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 36.0), egui::Sense::hover());
    let resp = ui
        .interact(rect, id, egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::Text);
    if resp.clicked() || focus {
        resp.request_focus();
        ui.data_mut(|d| d.insert_temp(id, CaptureState::default()));
    }
    let focused = resp.has_focus();
    if focused {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                id,
                egui::EventFilter {
                    tab: true,
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    escape: true,
                },
            )
        });
        let mut state: CaptureState = ui.data(|d| d.get_temp(id)).unwrap_or_default();
        let mut done: Option<(u8, u8)> = None;
        ui.input_mut(|i| {
            let now = state_bits(i.modifiers);
            i.events.retain(|e| {
                let egui::Event::Key {
                    key,
                    physical_key,
                    pressed,
                    repeat,
                    ..
                } = e
                else {
                    return !matches!(e, egui::Event::Text(_));
                };
                if *repeat || done.is_some() {
                    return false;
                }
                let Some(u) = crate::macro_page::hid_usage(physical_key.unwrap_or(*key)) else {
                    return false;
                };
                match (modifier_bit(u), *pressed) {
                    (Some(bit), true) => state.held |= bit,
                    // A modifier let go with no other key: that modifier.
                    (Some(bit), false) if state.held & bit != 0 => {
                        done = Some(((state.held | now) & !bit, u));
                    }
                    (None, true) => done = Some((state.held | now, u)),
                    _ => {}
                }
                false
            });
            if done.is_none() {
                // Modifiers that only show up as state.
                for (bit, usage) in [
                    (modifier::CTRL, 0xE0),
                    (modifier::SHIFT, 0xE1),
                    (modifier::ALT, 0xE2),
                ] {
                    if state.held & bit != 0 && now & bit == 0 && done.is_none() {
                        done = Some((state.held & !bit, usage));
                    }
                }
                state.held |= now;
            }
        });
        if let Some((bits, u)) = done {
            *modifiers = if combos { clamp_modifiers(bits) } else { 0 };
            *usage = u;
            ui.memory_mut(|m| m.surrender_focus(id));
            ui.data_mut(|d| d.remove::<CaptureState>(id));
        } else {
            ui.data_mut(|d| d.insert_temp(id, state));
        }
    }

    let stroke = if focused {
        egui::Stroke::new(1.5, p.accent)
    } else if resp.hovered() {
        egui::Stroke::new(1.0, p.text_muted)
    } else {
        egui::Stroke::new(1.0, p.border)
    };
    let painter = ui.painter_at(rect);
    painter.rect(rect, 6.0, p.surface, stroke, egui::StrokeKind::Inside);
    let (text, color) = if focused {
        (
            if combos {
                tr(
                    "Premi un tasto o una combinazione…",
                    "Press a key or a combination…",
                )
            } else {
                tr("Premi un tasto…", "Press a key…")
            }
            .to_owned(),
            p.text_muted,
        )
    } else {
        (combo_text(*modifiers, *usage), p.text)
    };
    painter.text(
        rect.left_center() + egui::vec2(10.0, 0.0),
        egui::Align2::LEFT_CENTER,
        text,
        egui::FontId::proportional(14.0),
        color,
    );
}

/// Name of a HID keyboard usage, from the ANSI layout.
fn mode_label(mode: MacroMode) -> String {
    match mode {
        MacroMode::Once => tr("una volta", "once").into(),
        MacroMode::Times(n) => tr!("{n} volte", "{n} times"),
        MacroMode::UntilPressedAgain => tr("finché non lo ripremi", "until pressed again").into(),
        MacroMode::WhileHeld => tr("finché tieni premuto", "while held").into(),
    }
}

/// Standard keys the AK820 Pro has no physical key for (HID usage, name).
const EXTRA_KEYS: [(u8, &str, &str); 6] = [
    (0x46, "Stamp", "Print Screen"),
    (0x47, "Bloc Scorr", "Scroll Lock"),
    (0x48, "Pausa", "Pause"),
    (0x49, "Ins", "Insert"),
    (0x4D, "Fine", "End"),
    (0x65, "Menu", "Menu"),
];

/// Keys a key or macro step can send: the AK820 Pro's own keys, then the
/// standard keys it has no physical key for.
pub fn target_keys() -> Vec<(u8, String)> {
    let mut out: Vec<(u8, String)> = Vec::new();
    for k in ANSI.iter().filter(|k| k.usage != 0) {
        if !out.iter().any(|(u, _)| *u == k.usage) {
            out.push((k.usage, usage_name(k.usage)));
        }
    }
    for (u, _, _) in EXTRA_KEYS {
        out.push((u, usage_name(u)));
    }
    out
}

fn key_label(id: &str) -> String {
    hub_protocol::layout::key(id).map_or_else(|| id.to_owned(), |k| k.label.to_owned())
}

pub fn usage_name(usage: u8) -> String {
    if let Some((_, it, en)) = EXTRA_KEYS.iter().find(|(u, _, _)| *u == usage) {
        return tr(it, en).to_owned();
    }
    match ANSI.iter().find(|k| k.usage == usage) {
        Some(k) if k.id == "Space" => tr("Spazio", "Space").into(),
        Some(k) => k.label.to_owned(),
        None => crate::virtual_keyboard::name(usage).map_or_else(
            || tr!("Codice 0x{usage:02X}", "Code 0x{usage:02X}"),
            str::to_owned,
        ),
    }
}

fn refusal_message(refusal: Refusal) -> String {
    refusal.to_string()
}

/// The keyboard keys and macros are written to: over the cable if it is
/// there, otherwise through the 2.4 GHz receiver.
pub fn find_device(snapshot: Option<&Snapshot>) -> Option<&hub_device::DetectedDevice> {
    find_on(snapshot, Connection::UsbCable).or_else(|| find_on(snapshot, Connection::Receiver24G))
}

fn find_on(
    snapshot: Option<&Snapshot>,
    connection: Connection,
) -> Option<&hub_device::DetectedDevice> {
    snapshot?.recognised().find(|device| {
        device.recognition.as_ref().is_some_and(|recognition| {
            recognition.connection == connection && recognition.support.configures_keyboard()
        })
    })
}

pub fn is_receiver(device: &hub_device::DetectedDevice) -> bool {
    device
        .recognition
        .as_ref()
        .is_some_and(|r| r.connection == Connection::Receiver24G)
}

/// The receiver writes keys one at a time, each taking up to half a second:
/// a whole layer becomes only the keys that differ from what the keyboard
/// holds (`None` if none does).
pub fn for_receiver(operation: Operation, applied: &AppliedKeys) -> Option<Operation> {
    match operation {
        Operation::SetKeymap { layer, map } => {
            let keys = hub_protocol::ops::keymap::changes(applied.layer(layer), &map);
            (!keys.is_empty()).then_some(Operation::SetKeys { layer, keys })
        }
        other => Some(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn receiver_gets_only_the_changed_keys() {
        let esc = KeyAction::Key {
            modifiers: 0,
            usage: 0x29,
        };
        let mut e = KeymapEditor::new(None);
        e.record_applied(Operation::SetKeymap {
            layer: Layer::Base,
            map: Keymap {
                keys: [("CapsLock".to_owned(), esc), ("F1".to_owned(), esc)].into(),
            },
        });
        let wanted = Keymap {
            keys: [("CapsLock".to_owned(), esc), ("D".to_owned(), esc)].into(),
        };
        let op = for_receiver(
            Operation::SetKeymap {
                layer: Layer::Base,
                map: wanted.clone(),
            },
            e.applied(),
        )
        .unwrap();
        let Operation::SetKeys { keys, .. } = &op else {
            panic!("{op:?}");
        };
        assert_eq!(
            keys.iter().collect::<Vec<_>>(),
            [
                (&"D".to_owned(), &esc),
                (&"F1".to_owned(), &KeyAction::Default)
            ]
        );
        e.record_applied(op);
        assert_eq!(e.applied().base, wanted);
        let same = Operation::SetKeymap {
            layer: Layer::Base,
            map: wanted,
        };
        assert!(for_receiver(same, e.applied()).is_none());
    }

    #[test]
    fn editing_a_key_only_touches_the_current_layer() {
        let mut e = KeymapEditor::new(None);
        e.set_action(
            "CapsLock",
            KeyAction::Key {
                modifiers: 0,
                usage: 0x29,
            },
        );
        assert_eq!(e.customised_count(), 1);
        e.layer = Layer::Fn;
        assert_eq!(e.action("CapsLock"), KeyAction::Default);
        e.layer = Layer::Base;
        assert_eq!(e.describe(e.action("CapsLock")), "Esc");
        e.set_action("CapsLock", KeyAction::Default);
        assert_eq!(e.customised_count(), 0);
    }

    #[test]
    fn captured_combination_keeps_at_most_two_modifiers() {
        let all = modifier::CTRL | modifier::SHIFT | modifier::ALT | modifier::WIN;
        assert_eq!(clamp_modifiers(all), modifier::CTRL | modifier::SHIFT);
        assert_eq!(clamp_modifiers(modifier::WIN), modifier::WIN);
        assert_eq!(modifier_bit(0xE5), Some(modifier::SHIFT));
        assert_eq!(modifier_bit(0x04), None);
        assert_eq!(
            combo_text(modifier::CTRL | modifier::SHIFT, 0x04),
            "Ctrl + Shift + A"
        );
    }

    #[test]
    fn shortcut_description_lists_modifiers() {
        let e = KeymapEditor::new(None);
        let a = KeyAction::Key {
            modifiers: modifier::CTRL | modifier::SHIFT,
            usage: 0x06,
        };
        assert_eq!(e.describe(a), "Ctrl + Shift + C");
    }

    #[test]
    fn edited_keymap_still_encodes() {
        let mut e = KeymapEditor::new(None);
        e.set_action("A", KeyAction::Disabled);
        e.set_action("Esc", KeyAction::Mouse { button: 2 });
        assert!(hub_protocol::ops::keymap::encode(e.current_map()).is_ok());
    }
}
