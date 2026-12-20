## 1.4.0 (2026-12-20): Notes folder, built-in spelling, export

- **Spell checking needs only a dictionary.** NIRUNOTE reads Hunspell
  dictionaries itself with spellbook (pure Rust); the `hunspell` program is
  no longer used. Swedish loads in about 30 ms in a worker after the first
  frame. The language is detected per note (Swedish or English) or chosen
  per note in the new spelling menu (click the spelling text in the status
  line, or Edit, Spelling) and remembered for the file. The setting
  `spell_language` is now `auto` by default; an earlier `sv_SE` moves to
  `auto` once.
- **One-click install of Swedish (and English) spelling.** "Spelling:
  Swedish not installed, click to install" offers Install (the package
  through pkexec's graphical password prompt: `hunspell hunspell-sv` on
  Debian and Void; Arch has no Swedish package, so the pinned LibreOffice
  25.8.3.2 dictionary is downloaded and its SHA-256 checked) or For me only
  (the same download into `~/.local/share/nirunote/dictionaries`, no
  password). From a terminal: `nirunote --install-spelling sv [--user]`;
  newer NIRUX releases also have `nirux spell install sv`. Verified in
  Debian trixie and bookworm, Arch and Void containers. New
  `--check-spelling FILE` and `--spell-status`. `install.sh` now downloads
  the pinned dictionary instead of an unpinned one, and only when no
  Swedish dictionary is found.
- **Notes folder** (`~/Notes`, Preferences): today's note (`Ctrl+D`,
  `--daily`), `[[wiki links]]` with a note list on `[[`, follow with
  `Ctrl+Enter` or `Ctrl`+click (a new name makes the note), headings and
  labels in links, backlinks (`Ctrl+Shift+B`), tags, search over every note
  as you type (`Ctrl+Alt+F`, `--search`), templates with placeholders
  (`Ctrl+Alt+N`, Insert template; Daily and Meeting made the first time),
  and updating links when a note is renamed. A new Notes menu.
- **Tables**: insert or align (`Ctrl+Alt+T`), `Tab` / `Shift+Tab` between
  cells, a new row after the last cell or with `Ctrl+Alt+Enter`, add and
  delete rows and columns.
- **Pictures**: paste a picture from the clipboard (saved in
  `NOTE.assets/`, linked at the cursor); dropped picture files are copied
  there too.
- **Export** to PDF, HTML and DOCX, in the window (File, Export) and with
  `--export FORMAT FILE [-o OUT]`, in Rust without LibreOffice: the PDF from
  the Preview layout with embedded font subsets, links, an outline and page
  numbers; HTML as one file with the pictures inside; DOCX with Word's
  styles, lists, tables, links and pictures.
- Tests: unit tests for the dictionary, detection, package names, the
  notes folder, tables and the three exports; the X11 test now installs a
  dictionary through a stand-in pkexec, checks and corrects a word, and
  drives today's note, a wiki link, backlinks, search, a table, a pasted
  picture and an export.
- Size and speed: release binary 5,143,512 to 5,910,488 bytes; first frame
  unchanged; RSS 11.6 to 12.2 MB without a dictionary, 17.2 MB with the
  Swedish dictionary in memory (it used to be a separate hunspell process).

## 1.2.0 (2026-12-07): The suite's key standard and HiDPI

- **Follow NIRUX follows the window manager's theme**, not the terminal's
  `kitty.conf`: the theme NIRUWM publishes on the root window, else `theme`
  in `~/.config/niruwm/config.toml`, read with NIRUKIT the way every NIRUX
  app reads it (the built-in themes, `~/.config/niruwm/themes/NAME.toml` and
  the `[colors]` of `appearance.toml`), live when it changes. Links and
  headings take the theme's focus colour (made readable where it is a quiet
  frame colour, as in NIRU Noir), the selection its border colour, red,
  green and yellow its status colours. `kitty.conf` is read only where no
  NIRU theme can be found (no NIRUWM running and no NIRUWM configuration).
