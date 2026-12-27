//! The store of free plugins: the public catalogue of the OpenAction project
//! (github.com/OpenActionAPI/plugins), read when its page is opened and never
//! kept. It only lists plugins whose source is on GitHub; each is downloaded
//! from the page of its author.

use super::draw;
use super::engine::{Engine, State};
use super::package::{self, Unpacked};
use super::page::{Arrival, Desk};
use super::pc;
use crate::configurator::photo_view;
use crate::http;
use crate::theme::{self, palette};
use crate::ui_kit::{self as kit, Icon};
use eframe::egui::{self, Color32, Rect, RichText, Sense, TextureHandle, Vec2, pos2, vec2};
use hub_i18n::tr;
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

const CATALOGUE: &str = "https://openactionapi.github.io/plugins/";
const GITHUB: &str = "https://github.com/";
const CATALOGUE_LIMIT: usize = 8 << 20;
const ICON_LIMIT: usize = 1 << 20;
const PLUGIN_LIMIT: usize = 400 << 20;
/// Rows added at a time, and icons asked for together.
const ROWS: usize = 20;
const TOGETHER: usize = 4;

/// A plugin of the catalogue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    id: String,
    name: String,
    author: String,
    description: String,
    /// `owner/name` on GitHub.
    repository: String,
    /// Its file, when it is not among the releases.
    file: Option<String>,
    with_ai: bool,
}

/// An icon, and whether it is of one colour.
pub type Cover = (image::RgbaImage, bool);

#[derive(Default)]
pub struct Store {
    pub offers: Option<Result<Vec<Offer>, String>>,
    asked: bool,
    search: String,
    more: usize,
    /// None: on its way, or not there.
    covers: HashMap<String, Option<(TextureHandle, bool)>>,
    pub coming: usize,
    /// The one being downloaded, and how much of it is here, in hundredths.
    pub getting: Option<(String, Arc<AtomicU32>)>,
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_ascii_alphanumeric())
}

/// Not for other systems, nor there to have another device recognised by
/// another program. The catalogue does not say it apart.
fn suits(name: &str, description: &str) -> bool {
    const SYSTEMS: [&str; 11] = [
        "linux",
        "pipewire",
        "kde",
        "gnome",
        "macos",
        "osx",
        "osa",
        "apple",
        "applescript",
        "xcode",
        "finder",
    ];
    const DEVICES: [&str; 5] = [
        "-family devices",
        "device support",
        "device plugin",
        "ulanzi",
        "opendeck plugin for the mirabox",
    ];
    let text = format!("{name} {description}").to_lowercase();
    let elsewhere = words(&text).any(|w| SYSTEMS.contains(&w));
    let here = words(&text).any(|w| w == "windows");
    (here || !elsewhere) && !DEVICES.iter().any(|d| text.contains(d))
}

/// `owner/name` of an address on GitHub.
fn repository(address: &str) -> Option<String> {
    let path = address.strip_prefix(GITHUB)?.trim_end_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    let (owner, name) = path.split_once('/')?;
    let plain = |s: &str| {
        let fits = |c: char| c.is_ascii_alphanumeric() || "-_.".contains(c);
        !s.is_empty() && !s.starts_with('.') && s.chars().all(fits)
    };
    (plain(owner) && plain(name)).then(|| path.to_owned())
}

fn read(bytes: &[u8]) -> Result<Vec<Offer>, String> {
    let all: serde_json::Map<String, Value> =
        serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    let mut offers: Vec<Offer> = (all.into_iter())
        .filter_map(|(id, about)| {
            let text = |key: &str| about[key].as_str().unwrap_or_default().trim().to_owned();
            let (name, description) = (text("name"), text("description"));
            let file = text("download_url");
            let fits = package::is_id(&id) && !name.is_empty() && suits(&name, &description);
            fits.then_some(())?;
            Some(Offer {
                repository: repository(&text("repository"))?,
                author: text("author"),
                file: file.starts_with(GITHUB).then_some(file),
                with_ai: about["flags"]["ai_assisted"] == true,
                id,
                name,
                description,
            })
        })
        .collect();
    offers.sort_by_key(|o| o.name.to_lowercase());
    Ok(offers)
}

