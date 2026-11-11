//! The fonts of the window.
//!
//! egui draws Latin, Greek and Cyrillic with the fonts it brings. Chinese and
//! Japanese come from two small fonts embedded from `assets/fonts` (built by
//! `scripts/make_cjk_fonts.py`). Both are always installed, right after the Latin
//! font, because the language selector writes the name of every language at
//! once. The same Han character is shaped differently in Chinese and in
//! Japanese, so the font of the active language is looked at first.
//!
//! `scripts/check_fonts.py` checks that this stack can draw every text.

use std::sync::Arc;

use eframe::egui::{FontData, FontDefinitions, FontFamily};

use crate::i18n::Lang;

const CHINESE: &[u8] = include_bytes!("../assets/fonts/NotoSansSC-Regular-subset.ttf");
const JAPANESE: &[u8] = include_bytes!("../assets/fonts/NotoSansJP-Regular-subset.ttf");

const CHINESE_NAME: &str = "Noto Sans SC";
const JAPANESE_NAME: &str = "Noto Sans JP";
/// The Latin font of egui: the CJK fonts come right after it.
const LATIN_NAME: &str = "Ubuntu-Light";

/// Which of the two CJK fonts is looked at first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cjk {
    Chinese,
    Japanese,
}

impl Cjk {
    /// The CJK font that `lang` looks at first.
    pub fn first_for(lang: Lang) -> Self {
        match lang {
            Lang::Japanese => Cjk::Japanese,
            _ => Cjk::Chinese,
        }
    }
}

/// The fonts of egui plus the two CJK ones, `first` ahead of the other.
pub fn definitions(first: Cjk) -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    for (name, data) in [(CHINESE_NAME, CHINESE), (JAPANESE_NAME, JAPANESE)] {
        fonts
            .font_data
            .insert(name.to_owned(), Arc::new(FontData::from_static(data)));
    }
    let order = match first {
        Cjk::Chinese => [CHINESE_NAME, JAPANESE_NAME],
        Cjk::Japanese => [JAPANESE_NAME, CHINESE_NAME],
    };
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        let names = fonts.families.entry(family).or_default();
        let after_latin = names
            .iter()
            .position(|name| name == LATIN_NAME)
            .map_or(names.len(), |index| index + 1);
        for (offset, name) in order.iter().enumerate() {
            names.insert(after_latin + offset, (*name).to_owned());
        }
    }
    fonts
}
