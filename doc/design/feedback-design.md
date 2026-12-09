# Reporting a problem and sending feedback: design

The **Help** menu has *Report a problem...* and *Send a request or feedback...* (and *About Solidify...*). Each opens a card
that writes a report (a description, the input and output file types, the operating system, optionally technical
details), can save a zip with the model and the result, and opens the project's GitHub *new issue* page with the text in
the address. The reports come in as GitHub Issues, read by `scripts/collect_feedback.py`.

**The program does no networking**: no HTTP client, no telemetry, no identifier, nothing sent on its own. **But the text is
in the address, so GitHub receives it as soon as the page opens, even if the person never presses *Submit*.** The card says
so; *Copy report* is the way to keep it private until the person decides.

## Decisions, and why

- **Open the browser with `ctx.open_url`** (`webbrowser` and `arboard` are already linked through `egui-winit`): no new
  dependency. A failure to open is invisible to the program, so the card always shows the plain address and a Copy button.
- **The address budget is 4,500 bytes** (`URL_BUDGET`, pinned by a test). Measured against GitHub signed out or with an expired
  session: the text survives the login only up to 5,710 bytes, from 5,749 to 6,900 it is lost after signing in, from 6,990
  GitHub answers HTTP 500 and from 8,200 a 414; Chinese or Japanese text (3 bytes per letter in an address, about twice again
  on the login page) fails near 4,800. Signed in was not measured. Longer reports are cut (technical details go first, then the
  text), the card says so, and the whole report is copied to the clipboard at that moment.
- **Encoding**: RFC 3986, never `+` for a space. **No `labels=`** (GitHub answers a person without the right with a 404 page and
  the report is lost) and no `template=`. The repository's `config.yml` has `blank_issues_enabled: true`, because the window's
  address is a blank issue with a text.
- **Attachments are a zip** (`solidify-report-YYYYMMDD-HHMMSS.zip`, UTC, with `report.md`, and `model.<ext>` and `result.step`
  only if ticked): GitHub lists `.zip` as an attachment and not `.stl`, `.step`, `.3mf`, `.obj`, `.ply` (read on its
  documentation, not tried with a real attachment); the limit is 25 MB for a file that is not an image, and the card warns above
  it. The zip is never written over the model or the result, a file over 128 MB is not offered, and nothing is attached unless
  ticked (the ticks are reset every time the card opens).
- **Nothing is stored**: no key in `settings.txt`, no file but the zip the person saves. The text stays in memory until the
  program ends (a *Clear text* link empties it); the program never reads the clipboard.
- **The report is English** whatever the language of the window; the person's own text goes in as typed (control characters
  removed, at most 6,000 characters, cut at a character boundary).
- **The report is built from one pure function** of plain data, so a golden file pins every byte
  (`scripts/fixtures/feedback/problem.md` and `request.md`, read by the tests of the window and of the collector).

## The report

A collapsed `<details>` block comes first (an address that is too long is cut at the end), with a fenced block
`solidify-report`, `report-format: 2` (1 had also `surfaces`), one `key: value` per line: `kind` (`problem`, `request`, `feedback`), `input`
(`stl|3mf|obj|ply|other`), `output` (`step|none|other`), `system`, `os` (`std::env::consts::OS`), `solidify` (version and
commit), and, with the technical details, `language`, `unit`, `triangles`, `faces`, `loose_faces`; then
`model_attached` and `result_attached`. A key is added at the end without a new version; removing one or changing its meaning
raises `report-format` (the same rule as the face report). The human sections follow: the story, the details, the technical
details (the first to be cut), the attachments. The title is `[Problem] `, `[Request] ` or `[Feedback] ` and the first line of the
text, at most 100 characters.

`collect_feedback.py` reads, in this order, the fenced block, the lines `- Input file type: ...` of *Details*, the title
prefix, the labels, else lists the issue as "not parsed"; values are normalised (`.stl`, `Binary STL`, `STL` are `stl`; unknown
is `other`), so a person who deletes half of the report is still read.

## Privacy: what to remember

