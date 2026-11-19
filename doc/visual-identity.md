# Visual identity

The logo and the colours of Solidify: where they come from, what the program does with them, how every picture is made again, and how the contrast of the window is measured. Written on 2026-11-19 with the new identity; **nobody has seen the window on a screen** (see [What was not verified](#what-was-not-verified)).

## Sources

- The brand files of the maintainer's GitHub organisation, in [`brand/`](../brand/README.md): the mark (verbatim) and two lockups (the published ones without the line under the wordmark, on the maintainer's order; `brand/README.md` says how). `BRAND.md` of the same repository is the reference for the colours and the type.
- The tokens, **Ocean** palette (adopted 2026-11-17: a cyan that flows into a blue):

| Token | Hex | What the brand uses it for | Where the program uses it |
|---|---|---|---|
| Ocean Cyan | `#1ABFFF` | primary accent: halo, icons, bars, badges, the highlighter | the accent of the dark look, the main button and the selection of the light look; the S of the mark |
| Ocean Blue | `#3A63FF` | far end of the gradient, glow, bottom bars | the selection of the dark look; the end of the gradients of the mark |
| Ocean Mist | `#98E2FF` | top of the accent text gradient on dark | the start of the gradient of the first S and the wires of the mesh (the mark only) |
| Deep Cyan | `#1495C7` | thin lines and borders on white (3.4 : 1) | the edge of the main button on light surfaces |
| Ocean Ink | `#117EA8` | accent text on white (4.6 : 1) | the accent of the light look: links, rings, lines, the progress bar, the knob |
| Ink | `#0A0A09` | text on cyan fills (9.4 : 1) | the text of the main button, of the highlighted row of a menu and of the knob in the dark look; the marks of the status icons on bright discs |
| Dark neutrals | `#0E1315` top and `#030506` bottom; text `#FFFFFF`, `#B0B8BC`, `#869196`; border white at 10 % | the page and card gradient, the heading (top and bottom of its gradient), body text, borders | the dark stage, the three tones of text, the borders |
| Light neutrals | `#FFFFFF` top and `#E1F7FF` bottom; text `#0A0A09`, `#34373D`, `#565B63`; border `#19BBFA` at 22 % | the same, on light | the light stage, the three tones of text, the borders |

- The rules of the brand that the code follows: **never Ocean Cyan for thin lines or small text on white** (2.1 : 1: use Deep Cyan or Ocean Ink, or a solid cyan surface with Ink text); **the logo is never recoloured or redrawn**; the Ocean colours appear only inside the S and its mesh (the tile and its rim are one flat grey).
- The type of the brand is Inter (SIL OFL). The window keeps Open Sans: see [the font study](#the-brand-type-in-the-window-a-study).

## The palette

`crates/solidify-gui/src/theme.rs`, `Palette`, one value per field and look. Everything that is drawn takes its colours from here (the shader gets its colours as uniforms; nothing is a literal in GLSL).

| Field | Dark | Light | Why |
|---|---|---|---|
| `canvas` | `#0A0E10` | `#F5FCFF` | the window and the top bar: the brand page gradient at about 35 %, a step off the stage as before |
| `stage_top`, `stage_bottom` | `#0E1315`, `#030506` | `#FFFFFF`, `#E1F7FF` | exactly the brand's page gradient (test) |
| `model` | `[0.76, 0.79, 0.85]` | `[0.50, 0.54, 0.62]` | **unchanged**: the maintainer's rule is that the default colour of the model stays as it is (a test pins it); it is legible on both new stages |
| `glass` | `#141C1F` at 224/255 | `#FFFFFF` at 226/255 | the floating panels: one step above the stage, in the same family (a share of 3 % of cyan in the greys, as the brand mixes its dark neutrals) |
| `glass_stroke`, `hairline` | white at 26 (10 %) | `#19BBFA` at 56 (22 %) | the brand's borders; decoration, so they are not held to a contrast |
| `shadow` | black at 100 | black at 30 | unchanged |
| `popup` | `#182126` | `#FFFFFF` | solid surface of menus and cards, above the glass |
| `field`, `field_hover` | `#1C262B`, `#26333A` | `#E4EEF2`, `#D3E3EA` | controls at rest and under the pointer: steps of the same greys |
| `text`, `text_soft`, `text_faint` | `#FFFFFF`, `#B0B8BC`, `#869196` | `#0A0A09`, `#34373D`, `#565B63` | the three text tones of the brand: heading, the bottom of its gradient, body text |
| `accent` | `#1ABFFF` | `#117EA8` | Ocean Cyan on the dark surfaces, Ocean Ink on the light ones (the brand forbids cyan lines and small text on white): links, the ring of the keyboard focus, the progress bar, the knob and the highlighted row, the outlines of the drop highlight |
| `on_accent` | `#0A0A09` | `#FFFFFF` | the text on the accent: Ink on cyan (9.4 : 1), white on Ocean Ink (4.6 : 1) |
| `accent_soft` | `#1ABFFF` at 40 | `#1ABFFF` at 46 | a wash of cyan (the brand's `#E1F7FF` is cyan at 13 % on white): the drop highlight, the chosen row, the pressed control |
| `selection` | `#3A63FF` | `#1ABFFF` | the fill behind selected text. egui paints the selected text in `text`, so the fill has to carry it: white on Ocean Blue (4.8 : 1), Ink on cyan, the brand's highlighter (9.4 : 1) |
| `button`, `button_hover`, `on_button`, `button_edge` | `#1ABFFF`, `#4DCCFF`, `#0A0A09`, `#1ABFFF` | `#1ABFFF`, `#12ADEC`, `#0A0A09`, `#1495C7` | the main button is the brand's pill in both looks: cyan with Ink text. On light surfaces cyan alone is 2.1 : 1, so the pill has a 1 px Deep Cyan edge that makes its boundary 3.05 : 1 or more |
| `ok`, `warn`, `error` | `#4CC27F`, `#FFA45C`, `#FF6B6B` | `#137A3A`, `#AD5600`, `#C62828` | the semantic colours: green, orange and red, far from the cyan and from each other (they are also the colour of text, so the light ones are deep enough for 4.5 : 1 even over the lit model); orange is not a brand colour: it marks warnings and, as `BACK_COLOR`, the back faces of the 3D view |

Rules that came out of it, each with its test:

- **One rule for what is selected or highlighted:** the fill of the accent with the text of the accent (the knob of a selector, the highlighted row of a menu, the tick of a check box); the main button alone is the pill. (A label of the segmented control used to stay in the text colour whatever was under the knob: white on cyan, 2.1 : 1, and Ink on Ocean Ink, 4.3 : 1; it was found by looking at the software pictures of the window and is now held by tests, see [Contrast](#contrast).)
- The ring of the keyboard focus is the accent, not a 17 % wash (about 1.4 : 1); the text cursor is the accent; the focus outline of a text field is the colour of the text.
- The tick and the exclamation mark of the status icons are white or Ink, whichever contrasts more with their disc (`theme::mark_on`).
- The colours of the maps of the result: the deviation ramp goes from Ocean Blue through Ocean Cyan, green and yellow to red; the colours of the kinds of face and the orange of the back faces are unchanged (categorical colours, tested to stay apart from each other and from the orange).

## Contrast

Method: WCAG 2.x, the relative luminance of the colours in sRGB; a translucent colour is first laid over what is behind it (a panel over the stage, over the model lit and in the shadow the shader gives it, a wash over a panel). Limits: **4.5 : 1** for text and for status colours read as text; **3 : 1** for faint text, for marks, lines, the knob and the edge of a control; hairlines and the strokes of panels are decoration and are not held to a limit.

The table is made by `python scripts/contrast_table.py --write doc/visual-identity.md` from `theme.rs` (it is checked by `scripts/test_contrast_table.py`, so it cannot fall behind the palette); each cell is the weakest case of that kind of pair and the surface it happens on.

<!-- contrast:begin -->
| Pair (the weakest case) | Limit | Dark | Light |
|---|---|---|---|
| text | 4.5 | **12.09** (popup with the wash of the accent) | **15.04** (field under the pointer) |
| text_soft | 4.5 | **6.00** (popup with the wash of the accent) | **9.06** (field under the pointer) |
| text_faint | 3 | **3.74** (popup with the wash of the accent) | **5.19** (field under the pointer) |
| ok as text | 4.5 | **5.88** (glass over the model) | **4.84** (glass over the model) |
| warn as text | 4.5 | **6.75** (glass over the model) | **4.56** (glass over the model) |
| error as text | 4.5 | **4.77** (glass over the model) | **5.02** (glass over the model) |
| the mark on ok | 3 | **8.80** (its own disc) | **5.42** (its own disc) |
| the mark on warn | 3 | **10.11** (its own disc) | **5.11** (its own disc) |
| the mark on error | 3 | **7.14** (its own disc) | **5.62** (its own disc) |
| accent as a line, a ring, the knob | 3 | **5.72** (popup with the wash of the accent) | **3.49** (field under the pointer) |
| accent as a link | 4.5 | **7.74** (popup) | **4.59** (popup) |
| on_accent on accent | 4.5 | **9.38** (the highlighted row, the knob) | **4.59** (the highlighted row, the knob) |
| text on the selection | 4.5 | **4.76** (selected text) | **9.38** (selected text) |
| main button label | 4.5 | **6.95** (the label of the main button, at rest, hovered, pressed) | **5.83** (the label of the main button, at rest, hovered, pressed) |
| main button label while busy | 4.5 | **5.86** (the button over a panel) | **10.74** (the button over a panel) |
| edge of the main button | 3 | **6.26** (glass over the model) | **3.05** (glass over the model) |
| the model, lit | 3 | **11.27** (the ends of the stage) | **3.13** (the ends of the stage) |
| the model, in shadow | 1.5 | **1.69** (the ends of the stage) | **13.15** (the ends of the stage) |

| Surface | Dark | Light |
|---|---|---|
| canvas | `#0A0E10` | `#F5FCFF` |
| glass over the top of the stage | `#131B1E` | `#FFFFFF` |
| glass over the bottom of the stage | `#12191C` | `#FCFEFF` |
| glass over the model | `#293136` | `#F1F2F4` |
| glass over the model in shadow | `#192023` | `#E6E7E7` |
| popup | `#182126` | `#FFFFFF` |
| field | `#1C262B` | `#E4EEF2` |
| field under the pointer | `#26333A` | `#D3E3EA` |
| glass with the wash of the accent | `#143541` | `#D6F3FF` |
| popup with the wash of the accent | `#183A48` | `#D6F3FF` |
<!-- contrast:end -->

What keeps it so:

- `theme.rs` (11 tests): every pair above, with the same maths written in Rust (the Python script above is an independent check of it); the neutrals of the brand by value; both looks define every field (an exhaustive destructuring) and keep to their half; the egui style of both looks follows the palette.
- `widgets.rs` (2 tests): what the widgets paint, read from the shapes they hand to the painter, not from two fields of the palette: every label of the segmented control with each choice selected, and the label of the main button at rest, busy and disabled.
- `app.rs`, `every_text_the_window_paints_reads_on_what_is_under_it_in_both_looks`: ten screens in both looks (welcome, a file over it, a model, blocked, a notice, a failed conversion, the colour card, the About card, the reset card, a menu with its first row highlighted), and the three phases of the queue (`queue_view.rs`: check boxes, progress bar, the tones of the rows), are drawn by the software rasteriser of `preview.rs`; for every text that is on the screen, the colour it is painted in is measured against the commonest colour of the pixels under it, 4.5 : 1 (3 : 1 for faint text). The weakest results: 4.59 : 1 (white on the Ocean Ink knob, the link on white) and 4.08 : 1 (faint text on the drop wash, dark look).
- The weakest pairs of the palette, by name: faint text on a panel with the wash of the accent in the dark look (3.7 : 1, limit 3), the accent on a hovered field in the light look (3.5 : 1, limit 3), the edge of the main button over a panel on the lit model in the light look (3.05 : 1, limit 3). They pass; they are the ones to look at if a colour is moved.

## The logo in the window

`crates/solidify-gui/src/logo.rs` paints the mark with the painter: no image, no SVG library. The numbers are the SVG's (the tile outline of 93 points, 64 vertices and 113 triangles of the mesh, the colour stops, widths and opacities) and the S is a line with a width (two bars and three bends of radius 110, width 100, flat ends) whose outline is the file's within 0.3 units. The file clips the mesh to the second S; the painter cannot clip to a shape, so the wires are cut once, by bisection. `detailed` (from about 64 points) draws the mesh; below that the second S is a wash with a heavier outline, the drawing of `solidify-small.svg`. `icons::logo` is the entry point (the top bar, the file card, the drop card, the About card).

How it was checked, without a screen: tests read `brand/solidify-mark.svg` and compare every number and colour (the tile, the 113 triangles, the stops, the S, the group shift) and the pixels that the software rasteriser makes of the painted shapes at 256 points (the first S at five places against its gradient, the sheen, the rim, the wash, a grid past the flat ends); ten mutations of the numbers are each caught. Painted at 256 points and compared with `rsvg-convert` of the SVG, the mean absolute difference on the mark is 1.3 of 255 (2.4 at 100 points; 8.9 and 10.8 at 36 and 30 points, where the painted one is the simple drawing with a minimum outline and the picture has no anti-aliasing).

## Icons and pictures

| Asset | Made by | From |
|---|---|---|
| `doc/logo/solidify-logo.svg` | copy | `brand/solidify-mark.svg` (a test keeps them equal; it is also the scalable icon of Linux) |
| `crates/solidify-gui/assets/icons/solidify-small.svg`, `solidify-medium.svg` | `scripts/make_icons.py` | the mark: the paths and gradients byte for byte, the 113 triangles dropped (small, outline of 18 units) or kept as the edges of 80 units or more (medium, outline of 12) |
| `solidify.ico` (16, 20, 24, 32, 40, 48 as bitmaps; 64, 128, 256 as PNG), `window-64.rgba` | `scripts/make_icons.py --renderer rsvg` (or `browser`) | the three drawings |
| `solidify.icns` | `scripts/make_icns.py --rsvg rsvg-convert` | the same; the tile is 80 % of the square (Apple's grid) |
| `brand/solidify-lockup-light.svg`, `-dark.svg` | `scripts/make_lockups.py` | the published lockups without the line under the wordmark |
| `doc/status/*.svg` (progress bars and dots) | `scripts/make_status.py` | the palette of `theme.rs` and the digits of `scripts/wordmark.json` |
| the header of `README.md` | none | `<picture>` of the two lockups |

## Regenerating every asset

From the root of the repository, with Python 3 and Pillow (the scratch environment of the server has both; any `python3 -m venv` with `pip install pillow fonttools` does):

```text
python scripts/make_icons.py --renderer rsvg       # drawings, solidify.ico, window-64.rgba  (--renderer browser: Edge or Chrome)
python scripts/make_icns.py --rsvg rsvg-convert    # solidify.icns
python scripts/make_lockups.py UP/solidify-lockup-light.svg UP/solidify-lockup-dark.svg   # UP: the upstream files (brand/README.md)
python scripts/make_status.py                      # doc/status/*.svg and the status block of README.md
python scripts/make_wordmark.py                    # scripts/wordmark.json, only when a digit or the font changes (fonttools)
python scripts/contrast_table.py --write doc/visual-identity.md
```

Checks that need no renderer: `python scripts/make_icons.py --check`, `python scripts/make_lockups.py --check UP/...`, `python scripts/make_status.py --check`, `python scripts/contrast_table.py --check doc/visual-identity.md`, `python -m unittest discover -s scripts`, and `cargo test -p solidify-gui` (the tests of the mark, the palette and the contrast of every text). The software pictures of the window (`SOLIDIFY_PREVIEW_DIR=<folder> cargo test -p solidify-gui render_previews -- --ignored`, and `render_logo` for the mark alone) are for looking at, never committed.

## What was not verified

- **The window on a screen, in any look.** Everything above is numbers and software pictures: `render_previews` is a CPU raster of egui's triangles (the 3D view is a placeholder, so the colour of the model, the deviation ramp, the colours of the kinds of face and the back faces were not seen; there is no OS title bar, no multisampling (the mesh edges of the S are stair-stepped in it, the window asks for 4x), no hinting, no high-DPI scale, and a dotted diagonal across any veil: two triangles of one rectangle covered twice).
- The icons in Explorer, the taskbar, the title bar, the Dock and a Linux desktop; the icons were rendered by `rsvg-convert` 2.42.7, not by Edge or Chrome; the lockups on GitHub in both of its themes.
- The painted mark at 100 points and below on a real screen (anti-aliasing of the S, the 0.75 point wires).
- The colour pairs over the 3D view when a panel is dragged over a model on a real GPU.
- A screen reader, forced colours and colour-blindness were not tried; the semantic colours differ in lightness and in the shape of their icon, but a person who confuses orange and red sees the same icon for a warning and an error.

## Decisions to know

- **Light look, accent:** Ocean Ink for text, lines, rings, the knob and the progress bar, white on it for the knob (4.6 : 1); the main button alone is the cyan pill with a Deep Cyan edge. The alternative (the knob as a pill too) needs a 1 px edge on the knob and reaches only 2.9 : 1 against the track.
- **The default colour of the model** is unchanged on purpose. A cyan-tinted grey would sit a little better with the new greys: `[0.73, 0.79, 0.82]` dark, `[0.43, 0.53, 0.58]` light, as legible; it is a decision for the maintainer, not a side effect of the palette.
- **Colours that are not in the palette, on purpose:** the colours of the maps of the result (`inspect.rs`: the kinds of face, the deviation ramp), the hues and the cursor of the colour card (data of a picker), the black veils behind a card and the orange of the back faces (`viewer.rs`). Everything else, the Help card and the queue included, takes its colours from `Palette`.

## The brand type in the window: a study

The brand type is Inter; the window uses Open Sans (Regular and SemiBold, subsets of 26.8 KiB each, built by `scripts/make_latin_fonts.py` from the variable font; Noto Sans SC and JP subsets for the two CJK languages). Nothing was changed. Measured with the public variable font `Inter[opsz,wght].ttf` of Google Fonts (SIL OFL), fixed at `opsz` 14 and weights 400 and 600 and cut down like the Open Sans ones, nothing of it committed:

| | Open Sans (now) | Inter |
|---|---|---|
| characters of the 17 languages without Chinese and Japanese (353) | all | all but the soft hyphen U+00AD |
| the two subsets | 26.8 + 26.8 KiB | 46.5 + 46.7 KiB: **+40 KiB in the program** |
| line height (`hhea`) | 1.362 em | 1.210 em: rows **11 % shorter** |
| x-height, capital height | 0.535, 0.714 em | 0.546, 0.728 em: **2 % larger** at the same size |
| width of the real texts (all 15 tables of the languages that use Latin, Greek or Cyrillic) | 1 | **1.02 on average** (1.015 to 1.035 by language), single strings up to 1.19 |

What changing the font would cost: the script (`make_latin_fonts.py` knows Open Sans's axes and names: Inter has `opsz` and `wght` and no `wdth`); the licence text of Inter next to `OFL-OpenSans.txt`; a new `check_fonts.py` run for all 17 languages; and above all the **layout**: every width in the window was tuned to Open Sans (the drop card 460, the inspector 312, the menus, the cards that must fit the smallest window of every language without scrolling), the text is 2 % wider and the rows are 11 % shorter, so the sizes of the type scale and several paddings would have to be tuned again and every card looked at in 17 languages and three window sizes, which the tests check for overflow but nobody here can judge by eye. An estimate: one day with a screen and the maintainer's eye, none of it urgent.

**Recommendation: keep Open Sans in the window** (the maintainer likes the proportions and the type as they are; the brand's Inter is already in the wordmark of the lockups as outlines, which is where it matters), and reconsider only when the window is next tuned as a whole. If it is ever done, do it in one change with the layout pass, never as a side effect of a palette.
