// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! The colour that the person chooses for the model (`Settings > Model colour`), and what
//! the 3D view makes of it. The design is in `doc/design/model-colour-design.md`.
//!
//! This file is the **pure part**: no egui, no OpenGL, nothing to draw. It holds the colour
//! (sRGB bytes, as the settings file keeps it), how a text becomes a colour and back, the
//! hue, saturation and value that the picker works in, and the one rule that matters: with
//! no colour chosen the model has the colour of the theme's palette, **bit for bit**, and a
//! colour chosen replaces that colour and nothing else of what the plain program is given.
//! Everything here is tested on every system, without a display.
//!
//! The colours are written the way the palette (`theme.rs`) writes them, as sRGB values
//! from 0 to 1 that the shader puts on the framebuffer without conversion: the colour
//! chosen is the colour of a face that looks at the light, and the other faces are darker
//! (the shader multiplies by `0.30 + 0.70 * diffuse`).

use crate::viewer::BACK_COLOR;

/// An opaque colour of 8 bits per channel, in sRGB: what the person picks, and what the
/// settings file keeps (`#RRGGBB`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rgb(pub [u8; 3]);

impl Rgb {
    /// The colour with these channels.
    pub const fn new(red: u8, green: u8, blue: u8) -> Self {
        Rgb([red, green, blue])
    }

    /// `#RRGGBB`, in capitals: how the colour is written in the settings file and in the
    /// hex field of the picker.
    pub fn hex(self) -> String {
        let [red, green, blue] = self.0;
        format!("#{red:02X}{green:02X}{blue:02X}")
    }

    /// The colour that a text says: six hexadecimal digits with or without a `#` in front
    /// (`#3D6CF0`, `3d6cf0`), or three of them, each one doubled (`#F80` is `#FF8800`).
    /// Capitals or not, spaces around it are ignored. Anything else is no colour: a name
    /// (`red`), `0x` in front, an alpha channel, other digits, other lengths.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let digits = text.strip_prefix('#').unwrap_or(text);
        let nibbles: Vec<u8> = digits
            .chars()
            .map(|c| c.to_digit(16).and_then(|d| u8::try_from(d).ok()))
            .collect::<Option<_>>()?;
        // `to_digit` takes ASCII digits only, so everything left is one byte long.
        match nibbles[..] {
            [r1, r2, g1, g2, b1, b2] => {
                Some(Rgb::new((r1 << 4) | r2, (g1 << 4) | g2, (b1 << 4) | b2))
            }
            [r, g, b] => Some(Rgb::new((r << 4) | r, (g << 4) | g, (b << 4) | b)),
            _ => None,
        }
    }

    /// The channels as fractions of 1 (`byte / 255`): how the palette writes a colour and
    /// what the shader is given.
    pub fn unit(self) -> [f32; 3] {
        self.0.map(|byte| f32::from(byte) / 255.0)
    }

    /// The colour nearest to `unit` (channels out of 0 to 1 are brought back into it, a
    /// number that is not a number is 0). It is what shows the colour of the palette in a
    /// swatch.
    pub fn from_unit(unit: [f32; 3]) -> Self {
        Rgb(unit.map(|channel| (clamp01(channel) * 255.0).round() as u8))
    }

    /// The same colour as hue, saturation and value.
    pub fn hsv(self) -> Hsv {
        let [r, g, b] = self.unit();
        let (max, min) = (r.max(g).max(b), r.min(g).min(b));
        let spread = max - min;
        let sixths = if spread == 0.0 {
            0.0
        } else if max == r {
            ((g - b) / spread).rem_euclid(6.0)
        } else if max == g {
            (b - r) / spread + 2.0
        } else {
            (r - g) / spread + 4.0
        };
        Hsv {
            h: sixths / 6.0,
            s: if max == 0.0 { 0.0 } else { spread / max },
            v: max,
        }
    }
}

