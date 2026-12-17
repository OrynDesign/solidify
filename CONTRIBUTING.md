# Contributing to Solidify

Thank you for wanting to help. Solidify converts STL, 3MF, OBJ and PLY meshes into STEP solids;
the code is free software under the GNU General Public License, version 3 or later (see
[LICENSE](LICENSE) and [NOTICE](NOTICE)).

## Before you start

- **A bug or an idea:** open an issue first (in the program, Help > Report a problem... writes the
  report for you). For a large change, say what you plan before you write it.
- **A model that does not convert:** attach it only if you may share it. Never attach a model that is
  confidential or that belongs to someone else.
- **Models for the tests:** the repository holds none, and nothing in it names a model of somebody else. You test
  with a database of your own, a folder or a private git repository ([doc/models.md](doc/models.md)). Never add a
  model file, or the name or the source of a model, to the repository (the `.gitignore` refuses the extensions): describe
  the shape instead.

## The Contributor Licence Agreement

Every contributor accepts the [CLA](CLA.md) before a pull request is merged. It is a licence, not
an assignment: **you keep your copyright**, and you allow the maintainer to use and relicense your
contribution (see the text). It is a draft that no lawyer has reviewed yet.

You accept it by writing exactly this sentence in the description of your pull request, or in a
comment on it:

> I have read CLA.md and I agree to it.

The pull-request template has it as a box to tick. One acceptance covers your later contributions
too.

## How to make a change

1. Fork the repository and branch from `sw-dev`, the reference branch (`main` is the stable line, not
   the place for changes). The branches are described in [doc/git-workflow.md](doc/git-workflow.md).
2. Make the change with its test: a fix comes with a test that fails before and passes after.
3. Before you open the pull request, run the quality gate (Rust 1.92, pinned by `rust-toolchain.toml`):

   ```
   cargo fmt --all -- --check
   cargo clippy --workspace --all-targets -- -D warnings
   cargo test --workspace
   venv/bin/python -m unittest discover -s scripts
   venv/bin/python scripts/license_headers.py --check
   ```

   The scripts need Python 3.8 or later, in a virtual environment made once (`python3 -m venv venv && venv/bin/pip install
   cadquery-ocp numpy fonttools`, with a `python3` of 3.8 or later: [doc/building.md](doc/building.md#tools-in-scripts)); `venv/`
   is ignored by git. Then check the result of the program on models, with OpenCASCADE and a database of your own, or the
   starter one that the repository makes from nothing (with the program as it is two of its checks fail, see
   [doc/models.md](doc/models.md#the-starter-database)):

   ```
   venv/bin/python scripts/make_starter_db.py DIR        # once, if you have no database
   export SOLIDIFY_MODELS=DIR                            # a folder; the scripts also take --models FOLDER_OR_GIT_URL
   cargo test -p solidify-core -p solidify-cli           # the tests that need models skip without a database
   venv/bin/python scripts/check_suite.py --bin target/release/solidify
   venv/bin/python scripts/check_golden.py --bin target/release/solidify --out before.json     # on the program as it is
   venv/bin/python scripts/check_golden.py --bin target/release/solidify --compare before.json # after your change
   ```

   `check_suite.py` judges every result within the tolerances of `scripts/tolerances.json`; `check_golden.py` says what got
   worse than before (`before.json` holds the names of your models: git ignores it in the root of the repository, and it is never committed). A kit for the Fusion probe, built from the same database,
   is in [doc/kits.md](doc/kits.md). All of it in [doc/models.md](doc/models.md).

   The window crate (`solidify-gui`) is also linted for Windows and macOS with `cargo clippy -p
   solidify-gui --all-targets --target <T> -- -D warnings` (the four targets are in
   [doc/git-workflow.md](doc/git-workflow.md)).
4. A new source file starts with the three lines of the licence header (copyright, SPDX
   identifier, and the line that points to `NOTICE`; `venv/bin/python scripts/license_headers.py --apply`
   adds them).
5. Commit messages: a tag first (`core:`, `cli:`, `gui:`, `build:`, `test:`, `doc:`, `chore:`),
   English, infinitive mood, a short subject, the detail in the body. One commit per topic.
6. Open the pull request against `sw-dev` and describe what changed, how you checked it, and what you
   could not check. The checks of the repository (`ci.yml`) do not start on a pull request, so that anybody can open one
   without a run being paid for: the commands above are yours to run before you open it, and the maintainer starts the checks
   by hand when the pull request has been reviewed.

## Things to know

- The texts of the window are in 17 languages, written by a machine and not reviewed by native
  speakers; corrections are welcome. A new text needs glyphs that the embedded fonts have
  (`venv/bin/python scripts/check_fonts.py` checks it; it needs `fonttools`).
- Say what you ran and on which system; a change to the window is judged by tests that draw it
  without a display, so say if you saw it on a screen.
- The STEP files that the program writes carry no copyright and no owner. Please keep it so.
