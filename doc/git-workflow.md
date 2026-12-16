# Git workflow

## Branches

| Branch | Owner | Purpose |
|---|---|---|
| `main` | the maintainer | The stable line, what GitHub shows first. Nothing is merged into it unless the maintainer says so. |
| `sw-dev` | the coordinator | The reference branch of development: everything flows into it, never out of it. |
| `<name>-dev` | one agent | A working branch, one per agent, started from `sw-dev` and checked out in a worktree of its own. |
| `multi-obj-dev` | the maintainer | Work kept apart: the study notes on several objects in one file (no code). It goes into `sw-dev` only when the maintainer says so. |

## Merging

- When an agent finishes, the coordinator evaluates the work and decides whether to merge it into `sw-dev`, with
  `git merge --no-ff <name>-dev`.
- After every merge, all the other working branches are rebased onto the new `sw-dev` (`git rebase sw-dev`) before they
  are merged in turn.
- In a working branch the history stays short and linear. Nothing from `sw-dev` is merged into a working branch, and
  nothing is cherry-picked.
- When the work is done the coordinator frees everything the agent occupied: processes, worktree, build folders,
  temporary files and branches.
- `sw-dev` goes into `main` only when the maintainer says so, by a pull request merged with a merge commit: no check runs on
  the pull request; the checks run after the merge, on `main` (`release.yml` calls `ci.yml`), and the merge makes a release when
  it raises the version ([Making a release](releasing.md)).

## Pushes

Agents never push, tag or force-push. A force push is done only when the maintainer asks for that operation, with
`--force-with-lease`. The name and email of the project are set in the repository only (`git config user.name`,
`git config user.email`), never globally.

## Before a merge

```text
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy -p solidify-gui --all-targets --target <T> -- -D warnings   # T: x86_64-pc-windows-msvc, x86_64-pc-windows-gnu,
                                                                         #    aarch64-apple-darwin, x86_64-apple-darwin
cargo test --workspace
python scripts/make_status.py --check                                    # for the documents
python scripts/check_suite.py --models DIR --bin target/release/solidify # a change to the conversion, on your own database
python scripts/check_golden.py --models DIR --bin target/release/solidify --compare before.json   # nothing WORSE than before
```

The repository holds no model: `DIR` is a models database of yours (a folder or a private git repository, [models](models.md)).
No check runs on a pull request, and the checks of the repository run only after a pull request into `main` is accepted, so
this list is run before it.

The server is shared: heavy jobs run at low priority, with few jobs, and not when the load is high.

## Commit messages

- **Tag first**, then the subject: `tag: subject`. Tags: `core:` (`solidify-core`), `view:` (`solidify-view`), `cli:`
  (`solidify`), `gui:` (`solidify-gui`), `build:` (workspace, manifests, toolchain, scripts, release profile), `test:`
  (changes that only touch tests), `doc:` (`README.md`, `doc/`), `chore:` (repository upkeep).
- **English**, always in the **infinitive** (`fix`, `add`; never `fixed`, `added`).
- **Clear, short subject**; longer explanations go in the body. **Files in backticks**.
- **One topic per commit.** A follow-up fix goes into the commit it belongs to while that commit is not published.
- **No attribution line** (`Co-Authored-By` and the like).
- **A message says what was done, and nothing else**: no dates or times, no hashes of other commits, no names of
  branches or agents, no notes on how the work was merged, rebased or checked.
- A **report** says what was verified, how and by whom, and what was never tried (a window on a desktop, a Mac, a file
  from a real program, Fusion).
- If something is not clear, ask the maintainer: do not invent.

## Documentation

- Write only important results, the state of the program and what is worth remembering; do not explain the steps taken.
- One `doc:` commit per working branch.
- No commit hash in the pages (unless it is an official release: there is none yet).
- The status lives in `doc/status.json`: a change of level is an edit of that file followed by
  `python scripts/make_status.py`, and the data, the README block, `doc/status.md` and the pictures go in the same commit.
