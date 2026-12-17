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

**The checks and the release start only by hand, by the maintainer:** nothing starts a workflow on a pull request, on a push
or on a tag, so that anybody can open a pull request without a run being paid for. When a pull request has been reviewed
and looks fit for `main`, the maintainer runs the checks on its branch (Actions > ci > Run workflow); when they pass, the
pull request is merged, and the maintainer runs the release on `main` (Actions > release > Run workflow, branch `main`): when
the version has no tag, release or draft yet, it builds the packages and makes the draft (the box `checks` runs the checks again
on the merged commit first; it is off, since they ran on the branch). **A release is made by running it on a `main` whose version has none yet.**

| Workflow | Starts on | What it does |
|---|---|---|
| `ci.yml` | by hand (Actions > ci > Run workflow, on the branch to try), and the call of `release.yml` | the checks below |
| `release.yml` | by hand (Actions > release > Run workflow, branch `main`; it refuses another branch) | for a new version, the packages and the draft release; the checks of `ci.yml` on that commit only if the box `checks` is ticked |
| `macos-check.yml` | by hand (Actions > macos-check > Run workflow) | tries the macOS package and also starts the app, on a runner of GitHub |

- **`.github/workflows/ci.yml`** runs every job every time it is started or called. `lint`: format, licence headers, that no model file is in the repository (`release_check.py no-models`) and the
  tests of the scripts. `test`: clippy (warnings are errors) and the tests, on Linux,
  Windows and macOS; the window's tests need no display. `crossos` and `crossos-compare`: each system builds the command line and
  `scripts/crossos_check.py` converts six small models that it writes itself (the same bytes on every system), then the files of Windows and macOS are compared with those of Linux.
  `package-linux`, `package-windows` and `package-macos`: the packages of the release, built and checked as the release does (kept as
  artifacts for a day). On a private repository the minutes of macOS cost ten times those of Linux; on a public one the
  runners of GitHub cost nothing.
- **`.github/workflows/release.yml`**, run by hand on `main`: `check` refuses any other branch, takes `v<version>` of `Cargo.toml` as the tag; if that
  tag, a release or a draft release exists, there is *nothing to release*, otherwise it checks the notes. `ci` is the whole
  of `ci.yml` on that commit and runs only if the box `checks` is ticked, after `check` (then a release is made only from green checks); the jobs that follow
  run only for a version to release: `windows`, `linux` and `macos` build, check and keep the three packages for 14 days; and `release`, the last job and the
  only one that writes to the repository, checks the hashes and makes the release as a **draft** with the packages and
  the text of `doc/releases/<version>.md` (a version with a suffix such as `0.2.0-rc1` makes a pre-release). The draft
  has no tag. Nothing is published until you press *Publish release*, which makes the tag `v<version>` at the commit
  that was built. (`check` holds the right to write only to see a draft: GitHub shows drafts to a token that can write.)

## Making a release

1. Raise `version` in `Cargo.toml` (`[workspace.package]`) and commit it with `Cargo.lock` (`cargo check`). The window says
   the version in Help > About, `solidify --version` and the header of every STEP file say it, and so do the properties
   of the `.exe` and the `Info.plist`.
2. Write the text of the release in `doc/releases/<version>.md` (the draft takes its description from it) and the entry in
   [the changelog](changelog.md). A release is refused in the run (`check`) while the file is missing or
   has a placeholder in double square brackets left; a version with a suffix only warns (a draft without the file gets the text that
   GitHub writes from the commits).
3. Run the checks of the repository on your own computer first (below), then on GitHub: Actions > ci > Run workflow, on
   the branch of the change (`sw-dev`). Nothing starts by itself on a pull request, so this is the run that says whether the
   change may go into `main`. Open a pull request into `main` and merge it only when that run is green.
4. Merge it with a **merge commit**, not with *Squash and merge* nor *Rebase and merge*: the commits of `sw-dev` reach
   `main` as they are. The merge starts nothing.
5. Run the release: Actions > release > Run workflow, branch `main`. It builds the packages (tick `checks` to run the checks
   again on the merged commit first; they already passed on the branch). Wait for it (Actions > release). Then open the draft (Releases), check the three packages and the text, try
   at least the Windows zip on a Windows PC as a user would (below), and press *Publish release*. The repository is
   private until then: a release of a private repository can be downloaded only by people who can open the repository.
6. A published version is never replaced: a mistake in it means a new version.

When a run fails or the draft is not wanted:

