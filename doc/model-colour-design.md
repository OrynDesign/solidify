# Model colour: the user chooses the colour of the model

Design note (2026-11-13, branch `color-dev`), written before the code and brought up to date with
what was built. The maintainer asked for it: in the Settings menu the user can change the colour of
the model (any colour) and put it back quickly. **The default stays exactly what it is now**:
`Palette::model` of the theme (dark `0.76 0.79 0.85`, light `0.50 0.54 0.62`). **Nothing of this was
ever seen on a screen or drawn by a real GPU**: it is laid out in memory (egui without a display) and
the shader was drawn on Mesa; the maintainer's hand test is at the end.

## Where it sits

`Settings > Model colour >` is a submenu after `Surfaces >`, before the separator:

    Settings   Theme >           +------------------------------+
               Language >        | [##] Choose a colour...      |   swatch = the colour in use
               Surfaces >        |      Reset to default colour |   greyed while it is the default
               Model colour >  ->+------------------------------+
               ----------
               Reset settings...

`menu.rs` gained `Entry::swatch`: a small rounded square in the column of the check marks (the other
entries of its list leave the room, as they do for ticks). The swatch is the colour chosen, else the
default as bytes (dark `#C2C9D9`, light `#808A9E`).

**The picker is a card next to the menu, not inside it.** In the egui 0.35 sources a click inside a
submenu closes every menu (`CloseOnClick`; `SubMenu::config` can switch that off for one submenu), and a
drag that leaves the submenu over its parent closes it (`hovering_other_menu_entry`): an overshoot of
the square can lose the picker. The ready-made `egui::color_picker` has English-only tooltips, a button
that flips the numeric colour space of the whole window, an emoji copy button and no hex field.

## The card (`colour_card.rs`)

Floating at the top right over the inspector (312 wide like it, about 382 high; at 860 x 560 it ends at
y = 454), **not modal**: the model stays in view, turns with the mouse and changes live while the colour
is chosen. It stays until its Close button, Escape or `Choose a colour...` chosen again. No OK, no
Cancel: Reset is the way back.

    +--------------------------------------+
    | Model colour               [x Close] |    title = the submenu's text, Close = the existing "Close"
    | +----------------------------------+ |
    | |              (o)                 | |    square: saturation to the right, value upwards
    | +----------------------------------+ |
    | [==========|=======================] |    hue bar
    | [##] [ #3D6CF0 ]                     |    swatch, hex field (#RRGGBB, RRGGBB, #RGB, case and spaces free)
    |  R [ 61]  G [108]  B [240]           |    number fields (drag or type)
    | [       Reset to default colour    ] |    the same action as in the menu, greyed at the default
    +--------------------------------------+

Built by hand in the look of the window, on the window's own `Hsv` (not egui's `Hsva`: the conversion had
to be exact on bytes, see below); the square is a mesh of 16 x 16 cells and the bar a mesh of seven
stops, as egui draws its own. The hue is kept while saturation or value is 0 (`Hsv::kept_for`). The hex
field selects all when it gets the keyboard, turns red while its text is no colour (and then changes
nothing) and shows the colour again when it loses the keyboard. A drag that leaves the square is clamped
to its edge. The card is an `Area` of the Foreground order that senses clicks and drags, registered
before its controls, so the mouse over it does not turn the model behind it (a test asks egui which layer
is under a point of the card). It is drawn after the stage and before the window of the Help menu.

Escape closes the card only when no menu was open at the start of the frame (a menu keeps its Escape),
the window of the Help menu is not open and no native dialog is. The colour is saved when the mouse is
let go or a typed value is complete, not at every frame of a drag, and when the card is closed or the
window exits with a change not yet written.

## What is stored

`App::model_colour: Option<Rgb>`: `None` is the default and stores nothing, `Some` is sRGB bytes.
`settings.txt` gets one line, only for a custom colour: `model_colour = #3D6CF0`. A missing key, an
invalid value (`red`, `#12345`, `#GGGGGG`, empty; `Rgb::parse` accepts `#RRGGBB`, `RRGGBB`, `#RGB`) and
every file of today leave the default; a default user's file stays **byte for byte** the same (a test
pins it). `Settings::parse` already ignored what it did not understand, so an **older program skips the
line** (and drops it the next time it saves: it does not know the key); the new one reads every old
file. A later wrong line does not cancel an earlier good one, as with the other keys. `Reset settings...`
clears it. `App::from_settings` builds the window from what `run` read, so the file's colour reaching the
window is tested.

## The path to the shader

