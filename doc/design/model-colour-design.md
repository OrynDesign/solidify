# Model colour: the user chooses the colour of the model

The maintainer asked for it: in the Settings menu the user can change the colour of the model (any colour) and put it back quickly. **The
default stays exactly what it is**: `Palette::model` of the theme (dark `0.76 0.79 0.85`, light `0.50 0.54 0.62`). Tried by the maintainer
on Windows on 2026-11-14: choosing a colour works, it is remembered and the reset puts the default back. Not recorded as tried on Linux
or macOS.

## Where it sits

`Settings > Model colour >` is a submenu after `Surfaces >`, with `Choose a colour...` and `Reset to default colour` (greyed while it is the
default). `menu.rs` has `Entry::swatch`: a small rounded square in the column of the check marks, the colour chosen, else the default as
bytes (dark `#C2C9D9`, light `#808A9E`).

**The picker is a card next to the menu, not inside it.** In the egui 0.35 sources a click inside a submenu closes every menu
(`CloseOnClick`), and a drag that leaves the submenu over its parent closes it: an overshoot of the square can lose the picker. The ready-made
`egui::color_picker` has English-only tooltips, a button that flips the numeric colour space of the whole window, an emoji copy button
and no hex field.

## The card (`colour_card.rs`)

Floating at the top right over the inspector (312 wide like it, about 382 high; at 860 x 560 it ends at y = 454), **not modal**: the
model stays in view, turns with the mouse and changes live while the colour is chosen. It stays until its Close button, Escape or
`Choose a colour...` chosen again. No OK, no Cancel: Reset is the way back. It holds a square (saturation to the right, value upwards), a
hue bar, a swatch and a hex field (`#RRGGBB`, `RRGGBB`, `#RGB`, case and spaces free), `R G B` number fields and the reset button.

Built by hand on the window's own `Hsv` (not egui's `Hsva`: the conversion had to be exact on bytes; the round trip was run over all 16.7
million colours once); the square is a mesh of 16 x 16 cells and the bar a mesh of seven stops. The hue is kept while saturation or value is
0 (`Hsv::kept_for`). The hex field selects all when it gets the keyboard, turns red while its text is no colour (and then changes nothing)
and shows the colour again when it loses the keyboard. The card is an `Area` of the Foreground order that senses clicks and drags,
registered before its controls, so the mouse over it does not turn the model behind it. Escape closes the card only when no menu was open
at the start of the frame (a menu keeps its Escape), the window of the Help menu is not open and no native dialog is. The colour is saved
when the mouse is let go or a typed value is complete, not at every frame of a drag, and when the card is closed or the window exits with a
change not yet written.

## What is stored

`App::model_colour: Option<Rgb>`: `None` is the default and stores nothing. `settings.txt` gets one line, only for a custom colour:
`model_colour = #3D6CF0`. A missing key or an invalid value (`red`, `#12345`, `#GGGGGG`, empty) leaves the default; a default user's file
stays **byte for byte** the same (a test pins it). An older program skips the line (and drops it the next time it saves). A later wrong line
does not cancel an earlier good one. `Reset settings...` clears it.

## The path to the shader

`App::stage` -> `View::colours = App::plain_colours(palette)` -> `Viewer::show` -> `GlMesh::paint` -> `uniform vec3 u_front` and `u_back`.
`model_colour::plain_colours` returns the palette colour **bit for bit** with `None` and `bytes / 255` with `Some`; it returns `BACK_COLOR`
(orange) for `back` whatever the choice, so a test pins that **only `u_front` changes**. The shader puts `base * (0.30 + 0.70 * diffuse)` on
the framebuffer without conversion: the colour chosen is that of a face that looks at the light, the others are darker, down to 30%. Any
colour is allowed, near the stage's too (Reset is a click away).

- `u_back` (orange) stays: it means "seen from behind: holes or flipped triangles". A model chosen orange loses that signal (the inspector
  still lists the faults).
- Deviation and Shapes (`inspect_gl.rs`) never read the choice: their colours mean something. While their analysis is pending the plain
  model is drawn, with the chosen colour.
- Theme switch: `Some` stays as chosen, `None` follows the theme's palette.

## Texts and tests

Three `Msg` in 17 languages (machine-made, never reviewed): `MenuModelColour`, `ModelColourChoose`, `ModelColourReset`; the card reuses
`QueueClose`; the hex field and `R G B` need no text. No glyph was added to the font subsets. 39 tests, all without a display (hex parse and
format, HSV on a grid, the palette colours pinned by value, `None` bit for bit, the settings file, the menu rows and swatches in both looks,
the card's geometry at three window sizes and its layout in 17 languages x 3 sizes x 2 looks x 3 states). `scripts/check_shaders.py` draws the
plain program on Mesa with each palette colour, six chosen colours and a back face (80 checks).

## Still to try by hand (Linux, macOS; Windows has done it)

Settings > Model colour > Choose a colour...: the card appears at the top right and the menu closes by itself; dragging in the square and
the bar changes the colour live with nothing flickering and the mouse over the card never turning the model; `#FF8800` typed in the field,
`zz` turns the text red and changes nothing; Escape closes the card and the colour stays; `Reset to default colour` brings back exactly the
first grey-blue; Dark and Light keep a chosen colour; the colour is back after a restart (`model_colour = #...` in `settings.txt`); Help with
the card open (Escape belongs to the Help window), and Escape on an open menu closes the menu, not the card.

## Not done, risks

- The square and the bar answer the mouse and touch only (the hex and the numbers can be typed and tabbed to); no eyedropper, no palette of
  swatches, no colour per look; 8-bit sRGB only.
- The card covers the top of the inspector while it is open (a tall result card may be partly covered): a click or Escape away.
