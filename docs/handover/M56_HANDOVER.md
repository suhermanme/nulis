# M56 handover — read-only Tree for property lists and XML

First milestone of `docs/IMPROVEMENT_PLAN_7.md` (ADR-0027). Branch `feat/structure-tree-m56`, from `main` at `c35b48c`. Three commits: the plan and ADR (`bd165d2`); the `tokenize_xml` fix on its own (`fix(core): check XML text and comments without rescanning the document`); then M56, which includes the fixes from the owner's review (see "Review fixes" below). The version is unchanged (0.6.0). After acceptance the branch was pushed for a pull request against `main`.

M56 changes no document bytes. Opening Tree, browsing, filtering, copying and switching modes leave the revision and the dirty state as they were. The core test `reading_the_tree_never_changes_the_document` checks this, and a Vitest test checks that browsing sends only `structure.*` requests. The only write the interface makes is `editor.setSelections`, when leaving Tree for Raw: it moves the caret and changes neither the revision nor the dirty state.

## What changed

**Core**
- `nulis-language`: a `structure` capability (`StructureProvider`: tree kind, default mode). `builtin_providers.rs` registers `plist` (opens in Tree) and `xml` (opens in Raw). `DocumentCapabilities.structure` carries it, and it stays empty for binary formats.
- `crates/nulis-core/src/structure/` (new): `mod.rs` holds the flat index, limits, paging, `locate`, `filter`, `resolve`, Copy Path text and entity decoding. `plist.rs` and `xml.rs` build the rows. No recursion anywhere.
- `editor/structure.rs` (new) adds six commands:
  - `structure.state`
  - `structure.children`
  - `structure.locate`
  - `structure.filter`
  - `structure.resolve`
  - `structure.details`
- How the index is built and kept:
  - It is built only when asked.
  - The sessions lock is held only to copy the bytes and the revision. It is released while decoding and parsing, then taken again to re-check the revision.
  - One cached index per document, for the current revision only, dropped on close.
  - Windows-1252 offsets map to document bytes through a sparse list of multi-byte characters.
  - Every request except `state` is revision-checked.
- `view.toggleStructureMode` ("Switch Between Tree and Raw") is a new presentation command. It is in the native and in-app View menus as **Tree View**.
- IPC protocol 49 → **50**.
- Session: an optional `structureModes` field. It is written only for explicit choices and left out when empty. Values must be `tree` or `raw`, keys must be among the session's documents, and the count bound matches `viewModes`.
- **Pre-existing bug fixed in `format_tools::tokenize_xml`** (its own commit, before M56). For every text run it searched for `]]>` to the end of the document, and for every comment it searched for `--` the same way, making the pass O(n²). Both searches now stop at the end of their construct.
  - 512 KiB plist: tokenizing went from 1.53 s to 3.5 ms.
  - The fix also speeds up XML and plist Validate and Beautify.
  - New tests: a `]]>` in text is still reported at the right place; text and comments followed by `]]>` or `--` elsewhere are not; validating 200,000 elements takes less than 10 s.

**Interface**
- New files:
  - `StructureView.tsx`: a virtualized `treegrid` with toolbar, filter, row menu and keyboard.
  - `useStructureTree.ts`: pages kept with gaps for unloaded rows, flattened with an explicit stack; expanded rows and selection; filter; finding rows again after a revision change.
  - `useStructureModes.ts`: reveal, else explicit choice, else default, plus deferred delivery to the text editor.
  - `StructureModeSwitch.tsx`, and a `tree` icon.
- Changed files:
  - `App.tsx`: wiring only.
  - `EditorViewport.tsx`: the switch in its toolbar.
  - `session.ts`
  - `useClipboardHistory.tsx`: an optional delivery hook added in M56 and removed again in the review (Paste from History is off in Tree).
  - `contracts.ts`
  - `commands.ts`
  - `SettingsWindow.tsx`: "Tree view" under Language features.
  - `styles.css`: theme tokens only.
- The reveal paths of plan §4.7 switch to temporary Raw:
  - `searchRequest` and navigation `editorAction`s go through `inRaw`. It delivers in an effect after the text editor has mounted, because the editor ignores a request already present at mount.
  - `revealTarget` users (Find in Files and bookmark results, Problems, Validate on a problem) call `revealRaw`.
  - Beautify and Minify call `revealRaw` before running.
  - Show in Raw sets the caret and reveals.

