# Solidify brand files

The logo of Solidify, from the maintainer's GitHub organisation. The mark is copied **verbatim**; the two lockups are the published ones with their third line taken out (see "Provenance").

| File | What it is |
|---|---|
| `solidify-mark.svg` | The app icon: a black rounded tile with a radial sheen and a flat grey rim, an **S** made of straight bars and two semicircles (uniform stroke, flat ends, a cyan-to-blue gradient) standing in front of its own triangle mesh, offset down and to the right. 226 polygons, 6 paths, no raster, no script, no text. |
| `solidify-lockup-light.svg` | The mark and the wordmark "Solidify" (Inter 600, set as outlines; the two dots of the i are blue diamonds), for light backgrounds. |
| `solidify-lockup-dark.svg` | The same for dark backgrounds (only the colours of the wordmark differ). |

## Provenance

- Upstream: `https://github.com/OrynDesign/.github`, folder `brand/solidify/`, branch `main`. Fetched on 2026-11-19. The reference for the colours and the type is `BRAND.md` of the same repository (git blob `6e270786196829ccefd12b9650a43f51024509b7`); `doc/visual-identity.md` has the tokens this program uses and where.
- `solidify-mark.svg` is the upstream file, unchanged.
- The upstream lockups have a third line under the wordmark, "BY ORYNDESIGN", set as outlines. On the maintainer's order of 2026-11-19 (the program is called only "Solidify") the line was taken out, and the lockups here are the result. The upstream originals are not kept in the repository: their git blob ids are listed so that a new download can be recognised, and the steps below make the files again from them.
- Integrity: the first column is the git blob id of the upstream file (`git hash-object` of the file here gives the same id for the mark only: the lockups were changed); the second is the SHA-256 of the file in this folder.

| File | git blob of the upstream file | SHA-256 of the file here |
|---|---|---|
| `solidify-mark.svg` | `3f3c2859c1342a67f3edde1f21c7ec5c730a0c3d` | `3cc41f8971464b049a6a509fca37fe0dbb3142dfb5534536437ebaafdd80929f` |
| `solidify-lockup-light.svg` | `c7158cbdb5654fae3bd3fc57df2592aa5d29ac38` | `36c205f0955cdaa463c22d5f20908194045c1abecdbf64da2aeb89ce6627ed0d` |
| `solidify-lockup-dark.svg` | `983f57f6488d49edcc43f48d2ad9dbe1f6ee3fb3` | `ecef7e8ca53de3d62e207a91592ffae39da793be49c882943e15f79116863e69` |

## How the lockups were made

`venv/bin/python scripts/make_lockups.py UPSTREAM_LIGHT.svg UPSTREAM_DARK.svg` (the two upstream files; `--check` writes nothing and says whether `brand/` is what they give). Each file goes through exactly these steps, and nothing else of it changes (the mark, the gradients, the wordmark and its two diamonds stay byte for byte):

1. The upstream file must be the one the script was written for (its git blob id, in the table above).
2. The line is found by its structure: the last element of the file, a `<path>` filled with one flat colour (the body-text colour of the brand: `#565B63` light, `#869196` dark) that follows the wordmark (a `<path>` filled with the gradient `ink`) and its two diamonds (two `<polygon>` filled with `ogh`). It is deleted.
3. The wordmark and the diamonds, which sat above the line, are put inside `<g transform="translate(0 10.4)">`: 10.4 units lower, so that the middle of the letters (capitals and descender together) is the middle of the mark.
4. The `<title>` and the `aria-label` become "Solidify" (they said who made it).
5. The box is cropped to what is drawn, with a unit of margin: `viewBox="22 29 641 192"` (it was `0 0 695 250`; `width` and `height` follow).

## Rules

- The logo is **never recoloured, redrawn or stretched.** The tile, its rim and the S keep their colours on every background; the Ocean colours appear only inside the S and its mesh.
- The window and the About card name only "Solidify"; the maintainer is the copyright holder.
- The small and medium drawings used for the icons are not copies: `scripts/make_icons.py` derives them from `solidify-mark.svg` (see `doc/visual-identity.md`).

## Where they are used

- `solidify-mark.svg` is also the Linux scalable icon (`scripts/package-linux.sh`) and the source of the large icon sizes (`scripts/make_icons.py`, `scripts/make_icns.py`).
- `crates/solidify-gui/src/logo.rs` draws the same mark with the painter; a test compares its numbers and colours with `solidify-mark.svg`.
- `scripts/make_icons.py` and `scripts/make_icns.py` render the icons.
- The header of `README.md` is the lockup: a `<picture>` that shows `solidify-lockup-dark.svg` on a dark page and `solidify-lockup-light.svg` on a light one.

## Updating

Replace the mark with the new upstream file; download the two lockups again, add their git blob ids to `UPSTREAM` in `scripts/make_lockups.py` (and look at what changed: the steps assume the structure described above), make the lockups, and note the new blob ids, SHA-256 values and the date here. Then run the commands of the section "Regenerating every asset" of `doc/visual-identity.md`. The test of the painted mark fails until `logo.rs` follows a changed mark.
