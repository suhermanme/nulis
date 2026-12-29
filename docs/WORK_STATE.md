# Work state

What is true of the repository now. The full history, from M00 to 0.5.2, is in [archive/WORK_STATE_HISTORY.md](archive/WORK_STATE_HISTORY.md); progress by milestone is in [IMPLEMENTATION_TRACKER.md](IMPLEMENTATION_TRACKER.md).

## Nulis 0.9.0 (2026-12-29)

Tag `v0.9.0` on `de817b1`, the merge of pull request #62 (`release/0.9.0`); the features came through #61. Since 0.8.1:

- **Blank windows:** every window has an error boundary with **Reload Window**; the main window then picks up the documents the core still has open.
- **Error log:** a local, bounded file of panics and uncaught errors, opened with **Help ▸ Show Error Log**.
- **New versions:** **Help ▸ Check for Updates**, and an optional daily check at startup, off by default. Notice only; an updater would need signing.
- **UTF-16 files** with a byte order mark open as text and are saved as UTF-16 (ADR-0028).
- **Dependencies:** pdf-writer 0.16 and thiserror, and development dependencies.

IPC protocol **53** (`DocumentSummary.fileEncoding`). The owner checked a local build of `b542260` by hand on macOS on 2026-12-29: UTF-16 files, Check for Updates and its setting, Show Error Log with nothing logged, and both splits all behaved as expected. Only automated tests cover **Reload Window**, an error log with entries, and the notice of a newer version, because none of them could be brought about by hand. The owner also exported a PDF with pdf-writer 0.16 and found it fine. Release notes: [release-notes/v0.9.0.md](release-notes/v0.9.0.md).

All 14 checks passed on `df31a28`, the pull request's head; `de817b1` has the same files. Release run 52501753729 built, installed, started and published the universal `.dmg`, the Windows installer, the `.deb`, the `.rpm` and `SHA256SUMS.txt`. `Casks/nulis.rb` pins the published 0.9.0 `.dmg` (`da8aa216…`, checked against a fresh download); the online cask audit has not been run yet.

## Nulis 0.8.1 (2026-12-29)

Tag `v0.8.1` on `c15e50e`, the merge of pull request #57 (`release/0.8.1`), which replaced #56. It is published with everything in 0.8.0 below. Its own changes are fixes, the twelve problems left over from the audit done for 0.8.0:

