<!-- What this changes, and why. -->

## What changed


## How it was checked

<!-- The commands you ran and what they said; what you could not check (for the window: that it
     was never seen on a screen is a fine thing to say). See CONTRIBUTING.md. No check runs on a pull
     request: the checks of the repository run after the merge into main, so run them here first. -->

- [ ] `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass
- [ ] `python3 scripts/license_headers.py --check` passes (a new source file has the licence header)
- [ ] A change to the conversion: `scripts/check_suite.py --models YOUR_FOLDER --bin target/release/solidify` passes on your own models database (the repository holds no model: do not attach or name one, give the verdict and the numbers)

## Contributor Licence Agreement

<!-- Required before a pull request is merged. Read CLA.md at the root of the repository. It is a
     licence, not an assignment: you keep your copyright. Tick the box, or write the sentence in a
     comment. One acceptance covers your later pull requests too. -->

- [ ] I have read CLA.md and I agree to it.
