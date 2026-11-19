# Reporting a problem and sending feedback: design

Design note (2026-11-13, branch `help-dev`), written before the code, brought up to date with what was
built (sections 8 to 11) and corrected after the cross-review of the branch by two reviewers (privacy and the
pure logic; the card, the integration and the receiving side), whose findings and fixes are in section 13.
The maintainer asked for three things
in the **Help** menu: a way to report a bug or a problem with a model (a description, the input file type,
the output file type and the operating system), a way to add the model that had the problem and, if wanted,
the output, and a method to collect the requests and the feedback that come in ("requests and feedback" also
means a feature request or a general comment). It is all built on this branch; "Hand test" and "Not verified" say
what the maintainer still has to try and what nobody has run.

**The program does no networking.** No HTTP client, no new dependency, no telemetry, no identifier, nothing
sent on its own. It prepares a report (and, if asked, a zip), opens the browser on the project's GitHub
*new issue* page with the text in the address, and the person presses *Submit* there. **But the text is in the
address, so GitHub receives it as soon as the page opens, even if the person never presses *Submit*** (section
4.1, point 6): the card says so, and *Copy report* is the way to keep it private until the person decides. The
way the reports come in is GitHub Issues, read by a script.

## 1. What existed before the work (read in the sources, nothing was run)

- The **Help** menu is a title with no entries (`topbar.rs`, `Menu { entries: Vec::new() }`; `menu.rs` draws an
  `Entry::Action` as a plain line). The "?" popover of the inspector is something else.
- **No text field exists anywhere in the window** (no `TextEdit` in the crate): the description box is the first.
- **Opening a URL and the clipboard work without any change.** `eframe` 0.35 depends, on every target that is
  not the web, on `egui-winit` with the features `clipboard` and `links` (its own `Cargo.toml`), and
  `webbrowser` 1.2.7 and `arboard` are in `Cargo.lock` already. So `ctx.open_url(egui::OpenUrl::new_tab(url))`
  and `ctx.copy_text(text)` both work. How: on Windows `webbrowser` asks the registry for the command line of
  the default browser (`AssocQueryStringW`) and runs it with the address as an argument (no `ShellExecute`,
  no `cmd /c`, so `&` and `%` are not special); on macOS it uses `NSWorkspace`; on Linux `$BROWSER`, `xdg-open`,
  `gio open`, `kde-open`, ..., `x-www-browser`. A failure is only logged (`log::warn!`): the window cannot
  know that the browser did not open. In a test, both calls only queue an `OutputCommand` in
  `FullOutput::platform_output.commands`: nothing runs, so tests can check them.
- `solidify-core` has `miniz_oxide` with `with-alloc`, so `miniz_oxide::deflate::compress_to_vec` (a raw deflate
  stream, what ZIP method 8 wants) is there: a ZIP writer needs **no new dependency**. The reader
  (`threemf/zip.rs`) has the CRC-32 (slice-by-eight) but keeps it private, and `Archive` is `pub(super)`; its
  tests have a throw-away `build()` that writes ZIPs. `step/format.rs` has `timestamp` (public) and
  `civil_from_days` (private), both UTC.
- **Where paths can enter a report.** `Warning` is data with counts only (no paths). `Error::Io`,
  `Error::OutputExists` and `Error::OutputIsInput` carry a `PathBuf` and print it; `Error::InvalidFile`
  carries a free "detail" from a reader (a line number, the name of a part inside a 3MF). `ExportReport::output`
  is a path. The STEP file itself has, in its header, **the output file name and the part name (the model's file
  name without extension)** and the creation time (`step/writer.rs`, `FILE_NAME`, `PRODUCT`): they are
  names, never paths, but they are in the file.
- `App` keeps `load` (`Idle`, `Loading`, `Loaded`, `Failed`), `input: Option<PathBuf>` (still set after a failed
  read), `convert` (`Done(ExportReport)`, `Failed`), `blockers`, `unit`, `surfaces`, `lang`, `queue`, `dialog`.
  The result card's numbers are an `ExportReport` (faces by kind, deviation, bytes, notices).
- `frame.gl()` gives `Option<&glow::Context>` every frame (`App::draw`). `unsafe` is only used in `viewer.rs`,
  `inspect_gl.rs` and `macos.rs`; `glow`'s `get_parameter_string` is an `unsafe fn`.
- `backend::choose` (which window system the program asks for on Linux) and `retry::gl_level` (`SOLIDIFY_GL`)
  are pure functions of the environment: the report can say what the program did without asking the OS again.
- `dialogs.rs` runs native dialogs on a thread of their own on Linux; `Kind`/`Job` have no zip case yet.
  `reveal.rs` shows a file in the file manager. `Msg` has 178 texts; a new text is a variant in `msg.rs`, its
  `ALL` entry and one line in each of the 17 files.
- `.github/` does not exist and the repository is **private** (`https://github.com/OrynDesign/Solidify`): the issue
  page answers "404" to everybody but the maintainer until it is public.
- On this server (a real Linux, the only system available): `/etc/os-release` has `PRETTY_NAME="AlmaLinux 8.10
  (Cerulean Leopard)"`, `/proc/sys/kernel/osrelease` is `4.18.0-553.170.1.el8_10.x86_64`; `XDG_SESSION_TYPE`,
  `XDG_CURRENT_DESKTOP`, `DISPLAY` and `WAYLAND_DISPLAY` are empty (no desktop). The system Python is 3.6.8,
  the venv has 3.12.

## 2. The decisions taken before this note, and where it differs

| | Decision | In this note |
|---|---|---|
| D1 | No networking; open the browser on the *new issue* page with `title` and `body`, a plain Markdown issue; "Copy the report" for a text that does not fit; keep the address under about 6,000 bytes; cut at a character boundary; commands for the browser built as data | Kept, except: **the browser is opened with `ctx.open_url`** (section 1: it works, `webbrowser` is already linked, three untested command lists are not needed); the window **always shows the plain address and a Copy button**, because a failure is invisible; **the budget is 4,500 bytes, not 6,000** (`URL_BUDGET`; GitHub keeps the text through a login only up to about 5,700 bytes, measured by a reviewer, section 4.2); the promise line says in so many words that **opening the page already sends the text to GitHub** (it is in the address), which the first version did not |
| D2 | The bundle: `solidify-report-<date>-<time>.zip` with `report.md` and, only if ticked, `model.<ext>` and `result.step`; asks where to save, shows the size, warns above 25 MB, shows it in the file manager; hand-made ZIP writer in `core` | Kept. Added: each entry is deflated unless that does not make it smaller (a 3MF is a zip already), the name is UTC, a file over 128 MB is not offered, **the original file name is not written at all, not even in the bundle** (a stricter reading of D4; the STEP file has it in its header, see 4.1), `report.md` is exactly the preview text |
| D3 | GitHub Issues: Markdown templates, `config.yml`, `scripts/collect_feedback.py`, labels and triage by hand; one constant for the destination | Kept. Added: **`blank_issues_enabled: true`** (else the prefilled address may land on a chooser page), the window does not use `template=` or `labels=`, the templates come in their own commit, the script can also read a folder of bundles that came by e-mail |
| D4 | Privacy by construction: show first, nothing attached unless ticked, no paths, no names | Kept and extended (4.1): the report is built from data, never from the text of an error that holds a path or quotes a word of a file, and a last gate cleans every string (the system lines too); the ticks are reset every time the window opens; the person's own text is checked (a hint, not a block) for paths and e-mail addresses; no file on disk but the zip they save |
| D5 | One window, two entries, kinds | Kept, **simpler**: the window always has the three kinds in a selector; the entries only decide which is selected first, and the title follows the kind. Nothing is hidden by the entry |

## 3. The window

One modal card over the stage (`egui::Modal`: the dimmed area ignores clicks, **Escape** or the close button
closes it; the typed text is kept until the program ends, also after the issue page was opened (a person who is
asked to sign in opens it a second time), and the *Clear text* link empties it; the ticks are not kept). **Help** gets the two entries,
*Report a problem...* and *Send a request or feedback...*, always enabled (the card does not depend on a
conversion that is running). Look of the queue card, but a solid pop-up surface instead of glass (so that the inspector
under the dimmed area does not show through): `semibold(TEXT_TITLE)` title, `section_label` headings,
`primary_button`, the choice rows and the secondary button of `queue_view.rs` (made `pub(crate)`). The body scrolls,
with a **solid scroll bar** (it takes its own room and is there whenever something is below the fold: at 860 x 560
the body is 225 points and a floating bar that fades said nothing of the attachments below); the foot with the
buttons does not (like the inspector), and its notes take the height they need but never more than what leaves the
body 110 points (they scroll in the rest: a small window with the promise line and the note of the last action). The text box is as tall as its text up to
190 points and then scrolls inside itself (it grew with its text at first: 1,800 points for 6,000 characters of
prose). 640 points wide, at most 700 high and the height of the window less the margins; layout checked at 700 x 480,
860 x 560 and 1100 x 720, in the 17 languages (section 8).

