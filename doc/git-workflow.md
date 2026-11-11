# Git workflow

## Branches

| Branch | Purpose |
|---|---|
| `sw-dev` | Software development: everything under `crates/` and the build files |
| `doc-dv` | Documentation: `README.md` and the `doc/` folder |
| `main` | Stable line. How and when `sw-dev` reaches it is not decided yet |

### Adding a feature

1. Develop and commit the feature on `sw-dev`.
2. Rebase the documentation branch on it: `git switch doc-dv && git rebase sw-dev`
   (this moves `doc-dv` up to the new tip of `sw-dev`).
3. On `doc-dv`, update the documentation to explain the change (README support
   table and roadmap, `doc/changelog.md`, other pages if needed) and commit it.
4. Merge `doc-dv` into `sw-dev` **always with `--no-ff`**:
   `git switch sw-dev && git merge --no-ff doc-dv`. Every feature thus ends with
   a visible merge commit on `sw-dev`. The merge commit follows the usual rules
   (tag `doc:`, infinitive) and its body summarises what the documentation
   explains.

Nothing is pushed automatically: pushes are approved or run by the maintainer.

### Working from more than one machine

Once the branches are on GitHub they are shared between machines:

- Start every session with `git fetch` and `git pull` on the branch you work on.
- Never amend, rebase or force-push commits that are already on GitHub. Rebase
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
- **One topic per commit.** Changes about the same feature are grouped, changes
  about different features are split, even if they were made together.
- **Repeated work on a file is committed chronologically**: implementing A today
  and B tomorrow in the same file gives two commits, A then B.

### Tags

| Tag | Used for |
|---|---|
| `core:` | the `openstl-core` library |
| `view:` | the `openstl-view` crate (camera and viewing logic) |
| `cli:` | the `openstl` command-line tool |
| `gui:` | the `openstl-gui` window |
| `build:` | workspace, manifests, toolchain, setup scripts, release profile |
| `test:` | changes that only touch tests |
| `doc:` | README, `doc/`, logo |
| `chore:` | repository upkeep such as `.gitignore` and `.gitattributes` |

Tests that belong to a feature are committed together with that feature.
