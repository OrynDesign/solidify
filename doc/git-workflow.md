# Git workflow

## To contribute

1. Fork the repository and clone your fork; build it and make the virtual environment of the scripts
   ([Building from source](building.md#tools-in-scripts)).
2. Make a branch **from `sw-dev`**, the development branch (not from `main`): `git switch -c my-topic sw-dev`. One topic per
   branch, a short linear history, and a name that says the topic.
3. Write the change with its test and commit it as the [commit messages](#commit-messages) below say.
4. Run the list of [Before a pull request](#before-a-pull-request). The repository holds no model: the checks on models run on a
   database of yours ([Models and checks](models.md)).
5. Push the branch to your fork and open a pull request **into `sw-dev`**. Say what changed, how you checked it and what you
   could not check ([CONTRIBUTING](../CONTRIBUTING.md) has the rest, the licence agreement included).
6. No check of the repository runs on a pull request. The maintainer reviews it and merges it into `sw-dev`; the checks run after
   a merge into `main` ([Making a release](releasing.md)), so the list of step 4 is yours to run first. If `sw-dev` moved while
   your branch waited, rebase it onto the new `sw-dev` (`git rebase sw-dev`) and push again.

## Branches

| Branch | Owner | Purpose |
|---|---|---|
| `main` | the maintainer | The stable line, what GitHub shows first. Nothing is merged into it unless the maintainer says so. |
| `sw-dev` | the maintainer | The development branch: every change flows into it, never out of it. |
| `<topic>` | the contributor | A working branch started from `sw-dev`, one per topic, in your fork or in a worktree of its own. |
| `multi-obj-dev` | the maintainer | Work kept apart: several objects in one file (the code and tests of the command line and the batch, with the study notes). It goes into `sw-dev` only when the maintainer says so. |

## Merging

- The maintainer decides whether a working branch is merged into `sw-dev`, with `git merge --no-ff <branch>`.
- After every merge the other open branches are rebased onto the new `sw-dev` (`git rebase sw-dev`) before they are merged in turn.
- In a working branch the history stays short and linear. Nothing from `sw-dev` is merged into a working branch, and
  nothing is cherry-picked.
- A merged branch is deleted, with its worktree, its build folders and its temporary files.
- `sw-dev` goes into `main` only when the maintainer says so, by a pull request merged with a merge commit: no check starts by itself on
  a pull request; the maintainer runs `ci.yml` by hand on the branch before the merge and, after it, `release.yml` on `main`, which makes
  a release when the version is new ([Making a release](releasing.md)).

## Pushes

Tags and force pushes to the shared repository are the maintainer's: a force push is done only on purpose and with
`--force-with-lease`. The name and email of the project are set in the repository only (`git config user.name`,
`git config user.email`), never globally.

## Before a pull request

```text
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy -p solidify-gui --all-targets --target <T> -- -D warnings   # T: x86_64-pc-windows-msvc, x86_64-pc-windows-gnu,
                                                                         #    aarch64-apple-darwin, x86_64-apple-darwin
cargo test --workspace
venv/bin/python scripts/make_status.py --check                           # for the documents
venv/bin/python scripts/check_suite.py --models DIR --bin target/release/solidify   # a change to the conversion, on your own database
venv/bin/python scripts/check_golden.py --models DIR --bin target/release/solidify --compare before.json   # nothing WORSE than before
```

The repository holds no model: `DIR` is a models database of yours (a folder or a private git repository, [models](models.md)),
and `before.json` is what `check_golden.py --out before.json` wrote for the program as it was before your change. No check runs on a
pull request, and the checks of the repository run only after a pull request into `main` is accepted, so this list is run before it.

The big checks are slow: on a shared machine put `nice` in front of them and run few at a time.

## Commit messages

- **Tag first**, then the subject: `tag: subject`. Tags: `core:` (`solidify-core`), `view:` (`solidify-view`), `cli:`
  (`solidify`), `gui:` (`solidify-gui`), `build:` (workspace, manifests, toolchain, scripts, release profile), `test:`
  (changes that only touch tests), `doc:` (`README.md`, `doc/`), `chore:` (repository upkeep).
- **English**, always in the **infinitive** (`fix`, `add`; never `fixed`, `added`).
- **Clear, short subject**; longer explanations go in the body. **Files in backticks**.
- **One topic per commit.** A follow-up fix goes into the commit it belongs to while that commit is not published.
- **No attribution line** (`Co-Authored-By` and the like).
- **A message says what was done, and nothing else**: no dates or times, no hashes of other commits, no names of
  branches, no notes on how the work was merged, rebased or checked.
- A **report** says what was verified, how and by whom, and what was never tried (a window on a desktop, a Mac, a file
  from a real program, Fusion).
- If something is not clear, ask the maintainer: do not invent.

## Documentation

- Write only important results, the state of the program and what is worth remembering; do not explain the steps taken.
- One `doc:` commit per working branch.
- No commit hash in the pages (unless it is an official release: there is none yet).
- The status lives in `doc/status.json`: a change of level is an edit of that file followed by
  `venv/bin/python scripts/make_status.py`, and the data, the README block, `doc/status.md` and the pictures go in the same commit.
