//! Who opens the links of Elgato's store (`streamdeck://`) and the files of
//! plugins: written for this user only, over what Elgato's installer wrote
//! for everybody, which stays as it is and is back once this is taken away.
//! The uninstaller uses this file too.

use std::path::{Path, PathBuf};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW,
    RegDeleteKeyW, RegDeleteTreeW, RegGetValueW, RegSetKeyValueW,
};
use windows::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};
use windows::core::HSTRING;

const CLASSES: &str = r"Software\Classes";
const LINKS: &str = "streamdeck";
const FILES: &str = ".streamDeckPlugin";
const COMMAND: &str = r"shell\open\command";

/// The names this app writes.
struct Names {
    /// Ours for those files.
    kind: &'static str,
    /// Where the choice found there is kept, to be put back.
    before: &'static str,
}

const OURS: Names = Names {
    kind: "Cygnus.streamDeckPlugin",
    before: "Before Cygnus",
};
/// From when the app was called AJAZZ HUB.
const OLD: Names = Names {
    kind: "AjazzHub.streamDeckPlugin",
    before: "Before AJAZZ HUB",
};

fn get(root: HKEY, key: &str, name: &str) -> Option<String> {
    let (key, name) = (HSTRING::from(key), HSTRING::from(name));
    let mut text = vec![0_u16; 2048];
    let mut size = (text.len() * 2) as u32;
    // SAFETY: the buffer is live and `size` is its length in bytes.
    let done = unsafe {
        let to = Some(text.as_mut_ptr().cast());
        RegGetValueW(root, &key, &name, RRF_RT_REG_SZ, None, to, Some(&mut size))
    };
    done.ok().ok()?;
    let length = text.iter().position(|c| *c == 0)?;
    Some(String::from_utf16_lossy(&text[..length])).filter(|t| !t.is_empty())
}

fn put(key: &str, name: &str, value: &str) -> Result<(), String> {
    let (key, name) = (HSTRING::from(key), HSTRING::from(name));
    let text: Vec<u16> = value.encode_utf16().chain(Some(0)).collect();
    // SAFETY: the text is live, and its length in bytes is given.
    let done = unsafe {
        let from = Some(text.as_ptr().cast());
        let size = (text.len() * 2) as u32;
        RegSetKeyValueW(HKEY_CURRENT_USER, &key, &name, REG_SZ.0, from, size)
    };
    done.ok().map_err(|e| e.message())
}

/// Writes ours, keeping what was there; not another copy of this app, which
/// may be gone by then.
fn take(key: &str, ours: &str, before: &str) -> Result<(), String> {
    let others = |old: &String| {
        let low = old.to_lowercase();
        old != ours && !low.contains(r"\cygnus.exe") && !low.contains(r"\ajazz-hub.exe")
    };
    if let Some(old) = get(HKEY_CURRENT_USER, key, "").filter(others) {
        put(key, before, &old)?;
    }
    put(key, "", ours)
}

/// Puts back what was at `key`. If there was nothing, `whole` goes away, or
/// the key alone. What is not ours is left as it is.
fn give_back(key: &str, ours: &str, before: &str, whole: Option<&str>) {
    if get(HKEY_CURRENT_USER, key, "").as_deref() != Some(ours) {
        return;
    }
    let old = get(HKEY_CURRENT_USER, key, before);
    let name = HSTRING::from(key);
    // SAFETY: only what `set_in` wrote; a key with others below it stays.
    unsafe {
        if let Some(old) = old {
            let _ = put(key, "", &old);
            let before = HSTRING::from(before);
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &name, &before);
        } else if let Some(whole) = whole {
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(whole));
        } else {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &name, None);
            let _ = RegDeleteKeyW(HKEY_CURRENT_USER, &name);
        }
    }
}

fn command(exe: &Path) -> String {
    format!("\"{}\" \"%1\"", exe.display())
}

fn is_on_in(classes: &str, exe: &Path) -> bool {
    let key = format!(r"{classes}\{LINKS}\{COMMAND}");
    get(HKEY_CURRENT_USER, &key, "") == Some(command(exe))
}

fn set_in(classes: &str, names: &Names, exe: &Path, on: bool) -> Result<(), String> {
    let ours = command(exe);
    let [links, files, kind] = [LINKS, FILES, names.kind].map(|k| format!(r"{classes}\{k}"));
    let links_command = format!(r"{links}\{COMMAND}");
    if on {
        put(&links, "", "URL:Stream Deck Protocol")?;
        put(&links, "URL Protocol", "")?;
        take(&links_command, &ours, names.before)?;
        put(&kind, "", "Stream Deck Plugin")?;
        put(&format!(r"{kind}\{COMMAND}"), "", &ours)?;
        take(&files, names.kind, names.before)
    } else {
        give_back(&links_command, &ours, names.before, Some(&links));
        let ours_too = get(HKEY_CURRENT_USER, &format!(r"{kind}\{COMMAND}"), "");
        if ours_too.is_some_and(|c| c == ours) {
            give_back(&files, names.kind, names.before, None);
            // SAFETY: a key that only this app writes.
            let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(&kind)) };
        }
        Ok(())
    }
}