- **Saving and editing:** extended attributes and hard links kept (a hard-linked file is rewritten in place, after its new content is synced beside it); one document per file; Save after the edits made before it; checkpoints during non-stop typing, and none left after undoing to the saved text; hex input in order; language server edits; no failed save for a folder that cannot be synced.
- **Isolation:** unusable plugins are listed instead of failing every command; files are written without holding the lock on all documents (`editor/saving.rs`); terminal input has a thread per session; whole-word search reads whole characters between chunks.
- **Dependencies:** TypeScript 7.1 for development (pull request #54).

IPC protocol 52, unchanged. The owner installed the published `.dmg` on macOS on 2026-12-29 and has found no problem so far in general use; the fixes have not been checked by hand one by one. Release notes: [release-notes/v0.8.1.md](release-notes/v0.8.1.md).

CI run 52405725975 on `4eece51`, the pull request's head, passed all 14 checks; `c15e50e` has the same files. Release run 52411481181 built, installed, started and published the universal `.dmg`, the Windows installer, the `.deb`, the `.rpm` and `SHA256SUMS.txt`. `Casks/nulis.rb` pins the published 0.8.1 `.dmg` (`d0aa0058…`, checked against a fresh download); it reached `main` through pull request #58, and the online cask audit passed on 2026-12-29.

## Nulis 0.8.0 (not published)

Prepared on 2026-12-29 and merged to `main` (pull request #55), but never tagged: CI got no macOS runner, and the audit's remaining fixes were ready first. The owner chose to publish it as part of 0.8.1. Since 0.7.0:

- **Freeze First Line** for CSV and TSV: line 1 stays at the top while the rest scrolls, off by default and remembered (pull request #48).
- **Markdown files open in View;** new documents and files over 1 MiB open in Edit, and each pane keeps its mode (pull request #48).
- **Fixed:** the window went blank when a pane had a fractional height, most often after Split Down, and each pane now has its own error boundary; a key pressed as a document appeared could be dropped (both pull request #46); text scrolled sideways covered the line numbers (pull request #48).
- **Dependencies:** zbus 5.19.1 for RUSTSEC-2026-0724 (pull request #47), and npm minor and patch updates (pull request #36).

IPC protocol 52, unchanged. The owner checked the split fix, Freeze First Line and Markdown opening in View by hand on macOS on 2026-12-29, on local builds that still said 0.7.0.

## Nulis 0.7.0 (2026-12-26)

Tag `v0.7.0` on `58345ca`, the merge of pull request #44 (`release/0.7.0`): [plan 7](IMPROVEMENT_PLAN_7.md), Tree and Raw modes for plist and XML, M56–M59, all accepted by the owner after manual checks on macOS (pull requests #40–#43, merged):

- **M56:** a read-only Tree for property lists and XML (rows from the core, filter, Copy Value and Copy Path). IPC protocol 50.
- **M57:** editing property lists in Tree, as splices of the text: keys, values, types, add, duplicate, move and delete, each one undo step. IPC protocol 51.
- **M58:** editing XML attribute values and simple element text in Tree, rewriting only the changed characters.
- **M59:** binary property lists in a read-only Tree, with Hex one click away; an untrusted-input reader checked against Python's `plistlib` and fuzzed. IPC protocol **52**.

Also since 0.6.0: large files scroll as one surface (the Previous and Next viewport buttons are gone); three new themes by Nulis, Malam, Sunyi and Siang (102 in all); Validate and Beautify on large XML and property lists in linear time; Validate reports characters XML does not allow; selections without gaps between rows and an I-beam while selecting; a crashed language server is no longer reported as running; plugins run on a thread with a 16 MiB stack and report a runtime limit as the failure; React 19, boa_engine 0.22, Rust 1.91 as the minimum, and dependency updates; the desktop's `App.tsx` split into hooks and modules; Help links to headings in other chapters work. Release notes: [release-notes/v0.7.0.md](release-notes/v0.7.0.md).

CI run 51813724341 on `357e630`, the pull request's head, passed all 14 checks; `58345ca` has the same files. On `main`, CI run 51854312467 passed 12 jobs, and **Rust (macos-latest)** was cancelled without a runner (GitHub was short of macOS machines). Release run 51855816669 built, installed, started and published the universal `.dmg`, the Windows installer, the `.deb`, the `.rpm` and `SHA256SUMS.txt`, every job on the first try. `Casks/nulis.rb` pins the published 0.7.0 `.dmg` (`be6cbb84…`, checked against a fresh download). The owner checked the 0.7.0 build by hand on macOS on 2026-12-26: About shows 0.7.0, the Help window's links work, Tree editing with Undo works, and Show in Hex works. Windows and Linux are not yet checked by hand for Tree.

## Nulis 0.6.0 (2026-10-27)

Tag `v0.6.0`: the terminal's right-click menu (Copy, Paste, Select All, Clear) and a grab pointer while selected text is dragged (branch `feat/drag-pointer-terminal-menu`, merged fast-forward to `main` through pull request #12 and deleted), with fixes since 0.5.4: light themes reach the toolbar controls, panels, title bar and terminal selection; caret placement and Up/Down on wrapped rows; a full-height caret on empty lines; bookmarks on one line only, drawn as a ribbon clear of the fold arrow; no view jump when the editor takes focus back; minimum window sizes on GNOME Wayland; tree-sitter 0.27 parse deadline and the Dependabot updates. IPC protocol 49, unchanged. Release notes: [release-notes/v0.6.0.md](release-notes/v0.6.0.md). Tag `v0.6.0` on `729563d`: CI run 40509704621 passed every job; release run 40509715573 built, installed, started and published the universal `.dmg`, the Windows installer, the `.deb`, the `.rpm` and `SHA256SUMS.txt`. `Casks/nulis.rb` pins the published 0.6.0 `.dmg` (`d38ae8cb…`); `brew style` and the online audit from a local tap found no offenses. Manual checks of these changes on each system are not yet recorded in [PLATFORM_MATRIX.md](PLATFORM_MATRIX.md).

## Nulis 0.5.4 (2026-10-27)

Tag `v0.5.4`: a fix only. Settings, Find and Replace, Help, Lines Containing and Print Preview opened about 1.5 s late on every system, because their page reported it was ready from inside an animation frame, which a hidden web view never runs; they now report as soon as the themed page is laid out (`667dea1`, CI run 40419841547 green). The owner checked the fix on macOS, Windows and Linux. IPC protocol 49, unchanged. Release notes: [release-notes/v0.5.4.md](release-notes/v0.5.4.md). Tag `v0.5.4` on `822a1dc`: CI run 40421043868 passed every job; release run 40421050772 built, installed, started and published the universal `.dmg`, the Windows installer, the `.deb`, the `.rpm` and `SHA256SUMS.txt`. `Casks/nulis.rb` pins the published 0.5.4 `.dmg` (`a6624baa…`); `brew style` and the online audit from a local tap found no offenses.

## Nulis 0.5.3 (2026-10-26)

Tag `v0.5.3` on `aebc3ba`: plan 6, M50–M55, listed below. IPC protocol 49. Release notes: [release-notes/v0.5.3.md](release-notes/v0.5.3.md). CI run 40360634929 passed every job; release run 40365326411 built, installed, started and published the universal `.dmg`, the Windows installer, the `.deb`, the `.rpm` and `SHA256SUMS.txt`. `Casks/nulis.rb` pins the published 0.5.3 `.dmg` (`a2526cce…`).

## Nulis 0.5.2 (2026-10-26)

Tag `v0.5.2`: the integrated terminal (resizable panel, the editor's font, a cursor that shows focus, a shell that survives hiding), the status bar's mode chip as an indicator, and toolbar labels with the **More** overflow menu. IPC protocol 48. Release notes: [release-notes/v0.5.2.md](release-notes/v0.5.2.md). `Casks/nulis.rb` pins the 0.5.2 `.dmg`.

## In 0.5.3, since 0.5.2

[Plan 6](IMPROVEMENT_PLAN_6.md), repository health:

- **M50:** the real repository URL in every crate, and the scratch `tmp/` folder removed.
- **M51:** Node 24 (from `.nvmrc`) and Node 24 releases of every GitHub action, so CI no longer warns about Node 20. The real Rust minimum is 1.90 (ADR-0026), checked by a CI job. Dependabot is on.
- **M52:** the Markdown preview asks before fetching images from the web (`markdown.preview.remoteImages`, default `ask`), and never fetches over plain `http:`. IPC protocol **49**.
- **M53, M54:** the largest core and UI files are split by topic, with code moved only and the public API and test names unchanged.
- **M55:** finished plans and handovers archived, a shorter README with `docs/INSTALL.md`, `CONTRIBUTING.md` with DCO sign-off, issue forms, private vulnerability reporting, and CI checks for sign-offs and documentation links.

## Open

- **Owner's checks:** the Windows and Linux checks in [PLATFORM_MATRIX.md](PLATFORM_MATRIX.md), including Tree in 0.7.0 and Freeze First Line and the fixes in 0.8.1, UTF-16 files in 0.9.0, and the 0.8.1 fixes on macOS.

## Verifying a change

All of these pass on `main`:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
npm run lint
npm run typecheck
npm run test        # also after moving Rust code: some tests read Rust source files
npm run frontend:build --workspace @nulis/desktop
```

CI runs them on Linux, macOS and Windows, plus a build on the minimum Rust, fuzzing, a large-file benchmark, a dependency audit, and building, installing and starting every bundle.