- **The suite's key standard** (NIRUKIT `keys`): `F1` shows the keys, drawn
  from the same table the keyboard is dispatched with (also Help, Keyboard
  shortcuts and the command palette); `?` shows them and `/` finds in the
  Preview (in the editor they stay text); `Ctrl+W` quits like `Ctrl+Q`;
  `Esc` closes the top layer. Every earlier key works as before, also with
  the modifiers it was forgiving about: `F10` and `Menu` with Ctrl or Alt
  held, `F3` and `F11` with Alt held, `Ctrl+Shift++` (a Nordic layout's `+`
  key with Shift) for a larger text, and any key with Super held. New on top:
  `Ctrl+8`, `Ctrl+7` and `Ctrl+.` do what their `Ctrl+Shift` forms do
  (`Ctrl+Shift+0` and `Ctrl+Shift+-` still do nothing, as before).
- HiDPI follows the suite's rule (`NIRU_UI_SCALE`, `ui_scale` in
  `appearance.toml`, `Xft.dpi`), now limited to 0.75 to 2.5.
- NIRUKIT is a dependency (theme, keys, scale); the release binary grows
  from 4,922,224 to 4,987,688 bytes.

## 1.1.0 (2026-12-07): Session handoff

- With NIRUX's `nirux handoff HOST` (NIRULINK 0.2) the open note comes over
  to the machine you sit at: the same note (named relative to the home
  folder), at the same line, column and scroll, in the preview if it was
  shown. NIRUNOTE answers NIRULINK's app contract on its own socket
  (`$XDG_RUNTIME_DIR/nirulink/app/PID.sock`, 0600); the state is updated
  only when it changes, so the window stays idle. Unsaved text is never
  sent (autosave keeps the note on disk current); the state says whether
  the note had unsaved changes. A note that is not on the target opens
  nothing; the scratchpad keeps its own note.
- Tests: a unit round trip, and the X11 test dumps a window over the socket
  and starts a second window from that state.
- Release binary 4,847,752 to 4,922,208 bytes; first frame, memory and idle
  CPU unchanged (20 to 21 ms, about 14.3 MB, 0 ticks in 3 s).

## 1.0.0 (2026-11-22): Rewritten in Rust, 12 times faster to open

NIRUNOTE is now one small static Rust program that draws its own X11 window
(x11rb and a software canvas, like NIRUFM and NIRUTERM). Python, PySide6 and
Qt are no longer needed.

- First frame after 20 to 28 ms instead of about 290 ms; 11 to 14 MB of
  memory instead of 86 MB; no timers while idle (the caret no longer blinks).
- Every feature, key and command-line option of 0.7.1 is kept: editing with
  Markdown highlighting, list and quote continuation, find and replace, the
  outline, Go to heading, Quick Open, the command palette, recent files,
  focus mode, floating, writing widths, themes with Follow NIRUX, spelling
  with Hunspell, crash recovery with Restore, Discard and Compare, atomic
  saves that keep line endings and BOM, the external-change prompt, the
  read-only viewer with `--heading`, the scratchpad and file drops.
- The Markdown renderer is a port of 0.7's: on the NIRUX manual and the
  suite's READMEs it produces exactly the same HTML. The Preview is laid out
  by NIRUNOTE itself (no Qt text engine): text can be selected, copied and
  searched, `Tab` moves between links and `Enter` follows one.
- Same files: `~/.config/NIRU/NIRUNOTE.conf` (read and written in Qt's
  format, merged like QSettings), recovery snapshots, the scratchpad note
  and the dictionaries.
- Images in the Preview: PNG, JPEG (with EXIF orientation), GIF, WebP and
  SVG; remote images are fetched with `curl` (or `wget`), still at most
  8 MB and 10 s.
- Dialogs, menus and the Open/Save chooser are drawn inside the window and
  work from the keyboard; `F10` opens the menu and `Shift+F10` the context
  menu. The find bar's controls are reachable with `Tab`.
- Fixed: toggling a checkbox (`Ctrl+Shift+X`) on any line but the first
  joined that line to the one above.
- Fixed: `Enter` on a task item (`- [x] done`) continues with a new empty
  task (`- [ ] `) as intended, not a plain bullet.
- The installer downloads the prebuilt static binary of the release and
  verifies it against `SHA256SUMS` (`--build` builds it locally). It removes
  a 0.x installation's Python releases and keeps settings, notes, recovery
  data and dictionaries. `./uninstall.sh --purge` also removes those.
- Not carried over: Qt's accessibility names (no screen-reader support in
  the custom-drawn window).

## 0.7.1 (2026-11-10): Headings stay in view while images load

