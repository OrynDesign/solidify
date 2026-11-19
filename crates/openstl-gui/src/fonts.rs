// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! The fonts of the window.
//!
//! Latin, Greek and Cyrillic come from Open Sans (SIL Open Font License 1.1), cut
//! down to the characters of the 17 languages and embedded from `assets/fonts` in
//! two weights, Regular and SemiBold (built by `scripts/make_latin_fonts.py`,
//! about 26 KB each). It is the same on every platform, which is why a system
//! font is not used. A character it lacks (a rare letter in a file name) falls
//! back to the fonts egui brings.
//!
//! Chinese and Japanese come from two small fonts embedded the same way (built by
//! `scripts/make_cjk_fonts.py`). Both are always installed, right after the Latin
//! fonts, because the Language submenu writes the name of every language at
//! once. The same Han character is shaped differently in Chinese and in
//! Japanese, so the font of the active language is looked at first.
//!
//! `scripts/check_fonts.py` checks that this stack can draw every text.

use std::sync::Arc;

use eframe::egui::{FontData, FontDefinitions, FontFamily};

use crate::i18n::Lang;
use crate::theme::SEMIBOLD_FAMILY;

const LATIN: &[u8] = include_bytes!("../assets/fonts/OpenSans-Regular-subset.ttf");
const LATIN_SEMIBOLD: &[u8] = include_bytes!("../assets/fonts/OpenSans-SemiBold-subset.ttf");
const CHINESE: &[u8] = include_bytes!("../assets/fonts/NotoSansSC-Regular-subset.ttf");
const JAPANESE: &[u8] = include_bytes!("../assets/fonts/NotoSansJP-Regular-subset.ttf");

const LATIN_NAME: &str = "Open Sans";
const LATIN_SEMIBOLD_NAME: &str = "Open Sans SemiBold";
const CHINESE_NAME: &str = "Noto Sans SC";
const JAPANESE_NAME: &str = "Noto Sans JP";
/// The Latin font of egui, kept as the fallback; the CJK fonts come right after it.
const FALLBACK_NAME: &str = "Ubuntu-Light";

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

/// The fonts of egui plus Open Sans in front and the two CJK ones behind it,
/// `first` ahead of the other.
pub fn definitions(first: Cjk) -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    for (name, data) in [
        (LATIN_NAME, LATIN),
        (LATIN_SEMIBOLD_NAME, LATIN_SEMIBOLD),
        (CHINESE_NAME, CHINESE),
        (JAPANESE_NAME, JAPANESE),
    ] {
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
        let after_fallback = names
            .iter()
            .position(|name| name == FALLBACK_NAME)
            .map_or(names.len(), |index| index + 1);
        for (offset, name) in order.iter().enumerate() {
            names.insert(after_fallback + offset, (*name).to_owned());
        }
    }

    // Text is Open Sans first; the semibold family is the same stack with the
    // heavier weight in front.
    let mut semibold = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    semibold.insert(0, LATIN_SEMIBOLD_NAME.to_owned());
    fonts
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .insert(0, LATIN_NAME.to_owned());
    fonts
        .families
        .insert(FontFamily::Name(SEMIBOLD_FAMILY.into()), semibold);
    fonts
}