```text
+----------------------------------------------------------------------+
| Report a problem                                         [x Close]   |
|                                                                      |
|  [ Problem with a model | Request for a feature | Other feedback ]    |
|                                                                      |
|  WHAT WENT WRONG                                       Clear text    |
|  +----------------------------------------------------------------+  |
|  | The bore on the left stays as hundreds of triangles in Fusion. |  |
|  |                                                                |  |
|  +----------------------------------------------------------------+  |
|  Any language is fine. Do not write private data: all of it is shown |
|  in the preview.                                                     |
|                                                                      |
|  Input file type [STL v]        Output file type [STEP v]            |
|  Operating system [Windows 11 Pro 23H2 (build 22631.4460), x86_64 ] |
|  Solidify version: 0.1.0 (ab12cd3)                                   |
|                                                                      |
|  ATTACH, IF YOU WANT      saved as a zip file that you add yourself  |
|  [ ] The model (STL, 12.4 MB)       [ ] The result (STEP, 1.3 MB)    |
|  A file is copied as it is: it may hold names and notes that the     |
|  program that made it wrote. An issue on GitHub is public: anyone    |
|  can download what you attach.                                       |
|  [x] Add technical details    settings, numbers, graphics driver     |
|                                                                      |
|  Solidify sends nothing by itself, but opening the issue page puts   |
|  the whole text in the address: GitHub receives it as soon as the    |
|  page opens, even if you never press Submit. To keep it private      |
|  until you decide, use Copy report. You need a GitHub account.       |
|  [                    Open the issue page                          ] |
|  [   Preview   ] [   Copy report   ] [   Save bundle...   ]          |
+----------------------------------------------------------------------+
```

**Preview** replaces the form (its button becomes *Back to the form*; the three actions stay):