fn page(address: &str, limit: usize) -> Result<Vec<u8>, String> {
    let answer = http::get(address, limit, |_| {})?;
    match answer.status {
        200 => Ok(answer.body),
        403 | 429 => Err(tr(
            "GitHub ha avuto troppe richieste da questa rete: riprova tra un'ora.",
            "GitHub had too many requests from this network: try again in an hour.",
        )
        .to_owned()),
        status => Err(format!("HTTP {status}")),
    }
}

#[derive(Debug, PartialEq, Eq)]
struct File {
    address: String,
    size: usize,
    sha256: Option<String>,
}

/// The file of a release to install here, among those for other systems and
/// for other programs.
fn best(files: &[Value], id: &str) -> Option<File> {
    const OTHERS: [&str; 12] = [
        "mac",
        "macos",
        "osx",
        "darwin",
        "linux",
        "arm64",
        "aarch64",
        "source",
        "extension",
        "debug",
        "debugging",
        "symbols",
    ];
    let id = id.to_lowercase();
    let mark = |file: &&Value| {
        let name = file["name"].as_str()?.to_lowercase();
        let own = name.starts_with(&id);
        let rest = name.replace(&id, " ");
        let packed = name.ends_with(".streamdeckplugin");
        let zip = name.ends_with(".zip") && (own || rest.contains("deck"));
        let fits = (packed || zip) && !words(&rest).any(|w| OTHERS.contains(&w));
        fits.then(|| u8::from(packed) * 4 + u8::from(own) * 2 + u8::from(rest.contains("win")))
    };
    let (_, file) = (files.iter())
        .filter_map(|f| Some((mark(&f)?, f)))
        // The first of those that are as good.
        .rev()
        .max_by_key(|(mark, _)| *mark)?;
    let address = file["browser_download_url"].as_str()?;
    let digest = file["digest"].as_str().unwrap_or_default();
    Some(File {
        address: (address.starts_with(GITHUB)).then(|| address.to_owned())?,
        size: file["size"].as_u64().unwrap_or(0) as usize,
        sha256: digest.strip_prefix("sha256:").map(str::to_lowercase),
    })
}

/// The newest release with a file for here; a trial one only without others.
fn newest(releases: &Value, id: &str) -> Option<File> {
    let all = releases.as_array()?;
    let with = |trial: bool| {
        (all.iter())
            .filter(|r| r["draft"] != true && (r["prerelease"] == true) == trial)
            .find_map(|r| best(r["assets"].as_array()?, id))
    };
    with(false).or_else(|| with(true))
}

/// Downloads a plugin, to be looked at. What the author published is checked
/// for damage, and must be the plugin that was asked for.
fn get(offer: &Offer, done: &AtomicU32, plugins: &Path) -> Result<Unpacked, String> {
    let file = match &offer.file {
        Some(address) => File {
            address: address.clone(),
            size: 0,
            sha256: None,
        },
        None => {
            let address = format!(
                "https://api.github.com/repos/{}/releases?per_page=10",
                offer.repository
            );
            let releases = serde_json::from_slice(&page(&address, CATALOGUE_LIMIT)?)
                .map_err(|e| e.to_string())?;
            newest(&releases, &offer.id).ok_or_else(|| {
                tr(
                    "L'autore non ha pubblicato un file per Windows.",
                    "The author has not published a file for Windows.",
                )
                .to_owned()
            })?
        }
    };
    let answer = http::get(&file.address, PLUGIN_LIMIT, |bytes| {
        let part = (bytes * 100).checked_div(file.size);
        done.store(part.unwrap_or(0) as u32, Ordering::Relaxed);
    })?;
    if answer.status != 200 {
        return Err(format!("HTTP {}", answer.status));
    }
    if let Some(right) = &file.sha256
        && crate::updates::sha256(&answer.body)? != *right
    {
        return Err(tr("File danneggiato.", "Damaged file.").to_owned());
    }
    let new = package::unpack_bytes(&answer.body, plugins)?;
    if new.plugin.id.eq_ignore_ascii_case(&offer.id) {
        Ok(new)
    } else {
        Err(tr(
            "Il file scaricato non è il plugin del catalogo: non è stato installato.",
            "The downloaded file is not the plugin of the catalogue: it was not installed.",
        )
        .to_owned())
    }
}