/// A colour as the picker works in it: hue, saturation and value, each from 0 to 1. The hue
/// is a fraction of the circle (0 red, 1/3 green, 2/3 blue, and 1 is red again).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hsv {
    pub h: f32,
    pub s: f32,
    pub v: f32,
}

impl Hsv {
    /// The colour of bytes that this is: the hue wraps round, saturation and value are
    /// brought back into 0 to 1.
    pub fn rgb(self) -> Rgb {
        let sixths = wrap01(self.h) * 6.0;
        let (s, v) = (clamp01(self.s), clamp01(self.v));
        let chroma = v * s;
        let second = chroma * (1.0 - (sixths % 2.0 - 1.0).abs());
        let (r, g, b) = match sixths as u8 {
            0 => (chroma, second, 0.0),
            1 => (second, chroma, 0.0),
            2 => (0.0, chroma, second),
            3 => (0.0, second, chroma),
            4 => (second, 0.0, chroma),
            _ => (chroma, 0.0, second),
        };
        let floor = v - chroma;
        Rgb::from_unit([r + floor, g + floor, b + floor])
    }

    /// What the picker shows for `shown`, a colour of bytes, when it held `self`: `self` when
    /// it is that very colour, else what the bytes say. A colour of bytes has no hue at
    /// saturation 0 or value 0 (grey, white, black), and a person who drags the square to the
    /// black corner and back must find the hue where it was left.
    pub fn kept_for(self, shown: Rgb) -> Hsv {
        if self.rgb() == shown {
            self
        } else {
            shown.hsv()
        }
    }
}

/// `x` brought into 0 to 1 (a number that is not a number is 0).
fn clamp01(x: f32) -> f32 {
    if x.is_nan() { 0.0 } else { x.clamp(0.0, 1.0) }
}

/// `x` as a fraction of a turn, from 0 to 1 (1 is the same hue as 0; a number that is not a
/// number, or infinite, is 0).
fn wrap01(x: f32) -> f32 {
    if x.is_finite() { x - x.floor() } else { 0.0 }
}

/// The colour of the plain model: `default`, the colour of the theme's palette, unless the
/// person chose one, and then that. With no choice the three numbers are `default`'s own,
/// bit for bit: what the window looked like before the choice existed.
pub fn front(default: [f32; 3], custom: Option<Rgb>) -> [f32; 3] {
    match custom {
        None => default,
        Some(colour) => colour.unit(),
    }
}

/// The two colours that the plain program of the viewer is given, its uniforms `u_front` (the
/// outer surfaces) and `u_back` (surfaces seen from behind).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlainColours {
    pub front: [f32; 3],
    pub back: [f32; 3],
}