**Docs:** `USER_GUIDE.md` (a Tree section, sessions, a Limits row), `FEATURE_PARITY.md`, `LANGUAGE_CAPABILITIES.md`, `ARCHITECTURE.md`.

## Review fixes (2026-12-25)

What the owner's M56 review asked for, and what changed.

1. **Requests sent before the text editor is ready.**
   - Before: `editorAction` and `insertRequest` ran as soon as they arrived, even before the first viewport, when there is no revision to edit against. `runLineOperation` and `deleteBookmarkedLines` then reported success for an edit that never ran, a paste was dropped without a word, and `transformSelections` returned silently.
   - Now: `EditorViewport` holds both until its first snapshot (`pendingEditorAction`, `pendingInsert`, an effect on `[tick, snapshot === null]`), the way `searchRequest` already did. A line operation, Delete Bookmarked Lines, a transform, a line ending conversion or a paste that cannot run says "The document is still loading; nothing was changed" instead of success.
   - Find Next and F3 from Tree: the text editor's query is local, so after a remount it was empty and Find Next opened the Find window. Now the workbench keeps the last query sent from Find (`lastSearch`). Find Next or Previous from the menu, palette or F3 in the Tree grid repeats it in Raw, starting at the selected row; with no earlier search it opens Find. F3 in the text editor after the remount knows the query too, because the repeated request sets it.
   - Tests with the real `EditorViewport` and every viewport answer held back (`EditorViewport.test.tsx`, "requests sent before the first viewport"):
     - a line operation (Sort Lines Ascending), a transform (Upper Case) and Paste from History each wait and run exactly once;
     - two editor actions before the first viewport: the newer one runs, once;
     - a viewport that never arrives: the line operation never runs and never reports success;
     - Find Next from the Find window while Tree shows, and F3 from Tree after going back, each search once after the new text editor has its viewport; F3 in the editor then repeats the same query.
   - I checked that the first of these fails with the snapshot gate removed, and passes with it.
2. **No edits to hidden text from Tree.**
   - `RAW_TEXT_COMMANDS` in `commands.ts`: every `EDITOR_ACTIONS` entry that is not navigation, plus Paste from History. That covers line operations, transforms, indentation, comment toggling, sorting, Base64, insert date, number sequences and sums, column tools, line ending conversion, copy-append and cut-append, Toggle Bookmark and Delete Bookmarked Lines.
   - While Tree shows, they are off everywhere:
     - native menus: a new Tauri command, `set_disabled_commands`, disables the listed items and re-enables the previous ones; a rebuilt menu keeps the list; ids are checked;
     - the command palette: the entry is marked "Switch to Raw" (`aria-disabled`) and does not run;
     - the toolbar and in-app menus: disabled;
     - shortcuts and anything else reaching the dispatcher: refused with "… changes the text: switch to raw first".
   - Still available: Undo, Redo, Validate, Beautify, Minify, Save, navigation and search. Replace from the Find window still switches to Raw first.
   - Corrected: plan §4.7, the user guide's Tree section, `ARCHITECTURE.md`, and step 6 below.
3. **`tokenize_xml` fix split out.** It is now its own signed-off `fix(core)` commit, with its tests, before the M56 commit. Its content is exactly what M56 had. It builds and passes on its own: `cargo test -p nulis-core --lib format_tools` gave 4 passed, and clippy was clean with the rest of the work stashed.
4. **Smaller row table.**
   - Spans are `u32` (`Span`, built with a checked `try_from`; a span that does not fit refuses the tree with the size-limit reason, never wraps). The builders keep `usize` while building (`Draft`), and `Builder::push` converts. A row is now **52 bytes** instead of 88. A test checks the size and the refusal.
   - One tokenizer pass for a plist: `plist_tools` now has `plist_tokens` and `validate_plist_tokens`, which validates and hands the tokens back. Tree's plist build uses them instead of validating and then tokenizing again. `validate_plist` is unchanged for its other callers. This was a small change (one function split in two), so I made it.
5. **App build.** Built with `npx tauri build --bundles app` and copied with `ditto` to `~/Desktop/Nulis.app` (signature verified with `codesign --verify --deep --strict`). I cannot drive the app's interface from here, so I did not run it or do any step of "Trying it by hand". The files I measured are in `~/Desktop/Nulis Tree samples/` (`big.plist` and `big.xml`, about 7.94 MiB each, and `rows.xml` with 989,001 rows), written by `NULIS_MEASURE_WRITE`.