/// Whether they are opened by `exe`.
pub fn is_on(exe: &Path) -> bool {
    is_on_in(CLASSES, exe)
}

pub fn set(exe: &Path, on: bool) -> Result<(), String> {
    let done = set_in(CLASSES, &OURS, exe, on);
    // SAFETY: a notice without data, so that nobody uses the old choice.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    done
}

/// Hands them from `old`, the app when it was called AJAZZ HUB, to `new`, if
/// it had them; what was there before it is still remembered.
#[allow(dead_code)] // called by the setup, which shares this file
pub fn pass_on(old: &Path, new: &Path) {
    pass_on_in(CLASSES, old, new);
    // SAFETY: as in `set`.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
}

fn pass_on_in(classes: &str, old: &Path, new: &Path) {
    if is_on_in(classes, old) {
        let _ = set_in(classes, &OLD, old, false);
        let _ = set_in(classes, &OURS, new, true);
    }
}

/// Elgato's program, as its installer wrote it.
pub fn elgato_exe() -> Option<PathBuf> {
    let key = format!(r"SOFTWARE\Classes\{LINKS}\{COMMAND}");
    let command = get(HKEY_LOCAL_MACHINE, &key, "")?;
    let exe = PathBuf::from(command.strip_prefix('"')?.split('"').next()?);
    let named = exe.file_name()?.eq_ignore_ascii_case("StreamDeck.exe");
    (named && exe.is_file()).then_some(exe)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_there_comes_back() {
        let root = format!(r"Software\CygnusTests-{}", std::process::id());
        let exe = Path::new(r"C:\Test è\hub.exe");
        let links = format!(r"{root}\{LINKS}\{COMMAND}");
        let files = format!(r"{root}\{FILES}");
        let now = |key: &str| get(HKEY_CURRENT_USER, key, "");

        set_in(&root, &OURS, exe, true).unwrap();
        assert!(is_on_in(&root, exe) && !is_on_in(&root, Path::new("other.exe")));
        assert_eq!(now(&links).unwrap(), "\"C:\\Test è\\hub.exe\" \"%1\"");
        assert_eq!(now(&files).as_deref(), Some(OURS.kind));
        set_in(&root, &OURS, exe, false).unwrap();
        assert_eq!((now(&links), now(&files)), (None, None));

        put(&links, "", "another").unwrap();
        put(&files, "", "Another.kind").unwrap();
        // Not ours: nothing to give back.
        set_in(&root, &OURS, exe, false).unwrap();
        assert_eq!(now(&links).as_deref(), Some("another"));
        // Twice, it still remembers the first.
        set_in(&root, &OURS, exe, true).unwrap();
        set_in(&root, &OURS, exe, true).unwrap();
        assert!(is_on_in(&root, exe));
        set_in(&root, &OURS, exe, false).unwrap();
        assert_eq!(now(&links).as_deref(), Some("another"));
        assert_eq!(now(&files).as_deref(), Some("Another.kind"));
        put(&links, "", r#""D:\old\ajazz-hub.exe" "%1""#).unwrap();
        set_in(&root, &OURS, exe, true).unwrap();
        set_in(&root, &OURS, exe, false).unwrap();
        assert_eq!(now(&links), None);

        // From the app with its old name to this one, and back to before both.
        let old = Path::new(r"C:\old\ajazz-hub.exe");
        put(&links, "", "another").unwrap();
        put(&files, "", "Another.kind").unwrap();
        pass_on_in(&root, old, exe);
        assert_eq!(now(&links).as_deref(), Some("another"), "it had nothing");
        set_in(&root, &OLD, old, true).unwrap();
        pass_on_in(&root, old, exe);
        assert!(is_on_in(&root, exe));
        assert_eq!(now(&files).as_deref(), Some(OURS.kind));
        assert_eq!(now(&format!(r"{root}\{}", OLD.kind)), None);
        set_in(&root, &OURS, exe, false).unwrap();
        assert_eq!(now(&links).as_deref(), Some("another"));
        assert_eq!(now(&files).as_deref(), Some("Another.kind"));
        // SAFETY: the key of this test.
        let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(&root)) };
    }
}
