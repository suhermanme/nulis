# M57 handover — editing property lists in Tree

Second milestone of `docs/IMPROVEMENT_PLAN_7.md` (ADR-0027), approved by the owner on 2026-12-25 once CI was green on M56 (pull request #40, all 14 checks). Branch `feat/plist-editing-m57`, rebased onto `feat/structure-tree-m56` at `f780ca7` (the stale-tree fix from the review of pull request #40). Three commits:
1. The core (`feat(core): plist edits in Tree as splices (M57 core)`).
2. The interface, measurement and docs.
3. The stale-tree fix carried into Tree edits (see "Carried from the M56 stale-tree fix" below).
4. The fixes from the owner's review of `d7d9360` (see "Review fixes" below).
5. The small fixes from the owner's review of `8f08ebf` (see "Second review fixes" below).
6. Tree no longer jumps to the first row after an edit (see "Tree jumps to the first row after an edit" below).

The branch is pushed for review. The version is unchanged (0.6.0).

M57 is the first milestone that changes files. Every Tree edit is a splice of the text: no whole-text replacement and no Beautify. Each edit is one undo step, is checked against the revision it was read at, and is checked to leave a valid property list before anything changes.

## What changed

**Core**
- `editor/splices.rs` (new): `apply_splices(session, batch, caret)`, the one edit path for byte ranges (plan §4.9).
  - It refuses, changing nothing:
    - more than `MAX_EDIT_BYTES` (1 MiB) of inserted bytes;
    - a range that runs backwards;
    - a range past the end;
    - overlapping or identical ranges;
    - a read-only document.
  - It applies the batch with `replace_many` as one undo step.
  - It moves bookmarks and records the bookmark edit.
  - It resets the navigation index, preferred columns and rectangular selection.
  - It sets the caret the caller chooses (`CaretAfter::EndOf` or `At`).
  - `replace_range` is now a caller, and its behavior is unchanged: all existing tests pass.
- `structure/edit.rs` (new): the planner. It turns a `StructureEdit` into text splices, plus the row to select and a `Remap` of how rows moved.
  - Edits:
    - `setKey` and `setValue`. Values are escaped and checked with the plist tools' rules, through the new `plist_tools::scalar_problem`.
    - `changeType`: lossless in place, otherwise it returns a question.
    - `add`, `delete`, `duplicate`, and `move` up or down.
  - Comment rules (plan §4.12):
    - A comment after the value on its line belongs to the row.
    - A comment directly above, on its own line with no blank line between, belongs to the row.
    - A comment between key and value is inside the row's span.
    - Section comments and comments before a closing tag stay in place.
  - New rows copy the neighbor's indentation and the document's first line ending.
- `editor/structure/edit.rs` (new): `structure.edit`.
  - It refuses, in the core: anything but a property list, a read-only document, a stale revision.
  - It builds the index of the edited text and refuses the edit if that fails.
  - Under the lock it re-checks the revision, encodes the splices at document bytes (`encode_text` and the offset map, so Windows-1252 works and a character it cannot store is refused), and applies them.
  - It caches the checked index for the new revision.
  - It records a `StructureMove` for the edit; undo and redo record theirs in `history_action`.
- `structure.resolve` takes an optional `fromRevision` and applies the recorded moves to a pane's paths before resolving them.
- `execute_command` refuses `structure.edit` while a macro records (plan §4.11).
- `nulis-document`: `EditHistory::content_state()`, so undo and redo can tell which content an edit record belongs to.
- IPC protocol 50 → **51** (`structure.edit`, `fromRevision`).

**Interface**
- `StructureCellEditor.tsx` (new):
  - Keys: Enter commits, Escape cancels, Tab and Shift+Tab commit and open the next or previous cell.
  - Boolean and Type use a select.
  - Data has a **Base64 | Hex** switch, and the commit says which format was typed.
- `StructureView.tsx`:
  - Cell editing: Enter or a double-click on the Value cell, F2 or a double-click on the Key cell, a double-click on the Type cell.
  - The row menu has Edit Key, Edit Value, Change Type…, Add Item After, Add Item Inside, Duplicate, Move Up, Move Down and Delete. An action that does not apply is disabled.
  - Keys: ⌘/Ctrl+Enter adds an item after the row, ⌘/Ctrl+Shift+Enter adds one inside, ⌘/Ctrl+D duplicates, Alt/⌥+↑ and ↓ move, Delete or Backspace deletes.
  - A confirmation dialog appears when the core asks a question.
  - Refusals appear in the status bar.
  - A read-only document, or a view without `onDocumentChange`, offers no edits.
  - The Type column now says Integer or Real instead of Number, to match Change Type.
- `useStructureTree.refresh(fallback, selectByte)`:
  - It sends `fromRevision` (the revision the pane last read).
  - The pane that made the edit selects `selectByte` (the edited, new or next row).
  - The other panes keep their own selection through the recorded moves.
- `App.tsx`: wires `onDocumentChange={upsertDocument}`. The dirty document is then checkpointed by App's existing effect (plan §4.10).
- `contracts.ts`: IPC 51, plus `PlistType`, `StructureEdit` and `StructureEditResult`.
- `styles.css`: the cell editor, with theme tokens only.

**Docs:**
- `USER_GUIDE.md`: a new "Editing a property list in Tree" section, the Read-Only mode list, and the Limits row.
- `FEATURE_PARITY.md`, `LANGUAGE_CAPABILITIES.md`.
- `ARCHITECTURE.md`: a new "Tree editing (M57)" section.

## Checks run (macOS, 2026-12-25)

- `cargo fmt --all --check` and `cargo clippy --workspace --all-targets --locked -- -D warnings`: clean.
- `cargo test --workspace --locked`: 534 passed, 0 failed, 3 ignored (the measurements). That is 29 more than M56 with its fix.
- `npm run lint` and `npm run typecheck`: clean.
- Vitest: desktop 32 files, 355 tests (314 on M56 with its fix); SDK 1 file, 2 tests.
- `npm run frontend:build --workspace @nulis/desktop`: green, with Vite's existing chunk-size warning.
- `python3 .github/scripts/check-links.py`: 0 broken links.

## What the tests cover

The owner's list, and where each item is tested.

1. **`apply_splices` first, before any interface work.** It was written and tested before any interface work, in the core commit (`editor/splices/tests.rs`, 5 tests):
   - several ranges change only their bytes, and are one undo step;
   - the caller chooses the caret;
   - bookmarks move with the text and come back on undo;
   - an empty batch is no edit;
   - every refusal changes nothing.
2. **For every kind of edit: bytes outside the edited ranges identical; one undo restores the original; one redo restores the edit.**
   - `editor/structure/edit/tests.rs` checks each edit with `check()`. It asserts:
     - the whole document's exact text after the edit (so every byte outside the range is compared);
     - that the result passes `validate_plist`;
     - the exact original bytes after one undo;
     - the exact edited text after one redo.
   - The kinds covered: key, string (with escaping), the 64-bit integer minimum, boolean, hex data, an array item, a type change (kept and confirmed), add (after a row with a trailing comment, inside an array, inside an empty `<dict/>`, beside two rows on one line), delete, duplicate, and move.
   - The fixture has a BOM, CRLF, tabs, a DOCTYPE, a tab before a value, multi-line data and comments in every position.
3. **Randomized test with a fixed seed.** `random_edits_keep_the_plist_valid_and_undo_restores_every_byte`:
   - It runs 500 random edits of every kind on that fixture, with seed `0x5eed_2026_1225_0057`; `NULIS_EDIT_SEED` overrides it.
   - After each applied edit the document passes `validate_plist`, still starts with the BOM, and has only CRLF line endings.
   - Each refusal leaves the snapshot unchanged, and none comes from the planner producing an invalid result.
   - More than 100 edits must apply.
   - Undoing them all restores the original bytes, and redoing them all restores the edited bytes.
   - I also ran it with 40 other seeds while writing it. The only failures were an applied-edit threshold set too high, which is now 100.
4. **A refused edit changes nothing.** `refused_edits_change_nothing` compares a snapshot before and after each refusal: the bytes, revision, unsaved mark, `can_undo`, `can_redo`, history length and bookmarks. The refusals:
   - stale revision, read-only document;
   - a non-number, 2^64, a bad date (which asks instead), a duplicate key (rename and add), bad Base64, odd hex;
   - deleting the top value, moving the first item up, an unknown row;
   - over 1 MiB inserted, a document over 8 MiB.
   - Also tested:
     - Windows-1252 refusal: in its own test.
     - Macro refusal: through `NulisCore` in `src/tests.rs`. The revision is unchanged, and the edit works after the recording stops.
     - The interface: "a refused edit shows why and changes nothing".
5. **Every comment position, and Windows-1252 text before the value.**
   - Every comment position:
     - Delete takes the comment above the row (the first row of a container) and the trailing comment.
     - Move swaps rows with their comments and leaves the blank-line section comment in place.
     - The comment between key and value stays with Count.
     - The comment before `</array>` stays.
     - Add after a row with a trailing comment goes after the comment.
     - Two rows on one line are covered for add and move.
   - Windows-1252 text before the value: `windows_1252_text_before_the_value_keeps_its_bytes`.
     - A key with é comes before the value.
     - € is written as 0x80.
     - Undo restores the original bytes.
     - A character 1252 cannot store is refused.
6. **After add, delete, duplicate, move, undo and redo, the right rows stay expanded and selected in every pane.**
   - Core: `rows_are_found_again_after_each_edit_and_its_undo_and_redo` resolves two panes' paths with `fromRevision` after each step. A deleted row comes back as `None`.
   - Interface (`StructureView.test.tsx`):
     - Two panes, with edits inside an expanded array: add, undo, redo, delete, duplicate from the other pane, move, undo, redo. After each step both panes are checked: rows, expanded state and selection.
     - Deleting and moving a row above expanded ones, in two panes, through undo and redo.
     - Enter edits a value at the row's revision, and the row stays selected.
     - F2, Escape, and Tab across cells.
     - The confirmation dialog, with Cancel and confirm.
     - The row menu: Add Item Inside and Delete. The top value cannot be deleted or moved.
     - Read-only documents.
   - `StructureCellEditor.test.tsx`: Base64 and hex, and a single commit on Shift+Tab.
   - App: "a Tree edit marks the document unsaved and is checkpointed for recovery".

## Measurement (change 7)

`crates/nulis-core/tests/structure_measure.rs`, `one_tree_edit_time_and_memory`, release build, macOS. The test opens the 7.94 MiB, 265,532-row property list from M56 with Tree open: the top array is expanded, and the item in the middle is expanded and selected. It then times what happens from the request Enter sends to the updated row:

- the `setValue` edit of that item's `Count`;
- `structure.state` at the new revision;
- `structure.resolve` of the expanded rows with `fromRevision`;
- `structure.locate` of `selectByte`;
- the row's page from `structure.children`.

| | Run 1 | Run 2 | Run 3 |
| --- | --- | --- | --- |
| Edit | 43 ms | 45 ms | 43 ms |
| Edit to updated row | 43 ms | 45 ms | 43 ms |
| Peak footprint (`/usr/bin/time -l`) | 180.9 MB | 180.7 MB | 180.9 MB |

With `NULIS_MEASURE_EDIT=0` (the same file, tree and reads, without the edit) the peak footprint is 96.1 MB. These runs are after the rebase. Before it the numbers were the same within 2 ms and 1.5 MB.

- **Time.** Nearly all of the time is the edit: it builds and checks the index of the edited text. The reads after it take under 1 ms, because that index is cached for the new revision.
- **Memory.** One edit adds about 84 MB at its peak. That is building the checked index (about what opening Tree costs, see M56) while the current revision's index is still alive, plus the edited text.
- **Not measured.** This is the core's share only. The IPC round trips and React's render of the row are not timed, and I have not tried the edit in the app.

How to run it:

```text
cargo test -p nulis-core --release --test structure_measure --no-run
/usr/bin/time -l target/release/build/nulis-core/*/out/structure_measure-* one_tree_edit --ignored --nocapture
```

## Carried from the M56 stale-tree fix (2026-12-25)

The review of pull request #40 found that Tree's cached tree could be stale after Reload from Disk, an encoding change or View As. That is fixed on M56 in `f780ca7`. The fix makes the revision change on all three, and keys the cached tree by revision, tree kind and encoding (see the M56 handover). I rebased M57 onto it. The only conflict was the two branches' added tests at the end of `StructureView.test.tsx`, and I kept both. Then the five checks you asked for.

1. **Reload, then edit.** `after_a_reload_an_edit_lands_on_the_right_entry_of_the_new_file`.
   - The test opens a plist, reads Tree, adds an entry above `Count` outside Nulis, and reloads. `Count` now has another row id.
   - It then edits `Count` at the new revision. The result is the new file with only that value changed, and one undo gives back the new file's bytes.
   - This passed as soon as the rebase was done, because the M56 fix covers it.
2. **An edit prepared before a reload, an encoding change or View As is refused, and changes nothing.**
   - Test: `an_edit_prepared_before_a_reload_encoding_change_or_view_as_is_refused`.
   - Each case is refused as a stale revision, and the bytes, revision, unsaved mark and history are compared with a snapshot. View As XML refuses the edit as not a property list; switching back to plist refuses it as stale.
   - `structure.edit` now carries the tree's full identity into its locked step. There it checks revision, kind and encoding again, and caches the checked tree for the new revision before releasing the lock. Before, the cache was written after the lock, and keyed by revision only.
   - The test passed after the rebase. The identity check under the lock is a second guard; a test cannot reach it, because the revision changes first.
3. **Row moves never cross a reload, an encoding change or View As.**
   - What changed: `forget_structure_moves` clears the recorded moves and drops the remaps kept in the undo and redo entries. Reload, an encoding change and a tree-kind change call it.
   - What was wrong without it: a remap kept in an undo entry could still be recorded when that Tree edit was undone after an encoding change, and a pane would then apply a remap from before the change. I confirmed this by turning the function off: the test failed there, with the old remap.
   - What the test checks (`row_moves_never_cross_a_reload_an_encoding_change_or_view_as`), for each of the three changes:
     - no chain from before the change to after it;
     - the move list is empty;
     - an undo after the change records no move;
     - a pane's rows are found again by the M56 rule.
   - Bounded and dropped on close: `row_moves_are_bounded_and_dropped_on_close` (80 moves keep the last 64; after closing, the document is unknown). This already passed.
4. **Editing a long value.**
   - Rows hold at most 200 characters, with no ellipsis since the M56 fix. The cell editor opens with the full value from `structure.details`.
   - A value too large to copy (over 1 MiB) is refused with the core's message, and the editor does not open.
   - Confirming without a change sends no request: the cell editor now reports `changed: false`.
   - Confirming with a change sends the whole new value.
   - Tests: the core's `a_long_value_is_edited_from_its_full_text` (260 characters), plus the interface tests "a long value is edited from its whole text; confirming it unchanged sends nothing" and "a value too large to edit in Tree is refused before the editor opens".
   - The core test already passed. The interface already opened the full value; skipping the request is new.
5. **Confirming a cell without changing it.**
   - `set_value` now checks for no change first, before validating, and by meaning:
     - strings, numbers and dates: the same decoded text;
     - Booleans: the same truth (`YES` and `<true></true>` included);
     - Data: the same bytes, whether typed as Base64, hex or across several lines.
   - Test: `confirming_a_value_written_in_an_unusual_way_changes_nothing`. It covers CDATA with `&#65;&#x42;`, `0x1F`, ` 1.50 ` with spaces, `<true></true>`, Base64 over several lines, the same Data typed as hex, and `YES`. After each, a snapshot shows no edit, no undo step and no unsaved mark.
   - With the old check the test failed: confirming `<true></true>` rewrote it as `<true/>`. The old check also compared Data by its element text, so multi-line Base64 would have been rewritten on one line. I didn't run that case separately, because the test stops at its first failure.
   - Interface: "confirming a key or value without a change sends nothing, and Tab still moves on".

## Review fixes (owner's review of `d7d9360`, 2026-12-25)

The review ran 9,600 random edits against Python's XML parser, and the edit engine held up. It found four problems in and around the cell editor. For each one I first wrote tests, saw them fail on `d7d9360`, then fixed the problem. Starting a new revision on an encoding or tree-kind change stays, as you accepted.

1. **Multi-line strings lost their line breaks (data loss).**
   - The cause: the cell editor was an `<input>`, and inputs drop line breaks.
   - Every text cell is now a `<textarea>`. Enter saves, Escape cancels, Tab moves on. In a string or a key, **Shift+Enter** starts a new line.
   - A hint under the cell says "Enter saves, Shift+Enter starts a new line, Escape cancels". Other types say "Enter saves, Escape cancels". The hint is linked to the text box with `aria-describedby`.
   - Pasted line breaks are kept, also when the value started on one line. A cell whose type cannot hold them (Integer, Real, Date) keeps them as typed, and the core refuses the value with its reason. Lines are never joined. Data ignores whitespace, as Base64 allows.
   - Rows stay one line high. An editor with several lines (or a hint, or a reason) lies over the rows below, up to eight lines, then scrolls. It opens upward when there is less room below it in the tree than above. The edited row is drawn above its neighbors.
   - **How line breaks inside values are written:**
     - A line break is written with the document's own line ending, so CRLF in a CRLF file.
     - Reading follows XML: CRLF and a lone CR in the file read as LF. That way a CRLF file's multi-line value shows with LF, compares equal when confirmed unchanged, and round-trips.
     - A CR that is not part of a line break is written as `&#13;`, and `&#13;` reads back as CR. (Since the second review the cell does not open such a value at all; see below. The core rule still holds for any other caller.)
     - The reading rule lives in `decode_entities`, so keys, values, the filter and key matching all agree. CDATA follows it too, through `plain_text`.
   - Tests:
     - core `changing_one_character_of_a_multi_line_value_keeps_every_line_break` (CRLF and LF files; confirming unchanged is no edit; one character changed keeps every line break; undo restores the bytes);
     - core `a_lone_cr_is_written_as_a_reference_and_reads_back_as_typed` (also a key with a line break);
     - interface: "a multi-line string keeps every line break when one character changes", "Shift+Enter adds a line instead of saving, and the cell says so" (pasted CRLF text is kept), "a key with a line break opens in an editor that keeps it", and "a multi-line value edited in Tree keeps every line break".
2. **The hex switch turned bad digits into zeros (data loss).**
   - `hexToBase64` follows the core's rules: whitespace is ignored, a leading `0x` is allowed, and the rest must be complete pairs of 0-9 and A-F.
   - Anything else (`48 zz`, `48 6Z`, `48 6`, `0x`) stays as typed, stays in Hex, and the cell says "Hex needs complete pairs of digits 0-9 and A-F".
   - Bytes are turned into Base64 in 32 KiB chunks, and hex is built without one huge spread.
   - Tests: the four bad inputs, `0x4869`, and 1,000,000 bytes to hex and back with no loss.
3. **Characters XML does not allow were written.**
   - The core refuses them in keys and values (set, add), and names the character: "The text contains U+0007, a character XML does not allow; nothing was changed". The allowed set is XML 1.0's.
   - **Validate now reports them in existing files** (`format_tools::check_characters` and `check_references`). It reports raw characters anywhere in the document, including in attributes, comments and CDATA. It also reports numeric references that name one, such as `&#0;`, `&#x1B;`, `&#xFFFE;`, `&#xD800;` and `&#99999999999;`.
   - Validate and the edit's safety check share this tokenizer, so a file that already contains such a character now opens in Raw at the character, with the reason. Before, it showed in Tree. Tree's own edits can't create such a file.
   - The raw check is one pass over the bytes. On the 7.94 MiB samples, opening Tree went from 42–43 to 46 ms (plist) and from 38–39 to 43 ms (XML). One edit went from 43–45 to 46–47 ms.
   - A lone CR in a value: see point 1.
   - Tests: core `characters_xml_does_not_allow_are_refused_by_name` (U+0007, U+0000, U+001B, U+FFFE, U+FFFF, U+000B, each through a set value, a set key, an added key and an added value, with nothing changed), and `xml_refuses_characters_it_does_not_allow_raw_or_as_references` (positions, and allowed edge cases such as `&#9;`, `&#x10FFFF;`, `&#0000065;`, a BOM, emoji).
4. **A refused value threw away what was typed.**
   - The cell now waits for the core. If the core refuses, the cell stays open with the typed text, the reason is shown under it (`role="alert"`, linked with `aria-describedby`), and the text box is marked `aria-invalid`. Enter tries again, Escape cancels.
   - **Clicking elsewhere** saves too. If the core refuses, the cell stays open with the text and the reason. It does not take the focus back, and leaving it again with the same text does not ask the core again. It stays until you return and press Enter or Escape, or start another edit (which discards it).
   - **An unfinished edit is never saved by being taken away.**
     - If another pane changes the document, Tree reads it again, closes the cell without saving, and the status bar says "The document changed, so the unfinished edit in Tree was not saved".
     - The row being edited stays rendered while it is scrolled out of view, so its text is kept.
     - A cancelled or removed editor ignores the blur that closing it causes, so moving the focus back to the tree never saves it.
   - Tests:
     - "a refused value keeps the cell open with the typed text and the reason beside it" (editor);
     - "a refused edit keeps the typed text with the reason beside it, and changes nothing" (view, then corrected and saved from the same cell);
     - "clicking elsewhere with a refused value leaves the cell open, unfocused, with the reason" (editor), and "clicking another row with a refused value leaves the cell open with the reason; Escape cancels it" (view);
     - "an unfinished edit is not saved when another pane changes the document";
     - "an unfinished edit keeps its text while its row scrolls out of view";
     - "an editor taken away (a re-read, a closed view) never commits". This one already passed on `d7d9360`.

Every new test except that last one failed on `d7d9360`: 4 core tests and 12 interface tests.

## Second review fixes (owner's review of `8f08ebf`, 2026-12-25)

The four fixes above were accepted. Five small problems followed. For each I wrote a test first, saw it fail on `8f08ebf`, and then fixed it.

1. **StrictMode.**
   - The problem: `main.tsx` renders inside `<StrictMode>`, which mounts components twice in development. The first mount's layout cleanup set `gone`, and the second mount never cleared it, so Enter and Escape did nothing in `npm run dev`. Release builds were not affected.
   - The fix: the layout effect sets `gone.current = false` when it runs.
   - Test: "Enter and Escape work under StrictMode, as the app runs in development".
2. **Input methods.** Enter, Escape and Tab are ignored while `event.nativeEvent.isComposing` is true, as in the text editor. Test: "Enter, Escape and Tab are ignored while an input method is composing".
3. **Empty Data.** `hexToBase64` treats no digits (empty, spaces, or a bare `0x`) as empty Data, as the core does. Test: "empty Data switches to hex and back as empty Data". The earlier bad-hex test now uses `0x4` instead of `0x`, which the core accepts as empty.
4. **A lone CR.**
   - The problem: a text box turns a lone CR into LF.
   - The fix: a key or value that contains a CR (from `&#13;` in the file) is not opened in the cell. A dialog says why ("This value can't be edited in Tree", the carriage return, and that a text box would turn it into a line break) and offers **Show in Raw**, which puts the caret at the row. Nothing is changed.
   - Test: "a value holding a carriage return is not edited in the cell; Show in Raw is offered".
5. **Duplicate's key.**
   - The fix: `duplicate` writes the new key with `escape_text`, so a line break in a key follows the document's line ending. `escape` had no callers left and is removed.
   - Test: core `a_duplicated_key_with_a_line_break_follows_the_document_line_ending` (CRLF file: the copy is `<key>two\r\nlines copy</key>`, only CRLF line endings, valid).

## Tree jumps to the first row after an edit (owner's report on `107b367`, 2026-12-25)

The document was always edited correctly; only the view was wrong. After Move Up (and Undo, Duplicate, Delete and the rest), Tree sometimes lost the selection and jumped to the first row, depending on timing.

**Cause 1, the selection was lost.**
- The problem: `loadPage` returned `null` when the same page was already being read. After an edit, the effect that loads expanded rows' first pages could ask first, and `revealAncestry` then gave up without selecting or scrolling.
- The fix: a running request is kept, and a second caller gets the same promise.
- Requests are kept per store (below). An older revision's request can neither answer for nor remove a newer one, and a request ends by removing only its own entry.
- With only this change, every timing test kept the right selection, as you found.

**Cause 2, the tree was emptied on every edit.**
- `refresh` no longer clears anything first. It reads the new revision into a store of its own (pages, parents, rows by ID, requests being read), while the old rows stay on show. Then it switches once.
- Before the switch it loads:
  - the top page;
  - the page holding each expanded row, so lines are counted right above and below the view;
  - the selected row's ancestors;
  - the row that was at the top of the view, and its ancestors;
  - every page the view will show, plus one screen above and two below.
- **The place on screen.** The view passes its top row and how far that row is scrolled past the top. After the switch, a layout effect puts that row at the same offset, so rows added or removed above the view move nothing on screen. It then scrolls only if the selected row would be out of sight, and only as far as needed. All of this happens before the browser paints the new rows.
- **A scroll by hand during a refresh is kept.** If the view was scrolled while the refresh ran, the switch leaves it where it is. The "show the selected row" effect now acts once per request, instead of on every change of the row's line, so it does not pull the view back either.
- **Old row IDs never meet the new revision.** Until the switch, `tree.revision()` is the revision of the rows on show, and every request that names a row (edit, Copy, details, expand) sends it.
  - So a key pressed during a refresh acts on the visible row at its own revision. Because that revision is old by then, the core refuses it as stale and nothing changes. A held Alt+Up therefore moves once per refresh, and the repeats in between are refused, with the reason in the status bar.
- **The newest wins.** Each refresh takes a number, and only the newest may switch. A newer one starts from the rows still on show, so the expanded rows and the selection carry over through the core's move history.
- **The user's choice wins.**
  - If you choose another row, or expand or collapse one, while a refresh runs, it reads again from that.
  - If you choose another row while an edit is on its way, the edit's own choice of row is dropped, and your row is found again instead.
- **Where it applies.** All of this applies to every refresh: edits from this view and from another pane, Raw edits, undo and redo, and reloads from disk (rows matched by path).

Tests, all written first: the fake core can now delay each answer. Seven timings are tried: pages slow, pages fast, state slow, resolve slow, and three seeded random ones.
- "Move Up in item 0 / 1500 / 2999 of 3,000 keeps the moved row selected, at every timing, and the tree never empties" (three tests). Each runs every timing. A `MutationObserver` checks that the tree never shows fewer than four rows.
- "Undo, Redo, Duplicate, Delete, Add and a value edit keep the right row selected in two panes, at every timing".
- "holding Alt+Up and pressing Undo quickly: the newest revision wins, with the row and expanded rows kept".
- "rows added or removed above the view keep the top row at the same place on screen" (`scrollTop` arithmetic, which jsdom can check).
- "a row selected or collapsed while the tree is read again stays so after the switch".
- "a key pressed while the tree is read again acts on the row that was visible, or does nothing". This one already passed on `107b367`, because the old code emptied the tree, so the key found no row. It guards the new code, which keeps old rows on show.
- "after a reload from disk, the place is kept where rows can be matched". This one also passed on the old code in jsdom, and is kept as a guard.
- "scrolling by hand while the tree is read again is kept". I wrote this one after a first version of the fix and saw it fail there: the switch put the view back. It is fixed as described above.

The first seven failed on `107b367` and pass now.

**In a real browser.** I built a throwaway page with the real `StructureView`, `styles.css` and the fake core answering after 0–7 ms (seeded random). I ran it in headless Chrome at 800×600 under StrictMode: Move Up on the second entry of item 0, 1,500 and 2,999 of 3,000, ten runs each. The page sampled the DOM every 4 ms. The page was deleted afterwards and is not in the repository. The fix row is from the final code; an earlier run, before the scroll-by-hand change, gave the same numbers.

| | Selection lost | Scroll moved | Tree empty | Never selected on opening |
|---|---|---|---|---|
| `107b367` | 6 of 17 | 7 of 17 (to the top) | 14 of 17 | 13 of 30 |
| this fix | 0 of 30 | 0 of 30 | 0 of 30 | 0 of 30 |

With the fix the selected row moved up exactly one row (24 px) on screen in every run, and the tree never showed fewer than 35 rows. On `107b367`, 13 of the 30 runs could not even start: Tree failed to select the row at the caret when it opened, also because of cause 1. The other 17 are counted above.

**What is still not right or not tested.**
- A refresh is a few round trips longer than before, because the view's pages are loaded before the switch rather than after. In return there are no blank frames.
- Not checked in the Tauri webview (WebKit on macOS) or on Windows and Linux. The browser run was Chrome.

## Differences from the plan

- **The remap stays in the core.**
  - What the plan said: §4.8 has `structure.edit` return a remap that every pane applies.
  - What I did instead: the core keeps each edit's remap in a bounded list of moves, recording the inverse on undo and the remap on redo. `structure.resolve` applies the list when a pane says which revision it last read (`fromRevision`).
  - Why: other panes, and an undo made in Raw or from the menu, never see the edit's response, while the core sees every change.
  - The behavior is what the plan asks. A pane that missed a move still falls back to the M56 rule: the list keeps the last 64 moves, and an edit made in Raw adds none.
- **Duplicate copies only the row.** The copy of a row does not include the comments above or after it.
- **Moving next to a row that shares a line.** For example `<string>a</string><string>b</string>`. The two rows' extents swap, so a comment can end up on the neighbor's line. The bytes outside the two swapped ranges are unchanged, and the result is valid (covered by the tests).
- **Keyboard shortcuts I chose, not in the plan:**
  - ⌘/Ctrl+Enter and ⌘/Ctrl+Shift+Enter to add;
  - ⌘/Ctrl+D to duplicate;
  - Alt/⌥+↑ and ↓ to move;
  - Delete or Backspace to delete.
  - They act only while the Tree grid has focus. The text editor's ⌘D and ⌥↑ are not mounted while Tree shows.
- **New items.** Add writes an empty string, keyed "New item" (made unique) in a dictionary, and opens its key, or its value in an array. Change its type afterwards with Change Type.
- **Type labels.** The Type column now shows Integer and Real instead of Number (an M56 label), to match the Change Type choices.

- **Encoding and View As start a new revision** (from the M56 fix). A Raw edit sent at the old revision right after either is refused as stale, like any edit that crossed another change.

## Manual check (owner, 2026-12-25)

The owner tested the review build (`~/Desktop/Nulis.app`, commit `c6b66c8`) by hand on macOS, including the fix for the jump to the first row after an edit, and reported that it works. **M57 is accepted.**

## Not tested

- The app by hand. Your manual check is the acceptance.
- The cell editor's look and position in a real window: the overlay over the rows below, opening upward near the bottom edge, and the hint and reason under it. jsdom has no layout, so tests check the behavior and attributes, not the placement.
- Typing Shift+Enter in a real text box. The tests check that it does not save, and that line breaks typed or pasted are kept; the browser inserts the line itself.
- A screen reader reading the hint and the reason. The `aria-describedby` links are tested, but no screen reader has been used.
- Windows and Linux by hand, and screen readers.
- The time from Enter to the updated row in the app, including IPC and rendering. Only the core's share is measured.
- The scroll position after an edit in the app's own webview (WebKit), with a mouse wheel or trackpad scroll during the refresh. It was checked in headless Chrome with a fake core only.

## Trying it by hand

The build is `~/Desktop/Nulis.app`. It shares settings, the session and recovery data (`com.nulis.editor`) with `/Applications/Nulis.app`, so quit the installed app first. To get the large samples again:

```text
NULIS_MEASURE_WRITE=<folder> target/release/build/nulis-core/*/out/structure_measure-* opening --ignored --nocapture
```

1. Open a property list with comments, CRLF line endings and a BOM. In Tree:
   - press Enter on a value, change it and press Enter;
   - press F2 on a key;
   - change a String "abc" to Integer and see the question;
   - add, duplicate, move and delete rows with the row menu and the keys.
2. After each edit, switch to Raw. Only the edited part should differ. Comments should follow the rules in the user guide, and line endings stay CRLF.
3. Undo and Redo after each edit, from the menu or with ⌘Z and ⇧⌘Z. Each is one step and restores the exact text.
4. Split the pane, so two panes show the same plist in Tree, with different rows expanded. Edit in one: the other keeps its rows expanded and selected. Also undo from Raw in a third pane.
5. Refusals. Each should show its reason, and the tab should not gain an unsaved mark:
   - type `abc` into an Integer;
   - type a key already used;
   - type an invalid date;
   - type odd hex into Data;
   - turn on Read-Only mode and try an edit;
   - start recording a macro and try an edit.
6. A Data value: open its editor, switch to Hex, type `48 69`, press Enter. Raw should show `SGk=`.
7. A property list stored as Windows-1252 (the status bar shows the encoding): edit a value to include €. Saving and reopening should keep it.
8. Reload from Disk while Tree shows, after changing the file in another editor. Tree shows the new file, and an edit lands on the right entry. Do the same after changing the encoding, or View As XML and back, from a pane in Raw. Tree reads the document again each time.
9. A string longer than 200 characters: its row ends with one "…". Enter opens the whole value. Enter again changes nothing (no unsaved mark).
10. The 7.94 MiB `big.plist`: edit a value deep in the array. The row should update without a noticeable pause.
11. Paste multi-line text (for example terminal output with colors) into a string. The line breaks stay. A control character such as ESC is refused, the cell keeps the text, and the reason names the character. Change one character in a three-line value in a CRLF file and save: Raw should show CRLF between the lines.
12. Type `twelve` into an Integer and press Enter: the cell stays open with the reason. Click another row: still open. Click back, press Escape: the old value. Type a key that already exists, then press Tab: the same.
13. In Data, switch to Hex, type `48 6Z`, then switch back. It stays as typed, with a note.
14. Start typing in a cell, then scroll far away and back: the text is still there. Start typing, then edit the same document in another pane: the cell closes, unsaved, and the status bar says so.
15. In the 7.94 MiB `big.plist` (or any long list), expand an item far down, select the second entry of its array, and hold Alt+Up for a moment, then press Cmd+Z a few times. The view should not jump or flash, the moved row should stay selected, and the row at the top of the view should stay where it is. Repeat near the first and the last item, and with a second pane open on the same file.
16. Edit, then quit without saving. On the next start, recovery should offer the edited text.

## Next

M57 is accepted (see "Manual check"). It is in pull request #41 against `main`, with CI green on all 14 checks; the owner merges it. M58 (XML editing) continues on `feat/xml-editing-m58`; see `M58_HANDOVER.md`.