## Checks run (macOS, 2026-12-25, after the review fixes)

- `cargo fmt --all --check`: exit 0.
- `cargo clippy --workspace --all-targets --locked -- -D warnings`: exit 0.
- `cargo test --workspace --locked`: 499 passed, 0 failed, 2 ignored (the two measurements below).
- `npm run lint`: exit 0.
- `npm run typecheck`: exit 0.
- `npm run test`: desktop 31 files, 310 tests passed (285 before this milestone); plugin SDK 1 file, 2 tests passed.
- `npm run frontend:build --workspace @nulis/desktop`: built. Vite printed its chunk-size warning (over 500 kB), which is not new in this milestone.
- `.github/scripts/check-links.py`: 0 broken links in 88 Markdown files.

New tests:
- Core: 15 for the index (plus 1 ignored measurement), 8 for the editor commands, 1 for the session; 2 for the XML checks, in the fix commit.
- Interface: 12 in `StructureView.test.tsx`, 6 in `App.test.tsx` (Tree and Raw), 3 in `EditorViewport.test.tsx` (requests before the first viewport), 3 in `useStructureModes.test.tsx`, 1 in `session.test.ts`.

## Measurements (change 3)

Release build on this Mac. Time comes from `crates/nulis-core/tests/structure_measure.rs` (ignored), two runs each. The workspace forbids `unsafe`, so there is no counting allocator. Peak memory is macOS's "maximum resident set size" from `/usr/bin/time -l`, for the same run with and without building the tree. Retained size is the index's own tables: measured by the ignored lib test `kept_index_size` for the plist, and computed (rows × 52 bytes + 4 bytes per child link) for the others.

| File | Rows | Build | First page | Full filter | Peak, without → with tree | Kept after build |
| --- | --- | --- | --- | --- | --- | --- |
| plist, 7.94 MiB | 265,532 | 42–43 ms | 0.01 ms | 17 ms | 14.1 → 97.7 MB | tables 14.9 MB (measured) + 8.3 MB text |
| XML, 7.94 MiB | 553,742 | 38–39 ms | 0.01 ms | 38 ms | 14.8 → 113.3 MB | about 31 MB tables (computed) + 8.3 MB text |
| near the row limit, 3.77 MiB | 989,001 | 22–24 ms | 0.01 ms | 34 ms | 10.4 → 120.6 MB | about 55 MB tables (computed) + 3.8 MB text |

Before the review fixes, the same runs gave:

| File | Build | Peak, without → with tree | Kept after build |
| --- | --- | --- | --- |
| plist | 77–83 ms | 12.7 → 164.8 MB | 24.4 MB tables |
| XML | 38 ms | 12.7 → 131.1 MB | about 51 MB tables |
| near the row limit | 24–25 ms | 8.9 → 154.6 MB | about 91 MB tables |

How to read these numbers:
- **Before the tokenizer fix**, the same plist took 700 s and the XML 257 s to build.
- The plist build halved because it no longer tokenizes twice; its peak fell by about 67 MB for the same reason and the smaller rows.
- The baseline without the tree is 1–2 MB higher than in the first M56 run. Nothing in the "without" path changed, so I read it as run-to-run variation, but I have not proven that.
- The peak is now mostly the token list (40 bytes per token, 1.48 million tokens for the plist), which is freed after the build.

## Differences from the plan

1. **Two more commands.** `structure.resolve` finds expanded and selected rows again by path after a Raw edit (change 2). `structure.details` returns a row's whole value (up to 1 MiB) and its path for Copy Value and Copy Path, since rows show at most 200 characters. The plan named four commands.
2. **A menu command** for the switch: `view.toggleStructureMode`, **View ▸ Tree View**, and the native View menu. The plan said "the switch command" without naming one.
3. **The `tokenize_xml` fix** above. Without it, opening Tree on an 8 MiB file took minutes.
4. **No counting allocator.** `unsafe_code = "forbid"` rules it out, so peak memory is measured from outside the process.
5. **Hex while Tree is the mode:** the hex view wins while it is on. Turning it off returns to Tree. Plan §4.6 says `viewModes` decides Raw text or Hex; this keeps the Hex switch usable from Tree, as §4.7 asks.
6. **Small additions to the keyboard.** In the filter list, Enter shows the selected match in the full tree. Shift F10 or the Menu key opens the row menu. Ctrl/⌘ C copies the value.
7. **Live highlighting** from the Find window, which runs while typing, does not leave Tree. Find Next, Replace and the other Find actions do switch to Raw.
8. **Labels.** The top plist value is labelled "Root". XML rows show `@name` for attributes, `?target` for instructions, and `comment`, `text`, `CDATA` and `DOCTYPE` for the rest.
9. **Text commands are off in Tree** (review, point 2) rather than switching to Raw as the approved plan said; plan §4.7 is corrected.
10. **A new Tauri command, `set_disabled_commands`,** so the native menus can show those commands disabled.