1. **The preview is the text that is used**: the address, the clipboard text and `report.md` come from the same state.
2. **No file path, user name, home folder, machine name or file name is written.** The report is made of counts, kinds and
   enums, not of the text of an error that holds a path. `InvalidFile` and `UnsupportedFeature` carry what a *reader* says, and a
   reader quotes the word of the file it cannot read (`invalid number `SECRETNAME``, a part of a 3MF, the name of a PLY element):
   `redact_quoted` turns what is between backticks or apostrophes into `...`. As a last gate, `scrub` replaces whatever looks like a
   path by `<path>` in every string that comes from the program, the operating system line included. It covers Windows drives
   (either slash, drive-relative), rooted and relative paths, `%VAR%`, `$HOME`, UNC and `\\?\`, Linux and macOS roots, `~`,
   `file:`; a path starts after any character that is not a letter, a digit, `/`, `.` or `:`, runs to the end of the line, a quote,
   `<>|*?` or a colon followed by a space, and a path with spaces is removed whole. It is idempotent (one pass is stable) and
   leaves `and/or`, `1/2`, `3D/Objects/part.model`, `https://...` alone. Not recognised, because nothing sets them apart from a
   word: `SECRET/models/a.stl`, `/SECRET`, `C:file.stl`, and `b:/x` is taken for a path.
3. **The person's own text is not changed**, but a hint appears when `scrub` would change it or it holds an e-mail address.
4. **A model attached is copied byte for byte**: whatever its program wrote in it (the name in an ASCII STL, the binary header, the
   metadata of a 3MF) stays. The STEP result has the output file name, the part name and the time in its header. An issue on
   GitHub is public once submitted, and the card says so.
5. **Opening the issue page** puts the text in the browser's history and sync, in the command line of the browser while it starts
   on Windows and in `ps` on Linux.
6. **Nothing else is read**: not the clipboard, not the host or user name. On Windows only four registry values are asked, one at
   a time (`ProductName`, `CurrentBuildNumber`, `DisplayVersion`, `UBR`), never the key `CurrentVersion` (it holds
   `RegisteredOwner`).

## System information (standard library only)

One worker thread, started the first time the card opens, 2 seconds at most per command (the child is killed; its output is read
while it runs, up to 256 KiB, so a long output or a grandchild cannot stall it), any failure gives `unknown`. **Every program is
started by its full path** (`%SystemRoot%\System32\reg.exe` and `cmd.exe`, `/usr/bin/sw_vers`, `/usr/sbin/sysctl`): by its bare
name Windows looks in the folder of the program first. Everything read goes through `scrub`.

- **Linux**: `/etc/os-release` (`PRETTY_NAME`, else `NAME` and `VERSION`), `/proc/sys/kernel/osrelease` (`microsoft` means WSL),
  `XDG_SESSION_TYPE`, `XDG_CURRENT_DESKTOP`, and what the program chose (`backend::choose`, `retry::gl_level`). No process is
  started; never `/proc/version` (it names the build host) or `uname -a`.
- **Windows**: four `reg query ... /v <Name>`, else `cmd.exe /d /c ver`, with `CREATE_NO_WINDOW` (a console program started by the
  GUI build flashes a window). **The build number decides**: `ProductName` still says Windows 10 on Windows 11; 22000 or more is
  Windows 11. Architecture from `PROCESSOR_ARCHITEW6432`, else `PROCESSOR_ARCHITECTURE`.