```text
+----------------------------------------------------------------------+
| Preview                                                  [x Close]   |
|  This is everything that would leave your computer.                  |
|  Title: [Problem] The bore on the left stays as hundreds of triangles|
|  +----------------------------------------------------------------+  |
|  | <details><summary>Solidify report data</summary>               |  |
|  | ```solidify-report                                             |  |
|  | report-format: 1                                               |  |
|  | kind: problem                                                  |  |
|  | ...                                                            |  |
|  | ### What happened                                              |  |
|  | The bore on the left ...                                       |  |
|  | - - - cut here: the address ends, the rest goes to the clipboard|  |
|  | ### Technical details                                          |  |
|  +----------------------------------------------------------------+  |
|  Address: 4,373 of 4,500 bytes                                       |
|  The zip would hold: report.md 2.4 KB, model.stl 12.4 MB             |
|  [ Back to the form ] [ Copy report ] [ Save bundle... ] [ Open ... ]|
+----------------------------------------------------------------------+
```

The text is read-only, selectable and drawn in the proportional font (the monospace family has the same
fallbacks, but the preview should look like the text of the window). The line "Address: N of 4,500 bytes" is
always there and the cut marker only when the report is too long for the address. After an action the foot says what happened, in place of
the promise line: *Report copied: 2.4 KB* / *Saving the bundle...* / *Saved: solidify-report-20261113-143015.zip
(3.2 MB)* with *Show in folder* (reveal.rs) and a warning in the warning colour when the zip is over 25 MB /
*The issue page was sent to your browser. If GitHub asks you to sign in, press the button again afterwards. If it did
not open, copy the report and open this address yourself:* followed by the plain address (selectable) / *Add the zip file
by dragging it into the text box of the issue.*

**Copy report** copies **the title, a blank line and then the text of the preview** (the title is a box of its own on the
GitHub page, and a person who does not let the browser open needs it too; the first line is the title). When the report is
too long for the address, *Open the issue page* copies **the whole text without the title** (the page has the title and
the first part; the person selects all in its text box and pastes). The preview shows the cut marker where the address
ends, which the text on the clipboard does not have. When the limit of 6,000 characters of the box is reached, a line says
so (*You reached the limit of 6000 characters: what would not fit was left out.*). A line of letters that the fonts cannot
draw (Arabic, Hebrew, Thai, Hindi, a rare symbol: asked of the fonts one character at a time, `Fonts::has_glyph`) says that
they may show as empty boxes, with the report keeping the text as typed; for Chinese and Japanese characters the hint names them.

**The other kinds.** *Request for a feature* and *Other feedback* have the same card without the input and
output types, the technical details and the attachments; the operating system line stays (it can be emptied)
and there is no *Save bundle...* (a zip with only `report.md` helps nobody). The labels change with the kind:
"WHAT WENT WRONG", "WHAT WOULD YOU LIKE SOLIDIFY TO DO?", "YOUR FEEDBACK"; the title of the card is "Report a
problem" for a problem and "Send a request or feedback" for the other two, which are also the two Help entries
(*Report a problem...*, *Send a request or feedback...*).

**What is on screen in each state of the program** (the model fields are filled from `App`, editable):

| State | Input type | The model tick | Technical details |
|---|---|---|---|
| nothing open | *Other / not sure* (a default of STL would be taken for an answer: it polluted the digest) | off: "No model is open." and *Choose a file...* | settings, language, scale, system, graphics |
| model being read | from the extension of `App::input` | enabled when the file is there and under the limit (the file exists while it is read) | the same |
| model loaded | the model's format (`LoadedModel::format`) | enabled, with the size of the file | plus the numbers of the model and of the last result |
| read failed (`LoadState::Failed`) | from the extension, else *Other* | enabled: the file that failed (`App::input` is still set) | plus the error, cleaned (4.1.3) |
| a queue is open | from `App::input` if it is still set, else *Other / not sure* | off if there is no model: *Choose a file...* | the same as "nothing open" |

The result tick is enabled when `ConvertState::Done` saved a file that still exists and is under the limit,
else it is not offered: "No result saved yet.". **The result belongs to the open model and to no other**: after
*Choose a file...* picked another model its tick is not offered, its numbers are not in the report and its file is
not in the zip (the first version offered the open model's result with the chosen model); choosing the open model's
own file again brings it back. *Choose a file...* (an open dialog, the same `Kind::Open` machinery,
a new kind) lets a person attach a model that is not the open one (a queue, a model they closed); the input
type then follows its extension (the dialog offers the filters of the four formats, so where the system enforces a filter a
model of another type cannot be picked: a known limit, the type selector still has *Other*). The *Operating system* field fills itself when the lookup (section 6) ends and only if the person has not typed in it. The *Output file
type* selector lists `OutputFormat::ALL` (STEP), *None (before converting)* and *Other / not sure*, so a second format
needs no redesign.

**What is stored, and what is not.** Nothing goes into `settings.txt` and no other file is written: the text
of the report lives in memory until the program ends (closing the card by mistake does not lose it), the
ticks, the kind and the choice of file are reset each time the card opens, and the only file is the zip that the
person saves, where they say. The program never reads the clipboard (a paste into the box is the person's
own act) and never opens a connection. While the card is open a dropped file is ignored (a file that Finder or the Dock
hands to the program stays in the inbox and opens when the card closes) and the macOS shortcuts (`mac_shortcuts`: Cmd+O,
Cmd+M, Cmd+W) do nothing, while Cmd+A, Cmd+C and Cmd+V work in the box and Cmd+Q still quits.

**What is worked out at a frame, and what is not.** The card keeps the report, its address, the check of the person's text
for paths and of its characters against the fonts, and the sizes of the files, and makes them again only when what they
come from changes (the text, a tick, the kind, the language, the model, the result) or when the person acts (a click on
Preview, Copy, Open or Save), never at every frame and never twice in one: an idle frame of the card with 6,000 words in the
box cost 16 ms and costs 3 ms (a debug build, section 13). The disk is asked when the card opens, when the model or the result
changes and after an action, not at every frame: a stalled share or a placeholder of OneDrive could freeze the window at the
first version, which read the size of both files twice per frame on the thread of the window. A file that goes while the
card is open is noticed at the next action.

## 4. The report

English, whatever the language of the window (the keys and the headings are what the script and the
maintainer read); the person's own text goes in as it is (control characters removed but a tab and a line break, CR LF
made LF, at most 6,000 characters: a text that is cut there does not end in white space, in the middle of a letter and its
accent, of an emoji and its joiner or of a flag). Built by one pure function from a plain `ReportInput` (kind, text, types, system, version,
the technical facts, what is attached), so a golden test can pin every byte: this is the golden file,
`scripts/fixtures/feedback/problem.md`, which the tests of `report.rs` compare with `render` and the tests of
`collect_feedback.py` read (the request has `request.md`).

````text
<details><summary>Solidify report data</summary>

```solidify-report
report-format: 1
kind: problem
input: stl
output: step
system: Windows 11 Pro 23H2 (build 22631.4460), x86_64
os: windows
solidify: 0.1.0 (ab12cd3)
language: it
surfaces: aligned
unit: mm
triangles: 2092
faces: 60
loose_faces: 0
model_attached: yes
result_attached: no
```

</details>

### What happened

The bore on the left stays as triangles.
Second line.

### Details

- Input file type: STL
- Output file type: STEP
- Operating system: Windows 11 Pro 23H2 (build 22631.4460), x86_64
- Solidify: 0.1.0 (ab12cd3)

### Technical details

- Surfaces: Recognise and align shapes (aligned)
- Unit: mm (chosen)
- Model: binary STL, triangles 2092, vertices 1046, shells 1, closed yes, consistently oriented yes
- Last result: faces 60 (flat 39, cylindrical 7, conical 14), single triangles 0, solids 1, deviation up to 6.8e-5 mm (mean 1.2e-5 mm), file 22.1 KB
- Language: it
- Display scale: 1.5
- Window system: X11 requested, OpenGL level 0
- Graphics: Intel / Mesa Intel(R) UHD Graphics 620 / 4.6 (Core Profile) Mesa 23.1.4

### Attachments

The reporter chose to attach: the model (a zip file is added to this issue).
````

- **Why the block is first and collapsed.** An address that is too long is cut at the end, so whatever is first
  survives; the block is small (under 500 bytes) and `<details>` shows one line in the issue. It is a visible
  block, not an HTML comment: the person sees it in the preview and nothing is hidden. The human sections
  follow in the order a maintainer reads them: the story, the facts, the technical details (first to be cut).
- **The block, `report-format: 1`.** `key: value`, one per line, the key lower case, the value free text up to
  the end of the line. `kind` is `problem`, `request` or `feedback`; `input` `stl|3mf|obj|ply|other`; `output`
  `step|none|other`; `os` is the system the program was built for (`std::env::consts::OS`: `windows`, `macos`,
  `linux`, ...); `solidify` the version and the commit (`0.1.0 (ab12cd3)`); the keys
  `language`, `surfaces`, `unit`, `triangles`, `faces`, `loose_faces` appear only with *technical details*;
  `model_attached` and `result_attached` say what the person ticked. A request or feedback has `report-format`,
  `kind`, `system`, `os` and `solidify` only. Keys are added at the end without a new version; one removed or
  changed in meaning raises `report-format` (the rule of the face report, `inspect-design.md`).
- **A person who deletes half of it.** `collect_feedback.py` takes (1) the first fenced block whose info string
  is `solidify-report`, else (2) the lines `- Input file type: ...`, `- Output file type: ...`, `- Operating
  system: ...`, `- Solidify: ...` of *Details*, else (3) the prefix of the title (`[Problem]`, `[Request]`,
  `[Feedback]`), else (4) the labels, else the issue is listed as "not parsed" for the maintainer to read. The
  values are normalised (`.stl`, `Binary STL` and `STL` are `stl`; anything unknown is `other`), CR LF is
  accepted, a value edited by hand is kept.
- **The title** is `[Problem] ` / `[Request] ` / `[Feedback] ` and the first line of the text, at most 100
  characters, cut at a word and then at a character boundary. It is shown in the preview; the person may change
  it on GitHub.
- **Numbers and names.** All numbers use a point and no thousands separator; the surface names are the English
  ones of the Settings menu; nothing in the report depends on the language of the window. No timestamps.

### 4.1 Privacy, in the order it is enforced

1. **Nothing leaves unless it is shown, and the preview is the text that is used**: the same function builds
   the preview, the clipboard text, `report.md` and the address, from the same state. The address and the clipboard come
   from the one `Report` that the card made for the frame; **the zip is made when the save dialog answers**, and
   `bundle_dialog_done` makes the report again from the state *at that moment* (what was written in the box while the
   dialog was open is in `report.md`; the preview that the person looked at may differ from it if the text changed
   after). The zip is never made from anything but that text and the files that were ticked.
2. **Attachments are never on by default, each on its own, and reset every time the card opens.** Nothing is
   remembered between runs (no key in `settings.txt`).
3. **No file path, no user name, no home folder, no machine name, no file name in the text the program writes.**
   The report is built from *data* (counts, kinds, enums). The English text of an `Error` is used for the kinds that
   have none of those (`SeveralObjects`, `Unsuitable`, `NotImplemented`), and for the others only what is safe:
   `Io`: "a file could not be read or written: <the message of the system>" (a message of the system has no name in it);
   `OutputExists`: "the output file exists"; `OutputIsInput`: "the output would replace the model"; `UnsupportedFormat`:
   "unsupported format" (its text is the end of the file name); **`InvalidFile` and `UnsupportedFeature`** carry what a
   *reader* says, and a reader quotes the word of the file that it cannot read (`invalid number `SECRETNAME``, a part of a
   3MF package, the address of a namespace, the name of an element of a PLY header): `redact_quoted` turns what is
   between backticks (except a handful of words that the readers write themselves, `vertex`, `x`, `model`...) or between
   apostrophes into `...`, and the name of a PLY element that is not `vertex` or `face` into "an element". The first
   version let these through, because they are not paths, and the technical details are on by default. As a **last gate**
   `scrub(text)` replaces whatever still looks like a path by `<path>` in every string that comes from the program
   (errors, blockers, notices, **the operating system line** as the lookup found it and as the person left it, kernel
   and distribution strings), and a test feeds it the shapes that matter:

   | Shape | Example | Result |
   |---|---|---|
   | Windows drive, either slash, or drive-relative | `C:\Users\Jane Doe\Desktop\a.stl: Access is denied`, `D:/models/x y/part.3mf`, `C:Users\jane` | `<path>: Access is denied`, `<path>` |
   | rooted, relative, variables | `\Users\jane\a.stl`, `\Device\HarddiskVolume3\x`, `..\x`, `.\x`, `%USERPROFILE%\x`, `$HOME/x`, `${HOME}/x`, `$env:USERPROFILE\x` | `<path>` |
   | UNC and device, also as a debug print doubles the backslashes | `\\nas\share\a.stl`, `//nas/share/a.stl`, `\\?\C:\Users\x\a.stl`, `\\\\nas\\share\\x` | `<path>` |
   | Linux | `/home/jane/models/a.stl`, `/tmp/x/a.stl`, `/mnt/c/Users/x/a.stl`, `/SECRET.stl`, `./x`, `../x`, `host:/home/x` | `<path>` |
   | macOS | `/Users/Jane Doe/My Models/a.stl`, `/Volumes/Disk/a.stl`, `/private/var/x` | `<path>` |
   | tilde, `file:` | `~/a.stl`, `~jane/a.stl`, `file:///home/x/a.stl`, `file:/home/x` | `<path>` |
   | not a path | `and/or`, `W/m`, `1/2`, `3D/Objects/part.model`, `+/-0.1mm`, `~5/6`, `A:/`, `a:b`, `https://github.com/x`, `read 12 of 40 KB`, a lone `/` or `/x` | unchanged |

   A path starts at the beginning of the text or after any character that is not a letter, a digit, `/`, `.` or `:` (the first
   version knew a space, a quote, `(`, `=`, `,`, `;` and a backtick, so `failed [/home/jane/a.stl]`, `read:/home/jane/a.stl`,
   a zero-width character and others let a name through), and after a colon too (`read:/home/x`, `host:~/x`), but not
   `//host/share` after a colon (that is an address); it ends at the end of the line, at a quote, at `<>|*?` or at a colon
   followed by a space; a path with spaces is removed whole (taking a little too much is safe; leaving a first name behind
   is not). What a path is is decided from the characters around its start and up to the first separator, never from what
   comes after it, so that one pass is already stable (a first version found that cleaning twice removed more in 60 of 3
   million random texts); a lone name is a path only if it is a well-known first folder (`/tmp`) or has an extension
   (`/SECRET.stl`), so a plain `/x` or a drive with nothing after it (`A:/`) is left alone, while `b:/x` is taken for a path
   on the drive B and removed (nothing sets it apart from one). Not recognised, because nothing sets them apart from a
   word: `SECRET/models/a.stl`, `/SECRET`, `C:file.stl`; a test lists the shapes that are, in 27 sentences, and 98 strings that are not (the 92 of the review but `b:/x`, and seven more).
4. **The person's own text is not changed**, but if `scrub` would change it, or it holds an `@` between
   two words, a line says "Your text seems to hold a file path or an e-mail address. Check it before you send
   it." (a hint, never a block; it is worked out when the text changes, not at every frame).
5. **Files.** *The model* is copied byte for byte: whatever its program wrote in it (the name in an ASCII
   STL, the header of a binary STL, the metadata of a 3MF: title, designer, application) stays, and the tick
   says so. *The result* has the output file name, the part name and the time in its header. The window says
   that an issue is public and, when `PRIVATE_EMAIL` is set, offers that way.
6. **Opening the issue page sends the text to GitHub**, because the text is in the address that the browser
   requests, **even if the person never presses *Submit***: GitHub receives it as soon as the page opens, the browser
   keeps the address in its history (and in its sync, if it has one), on Windows the address is in the command line
   of the browser while it starts, **and on Linux it is visible to every user of the machine in `ps` while the
   browser starts** (the first version said "on Windows" only). The promise line says so (it did not, in the first
   version: it said that the person presses *Submit*, which was true and not the point). The way to send nothing at
   all until the person decides is *Copy report*, the plain page and a paste.
