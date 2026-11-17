# Licensing

What licence covers what in this repository, what the source headers say and how they are
checked. This note is a draft: it has not been reviewed by a lawyer, and it states what the
project does, not legal advice.

## The licence in one paragraph

openSTL is free software. Its code is under the **GNU General Public License, version 3 or (at
your option) any later version**, SPDX identifier `GPL-3.0-or-later`; the text is in
[`LICENSE`](../LICENSE). The copyright holder is Edoardo Guerra (Copyright (c) 2026 Edoardo
Guerra). [`NOTICE`](../NOTICE) adds the few terms that section 7 of the GPL allows (the copyright
notices and author attributions stay in every copy, a modified version is marked as different, no
trademark rights in the name "openSTL" and the logo), a request, not a condition, to credit the author
in derived projects, and the list of third-party material.

## What covers what

| What | Licence | Where |
|---|---|---|
| The code: the four crates (`openstl-core`, `openstl-view`, `openstl-cli`, `openstl-gui`), `build.rs`, the tests | GPL-3.0-or-later, with the header in every file | `crates/` |
| The scripts: build, packaging, checks, test-part makers | GPL-3.0-or-later, with the header in every file | `scripts/` |
| The configuration of the build (`Cargo.toml`, `rust-toolchain.toml`, `.cargo/config.toml`) and of the issue forms | GPL-3.0-or-later, with the header | the root, `.github/` |
| The documents (`README.md`, `doc/`) and the logo and icon artwork | no header and no licence of their own: they are the maintainer's own work, distributed with the program | `README.md`, `doc/`, `doc/logo/`, `crates/openstl-gui/assets/icons/` |
| The seven sample models | **third-party, not covered by the GPL**: each one stays under the licence of its authors, which were not checked individually except where [the samples' README](../samples/real-world/README.md#sources-and-licences) says so | `samples/real-world/` |
| The embedded fonts: Open Sans, Noto Sans SC and Noto Sans JP (subsets) | SIL Open Font License 1.1; the texts are `OFL-OpenSans.txt` and `OFL.txt` next to the fonts | `crates/openstl-gui/assets/fonts/` |
| The fonts of the egui toolkit (crate `epaint_default_fonts`) | their own licences (the README lists them) | the Cargo registry |
| The Rust crates that openSTL is built with | their own licences | the Cargo registry; see [Dependencies](#dependencies) |
| The STEP files that the program writes | **no copyright and no owner**, see below | produced at run time |

## Source headers and the SPDX line

Every file of ours that can carry a comment starts with two lines, in the comment syntax of its
language (`//` in Rust, `#` in Python, shell, PowerShell, TOML and YAML, `REM` in `.cmd`):

```
Copyright (c) 2026 Edoardo Guerra
SPDX-License-Identifier: GPL-3.0-or-later
```

The first line says whose work it is. The second is an [SPDX](https://spdx.dev/) licence
identifier: a short, machine-readable way to say "this file is under the GNU GPL, version 3 or
later", which tools can read without parsing prose.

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
the time of the conversion, the author `('openSTL')` (the name of the program, not a person), an
empty organisation `('')`, `openSTL <version>` twice (the preprocessor and the originating
system) and an empty authorisation. No field names an owner, a person or an organisation. The
copyright in a converted file, if there is one, is the one of whoever made the model that was
converted, not the program's.

## Where the repository address occurs

The future home of the project is `https://github.com/OrynDesign/openSTL` (the name of the
repository is an assumption). It occurs in as few places as possible:

* `Cargo.toml`, `repository` of the workspace (the four crates inherit it; the two packaging
  scripts read it from there for the `README.txt` of the archives, which says where the source is);
* `NOTICE` (the source code and project page, and the request to link it);
* this note.

## Dependencies

The crates keep their own licences. They are listed in `Cargo.lock`, and each crate's licence is in
its `Cargo.toml` in the Cargo registry. A table of every dependency with its licence expression and
whether it is compatible with GPL-3.0-or-later, and a `THIRD-PARTY-NOTICES.txt` for the
archives, are still to do (see "Before any release: third-party notices" in the
[roadmap](roadmap.md#before-any-release-third-party-notices)).
