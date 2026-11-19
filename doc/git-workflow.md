# Git workflow

## Branches

| Branch | Purpose |
|---|---|
| `sw-dev` | Software development: everything under `crates/` and the build files |
| `doc-dv` | Documentation: `README.md` and the `doc/` folder |
| `main` | Stable line: what the maintainer has approved. It is what GitHub shows first |
| worker branches | Temporary branches for a job done in parallel (for example `gui-dev` for the window and `logo-dev` for the logo): one branch per worker, kept apart from `sw-dev` until the maintainer decides to merge it. A branch that has been merged and rebased is deleted, locally and on GitHub |
| `multi-obj-dev` | The reference branch of the work on several objects in one file (two study notes and no code, see below); it goes into `sw-dev` only when the maintainer says so |
| `macos-cold-start-dev` | An unrun patch for starting the macOS program from Finder (never merged, never built for macOS) |
| `tmp` | The context file of the coding assistant (`CLAUDE.md`), kept on a branch of its own so that it travels between machines: `sw-dev` plus commits that touch only that file. It is never merged |
| `rev` | A channel for messages between the maintainer and the assistant at the end of a working session: the assistant's document of what to test and what to decide, and the maintainer's reviews after his tests. It holds no project code and is **never merged** into `sw-dev` or `main` |

`sw-dev` is the **reference branch**: everything flows into it, never out of it.

- **A worker branch goes into `sw-dev`**: `git switch sw-dev && git merge --no-ff <branch>`.
  Nothing from `sw-dev` is ever merged into a worker branch. A worker that needs
  what `sw-dev` gained since it branched **rebases its own branch onto `sw-dev`**
  (its commits are local) and keeps its history short and linear: a few commits,
  one `doc:` commit, no merge commits.
- **`sw-dev` goes into `main`** when the maintainer says so, with
  `git merge --no-ff sw-dev` on `main`, so that every release leaves a visible
  merge commit. Once `main` is pushed, every other branch is rebased onto it
  (`git rebase main`), which moves the branches that are already merged up to the
  tip of `main`.

### Adding a feature

1. Develop and commit the feature on `sw-dev`.
2. Rebase the documentation branch on it: `git switch doc-dv && git rebase sw-dev`
   (this moves `doc-dv` up to the new tip of `sw-dev`).
3. On `doc-dv`, update the documentation to explain the change (README support
   table and roadmap, `doc/changelog.md`, other pages if needed) and commit it:
   **one commit, two at most**.
4. Merge `doc-dv` into `sw-dev` **always with `--no-ff`**:
   `git switch sw-dev && git merge --no-ff doc-dv`. Every feature thus ends with
   a visible merge commit on `sw-dev`. The merge commit follows the usual rules
   (tag `doc:`, infinitive) and its body summarises what the documentation
   explains.

Nothing is pushed automatically: pushes are approved or run by the maintainer.
When everything is a continuation of what is on GitHub the push is a plain
fast-forward. A force push happens only when the maintainer asks for it
explicitly, for the branches named in the request, and with `--force-with-lease`
naming the remote tip that is expected to be replaced.

### Several workers at once

When several workers (people or assistants) work in parallel the rules above hold for each of them,
and these are added:

- **One branch and one worktree each.** A worker has a branch of its own, created from `sw-dev`, in its
  own worktree (`.claude/worktrees/<branch>`, excluded from Git), and changes nothing in the main
  checkout or in another worker's worktree. Only the lead touches `sw-dev`.
- **Before a branch is merged** it is rebased onto the latest `sw-dev` (its commits are local) and
  verified there: `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo clippy -p
  solidify-gui --all-targets --target <T> -- -D warnings` for the two Windows and the two macOS targets (`x86_64-pc-windows-msvc`,
  `x86_64-pc-windows-gnu`, `aarch64-apple-darwin`, `x86_64-apple-darwin`), `cargo test --workspace`; for documentation, `python
  scripts/make_status.py --check` and a check of the links of the pages.