- Opening at a heading (`--heading`, a link or the outline) keeps that heading
  at the top when remote images above it finish loading and change the page
  height.

## 0.7.0 (2026-11-10): A complete Preview and a read-only viewer

- New Markdown renderer for the Preview (no new dependency): CommonMark block
  structure (nested lists and quotes, loose and tight lists, ordered start
  numbers, setext headings, indented code, link reference definitions,
  entities, escapes, hard breaks) plus GitHub tables with alignment, task
  lists, strikethrough, autolinks, footnotes and alerts (`> [!NOTE]` and
  friends). Headings get GitHub-style anchors.
- Fenced code is highlighted with one cheap regex pass per block for common
  languages; colours come from the theme (Follow NIRUX uses the terminal
  palette). Very large documents skip it to save memory.
- Images: local files are decoded at most at the page width (32 MB limit);
  http(s) images are fetched in the background only while the Preview shows
  them (8 MB, 10 s limit). Preferences: "Remote images in Preview". Missing
  images show their alt text. SVG works when QtSvg is installed.
- Links: `#anchors` scroll, relative Markdown links open in the same window,
  `Alt+Left` goes back. javascript:, data: and file: links stay blocked.
- Long lines, long URLs and wide tables wrap instead of widening the page.
- `--read-only`: a viewer that starts in the Preview, shows a READ ONLY badge
  and "Viewer (read-only)", and cannot edit, save or write recovery or
  recent-file state. Changes on disk reload at once.
- `--heading TEXT` opens at a heading (title, part of it, or anchor slug);
  `--preview` starts in the Preview; `--help` lists the options.
- Find works in the Preview; `F3` / `Shift+F3`; `Esc` closes the find bar.
  The outline and Go to heading jump inside the Preview.
- `Ctrl`+wheel zooms the Preview as well.
- Lighter: the Preview is not rendered again when nothing changed; zooming
  re-lays out without re-rendering; the source highlighter caches its formats
  and, in the viewer, runs only when the source is shown; word counts on big
  documents wait for a pause in typing. Startup on a 1.9 MB file: 1.8 s to
  0.85 s.
- Formatting shortcuts no longer change the hidden source while the Preview
  is shown.

## 0.6.1 — 2026-11-07 — Installer for fresh systems

- `./install.sh --yes`, `NIRUNOTE_ASSUME_YES=1` or `NIRUX_ASSUME_YES=1` installs missing packages without a prompt (unattended `nirux extras install`).
- Void Linux dependencies through `xbps-install`.
- A repeated same-version install replaces the old `.previous` backup instead of refusing.

## 0.4.6 — 2026-10-10 — Robust Qt smoke tests

- Remove invalid offscreen initial-focus assumption.
- Ensure modal dialog closes on test failures to avoid installer timeouts.
- Keep keyboard action checks and safe Cancel behavior unchanged.

## 0.4.5 — 2026-10-10 — Cross-distribution GUI validation

- Remove the optional PySide6.QtTest dependency from installation smoke tests.
- Use native Qt key events to test Enter, Return, Space, Tab and Escape.
- Preserve the existing 0.4.4 dialog and theme behavior.

## 0.4.4 — 2026-10-10 — Keyboard accessibility

- Restore auto-default button behavior for keyboard activation of the unsaved changes dialog.
- Keep Cancel as initial default and Escape action; neutral theme styling unchanged.
- Add keyboard regression coverage for Enter, Space, Tab and Escape.

## 0.4.3 — 2026-10-10 — Dialog reliability

- Explicit unsaved-changes dialog outcomes across Qt platform styles; Escape cancels.
- Dialog buttons inherit the selected NIRUNOTE theme without native destructive-button coloring.

## 0.4.2 — 2026-10-08 — CI and release hardening

- Fixed Qt CI dependencies and pinned Ubuntu runner to 24.04.
- Updated GitHub Actions checkout/setup-python versions to avoid Node.js 20 deprecation.
- Added release preflight for version consistency and trailing whitespace.
- Added guarded GitHub Release packaging from the exact CI-tested commit.
- Kept existing editing behavior, install paths, and user data unchanged.

## 0.4.1 — GitHub publishing and preview regression tests

- Publish from a fresh clone of existing GitHub `main`, preserving remote history and avoiding unrelated local repositories.
- Stop safely if remote changes during publishing; never force-push.
- Added long-document Preview scroll-range and stable-refresh GUI regression checks.
- Kept existing application features, installation layout and user data handling unchanged.

