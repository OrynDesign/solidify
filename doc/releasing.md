# Making a release

Part of the [Solidify documentation](../README.md#documentation).

A release is three packages that people download from the Releases page of the repository, each with a
`.sha256` file. The programs come already built; nobody has to download the source.

| System | File | Made by | On |
|---|---|---|---|
| Windows, 64-bit | `solidify-<version>-windows-x86_64.zip` | `scripts/package_windows.py` | `windows-2025` |
| Linux, 64-bit | `solidify-<version>-linux-x86_64.tar.gz` | `scripts/package-linux.sh --max-glibc 2.28` | `ubuntu-24.04`, in an `almalinux:8` container |
| macOS, Apple silicon and Intel | `solidify-<version>-macos-universal.zip` | `scripts/package-macos.sh` | `macos-15` |

The workflows are thin: they install the toolchain of `rust-toolchain.toml` and call these scripts, which run on
a computer too ([Building from source](building.md)), then `scripts/release_check.py`. They use only the actions of
GitHub itself (`checkout`, `upload-artifact`, `download-artifact`), each pinned to a commit, and `cargo --locked`.

- **`.github/workflows/ci.yml`**, on every push and pull request to `main` and `sw-dev` (not for changes that touch only
  documents, samples or the brand folder) and when started by hand: format, licence headers and the tests of the release
  scripts on Linux, then clippy (warnings are errors) and the tests on Linux and Windows. **macOS runs only when the
  workflow is started by hand and on branches named `ci-mac-*`**, and there only clippy, the command line and the window
  (the core and the viewer run on the other two): its minutes cost ten times those of Linux while the repository is
  private. On branches named `ci-*` two more jobs ask whether the systems write the same STEP files: each builds the
  command line and `scripts/crossos_check.py` converts a few models; then the files of Windows (and of macOS, where it
  runs) are compared with those of Linux. Two more build and check the Linux and the Windows package as the release does
  (kept as artifacts for a day), and a warning says when the notes of the release are missing or have placeholders. A
  newer push to a branch cancels the run of the older one.
- **`.github/workflows/release.yml`**, on a tag `vX.Y.Z` or `vX.Y.Z-suffix`, or started by hand. It builds the three
  packages, checks them and, **for a tag only**, makes the release as a **draft** (a suffix such as `-rc1` makes it a
  pre-release). Nothing is published until you press *Publish release*. Started by hand it only keeps the files as
  artifacts of the run (a trial); its `only` choice builds a single system, which is what to use while mending one of them.

## Making a release

1. The version is the one of `Cargo.toml` (`[workspace.package]`): the window says it in Help > About, `solidify --version`
   and the header of every STEP file say it, and so do the properties of the `.exe` and the `Info.plist`. Change it only
   for a new release, together with `Cargo.lock` (`cargo check`), and commit both.
2. Write the text of the release in `doc/releases/<version>.md` (the draft takes its description from it) and the entry in
   [the changelog](changelog.md). The tag of a release is refused while the file is missing or has a `[[...]]` placeholder
   left; a tag with a suffix, a trial run and the checks of a `ci-*` branch only warn (a draft without the file gets the
   text that GitHub writes from the commits).
3. The last run of `ci.yml` on the code must be green (it skips a commit that touches only documents: look at the one
   before). On the commit to release, make the tag and push it: `git tag -a v0.1.0 -m "Solidify 0.1.0"`,
   `git push origin v0.1.0`. The tag must be the version of `Cargo.toml` (`v0.1.0-rc1` is a pre-release of 0.1.0): the first
   job refuses any other.
4. Wait for the run (Actions > release). Then open the draft (Releases), check the three packages and the text, try
   at least the Windows zip on a Windows PC as a user would (below), and press *Publish release*. The repository is
   private until then: a release of a private repository can be downloaded only by people who can open the repository.
5. A published version is never replaced: a mistake in it means a new version (`v0.1.1`). Before publishing, to run
   again: delete the draft (Releases) and the tag (`git push origin :refs/tags/v0.1.0`), mend, tag again. If only the job
   `release` failed (the packages are good), delete the draft and press *Re-run failed jobs* on the run: the packages stay
   14 days and nothing is built again.

## Trying it first

- **A trial run, no tag:** Actions > release > Run workflow, on any branch (GitHub shows the button only when `release.yml`
  is on the default branch, `main`; its `only` choice builds one system: macOS minutes cost ten times those of Linux).
  The packages are in the *Artifacts* of the run, for 14 days.
- **The dress rehearsal:** a tag with a suffix, `v0.1.0-rc1`, does everything the real tag does, draft included, with the
  text of 0.1.0. Download the files from the draft, try them, then delete the draft and the tag. Use a new suffix for
  each attempt. Make the last one on the very commit that will be the release: when its run and its draft are good,
  delete them and tag the same commit `v0.1.0`, so that the real run builds what was tried.
- **On a computer:** `python scripts\package_windows.py` (Windows), `scripts/package-linux.sh`, `scripts/package-macos.sh`;
  the package is in `dist/<system>/`. The Linux script refuses a machine with a glibc newer than 2.28 (use AlmaLinux or
  Rocky 8, or a container of one, as the workflow does). Then
  `python3 scripts/release_check.py package --run dist/linux/solidify-<version>-linux-x86_64.tar.gz`, which also checks a
  package downloaded from the draft.
- **On a clean Windows PC**, as a user: download the zip (the browser marks it as coming from the internet), compare
  `certutil -hashfile solidify-<version>-windows-x86_64.zip SHA256` with the `.sha256` file, unzip, start
  `solidify-gui.exe`: SmartScreen stops it once (`README.txt` in the zip says how to go on).

## What the pipeline checks

- The tag is the version of the workspace, and for a release (no suffix) the notes are there without a `[[...]]` placeholder
  (a tag with a suffix only warns), before any other minute is spent.
- The Windows and Linux programs hold no folder of the build machine (the build maps them away and the scripts look; the
  macOS build maps them away too, but nothing looks at the result), the Windows programs link the C runtime in
  (they import neither `vcruntime140.dll` nor `msvcp140.dll`: on a PC without the Visual C++ Redistributable they run), the
  Linux ones link only glibc and `libgcc_s` and need no glibc newer than 2.28, the macOS ones only the system's libraries.
- `THIRD-PARTY-NOTICES.txt` (the licence texts of the crates and the fonts, `scripts/make_third_party_notices.py`),
  `LICENSE`, `NOTICE` and a `README.txt` are in every package.
- `scripts/release_check.py` opens each package: the `.sha256` is the hash of the file; the files of the system are there;
  the README, the properties of the `.exe` (`ProductVersion`, `FileVersion`) and the `Info.plist` say the version; the
  window holds the commit it was built from and not `-dirty` (`build.rs`: `unknown` means no git, a commit with `-dirty`
  means changes that are not committed); and the command line of the package, started on the runner of its own system,
  answers `solidify <version>` and writes a STEP file whose header says `Solidify <version>`.
- The release job checks the hashes again before it makes the draft.

## When something changes

- **Runners and actions are pinned.** `ubuntu-24.04`, `windows-2025` and `macos-15` are the images of GitHub; an image is
  retired some months after a newer one is out, and a retired label makes the job fail at once (`macos-14` went on 2
  November 2026). The Linux package does not depend on the label: a program needs the glibc of the machine that built it,
  so it is built in an `almalinux:8` container (glibc 2.28; AlmaLinux 8 is supported until 2029; the image is not pinned to
  a digest, so it gets the updates). Each `uses:` carries a commit and the version in a comment; to move to a new version
  find the commit with `git ls-remote --tags https://github.com/actions/checkout 'v*'`.
- **The toolchain** is `rust-toolchain.toml`. The workflows run `rustup show active-toolchain || rustup toolchain install`
  (rustup no longer installs the toolchain of that file by itself).
- **A new format** needs its extension in the `Info.plist` and a line in the tests of the scripts, as before ([macOS](building.md#macos)).

## Limits, said plainly

- The programs are **not signed** (the project has no certificate): SmartScreen on Windows and Gatekeeper on macOS
  stop the first start, and each README says how to go on. Notarisation was declined.
- The macOS package has been built and run only on the runner of GitHub, never on a Mac of the developer's; its Intel half
  is built, joined to the other and checked for the minimum system version, but never started (the runner is Apple silicon).
- The Linux package asks for glibc 2.28 or newer (RHEL, Alma and Rocky 8 and 9, Debian 10 and later, Ubuntu 20.04 and later,
  Fedora): an older system builds it from the source.
- Minutes of a private repository: Windows counts double and macOS ten times. The universal macOS build compiles twice with
  LTO; its time on the runner is not measured yet.