7. **Nothing else is read**: not the clipboard, not the environment beyond the variables named in section 6, not
   the host name, not the user name, not the folder of the program, not the list of recent files. On Windows the system
   is asked for **four values of the registry, one at a time** (`ProductName`, `CurrentBuildNumber`, `DisplayVersion`,
   `UBR`) and never for the whole key: the key `CurrentVersion` also holds `RegisteredOwner` (the name of a person),
   `ProductId` and `DigitalProductId`, which the first version put in memory through `reg query` of the key (it never
   wrote them anywhere).

**Who gets what, and when** (the table that the first version lacked):

| The person does | Where the text goes | Who can see it |
|---|---|---|
| types in the box | memory of the program, until it ends | nobody |
| *Preview* | the screen | the person |
| *Copy report* | the clipboard: the title, a blank line and the text | whatever reads the clipboard of the person |
| *Open the issue page* | the address of the new-issue page, in the command line of the browser while it starts (`ps` on Linux) | GitHub **at once**, the history and sync of the browser; the issue is public only after *Submit* |
| *Submit* on GitHub | the issue | **everyone**, if the repository is public (the model and the result are not in it unless the person adds the zip) |
| *Save bundle...* | a zip where the person says (never over the model or the result) | the person, until they add it to an issue |

### 4.2 The address (D1)

`ISSUES_URL?title=<t>&body=<b>`, both percent-encoded as RFC 3986 says: letters, digits and `-._~` stay, every
other byte of the UTF-8 text becomes `%XX` (space `%20`, plus `%2B`, newline `%0A`, `&` `%26`, `#` `%23`, `%`
`%25`; **never `+` for a space**, so a literal plus survives). **No `labels=`**: GitHub's documentation says that an
address with it, from a person who has no right to label, is answered with a **404 page** and not with the issue page, which
would lose the whole report (the first version of this note said "ignored", from memory). No `template=` either (what `body`
does next to it is not documented where I can read it).
The cost of a character in the address is counted *before* it is chosen, so a cut can only fall between
characters; the cut is made at the end of a line when the budget allows. Measured with a throw-away Python
script on a report of the shape above:

| Description | Raw | Address |
|---|---|---|
| English, 3 lines (the example) | 1,289 bytes | 2,088 bytes |
| Japanese, 3 repeats of a sentence | 1,417 bytes | 3,322 bytes |
| emoji, 5 repeats | 1,297 bytes | 2,286 bytes |
| the block and the *Details* only (with the base address and the title in the address) | 516 bytes | 949 to 1,461 bytes |

A letter costs 1, a space, a newline or a colon 3, `\u00e9` 6, a CJK character 9, an emoji 12.

**The budget is 4,500 bytes** (`URL_BUDGET`; the first version had 6,000, "about 8 KB from memory, so 6,000 is a guess").
A reviewer measured GitHub against a public repository on 2026-11-13: a person who is **signed out, or whose session
has expired**, is redirected to `login?return_to=<the whole address, encoded once more>`, and the text survives the
login only up to **5,710 bytes** (a 302 to the login page); from 5,749 to 6,900 bytes the redirect goes to the bare
`/login` and **the text is lost after signing in**; from 6,990 bytes GitHub answers with an HTTP 500, from 8,200 with a
414; and a text in Chinese or Japanese, which an address makes three times as long and the login page about twice again,
fails near **4,800 bytes**. What is signed in was not measured. 4,500 stays clear of all of those. A typical report is
1.5 to 3.3 KB and fits whole; a description of more than about 2,500 characters is cut: the block and the text come
first, the technical details are dropped before the text is cut, a line says that the report was cut and that **the
whole report is on the clipboard** (copied at that moment, and the line says so: the program never writes to the clipboard
without telling), and the preview shows the point. And the card says, in the note after *Open the issue page*, that a
person who is asked to sign in presses the button again afterwards (the text stays in the box). `URL_BUDGET` is one constant,
pinned by a test; the numbers above are in its comment.

## 5. The bundle (D2)