impl Desk {
    fn open_store(&mut self) {
        self.shelf.store.asked = true;
        self.shelf.store.offers = None;
        self.work(|| {
            let list = page(&format!("{CATALOGUE}catalogue.json"), CATALOGUE_LIMIT);
            Some(Arrival::Offers(list.and_then(|l| read(&l))))
        });
    }

    fn get_offer(&mut self, offer: Offer, engine: &Engine) {
        self.said = None;
        self.shelf.busy = true;
        let done = Arc::new(AtomicU32::new(0));
        self.shelf.store.getting = Some((offer.id.clone(), done.clone()));
        let shared = engine.shared.clone();
        self.work(move || {
            let new = get(&offer, &done, &shared.host.folder);
            Some(Arrival::Got(new.map(Box::new)))
        });
    }

    pub fn keep_cover(&mut self, id: String, cover: Option<Cover>) {
        let store = &mut self.shelf.store;
        store.coming = store.coming.saturating_sub(1);
        let ctx = &self.ctx;
        let cover = cover.map(|(i, plain)| (photo_view::mipmapped(ctx, "offer-icon", &i), plain));
        store.covers.insert(id, cover);
    }

    /// The icon of a plugin; asked for the first time it is seen.
    fn cover(&mut self, painter: &egui::Painter, rect: Rect, id: &str, ink: Color32) {
        let store = &mut self.shelf.store;
        match store.covers.get(id) {
            Some(Some((texture, plain))) => {
                let whole = Rect::from_min_max(egui::Pos2::ZERO, pos2(1.0, 1.0));
                let tint = if *plain { ink } else { Color32::WHITE };
                painter.image(texture.id(), rect, whole, tint);
                return;
            }
            None if store.coming < TOGETHER => {
                store.coming += 1;
                store.covers.insert(id.to_owned(), None);
                let id = id.to_owned();
                self.work(move || {
                    let bytes = page(&format!("{CATALOGUE}icons/{id}.png"), ICON_LIMIT);
                    let cover = bytes.ok().and_then(|b| draw::icon(&b));
                    Some(Arrival::Cover(id, cover))
                });
            }
            _ => {}
        }
        kit::paint_icon(
            painter,
            rect.shrink(6.0),
            Icon::Plug,
            ink.gamma_multiply(0.4),
        );
    }

    pub fn store(&mut self, ui: &mut egui::Ui, state: &State, engine: &Engine) {
        if !self.shelf.store.asked {
            self.open_store();
        }
        let p = palette(ui);
        kit::section(ui, tr("Negozio", "Store"), |ui| {
            kit::note(
                ui,
                tr(
                    "Plugin gratuiti con il codice pubblico, dal catalogo OpenAction. Si scaricano dalla pagina dell'autore: nessuno li ha provati uno per uno con questa app.",
                    "Free plugins with public code, from the OpenAction catalogue. They come from the page of their author: nobody has tried them one by one with this app.",
                ),
            );
            ui.add_space(6.0);
            let store = &mut self.shelf.store;
            let field = egui::TextEdit::singleline(&mut store.search)
                .hint_text(tr("Cerca un plugin", "Search plugins"))
                .desired_width(f32::INFINITY)
                .margin(vec2(10.0, 7.0));
            if ui.add(field).changed() {
                store.more = 0;
            }
            ui.add_space(8.0);
            let search = store.search.trim().to_lowercase();
            let offers: Vec<Offer> = match &store.offers {
                None => {
                    kit::note(ui, tr("Un momento…", "One moment…"));
                    return;
                }
                Some(Err(why)) => {
                    let words = tr("Il catalogo non si apre", "The catalogue does not open");
                    ui.label(
                        RichText::new(format!("{words}: {why}"))
                            .small()
                            .color(p.error),
                    );
                    if ui.button(tr("Riprova", "Try again")).clicked() {
                        self.open_store();
                    }
                    return;
                }
                Some(Ok(all)) => (all.iter())
                    .filter(|o| {
                        [&o.name, &o.author, &o.description]
                            .iter()
                            .any(|t| t.to_lowercase().contains(&search))
                    })
                    .cloned()
                    .collect(),
            };
            if offers.is_empty() {
                kit::note(ui, tr("Nessun plugin trovato.", "No plugins found."));
            }
            let seen = ROWS * (store.more + 1);
            for offer in offers.iter().take(seen) {
                self.offer(ui, state, engine, offer);
                kit::divider(ui);
            }
            if offers.len() > seen {
                let words = tr("Mostra altri", "Show more");
                let button = ui.button(format!("{words} ({})", offers.len() - seen));
                if button.clicked() {
                    self.shelf.store.more += 1;
                }
            }
        });
    }