/// The colours of the plain program for a theme whose palette has `default` for the model, and
/// the colour the person chose, if any. **Only `front` depends on the choice.**
///
/// `back` is the orange of the surfaces seen from behind ([`BACK_COLOR`]) whatever the colour of
/// the model: it means "inside out", holes or flipped triangles, and has to stay what it is. A
/// model that the person colours orange hides that signal (the inspector still lists the faults
/// in words); no colour is forbidden. The colour maps (`inspect_gl.rs`) do not take these colours
/// at all: their colours mean something.
pub fn plain_colours(default: [f32; 3], custom: Option<Rgb>) -> PlainColours {
    PlainColours {
        front: front(default, custom),
        back: BACK_COLOR,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Palette;

    /// The bits of three numbers: what "the same" means for a colour that must not change.
    fn bits(colour: [f32; 3]) -> [u32; 3] {
        colour.map(f32::to_bits)
    }

    const ORANGE: Rgb = Rgb::new(255, 136, 0);

    #[test]
    fn a_colour_is_written_as_a_hash_and_six_capitals() {
        assert_eq!(Rgb::new(61, 108, 240).hex(), "#3D6CF0");
        assert_eq!(Rgb::new(0, 0, 0).hex(), "#000000");
        assert_eq!(Rgb::new(255, 255, 255).hex(), "#FFFFFF");
        assert_eq!(Rgb::new(1, 2, 10).hex(), "#01020A");
    }

    #[test]
    fn a_colour_is_read_from_every_way_a_person_writes_it() {
        let blue = Some(Rgb::new(61, 108, 240));
        for text in [
            "#3D6CF0",
            "3D6CF0",
            "#3d6cf0",
            "3d6CF0",
            "  #3D6CF0 ",
            "\t3D6CF0\n",
        ] {
            assert_eq!(Rgb::parse(text), blue, "{text:?}");
        }
        // Three digits are each one doubled, as in a style sheet.
        assert_eq!(Rgb::parse("#F80"), Some(ORANGE));
        assert_eq!(Rgb::parse("f80"), Some(ORANGE));
        assert_eq!(Rgb::parse("#000"), Some(Rgb::new(0, 0, 0)));
        assert_eq!(Rgb::parse("#fff"), Some(Rgb::new(255, 255, 255)));
    }

    #[test]
    fn what_is_no_colour_is_none() {
        for text in [
            "",
            " ",
            "#",
            "#1",
            "#12",
            "#1234",
            "#12345",
            "#1234567",
            "#12345678", // an alpha channel: the colour of a model is opaque
            "red",
            "0x3D6CF0",
            "#GGGGGG",
            "#3D6CF",
            "##3D6CF0",
            "# 3D6CF0",
            "3D 6C F0",
            "#3D6CF0 and more",
            "#3D6CF0;",
            "rgb(61, 108, 240)",
            "#３D6CF0", // a full-width 3
            "#٣D6CF0",  // an Arabic-Indic 3
            "#3D6CF\u{0}",
            "\u{feff}#3D6CF0", // a byte order mark is not a space
            "#日本語",
        ] {
            assert_eq!(Rgb::parse(text), None, "{text:?}");
        }
    }

    #[test]
    fn every_colour_comes_back_from_its_text() {
        // Every value of every channel (the others varied), written both ways.
        for byte in 0..=255u8 {
            for colour in [
                Rgb::new(byte, 0, 0),
                Rgb::new(0, byte, 255 - byte),
                Rgb::new(255 - byte, byte, byte),
            ] {
                let hex = colour.hex();
                assert_eq!(Rgb::parse(&hex), Some(colour), "{hex}");
                assert_eq!(
                    Rgb::parse(&hex[1..]),
                    Some(colour),
                    "{hex} without the hash"
                );
                assert_eq!(
                    Rgb::parse(&hex.to_lowercase()),
                    Some(colour),
                    "{hex} in lower case"
                );
            }
        }
    }

    #[test]
    fn channels_are_fractions_of_255_and_come_back_clamped() {
        assert_eq!(Rgb::new(0, 255, 51).unit(), [0.0, 1.0, 0.2]);
        // Every byte comes back from its own fraction.
        for byte in 0..=255u8 {
            let unit = Rgb::new(byte, byte, byte).unit();
            assert_eq!(Rgb::from_unit(unit), Rgb::new(byte, byte, byte), "{byte}");
        }
        // What is out of range, or no number, is brought back; the middle is rounded up.
        assert_eq!(Rgb::from_unit([-1.0, 2.0, f32::NAN]), Rgb::new(0, 255, 0));
        assert_eq!(
            Rgb::from_unit([f32::INFINITY, f32::NEG_INFINITY, 0.5]),
            Rgb::new(255, 0, 128)
        );
    }

    #[test]
    fn the_palette_shows_in_a_swatch_as_its_nearest_bytes() {
        assert_eq!(Rgb::from_unit(Palette::of(true).model).hex(), "#C2C9D9");
        assert_eq!(Rgb::from_unit(Palette::of(false).model).hex(), "#808A9E");
    }

    #[test]
    fn hue_saturation_and_value_of_the_colours_everybody_knows() {
        let hsv = |r, g, b| Rgb::new(r, g, b).hsv();
        let close = |a: f32, b: f32| (a - b).abs() < 1e-6;
        let is = |got: Hsv, h, s, v| close(got.h, h) && close(got.s, s) && close(got.v, v);
        assert!(is(hsv(255, 0, 0), 0.0, 1.0, 1.0));
        assert!(is(hsv(255, 255, 0), 1.0 / 6.0, 1.0, 1.0));
        assert!(is(hsv(0, 255, 0), 1.0 / 3.0, 1.0, 1.0));
        assert!(is(hsv(0, 255, 255), 0.5, 1.0, 1.0));
        assert!(is(hsv(0, 0, 255), 2.0 / 3.0, 1.0, 1.0));
        assert!(is(hsv(255, 0, 255), 5.0 / 6.0, 1.0, 1.0));
        assert!(is(hsv(255, 255, 255), 0.0, 0.0, 1.0));
        assert!(is(hsv(0, 0, 0), 0.0, 0.0, 0.0));
        assert!(is(hsv(51, 51, 51), 0.0, 0.0, 0.2));
        // And back, with the hue wrapped round and the rest brought into range.
        let rgb = |h, s, v| Hsv { h, s, v }.rgb();
        assert_eq!(rgb(0.0, 1.0, 1.0), Rgb::new(255, 0, 0));
        assert_eq!(rgb(1.0, 1.0, 1.0), Rgb::new(255, 0, 0));
        assert_eq!(rgb(-1.0 / 3.0, 1.0, 1.0), Rgb::new(0, 0, 255));
        assert_eq!(rgb(4.0 / 3.0, 1.0, 1.0), Rgb::new(0, 255, 0));
        assert_eq!(rgb(0.7, 0.0, 1.0), Rgb::new(255, 255, 255));
        assert_eq!(rgb(0.7, 0.5, 0.0), Rgb::new(0, 0, 0));
        assert_eq!(rgb(0.0, 7.0, 7.0), Rgb::new(255, 0, 0));
        assert_eq!(rgb(0.0, -1.0, 0.5), Rgb::new(128, 128, 128));
        assert_eq!(rgb(f32::NAN, f32::NAN, f32::NAN), Rgb::new(0, 0, 0));
        assert_eq!(rgb(f32::INFINITY, 1.0, 1.0), Rgb::new(255, 0, 0));
    }

    /// The channels to try: the ends, the neighbours of the ends and of the middle, and a few
    /// more, so that every kind of colour (grey, one channel, two equal channels) is in.
    const SAMPLE: [u8; 17] = [
        0, 1, 2, 3, 7, 8, 15, 16, 31, 63, 64, 127, 128, 129, 191, 254, 255,
    ];

    #[test]
    fn a_colour_comes_back_from_hue_saturation_and_value() {
        for r in SAMPLE {
            for g in SAMPLE {
                for b in SAMPLE {
                    let colour = Rgb::new(r, g, b);
                    assert_eq!(colour.hsv().rgb(), colour, "{}", colour.hex());
                }
            }
        }
    }

    /// Every one of the 16.7 million colours, once (about 9 seconds in a build without
    /// optimisation, which is why it is not in the daily suite). It passed: the conversion
    /// is exact, not "within one". Run it after any change to `hsv` or `rgb`:
    /// `cargo test -p solidify-gui -- --ignored every_colour_comes_back_from_hue`.
    #[test]
    #[ignore = "exhaustive: 16.7 million colours"]
    fn every_colour_comes_back_from_hue_saturation_and_value() {
        for r in 0..=255u8 {
            for g in 0..=255u8 {
                for b in 0..=255u8 {
                    let colour = Rgb::new(r, g, b);
                    assert_eq!(colour.hsv().rgb(), colour, "{}", colour.hex());
                }
            }
        }
    }

    #[test]
    fn the_picker_keeps_the_hue_that_the_bytes_cannot_say() {
        // A green at value 0 is black, and black says no hue: the picker holds on to its own.
        let held = Hsv {
            h: 0.3,
            s: 1.0,
            v: 0.0,
        };
        let black = Rgb::new(0, 0, 0);
        assert_eq!(held.rgb(), black);
        assert_eq!(held.kept_for(black), held);
        // The same for a grey at saturation 0, and for white.
        let grey = Hsv {
            h: 0.6,
            s: 0.0,
            v: 0.5,
        };
        assert_eq!(grey.kept_for(grey.rgb()), grey);
        let white = Hsv {
            h: 0.6,
            s: 0.0,
            v: 1.0,
        };
        assert_eq!(white.kept_for(Rgb::new(255, 255, 255)), white);
        // A colour that is not the one held (the person typed another, or pressed Reset)
        // is read from its bytes, whatever was held.
        assert_eq!(held.kept_for(ORANGE), ORANGE.hsv());
        assert_eq!(
            grey.kept_for(Rgb::new(255, 255, 255)),
            Rgb::new(255, 255, 255).hsv()
        );
        // A colour with a hue of its own is the held one only when it makes the same bytes.
        let blue = Rgb::new(61, 108, 240).hsv();
        assert_eq!(blue.kept_for(Rgb::new(61, 108, 240)), blue);
        assert_eq!(
            blue.kept_for(Rgb::new(61, 108, 239)),
            Rgb::new(61, 108, 239).hsv()
        );
    }

    #[test]
    fn the_default_colours_are_what_they_were_before_the_choice_existed() {
        // The model of the dark theme and of the light theme, and the orange of the surfaces
        // seen from behind: the maintainer's rule is that they stay exactly as they are. A
        // change of any of them must be a decision, and change these numbers with it.
        assert_eq!(bits(Palette::of(true).model), bits([0.76, 0.79, 0.85]));
        assert_eq!(bits(Palette::of(false).model), bits([0.50, 0.54, 0.62]));
        assert_eq!(bits(BACK_COLOR), bits([0.95, 0.55, 0.25]));
    }

    #[test]
    fn with_no_colour_chosen_the_model_has_the_colour_of_the_palette_bit_for_bit() {
        for dark in [true, false] {
            let palette = Palette::of(dark).model;
            assert_eq!(bits(front(palette, None)), bits(palette), "dark: {dark}");
            let plain = plain_colours(palette, None);
            assert_eq!(bits(plain.front), bits(palette), "dark: {dark}");
            assert_eq!(bits(plain.back), bits(BACK_COLOR), "dark: {dark}");
        }
    }

    #[test]
    fn a_colour_chosen_replaces_the_front_of_the_model_and_nothing_else() {
        for colour in [
            ORANGE,
            Rgb::new(0, 0, 0),
            Rgb::new(255, 255, 255),
            Rgb::new(61, 108, 240),
        ] {
            for dark in [true, false] {
                let plain = plain_colours(Palette::of(dark).model, Some(colour));
                assert_eq!(
                    bits(plain.front),
                    bits(colour.unit()),
                    "{} dark: {dark}",
                    colour.hex()
                );
                // The orange of the surfaces seen from behind is not the person's to change.
                assert_eq!(
                    bits(plain.back),
                    bits(BACK_COLOR),
                    "{} dark: {dark}",
                    colour.hex()
                );
            }
        }
    }

    #[test]
    fn the_theme_changes_the_default_and_never_the_choice() {
        let (dark, light) = (Palette::of(true).model, Palette::of(false).model);
        assert_ne!(bits(front(dark, None)), bits(front(light, None)));
        assert_eq!(
            bits(front(dark, Some(ORANGE))),
            bits(front(light, Some(ORANGE)))
        );
    }

    #[test]
    fn the_colour_of_the_front_is_the_one_in_the_file() {
        // What the settings file keeps and what the shader gets are the same colour.
        let chosen = Rgb::parse("#FF8800").unwrap();
        assert_eq!(front([0.0; 3], Some(chosen)), [1.0, 136.0 / 255.0, 0.0]);
    }
}