## Stale tree fix (review of pull request #40, 2026-12-25)

A code review of `f17c590` found that the cached tree was identified only by document and revision, and only closing a document dropped it. Three actions changed what Tree should show without a new revision number, so Tree could show the old file, the old decoding or the old kind. The owner's three tests failed on `f17c590`. I added them first and saw them fail: `a_reload_shows_the_new_file`, `an_encoding_change_rebuilds_the_tree`, `a_language_change_rebuilds_the_tree`.

1. **A reload never reuses a revision.**
   - `reload` builds the new document with `PieceTable::rebased` at the old revision + 1, read under the sessions lock (`OpenedSource::into_document`). Opening a file still starts at 0.
   - A request made before the reload is now refused as stale, a tree request or a text edit alike.
   - Checked:
     - The clean state is tracked by content state, not by revision, so a reloaded document is still clean.
     - The undo history is new and empty, as before.
     - Recovery saves and restores the table's own revision and compares it with the saved clean revision, so it does not depend on 0.
     - The interface treats revisions as opaque strings; nothing compares one with `"0"`.
   - Test: `a_reload_never_reuses_a_revision_and_a_request_from_before_it_is_stale`.
2. **An encoding change, or a change of tree kind, starts a new revision.**
   - This is a change in behavior. `set_encoding` (only when the encoding really changes) and `refresh_language_state` (only when the tree kind changes: plist, XML, or none) call the new `Document::advance_revision`. It starts a new revision without touching the bytes, history or clean state.
   - The cache key alone is not enough. Your M57 requirement that an edit prepared before an encoding or View As change be refused needs the revision to change, because these actions keep the bytes.
   - As a result, a text edit sent at the old revision right after an encoding change is refused as stale, instead of being encoded under the new reading. The existing test `windows_1252_override_preserves_source_coordinates_and_encodes_input` now checks this and edits at the returned revision.
   - The interface already takes the new summary from both commands, and the text editor reloads when the revision changes.
   - A language change that keeps the tree kind (Markdown to plain text, say) keeps the revision.
   - Test: `a_request_from_before_an_encoding_or_kind_change_is_stale`.
3. **The cached tree has a complete identity:** revision, tree kind and encoding (`Identity` in `editor/structure.rs`).
   - All three are compared when reading from the cache.
   - All three are checked again after building, under the sessions lock.
   - A build that no longer matches is not cached, and the request is refused.
4. **A tree is cached only under the sessions lock.** Closing removes the session under that lock before it drops the tree, so a document that closes while its tree is built is never cached.
   - Test: `a_tree_built_while_its_document_closes_is_not_kept` (20 rounds of building on one thread while closing on another).
   - It checks the rule, but the old race (between the check and the insert) is too narrow to hit reliably. This test did not fail before the fix.
5. **Interface.** `StructureView` reads the tree again when the document's encoding, language or tree kind changes, as well as its ID or revision.
   - Tests:
     - a reload while Tree shows;
     - an encoding change, even with an unchanged revision (this one fails without the fix);
     - View As another tree kind.
   - Encoding and View As are changed from a pane in Raw. Their menus are in the text editor's toolbar.
6. **One ellipsis.** The core no longer adds "…" to a shortened value. A row's `value` holds only the value's first 200 characters, `valueTruncated` marks it, and the interface adds the ellipsis.
   - Tests: `long_values_are_shortened_for_display` (core) and "a shortened value ends with one ellipsis".

Checks after the fix (macOS):
- `cargo fmt --all --check` and clippy: clean.
- `cargo test --workspace --locked`: 505 passed, 0 failed, 2 ignored.
- `npm run lint` and `npm run typecheck`: clean.
- Vitest: desktop 31 files, 314 tests; SDK 2 tests.
- `frontend:build`: green.
- Links: 0 broken.