- **macOS**: `sw_vers -productVersion` and `-buildVersion` (with `SYSTEM_VERSION_COMPAT=0`: a process built for an old SDK is told
  `10.16`), `sysctl -n sysctl.proc_translated` for Rosetta (the key is missing on Intel Macs: exit status 1 means "not
  translated"). No marketing names.
- The OpenGL vendor, renderer and version are read once (`viewer::gl_info`, one `unsafe` call) from the first frame that has a
  context, not from `Viewer::show` (the report of a model that will not open needs it too).

## The ZIP writer (`solidify_core::zipwrite`)

`ZipEntry { name, data }`, `ZipTime` (`from_unix`, `now`), `write_zip(&[ZipEntry], ZipTime) -> io::Result<Vec<u8>>`,
`write_zip_file(path, entries, time, overwrite) -> Result<u64>` (a temporary name, then a rename; never over a file unless asked).
Deflate (`miniz_oxide`) only when it makes an entry smaller, stored otherwise; UTF-8 name flag; no ZIP64 (at most 65,534
entries, nothing at or over 4 GiB), no data descriptors, no encryption. Names with `..`, `.`, an empty part, a leading `/`, `\`,
NUL or a drive letter are refused, and so are two names that differ only by the case of an ASCII letter (Windows and macOS keep
one). Checked against the project's reader and, by hand, against Python `zipfile`, `unzip -t`, `zipinfo` and `jar`.

## The receiving side

- `.github/ISSUE_TEMPLATE/bug_report.md`, `feature_request.md`, `config.yml`: the templates carry the same block and headings as
  the window's report.
- `scripts/collect_feedback.py` (standard library only, Python 3.6 or later; **no token is ever stored, asked for or read from the
  environment**) reads the REST API (60 requests an hour without a token), JSON saved with `gh api` (one array, several, or
  `--slurp`; UTF-8 with or without BOM, or the UTF-16 of Windows PowerShell 5.1), or `--reports DIR` (zips or `.md` files that came
  by e-mail). A private repository must be read with `gh api --paginate .../issues > issues.json` and `--issues`. Output: a CSV
  (UTF-8 with BOM) and a Markdown digest (counts by kind, format and system; open items; "to triage"; "not parsed"). **Cells
  starting with `=`, `+`, `-`, `@` are quoted** (a title is written by anybody) and **a file is never overwritten without `--force`**,
  never an input, never twice. Tested by `scripts/test_collect_feedback.py` on fixtures; nothing in it touches the network.
- **Labels** are created by hand once (`feedback`, `needs-model`, `needs-info`, `confirmed`, `fixed-in-dev`, `os: <system>`,
  `format: <format>`); a label cannot be applied by the address, so every issue from the window starts with none, which is why
  the digest lists it for triage. Triage is by hand, once a week, from the digest; there is no GitHub Action (the maintainer
  declined).

## Limits and what is not tried

- **Not tried**: GitHub's behaviour with the prefilled address when signed in (with and without templates and
  `blank_issues_enabled`), long addresses in the browsers on Windows and macOS, a real attachment (`.zip` accepted, 25 MB), the
  collector against a private repository, and the lookups of the system line on Windows and macOS (the registry calls,
  `cmd /c ver`, `sw_vers`, `sysctl`, Rosetta, Windows on ARM; `build.rs` there). The card works on Windows (2026-11-14, and the
  redirection to the issue page, a 404 for everybody but the maintainer while the repository is private) and the Help menu was
  run on Ubuntu 24.04 (2026-11-22). Not tried on macOS; Japanese IME input and Esc during a composition never tried.
- The 61 texts of the card are machine-made, never read by native speakers.
- The embedded fonts hold a few hundred Chinese and Japanese characters: typed text outside them is drawn as boxes (the report, the
  address and the zip are right), and a hint says so when a character has no glyph (`Fonts::has_glyph`).
- The dialog of *Choose a file...* has only the filters of the four formats (a wildcard filter is not portable in `rfd`).
- A tarball unpacked at the root of another repository reports that repository's commit in the version line.
- The window is laid out in memory in the 17 languages at three sizes (700 x 480, 860 x 560, 1100 x 720); the card's body scrolls
  with a solid scroll bar and the text box scrolls inside after 190 points.

## Out of scope (proposals, with their cost)

- The face report of the recognition in the bundle (only as an opt-in tick: it holds control points, areas and bounds, which are
  part of the geometry): hours. Blanking what the model file carries before attaching it: a day.
- A local deny-list (user name, home folder, host name, only to warn or redact): hours.
- Opening the page with only the title and the block and copying the text for the person to paste (GitHub would receive nothing but
  the block until *Submit*): hours; a choice for the maintainer.
- A system font as a last resort for what the embedded fonts lack (Chinese and Japanese beyond a few hundred characters, Arabic,
  Thai, Hindi): days. `PRIVATE_EMAIL` (an address for models that must not be public) is `None`: the maintainer decides.
- A real upload by the program: a server, a retention rule, the law on personal data, an HTTP client with TLS, a consent text.
  Weeks, and it breaks "no networking". `solidify report` on the command line: one or two days. A screenshot of the window in the
  bundle (opt-in): a day. A "Project page" entry in Help: small.
- Not proposed: crash reports, telemetry, GitHub Discussions (they need the GraphQL API and a token), a workflow that labels an
  issue from its block (needs GitHub Actions).
