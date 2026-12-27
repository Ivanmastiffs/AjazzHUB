//! What the browser and Explorer hand to the app: links of Elgato's store
//! and files of plugins (see `takeover`).
//!
//! The store gives no file, only a number that Elgato's program turns into a
//! plugin with the account of the user. So it is that program that is asked
//! to download it; what it installs is then copied here. Protected plugins
//! stay with it.

use super::model::new_id;
use super::package::{self, Unpacked};
use super::{pc, takeover};
use hub_i18n::tr;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

const LONGEST: usize = 8192;
/// The user may have to sign in first.
const PATIENCE: Duration = Duration::from_secs(20 * 60);
/// One left here longer ago was for a copy of the app that never read it.
const STALE: Duration = Duration::from_secs(120);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Link {
    /// Of the store: the whole link.
    Install(String),
    /// For a plugin: its name, and what follows it.
    Message {
        plugin: String,
        rest: String,
        whole: String,
    },
    File(PathBuf),
    /// Anything else Elgato's program is asked.
    Other(String),
}

/// A link or a file of a plugin; anything else is not for here.
pub fn read(text: &str) -> Option<Link> {
    if text.len() > LONGEST || text.chars().any(char::is_control) {
        return None;
    }
    let scheme = "streamdeck://";
    if text
        .get(..scheme.len())
        .is_some_and(|s| s.eq_ignore_ascii_case(scheme))
    {
        let whole = text.to_owned();
        let path = &text[scheme.len()..];
        let plain = |s: &str| {
            let fits = |b: u8| b.is_ascii_alphanumeric() || b"-_.".contains(&b);
            !s.is_empty() && s.len() <= 200 && s.bytes().all(fits)
        };
        let name = |s: &str| s.find(['/', '?', '#']).unwrap_or(s.len());
        if let Some(rest) = path.strip_prefix("plugins/install/")
            && plain(&rest[..name(rest)])
        {
            return Some(Link::Install(whole));
        }
        if let Some(rest) = path.strip_prefix("plugins/message/") {
            let (plugin, rest) = rest.split_at(name(rest));
            if plain(plugin) && !plugin.contains("..") {
                return Some(Link::Message {
                    plugin: plugin.to_owned(),
                    rest: rest.to_owned(),
                    whole,
                });
            }
        }
        return Some(Link::Other(whole));
    }
    let file = Path::new(text);
    let named = file.extension()?.eq_ignore_ascii_case("streamDeckPlugin");
    (named && file.is_absolute()).then(|| Link::File(file.to_owned()))
}

impl Link {
    /// The window stays where it is.
    pub fn is_quiet(&self) -> bool {
        match self {
            Link::Install(_) | Link::File(_) => false,
            Link::Message { rest, .. } => {
                let query = rest.split('#').next().unwrap_or_default();
                let query = query.split_once('?').map_or("", |(_, q)| q);
                query.split('&').any(|p| p == "streamdeck=hidden")
            }
            Link::Other(_) => true,
        }
    }
}

fn inbox(data: &Path) -> PathBuf {
    data.join("incoming")
}

/// Leaves what this copy of the app was started with to the one that will
/// read it: itself, or the one already open.
pub fn leave(data: &Path, words: impl Iterator<Item = String>) {
    for text in words.filter(|w| read(w).is_some()) {
        let name = inbox(data).join(new_id().to_string());
        let whole = std::fs::create_dir_all(inbox(data))
            .and_then(|()| std::fs::write(name.with_extension("part"), text))
            // Never read half written.
            .and_then(|()| {
                std::fs::rename(name.with_extension("part"), name.with_extension("txt"))
            });
        if let Err(e) = whole {
            tracing::warn!(error = %e, "stream deck: a link was lost");
        }
    }
}

/// What was left, once.
pub fn collect(data: &Path) -> Vec<Link> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(inbox(data))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "txt"))
        .collect();
    files.sort();
    let take = |file: &PathBuf| {
        let age = std::fs::metadata(file).and_then(|m| m.modified()).ok()?;
        let text = std::fs::read_to_string(file);
        let _ = std::fs::remove_file(file);
        let old = age.elapsed().is_ok_and(|a| a > STALE);
        read(&text.ok()?).filter(|_| !old)
    };
    files.iter().filter_map(take).collect()
}

fn ask_elgato(link: &str) -> Result<PathBuf, String> {
    let exe = takeover::elgato_exe().ok_or_else(|| {
        tr(
            "Il negozio consegna i plugin solo attraverso il programma Elgato, che su questo PC non c'è. Puoi installare quelli che si scaricano come file.",
            "The store only delivers plugins through Elgato's program, which this PC does not have. You can install those that download as a file.",
        )
        .to_owned()
    })?;
    Command::new(&exe)
        .arg(link)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(exe)
}

/// It is for Elgato's program after all.
pub fn pass_on(link: &str) {
    if let Err(e) = ask_elgato(link) {
        tracing::warn!(error = %e, "stream deck: a link for nobody");
    }
}

type Stamp = (Option<SystemTime>, u64);

/// The plugins in a folder, and when each was put there.
fn look(folder: &Path) -> HashMap<String, Stamp> {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    entries
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let about = std::fs::metadata(e.path().join("manifest.json")).ok()?;
            let stamp = (about.modified().ok(), about.len());
            name.ends_with(".sdPlugin").then_some((name, stamp))
        })
        .collect()
}

/// The one that came since `before`.
fn newcomer(
    before: &HashMap<String, Stamp>,
    now: &HashMap<String, Stamp>,
    own: &[String],
) -> Option<String> {
    let mut new: Vec<&String> = now
        .iter()
        .filter(|(name, stamp)| before.get(*name) != Some(stamp) && !own.contains(name))
        .map(|(name, _)| name)
        .collect();
    // One never seen before one that was renewed.
    new.sort_by_key(|n| (before.contains_key(*n), n.as_str()));
    new.first().map(|n| (*n).clone())
}