    fn offer(&mut self, ui: &mut egui::Ui, state: &State, engine: &Engine, offer: &Offer) {
        let p = palette(ui);
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::hover());
            self.cover(ui.painter(), rect.shrink(2.0), &offer.id, p.text);
            ui.add_space(4.0);
            let width = (ui.available_width() - 150.0).max(80.0);
            ui.allocate_ui(vec2(width, 40.0), |ui| {
                ui.set_width(width);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    let name = RichText::new(&offer.name)
                        .font(theme::semibold(14.0))
                        .color(p.text);
                    ui.add(egui::Label::new(name).truncate());
                    let mut about = offer.author.clone();
                    if offer.with_ai {
                        about.push_str(tr(" · fatto anche con l'IA", " · made with AI too"));
                    }
                    let about = RichText::new(about).small().color(p.text_muted);
                    ui.add(egui::Label::new(about).truncate());
                });
            });
            let right = egui::Layout::right_to_left(egui::Align::Center);
            ui.with_layout(right, |ui| {
                let same = |i: &str| i.eq_ignore_ascii_case(&offer.id);
                let getting = self.shelf.store.getting.as_ref();
                if let Some((_, done)) = getting.filter(|(id, _)| same(id)) {
                    let done = done.load(Ordering::Relaxed).min(100);
                    let words = if done == 0 {
                        tr("Scarico…", "Downloading…").to_owned()
                    } else {
                        format!("{done}%")
                    };
                    ui.label(RichText::new(words).color(p.text_muted));
                } else if state.plugins.iter().any(|o| same(&o.id)) {
                    let words = tr("Installato", "Installed");
                    ui.label(RichText::new(words).color(p.success));
                } else {
                    let button = egui::Button::new(tr("Installa", "Install"));
                    if ui.add_enabled(!self.shelf.busy, button).clicked() {
                        self.get_offer(offer.clone(), engine);
                    }
                }
                let words = tr("Apri la pagina dell'autore", "Open the author's page");
                if ui.small_button("GitHub").on_hover_text(words).clicked()
                    && let Err(e) = pc::website(&format!("{GITHUB}{}", offer.repository), true)
                {
                    self.said = Some((e, false));
                }
            });
        });
        if !offer.description.is_empty() {
            kit::note(ui, &offer.description);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_catalogue_is_read() {
        let list = json!({
            "org.lamp": {"name": "lamp", "author": "Me", "description": "A lamp",
                         "repository": "https://github.com/me/lamp.git",
                         "flags": {"ai_assisted": true}},
            "org.a": {"name": "A", "author": "Me", "description": null,
                      "repository": "https://github.com/me/a",
                      "download_url": "https://github.com/me/a/raw/x.streamDeckPlugin"},
            "org.b": {"name": "B", "repository": "https://github.com/me/b",
                      "download_url": "https://elsewhere.org/x.streamDeckPlugin"},
            "org.linux": {"name": "Media", "description": "For Linux.",
                          "repository": "https://github.com/me/l"},
            "org.both": {"name": "Both", "description": "macOS and Windows",
                         "repository": "https://github.com/me/both"},
            "../up": {"name": "Up", "repository": "https://github.com/me/up"},
            "org.other": {"name": "Other", "repository": "https://github.com/me/a/../b"},
            "org.site": {"name": "Site", "repository": "https://site.org/me/a"},
        });
        let offers = read(list.to_string().as_bytes()).unwrap();
        let ids: Vec<&str> = offers.iter().map(|o| o.id.as_str()).collect();
        assert_eq!(ids, ["org.a", "org.b", "org.both", "org.lamp"]);
        assert!(offers[0].file.is_some() && offers[1].file.is_none());
        assert_eq!(offers[3].repository, "me/lamp");
        assert!(offers[3].with_ai && !offers[0].with_ai);
        assert!(read(b"[]").is_err());
    }

    #[test]
    fn other_devices_and_systems_are_left_out() {
        assert!(suits(
            "Unity",
            "Stream Deck plugin allowing support for actions"
        ));
        assert!(suits("Audio Mute", "Toggle mute for audio devices"));
        assert!(!suits(
            "N3",
            "Unofficial OpenDeck plugin for N3-family devices"
        ));
        assert!(!suits("Finder Tags", ""));
        assert!(suits("Pathfinder", ""));
    }

    #[test]
    fn the_right_file_is_chosen() {
        let file = |name: &str| {
            json!({"name": name, "size": 5, "digest": "sha256:AB",
                   "browser_download_url": format!("https://github.com/me/x/{name}")})
        };
        let pick = |names: &[&str]| {
            let files: Vec<Value> = names.iter().map(|n| file(n)).collect();
            best(&files, "org.mac.x").map(|f| f.address.rsplit('/').next().unwrap().to_owned())
        };
        let own = "org.mac.x.streamDeckPlugin";
        assert_eq!(pick(&["org.mac.x.mac.streamDeckPlugin", own]).unwrap(), own);
        assert_eq!(
            pick(&["org.mac.x-DEBUG.streamDeckPlugin", own]).unwrap(),
            own
        );
        assert_eq!(
            pick(&["chrome-extension-1.zip", own, "a.xpi"]).unwrap(),
            own
        );
        assert_eq!(pick(&["org.mac.x.zip"]).unwrap(), "org.mac.x.zip");
        assert_eq!(pick(&["Tool.zip", "x.zip.sha256"]), None);
        let release =
            |trial: bool, name: &str| json!({"prerelease": trial, "assets": [file(name)]});
        let all = json!([release(true, "b.streamDeckPlugin"), release(false, own)]);
        let found = newest(&all, "org.mac.x").unwrap();
        assert!(found.address.ends_with(own));
        assert_eq!((found.size, found.sha256.as_deref()), (5, Some("ab")));
        assert_eq!(newest(&json!({"message": "Not Found"}), "a"), None);
    }

    /// Asks the real servers, and only for lists and an icon:
    /// `cargo test -p hub-app -- --ignored online`.
    #[test]
    #[ignore]
    fn online_catalogue() {
        let list = page(&format!("{CATALOGUE}catalogue.json"), CATALOGUE_LIMIT).unwrap();
        let offers = read(&list).unwrap();
        println!("{} plugins", offers.len());
        assert!(offers.len() > 100);
        let icon = page(
            &format!("{CATALOGUE}icons/{}.png", offers[0].id),
            ICON_LIMIT,
        );
        assert!(draw::icon(&icon.unwrap()).is_some());
        let step = offers.len() / 12;
        for offer in offers.iter().step_by(step).filter(|o| o.file.is_none()) {
            let address = format!(
                "https://api.github.com/repos/{}/releases?per_page=10",
                offer.repository
            );
            let found = page(&address, CATALOGUE_LIMIT)
                .map(|r| newest(&serde_json::from_slice(&r).unwrap(), &offer.id));
            println!("{} {:?}", offer.id, found);
        }
    }
}