`App::stage` -> `View::colours = App::plain_colours(palette)` -> `Viewer::show` (the closure of the paint
callback) -> `GlMesh::paint` -> `uniform vec3 u_front` and `u_back`. `model_colour::plain_colours`
returns the palette colour **bit for bit** with `None` and `bytes / 255` (`Rgb::unit`) with `Some`; it
returns `BACK_COLOR` (orange) for `back` whatever the choice, so a test pins that **only `u_front`
changes**. The shader puts `base * (0.30 + 0.70 * diffuse)` on the framebuffer without conversion: the
colour chosen is that of a face that looks at the light, the others are darker, down to 30%. Any colour
is allowed, near the stage's too (Reset is a click away).

- `u_back` (`BACK_COLOR`, orange) stays: it means "seen from behind: holes or flipped triangles". A model
  chosen orange loses that signal (the inspector still lists the faults): said here and in the code.
- Deviation and Shapes (`inspect_gl.rs`) never read the choice: their colours mean something. While
  their analysis is pending the plain model is drawn, with the chosen colour.
- Theme switch: `Some` stays as chosen, `None` follows the theme's palette as today.

## Texts, tests, what was checked

**Texts**: three new `Msg`, 17 languages, machine-made and never reviewed: `MenuModelColour` ("Model
colour"), `ModelColourChoose` ("Choose a colour..."), `ModelColourReset` ("Reset to default colour").
The card reuses `QueueClose`; the hex field and `R G B` need none (the letters are not translated).
`check_fonts.py` is green: the characters of the new texts were already in the four font subsets, so
nothing was rebuilt (a regenerated set has the same coverage and differs only in a timestamp).

**Tests** (39 new, one of them `#[ignore]`, and five existing ones extended; all without a display): `model_colour.rs` (hex parse and format for every form,
every byte and a list of bad inputs; HSV on the known colours and on a grid, and an `#[ignore]` test of
all 16.7 million colours, run once: the round trip through HSV is **exact**; the palette colours and
`BACK_COLOR` pinned by value; `None` is `palette.model` bit for bit in both looks; only `front` changes;
the theme changes the default and never the choice), `settings.rs` (defaults, round trip for every
choice and every byte, the default file pinned, a colour is one more line and nothing else changes,
every way of writing it, bad values, a file of the older kind, reset), `app.rs` (the file reaches the
window and back, the menu rows and swatches in both looks, clicks through the real menu, the menus
fit in 17 languages at 860 x 560), `colour_card.rs` (geometry at 700 x 480, 860 x 560 and 1100 x 720, in
front of and blocking what is behind, closing, Escape with and without a menu, a drag and its save at
the release, the hue bar and a grey, a typed hex and a typed number, Reset, the look, the meshes, and the
layout in 17 languages x 3 sizes x 2 looks x 3 states: no text cut short, spilling or overlapping).
`scripts/check_shaders.py` draws the plain program on Mesa (OpenGL core 3.3 and ES 3.2) with each
palette colour, six chosen colours and a back face: 80 checks, 0 failed, and 28 fail with a deliberately
broken shader.

## Hand test, Windows PC

(1) Open a model and note its grey-blue. (2) Settings > Model colour > Choose a colour...: the card appears
at the top right, over the inspector; the menu closed by itself. (3) Drag in the square and the bar,
rotating the model meanwhile: it changes live, nothing flickers, the cursor is a cross, the mouse over the
card never turns the model. (4) Type `#FF8800` in the field (it selects all when you click in it); type
`zz`: the text turns red and nothing changes; click on the card's background: the field shows the colour
again. Drag a number (R G B) and type one. (5) Escape: the card closes, the colour stays. (6) The menu shows
the swatch and `Reset to default colour` enabled: click it, **the model is exactly the first grey-blue**,
the entry is greyed. (7) Choose a colour, switch Dark and Light (it stays; with the default the model
changes with the look), then Deviation and Shapes (their own colours). Try a colour close to orange: the
back faces of a model with a hole are no longer told apart (by design). (8) Close the program and open it:
the colour is back, `%APPDATA%\Solidify\settings.txt` has `model_colour = #...` and nothing else changed.
(9) `Reset settings...`: default again and the line is gone. (10) Open the Help menu with the card open
(Escape belongs to the Help window), and open a menu and press Escape (it closes the menu, not the card).

## Not done, risks

- Never seen on a screen: the square and the bar are meshes laid out in memory only (look at their
  colours first); the 60 Hz of a drag repaints the 3D view as an orbit does.
- Not operable from the keyboard: the square and the bar answer the mouse and touch only; the hex and
  the numbers can be typed and tabbed to. No eyedropper, no palette of swatches, no colour per look.
- 8-bit sRGB only (exact colours come from the hex field); machine-made translations.
- The card covers the top of the inspector while it is open (the foot, with Convert, is below it at
  860 x 560, but a tall result card may be partly covered): it is a click or Escape away.
- `doc/usage.md`, `doc/changelog.md` and `README.md` do not mention it yet (the documentation branch).