`solidify-report-YYYYMMDD-HHMMSS.zip` (UTC: the standard library has no local time; the name says nothing about
the person), entries in this order: `report.md` (exactly the preview text), `model.<ext>` (the extension of the
model's real file, lower case, ASCII, at most five characters, else `bin`) and `result.step`, the last two
only if ticked. Written by a hand-made writer in `solidify-core` next to the reader (module `zipwrite`; **a new
public API, listed in section 8**):

```text
ZipEntry { name: String, data: Vec<u8> }
ZipTime::from_unix(seconds), ::now()         DOS date and time, UTC
write_zip(&[ZipEntry], ZipTime) -> io::Result<Vec<u8>>
                                             local headers with the sizes and the CRC-32, UTF-8 name flag (bit 11),
                                             central directory, end record; deflate (`miniz_oxide`, level 6) when it
                                             makes the entry smaller, else stored
write_zip_file(path, entries, time, overwrite) -> Result<u64>   a temporary name next to it, then a rename; never over a file
                                                                unless asked (the dialog already asked)
```

The CRC-32 of the reader becomes `pub(crate)` and is shared. No ZIP64 (an entry over 128 MB is not offered:
the zip would be over GitHub's limit anyway, and the memory use stays small); no data descriptors; no
encryption. **Two names that are the same (also when they differ only by the case of an ASCII letter: a folder of Windows
or macOS would keep one) are refused**, and an error never says more than the first 32 characters of a name (a name of
65,000 bytes made an error of 65,000 bytes). **A zip is never written over the model or the result** (compared as the
same file once links and `..` are resolved; the dialog asks about replacing a file, which is not the same as losing
the model): the save fails with "the zip would replace the model: choose another name", also when nothing is ticked and
also for a model chosen with *Choose a file...*. The files are read on a worker thread when *Save bundle...* is pressed (the window shows
*Saving the bundle...* with the spinner), not when ticked. Before saving the card shows the raw sizes ("the
zip would hold: ..."); after saving it shows the real size of the zip and warns above 25 MB (GitHub's limit
for an attachment, from memory), with the advice to share a big model another way and give the link. GitHub
accepts a `.zip` as an attachment but, as far as I remember, not `.stl`, `.step`, `.3mf`, `.obj` or `.ply`:
that is why the files go in a zip (**unverified**, one of the things to try). *Save bundle...* opens the Save
dialog (`Kind::Bundle`, a name suggested, the folder of the last save or of the model); where there is no
dialog (Linux without a portal or zenity) the zip goes next to the model, never over a file, and a note says so.
Verification: the tests read it back with the existing reader (every entry, its CRC, stored and deflated,
an empty file, a name with accents and CJK, a file of 1.5 MB), the bytes of the **central directory** (the UTF-8 flag and
the time of every header, which Explorer, Finder and `unzip` read), a time before 1980 with hours and seconds; a reviewer
ran Python `zipfile.testzip()`, `unzip -t`, `zipinfo -v` and `jar` on archives of 0 to 65,534 entries and of 100 MB.

## 6. System information (standard library only)

One worker thread, started the first time the card opens, at most 2 seconds for each command (a child
process is killed after that; **its output is read while it runs**, by a thread of its own, up to 256 KiB, so a command
that prints more than a pipe holds, 64 KiB, or a grandchild that keeps the pipe open cannot stall it: after the command
ends its output is waited for a quarter of a second), any failure gives `unknown`, never an error, and the result is
kept for the run. **Every program is started by its full path** (`%SystemRoot%\System32\reg.exe`,
`%SystemRoot%\System32\cmd.exe`, `/usr/bin/sw_vers`, `/usr/sbin/sysctl`): started by its bare name Windows looks in the
folder of `solidify-gui.exe` first, so a portable tool unpacked in Downloads with a `reg.exe` beside it would run that one.
What was read goes through `scrub` before it is kept. The parsers are pure functions of text; their tests use real outputs where this server has them (Linux)
and the documented format elsewhere (said as such in the tests and in "Not verified").

| System | Where from | Parsed into |
|---|---|---|
| Linux | `/etc/os-release` (`PRETTY_NAME`, else `NAME` and `VERSION`; quotes removed; `/usr/lib/os-release` if the first is missing), `/proc/sys/kernel/osrelease` (a name with `microsoft` says WSL), `XDG_SESSION_TYPE`, `XDG_CURRENT_DESKTOP`, and for what the program did `backend::choose` and `retry::gl_level` (`SOLIDIFY_BACKEND`, `SOLIDIFY_GL`, `WAYLAND_DISPLAY`, `DISPLAY` as present or not) | `AlmaLinux 8.10 (Cerulean Leopard), x86_64`; details, a line each: `Kernel: 4.18.0-553.170.1.el8_10.x86_64`, `Session: x11, desktop: GNOME`, `Window system: X11 requested, OpenGL level 0`. No process is started on Linux. Never `/proc/version` (it has the build host) and never `uname -a` |
| Windows | four `reg query "HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion" /v <Name>` (lines `    Name    REG_SZ    value`: `ProductName`, `CurrentBuildNumber`, `DisplayVersion`, `UBR`; never the whole key), else `cmd.exe /d /c ver` (`Microsoft Windows [Version 10.0.22631.4460]`, localised words, the dotted number is what is read); `PROCESSOR_ARCHITEW6432` or `PROCESSOR_ARCHITECTURE` | the **build number decides**, because `ProductName` still says "Windows 10" on Windows 11: 22000 or more is Windows 11, else Windows 10 (a server name from `ProductName` is kept as it is): `Windows 11 Pro 23H2 (build 22631.4460), x86_64`. Both commands are started with `CREATE_NO_WINDOW` (`CommandExt::creation_flags`), because a console program started by the GUI build would flash a console window |
| macOS | `/usr/bin/sw_vers -productVersion` and `-buildVersion` (with `SYSTEM_VERSION_COMPAT=0` as a precaution: a process built for an old SDK is told `10.16`), `std::env::consts::ARCH`, `/usr/sbin/sysctl -n sysctl.proc_translated` (`1` under Rosetta, `0` native; the key is missing on Intel Macs and old systems: exit status 1 means "not translated") | `macOS 14.4.1 (23E224), arm64`; the Intel build on Apple silicon: `macOS 14.4.1 (23E224), x86_64 build running under Rosetta`. No marketing names (a table that goes stale) |

Also in the technical details, with no process: the display scale (`ctx.pixels_per_point()`), the language,
and the OpenGL vendor, renderer and version read **once** by `viewer::gl_info(gl)` (the four strings of
`glow::VENDOR`, `RENDERER`, `VERSION`, `SHADING_LANGUAGE_VERSION`, one `unsafe` call with a SAFETY comment,
like the rest of that file). It is called from `App::draw` on the first frame that has a context, not from
`Viewer::show`, because `show` is never reached when no model is open, and the report of a model that will not
open is the one that needs it. Without a context the line says "OpenGL context not available".

## 7. The receiving side (D3)

**Files added** (a `build:` commit, separate from the program so that it can be dropped):

- `.github/ISSUE_TEMPLATE/bug_report.md`, `feature_request.md`, `config.yml`. The Markdown templates carry the
  same block and the same headings as the window's report (empty values), with the front matter `name`,
  `about`, `title: "[Problem] "` / `"[Request] "` and `labels: bug` / `enhancement` (a label from a template is
  applied by GitHub whoever files the issue; one from an address is not: from memory). `config.yml` has
  `blank_issues_enabled: true` and one contact link (the documentation), **because the window's address is a
  blank issue with a text**: if blank issues were off, the address might land on the page that chooses a
  template and lose the text (not verified: step 7 of the hand test).
- `scripts/collect_feedback.py`, standard library only, Python 3.6 or later (the server's system Python is
  3.6.8: no walrus, no `dataclasses`, no `capture_output`; also run with 3.12), **no token ever stored, asked
  for or read from the environment**:

  ```text
  collect_feedback.py [--repo OrynDesign/Solidify] [--issues FILE.json ...] [--reports DIR] [--state all|open|closed]
                      [--since YYYY-MM-DD] [--max-pages 10] [--csv FILE] [--md FILE] [--force]
  ```

  Sources: (a) the REST API, `GET /repos/<repo>/issues?state=..&per_page=100&page=N` with `urllib`, which works
  without a token for a public repository (60 requests an hour; a 403 says that the limit is reached, with the reset
  time, only when GitHub says that nothing is left (`X-RateLimit-Remaining: 0`) or a 429, else it says that GitHub
  refused for another reason; a 404 says that a private repository must be read with
  `gh api --paginate repos/OrynDesign/Solidify/issues -f state=all > issues.json` and `--issues`; a network that is down,
  a timeout or an answer that is not JSON says so instead of a traceback; **when the pages that were asked for
  (`--max-pages`, 10) were all full, a warning says that there may be more**, on the standard error and at the top of the
  digest); (b) JSON files saved with `gh api` (one array, several arrays one after another as
  `--paginate` writes them, or an array of arrays as `--slurp` does; `-` is stdin; **UTF-8 with or without a byte order
  mark, or the UTF-16 that Windows PowerShell 5.1 writes for `>`**; a saved answer of GitHub that is an error object, such
  as the rate limit, is refused and not taken for a report); (c) `--reports DIR`, a
  folder of zips or `.md` files that came by e-mail (`report.md` is read from each zip, up to 1 MB: a bigger entry, an
  encrypted zip, a folder with the name of a file are left out and do not stop the run). Pull requests (an
  item with `pull_request`) are skipped; a null, a number or a list where a text should be is read as text; CR LF is
  normalised. **The output is safe to open in a spreadsheet** (a cell that starts with `=`, `+`, `-`, `@`, a tab or a
  carriage return gets an apostrophe: a title is written by anybody, and titles like `=HYPERLINK(...)` exist), is UTF-8
  bytes even on a standard output that cannot hold a letter (Windows, redirected), and **is written only to a file
  that does not exist, or to one that exists when `--force` is given, never over an input file (`--issues`), never into the
  folder of `--reports` and never twice to one file**.
  **Reports filed before the rename** (the program was called openSTL until 2026-11-19) carry the fence
  `openstl-report`, the key `openstl:` and the detail line `- openSTL:`: they are read as well, and the version
  they give goes in the `solidify` column (`scripts/fixtures/feedback/*-openstl.md` and three tests).
  Output: a **CSV** (UTF-8 with BOM, for a spreadsheet: `number, created, state, kind, input, output, os,
  system, solidify, language, surfaces, model_attached, result_attached, labels, comments, title, url`) and a
  **Markdown digest**: counts by kind; problems by input format and output format; by operating system; the
  open problems, requests and feedback as short tables (number, date, system, title), then "to triage" (no
  kind label, no block, or a problem with no model and no `needs-model` label) and "not parsed". The system
  is read from the block, else from the text of the line (`aarch64` is a processor, not Arch Linux: names of
  distributions are whole words).
- Tests: `scripts/test_collect_feedback.py` (found by `python -m unittest discover -s scripts`, like
  `test_make_status.py`, 37 tests, on Python 3.6 and 3.12) on **fixture JSON that I write** in the shape of the REST API
  (full block; CR LF; a block edited by hand; the block deleted but *Details* kept; only the title prefix; a fake block
  pasted in the description (the first one wins); non-English text; a pull request; a null body; the three `gh` shapes;
  unknown values), an end-to-end run on them, and one test for each hostile case that the review found (the formula cells,
  the UTF-16 file, the standard output that cannot hold a letter, the values that are not text, the error object, the
  network, the 403, the cap, the zips, the overwrites, `aarch64`). Nothing in it touches the network.

**Labels** (created once by the maintainer; `bug`, `enhancement`, `duplicate` and `wontfix` exist on a new
repository), added to the three of the issue kinds:

```text
gh label create feedback      --color 6B7280 --description "Not a bug and not a request" --repo OrynDesign/Solidify
gh label create needs-model   --color D93F0B --description "Cannot be reproduced without the model" --repo OrynDesign/Solidify
gh label create needs-info    --color FBCA04 --description "Waiting for the reporter" --repo OrynDesign/Solidify
gh label create confirmed     --color 0E8A16 --description "Reproduced" --repo OrynDesign/Solidify
gh label create fixed-in-dev  --color 1D76DB --description "Fixed on a branch, not released" --repo OrynDesign/Solidify
gh label create "os: windows" --color C5DEF5 --repo OrynDesign/Solidify        (the same for macos and linux)
gh label create "format: stl" --color BFD4F2 --repo OrynDesign/Solidify        (the same for 3mf, obj and ply)
```

**Triage, by hand, with no Action**: (1) once a week `gh api --paginate ... > issues.json` and
`collect_feedback.py --issues issues.json --since <last date> --md digest.md --csv digest.csv`; (2) for each issue in
"to triage": the kind label (`bug`, `enhancement`, `feedback`), the system and format labels from its block,
duplicates closed with a link; (3) a problem with no model: one canned comment asking for the zip (or a link,
or a description of how the model was made) and `needs-model`; (4) reproduce with the model: `solidify info
model.stl --report faces.json`, `solidify convert`, the window's inspection; `confirmed`; (5) a fix on a branch
gets `fixed-in-dev` and is closed by the merge message; (6) a request that is accepted goes to the roadmap
(the lead's `doc-dv`), one that is not is closed "not planned" with one sentence; (7) the digest of the week
is the raw material of the changelog's "reported by users". A label cannot be applied by the address (and `labels=` in it would turn the page into a 404 for a person without the right,
section 4.2), so every issue that came from the window starts with none: that is why the digest lists it. In step 1,
`gh api ... > issues.json` is fine in any shell: the script reads what Windows PowerShell 5.1 writes (UTF-16) too.

## 8. What was built (2026-11-13)

Seven commits on `help-dev`, on `sw-dev` efb52ee, in the order of the plan, after the third round (each of the corrections
of section 13 is folded into the commit it belongs to; the hashes are those of the branch after that):

| Commit | What |
|---|---|
| `d84fa0c` `doc:` | this note, before the code |
| `9c2f32a` `core:` | `zipwrite.rs`, and the reader's `Archive`, `Entry`, `open`, `find`, `read_to_vec` and `crc32` and `step::format::civil_from_days` made `pub(crate)` (visibility only) |
| `d773dd0` `gui:` | `feedback/{destination,scrub,report,url,sysinfo,bundle}.rs`: the logic that needs no display, with its tests |
| `b8cba41` `build:` | `build.rs` puts the commit in `SOLIDIFY_GIT` (it watches HEAD and its branch, not the index); `feedback::program_version()` |
| `5c34e34` `gui:` | the card (`feedback/view.rs`), the state (`feedback/mod.rs`), the two Help entries, `viewer::gl_strings`, 61 texts x 17 languages, the font subsets |
| `ac2fe3a` `build:` | the templates, `scripts/collect_feedback.py`, its 37 tests, the golden texts shared with the window's tests |
| the last `doc:` | this note brought up to date |

**New public API of `solidify-core`** (for the lead's pages): the module `solidify_core::zipwrite`, `ZipEntry
{ name, data }` (and `ZipEntry::new`), `ZipTime` (`EARLIEST`, `from_unix(seconds)`, `now()`), `write_zip(&[ZipEntry],
ZipTime) -> io::Result<Vec<u8>>` and `write_zip_file(path, &[ZipEntry], ZipTime, overwrite) -> Result<u64>`. At most
65,534 entries (65,535 is the sign of ZIP64 in the end record) and nothing at or over 4 GiB; names with no `..`,
no `.`, no empty part, no leading `/`, no `\`, no NUL, no drive letter; an entry is deflated only when that makes it
smaller; a file is written under a temporary name and renamed, and never over another unless asked. Still no new
dependency anywhere.

**Hooks in existing files**, as small as the plan said: `main.rs` (`mod feedback;`), `app.rs` (a field, one call after
the stage, the arms of `dialog_done`, the guard that ignores a drop, a file from Finder and the macOS shortcuts while
the card is open, one line that reads the OpenGL strings), `topbar.rs` (two entries, two `MenuAction`s), `dialogs.rs`
(two `Kind`s), `viewer.rs` (`gl_strings`), `queue_view.rs` (`tick_box`, `small_button`, `secondary_button` and
`choice_width` are `pub(crate)`: the plan said "moved to `widgets.rs`", which would have conflicted with the
review of that file), `build.rs`, `threemf/zip.rs`, `threemf/mod.rs`, `step/format.rs` and `lib.rs` of the core, and the
texts appended at the end of `msg.rs` and of the 17 language files.

**Where the build differs from the plan above**: the card is a solid pop-up surface, not the glass of the panels (the
window under the dimmed area showed through its text in the first test); the line "Address: N of 4,500 bytes" is
always in the preview, the cut marker only when the report is cut; Tab leaves the text box (it would not with
`lock_focus`); one extra hint says that some characters may be drawn as empty boxes while the report keeps the text as typed
(`FbBoxesHint` names Japanese and Chinese, `FbBoxesAny` says it in general words; **shown exactly when a character of the
text has no glyph in the fonts**, asked with `Fonts::has_glyph`, and no longer for every Japanese or Chinese window or text
from U+2E80 up, which missed Arabic, Hebrew, Thai, Hindi and some emoji); "Choose a file..." is next to the model row when no model is open, when the open
one cannot be attached, or when a file was chosen; the technical details of the report are those of the open model
only (a model chosen with "Choose a file..." gets none of its numbers); the lines of Linux details are `Kernel: ...`,
`Session: x11, desktop: GNOME` and `Window system: X11 requested, OpenGL level 0`; the technical tick is below the
attachments (what a person may want to do comes first), the two ticks of the model and the result share a row when
they fit, and the text box has four rows, grows with its text up to 190 points and then scrolls inside; the file of 3 MB of the zip test
is 1.5 MB (the tests run unoptimised); `FbSavedNoDialog` has the lead's wording; and the Latin, Greek and Cyrillic
subsets of Open Sans were **not** rebuilt at first, because the source font was not on the server: the texts
of Greek, Polish, Czech, Romanian, Ukrainian and Russian only used letters that the subsets already had, which is why
some of their section labels were shorter than the English ones and the four of the Greek card in sentence case. In the third round the Latin, Greek and Cyrillic subsets were rebuilt from the variable font of Google Fonts (`make_latin_fonts.py --open-sans`, together with the Chinese and Japanese ones), and the natural wording of the 31 texts of Greek, Polish, Czech, Romanian, Ukrainian and Russian that had been bent to the letters of the old subsets was restored (`check_fonts.py` passes for all 17 languages).

**Checked on this server** (Linux, no display), on the final tree of the third round: `cargo fmt --all --check`; `clippy --workspace --all-targets -D warnings` and, for the window, `clippy -p solidify-gui --all-targets -D warnings` on `x86_64-pc-windows-msvc`, `x86_64-pc-windows-gnu`, `aarch64-apple-darwin` and `x86_64-apple-darwin`; `cargo test --workspace`: command line 26 + 74, core 473 (13 of them for `zipwrite`; 2 ignored) + 1, window 261 (95 of them in `feedback`; 5 ignored: one writes addresses for Python, one times the frames of the card), view 15: 850 passed, none failed; `python -m unittest discover -s scripts`: 115 on Python 3.6.8 and on 3.12.15 (37 of them for the collector); `check_fonts.py`: all 17 languages; `check_shaders.py`: 52 checks, none failed; `test_linux_scripts.sh`: all pass.

A zip written by the ignored test passes Python `zipfile.testzip()` and `unzip -t` (and a reviewer's `zipinfo -v` and `jar`);
eleven addresses (accents, CJK, emoji, `&`, `#`, `+`, `%`, newlines, three cut at the budget) decode exactly with
`urllib.parse.parse_qs` in Python 3.6 and 3.12 (two reviewers repeated it on 300,000 random addresses); `build.rs` was run in
this worktree (a `.git` file), in a `git archive` copy and in that copy inside another repository (both `unknown`, both
built), and by a reviewer in 17 layouts of repositories.

## 9. Hand test (for the maintainer, once on each of Windows, Linux and macOS; about fourteen steps)

The maintainer owns the repository, so steps 7 and 8 can be done **signed in today, while it is private**: only the tests
signed out or with another account need it public.

1. **Help** shows *Report a problem...* and *Send a request or feedback...* in English, Italian and Japanese.
2. Open a model, convert it, open *Report a problem...*: the input type is the model's, the output STEP, the
   system line is right (Windows 11 and not 10; the distribution and the session on Linux; the version and, on an
   Apple silicon Mac, the architecture and whether the Intel build runs under Rosetta); **the version line has the
   commit** (`0.1.0 (ab12cd3)`, with `-dirty` for a build with changes); nothing is ticked; no console window flashes
   on Windows while the system is looked up (four calls of `reg.exe` and, if they fail, one of `cmd.exe`). With nothing
   open the input type says *Other / not sure*.
3. Type text with accents, a Japanese sentence, an emoji, an Arabic or Thai word, a path (`C:\Users\...`, and `"/home/..."`
   after a quote): the hint about paths appears, and the hint about boxes for what the fonts cannot draw (and only for that);
   paste a long text with Ctrl+V (Cmd+V); select all and copy with Ctrl+A, Ctrl+C; Tab leaves the box; the box grows to
   about nine lines and then scrolls inside; at 6,000 characters the line about the limit appears; **Clear text** empties
   the box and gives it the keyboard. **Japanese IME**: compose a word and press **Esc during the composition**: the
   composition is cancelled and **the card does not close**. On a Mac: Cmd+A, Cmd+C and Cmd+V work in the box; Cmd+W with
   the card open does nothing; Cmd+Q still quits. Note what is drawn as an empty box.
4. **Preview**: the text is what you typed plus the sections of section 4; no path, no file name, no user name
   anywhere, also when the model sits in `C:\Users\<you>\Desktop` or `/home/<you>`, **and when it sits under a path with
   spaces and accents** (`C:\Users\Zoë Müller\Documenti\modello finale.stl`): the report holds no part of the
   path; with a very long text the cut marker appears and the size of the address is under 4,500.
5. **Copy report**, paste in a text editor: the title on the first line, a blank line, then the text of the preview (for a
   report that is cut, the preview has the marker where the address ends and the copy does not).
6. Tick the model and the result (note their sizes), **Save bundle...**: the dialog, the name, the size shown;
   open the zip with Explorer, Finder or `unzip -t`: `report.md`, `model.stl`, `result.step`, byte for byte the
   files. Choose the model's own file as the name: it is refused ("the zip would replace the model"). Choose a name that
   exists: the system asks. **A file of 26 MB as the "model"** (it can be an invalid STL: copy a binary file to `big.stl`):
   the warning about 25 MB after saving.
7. **Open the issue page**: the browser opens the *new issue* page with the title and the text, accents, Japanese and emoji
   intact, signed in; press nothing. **Then sign out of the browser** (or use a private window) and try addresses of about
   **2,000, 4,500 and 5,900 bytes** (the card makes the first two; for the third lengthen the `body=` of an address by hand)
   and see where the text survives the login: it should for 2,000 and 4,500, and it is expected to be lost for 5,900 (that is why
   the budget is 4,500). A text that makes more than 4,500: it is cut, with the whole report on the clipboard. Try Edge, Chrome and
   Firefox on Windows, Safari and Firefox on macOS, Firefox on Linux. **The browser does not open** (on Linux: `BROWSER=/bin/false`
   in the environment): the card shows the plain address; *Copy report* has the title and the text.
8. On that page drag the zip into the text box: it is accepted (try 3 MB and 26 MB). Submit one test issue. Check that
   the templates of the repository appear on *New issue* and that the address of step 7 still shows the text.
9. *Send a request or feedback...*: the kind is the request, the model fields are gone, switching to
   *Problem with a model* brings them back; close with Escape, open again: the text is there, the ticks are not.
10. Run `scripts/collect_feedback.py` on the test issues (with `gh api` while the repository is private; the file may be written
    by any shell, PowerShell 5.1 included): the digest and the CSV show the kind, the types and the system. Edit an issue to delete
    the block: it is still read. Write a CSV over a file that exists: the script refuses without `--force`.
11. **Change the language first** (the dimmed area of the card blocks the top bar, so the language cannot be changed with the
    card open), then open the card: all the texts are in the new language; try 700 x 480, 860 x 560 and a 150% display scale;
    at 860 x 560 the scroll bar of the body is there; look at the light and the dark theme.
12. **A reader error on a file with a secret word in it**: make an ASCII STL with `vertex 0 SECRETWORD 0` in a facet, open it (it
    fails), open the card with the technical details on and look at the preview: it says "invalid number `...`" and the word is
    nowhere.
13. Start the program again: the settings file has not changed and no zip or report exists but the one you saved.

## 10. Not verified (stated plainly; what a reviewer measured on GitHub is said in its row)

| What | Why |
|---|---|
| Anything of the window on a real display, on any system: the look of the card (an opaque pop-up over a dimmed 3D view), the first text field of the program, keyboard and IME input (Japanese and Chinese; Esc during a composition), focus, Tab, scrolling (the box inside the body, the notes of the foot, the solid bars), Escape, Cmd+A, Cmd+C, Cmd+V, Cmd+W | rules of the work: the window is not run; only the in-memory layout is tested (17 languages, three sizes, 15 scenarios, nothing spilling out, overlapping or leaving the card) |
| The clipboard and the browser on any desktop (Wayland included) | not run; read in `egui-winit` and `webbrowser` only; in the tests both calls only queue a command that the test reads |
| What GitHub does with the address **when the person is signed in**: the prefill with and without templates and `blank_issues_enabled`, the longest address it takes, accents, CJK and emoji (**signed out, or with an expired session, a reviewer measured it**: section 4.2) | the repository is private and a reviewer had no account on it |
| That GitHub accepts a `.zip` and refuses `.stl`, `.step`, `.3mf`, `.obj`, `.ply` as attachments, and takes 25 MB | **read by a reviewer on docs.github.com and github.com** (`.zip`, `.gz` and `.tgz` are listed, the five model formats are not, 25 MB for a file that is not an image); not tried with a real attachment |
| Long addresses in the browsers on Windows and macOS | not run |
| The four `reg query ... /v` calls, `cmd.exe /d /c ver`, the output read by a thread of its own, the full paths under `%SystemRoot%\System32`, `sw_vers`, `sysctl`, `CREATE_NO_WINDOW`, `SYSTEM_VERSION_COMPAT`, Rosetta, Windows on ARM; `build.rs` on Windows and macOS | no Windows or Mac here: the parsers are tested on the documented formats and compile for the four targets, the commands never ran there (the thread that reads a command's output was run on Linux with `sh`); a reviewer read the Windows standard library (the search order of `CreateProcess` and the 64 KiB pipe) from its disassembly |
| `collect_feedback.py` against the real API, rate limits, a private repository, the shapes `gh` writes | fixtures only, and a live run by a reviewer against a public repository that parsed 40 issues |
| The translations of 61 texts | machine-made, never read by native speakers |
| The Japanese and Chinese description | the embedded subsets have a few hundred characters; the rest is drawn as boxes (the text itself, the address and the zip are right); the hint says so, and now only when a character is missing; a system font as a last resort is a proposal |
| The font subsets of Latin, Greek and Cyrillic | rebuilt in the third round from the variable font of Google Fonts, with the natural wording of the six languages restored: `check_fonts.py` passes for all 17 languages (every character of every text is in a font); how the letters look on a screen has never been seen |

## 11. Questions for the maintainer, and the answers so far

Answered by the lead (2026-11-13): 2 `PRIVATE_EMAIL` is `None` (one constant, for him to fill); 3 generated reports are
English only; 4 typed Japanese and Chinese outside the subsets are drawn as boxes, with the one hint of section 8 (a
system font is a proposal); 5 the commit is in the version line (done); 6 "Choose a file..." (done); 7 the public API
of `zipwrite` (above); 8 `blank_issues_enabled: true`, the labels and the triage of section 7; 9 `URL_BUDGET` was 6,000
"until the test on Windows says otherwise" and **is 4,500** since the measurement of a reviewer (section 4.2; the lead
decided); the text stays in the box after the page is opened, with a *Clear text* link (the lead decided).

Still for the maintainer: 1 **when the repository becomes public** (until then the page opens a 404 for everybody but
him; he can try steps 7 and 8 of the hand test signed in today, and the templates and the labels too; only the tests signed
out or with another account need it public); the hand test of section 9 on the three systems; and an address for
`PRIVATE_EMAIL`, if he wants one.

## 12. Out of scope (proposals, with their cost)

- **The face report of the recognition in the bundle** (what the recogniser did, without a proprietary model): hours; **not
  built, and only as an explicit opt-in tick if at all**, because the face report holds control points, areas and bounds, which
  is part of the geometry of the model.
- **Blanking what the model file carries** (the name in an ASCII STL, the 80-byte header of a binary one, the title and the
  designer of a 3MF) before it is attached, or showing it first: a day.
- **A local deny-list** (the user name, the home folder, the host name of this machine, read only to warn or to redact, never
  emitted): hours.
- **"Open the page with only the title and the block"**, the text copied for the person to paste: GitHub would receive nothing
  but the block until *Submit*. A proposal for the maintainer to choose between the two behaviours; hours.
- **A system font as a last resort for what the embedded fonts lack** (Chinese and Japanese beyond a few hundred characters,
  Arabic, Thai, Hindi): days.
- **`PRIVATE_EMAIL`**: the maintainer decides whether to give an address for models that must not be public.
- **A real upload by the program.** A server to receive and keep files (hosting, abuse, the law on personal data,
  a retention rule), an HTTP client with TLS in the window (a crate such as `ureq` with `rustls` brings dozens of
  crates; or the system's own API on each of the three systems), and a consent text. Weeks, not days, and it
  breaks "no networking".
- **`solidify report` on the command line**: `report.rs` and `zipwrite` move to `core`; one or two days.
- **A screenshot of the window in the bundle** (opt-in): `ViewportCommand::Screenshot` exists, the PNG would be
  written by hand (stored deflate with the same `miniz_oxide`); one day; it shows what the person sees.
- **Crash reports** (a panic hook that writes a report file to offer next time), **telemetry**: not proposed.
- **An "About Solidify" window** (version, licences of the fonts and crates): **done on 2026-11-17** as Help > About Solidify... (`about.rs`, `about_card.rs`:
  the version line of this report, the copyright, the notice of the GPL and two addresses; the licences of the fonts and crates are in
  `NOTICE` and [licensing.md](licensing.md), not in the card). **A "Project page" entry** is still to do (the card has the address of the
  repository as a link): small.
- **A workflow that labels an issue from its block**: needs GitHub Actions, which the maintainer declined.
- **Discussions for requests**: better for votes and threads, but reading them needs the GraphQL API and a
  token, and enabling them is a repository setting; not proposed.

## 13. The cross-review of the branch and the third round

Two reviewers who had not written it read and tried the branch (2026-11-13): one on privacy and the pure logic (3,000,000 +
300,000 + 400,000 random inputs through `scrub`, the address and the parsers, 69 mutants of the code, the ZIP writer against
Python, `unzip`, `zipinfo` and `jar`, `build.rs` in 17 layouts), one on the card, the integration and the receiving side (34,000
frames of the card in memory, GitHub measured live, a live run of the collector against a public repository, 35 hostile cases of
the collector). **They found no networking code, no panic, no forgeable report block and no crash**; they found these, and
what was done (the commit names are those of section 8):

| Finding | What was done |
|---|---|
| The promise line did not say that GitHub receives the text when the page opens (and the note said it did); the address is in `ps` on Linux and in the history of the browser | **Fixed** (`5c34e34`): `FbNothingSent` and `FbOpened` reworded (section 4.1, point 6; the table of who gets what) |
| Reader errors echo a word of the file into the report (technical details are on by default) | **Fixed** (`d773dd0`, `5c34e34`): `redact_quoted`, used by `error_text`; tested with real STL, OBJ, PLY and 3MF files |
| Windows `reg query` of the whole `CurrentVersion` key put `RegisteredOwner` in memory | **Fixed** (`d773dd0`): four `/v` queries |
| `reg` and `cmd` looked for in the folder of the program first | **Fixed** (`d773dd0`): full paths under `%SystemRoot%\System32`; `/usr/bin/sw_vers`, `/usr/sbin/sysctl` |
| `run_within` read the output after the command ended: a long output or a grandchild stalled it | **Fixed** (`d773dd0`): a reader thread, 256 KiB, a quarter of a second of grace; tested with `sh` |
| `scrub` boundary too narrow, shapes not recognised, not idempotent, the `system` line not scrubbed | **Fixed** (`d773dd0`): section 4.1; 98 strings that stay, 45 shapes in 27 sentences, 3,000,000 random texts stable in one pass; `b:/x` stays a path (nothing sets it apart) |
| `build.rs` watched the index: any `git status` rebuilt the window | **Fixed** (`b8cba41`). **Not done**: a tarball unpacked at the root of another repository reports that repository's commit (it cannot be told apart) |
| The card read two files on the thread of the window at every frame; worked out the report, the address and the check of paths at every frame | **Fixed** (`5c34e34`): section 3, "what is worked out at a frame"; the tests count the work |
| After *Choose a file...* the zip held the chosen model and the open model's result; *Save bundle...* could be saved over the model or the result | **Fixed** (`5c34e34`, `d773dd0`): the result belongs to the open model; the zip is never written over either file |
| `write_zip` took duplicate names and its error echoed a name of any length; `clean_text` ended in a space and split a ZWJ sequence | **Fixed** (`9c2f32a`, `d773dd0`) |
| `URL_BUDGET` 6,000 is above what GitHub keeps through a login | **Fixed** (`d773dd0`, `5c34e34`): 4,500, the sentence about signing in, section 4.2 |
| Collector: formula cells, UTF-16 and a standard output that cannot hold a letter, an error object taken for a report, values that are not text, the network, every 403 called the limit, the silent cap, zips (bomb, encrypted, a folder named `x.md`), `--csv`/`--md` over the input, `aarch64` read as Arch | **Fixed** (`ac2fe3a`): a test for each |
| The box grew with its text; more than a third of the form below the fold at 860 x 560 with nothing to say so; the limit not said; no way to clear the text; the title not on the clipboard; STL as the default type with nothing open | **Fixed** (`5c34e34`): the box scrolls inside at 190 points, a solid bar, the notes of the foot scroll, the note about the limit, *Clear text*, *Copy report* has the title, *Other / not sure* |
| The hint about boxes missed Arabic, Hebrew, Thai, Hindi, some emoji | **Fixed** (`5c34e34`): exact, with `has_glyph`; a third new text |
| The dialog of *Choose a file...* has only the filters of the four formats | **Not done**: a wildcard filter is not portable in `rfd` (not tried), and the type selector has *Other* |
| Tests that do not prove the claims (17 mutants survived: the three constants, the five English promise texts, the hint about private data, a body that exactly fills the budget, a tick on a file that is gone, a time before 1980 with seconds, the central directory) | **Fixed** (`9c2f32a`, `d773dd0`, `5c34e34`): each has a test; the folders of the tests are removed by a guard when a test fails too |
| Errors in this note (sections 3, 4.1, 4.2, 7, 9, 10) | **Fixed** here: the box, the tick, the output types, the tab, the wording of an I/O error, `bundle_dialog_done`, `labels=` (a 404 page), step 5 and step 11 of the hand test, steps 7 and 8 (the maintainer owns the repository), "nine scenarios", PowerShell 5.1 |

**What a frame of the card costs**, measured in memory with the same harness before and after (a debug build; the numbers are
for comparing; the load of the server varies by a tenth): a closed card 1.6 ms and 1.6 ms; open with a short text 3.0 and 2.8;
**with 6,000 words in the box 16 and 3.2; with 6,000 characters of Chinese 11 and 3.1; the preview 6.2 and 2.3 (words), 5.2 and
2.3 (Chinese)**; a person typing in a box that is nearly full changes the text at every frame, and that costs what the text box
of egui takes to lay it out again (19 ms for words, 188 ms for 6,000 Chinese characters), which the card does not change: the
reviewer saw 323 ms in the same case. The harness is the ignored test `measures_the_frames_of_the_card`.

## Appendix: the new texts (English; the names are those of `msg.rs`)

Menu: `MenuReportProblem` "Report a problem..."; `MenuSendFeedback` "Send a request or feedback...".
Card: `FbTitleProblem` "Report a problem"; `FbTitleFeedback` "Send a request or feedback"; `FbClose` "Close";
`FbKindProblem` "Problem with a model"; `FbKindRequest` "Request for a feature"; `FbKindFeedback` "Other feedback";
`FbLabelProblem` "WHAT WENT WRONG"; `FbLabelRequest` "WHAT WOULD YOU LIKE SOLIDIFY TO DO?"; `FbLabelFeedback`
"YOUR FEEDBACK"; `FbAnyLanguage` "Any language is fine. Do not write private data: all of it is shown in the
preview."; `FbBoxesHint` "Some Japanese and Chinese characters may show as empty boxes here; the report still has the text as
you typed it."; `FbLooksPrivate` "Your text seems to hold a file path or an e-mail address. Check it before you send it."; `FbBoxesAny`
(third round) "Some characters of your text may show as empty boxes here; the report still has the text as you typed it."; `FbClear`
(third round) "Clear text"; `FbTextCut` (third round) "You reached the limit of {0} characters: what would not fit was left
out.".
Fields: `FbInputType` "Input file type"; `FbOutputType` "Output file type"; `FbTypeOther` "Other / not sure";
`FbTypeNone` "None (before converting)"; `FbSystem` "Operating system"; `FbSystemLooking` "Looking up...";
`FbVersion` "Solidify version: {0}"; `FbTechnical` "Add technical details"; `FbTechnicalHint` "Settings, the
numbers of the last result and the graphics driver. All of it is in the preview.".
Attachments: `FbAttach` "ATTACH, IF YOU WANT"; `FbAttachHow` "Saved as a zip file that you add to the issue
yourself."; `FbModel` "The model ({0}, {1})"; `FbResult` "The result ({0}, {1})"; `FbNoModel` "No model is open.";
`FbNoResult` "No result saved yet."; `FbChooseFile` "Choose a file..."; `FbTooBig` "Too large to attach (over
{0})."; `FbCopiedAsIs` "A file is copied as it is: it may hold names and notes that the program that made it
wrote."; `FbPublic` "An issue on GitHub is public: anyone can download what you attach."; `FbPrivateEmail` "To
send a model in private, write to {0}."; `FbNothingSent` (**changed in the third round**; it was "Solidify sends nothing by itself. Opening the issue page
puts the text in the address of the page, and you press Submit there. You need a GitHub account.") "Solidify sends nothing by
itself, but opening the issue page puts the whole text in the address: GitHub receives it as soon as the page opens, even if you
never press Submit. To keep it private until you decide, use Copy report. You need a GitHub account.".
Buttons and tips: `FbPreview` "Preview"; `FbBack` "Back to the form"; `FbCopy` "Copy report"; `FbSave` "Save
bundle..."; `FbOpen` "Open the issue page"; `FbNeedText` "Write what happened first."; `FbNeedTick` "Tick the
model or the result first."; `FbSaveDialogTitle` "Save the bundle"; `FbZipFilter` "Zip files".
After an action: `FbCopied` "Report copied: {0}"; `FbSaving` "Saving the bundle..."; `FbSaved` "Saved: {0}
({1})"; `FbSaveFailed` "The bundle could not be saved: {0}"; `FbSavedNoDialog` "There is no dialog to choose where to
save, so the bundle was saved next to the model."; `FbOverLimit` "The zip is over 25 MB: GitHub will not take it. Share it
another way and put the link in the issue."; `FbOpened` (**changed in the third round**) "The issue page was sent to your browser. If GitHub asks you to sign in, press the
button again afterwards. If it did not open, copy the report and open this address yourself:"; `FbCutNote` "The report is longer than an address can hold, so the
page gets the first part. The whole report is on the clipboard: click in the text box on the page, select all and
paste."; `FbAttachReminder` "Add the zip file by dragging it into the text box of the issue.".
Preview: `FbPreviewIntro` "This is everything that would leave your computer."; `FbPreviewTitle` "Title: {0}";
`FbAddress` "Address: {0} of {1} bytes"; `FbZipHolds` "The zip would hold: {0}"; `FbCutMarker` "- - - cut here: the
address ends, the rest goes to the clipboard - - -".