- **A job failed before the draft** (a build, a check, `ci`): Actions > the run > *Re-run failed jobs*; the jobs that
  passed are not run again and their packages stay 14 days. If the cause is in the code, mend it with another pull request
  (run `ci` on its branch before the merge), then run the release again on `main`: while the version has no tag, release or
  draft, that makes the release.
- **Only `release` failed:** if it left a draft, delete it (Releases), then *Re-run failed jobs*. The draft is made by that
  job alone, from the packages of the run.
- **A run of the release after the draft was made**, whatever has changed, ends with *nothing to release* and leaves the draft as
  it is. To have the draft from a newer commit: delete the draft, then run the release again on `main`.

## Pre-releases and rehearsals

- **A release candidate** is a version with a suffix in `Cargo.toml` (`0.2.0-rc1`): its draft is a pre-release and missing
  notes are only a warning. It is made like any release, by a merge into `main`; the final version needs another merge
  that takes the suffix off, with its own notes. The packaging scripts have not been run with a suffixed version.
- **The dress rehearsal on a throwaway tag is gone** with the tag trigger. A rehearsal of the whole run now needs a merge
  into `main`; its draft can be deleted, and the tag exists only once a draft is published.

## Trying it first

- **On a computer:** `python scripts\package_windows.py` (Windows), `scripts/package-linux.sh`, `scripts/package-macos.sh`;
  the package is in `dist/<system>/`. The Linux script refuses a machine with a glibc newer than 2.28 (use AlmaLinux or
  Rocky 8, or a container of one, as the workflow does). Then
  `venv/bin/python scripts/release_check.py package --run dist/linux/solidify-<version>-linux-x86_64.tar.gz`, which also checks a
  package downloaded from the draft.
- **The notes before the pull request:** `venv/bin/python scripts/release_check.py release` says whether the version is new and
  what is wrong with its notes (it asks GitHub through `git` and `gh`, which must be logged in).
- **On a Mac you do not have:** Actions > `macos-check` > Run workflow ([macOS](building.md#macos)).
- **On a clean Windows PC**, as a user: download the zip (the browser marks it as coming from the internet), compare
  `certutil -hashfile solidify-<version>-windows-x86_64.zip SHA256` with the `.sha256` file, unzip, start
  `solidify-gui.exe`: SmartScreen stops it once (`README.txt` in the zip says how to go on).

## What the pipeline checks

- The version has no tag, release or draft yet, and for a release (no suffix) its notes are there without a placeholder
  in double square brackets (a version with a suffix only warns): in the run, before any other minute is spent.
- No file of a model is in the repository (`release_check.py no-models`).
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
- The release job checks the hashes again, and that there is still nothing for the version, before it makes the draft.

## Settings on GitHub that the workflows cannot set

These are set in the repository (Settings), not by a file:

- **Branches (or Rules), `main`:** require a pull request before merging. No status check can be required: the checks do not
  start on a pull request, the maintainer starts them by hand and looks at the result before the merge.
- **General, Pull Requests:** allow merge commits only (untick squash and rebase merging).
- **Actions, General:** allow actions and reusable workflows (the workflows use only the actions of GitHub itself), in the
  repository and in the organisation that owns it: with Actions off, a run started by hand does not start.

GitHub's page on its plans lists protected branches and required reviews among the tools of the paid plans for private
repositories; a public repository has them on the Free plan. On a private repository on the Free plan the workflows run
all the same but nothing stops a merge: run `ci` on the branch, merge by hand when it is green, with a merge commit. A run of the
release that fails leaves `main` as it is and says which check failed: mend it with another pull request.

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
- macOS is built and tried by `ci.yml` on the branch, before the merge, as the other systems are; a failure in the run of the
  release leaves `main` without a release (mend it with a pull request, or *Re-run failed jobs* when the cause was the
  runner). Run `macos-check` by hand before a release that touches what the Mac needs: `ci.yml` builds the package and checks
  it but does not start the app.
- The Linux package asks for glibc 2.28 or newer (RHEL, Alma and Rocky 8 and 9, Debian 10 and later, Ubuntu 20.04 and later,
  Fedora): an older system builds it from the source.
- `release.yml` has never made a draft: the packages and the checks ran in an earlier form, started by a branch, and
  the draft was never made. The first release is the first time it does.
- Minutes of a private repository: Windows counts double and macOS ten times. A run of `ci.yml` without the macOS jobs
  billed about 73 minutes (measured on one run of its jobs); the macOS jobs are not measured yet. A release run bills the
  three packages (the universal macOS build compiles twice with LTO) and, if the box `checks` is ticked, the checks again.
  On a public repository none of it is billed.
