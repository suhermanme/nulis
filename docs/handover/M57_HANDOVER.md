# M57 handover — editing property lists in Tree

Second milestone of `docs/IMPROVEMENT_PLAN_7.md` (ADR-0027), approved by the owner on 2026-12-25 once CI was green on M56 (pull request #40, all 14 checks). Branch `feat/plist-editing-m57`, from `feat/structure-tree-m56` at `f17c590`. Two commits: the core (`feat(core): plist edits in Tree as splices (M57 core)`), then the interface, measurement and docs. Not pushed. The version is unchanged (0.6.0).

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
- `cargo test --workspace --locked`: 517 passed, 0 failed, 3 ignored (the measurements). That is 18 more than M56.
- `npm run lint` and `npm run typecheck`: clean.
- Vitest: desktop 32 files, 322 tests (310 before M57); SDK 1 file, 2 tests.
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
| Edit | 43 ms | 42 ms | 43 ms |
| Edit to updated row | 43 ms | 42 ms | 43 ms |
| Peak footprint (`/usr/bin/time -l`) | 180.9 MB | 179.5 MB | 179.5 MB |

With `NULIS_MEASURE_EDIT=0` (the same file, tree and reads, without the edit) the peak footprint is 96.0 MB.

- **Time.** Nearly all of the time is the edit: it builds and checks the index of the edited text. The reads after it take under 1 ms, because that index is cached for the new revision.
- **Memory.** One edit adds about 84 MB at its peak. That is building the checked index (about what opening Tree costs, see M56) while the current revision's index is still alive, plus the edited text.
- **Not measured.** This is the core's share only. The IPC round trips and React's render of the row are not timed, and I have not tried the edit in the app.

How to run it:

```text
cargo test -p nulis-core --release --test structure_measure --no-run
/usr/bin/time -l target/release/build/nulis-core/*/out/structure_measure-* one_tree_edit --ignored --nocapture
```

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

## Not tested

- The app by hand. Your manual check is the acceptance.
- Windows and Linux by hand, and screen readers.
- The time from Enter to the updated row in the app, including IPC and rendering. Only the core's share is measured.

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
8. The 7.94 MiB `big.plist`: edit a value deep in the array. The row should update without a noticeable pause.
9. Edit, then quit without saving. On the next start, recovery should offer the edited text.

## Next

Stop here for your review and manual check. M58 (XML editing) waits for your approval. Nothing is pushed or merged, and the version is unchanged.
