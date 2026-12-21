//! Language of the texts AJAZZ HUB shows: Italian or English.
//!
//! Every text is written where it is used, in both languages side by side:
//! `tr("Applica", "Apply")`, or `tr!("{n} tasti", "{n} keys")` for a text
//! with values in it. Nothing can be left untranslated, and there is no
//! table to keep in step. The language is one global setting, read on
//! every frame, so a change shows at once.

use std::sync::atomic::{AtomicBool, Ordering};

static ENGLISH: AtomicBool = AtomicBool::new(false);

/// Sets the language of every text from now on.
pub fn set_english(on: bool) {
    ENGLISH.store(on, Ordering::Relaxed);
}

/// Whether texts are shown in English.
pub fn english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

/// The text in the current language.
pub fn tr(it: &'static str, en: &'static str) -> &'static str {
    if english() { en } else { it }
}

/// A text kept in a constant table, Italian only there: its English from
/// `pairs` (Italian, English) when the language is English. Texts not in
/// `pairs` (names that are the same in both languages) are left as they are.
pub fn lookup(it: &'static str, pairs: &[(&'static str, &'static str)]) -> &'static str {
    if !english() {
        return it;
    }
    pairs
        .iter()
        .find(|(i, _)| *i == it)
        .map_or(it, |(_, en)| *en)
}

/// A text with values in it, in the current language, as a `String`:
/// `tr!("{n} tasti", "{n} keys")`. Both templates take the same arguments.
#[macro_export]
macro_rules! tr {
    ($it:literal, $en:literal $(, $arg:expr)* $(,)?) => {
        if $crate::english() {
            format!($en $(, $arg)*)
        } else {
            format!($it $(, $arg)*)
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_the_setting() {
        set_english(false);
        assert_eq!(tr("Applica", "Apply"), "Applica");
        let n = 3;
        assert_eq!(tr!("{n} tasti", "{n} keys"), "3 tasti");
        set_english(true);
        assert_eq!(tr("Applica", "Apply"), "Apply");
        assert_eq!(tr!("{} tasti", "{} keys", n), "3 keys");
        set_english(false);
    }
}
