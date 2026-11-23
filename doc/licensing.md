# Licensing

What licence covers what in this repository, what the source headers say and how they are
checked. This note is a draft: it has not been reviewed by a lawyer, and it states what the
project does, not legal advice.

## The licence in one paragraph

Solidify is free software. Its code is under the **GNU General Public License, version 3 or (at
your option) any later version**, SPDX identifier `GPL-3.0-or-later`; the text is in
[`LICENSE`](../LICENSE). The copyright holder is Edoardo Guerra (Copyright (c) 2026 Edoardo
Guerra). [`NOTICE`](../NOTICE) adds the few terms that section 7 of the GPL allows (the copyright
notices and author attributions stay in every copy, a modified version is marked as different, no
trademark rights in the name "Solidify" and the logo), a request, not a condition, to credit the author
in derived projects, and the list of third-party material. The program shows the copyright, the short notice of the
GPL (free software, no warranty) and the two addresses in Help > About Solidify..., in English in
every language.

## What covers what

| What | Licence | Where |
|---|---|---|
| The code: the four crates (`solidify-core`, `solidify-view`, `solidify-cli`, `solidify-gui`), `build.rs`, the tests | GPL-3.0-or-later, with the header in every file | `crates/` |
| The scripts: build, packaging, checks, test-part makers | GPL-3.0-or-later, with the header in every file | `scripts/` |
| The configuration of the build (`Cargo.toml`, `rust-toolchain.toml`, `.cargo/config.toml`) and of the issue forms | GPL-3.0-or-later, with the header | the root, `.github/` |
| The documents (`README.md`, `doc/`) and the logo and icon artwork | no header and no licence of their own: they are the maintainer's own work, distributed with the program | `README.md`, `doc/`, `brand/`, `crates/solidify-gui/assets/icons/` |
| The seven sample models | **third-party, not covered by the GPL**: each one stays under the licence of its authors, which were not checked individually except where [the samples' README](../samples/real-world/README.md#sources-and-licences) says so | `samples/real-world/` |
| The embedded fonts: Open Sans, Noto Sans SC and Noto Sans JP (subsets) | SIL Open Font License 1.1; the texts are `OFL-OpenSans.txt` and `OFL.txt` next to the fonts | `crates/solidify-gui/assets/fonts/` |
| The fonts of the egui toolkit (crate `epaint_default_fonts`) | their own licences (the README lists them) | the Cargo registry |
| The Rust crates that Solidify is built with | their own licences | the Cargo registry; see [Dependencies](#dependencies) |
| The STEP files that the program writes | **no copyright and no owner**, see below | produced at run time |

## Source headers and the SPDX line

Every file of ours that can carry a comment starts with three lines, in the comment syntax of its
language (`//` in Rust, `#` in Python, shell, PowerShell, TOML and YAML, `REM` in `.cmd`):

```
Copyright (c) 2026 Edoardo Guerra
SPDX-License-Identifier: GPL-3.0-or-later
Additional terms (GPLv3 section 7): see the file NOTICE.
```

The first line says whose work it is; the second is an [SPDX](https://spdx.dev/) identifier, a machine-readable way to say "this file is under the GNU GPL, version 3 or later"; the third is the notice that section 7 of the GPL asks for when a copyright holder adds terms: it points to [`NOTICE`](../NOTICE).

`scripts/license_headers.py` keeps them in place. It takes its list of files from `git ls-files`:

```
python3 scripts/license_headers.py --check     # list the files without the header; exit 1 if any
python3 scripts/license_headers.py --apply     # add the header where it is missing (safe to repeat)
```

Run `--check` before a merge (it is cheap), and `--apply` after adding a file. A file type that
the script does not know yet fails the check until somebody decides, in the tables at the top of
the script, whether it takes the header or is left alone and why. The files left alone are: the
documents, JSON, images, fonts, the sample models, `Cargo.lock`, `LICENSE`, `NOTICE`, the
`.gitignore` and `.gitattributes` files, the macOS `Info.plist.in` (its copyright is the value
`NSHumanReadableCopyright`, and the Windows version resource says the same) and the Linux desktop
entry (it is embedded in the program and installed on the user's machine, and the format has no
copyright field). A header is only a comment: it changes no behaviour (the release program built
before and after converts a model into the same STEP file).

## The STEP files that the program writes

The program does not put a copyright or an owner into the STEP files it writes, and the writer
must not be changed to. What the header of a file says, as written today: `FILE_DESCRIPTION` is the
sentence "Solid converted from a triangle mesh: ..."; `FILE_NAME` holds the name of the output file,
the time of the conversion, the author `('Solidify')` (the name of the program, not a person), an
empty organisation `('')`, `Solidify <version>` twice (the preprocessor and the originating
system) and an empty authorisation. No field names an owner, a person or an organisation. The
copyright in a converted file, if there is one, is the one of whoever made the model that was
converted, not the program's.

## Contributions: the CLA

Whoever sends a change accepts the [CLA](../CLA.md) first, by writing one sentence in the pull
request (see [CONTRIBUTING](../CONTRIBUTING.md); the pull-request template has it as a box). It is a
licence grant and not an assignment: the contributor keeps the copyright, and gives the maintainer
(and a person or entity to which he transfers the project) a perpetual, worldwide, irrevocable
licence to use and sublicense the contribution under any licence, including a different one from
today's, and a patent licence for it. The text is a draft that no lawyer has reviewed. It is what
lets the maintainer change the licence of the whole project later; a contribution that arrives
without it cannot be merged.

## Where the repository address occurs

The future home of the project is `https://github.com/OrynDesign/Solidify` (the name of the
repository is an assumption). It occurs in as few places as possible:

* `Cargo.toml`, `repository` of the workspace (the four crates inherit it; the two packaging
  scripts read it from there for the `README.txt` of the archives, which says where the source is,
  and the About card of the window uses it as `CARGO_PKG_REPOSITORY`);
* `NOTICE` (the source code and project page, and the request to link it);
* this note.

## Dependencies

The program is built from Rust crates and embeds fonts. The table below is the inventory of
the crates that end up in the program, and the next one the fonts; the verdicts are a first sort
for a lawyer, not legal advice. **Verdicts:** *compatible* means that the licence is on the FSF's
[license list](https://www.gnu.org/licenses/license-list.html) (read on 2026-11-17) as compatible with
the GPL (and, for Apache-2.0, with version 3, which is the one that matters here), *unclear* means
that I could not settle it from what is written there, *incompatible* that it is not.

How the inventory was made: `cargo metadata --filter-platform <T>` for the five targets of the
project (Windows msvc and gnu, macOS Apple silicon and Intel, Linux), the crates reached from the
four crates of the workspace through normal dependencies, leaving out what exists only at build
time (build scripts, procedural macros and what only they need: 29 more crates, all permissive:
MIT, Apache-2.0, Unicode-3.0 and the like). That gives **224 different crates**: 146 for each
Windows target, 165 for each macOS target and 187 for Linux. It is an upper bound (a crate whose code a `cfg` cuts out of the program is still counted). One row for each licence expression; the crates of the larger rows are listed by `scripts/make_third_party_notices.py --table FILE`, which writes the whole table again from the registry.

| Licence expression | Crates | Verdict | Used under, and why | The crates |
|---|---|---|---|---|
| `(MIT OR Apache-2.0) AND OFL-1.1 AND Ubuntu-font-1.0` | 1 | **unclear** | MIT AND OFL-1.1 AND Ubuntu-font-1.0: permissive (Expat/X11 type); the FSF lists it as compatible with the GPL; SIL Open Font License 1.1, a licence for fonts (the FSF: a free copyleft licence for fonts, no statement on the GPL); fonts may be embedded in software of any licence if the fonts stay under the OFL; Ubuntu Font Licence 1.0: fonts may be bundled and embedded but must stay under this licence; the FSF list does not cover it; options not used: Apache-2.0 | epaint_default_fonts 0.35.0 |
| `MIT OR Apache-2.0` | 80 | **compatible** | MIT: permissive (Expat/X11 type); the FSF lists it as compatible with the GPL; options not used: Apache-2.0 | (`--table`) |
| `MIT` | 49 | **compatible** | MIT: permissive (Expat/X11 type); the FSF lists it as compatible with the GPL | (`--table`) |
| `Apache-2.0 OR MIT` | 20 | **compatible** | Apache-2.0: the FSF lists it as compatible with GPL version 3 (not with version 2): fine for GPL-3.0-or-later; options not used: MIT | (`--table`) |
| `Unicode-3.0` | 15 | **compatible** | Unicode-3.0: Unicode licence v3, for data and code: permissive, compatible with all versions of the GPL (the FSF) | (`--table`) |
| `Apache-2.0` | 11 | **compatible** | Apache-2.0: the FSF lists it as compatible with GPL version 3 (not with version 2): fine for GPL-3.0-or-later | (`--table`) |
| `MIT/Apache-2.0` | 8 | **compatible** | MIT: permissive (Expat/X11 type); the FSF lists it as compatible with the GPL; options not used: Apache-2.0 | (`--table`) |
| `Zlib OR Apache-2.0 OR MIT` | 7 | **compatible** | Zlib: permissive; the FSF lists it as compatible with the GPL; options not used: Apache-2.0, MIT | (`--table`) |
| `MIT OR Apache-2.0 OR Zlib` | 6 | **compatible** | MIT: permissive (Expat/X11 type); the FSF lists it as compatible with the GPL; options not used: Apache-2.0, Zlib | (`--table`) |
| `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | 4 | **compatible** | Apache-2.0 WITH LLVM-exception: Apache-2.0 with an exception for compiled code; options not used: Apache-2.0, MIT | linux-raw-sys 0.12.1, linux-raw-sys 0.4.15, rustix 0.38.44, rustix 1.1.6 |
| `Apache-2.0/MIT` | 2 | **compatible** | Apache-2.0: the FSF lists it as compatible with GPL version 3 (not with version 2): fine for GPL-3.0-or-later; options not used: MIT | pollster 1.0.1, rustc-hash 1.1.0 |
| `BSD-3-Clause` | 2 | **compatible** | BSD-3-Clause: permissive; the FSF lists it as compatible with the GPL | tiny-skia 0.11.4, tiny-skia-path 0.11.4 |
| `BSD-3-Clause OR Apache-2.0` | 2 | **compatible** | BSD-3-Clause: permissive; the FSF lists it as compatible with the GPL; options not used: Apache-2.0 | moxcms 0.8.1, pxfm 0.1.30 |
| `BSL-1.0` | 2 | **compatible** | BSL-1.0: Boost licence: permissive; the FSF lists it as compatible with the GPL | clipboard-win 5.4.3, error-code 3.4.0 |
| `MIT OR Zlib OR Apache-2.0` | 2 | **compatible** | MIT: permissive (Expat/X11 type); the FSF lists it as compatible with the GPL; options not used: Zlib, Apache-2.0 | miniz_oxide 0.8.9, miniz_oxide 0.9.1 |
| `Unlicense OR MIT` | 2 | **compatible** | Unlicense: public domain dedication; the FSF lists it as compatible with the GPL; options not used: MIT | byteorder-lite 0.1.0, memchr 2.8.3 |
| `Zlib` | 2 | **compatible** | Zlib: permissive; the FSF lists it as compatible with the GPL | foldhash 0.2.0, zlib-rs 0.6.8 |
| `(MIT OR Apache-2.0) AND Unicode-3.0` | 1 | **compatible** | MIT AND Unicode-3.0: permissive (Expat/X11 type); the FSF lists it as compatible with the GPL; Unicode licence v3, for data and code: permissive, compatible with all versions of the GPL (the FSF); options not used: Apache-2.0 | unicode-ident 1.0.27 |
| `0BSD OR MIT OR Apache-2.0` | 1 | **compatible** | 0BSD: permissive, no conditions; options not used: MIT, Apache-2.0 | adler2 2.0.1 |
| `Apache-2.0 AND MIT` | 1 | **compatible** | Apache-2.0 AND MIT: the FSF lists it as compatible with GPL version 3 (not with version 2): fine for GPL-3.0-or-later; permissive (Expat/X11 type); the FSF lists it as compatible with the GPL | dpi 0.1.2 |
| `Apache-2.0 OR GPL-2.0-only` | 1 | **compatible** | Apache-2.0: the FSF lists it as compatible with GPL version 3 (not with version 2): fine for GPL-3.0-or-later; options not used: GPL-2.0-only | self_cell 1.3.0 |
| `BSD-2-Clause` | 1 | **compatible** | BSD-2-Clause: permissive; the FSF lists it as compatible with the GPL | arrayref 0.3.9 |
| `BSD-2-Clause OR Apache-2.0 OR MIT` | 1 | **compatible** | BSD-2-Clause: permissive; the FSF lists it as compatible with the GPL; options not used: Apache-2.0, MIT | zerocopy 0.8.63 |
| `CC0-1.0` | 1 | **compatible** | CC0-1.0: public domain dedication; the FSF lists it as compatible with the GPL, and notes that for software it grants no patent licence | hexf-parse 0.2.1 |
| `ISC` | 1 | **compatible** | ISC: permissive; the FSF lists it as compatible with the GPL | libloading 0.8.9 |
| `MIT / Apache-2.0` | 1 | **compatible** | MIT: permissive (Expat/X11 type); the FSF lists it as compatible with the GPL; options not used: Apache-2.0 | cgl 0.3.2 |

**Result for the crates:** no crate is incompatible and none is unclear but `epaint_default_fonts`,
which is unclear only because of the fonts it carries (next table). Where a crate offers a choice
the row says which option is used: `self_cell` is `Apache-2.0 OR GPL-2.0-only` and is used under
Apache-2.0 (GPL-2.0-only alone is not compatible with GPL version 3). Many crates are
`Apache-2.0` only (`winit`, `glutin`, `ab_glyph`...): fine for GPL-3.0-or-later, not for a
program that would be GPL version 2 only.

### Fonts

| Font | Where | Licence | Verdict | Why |
|---|---|---|---|---|
| Open Sans, Regular and SemiBold subsets | `crates/solidify-gui/assets/fonts/`, `OFL-OpenSans.txt` | SIL OFL 1.1, Copyright 2020 The Open Sans Project Authors, no reserved name | unclear | The OFL lets a font be embedded in software of any licence if the font stays under the OFL and its notice travels with it; the FSF list calls it "a free copyleft license for fonts" and says nothing of the GPL. The subsets are modified fonts: the name table still carries the copyright and the licence |
| Noto Sans SC and Noto Sans JP, subsets | the same folder, `OFL.txt` | SIL OFL 1.1, Copyright 2014-2021 Adobe, **Reserved Font Name "Source"** | unclear | As above. The reserved name "Source" must not be used by a modified version: the subsets keep the names "Noto Sans SC" and "Noto Sans JP", which are not it |
| Ubuntu Light | crate `epaint_default_fonts` (the fallback of the window) | Ubuntu Font Licence 1.0 | unclear | Fonts may be bundled and embedded but must stay under this licence; the FSF list does not cover it |
| Hack | the same crate | MIT (Source Foundry Authors, 2018), DejaVu changes in the public domain, Bitstream Vera Sans Mono under the Bitstream Vera Licence with reserved names "Bitstream" and "Vera" | unclear | The MIT part is compatible; the Bitstream Vera Licence is not on the FSF list |
| Noto Emoji | the same crate | SIL OFL 1.1 | unclear | As for the other OFL fonts |
| emoji-icon-font | the same crate | MIT (John Slegers, 2014) | compatible | Permissive |
| Cantarell, 31 KB | crate `sctk-adwaita` (Linux only: the title bar of a Wayland window) | SIL OFL 1.1 "as far as the crate says"; the crate ships no text for it | unclear | As above, and the copyright line is not known |

The embedded fonts are data that the program draws with, not code that is linked into it; the
question for the lawyer is whether shipping them inside a GPL program needs more than keeping their
texts with the program, and whether the Ubuntu and Bitstream Vera licences allow it as the OFL does.

### The notices that must travel with the program

Almost every licence above asks for its text and the copyright line of its authors to travel
with a binary. Nothing of this is in the archives yet (`LICENSE` and `NOTICE` are). The proposal,
not decided: `scripts/make_third_party_notices.py` writes `THIRD-PARTY-NOTICES.txt` from the
licence files in the sources of the crates (the registry that a build has already downloaded)
and the OFL texts of the fonts, each text once with the list of the crates that carry it; the
two packaging scripts would run it and put the file in the archive next to `NOTICE`, and the
About card and `NOTICE` would point to it. On the 224 crates it writes **461 KB** (47 KB
compressed), 136 different texts; 32 crates ship no licence file at all (`egui`, `eframe`, the
`objc2` family...): the file lists them with the licence their `Cargo.toml` names and their authors,
and what the MIT licence asks of them (the copyright line) is only as good as that. The file does not
change with the date; `--check` says whether a file is what the script would write now. Not
committed: by default it goes to `dist/`, which Git ignores.
