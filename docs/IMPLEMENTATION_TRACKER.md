# Implementation tracker (M19–M59)

Authoritative progress and handover record for `IMPROVEMENT_PLAN.md` (M19–M30), `IMPROVEMENT_PLAN_2.md` (M31–M35), `IMPROVEMENT_PLAN_3.md` (M36–M40), `IMPROVEMENT_PLAN_4.md` (M41–M48), `THEME_IMPLEMENTATION_PLAN.md` (M49), `IMPROVEMENT_PLAN_6.md` (M50–M55), and `IMPROVEMENT_PLAN_7.md` (M56–M59). Keep it in step with the repository; never mark work complete without the verification listed.

## Current state

- **Plan 7 (M56–M59, Tree and Raw modes for plist and XML): complete.** Approved with changes on 2026-12-25 (ADR-0027). M56 (read-only Tree), M57 (editing property lists), M58 (editing XML values and text) and M59 (binary property lists, read-only) were each accepted by the owner after a manual check on macOS on 2026-12-25, and merged through pull requests #40–#43. The owner's review of `8e397be` read 1,500 random binary property lists (214,339 rows) as Python's `plistlib` does, and 20,000 damaged ones gave no crash, hang or wrong value. Released in Nulis 0.7.0 on 2026-12-26 (pull request #44, tag `v0.7.0`). IPC protocol **52**. Details: the Plan 7 section below and `handover/M56_HANDOVER.md` to `handover/M59_HANDOVER.md`.
- **Current milestone:** M49 custom themes is complete and **released in Nulis 0.5.1** (2026-10-26, tag `v0.5.1`; the work merged to `main` on 2026-10-25 at `bcf62f4`, `feat/theme-customization` deleted): catalog write path, `theme.save`, Appearance panel, preview scoping, spec and handover, plus the two follow-ups below — readability reporting, and the removal of the **Apply theme colors** switch (IPC protocol **48**, from 47). The full boundary run over the follow-ups is CI's on this release, recorded in the Plan 5 section. Open: the manual checks in `archive/handover/M49_HANDOVER.md` (the owner's macOS check of the readability notice passed on 2026-10-25), Windows and Linux, and `brew audit --cask --online` on the bumped cask (the cask itself is at 0.5.1 with the published `.dmg` hash, `brew style` clean; the audit needs the local tap trusted, which is the owner's call on their machine). M48 complete (2026-10-24); Nulis 0.5.0. Plan 4 is complete on `main`. **To resume plan 4, read the "Plan 4" section below.** Plan 3 is complete and released in Nulis 0.4.0 (2026-10-23).
- **Plan 6 (M50–M55, repository health):** approved 2026-10-26. M50–M52 complete, merged fast-forward to `main` on 2026-10-26 (CI run 40337132995 green on `8297b51`, all 12 jobs); not yet released (planned as 0.5.3). IPC protocol **49**. M53 complete, merged fast-forward to `main` on 2026-10-26 (CI run 40347009648 green on `bc82ceb`, all 12 jobs): `editor.rs` 8,504 → 2,406 lines and `lib.rs` 6,298 → 1,560, code moves only, public API identical. M54 complete, merged fast-forward to `main` on 2026-10-26 (CI run 40351693489 green on `2b8cbcb`, all 12 jobs after GitHub's macOS runner shortage cancelled one and it was re-run): `App.tsx` 3,025 → 2,589 and `EditorViewport.tsx` 2,978 → 2,790 lines, 262 tests unchanged; the owner's smoke run passed (Export to PDF keeps writing the Markdown source, by the owner's choice). M55 complete, merged to `main` through pull request #11 on 2026-10-26 (fast-forward to `38e47bf`; all 14 checks green, including the new Signed-off commits and Documentation links jobs): docs archive, a 2 KB `WORK_STATE.md`, README 34.8 → 24.4 KB with `docs/INSTALL.md`, `CONTRIBUTING.md`, issue forms and a sign-off check; the owner's four decisions (vulnerability reporting on, README kept at 24 KB, merge by pull request, link check in CI) are recorded in `handover/M55_HANDOVER.md`. Released in Nulis 0.5.3 (2026-10-27, tag `v0.5.3` on `aebc3ba`; CI run 40360634929, release run 40365326411; notes: `release-notes/v0.5.3.md`; the cask pins the published `.dmg`). Details: the Plan 6 section below.
- **Unplanned fix (2026-10-27):** secondary windows (Settings, Find and Replace, Help, Lines Containing, Print Preview) opened about 1.5 s late on every system: the page's ready signal waited for an animation frame, which a hidden web view never runs. Fixed in `667dea1` with a regression test (CI run 40419841547 green); checked by the owner on macOS, Windows and Linux. Released in Nulis 0.5.4 (tag `v0.5.4`; notes: `release-notes/v0.5.4.md`).
- **Unplanned features and fixes (2026-10-27):** terminal right-click menu, grab pointer for dragging text, light-theme and editor fixes (branch `feat/drag-pointer-terminal-menu`, merged to `main` through pull request #12 and deleted), plus the word-wrap caret, GNOME Wayland minimum size and dependency updates already on `main`. Released in Nulis 0.6.0 (tag `v0.6.0`; notes: `release-notes/v0.6.0.md`).
- **Overall:** M19–M30 complete (M19–M29 in Nulis 0.2.0, M30 after it); plan 2: 5 of 5 milestones completed (M31–M35); plan 3: 5 of 5 completed (M36–M40, in Nulis 0.4.0); plan 4: 8 of 8 (M41–M48); plan 5: 1 of 1 complete (M49, manual app check pending); plan 6: 6 of 6 (M50–M55, in Nulis 0.5.3); plan 7: 4 of 4 (M56–M59, in Nulis 0.7.0)
- **Unplanned UI cleanup (2026-10-26):** branch `chore/flat-window-layout`, merged to `main` on 2026-10-26, released in Nulis 0.5.2 (2026-10-26, tag `v0.5.2`). Dropping the activity bar and the editor toolbar's symbols picker is committed at `fcae0e5`; and the same cleanup's toolbar labels (a word under every control, the **More** overflow control, and its **Customize Toolbar…** link into the Settings toolbar editor) are committed on top of it. Automated checks pass (typecheck, lint, Vitest 23 files and 227 tests, `frontend:build`); the macOS walkthrough ran on 2026-10-26 against the rebuilt `~/Desktop/Nulis.app` and passed all five scenarios, with two defects found and fixed (the **More** menu under the plugins panel, and the plugins panel ignoring Escape) — per-scenario results in `docs/archive/WORK_STATE_HISTORY.md`. On the same branch, the footer's **EDIT** / **READ ONLY** chip is now a state indicator, not a second toggle (the editor toolbar's mode button, **View ▸ Read-Only Mode**, the command palette, and **Ctrl/⌘ Shift L** remain the ways to switch); automated checks pass, and the owner's macOS manual acceptance on the rebuilt `~/Desktop/Nulis.app` passed on 2026-10-26. Open: the Windows and Linux checks. Details: the section below and `docs/archive/WORK_STATE_HISTORY.md`.
- **Integrated terminal UX (2026-10-26):** branch `feat/integrated-terminal-ux`, merged fast-forward to `main` on 2026-10-26 and deleted, released in Nulis 0.5.2 (tag `v0.5.2`; CI run 40315778439 green on `d39894c`, release run 40316439728 published the `.dmg`, the Windows installer, the `.deb`, the `.rpm` and `SHA256SUMS.txt`; `Casks/nulis.rb` pins the 0.5.2 `.dmg`), not a plan milestone — the owner's task spec (resizable panel, monospace font, visible functional cursor, appearance, shell interaction). The panel is resized by a divider with measured bounds (`terminalLayout.ts`: persisted height, keyboard steps, a window shrink pulled back inside the column), draws in the Appearance font through the editor's zoom with a line height tightened for a terminal, shows xterm's block cursor with the state the DOM focus reports (blinking when the grid has the keyboard, an outline when it does not, `cursorAccent` on the panel's ground so the glyph under the block reads), keeps the shell running across hide and reopen, and ends it only at the header's **×**. Automated checks pass on macOS: `npx tsc -b`, `npm run lint`, `npm run test` (26 files, 253 tests — 26 new: 7 in `terminalLayout.test.ts`, 9 in `TerminalPanel.test.tsx`, 6 in `App.test.tsx`, 4 in `adoptedStyles.test.ts`), and `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` (469 passed, 0 failed: the count is 468 plus one new test in `crates/nulis-terminal`, which spawns a real `/bin/sh` PTY, gets it to answer a command, resizes the live session from 40×10 to 90×24, gets a second answer on the same session, and closes it). The owner checked the dev build on macOS on 2026-10-26 and confirmed the font and the blinking cursor. The first packaged build then regressed on all three points: a proportional font, no cursor, and a divider that did nothing. The divider's height never reached the panel (fixed, and the tests now assert the panel's own height). The app's CSP (`style-src 'self'`) blocked xterm's runtime `<style>` elements and `style` attributes, which the Vite dev server does not apply. `adoptedStyles.ts` re-applies them through the CSSOM, and the CSP is unchanged. In headless Chrome under the exact CSP header, `.xterm-rows` computed to `Times` with a 0 px transparent cursor without the bridge, and to the monospace stack with a 7.8 px block cursor with it. A scripted native walkthrough is not reproducible in this environment: `screencapture` returns a black frame, and the `WKWebView` vends no accessibility tree. Open: the owner's native check of the rebuilt app (drag, long output, hide and reopen with the shell alive, narrow and wide windows), and the Windows and Linux checks. Details in `docs/archive/WORK_STATE_HISTORY.md`; user-facing wording in `docs/USER_GUIDE.md` ("Terminal").
- **Baseline before M19 (commit `66853e1`):** `cargo test -p nulis-core` 86 passed; desktop Vitest 11 files, 115 tests passed.

| Milestone | Status | Handover |
| --- | --- | --- |
| M19 Audit and foundation (+ Windows Settings window bug) | Completed (Windows/Linux runtime check pending) | `archive/handover/M19_HANDOVER.md` |
| M20 Core editing keys, line operations, editor context menu | Completed (manual and Windows/Linux checks pending) | `archive/handover/M20_HANDOVER.md` |
| M21 Find and Replace window | Completed (manual and Windows/Linux checks pending) | `archive/handover/M21_HANDOVER.md` |
| M22 Replace in Files | Completed (manual and Windows/Linux checks pending) | `archive/handover/M22_HANDOVER.md` |
| M23 External changes and Reload (user request) | Completed (manual and Windows/Linux checks pending) | `archive/handover/M23_HANDOVER.md` |
| M24 New application icon (user request) | Completed | `archive/handover/M24_HANDOVER.md` |
| M25 Format and transforms | Completed (manual and Windows/Linux checks pending) | `archive/handover/M25_HANDOVER.md` |
| M26 Search and navigation | Completed (manual and Windows/Linux checks pending) | `archive/handover/M26_HANDOVER.md` |
| M27 View features (split from "View and file") | Completed (manual and Windows/Linux checks pending) | `archive/handover/M27_HANDOVER.md` |
| M28 File conveniences (split from "View and file") | Completed (manual and Windows/Linux checks pending) | `archive/handover/M28_HANDOVER.md` |
| M29 Column and clipboard tools | Completed (manual and Windows/Linux checks pending) | `archive/handover/M29_HANDOVER.md` |
| M30 Integration and quality | Completed (manual screen-reader and Linux checks pending) | `archive/handover/M30_HANDOVER.md` |
| M31 Find window fits its content | Completed (checked on macOS; Windows/Linux pending) | `archive/handover/M31_M32_HANDOVER.md` |
| M32 Regular expressions and column search | Completed (checked on macOS; Windows/Linux pending) | `archive/handover/M31_M32_HANDOVER.md` |
| M33 Theme contrast | Completed (verified by the user on macOS; Windows/Linux pending) | this tracker, M33 section |
| M34 YAML and plist Validate | Completed (awaiting the user's check on macOS; Windows/Linux pending) | this tracker, M34 section |
| M35 CSV/TSV, YAML and plist highlighting | Completed (awaiting the user's check on macOS; Windows/Linux pending) | this tracker, M35 section |
| M36 Print spike and commands | Completed (print check passed on macOS; Windows/Linux pending) | `archive/handover/M36_HANDOVER.md` |
| M37 `nulis-print` layout and PDF export | Completed (checked in the app on macOS; Windows/Linux pending) | `archive/handover/M37_HANDOVER.md` |
| M38 Scope, large files, other views | Done; checked in the app on macOS 2026-10-22 | `archive/handover/M38_HANDOVER.md` |
| M39 Print window and Page Setup dialog | Complete (macOS checked 2026-10-22; Windows/Linux pending) | `archive/handover/M39_HANDOVER.md` |
| M40 Docs and release | Complete 2026-10-22 | `archive/handover/M40_HANDOVER.md` |
| M41 Language capabilities: audit and design | Completed 2026-10-23 (approved) | this tracker, "Plan 4" section |
| M42 Language catalog and capability contracts | Completed 2026-10-23 (checked in the app on macOS) | `archive/handover/M42_HANDOVER.md` |
| M43 First-party migration (tools, Markdown preview) | Completed 2026-10-23 (checked in the app on macOS) | `archive/handover/M43_HANDOVER.md` |
| M44 Core auto-indentation | Completed 2026-10-23 (checked in the app on macOS) | `archive/handover/M44_HANDOVER.md` |
| M45 Shared autocomplete | Completed 2026-10-23 (checked in the app on macOS) | `archive/handover/M45_HANDOVER.md` |
| M46 Expand bundled coverage | Completed 2026-10-23 (app check pending) | `archive/handover/M46_HANDOVER.md` |
| M47 Optional LSP | Completed 2026-10-24 (manual rust-analyzer check pending) | `archive/handover/M47_HANDOVER.md` |
| M48 External plugin readiness | Completed 2026-10-24 (manual app check pending) | `archive/handover/M48_HANDOVER.md` |
| M49 Custom themes | Completed 2026-10-25; released in Nulis 0.5.1 (2026-10-26) — manual app checks pending | `archive/handover/M49_HANDOVER.md` |

## Plan 7 (M56–M59) — Tree and Raw modes for plist and XML

Plan: `IMPROVEMENT_PLAN_7.md`; decision: ADR-0027 in `DECISIONS.md`. The owner approved it with eight changes on 2026-12-25, and they are folded into the plan. The text stays the only source of truth, and Tree is a view of one revision.

| Milestone | State |
| --- | --- |
| M56 Read-only tree for plist and XML | Accepted, 2026-12-25, branch `feat/structure-tree-m56` (pull request #40, CI green) |
| M57 Plist editing | Accepted by the owner after a manual check, 2026-12-25, branch `feat/plist-editing-m57`, pull request #41 |
| M58 XML editing | Accepted by the owner after a manual check, 2026-12-25; pull request #42 merged |
| M59 Binary plist, read-only Tree | Accepted by the owner after a manual check and review, 2026-12-25; pull request #43 merged |

### M56 — Read-only tree for plist and XML

**Scope (as delivered):**
- The `structure` capability: plist opens in Tree, XML in Raw.
- A flat, non-recursive index in `nulis-core/src/structure/`, with limits of 8 MiB, 1,000,000 rows, 1,000 levels, 500 rows a page and 2,000 filter matches.
- Six revision-checked read commands: `structure.state`, `.children`, `.locate`, `.filter`, `.resolve` and `.details`.
- A lazily built cache, current revision only, dropped on close. No lock is held while parsing, and the revision is checked again before caching.
- Windows-1252 offset mapping.
- `view.toggleStructureMode` (**View ▸ Tree View**). IPC 49 → 50.
- The session's optional `structureModes`, for explicit choices only.
- In the interface:
  - A virtualized `treegrid` with keyboard, filter, Copy Value and Copy Path, and Show in Raw.
  - Temporary Raw for every reveal path in plan §4.7, with requests delivered after the text editor mounts and held until its first viewport.
  - Commands that change raw text are off while Tree shows ("Switch to Raw") in native and in-app menus, the palette, the toolbar and shortcuts; Find Next and F3 from Tree repeat the last search.
  - Expanded rows found again by key or by certain position after a Raw edit; the rest collapse.
  - Per-document modes, so two panes switch together.
- Not in the plan: a pre-existing O(n²) in `format_tools::tokenize_xml` was fixed in its own commit before M56. Each text run and comment was searched to the end of the document, and Tree took 700 s on an 8 MiB plist before the fix; Validate and Beautify gain too.

**Result (2026-12-25, macOS, after the owner's M56 review):**
- `cargo fmt --all --check` and `cargo clippy --workspace --all-targets --locked -- -D warnings`: clean.
- `cargo test --workspace --locked`: 499 passed, 0 failed, 2 ignored (the measurements).
- `npm run lint` and `npm run typecheck`: clean.
- Vitest: desktop 31 files, 310 tests (285 before M56); SDK 1 file, 2 tests.
- `frontend:build`: green, with Vite's existing chunk-size warning.
- Link check: 0 broken links.
- Measurements, release build, building the tree (rows now 52 bytes with `u32` spans; plist validated and indexed in one tokenizer pass):
  - 7.94 MiB plist, 265,532 rows: 42–43 ms; peak footprint 14.1 → 97.7 MB.
  - 7.94 MiB XML, 553,742 rows: 38–39 ms; peak 14.8 → 113.3 MB.
  - 989,001 rows: 22–24 ms; peak 10.4 → 120.5 MB.
  - The plist index keeps 14.9 MB of tables plus its text.
- No change to document bytes, revision or dirty state (tested in the core and in Vitest).
- Manual check: the owner tested the build by hand on macOS (large, over-limit, deep, broken and edge-case samples) and accepted M56 on 2026-12-25.
- Stale tree fix (review of pull request #40): a reload now continues the revision; an encoding change or a tree-kind change starts a new revision; the cached tree is keyed by revision, kind and encoding and is cached only under the sessions lock; Tree reads again on encoding and language changes; one ellipsis. Rust 505 passed; Vitest desktop 314. See "Stale tree fix" in the handover.
- Open: Windows and Linux by hand, screen readers.

Details: `handover/M56_HANDOVER.md`.

### M57 — Plist editing

**Scope (as delivered):**
- `apply_splices` (`editor/splices.rs`): one undo step for several byte ranges, with bookmarks, navigation and the caret handled once; refusals change nothing. `replace_range` calls it.
- `structure.edit` for property lists:
  - key, value (Data as Base64 or hex), type change (asks before losing data), add, delete, duplicate, move;
  - comments by plan §4.12; the neighbor's indentation and the document's line ending;
  - checked by building the edited text's index before applying; Windows-1252 encoding respected;
  - refused in the core for read-only documents, other kinds, a stale revision and while a macro records.
- Row moves kept in the core and followed by `structure.resolve` with `fromRevision`, so every pane keeps its rows through edits, undo and redo. IPC 50 → 51.
- Interface: `StructureCellEditor.tsx` (Enter, F2, Escape, Tab), the row menu's edit actions and keys, a confirmation dialog, and refusals in the status bar. Edits go through `upsertDocument`, so they are checkpointed.

**Result (2026-12-25, macOS):**
- `cargo fmt --all --check` and `cargo clippy --workspace --all-targets --locked -- -D warnings`: clean.
- `cargo test --workspace --locked`: 534 passed, 0 failed, 3 ignored (the measurements), after the rebase onto the M56 stale-tree fix and the owner's two M57 reviews.
- `npm run lint` and `npm run typecheck`: clean.
- Vitest: desktop 32 files, 355 tests; SDK 1 file, 2 tests.
- Tree no longer jumps to the first row after an edit (owner's report on `107b367`): a page being read is shared with a second caller, and a refresh reads the new revision into a store of its own while the old rows stay on show, then switches once, keeping the top row in place on screen.
- Second review fixes (`8f08ebf`): the cell editor works under StrictMode; keys are ignored while an input method composes; empty hex is empty Data; a value holding a lone CR is offered in Raw instead of the cell; a duplicated key follows the document's line ending.
- Review fixes (owner's review of `d7d9360`): multi-line strings and keys keep their line breaks (textarea, Shift+Enter, line breaks written with the document's line ending and read as XML does, a lone CR as `&#13;`); the hex switch accepts only complete pairs; characters XML does not allow are refused in edits and reported by Validate, raw or as references; a refused value keeps the cell open with the reason; an unfinished edit is never saved by a re-read, scrolling or closing.
- Carried from the M56 fix: reload then edit; edits prepared before a reload, encoding change or View As refused; row moves forgotten on all three; long values edited from their full text; confirming a value unchanged makes no edit, however it is written. See the M57 handover.
- `frontend:build`: green, with Vite's existing chunk-size warning.
- Link check: 0 broken links.
- Tests: exact bytes, one undo and one redo for every kind of edit; 500 fixed-seed random edits that stay valid and undo to the original bytes; every refusal leaves text, revision, history and the unsaved mark alone; every comment position; Windows-1252 text before the value; two panes through add, delete, duplicate, move, undo and redo; a Tree edit checkpointed.
- Measurement, release build: one edit on the 7.94 MiB plist, from the request to the updated row read again, takes 43–45 ms (all of it the edit). Peak footprint is 180.7–180.9 MB, against 96.1 MB without the edit. The IPC and rendering share is not measured.
- Build for the manual check: `~/Desktop/Nulis.app` (0.6.0), signature verified.
- Open: the owner's manual check; Windows and Linux; screen readers.

Details: `handover/M57_HANDOVER.md`.


### M58 — XML editing

**Scope (as delivered):**
- `structure.edit` for XML: `setValue` of an attribute's value, or of the text of an element that holds only text; every other edit refused. Planner in `structure/edit/xml.rs`.
- Only the changed characters are rewritten (`read_units` reads values as XML does and keeps each character's raw span): attributes keep their quote character and escape only `&`, `<` and that quote, plus new tabs and line breaks as `&#9;`/`&#10;`; raw ones and references the user did not touch stay. Text keeps the spaces and line breaks around it; `xml:space="preserve"` respected; `>` escaped only after `]]`.
- CDATA, mixed content, custom entities, comments, instructions, the DOCTYPE and `<name/>` stay read-only; the interface explains why and offers Show in Raw.
- Row display: XML text trimmed of XML white space only; attribute values shown as parsers read them.

**Result (2026-12-25, macOS):**
- fmt, clippy (`-D warnings`): clean. `cargo test --workspace --locked`: 541 passed, 0 failed, 4 ignored. Lint and typecheck clean. Vitest: desktop 32 files, 358 tests; SDK 2. Frontend build green. Links: 0 broken.
- Tests: exact bytes, one undo and one redo for attributes and text in both quote characters, with and without `xml:space="preserve"`, CRLF; refusals change nothing; 2 × 300 fixed-seed random edits change only the row's bytes, stay well-formed, read back as typed and undo to the original bytes (30 more seeds tried; two deliberate planner bugs caught).
- Measurement, release build: one XML edit on the 7.94 MiB sample, to the updated row read again, 40–41 ms; peak footprint 195.6–197.4 MB.
- Build for the manual check: `~/Desktop/Nulis.app` (0.6.0).
- Open: Windows and Linux by hand; screen readers.

**Review of `7cb878d` (2026-12-25):** decisions and display changes accepted. Fixed, each with a test that failed first: kept characters joined into `]]>` (only that `>` becomes `&gt;`), and a raw CR joined to a raw LF in files with mixed line endings (a CR is added so both line breaks count). New: the planner reads the edited value back before applying and refuses if it differs from what was typed; namespace declarations XML Namespaces forbids (an empty `xmlns:prefix`, reserved names) are refused. Tests for namespaced attributes and Windows-1252 XML. The random test runs four fixtures (CRLF, LF + BOM, mixed line endings, Windows-1252), four seeds each, 1,000 steps. 23,191 applied random edits read back with Python's expat: 0 problems. `cargo test --workspace`: 547 passed. One edit: 41–42 ms.

**Manual check (owner, 2026-12-25):** build `7c9778a` tested by hand on macOS and works; namespace refusal accepted. **M58 accepted.**

### M59 — Binary plist, read-only Tree

**Scope (as delivered):**
- `structure/bplist.rs`: a `bplist00` reader that treats every byte as untrusted (trailer, offset table, offsets, lengths, counts and references checked with checked arithmetic before any allocation sized by the file), detects cycles on the current path, counts shared objects once for each place against the 1,000,000-row limit, and keeps 1,000 levels and 8 MiB. Every type: UTF-16 strings with emoji, dates before 1970 and with fractions (rounded as `plistlib`), integers of every size (8 bytes and more signed, up to 128 bytes exact), UIDs, null. An unknown type or version is an error that names it.
- The Tree is read-only: Copy Value, Copy Path and the filter work; edits are refused in the core. "Show in Raw" is "Show in Hex", at the object's offset; the switch is **Tree | Hex**. `summary()` gives a binary property list only the structure capability (`bplist`, Tree), so no text tool is offered.
- A damaged file opens in Hex at the problem, with the reason in the status bar.
- Session (§4.6, change 8): `viewModes` keeps `hex` for older versions; Hex chosen over Tree is saved in `structureModes` as `raw`; one tested function (`documentDisplay.ts`) decides the display.
- IPC protocol 52: `StructureKind` gains `bplist`; `StructureRowKind` gains `uid` and `null`.

**Result (2026-12-25, macOS):**
- fmt, clippy (`-D warnings`), MSRV check: clean. `cargo test --workspace --locked`: 562 passed, 0 failed, 4 ignored. Lint and typecheck clean. Vitest: desktop 33 files, 366 tests; SDK 2. Frontend and app build green. Links: 0 broken.
- The reader's tests were written after it; three deliberate reader bugs were each caught. 80 generated files (20 written by `plutil`), 5,181 rows, read as `plistlib` reads them; locally 4,000 files and 273,554 rows. Fuzzing: 1,706,471 inputs in 10 minutes, clean.
- Measurement, release build: 7.94 MiB, 648,250 rows built in 40–42 ms, peak footprint 74.6–77.1 MB; 8,063 bytes expanding to 999,001 rows, 28–52 ms, 68.5 MB.
- Build for the manual check: `~/Desktop/Nulis.app` (0.6.0).
- Open: Windows and Linux by hand; screen readers. Details: `handover/M59_HANDOVER.md`.

**Review of `8e397be` (owner, 2026-12-25):** 1,500 random binary property lists (214,339 rows) match Python's `plistlib`; 20,000 damaged ones gave no crash, hang or wrong value. **M59 accepted; plan 7 complete.**

**Manual check (owner, 2026-12-25):** build `e630dde` tested by hand on macOS with 18 binary property lists (4 valid, 7 damaged, 7 hostile): the valid ones show the right tree; every damaged and hostile one opens in Hex without a crash or freeze.

## Plan 6 (M50–M55) — repository health

Plan: `IMPROVEMENT_PLAN_6.md`, from the 2026-10-26 repository review. Owner's answers are in its §5: delete `tmp/`, Node 24, keep the MSRV, remote Markdown images default to `ask`, DCO sign-off.

| Milestone | State |
| --- | --- |
| M50 Repository hygiene | Complete, 2026-10-26, branch `chore/repo-health` |
| M51 Toolchain and dependency maintenance | Complete, 2026-10-26, branch `chore/repo-health` |
| M52 Markdown preview privacy | Complete and accepted on macOS by the owner, 2026-10-26, branch `chore/repo-health` |
| M53 Split the core's largest files | Complete, 2026-10-26, merged to `main` |
| M54 Split the largest UI files | Complete, 2026-10-26, merged to `main`; owner's smoke run passed |
| M55 Documentation and contributor on-ramp | Complete, 2026-10-26, merged to `main` (PR #11) |

### M50 — Repository hygiene

**Scope (as delivered):** the workspace `repository` is `https://github.com/suhermanme/nulis` (was `https://example.invalid/nulis`), and all 19 member crates now inherit it with `repository.workspace = true`; before this, none did, so no package carried a repository at all. The out-of-workspace fuzz crate (`publish = false`) is unchanged. `tmp/` (30 untracked scratch probes and screenshots, referenced by no tracked file) was deleted and added to `.gitignore`. README: the `git clone <repository-url>` placeholder now names the real URL, and "Get the dependencies" notes that `target/` grows past 10 GB and `cargo clean` reclaims it.

**Result (2026-10-26):** `cargo metadata --no-deps` reports the GitHub URL for all 19 packages; `cargo fmt --all --check` clean; `cargo check --workspace --locked` clean with `Cargo.lock` unchanged. No code changed. Details: `handover/M50_HANDOVER.md`.

### M51 — Toolchain and dependency maintenance

**Scope (as delivered):** the build runs on Node 24, named once in a new `.nvmrc` that every `setup-node` step reads (`node-version-file`); `engines` is `node >=24`, `npm >=11`, mirrored in the lock. The Node 20 deprecation warning on every CI run (*actions/checkout@v4, actions/setup-node@v4 … forced to run on Node.js 24*) came from the actions' runtime, so every action moved to a Node 24 major: `checkout` v7, `setup-node` v7, `upload-artifact` v7, `download-artifact` v8 (downloads by pattern, so v5's by-ID path change does not apply; v8 now fails on a digest mismatch), `action-gh-release` v3. `rust-version` was 1.82 but 1.82 cannot parse the locked `cssparser-macros` manifest; Tauri 2.12 and `tree-sitter-language` declare 1.90, and the workspace checks clean on 1.90, so `rust-version` is now 1.90 (ADR-0026) and a new CI job, **Rust minimum version**, checks the workspace with the toolchain `Cargo.toml` names. The higher floor enabled clippy's `manual_is_multiple_of`, fixed at `nulis-large-file/src/line_index.rs:218` and `nulis-core/src/editor/print_export.rs:836` (divisors are never zero; the stride is rejected at construction). `.github/dependabot.yml` opens weekly grouped PRs for cargo, npm and GitHub Actions. README prerequisites: Rust 1.90, Node 24, npm 11. The self-hosting test lists `.nvmrc` as plain text by nature.

**Result (2026-10-26, macOS):** `cargo +1.90 check --workspace --all-targets --locked` clean; `cargo fmt --all --check` and `cargo clippy --workspace --all-targets --locked -D warnings` clean; `cargo test --workspace` 469 passed, 0 failed; `npm run lint`, `npm run typecheck` clean; Vitest 26 files / 253 tests and 1 file / 2 tests passed. Run on local Node 26: fetching a Node 24 binary through `npx` was refused by the sandbox, so Node 24 itself is first exercised by CI. **CI:** run 40333623610 (manual dispatch on `chore/repo-health`, `fffd3f3`) passed all 12 jobs, including the new Rust minimum version job and every bundle install-and-start check, with no Node 20 deprecation annotation. Details: `handover/M51_HANDOVER.md`.

### M52 — Markdown preview privacy

**Scope (as delivered):** new setting `markdown.preview.remoteImages` = `block` | `ask` | `allow`, default `ask` (owner, plan §5 Q4). The preview never creates an `<img>` for an `https:` source unless the policy is `allow` or the reader pressed **Load remote images** for that document; it renders a placeholder naming the host instead. Approval is per document ID (IDs are never reused, so it ends with the document) and is shared by every pane showing that document. Plain `http:` images are blocked under every policy, and `http:` left the CSP's `img-src` (a desktop test enforces it). Print Preview and Page Setup follow the editor: `open_print_window`'s Markdown request carries `remoteImages` (`#[serde(default)]`, absent = no) and the print window renders `allow` or `block` with no button. The core rejects any other value in `settings.json`. Settings ▸ Editor ▸ Markdown preview ▸ Remote images; the key is written only when changed. IPC protocol 48 → 49 (the print DTOs). Docs: `USER_GUIDE.md` (Markdown preview, also the Help window), `SECURITY.md`, `settings.schema.json`.

**Result (2026-10-26, macOS):** fmt and clippy `-D warnings` clean; `cargo test --workspace` 471 passed, 0 failed (+2: remote image policies accepted; CSP never loads images over `http:`; the print-content test now also covers `remoteImages`, and malformed-values covers two bad policies); lint and typecheck clean; Vitest desktop 26 files / 261 tests (+8), SDK 2; `frontend:build` green. Owner's macOS check passed on the second build (`8297b51`, after a fix: a remote image that fails to load now says so instead of leaving a gap); Windows and Linux not checked. Not done: an App-level test of the print request (the decision helper and the print window are tested separately). Details: `handover/M52_HANDOVER.md`.

## Plan 5 (M49) — custom themes

Plan: `THEME_IMPLEMENTATION_PLAN.md`. Spec: `THEME_SPEC.md` ("Custom themes"). Statuses: Not Started, In Progress, Blocked, Completed.

1. Read the plan's Findings and Milestones sections, then the "Custom themes" part of the spec. The plan is
   complete, so this resumes nothing: work landed on `feat/theme-customization`, merged fast-forward to
   `main` at `bcf62f4` (2026-10-25), and the branch is deleted. Further theme changes go on `main`, with an
   update to `docs/archive/handover/M49_HANDOVER.md` and here.
2. M49 is the whole feature: the catalog write path in `nulis-theme`, the `theme.save` command (introduced
   at IPC 47, now 48) in `nulis-core`, the Appearance panel in `SettingsWindow.tsx` (Duplicate, color
   fields, the store button, Revert, Remove Selected, and the readability marker), preview scoping in
   `styles.css`, and the lifecycle tests.
3. Checks at the boundary: `cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets`; `cargo test --workspace`; `npm run test --prefix apps/desktop`; `npm run typecheck --prefix apps/desktop`; `npm run lint --prefix apps/desktop`; `npm run frontend:build --prefix apps/desktop`.

**Boundary checks (2026-10-25, the M49 commit):** `cargo fmt --all -- --check` clean; `cargo clippy --workspace --all-targets -- -D warnings` clean; `cargo test --workspace` green — 46 result lines, 0 failures, among them `nulis-core` 200, `nulis-theme` 16 (incl. `saves_creates_then_edits_a_user_theme_across_a_restart`), `nulis-syntax` `self_hosting` 2, `nulis-desktop-lib` 9, `nulis-automation` 15. Desktop Vitest 23 files / 220 tests passed; `typecheck` and `lint` clean; `frontend:build` built.

**Follow-up (2026-10-25) — readability feedback.** Manual acceptance found a color that saved and did not paint: the four floored tokens (`editor.selection`, `ui.mutedText`, `ui.icon`, `ui.iconDisabled`) are strengthened on load, and a pick below a floor gave no sign of it. The reporting path is now: `ensure_readable` returns what it changed (`crates/nulis-theme/src/contrast.rs:165`), the read-only `theme.readable` (IPC 47, additive, Settings-allowed, not a mutation) answers for an unsaved draft, the Appearance panel marks each color it will paint and previews the floors-applied palette with a sample selection, and `docs/USER_GUIDE.md` has a "Theme colors and readability" section the Help window renders. Checks run: `cargo test -p nulis-theme` and `-p nulis-core` (one new test each), `npx vitest run src/App.test.tsx -t "theme"` (10 passed), `commands`/`contracts`/`preferences` parity tests, `tsc -b` clean. Manual check on the owner's display passed the same day from the `~/Desktop/Nulis.app` build (22:56): the panel shows the notice while picking. The full boundary run (fmt, clippy `-D warnings`, workspace tests, desktop Vitest, lint, `frontend:build`) ran as CI on `1b929ef` and is green; see the boundary-run paragraph below and `archive/handover/M49_HANDOVER.md`.

**Boundary run (CI, 2026-10-26) — green, closed.** The sweep the two follow-ups deferred ran as CI on
`main`. Run 40215756053 on `d5f851e` failed exactly two jobs and passed everything else: Rust formatting
flagged three long statements the follow-up tests added, and the frontend job's `eslint --max-warnings 0`
flagged an import `preferences.test.ts` stopped using when the switch was removed. `1b929ef` fixes both —
rustfmt reflowed the statements with no assertion changed, and the unused import is deleted. Run
40216554644 on `1b929ef` is green: formatting, Clippy `-D warnings` and the Rust tests on macOS, Windows
and Linux, desktop lint, typecheck, Vitest and `frontend:build`, all four bundles built, installed and
started, document fuzzing, the large-file benchmark, and the dependency advisories. The full sweep the
handover recorded as pending is now closed.

**Release (2026-10-26) — Nulis 0.5.1.** Version 0.5.1 in `Cargo.toml`, `Cargo.lock`, `package.json`, `apps/desktop/package.json`, and `apps/desktop/src-tauri/tauri.conf.json`; notes in `docs/release-notes/v0.5.1.md`. The tag `v0.5.1` runs the release workflow, which builds the universal macOS `.dmg`, the Windows installer, and the `.deb`/`.rpm`, installs and starts each, writes `SHA256SUMS.txt`, and publishes the GitHub release with these notes as its body. The full boundary run the two follow-ups deferred was CI's, on `1b929ef`; its results are in the paragraph above.
Release run 40217132454 on the tag passed all five jobs — the version/notes check, the universal macOS `.dmg`,
the Windows installer, the `.deb` and `.rpm` (each installed and started), and publishing — and the release
carries `Nulis_0.5.1_universal.dmg` (`855d621b…`), `Nulis_0.5.1_x64-setup.exe`, `Nulis_0.5.1_amd64.deb`,
`Nulis-0.5.1-1.x86_64.rpm`, and `SHA256SUMS.txt`. `Casks/nulis.rb` now points at that `.dmg` with its
`SHA256SUMS.txt` hash; `brew style` is clean, and `brew audit --cask --online` against a local tap needs the
tap trusted on the machine running it.

**Follow-up (2026-10-25) — the "Apply theme colors" switch is removed.** Manual acceptance asked what the checkbox does when **Apply** is beside it; the answer was that it gated *which surfaces* follow the applied theme (the editor always repaints; the switch decided whether the theme's colors also export onto every window's root), which the owner called confusing UI and asked to remove. Applying a theme now always paints the editor and every Nulis window, `data-custom="true"` marks a user theme, and built-ins keep their own chrome. `applyUiTheme` is gone from the frontend appearance DTO — so IPC protocol 47 → 48, in `crates/nulis-core/src/lib.rs` and `apps/desktop/src/contracts.ts` together — and `nulis-settings` keeps it as a `#[serde(default)]` compatibility field, because `deny_unknown_fields` would otherwise refuse documents the older builds wrote; the stored value decides nothing, and the field is skipped when off so the documents this build writes load on a build that predates the switch. Checks run: `tsc -b` clean, `npx vitest run src/preferences.test.ts` (5) and `src/App.test.tsx` (88, the two window-theme tests rewritten for the new behavior), `cargo test -p nulis-settings` (8) and `-p nulis-core` (203, incl. the rewritten appearance-compatibility tests); the full boundary run above ran as CI on `1b929ef` and is green.

`self_hosting` walks every file under the repository root, so scratch trees (linked worktrees, fuzz corpora, downloads) must live outside it. The M49/M45 scratch worktree now lives at `../nulis-scratch-vbase`; `git worktree list` shows it registered.


## Unplanned UI cleanup (2026-10-26, `chore/flat-window-layout`)

Not a plan milestone: window and toolbar wording, merged to `main` on 2026-10-26, not released. It follows the owner's standing complaint that the window spends width on controls that say nothing.

**Committed (`fcae0e5`).** The **activity bar** — a 68 px rail holding only **Files** — is gone, so the workbench grid is `sidebar | editor` and the sidebar resizer measures from the window's left edge; the toolbar caption, the View menu, and the sidebar's accessible name all read **Files**. The editor toolbar's **symbols** picker (a `<select>` only JSON ever filled) is removed; the syntax snapshot keeps carrying `symbols`, so no IPC payload, engine code, or syntax budget moved. `USER_GUIDE.md`, `ARCHITECTURE.md`, and `FEATURE_PARITY.md` follow it, with the parity line noting that symbols are now produced and carried with no way to jump to one.

**The toolbar labels** (committed with this cleanup). The bar measures its own controls (a hidden twin in `.toolbar-measure`) and spends the measured room, essentials first, keeping space for the overflow control; what leaves is the non-essential tail (the `file.*` commands and **Settings** are last). `LABELED_ITEM_WIDTH` (60 px) is only the pre-measurement fallback, and the measurement confirms it: 54 px control plus a 6 px gap is a 60 px pitch. Every control shows its word under the icon; `.icon-button.captioned` sizes to that word (`min-width: 54px`, `max-width: 78px`, 44 px tall, 9 px caption) inside the fixed 54 px titlebar row. The overflow control reads **More** with a chevron (`chevronRight`, the only new glyph in `icons.tsx`), and each menu row names its control: the word visible, the tooltip carrying `title — caption` and the shortcut, the shortcut also as a `<kbd>`. **Customize Toolbar…** at the bottom of that menu writes the Settings section key and opens Settings on **Menus & Toolbar** (an already-open Settings window keeps its page). No "Remove from Toolbar…" entry: the Settings editor already does per-row removal, reorder, and the add list.

**The status bar mode chip** (same branch). The footer **EDIT** / **READ ONLY** chip and the editor toolbar's mode button were one `editor.toggleReadOnly` command wired twice; the chip is now a state indicator like a vim mode line — same icon, same colors, a `<span>` whose tooltip names the mode and every route that switches it, `cursor: default`, no focus outline — with all switch routes kept (the strip button, **View ▸ Read-Only Mode**, the palette, **Ctrl/⌘ Shift L**). `App.test.tsx` asserts the chip is a `SPAN`, that no mode button exists in the footer in either mode, and that the tab lock and the status messages follow the strip button.

**Checks.** `tsc -b`, `eslint --max-warnings 0`, Vitest 23 files / 227 tests (`Toolbar.test.tsx` re-measured at 60 px widths plus a new test for the **More** control, its row tooltips, and `onCustomize`; `PluginPanel.test.tsx` on Escape; `App.test.tsx` on the whole-number sidebar width and on the mode chip indicator — the chip block was rewritten inside the existing status-bar test, so the count stayed 227), `npm run frontend:build`, and for the chip `npm run build` including the `Nulis.app` bundle, all on macOS; no Rust change.

**The macOS walkthrough (2026-10-26).** Run on the rebuilt `~/Desktop/Nulis.app` plus the dev server in headless Chrome over CDP; per-scenario results and the numbers they measured are in `docs/archive/WORK_STATE_HISTORY.md`. All five scenarios pass. The 60 px pitch and the 44 px captioned button are confirmed by measurement, not by eye. Two runtime defects found and fixed: the **More** menu drew behind the plugins panel (`z-index` 50 against the panel's 120) so its rows were unclickable while the panel was open, and the plugins panel — an `aria-modal` dialog — ignored Escape. The compare tooltip the test asserts (`Compare Documents — Compare (Ctrl+Shift+C)`) is test data only; the app's compare control lives in the tab strip with no caption, title, or shortcut.

The status bar mode chip is the owner's manual acceptance, not a scripted run: they tested the rebuilt `~/Desktop/Nulis.app` by hand on 2026-10-26 and confirmed the implementation. My own scripted check of the chip did not reach a conclusion — the `WKWebView` vends no accessibility tree, so scripted native interaction is pixel clicks plus 2x captures, and the live window moved to a new frame mid-measurement, invalidating the derived coordinates; one follow-up check's claims were discarded as uncorroborated (its cited evidence file does not exist). That result rests on the owner's run and the jsdom tests. Open: the Windows and Linux checks.


## Plan 4 (M41–M48) — language capabilities

Plan: `IMPROVEMENT_PLAN_4.md`. Design: `LANGUAGE_CAPABILITIES.md`. Per-language state: `LANGUAGE_MATRIX.md`. The request's milestones M0–M7 are M41–M48. Statuses: Not Started, In Progress, Blocked, Completed.

### Handover for the next agent

1. Read `IMPROVEMENT_PLAN_4.md` (§2 findings and §5 milestones), then `LANGUAGE_CAPABILITIES.md`. Check §7 of the plan for the owner's answers; do not start M44 or M45 defaults without them.
2. Work on branch `feat/language-capabilities` (or a branch per milestone from it). One milestone at a time; stop at each boundary with a handover in `docs/handover/M4x_HANDOVER.md` and an update here.
3. Commit golden tests **before** any migration (detection table in M42, tool messages in M43), so the refactor shows no change.
4. Run the full check before marking anything Completed: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, and in `apps/desktop` `npm run lint`, `npm run typecheck`, `npx vitest run`. Record counts here.
5. Running a desktop build uses the user's real data (`docs/archive/handover/PLAN3_RESUME.md`, "Running a test build safely"): ask first and back up.
6. Bump `IPC_PROTOCOL_VERSION` in `crates/nulis-core/src/lib.rs` and `apps/desktop/src/contracts.ts` together whenever a DTO changes.

### M41 — Audit and design

**Status:** Completed and approved 2026-10-23. No production code changed.

| Task | Status |
| --- | --- |
| Audit: stack, detection, highlighting, preview, tools, editing, settings, plugins, tests | Completed |
| Probe the registry (comments, brackets, folds, detection edge cases) from a scratch crate outside the repo | Completed |
| Baseline test run | Completed |
| `IMPROVEMENT_PLAN_4.md`, `LANGUAGE_CAPABILITIES.md`, `LANGUAGE_MATRIX.md` | Completed |
| ADR-0014 to ADR-0017 in `DECISIONS.md`; roadmap row | Completed |
| Owner approval and answers to plan §7 | Completed (all recommendations accepted) |

**Baseline (commit `1494931`, macOS, 2026-10-23):** `cargo test --workspace` passed, 345 tests (nulis-core 165, nulis-syntax 15, nulis-plugin-host 9 unit, nulis-settings 4, nulis-desktop 9); Vitest 22 files, 191 tests passed. fmt, clippy, lint and typecheck not re-run (no code changed; CI passed on `1494931`).

**Files changed:** `docs/archive/plans/IMPROVEMENT_PLAN_4.md`, `docs/LANGUAGE_CAPABILITIES.md`, `docs/LANGUAGE_MATRIX.md` (new); `docs/IMPLEMENTATION_TRACKER.md`, `docs/DECISIONS.md`, `docs/ROADMAP.md` (updated).

**Decisions:** documents follow the repository's names (`IMPROVEMENT_PLAN_4.md` plays the role of the requested `IMPLEMENTATION_PLAN.md`; this tracker is the requested `IMPLEMENTATION_TRACKER.md`); milestone numbers continue at M41.

**Known issues found (not fixed):** see plan §2.9 — `.css` Toggle Comment uses `//`; Python has no bracket matching; `.scpt` opens as text; the View As language is not persisted although `ARCHITECTURE.md` says the recovery manifest records it.

### M42 — Language catalog and capability contracts

**Status:** Completed 2026-10-23; checked in the app on macOS by the owner the same day. Handover: `archive/handover/M42_HANDOVER.md`.

| Task | Status |
| --- | --- |
| Golden detection test of every current mapping (commit first) | Completed (`de1bfec`) |
| `LanguageCatalog`: association sources, precedence tiers, compound extensions, `unregister`, conflict report | Completed |
| New crate `nulis-language`: contracts, registry, resolution, enable/disable, isolation wrapper | Completed (indentation and completion traits move to M44/M45, see decisions) |
| Remove ID special cases in `analyze` and `comment_syntax` | Completed |
| Persist `settings.json` (user and per-language layers); `files.associations` | Completed (no Settings UI yet; edited by hand, read at start) |
| Persist the View As override (workbench session) | Completed (recovery already kept it; plan §2.2 corrected) |
| Unknown language falls back to Plain Text in the viewport | Completed (found during M42) |
| `languageOverride` in document summaries; IPC 43 | Completed |
| `DocumentSummary.capabilities`, `language.list` associations | Moved to M43, where the interface first uses them |

**Acceptance:** golden test unchanged (passes against the new precedence); a user association overrides a built-in one; plugin conflicts resolve deterministically and are reported; unregistered languages fall back to Plain Text keeping the ID; register/unregister tested; View As survives a restart (desktop test); no visible UI change other than View As being remembered.

**Verification (macOS, 2026-10-23):** `cargo fmt --all -- --check` clean; `cargo clippy --workspace --all-targets -- -D warnings` clean; `cargo test --workspace` 373 passed (was 345: nulis-syntax 22 unit + 4 golden, nulis-language 8, nulis-settings 7, nulis-core 170, nulis-filesystem +1); `npm run lint` and `npm run typecheck` clean; Vitest 22 files, 192 tests passed (was 191). **App check (macOS dev build, 2026-10-23, by the owner):** `*.h` mapped to C++ in `settings.json` opened `widget.h` as C++; View As ▸ Markdown on a `.txt` file survived quitting and restarting (the session held `languages`); everyday files opened with the same languages as before; the Symbols button is gone. User data was backed up before and restored after. CI not run (branch not pushed, by the owner's choice).

**Files changed:** `crates/nulis-syntax/src/lib.rs`, `crates/nulis-syntax/tests/detection_golden.rs` (new), `crates/nulis-language/` (new crate), `crates/nulis-settings/src/lib.rs`, `crates/nulis-core/src/lib.rs`, `crates/nulis-core/src/editor.rs`, `crates/nulis-core/src/editor/{line_ops,rename,print_export}.rs`, `crates/nulis-filesystem/src/session.rs`, `apps/desktop/src/{contracts.ts,App.tsx,EditorViewport.tsx,App.test.tsx}`, `Cargo.toml`, `Cargo.lock`, docs (`ARCHITECTURE.md`, `USER_GUIDE.md`, `README.md`, `settings.schema.json`, plan, matrix, this tracker).

**Decisions:**
- Indentation and completion traits are added with their first implementations (M44, M45) rather than as unused interfaces now.
- Capability descriptors in document summaries move to M43, together with the interface that reads them.
- `register` now takes an `AssociationSource`; built-in languages cannot be unregistered.
- A `[language]` section in `settings.json` is the per-language override format (`"[python]": { … }`).

**Known issues:** View As updates the interface's copy of the language but not its tool set until the next document summary arrives (existing behavior; fixed by capability descriptors in M43). `settings.json` has no Settings page yet (M43) and is read only at start.

### M43 — First-party migration

**Status:** Completed 2026-10-23 (automated checks on macOS; checked in the app on macOS by the owner). Handover: `archive/handover/M43_HANDOVER.md`. **App check (macOS release build of `9c86d84`, 2026-10-23, by the owner):** auto-indent, closing-bracket outdent, YAML/Makefile units, suggestions and snippets, keyword case, View As tools, and the Settings pages worked as expected. User data was backed up before and restored after.

| Task | Status |
| --- | --- |
| Golden tests for every tool message, caret target and output (commit first) | Completed (`7665d03`, 26 documents) |
| JSON, XML/XSL, YAML, plist as `Validator`/`Formatter` providers; remove `ToolKind` matching | Completed |
| Replace TS `ToolKind`, `TOOL_LABELS`, native `TOOL_SETS` with the capability descriptor | Completed |
| Markdown as `PreviewProvider`; Edit/View switch reads the capability | Completed (map tones stay keyed to the Markdown language, see decisions) |
| Settings ▸ Languages capability switches | Completed |
| Disable/re-enable and provider-failure tests | Completed (core test reaches open documents; panic containment tested in `nulis-language`) |
| View As refreshes tools at once (known issue from M42) | Completed (`language.set` returns the summary) |

**Acceptance:** every tool message, location, note, and output is identical (golden test unchanged apart from the replaced `tool` fields); switching Beautify and Minify off for JSON hides them everywhere and leaves the document untouched, switching back restores them, also for open documents; a Markdown document without its preview has no Edit/View switch.

**Verification (macOS, 2026-10-23):** fmt and clippy (`-D warnings`) clean; `cargo test --workspace` 374 passed; lint and typecheck clean; Vitest 22 files, 195 tests passed (was 192). Not tried in the running app; CI not run (branch not pushed).

**Files changed:** `crates/nulis-language/src/{lib,tests}.rs` (`may_lose_data`, `replace_disabled`, `Deserialize` kinds), `crates/nulis-core/src/builtin_providers.rs` (new), `crates/nulis-core/src/{editor,lib,format_tools}.rs`, `crates/nulis-core/tests/{tool_golden.rs,golden/tools.json}` (new), `crates/nulis-core/Cargo.toml`, `apps/desktop/src-tauri/src/lib.rs`, `apps/desktop/src/{contracts.ts,ipc.ts,App.tsx,EditorViewport.tsx,SettingsWindow.tsx}` and tests, docs.

**Decisions and visible changes:**
- Native Tools menu: an unavailable item now reads just "Validate", "Beautify", or "Minify" (0.4.0 showed a disabled "Minify JSON" for every non-JSON document).
- When a tool is not available, the status bar says "Minify is not available for this document" (and likewise for Validate and Beautify) instead of listing the four formats.
- Validation reports no longer carry `tool`; the interface never read it.
- New messages for new situations only: "Validate is not available for JSON documents" (and Beautify) when the user switched it off.
- The document map's Markdown colors still follow the Markdown language, not the preview switch: they are highlighting, not preview.
- Kept on purpose (golden): YAML Beautify with tags says "Invalid YAML: Beautify cannot keep YAML tags…" although the YAML is valid; worth rewording in a later milestone with a release note.

**Known issues:** associations are still edited in `settings.json` by hand (Settings shows them read-only).

### M44 — Core auto-indentation

**Status:** Completed 2026-10-23 (automated checks on macOS; checked in the app on macOS by the owner). Handover: `archive/handover/M44_HANDOVER.md`. **App check (macOS release build of `9c86d84`, 2026-10-23, by the owner):** auto-indent, closing-bracket outdent, YAML/Makefile units, suggestions and snippets, keyword case, View As tools, and the Settings pages worked as expected. User data was backed up before and restored after.

| Task | Status |
| --- | --- |
| Indentation settings and per-document detection | Completed (`editor.autoIndent` default `full`, `insertSpaces` false, `tabSize` 4, `detectIndentation` true; `[language]` overrides; Settings ▸ Editor ▸ Indentation) |
| `editor.newline` (all carets, one undo step); UI Enter routed through the edit queue | Completed |
| Outdent-on-type merged into the typed character's undo step | Completed (`}` `)` `]`, `</`, Python `else:`/`elif:`/`except:`/`finally:`; keyword closers move on Enter instead, so `endpoint` never jumps) |
| Tab inserts indent unit; smart Backspace | Completed (`editor.tab`) |
| Rule families: brace, python, yaml, makefile, markup, keyword-block, carry | Completed |
| Paste: exact by default, optional re-basing | Exact: Completed. Optional re-basing: deferred (not needed for acceptance; no setting added) |
| Macro replay compatibility test; fuzz target for rules | Completed (`indent_rules` fuzz target, run in CI's nightly job; awkward-text smoke test) |

**Acceptance:** rule-family tests (newline, block indent, outdent, tabs vs spaces, CRLF and CR, multi-caret, read-only) pass; keys reach `editor.newline`/`editor.tab`/typed `insertText` through the edit queue; Undo restores exact bytes in one step; `autoIndent: none` inserts exactly the line ending 0.4.0 inserted (LF, CRLF, CR, last line); a line break inserted as text (old macros) is never indented.

**Verification (macOS, 2026-10-23):** fmt and clippy clean; `cargo test --workspace` 394 passed (nulis-language 20, nulis-core 178 + golden); lint and typecheck clean; Vitest 22 files, 195 tests passed. Fuzz target compiles (`cargo check` in `fuzz/`); not run locally (needs nightly). Not tried in the running app; CI not run (branch not pushed).

**Files changed:** `crates/nulis-language/src/indent.rs` and `indent/tests.rs` (new), `crates/nulis-language/src/lib.rs`, `crates/nulis-core/src/editor/indentation.rs` (new), `crates/nulis-core/src/{editor,lib,builtin_providers}.rs`, `crates/nulis-core/src/editor/rename.rs`, `apps/desktop/src/{contracts.ts,EditorViewport.tsx,SettingsWindow.tsx}` and tests, `fuzz/`, `.github/workflows/ci.yml`, docs.

**Decisions and visible changes:**
- Enter indents by default (owner's choice). A line holding only indentation loses it when Enter leaves it empty (no trailing spaces).
- Tab inserts spaces when the file is already indented with spaces (detection), even with "Indent with spaces" off; Indent/Outdent do the same.
- Two carets on one line: existing indentation is left alone (each still gets its new line's indentation).
- Renaming a file now also refreshes its tools (bug from M43).
- The interface no longer decides line endings; `lineBreakAt` was removed.

**Known issues / later:** Dockerfile `\` continuation and Markdown list continuation are carry only; paste re-basing not implemented; brace rules ignore block comments (`/* { */`); indentation context is limited to 64 lines / 16 KiB above the caret.

### M45 — Shared autocomplete

**Status:** Completed 2026-10-23 (automated checks on macOS; checked in the app on macOS by the owner). Handover: `archive/handover/M45_HANDOVER.md`. **App check (macOS release build of `9c86d84`, 2026-10-23, by the owner):** auto-indent, closing-bracket outdent, YAML/Makefile units, suggestions and snippets, keyword case, View As tools, and the Settings pages worked as expected. User data was backed up before and restored after.

| Task | Status |
| --- | --- |
| `completion.request` / `completion.cancel` with revision and request ID | Request: Completed. Cancel: not built (see decisions) |
| Word, keyword and snippet providers; ranking and deduplication | Completed |
| Shared `CompletionPopup` (keyboard, mouse, ARIA, IME) and snippet placeholders | Completed (no list while composing; `aria-activedescendant`; Tab visits placeholders) |
| Settings and `edit.triggerSuggest` shortcut | Completed (`editor.suggest.auto`, `acceptOnEnter`, `minChars`, `delayMs`; Settings ▸ Editor ▸ Suggestions; Ctrl+Space, Option+Esc on macOS, rebindable Show Suggestions) |
| First languages: JavaScript, TypeScript, Python, Rust, SQL, HTML | Completed for every language (words everywhere, keywords and snippets as in the matrix) |

**Acceptance:** replacement ranges are exact with multi-byte UTF-8 and several carets (core tests); an answer for an older revision is never shown (Vitest) and accepting checks the revision and range again (core); typing never waits for completion (requests are chained after pending edits but edits do not wait for them); keyboard-only use and screen-reader attributes covered by Vitest.

**Verification (macOS, 2026-10-23):** fmt and clippy clean; `cargo test --workspace` 408 passed (nulis-language 26, nulis-syntax 23 + 4 golden, nulis-core 185 + golden); lint and typecheck clean; Vitest 22 files, 198 tests passed. Windows-1252 ranges are covered by the shared encoding helpers but have no dedicated test. Not tried in the running app; CI not run (branch not pushed).

**Files changed:** `crates/nulis-syntax/src/{lib,lexer}.rs` (`Vocabulary`, HTML and Python words), `crates/nulis-language/src/completion.rs` and `completion/tests.rs` (new), `crates/nulis-language/src/lib.rs`, `crates/nulis-core/src/editor/completion.rs` and `completion/tests.rs` (new), `crates/nulis-core/src/{editor,lib,builtin_providers}.rs`, `crates/nulis-core/src/editor/indentation.rs`, `apps/desktop/src/CompletionPopup.tsx` (new), `apps/desktop/src/{contracts.ts,commands.ts,EditorViewport.tsx,App.tsx,SettingsWindow.tsx,styles.css}` and tests, docs.

**Decisions:**
- No `completion.cancel`: the built-in providers are bounded (128 KiB each side, 100 items) and answer in milliseconds; staleness is handled by request ID and revision. Cancellation comes with language servers (M47).
- The replacement range is one per list (the typed word), not per item.
- A repeated snippet placeholder gets its text once; editing one copy does not change the others.
- Ctrl+Space and Option+Esc are fixed in the editor; the new `edit.triggerSuggest` command can take any other shortcut.
- Snippets are offered only with one caret; with several carets the expanded text is inserted at each and the caret goes to the end.

**Known issues / later:** no member completion after `.`; no CSS property or YAML key lists; the list does not show documentation; snippets for Swift, Zig, Kotlin-specific forms and others are not written yet (M46).

### M46 — Expand bundled coverage

**Status:** Completed 2026-10-23 (automated checks on macOS; not yet tried in the running app). Handover: `archive/handover/M46_HANDOVER.md`.

| Task | Status |
| --- | --- |
| Self-hosting test over this repository; ignore-file language; JSX/TSX tags; JS/TS regex literals and template `${…}` | Completed (`nulis-syntax/tests/self_hosting.rs`; TSX split from TypeScript, see decisions) |
| Fill Table 2 of `LANGUAGE_MATRIX.md` for every language | Completed for indentation (M44) and completion (M45, M46 snippets); Validate/Format stay as planned ("—" means none) |
| Fix plan §2.9 defects (CSS comment, Python brackets, `.scpt`) | Completed |
| Markdown heading folds, YAML indentation folds | Completed |
| Approved association changes | Completed (`.jsonc`, `Dockerfile.*`, `Containerfile.*`; also `.tsx` → TSX and `.tsbuildinfo` → JSON, see decisions) |
| Every-language smoke test (Enter, Tab, Backspace, Toggle Comment, completion) | Completed (`nulis-core/tests/every_language.rs`, 44 languages) |

**Acceptance:** golden detection test updated only where a change was decided, each row annotated; every language passes the smoke test; every text file of this repository gets a language (licenses, `.txt`, fuzz seeds stay Plain Text); all 74 TypeScript/JavaScript files of the repository scan without the JSX state getting stuck (checked with a probe).

**Verification (macOS, 2026-10-23):** fmt and clippy clean; `cargo test --workspace` 421 passed; frontend unchanged (Vitest 198 passed at M45). Not tried in the running app; CI not run (branch not pushed).

**Files changed:** `crates/nulis-syntax/src/{lib,lexer}.rs`, `crates/nulis-syntax/tests/{detection_golden,self_hosting}.rs`, `crates/nulis-language/src/completion.rs` and tests, `crates/nulis-core/src/{editor,builtin_providers}.rs`, `crates/nulis-core/tests/every_language.rs`, docs (`release-notes/v0.5.0.md` draft, user guide, matrix, architecture, plan).

**Decisions:**
- **TSX is its own language** (`tsx`, "TSX"): JSX cannot be guessed in `.ts`, where `<Type>value` is a cast. `.tsx` used to open as TypeScript; listed in the release notes.
- **JSON with Comments is its own language** rather than JSON, because the JSON tools reject comments.
- **`.tsbuildinfo` opens as JSON**: found by the self-hosting test; it is TypeScript's build information in JSON.
- Name prefixes (`name.*`) are a new association kind; users can write them in `files.associations`.
- Kotlin and PHP no longer get the C-style `for` snippet (an M45 mistake).

**Known issues / later:** JSX scanning starts fresh at each viewport window, so a window that begins inside an element's text may color a few lines as code; TypeScript generics written as `<T,>` in `.tsx` arrow functions may read as an element; Dockerfile `\` continuation and Markdown list continuation are still carry-only.

### M47 — Optional LSP

**Status:** Completed 2026-10-24 (automated checks on macOS; manual rust-analyzer checks on the three platforms pending). Handover: `archive/handover/M47_HANDOVER.md`. **Depends on:** M43 (diagnostics contract), M45 (done).

| Task | Status |
| --- | --- |
| Verify candidate servers (license, platforms, maintenance); choose the second server | Completed: `clangd` chosen. LLVM is Apache-2.0 WITH LLVM-exception (OSI-approved); release binaries for macOS (x86-64/arm64), Windows, and Linux; two releases a year (23.1.x current in 2026) and an active project. `rust-analyzer` is MIT/Apache-2.0 with release binaries on the same three platforms. |
| `nulis-lsp`: JSON-RPC client, lifecycle, timeouts, cancel, restart, position encoding | Completed: `crates/nulis-lsp` (stdio JSON-RPC, UTF-8/UTF-16 conversion, start/request timeouts, shutdown) plus the fake server binary and 6 integration tests. |
| Settings, approval bound to the exact command | Completed: `lsp.servers` in `settings.json`; `lsp-approvals.json` records ID + command + languages; `lsp.state/approve/revoke/restart`; Settings ▸ Languages ▸ Language servers. |
| Adapters: completion, diagnostics, formatting; shared diagnostics UI | Completed: `completion.request` merges server items, `tools.beautify` falls back to the server, `lsp.diagnostics` returns ranged problems; gutter dots, wavy underlines, status-bar count, and Problems panel. IPC 46. |
| Fake-server CI tests on three platforms; manual check with rust-analyzer | Fake-server tests run in the workspace CI job on all three platforms (explicit `nulis-lsp` step). Manual rust-analyzer checks pending. |

### M48 — External plugin readiness

**Status:** Completed 2026-10-24 (automated checks on macOS; manual app check pending). Handover: `archive/handover/M48_HANDOVER.md`. **Depends on:** M42–M46 (done).

| Task | Status |
| --- | --- |
| Plugin API v2 manifest (`apiVersion`, declarative languages); v1 still valid | Completed: `PLUGIN_API_VERSION = 2`, accepted range `1..=2`; `api_version` defaults to 1; `main` is optional in v2; v1 rules unchanged. `PluginManifest` validates languages, comments, brackets, highlight, indentation, completion, and snippets with per-list caps and namespaced/duplicate checks. |
| Owned run-time `LexerSpec`; regex and size validation | Completed: built-in lexer tables are compile-time `LexerSeed`; `LexerSpec`/`StringRule` are owned behind `Arc`; declarative modules compile through `RegexBuilder` with a 1 MiB automaton limit and 4,096-byte pattern cap. `Vocabulary`, `CommentSyntax`, and the scanner are owned. |
| Enable, disable, remove per plugin and per capability; conflict UI | Completed: `PluginActivation` (`enabled`, `disabled_capabilities`) in the digest-bound approval document; `plugin.setEnabled` and `plugin.setCapabilityEnabled`; `plugin.languageErrors`; `language.conflicts`; Settings ▸ Languages conflict radios write `files.associations` on Apply; Plugins panel checkboxes. All plugin languages, associations, and providers are rebuilt after every state change. |
| Hostile-manifest and isolation tests | Completed: v2 acceptance, v1 compatibility, unknown fields, unsupported API, duplicate language IDs, invalid/oversized regexes, bad associations, empty delimiters, bad brackets, control characters, no-entry restrictions, invalid declarative data, duplicate built-in registration, bad-contribution isolation, and provider-ID bounds. The `nulis-nim` example is loaded by test. |
| `PLUGIN_API.md` v2, `PLUGIN_GUIDE.md` chapter, declarative example plugin | Completed: version and declarative-language chapters, capability switches, limits, troubleshooting; `examples/plugins/nulis-nim` with a README. |
| Security review before any executable language provider | Completed as a scope decision: no executable language provider is added in M48; declarative data carries no code path, and executable providers remain deferred pending a written security review. |

**Verification (2026-10-24, macOS):** `cargo fmt --all -- --check` clean; `cargo clippy --workspace --all-targets -- -D warnings` clean; `cargo test --workspace` 455 passed, 0 failed; desktop `npm run lint` clean; `npm run typecheck` clean; `npx vitest run` 23 files, 210 passed. IPC protocol 47.

## M19 — Audit and foundation

**Deliverables:** `IMPROVEMENT_PLAN.md`, this tracker, `archive/handover/M19_HANDOVER.md`; baseline test run.

**User-reported bug fixed in M19:** on Windows the Settings window opened blank, and on Windows and Linux Settings showed the application menu bar.

- Cause 1 (blank window): Tauri documents that building a window inside a synchronous command or an event handler deadlocks on Windows (WebView2). `open_settings_window`/`open_help_window` were synchronous commands and the native Settings/Help menu items built the window inside `on_menu_event`.
- Fix: both commands are now `async`, and the menu handlers spawn the window creation on the async runtime.
- Cause 2 (menu bar): `app.set_menu` attaches the application menu to every window on Windows/Linux.
- Fix: `detach_application_menu` calls `remove_menu()` on the Settings and Help windows (no-op on macOS, which has one global menu bar).
- File: `apps/desktop/src-tauri/src/lib.rs`.

**Verification:** `cargo clippy -p nulis-desktop --all-targets -D warnings` clean; `cargo test -p nulis-desktop` passed (6). The Windows/Linux code path is not compiled on this Mac (only `x86_64-apple-darwin` installed). **Pending:** CI build on Windows/Linux and a manual check that Settings and Help render and show no menu bar.

## M20 — Core editing keys, line operations, editor context menu

**Scope**

1. Caret: Home (smart: first non-blank, then column 0), End, Primary+Home/End (document start/end); all with Shift to extend. On macOS also Primary+Left/Right as line start/end and Primary+Up/Down as document start/end.
2. Forward Delete (selection, or next character; malformed bytes one at a time; CRLF as one unit).
3. Select All (Primary+A).
4. Line operations as one undo step each, over every line touched by any selection: Select Line(s), Delete Line(s), Duplicate Line(s), Move Line(s) Up/Down, Delete to Line Start, Delete to Line End, Insert Line Below.
5. Editor right-click menu: Undo, Redo, Cut, Copy, Paste, Find, Replace, Select All, Select Line, Select Word, Toggle Hex Mode, Copy File Path.
6. Palette entries and default shortcuts for the line operations.

**Exclusions:** rectangle-specific line semantics beyond "rows of the rectangle", customizing the context menu, native Edit menu additions (M27), word-wise movement.

**Expected files:** `crates/nulis-core/src/editor.rs`, `crates/nulis-core/src/lib.rs`, `apps/desktop/src/EditorViewport.tsx`, `apps/desktop/src/contracts.ts`, tests in `editor.rs` and `EditorViewport.test.tsx`, `docs/USER_GUIDE.md`, `docs/FEATURE_PARITY.md`.

**Acceptance criteria**

- Home/End/Primary+Home/End move and extend correctly on LF, CRLF, CR, and the last line without a newline.
- Delete removes the next scalar, a whole CRLF pair, or the selection; refused in read-only mode.
- Select All selects bytes `0..len`.
- Each line operation is one undo step, keeps bytes and line endings exact, works with several carets, and fails cleanly above the edit-size limit.
- Right-click on the text shows the menu; each item runs the same action as its shortcut; Escape closes it.
- All suites green (`cargo test --workspace`, clippy, fmt, lint, typecheck, Vitest).

**Risks / rollback:** IPC version bump to 27; revert the M20 commit to roll back (no persisted data changes).

**Result (completed 2026-10-20):** all acceptance criteria met by automated tests on macOS. Palette entries (scope item 6) moved to M29 because the palette only runs zero-argument commands. Verification: `cargo test --workspace` passed (nulis-core 96, was 86); clippy and fmt clean; lint and typecheck clean; Vitest 118 passed (was 115). Not yet tried by hand in the running app. Details: `archive/handover/M20_HANDOVER.md`.

## M21 — Find and Replace window

**Origin:** user request after M20 with 9 screenshots of the reference editor's Find and Replace dialog (S19–S27 in the plan).

**Scope**

1. One floating, draggable Find and Replace panel inside the main window (not a separate OS window), opened by Ctrl/⌘ F (Find tab), Ctrl/⌘ H (Replace tab), the editor toolbar, and the right-click menu; seeded with the selected text.
2. Tabs: Find, Find in Files, Replace. (Replace in Files is M22.)
3. Find: multi-line Find what with recent-search history; Find where = current document, selected text, all open files; Options = match case, whole word, regular expression, highlight all items found, list lines containing the text, close after find; Count All, Previous, Next.
4. Replace: Replace with (with history); Replace where = current document, selected text, all open files; Options = match case, whole word, regex, close after Replace All; Next, Replace, Replace All.
5. Find in Files: Find where = folder or all open files; file-name filter (`*.rs; *.md`), directory with Browse, include subdirectories; options match case, whole word, regex; results list "file:line: text" that opens the file at the match.
6. "Lines containing" results window: one row per matching line (optional line numbers), click or Go To jumps to that line, Bookmark All, Copy, Close.
7. Remove the Search panel from the side bar and the inline find bar from the editor; the Go To Line bar stays.

**Core changes:** `SearchOptions.whole_word`; `search.findAll` (matches + matching lines with line numbers and bounded line text, optional selection range, result cap); `search.replaceAll` gains an optional selection range; `search.findInFiles` gains name filters, a recursive flag, and line number + line text per match; `editor.addBookmarks` for Bookmark All. IPC 27 → 28.

**Exclusions:** Replace in Files (M22); search in column range, preserve case, regex dialects, ignore options, favorites (deferred).

**Acceptance criteria**

- Each option changes results as described; whole word works for literal and regex searches.
- Count All and the lines list agree with the core; clicking a row puts the caret on that line in the right document.
- Replace All in a selection changes only matches inside it and is one undo step.
- Find in Files respects the filter and the subdirectory switch and shows line numbers.
- The panel can be dragged, keeps its tab and options while open, closes with Escape or its close button, and all controls are keyboard reachable with labels.
- All suites green.

**Result (completed 2026-10-20):** scope items 1–7 implemented. Verification on macOS: `cargo fmt --check` and `cargo clippy --workspace --all-targets -D warnings` clean; `cargo test --workspace` all passed (nulis-core 101, nulis-search 8); `npm run lint`, `npm run typecheck` clean; Vitest 11 files / 120 tests passed. Tests that used the removed find bar and Search side panel were rewritten for the new window. Not yet tried by hand in the running app. Details and known limits: `archive/handover/M21_HANDOVER.md`.

**Risks / rollback:** existing tests that use the inline find bar or Search side panel must be rewritten; large documents: lists are capped (10,000 matches / 5,000 lines) and say when truncated. Revert the M21 commit to roll back.

## M22 — Replace in Files

**Scope:** a Replace in Files tab with the Find in Files fields plus Replace with; a preview list of files and match counts before anything changes; explicit confirmation; open documents changed in memory (one undo step each, left dirty); closed files saved with the existing atomic save after a fingerprint check; a per-file success/failure report; size and file-count limits.
**Acceptance:** nothing is written before confirmation; a file changed on disk after the preview is skipped and reported; read-only documents are skipped; results agree with Find in Files.

**Result (completed 2026-10-20, on `main`):** all acceptance criteria covered by tests. Verification on macOS: `cargo fmt --check`, `cargo clippy --workspace --all-targets -D warnings` clean; `cargo test --workspace` all passed (nulis-core 104, nulis-desktop 7); lint and typecheck clean; Vitest 11 files / 122 tests passed. Details: `archive/handover/M22_HANDOVER.md`.

## M23 — External changes and Reload

**Scope**

1. Core `editor.externalChanges`: for every open local document, compare the file's current fingerprint with the one recorded at open/save; report `modified` or `deleted`, with the document's dirty state. Only `stat` calls; no file content is read.
2. Core `file.reload` (`discard` flag): re-open the file in the same document (same tab and ID): new source, empty undo history, cleared line-change markers, caret kept on the same line where possible, bookmarks past the end dropped; refused while dirty unless `discard` is set.
3. Core `editor.keepExternalVersion`: the user keeps the editor's version; the new fingerprint becomes the expected one so the next Save overwrites the outside change instead of failing.
4. Desktop: check when the window regains focus and every 3 seconds while focused; one prompt per change: "*name* was changed by another program" with **Reload** / **Keep Mine** (a warning when there are unsaved edits); for a deleted file **Keep Open** / **Close**. 
5. **File ▸ Reload from Disk** (palette, File menu, editor right-click menu): asks first when there are unsaved edits.

**Exclusions:** remote (SFTP) documents; three-way merge of both versions; a file-system watcher (polling `stat` on focus/interval needs no new dependency).

**Acceptance:** an outside edit is reported once; Reload shows the new text in every view of the document and keeps the tab; Keep Mine stops the prompt and a later Save succeeds; a deleted file is reported; Reload with unsaved edits needs confirmation; nothing is read from disk by the check itself.

**Result (completed 2026-10-20, on `main`):** all criteria covered by tests. Verification on macOS: fmt and clippy clean; `cargo test --workspace` passed (nulis-core 108, nulis-desktop 7); lint and typecheck clean; Vitest 124 passed. Details: `archive/handover/M23_HANDOVER.md`.

## M30 — Integration and quality

**Delivered:** `commands.test.ts` checks that the core, the desktop, and the native menus list the same commands and that every presentation command has a handler (it found none missing from M20–M29); fixed a double undo and redo (the window's shortcuts re-ran keys the editor had handled); Ctrl Y redo on Windows and Linux; dialogs keep Tab inside (fields included) and pickers and the Rename dialog return focus when closed; the user guide, `FEATURE_PARITY.md`, and the new `PLATFORM_MATRIX.md` brought up to date. Also during M30 (user requests): the new icon, the batik About window, release 0.2.0, and the Homebrew cask.

**Result (completed 2026-10-20, on `main`):** fmt and clippy clean; `cargo test --workspace` passed (nulis-core 137); lint and typecheck clean; Vitest 15 files, 155 passed. Details: `archive/handover/M30_HANDOVER.md`.

## M31 — Find window fits its content

**Delivered:** the Find and Replace window sizes its height to its content when it opens and whenever the content changes (tab, Options, a preview list, a status message); a manual resize is kept until then. `fit_find_window` (Find window only) grows the window by the difference between what the page needs and what it shows, so the title bar is accounted for on every platform; height stays between the minimum and the screen's usable height.

**Result (completed 2026-10-20):** see M32.

## M32 — Regular expressions and column search

**Delivered:** one regex style on the linear-time `regex` engine; unbounded patterns (`\w+`, `a.*b`) allowed with a 1 MiB match cap that is reported, never cut; matches across chunk edges found once; capture groups in Replace (`$1`, `${name}`, `$0`/`$&`, `\1`, `\n`, `\t`), checked before anything changes, for Replace, Replace All and Replace in Files (`search.replaceMatch` checks the range is still a match); Search in column (From/To, status-bar columns, `^`/`$` at the column edges) for every single-document action and highlighting; "Highlight all" painted from core matches of the visible lines (`search.matchesInRange`) and kept in step with the query and options; one-sentence pattern errors with a position (`search.validatePattern`), shown in the status line above the buttons; options remembered between sessions; a "Regex help" button that opens Nulis Help at the new Regular expressions section (`open_help_window` takes a topic). Also fixed: every command failure reached the UI as a generic message because the core's `{ kind, detail }` was never turned into an `Error`; `executeCommand` now does that. IPC protocol 36.

**Result (completed 2026-10-20, on `main`, not committed):** fmt and clippy clean; `cargo test --workspace` passed (nulis-core 140, nulis-search 22, nulis-desktop 9); lint and typecheck clean; Vitest 19 files, 170 passed. Checked in a debug build on macOS: window fit per tab, `id=\d+` with highlights, column 1–4 search, `$2:$1` Replace All and one-step undo, lookbehind message. Details: `archive/handover/M31_M32_HANDOVER.md`.

## M33 — Theme contrast

**Delivered:** contrast floors applied to every theme when it loads (`crates/nulis-theme/src/contrast.rs`, `Theme::ensure_readable`): selection 1.6:1 against the editor background (an accent blend that keeps the theme's hue), text on it 4.5:1 or all the theme's text allows, apart from the current line where possible; secondary text 4.5:1; icons 3:1; disabled icons 1.8:1. New optional tokens `ui.icon` and `ui.iconDisabled`; toolbar and activity-bar icons use them, and disabled icons use a color instead of 40% opacity. The NvChad importer starts secondary text from `light_grey`; the catalog was regenerated. Theme files on disk are never changed. User request during M33: Nulis's own themes renamed **Nulis · Ember Night** and **Nulis · Paper Current** so they sort first by name. `THEME_SPEC.md` documents the tokens and floors.

**Result (completed 2026-10-20):** fmt and clippy clean; `cargo test --workspace` passed (nulis-theme 10, including every bundled theme against the floors and a faint installed theme corrected at load); lint and typecheck clean; Vitest 170 passed. Release build verified by the user on macOS: selection and icons readable in NvChad themes. Obsidian Ember and Onedark meet the selection floor but cannot fully meet the text-on-selection and current-line targets with their own colors.

## M34 — YAML and plist Validate and Beautify

**Delivered:** `yaml_tools.rs`: YAML Validate over every document in the stream with line and column, plus repeated keys in one mapping; YAML Beautify (user decision: Validate plus Beautify) re-writes from values with two-space indentation, keeps key order and line endings, asks first when the file has comments or anchors (`acceptLoss` on `tools.beautify`; the core refuses without it), and refuses files with tags. `plist_tools.rs`: plist Validate on the XML tokens — root `<plist>` with one value, key/value pairs in `<dict>` with no repeated key, only plist elements, integer (64-bit, hex), real, ISO date, Base64 data, empty true/false; plist Beautify is the XML formatter. plist is its own language (`.plist`, XML highlighting). Document summaries carry `tool`, so the desktop no longer repeats the language-to-tool mapping; the native Tools menu names YAML and plist. Dependency: `yaml-rust2` 0.13 (MIT/Apache-2.0). IPC protocol 37.

**Result (completed 2026-10-20):** fmt and clippy clean; `cargo test --workspace` passed (nulis-core 150); lint and typecheck clean; Vitest 171 passed.

## M35 — CSV/TSV, YAML, and binary plist

**Delivered:** a delimited lexer mode: CSV (`.csv`, separator guessed from the first line among comma, semicolon, tab, bar) and TSV (`.tsv`, `.tab`), each column in the next of six syntax colors, quoted fields with separators, doubled quotes, and line breaks, and text after a closing quote marked invalid. YAML additions to the code scanner: `---`/`...` markers, `&anchor`/`*alias`, tags, block scalars with their indented body as text, quoted keys. Binary property lists (`bplist` header) open read-only, report `binaryFormat` in the document summary, have no text tools, and are shown in the hex editor with a status message (user decision). Samples for CSV, TSV, and a binary plist. IPC protocol 38.

**Result (completed 2026-10-20):** syntax tests 15 passed (YAML forms, CSV columns, quoting, separator guess, TSV); core and Vitest suites pass (see the commit).

## Count All on huge files (user request after M35, 2026-10-20)

**Reported:** Count All on a 31.8 GB log stopped at "10000 matches on 4732 lines (limit reached)": it was built on Find All, which keeps every match with a line preview.

**Delivered:** `count_slice` in `nulis-search` counts matches and matching lines with no limit and bounded memory, in the same pass over the bytes (the scan loop now visits matches through a callback that knows whether a line break came before each one). `count_jobs.rs` in the core runs Count All as a background job over 64 MiB slices per document lock (`search.countStart`, `search.countProgress`, `search.countCancel`), stops if a document changes, and covers selections and all open files. The Find window shows progress and turns Count All into Cancel. Plain-text search now uses the regex engine's literal finder (byte-exact, ASCII-only case folding): 285 → 2,400 MB/s case-sensitive, 380 → 4,800 MB/s ignoring case. Also: the Previous/Next viewport buttons are filled with the theme accent (user request). IPC protocol 39.

**Result:** 4 GB test file counted in about 1 s, longest lock 18 ms; nulis-core 152 tests, Vitest 174 passed; verified by the user on the 31.8 GB file ("working and performance is fast").

## Icon redesign (user request, 2026-10-20)

The user asked for a modern, clean icon suited to macOS without the batik ribbon, and for batik to move to the About window instead. Three directions and five variations of the chosen one were presented on a design canvas; the user chose **A, Ink & Caret**: a bold cream N whose last stroke is an ember text caret, on a dark ink tile in the macOS shape (824 px body in a 1024 canvas, continuous corners, soft shadow).

- `apps/desktop/src-tauri/icons/nulis-source.svg` is the new master; every platform icon was regenerated with `npx tauri icon` (`icon.icns`, `icon.ico`, PNG sizes, Windows Store, iOS, Android). `docs/images/nulis-logo.svg` and `.png` and the README text follow it.
- `BrandMark.tsx` draws the same mark in theme colors: tile = raised surface, N = text color, caret = accent (light themes get a light tile with a dark N).
- About window: the user's batik artwork (parang and kawung, `apps/desktop/src/assets/about-batik-dark.jpg` and `-light.jpg`, cut from the supplied image) as its background, chosen by the theme's kind, anchored top right and faded from the dialog color; off in forced-colors mode.
- Checks: renders at 512, 128, 64, 32, and 16 px on light and dark; App tests for the dark and light About backgrounds; full suite passes (Vitest 149).

## Fix after M29 — secondary windows on Windows (user report, video)

**Problem:** on Windows, Settings and Find and Replace first appeared as an empty white or black window for one to two seconds, and showed the application menu bar, which also came back after saving settings. Causes: the menu was installed with `app.set_menu`, which on Windows and Linux draws it inside every window and reattaches it on every rebuild (M19 removed it only once, at creation); and windows were shown before their web view had drawn. Find, results, and Help were also rebuilt from scratch on every open.

**Fix (`apps/desktop/src-tauri/src/lib.rs`, `windowTheme.ts`, `SettingsWindow.tsx`):** on Windows and Linux the menu is attached to the editor window only (`attach_menu`); macOS keeps its global menu bar. Secondary windows are built hidden and shown when their page reports its first themed paint (`window_ready`, `useShowWhenReady`), or after 1.5 s at the latest. Find, results, and Help hide instead of closing, so reopening is instant and Find keeps its text; Settings still closes to discard unapplied changes.

**Verification:** clippy, workspace tests, lint, typecheck, Vitest 148 passed on macOS; CI built, installed, and started it on Windows; confirmed by hand on the Windows 11 test VM by the user (2026-10-20, build `191feef`).

## Fix after M29 — document map on long files (user report, Windows 0.1.1 video)

**Problem:** above 64 KiB the core sampled 1,024 slices of 128 bytes at even byte offsets. Rows started mid-line, glued neighboring lines together, and were placed by byte position, so the map did not look like the file and clicks landed unevenly (13% of the map opened line 670 of about 5,000, 38% only line 1,552). Not Windows-specific: the same code runs on every platform.

**Fix:** the core reads the whole text, with exact line numbers, up to 8 MiB (`DOCUMENT_MAP_FULL_BYTES`); above that each sample starts at a line start and stops at its line end (LF, CRLF, or CR). The desktop scales a document with more lines than fit to the map's height (no map scrolling), sizes the marker by visible lines, and a click opens the proportional line through `getViewportLine`.

**Tests:** core long-file map with CRLF lines and a 9 MiB sampled map (whole lines, increasing offsets, long-line fallback); desktop fit test (row count, no scrolling, click halfway opens line 2,501 and moves the marker there). Confirmed by hand on the Windows 11 test VM by the user (2026-10-20, build `191feef`).

## M29 — Column and clipboard tools

**Delivered:** Insert Number Sequence (column block, carets, or line starts; start, step, padding), Sum Selected Numbers (exact decimals), Left/Center/Right Justify in a column block, Convert to Fixed-Width / Delimited Columns (new line operations, delimiter detected or chosen), Copy and Append, Cut and Append, Paste and Copy, Paste from History (in-memory, 20 entries), Quick Open (Ctrl/⌘ P; open, folder, and recent files; core `workspace.listFiles`). A shared `Picker` now backs Open Recent, Quick Open, and Paste from History.

**Fix found during M29:** M28 raised the core IPC protocol to 34 but left the desktop constant at 33, so the M28 build would have refused to start. Both are 35 now, and `contracts.test.ts` compares them.

**Result (completed 2026-10-20, on `main`):** fmt and clippy clean; `cargo test --workspace` passed (nulis-core 135, nulis-filesystem 21); lint and typecheck clean; Vitest 14 files, 147 passed. IPC 35. Details: `archive/handover/M29_HANDOVER.md`.

## M28 — File conveniences

**Delivered:** Save All (untitled files ask for a destination), Close All Files (the existing per-file save prompts), Open Recent (last 20 local files, searchable picker, missing files dropped, Clear Recent Files), Rename File (core `file.renameTo`, same folder, unsaved edits kept), Show in Places (expands the folders above the file and highlights it). File menu entries are always offered after the customizable part.

**Result (completed 2026-10-20, on `main`):** fmt and clippy clean; `cargo test --workspace` passed (nulis-core 127); lint and typecheck clean; Vitest 12 files, 141 passed. IPC 34. Details: `archive/handover/M28_HANDOVER.md`.

## M27 — View features

**Delivered:** line-ending detection (status bar **LF / CRLF / CR / Mixed**, from the character-count pass, or the first 1 MiB above 64 MiB); conversion to LF, CRLF, or CR as one undo step from the status bar or the Format menu; Enter inserts the caret line's ending; word wrap remembered and in the View menu (Alt Z); editor zoom 50–300% (Ctrl/⌘ = - 0) with a status badge; show whitespace; show line endings; line-number toggle; column marker at 80; Always on Top. View options are saved per computer (`nulis.viewOptions.v1`). Also fixed an unhandled error in an M26 desktop test (a mock returned a document summary as selections).

**Result (completed 2026-10-20, on `main`):** fmt and clippy clean; `cargo test --workspace` passed (nulis-core 124); lint and typecheck clean; Vitest 12 files, 138 passed, no unhandled errors. IPC 33. Details: `archive/handover/M27_HANDOVER.md`.

## M26 — Search and navigation

**Delivered:** F3/Shift+F3 find next/previous (opens Find when there is no search), Go to Matching Bracket (Ctrl/⌘ Shift \), Go to line:column, Go Back/Forward (Ctrl/⌘ [ / ]) over jumps, Next/Previous Change (Alt F5 / Alt Shift F5), List Bookmarks (results window), Delete Bookmarked Lines, word and line counts, code point at the caret, native Search menu, and palette entries. Not done from the plan: incremental search, character names.

**Result (completed 2026-10-20, on `main`):** fmt and clippy clean; `cargo test --workspace` passed (nulis-core 116); lint and typecheck clean; Vitest 130 passed. IPC 32. Details: `archive/handover/M26_HANDOVER.md`.

## M25 — Format and transforms

**Scope (as delivered):** invert case, capitalize words, Base64 encode/decode (new `TextTransform`s); indent, outdent, toggle comment, trim trailing spaces, tabs→spaces, leading spaces→tabs, sort ascending/descending/unique (new `LineOperation`s with `LineFormatOptions`); insert date/time; Format menu (native), Edit-menu line commands, toolbar Format list, palette entries for all of these and for the M20 line commands; Tab/Shift+Tab and Ctrl/⌘ /. Also: theme-colored status badges (user request).

**Result (completed 2026-10-20, on `main`):** fmt and clippy clean; `cargo test --workspace` passed (nulis-core 113, nulis-syntax 13); lint and typecheck clean; Vitest 128 passed. IPC 31. Details: `archive/handover/M25_HANDOVER.md`.

## User requests queued during M21

- **M23 External changes and Reload:** prompt when another program changes or deletes an open file (Reload / Keep mine), plus a manual Reload command (also Revert to Saved). Core already fingerprints sources and flags changed sources during recovery (`FEATURE_PARITY.md`).
- **M24 New application icon:** done — new master SVG and icon sets; the in-window mark follows the theme; About and README updated.
- **Done in M21:** the reference product's name was removed from code and documents (README, syntax comment, CLEAN_ROOM, DECISIONS, IMPROVEMENT_SPEC, this plan). It remains in earlier git commit contents and messages; rewriting history was not done because it is destructive and needs the owner's decision.

## Design decisions and deviations

- M21 (revised after user testing): Find and Replace and the matching-lines list are separate native windows like Settings, not panels inside the main window. Verification after the change: Vitest 121 passed; `cargo test -p nulis-desktop` 7 passed; clippy, lint, typecheck clean.

- Milestones are numbered M19+ to continue `ROADMAP.md` rather than restart at M01.
- Reference shortcuts are not copied; Nulis keeps its own bindings.

## Known issues and open questions

- Windows/Linux verification of the M19 window fix is pending.
- Clipboards/Templates/Spacing/Hide-Show Lines submenus were not expanded in the screenshots; their behavior is unclear and not planned.

## Next steps

0. The plan is complete. What remains is checking by hand, listed in `PLATFORM_MATRIX.md`: the M20–M29 features on each OS, the new icon and About background, and screen readers.
1. Not planned yet: native menus showing the shortcuts the page handles (Alt Z, zoom, Ctrl/⌘ P, F3), a Settings field for the column marker, and "Open with" registration on Windows and Linux.