/// How much is in a folder: it grows while it is being written.
fn weight(folder: &Path, depth: usize) -> (u64, u64) {
    let mut out = (0, 0);
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    for entry in entries.filter(|_| depth < 40) {
        let Ok(about) = entry.metadata() else {
            continue;
        };
        let (files, bytes) = if about.is_dir() {
            weight(&entry.path(), depth + 1)
        } else {
            (1, about.len())
        };
        out = (out.0 + files, out.1 + bytes);
    }
    out
}

/// Those that come with Elgato's program, which it puts back at each start.
fn own_ones(exe: &Path) -> Vec<String> {
    let folder = exe.with_file_name("Distributables");
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let names = entries.filter_map(|e| e.file_name().into_string().ok());
    names
        .filter_map(|n| Some(format!("{}.sdPlugin", n.strip_suffix(".streamDeckPlugin")?)))
        .collect()
}

/// Has Elgato's program download what a link of the store is about, and
/// copies it beside `plugins`. Nothing if it was given up.
pub fn fetch(
    link: &str,
    plugins: &Path,
    stop: &AtomicBool,
) -> Result<Option<Box<Unpacked>>, String> {
    pc::start_thread();
    let roaming = std::env::var_os("APPDATA").ok_or("APPDATA")?;
    let folder = Path::new(&roaming).join(package::ELGATO);
    let before = look(&folder);
    let was_open = !hub_device::streamdeck::elgato_program().is_empty();
    let own = own_ones(&ask_elgato(link)?);
    let since = Instant::now();
    let mut last = None;
    let mut still = 0;
    let name = loop {
        if stop.load(Ordering::Relaxed) {
            return Ok(None);
        }
        if since.elapsed() > PATIENCE {
            return Err(tr(
                "Dal negozio non è arrivato nessun plugin. Se nel programma Elgato c'è, puoi copiarlo da questa pagina.",
                "No plugin came from the store. If Elgato's program has it, you can copy it from this page.",
            )
            .to_owned());
        }
        std::thread::sleep(Duration::from_millis(500));
        let new = newcomer(&before, &look(&folder), &own);
        let new = new.map(|n| (weight(&folder.join(&n), 0), n));
        still = if new.is_some() && new == last {
            still + 1
        } else {
            0
        };
        // All there: nothing was added for a while.
        if still >= 4
            && let Some((_, name)) = new
        {
            break name;
        }
        last = new;
    };
    let copied = package::unpack(&folder.join(name), plugins);
    // It takes the device for itself while it is open.
    if !was_open {
        pc::quit(&hub_device::streamdeck::elgato_program());
    }
    copied.map(|new| Some(Box::new(new)))
}

#[cfg(test)]
mod tests {
    use super::super::package::tests::{Here, manifest, plugin};
    use super::*;

    #[test]
    fn links_are_told_apart() {
        let install = "streamdeck://plugins/install/0b1c-22";
        assert_eq!(read(install), Some(Link::Install(install.into())));
        let whole = "StreamDeck://plugins/message/org.lamp/auth?code=1&streamdeck=hidden#x";
        let message = read(whole).unwrap();
        assert!(message.is_quiet());
        assert_eq!(
            message,
            Link::Message {
                plugin: "org.lamp".into(),
                rest: "/auth?code=1&streamdeck=hidden#x".into(),
                whole: whole.into(),
            }
        );
        let loud = read("streamdeck://plugins/message/org.lamp?a=1#streamdeck=hidden");
        assert!(!loud.unwrap().is_quiet());
        for odd in [
            "streamdeck://plugins/install/",
            "streamdeck://plugins/message/..%5Cx",
            "streamdeck://plugins/message/../x",
            "streamdeck://open",
        ] {
            assert_eq!(read(odd), Some(Link::Other(odd.into())), "{odd}");
        }
        let file = r"C:\Downloads\a b.streamDeckPlugin";
        assert_eq!(read(file), Some(Link::File(file.into())));
        for no in ["--autostart", "a.streamDeckPlugin", r"C:\a.exe", "", "è\n"] {
            assert_eq!(read(no), None, "{no}");
        }
        assert_eq!(read(&format!("{install}{}", "a".repeat(LONGEST))), None);
    }

    #[test]
    fn what_is_left_is_read_once() {
        let here = Here::new("inbox");
        let words = ["--autostart", "streamdeck://a", "streamdeck://b"];
        leave(&here.0, words.iter().map(|w| (*w).to_owned()));
        let read: Vec<Link> = collect(&here.0);
        assert_eq!(read.len(), 2);
        assert_eq!(read[0], Link::Other("streamdeck://a".into()));
        assert!(collect(&here.0).is_empty());
    }

    #[test]
    fn the_one_just_installed_is_found() {
        let here = Here::new("arrivals");
        plugin(&here.0.join("org.old.sdPlugin"), &manifest());
        let before = look(&here.0);
        assert_eq!(before.len(), 1);
        assert_eq!(newcomer(&before, &look(&here.0), &[]), None);
        for name in ["com.elgato.own", "org.new"] {
            plugin(&here.0.join(format!("{name}.sdPlugin")), &manifest());
        }
        let own = ["com.elgato.own.sdPlugin".to_owned()];
        let found = newcomer(&before, &look(&here.0), &own);
        assert_eq!(found.as_deref(), Some("org.new.sdPlugin"));
        assert!(weight(&here.0, 0).0 > 3);
    }
}