## Manual check (owner, 2026-12-25)

The owner tested the review build (`~/Desktop/Nulis.app`, commit `8f4d6e2`) by hand on macOS, including the large, over-limit, deep, broken and edge-case samples, and reported that it works as expected. **M56 is accepted.**

## Not tested

- The native menu items actually greying out. `set_disabled_commands` passes clippy and the interface is tested to send the right list, but no test runs the real menu.
- Virtualization in a real web view with a million rows: jsdom has no layout. One test scrolls past the first page of 1,200 rows and checks that the second page loads.
- Screen readers. The `treegrid` attributes are asserted, but no reader was run.
- Windows-1252 in the interface. It is tested only in the core.
- Windows and Linux.
- The retained size of the XML and near-limit indexes was computed, not measured.
- Undo and Redo from Tree reach the core but have no Tree-specific test.

## Trying it by hand

The build is `~/Desktop/Nulis.app` (0.6.0, this branch). It shares its settings and sessions with `/Applications/Nulis.app` (both are `com.nulis.editor`, stored in `~/Library/Application Support/com.nulis.editor`). Quit the installed copy first and do not run both at once. Copy `sessions/`, `themes/` and `config.json` from that folder first if you want to keep your session exactly as it is.

1. Open a `.plist`, for example any `Info.plist` from an app bundle. It opens in **Tree** with the root row selected.
2. Use → and ← to expand and collapse, ↑ and ↓ to move, Home and End. Type in **Filter keys and values**, select a match, and press Enter: the full tree shows it with its parents expanded.
3. Right-click a row: **Copy Value** and **Copy Path** (for example `/CFBundleIcons/CFBundlePrimaryIcon`). Then **Show in Raw**: the caret is at that row in the text. The status bar does not show the document as modified.
4. In Raw, delete an entry above an expanded dictionary and click **Tree**. The dictionary is still expanded. Delete the first item of an expanded array of dictionaries: that item collapses.
5. Quit and reopen. The file comes back in the mode you clicked last. A **Show in Raw** is not remembered.
6. **Commands that change the text are off in Tree.** With Tree showing:
   - open the **Format** menu: the case, indentation, comment, sort, Base64, number, column and line-ending items are greyed out;
   - in the **Edit** menu, the line items and **Paste from History…** are greyed out; in **Search**, **Toggle Bookmark** and **Delete Bookmarked Lines** are;
   - open the command palette and type "sort": **Sort Lines Ascending** shows "Switch to Raw" and does nothing when chosen;
   - press a Format shortcut (for example the one for Upper Case, if you have one set): the status bar says it changes the text and to switch to Raw first;
   - still working from Tree: Undo, Redo, Save, Validate, Beautify, Minify, Go to Line.
   - Click **Raw**: all of them are enabled again.
7. **Find from Tree.** In Tree, press F3 before searching: the Find window opens and Tree stays. Search for a key in the Find window and press Find Next there: Raw shows the match. Click **Tree**, select a row further down, and press F3: Raw shows the next match after that row. Run **Search ▸ Find Next** from Tree: the same.
8. Break the file (delete a `</dict>`), switch to Raw, then click **Tree**. The view stays in Raw with the caret at the problem and the reason in the status bar.
9. Open an `.xml` file. It opens in Raw; click **Tree**. Check attributes, comments, CDATA and mixed content (shown read-only).
10. **The two 8 MiB files:** open `~/Desktop/Nulis Tree samples/big.plist` and `big.xml`. Tree should open in well under a second. Press End (or drag the scrollbar to the bottom) on the expanded top array: the last rows load and show. Filter for `Item 37900` in the plist (it has items 0 to 37,932).
11. **Near the row limit:** open `rows.xml` and click **Tree**; expand `r` and press End.
12. **Two panes on one document:** open `big.plist`, then split the view (View ▸ Split Editor Right) so both panes show it. Both show Tree; switching one to Raw switches both. Edit in Raw in one pane; back in Tree, both panes show the change.
13. Optional: `cargo test -p nulis-core --release --test structure_measure -- --ignored --nocapture` and `cargo test -p nulis-core --release --lib kept_index_size -- --ignored --nocapture` repeat the measurements; add `NULIS_MEASURE_WRITE=<folder>` to the first to write the files again.

## Next

M57, plist editing, waits for the owner's approval.