# Changelog

## 1.3.0 (2026-12-12): Nirufont

- **Nirufont is the default font**: the editor and code use Nirufont Mono,
  the Preview's prose Nirufont Sans (NIRUX installs both). The earlier
  fonts remain the fallback: without Nirufont, fontconfig's `monospace` and
  `sans-serif` (then DejaVu) are used exactly as before.
- Nirufont Sans has no italic, so italic prose in its family is slanted by
  NIRUNOTE (a synthetic oblique); a family with a real italic, such as the
  fallback fonts, still uses it.
- The font paths remembered in `~/.cache/nirunote/fonts` are asked for again
  when fontconfig's caches are newer, so a font installed after NIRUNOTE
  first ran (Nirufont after an update) is picked up at the next start.
- **Icons from Nirufont**: the alert titles (Note, Tip, Important, Warning,
  Caution), task list boxes, the placeholder of an image that cannot be
  shown, the number spin box arrows in Preferences and the find bar's
  previous, next and close buttons use Nirufont icons (`status-info`,
  `star`, `shield-warn`, `status-warning`, `status-error`, `checkbox-on`,
  `checkbox-off`, `file-image`, `caret-up`, `caret-down`, `arrow-up`,
  `arrow-down`, `close`). Where no font has the icon, the earlier symbol is
  drawn (ℹ ✦ ❢ ⚠ ⊘ ☑ ☐ ▣ ▴ ▾ ↑ ↓ ×), and text copied from the Preview
  always gets the earlier symbols.
- The Markdown golden fixture (`tests/fixtures/showcase.html`) changed on
  purpose: its alert and task glyphs are now the Nirufont codepoints.
- Needs NIRUKIT 0.11.0.

## 0.6.0 — 2026-11-05

- Fix: opening a file (command line, Open, Recent, Quick Open, scratchpad,
  external reload) no longer marks it modified. Root cause: highlighter
  rehighlights emit textChanged, and the spell timer re-armed itself in a
  loop.
- Recovery is written only when the text changed: 2 s after the last edit,
  at most every 10 s while typing; nothing while idle. A crash now shows
  Restore / Discard / Compare with file, time and size difference.
- Idle CPU: no timers while idle (0.5.0: about 13–20 % CPU in Xvfb).
- Dirty state follows QTextDocument.isModified(): Undo back to the saved
  text clears it; Replace All is one undoable edit.
- Readable spelling status ("Spelling: sv", "Spelling: off",
  "Spelling: unavailable (install hunspell-sv)"), clickable; system
  hunspell dictionaries are found too.
- Heading outline popup (Ctrl+Shift+O) with type-to-filter; Go to heading
  jumps correctly with wrapped lines.
- Fenced code blocks are highlighted in the editor (monospace, subtle
  background).
- Code: reformatted with ruff and split into modules; regression tests and a
  Python 3.12/3.13/3.14 CI matrix.

## 0.5.0 — 2026-10-28

- Extract the Markdown renderer and Hunspell dictionary into tested modules,
  keeping the app CLI, installer layout and editor behavior unchanged.
- Improve the status line with saved/modified state, NIRUX theme label and
  recovery notice; make Quick Open cancellable and give editor, preview,
  status and dialogs accessible names.
- Restrict Preview links to http, https and mailto, escape link attributes and
  validate anchor clicks before opening them externally.
- Move spell-dictionary probing, Quick Open scanning, recovery writes and large
  Preview rendering off the GUI thread, with cancellation-by-generation and
  explicit large-document load limits.
- Added conditional Follow NIRUX detection and live theme updates without
  changing the default on systems where NIRUX is absent.
- Centralized theme palette resolution; unknown theme names now fall back to
  dark without silently rewriting the saved preference.
## 0.4.0 — 2026-10-08

- Based on 0.3.11, retaining editor and Preview features.
- Hunspell batch checks run in a background worker; cached results update highlighting on the Qt thread.
- Save As restores the original document path/title on failed save.
- Installer retains the previous same-version release as `.previous` rather than silently deleting it.
- Added GitHub publication script, MIT license, ignore rules, release documentation and CI.
- Preview scrolling remains a mandatory on-device release verification; no claim of a GUI fix without testing.
