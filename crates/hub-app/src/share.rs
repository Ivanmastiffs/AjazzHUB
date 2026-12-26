//! Profiles as files, the same for every device: the «Importa» and «Esporta»
//! buttons with their Windows dialogs, files dropped on a page, and the
//! envelope that says which device a file is for.

use crate::ui_kit as kit;
use eframe::egui;
use hub_i18n::tr;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

/// Version of the envelope written by this build.
const VERSION: u64 = 1;
/// Largest profile file read.
pub const LIMIT: u64 = 32 * 1024 * 1024;

/// What the user chose.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Picked {
    /// Import this file.
    Import(PathBuf),
    /// Write the profile here.
    Export(PathBuf),
}

/// The two buttons and the dialog they opened.
#[derive(Default)]
pub struct Share {
    dialog: Option<Receiver<Option<Picked>>>,
}

impl Share {
    /// Both buttons on one row. `name` is the profile to export, if any;
    /// `extensions` are those of the files that can be imported.
    pub fn buttons(
        &mut self,
        ui: &mut egui::Ui,
        enabled: bool,
        name: Option<&str>,
        extensions: &'static [&'static str],
    ) -> Option<Picked> {
        let picked = self.poll();
        let enabled = enabled && self.dialog.is_none();
        let gap = ui.spacing().item_spacing.x;
        let size = egui::vec2(((ui.available_width() - gap) / 2.0).min(150.0), 30.0);
        ui.horizontal(|ui| {
            let button = |text| egui::Button::new(text).min_size(size);
            if ui
                .add_enabled(enabled, button(tr("Importa", "Import")))
                .on_hover_text(tr(
                    "Da un file, anche trascinandolo qui",
                    "From a file, which can also be dropped here",
                ))
                .clicked()
            {
                self.open(ui.ctx(), move || {
                    rfd::FileDialog::new()
                        .set_title(tr("Importa un profilo", "Import a profile"))
                        .add_filter(tr("Profili", "Profiles"), extensions)
                        .pick_file()
                        .map(Picked::Import)
                });
            }
            if ui
                .add_enabled(enabled && name.is_some(), button(tr("Esporta", "Export")))
                .on_hover_text(tr(
                    "Salva il profilo in un file",
                    "Saves the profile to a file",
                ))
                .clicked()
            {
                let file = file_name(name.unwrap_or_default());
                self.open(ui.ctx(), move || {
                    rfd::FileDialog::new()
                        .set_title(tr("Esporta il profilo", "Export the profile"))
                        .add_filter(tr("Profili", "Profiles"), &["json"])
                        .set_file_name(file)
                        .save_file()
                        .map(Picked::Export)
                });
            }
        });
        picked
    }

    /// The dialog has a thread of its own: the app goes on meanwhile.
    fn open(
        &mut self,
        ctx: &egui::Context,
        dialog: impl FnOnce() -> Option<Picked> + Send + 'static,
    ) {
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(dialog());
            ctx.request_repaint();
        });
        self.dialog = Some(rx);
    }

    fn poll(&mut self) -> Option<Picked> {
        let answer = match self.dialog.as_ref()?.try_recv() {
            Err(TryRecvError::Empty) => return None,
            answer => answer.ok().flatten(),
        };
        self.dialog = None;
        answer
    }
}

/// The section of the pages that show one profile at a time.
pub fn section(
    ui: &mut egui::Ui,
    share: &mut Share,
    enabled: bool,
    name: Option<&str>,
) -> Option<Picked> {
    kit::section(ui, tr("Importa ed esporta", "Import and export"), |ui| {
        share.buttons(ui, enabled, name, &["json"])
    })
}

/// The files dropped on the window in this frame.
pub fn dropped(ui: &egui::Ui) -> Vec<PathBuf> {
    ui.input(|i| {
        let files = i.raw.dropped_files.iter();
        files.map(|f| f.path().to_path_buf()).collect()
    })
}

/// `name` as Windows accepts it for a file, with the extension.
fn file_name(name: &str) -> String {
    let good = |c: char| !c.is_control() && !r#"<>:"/\|?*"#.contains(c);
    let name: String = name
        .chars()
        .map(|c| if good(c) { c } else { '-' })
        .collect();
    let name = name.trim().trim_matches('.');
    let name = if name.is_empty() {
        tr("Profilo", "Profile")
    } else {
        name
    };
    format!("{name}.json")
}