- **The merge** is always `git merge --no-ff <branch>` on `sw-dev`, by the lead, after the maintainer
  has approved, with a message that says what the branch brings and what was verified (and what not).
  Nothing from `sw-dev` is ever merged into a branch, and nothing is cherry-picked.
- **After the merge** the branch is rebased onto `sw-dev` again (it moves forward over the merge commit,
  and the worker's later commits stay on top) and work goes on from there. A worker does not rebase
  before the lead says the branch has been merged.
- **No push, no force, no tags** by a worker: the lead says what is ready and the maintainer publishes.
  Nothing is built into `dist/` until the maintainer decides.
- **The status is refreshed with the work.** A change that moves a level (a format that reaches a new
  stage of checking, a system that has been run) is an edit of `doc/status.json`, followed by `python
  scripts/make_status.py` and `python scripts/make_status.py --check`; the JSON, the README block,
  `doc/status.md` and the pictures go in one commit. The percentages are computed from the levels, never
  typed in the README.
- **A design note first** for a feature that touches several modules or both interfaces (the inspection and the
  batch conversion did): a `doc:` commit with `doc/<feature>-design.md` before the code, brought up to date with what
  was built and with a hand test and a list of what was not verified (`doc/design/inspect-design.md`,
  `doc/design/batch-design.md`). The README links to the notes; they are the worker's, and the lead's pages link to them
  instead of rewriting them.
- **Say what was not run.** A commit message or a report says what was verified, how and by whom, and
  what was never run (a window on a desktop, a Mac, a file from a real program, Fusion).

### The branch `rev`

At the end of a working session the assistant writes, on the branch `rev`, what the maintainer has to test and what he has to
decide, and after his tests the maintainer leaves his review there. It is a place to read and write messages, not a place for work:
nothing of it is merged into `sw-dev` or `main`, no code goes into it, and what a message decides is carried out on the branches
above, with the rules above.

### The reference branch for several objects

The work on several objects in one file has a reference branch of its own, `multi-obj-dev`, that holds only two study notes so far
(`doc/multi-object-input-study.md` and `doc/multi-object-output-study.md`) and no code. The branches of that work are merged into
`multi-obj-dev`, with the same rules as above, and `multi-obj-dev` goes into `sw-dev` only when the maintainer says so; until then
nothing of the feature is built and no other page of the documentation describes it.

### Working from more than one machine

Once the branches are on GitHub they are shared between machines:

- Start every session with `git fetch` and `git pull` on the branch you work on.
- Do not amend, rebase or force-push commits that are already on GitHub unless
  the maintainer asks for it (the history was compacted once this way). Rebase
  `doc-dv` only while its commits are still local; after a merge it is simply
  moved up to the tip of `sw-dev`.
- Set the name and email of this project in the repository only
  (`git config user.name ...`, `git config user.email ...`), never globally, so
  another identity is not used by mistake.

## Commit messages

- **Tag first**, then the subject: `tag: subject`.
- **English**, always in the **infinitive** (`fix`, `update`, `add`; never
  `fixed`, `updated`).
- **Clear and short subject.** Longer explanations go in the **body**.
- **Files in backticks**: ``fix off-by-one in `stl.rs` ``.
- **One topic per commit, and compact.** A feature is a few commits, not one per
  edit or per file. Changes about different features are split, even if they
  were made together.
- **Fold follow-ups in.** A fix or a correction to a commit that is not on
  GitHub yet goes into that commit (amend or squash), not into a new one.
- **Documentation: one commit per feature, two at most**, plus the merge commit.
- **Assistant context files** (instructions that only serve the coding
  assistant) stay local: they are not committed unless the maintainer asks.

### Tags

| Tag | Used for |
|---|---|
| `core:` | the `solidify-core` library |
| `view:` | the `solidify-view` crate (camera and viewing logic) |
| `cli:` | the `solidify` command-line tool |
| `gui:` | the `solidify-gui` window |
| `build:` | workspace, manifests, toolchain, setup scripts, release profile |
| `test:` | changes that only touch tests |
| `doc:` | README, `doc/`, logo |
| `chore:` | repository upkeep such as `.gitignore` and `.gitattributes` |

Tests that belong to a feature are committed together with that feature.