/// Writes the profile `content` of `device`, whole or not at all.
pub fn write(path: &Path, device: &str, name: &str, content: Value) -> Result<(), String> {
    let all = json!({
        "app": "AJAZZ HUB",
        "version": VERSION,
        "device": device,
        "name": name,
        "profile": content,
    });
    let text = serde_json::to_string_pretty(&all).map_err(|e| e.to_string())?;
    let mut partial = path.as_os_str().to_owned();
    partial.push(".tmp");
    let partial = PathBuf::from(partial);
    std::fs::write(&partial, text)
        .and_then(|()| std::fs::rename(&partial, path))
        .map_err(|e| {
            let _ = std::fs::remove_file(&partial);
            e.to_string()
        })
}

/// The name and the content of a file written by [`write`] for `device`.
pub fn read(path: &Path, device: &str) -> Result<(String, Value), String> {
    let size = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if size > LIMIT {
        return Err(tr("il file è troppo grande", "the file is too big").into());
    }
    let raw = std::fs::read(path).map_err(|e| e.to_string())?;
    let mut all: Value = serde_json::from_slice(&raw).map_err(|_| not_a_profile())?;
    if let Some(other) = other_device(&all, device) {
        return Err(other);
    }
    if all["device"] != device || !all["profile"].is_object() {
        return Err(not_a_profile());
    }
    if all["version"].as_u64().is_none_or(|v| v > VERSION) {
        return Err(tr(
            "il file viene da una versione più recente dell'app",
            "the file comes from a newer version of the app",
        )
        .into());
    }
    let name = all["name"].as_str().map(str::trim).unwrap_or_default();
    let name = if name.is_empty() {
        path.file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default()
    } else {
        name.to_owned()
    };
    let name = name.chars().filter(|c| !c.is_control()).take(60).collect();
    Ok((name, all["profile"].take()))
}

fn not_a_profile() -> String {
    tr(
        "il file non è un profilo di questa periferica",
        "the file is not a profile of this device",
    )
    .into()
}

/// The file says it is for a device other than `device`.
fn other_device(all: &Value, device: &str) -> Option<String> {
    let other = all.get("device")?.as_str().filter(|d| *d != device)?;
    let other: String = other.chars().take(40).collect();
    Some(tr!(
        "è un profilo per {other}",
        "it is a profile for {other}"
    ))
}

/// Why the file at `path`, which has no envelope for `device`, is for
/// another one; `None` if it does not say so.
pub fn wrong_device(path: &Path, device: &str) -> Option<String> {
    if std::fs::metadata(path).ok()?.len() > LIMIT {
        return Some(tr("il file è troppo grande", "the file is too big").into());
    }
    let all: Value = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    other_device(&all, device)
}

pub fn exported(name: &str, path: &Path) -> String {
    tr!(
        "Profilo «{name}» esportato in {}",
        "Profile “{name}” exported to {}",
        path.display()
    )
}

pub fn export_failed(e: impl std::fmt::Display) -> String {
    tr!("Esportazione non riuscita: {e}", "Export failed: {e}")
}

pub fn import_failed(e: impl std::fmt::Display) -> String {
    tr!("Importazione non riuscita: {e}", "Import failed: {e}")
}

/// Added to the message when `n` of the `what` were left as they come.
pub fn left_out(n: usize, what: &str) -> String {
    if n == 0 {
        return String::new();
    }
    tr!(
        ". {what} non trasferibili, lasciati predefiniti: {n}",
        ". {what} that cannot be carried, left at their default: {n}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_read_back_only_for_their_device() {
        let dir = std::env::temp_dir().join(format!("hub-share-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.json");
        write(&file, "AK33", "Gioco", json!({"keys": 1})).unwrap();
        write(&file, "AK33", "Gioco", json!({"keys": 2})).unwrap();
        assert_eq!(
            read(&file, "AK33").unwrap(),
            ("Gioco".to_owned(), json!({"keys": 2}))
        );
        assert!(read(&file, "AJ179").unwrap_err().contains("AK33"));
        assert!(wrong_device(&file, "AK820").is_some());
        assert_eq!(wrong_device(&file, "AK33"), None);
        for bad in [
            "",
            "{}",
            "[1]",
            r#"{"device":"AK33","version":1}"#,
            r#"{"device":"AK33","version":2,"profile":{}}"#,
        ] {
            std::fs::write(&file, bad).unwrap();
            assert!(read(&file, "AK33").is_err(), "{bad}");
        }
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "nothing left");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn names_become_file_names() {
        assert_eq!(file_name("Gioco"), "Gioco.json");
        assert_eq!(file_name(" a/b:c? "), "a-b-c-.json");
        assert_eq!(file_name(".."), "Profilo.json");
    }
}
