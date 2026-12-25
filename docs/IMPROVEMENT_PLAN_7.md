# Improvement plan 7: Tree and Raw modes for plist and XML (M56–M59)

**Status:** approved with changes by the owner on 2026-12-25 (all five §6 questions answered as recommended; the eight changes are folded in below). M56, M57 and M58 accepted (pull requests #40 and #41 merged; #42 open). M59 complete on branch `feat/binary-plist-m59`, waiting for the owner's manual check.
**Date:** 2026-12-25, against commit `c35b48c` (Nulis 0.6.0 plus unreleased work on `main`), branch `main`.
**Milestone numbering:** continues `IMPROVEMENT_PLAN_6.md` (M50–M55).
**Decision record:** ADR-0027 in `DECISIONS.md` ("The structure tree is a view; its edits are splices").

## 1. Request

Add a structured **Tree** mode beside the text editor (**Raw**) for property lists and XML: expandable rows of key, type and value that can be edited in place, switched with a Tree | Raw control in the document's toolbar. Build it one milestone at a time; stop after each with a handover in `docs/handover/` and an entry in `IMPLEMENTATION_TRACKER.md`.

## 2. Rules that hold in every milestone

1. **The text is the only source of truth.** The tree is derived from the text at one revision. There is no second editable model, and nothing ever serializes the whole document from the tree.
2. **Edits are splices.** A tree edit replaces only the bytes it must; every byte outside its ranges is identical afterwards (comments, whitespace, attribute quoting, key order, line endings, DOCTYPE, BOM). No `replace_whole_text`, no Beautify inside an edit.
3. **One tree action is one undo step** in the document's existing history.
4. **Every request names the revision** it was built from. A stale one is refused and the tree refreshes.
5. **Validate first.** An invalid value is refused with a clear message and the document is untouched. After an edit the document is still well-formed (a plist still valid).
6. **Read-only is enforced in the core.**
7. **Bounded.** Documents up to `MAX_TOOL_BYTES` (8 MiB); at most 1,000,000 rows and 1,000 levels; rows in pages of at most 500; children load on expand; the whole tree never crosses IPC; no recursion on document depth.
8. **No network, no entity expansion.** No DTD or schema is fetched and no custom entity is expanded. Text containing a reference the editor cannot resolve is shown as written and is read-only in Tree.
9. **The core owns parsing and editing.** React holds only presentation state: expanded rows, selection, the filter text, an unfinished cell edit.
10. **Original design** (`CLEAN_ROOM.md`). The general idea of a key/type/value tree is common; no other product's code, layout, icons or wording is used.

No new dependency: the existing XML tokenizer (`format_tools::tokenize_xml`) and plist checks (`plist_tools`) are reused.

## 3. What checking the code found (at `c35b48c`)

- Every code pointer in the request holds. `XmlToken` spans a whole start tag and does not split attributes, so M56 adds a small attribute scanner over the tag's span.
- `WorkbenchSession` is `deny_unknown_fields`: Nulis 0.6.0 and older refuse a whole session that carries an unknown field. Hence §4.6.
- Edits go through `replace_many` plus hand-written bookkeeping (bookmarks, selections, navigation index). `replace_range` collapses the selection to one caret at the end of its insert. `replace_many` takes ranges in pre-edit coordinates, ordered and non-overlapping. `MAX_EDIT_BYTES` is 1 MiB.
- Recovery checkpoints are requested by the interface (App's effect on dirty documents), not by the core's edit path.
- All editor sessions sit behind one `Mutex<BTreeMap<DocumentId, EditorSession>>`.
- `summary()` returns empty capabilities for binary formats (`binary_kind`: `bplist`, `FasdUAS`).
- Macros record only commands on the `is_recordable_command` allow-list, so an unlisted tree edit would silently be missing from a recording.
- `viewModes` is written for every open document; `hex` is set automatically for binary plists.
- `EditorViewport` ignores an editor action, search request or insert request that is already present when it mounts (it remembers the current request ID at mount). A text command that has to switch Tree to Raw first must therefore deliver its request after the Raw view has mounted.

## 4. Design shared by the milestones

### 4.1 Core module

`crates/nulis-core/src/structure/`:
- `mod.rs`: the `StructureIndex`, a flat `Vec<Node>` (kind, parent, first child, next sibling, child count, depth, byte spans for the row, its key and its value), built by an explicit-stack walk over tokens; `children(path, offset, limit)`, `locate(byte)`, `filter(query, limit)`.
- `plist.rs`: builds the index for an XML property list on top of `plist_tools` (keys paired with values, scalar types, counts).
- `xml.rs` and `attributes.rs`: element rows, attribute rows, simple text, comments, CDATA, processing instructions; quote character and namespace prefix as written.
- `bplist.rs` (M59).
- `crates/nulis-core/src/editor/structure.rs`: the editor's commands and the per-document cache.

### 4.2 Capability

A new `CapabilityKind::Structure` in `nulis-language`, with a built-in provider registered in `builtin_providers.rs`. The document's capabilities gain `structure: { kind: "plist" | "xml" | "bplist", defaultMode: "tree" | "raw" }`. The default modes live in one table, `STRUCTURE_DEFAULTS` in `builtin_providers.rs`: plist → Tree, XML → Raw, binary plist → Tree. JSON or YAML can be added later as new kinds without changing the interface.

### 4.3 Rows, revisions and the cache

- A row is named by its path of child indices plus its byte span, at one revision. Every request carries that revision; a stale revision, or a path whose span no longer matches, is refused (`StaleRevision`), and the view refreshes.
- The index is built only when Tree asks for it. The session keeps one index, for the current revision; it is dropped on the next edit's first request at a newer revision and when the document closes.
- **The sessions lock is not held while parsing:** the command copies the text and its revision under the lock (at most 8 MiB), releases it, builds the index, takes the lock again, and stores the index only if the revision is still current; otherwise it refuses as stale.
- Offsets: the tokenizer works on decoded UTF-8. For UTF-8 documents text offsets are document bytes. For Windows-1252 documents every character is one byte, so a text offset converts by counting characters. Inserted text is encoded with `encode_text`, which refuses a character the encoding cannot store (M57).

### 4.4 Commands (editor window only)

`structure.state` (availability, kind, reason when unavailable, the first problem's byte, root row), `structure.children` (a page of a row's children), `structure.locate` (the innermost row containing a byte), `structure.filter` (at most 2,000 matches with their ancestors, and a `truncated` flag). The adapter already limits document commands to the main window; none of these is added to the Settings, Help or Find windows' lists. M57 adds `structure.edit`. IPC protocol: 49 → 50 in M56, and again in each later milestone that changes a message.

### 4.5 Modes, explicit choices and temporary reveals (change 1)

- Mode is kept **per document**, not per pane (all panes switch together), as the hex view is.
- The effective mode is: a temporary Raw reveal if one is active; else the user's explicit choice from the session; else the capability's default.
- **Only an explicit choice is saved:** clicking Tree or Raw, or running the switch command. It goes in `structureModes`.
- **Temporary Raw (never saved),** cleared when the user clicks Tree:
  - the document cannot be parsed (caret at the first problem; the text stays editable);
  - the document is over 8 MiB or the row or depth limit;
  - a text position is revealed or a text command runs while Tree is showing (the full list is in §4.7).
- **Never automatic while typing:** a Raw view never switches to Tree by itself. If an edit in Raw (in this or another pane) makes Tree unavailable while a Tree view is showing, that view shows the reason and **Show in Raw**; it does not flip.

### 4.6 Session

- New optional field `structureModes: { [reference]: "tree" | "raw" }`, written only for explicit choices and left out of the file when empty (`skip_serializing_if`), like `languages`. Validation: values `tree`/`raw` only, keys among the session's documents, the same count bound as `viewModes`.
- Existing sessions load unchanged. Nulis 0.6.0 and older refuse only a session that contains an explicit choice; the release notes will say so (owner's answer to §6 Q1).
- `viewModes` keeps meaning text versus hex.
- **Binary plist (change 8, M59):**
  - `hex` stays in `viewModes` for a binary plist even while Tree shows, so older versions open it in hex.
  - A user's choice of Hex over the Tree default is recorded only in `structureModes` (as `raw`, meaning "the non-tree view").
  - An existing session with `hex` and no `structureModes` entry opens in Tree.
  - Precedence, per document kind, is fixed in one function and tested:
    - plist and XML: `structureModes` decides Tree or Raw; `viewModes` decides Raw text or Hex.
    - Binary plist: `structureModes` decides; `viewModes` is ignored on load.
    - Every other document: `viewModes` alone.

### 4.7 Text-position reveals and text commands while Tree is showing (change 1; corrected after the M56 review)

**Commands that change hidden text are off in Tree.** A command that edits the raw text by line, selection or caret would act on text that is not on screen, so while Tree shows it is disabled, with "Switch to Raw" as the reason. This covers every editor action in `EDITOR_ACTIONS` that is not navigation (line operations, case and other transforms, indentation, comment toggling, sorting, Base64, insert date, number sequences, sums, column tools, line ending conversion, copy-append and cut-append, Toggle Bookmark, Delete Bookmarked Lines) and Paste from History. The list is `RAW_TEXT_COMMANDS` in `commands.ts`. It applies everywhere a command can start:
- native menus: the editor window sends the list with `set_disabled_commands`; a rebuilt menu keeps it;
- the command palette: the entry shows "Switch to Raw" and does not run;
- the toolbar and in-app menus: the item is disabled;
- shortcuts and anything else that reaches the dispatcher: refused with "… changes the text: switch to raw first".

**These paths switch the document to temporary Raw** and then run, delivering their request once the Raw view has mounted (§3, last point). The text editor also holds an editor action, search or paste that arrives before its first viewport until that viewport is there, so nothing is lost:
1. **Find, Find Next/Previous and Replace** from the Find and Replace window (`searchRequest`). Replace switches to Raw first, so you see what it changes.
2. **Find Next/Previous from the menu, palette or F3 while Tree shows.** The text editor is not mounted, so the workbench repeats the last query sent from Find, starting at the selected row; with no earlier search it opens Find.
3. **Find in Files and Replace in Files results** (`openMatch` → `revealTarget`).
4. **Bookmark list** shown in the results window (`openMatch`).
5. **Problems** panel rows (`revealProblem` → `revealTarget`).
6. **Validate** when it finds a problem (`runTool` → `revealTarget`).
7. **Go to Line, Match Brace, Next/Previous Change, Navigate Back/Forward, Next/Previous Bookmark, List and Clear Bookmarks** (navigation editor actions).
8. **Beautify and Minify** (whole-document tools; they replace the document through the core and show the result).
9. **Show in Raw** from a Tree row, which also places the caret at the row's element.

These keep working in Tree without switching: Undo and Redo, Save, Reload from Disk, Close, Print and Export to PDF (they print the text), Validate when it passes, View As, Read-Only mode, and the Hex view switch. Bookmarks inside the editor (F2, gutter) exist only in Raw.

### 4.8 Keeping expanded rows and selection (change 2)

- After a **Raw edit** (M56): for each expanded row, find the row at the new revision that matches it. A plist dictionary entry matches by its chain of keys; an array item or XML element matches by index only when its parent has the same number of children and the same element name. If no single match is certain, the row collapses. Selection follows the same rule, falling back to the innermost row at the caret.
- After a **tree edit** (M57): `structure.edit` returns a remap (old path → new path, or removed) that every pane applies to its expanded and selected rows. Undo and Redo return the inverse remap from the same edit record; a pane that missed it falls back to the M56 rule.

### 4.9 The shared edit helper (change 4, M57)

`apply_splices(session, batch, caret)` in `editor.rs`: checks the total inserted bytes against `MAX_EDIT_BYTES` (a larger duplicate or move is refused with a message naming the 1 MiB limit), sorts and checks ranges for overlap, calls `replace_many` (one undo step), relocates bookmarks, records the bookmark edit, resets the navigation index and preferred columns, and sets the selection from `caret`, which each caller chooses. `replace_range` becomes a caller that passes "one caret at the end of the insert", so its behavior is unchanged. Tested with batches of several ranges.

### 4.10 Crash recovery (change 5, M57)

The core's edit path does not checkpoint. Every tree edit returns a `DocumentSummary` that the interface passes to `upsertDocument`; the dirty document is then checkpointed by App's existing effect. Tested: a tree edit is checkpointed.

### 4.11 Macros (change 6, M57)

`structure.edit` is not recordable. While a recording is active, the core refuses it with "Tree edits can't be recorded in a macro; switch to Raw to record this change", so a recording is never silently incomplete. The interface shows the message; the refusal itself is in the core.

### 4.12 Comments (change 7, M57)

- A comment between a key and its value belongs to that pair.
- A comment after a value on the same line belongs to that row.
- A comment directly above a row, with no blank line between them, belongs to that row and moves or is deleted with it.
- A comment separated from the next row by a blank line is a section comment and stays in place on move and delete.
- A comment before a closing tag stays with its dictionary or array.

Tests cover every case, including the first row of a container and two rows on one line.

### 4.13 Interface

New files under `apps/desktop/src/`: `StructureView.tsx` (a virtualized `treegrid`: `aria-level`, `aria-expanded`, `aria-setsize`, `aria-posinset`, visible focus, theme tokens only), `useStructureTree.ts` (pages, expanded rows, selection, filter, the remap of §4.8), `StructureModeSwitch.tsx` (Tree | Raw, shown in the editor toolbar and in Tree's toolbar), and in M57 `StructureCellEditor.tsx`. `App.tsx` and `EditorViewport.tsx` each gain only the wiring.

Keyboard: Up and Down move; Right expands or moves to the first child; Left collapses or moves to the parent; Home and End; Enter or F2 edits (M57); Escape cancels; Tab moves between cells while editing (M57). Row menu: Copy Value, Copy Path, Show in Raw, and in M57 the edit actions that apply.

## 5. Milestones

Every milestone ends with all of these passing on macOS, and the results reported as run:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
npm run lint
npm run typecheck
npm run test
npm run frontend:build --workspace @nulis/desktop
```

Each milestone also updates `USER_GUIDE.md` (and so the in-app Help, including its Limits table), `FEATURE_PARITY.md`, `LANGUAGE_CAPABILITIES.md` and `ARCHITECTURE.md`. Each is one branch, committed with sign-off, not pushed until the owner asks.

### M56 — Read-only tree for plist and XML

**Scope:**
- §4.1–4.8 for reading: the index, the capability, the four commands, the cache and its locking, IPC 50.
- The Tree | Raw switch, default modes, `structureModes` (explicit choices only), temporary Raw for parse errors, limits and every reveal in §4.7.
- Keeping the place: switching to Raw selects the selected row's element; switching to Tree selects the innermost row at the caret.
- Expanded rows and selection kept after Raw edits (§4.8).
- Filter, Copy Value, Copy Path, Show in Raw, keyboard, `treegrid` semantics, a dark and a light theme.
- **Plist rows:** Key, Type, Value; array items show their index; containers show their child count.
- **XML rows:** elements with attributes and simple text, as written (namespace prefixes included); comments, CDATA and processing instructions as read-only rows; mixed content shown read-only.

**Not in it:** any edit. M56 changes no document bytes: opening, browsing, filtering and switching modes leave the revision and the dirty state unchanged (tested).

**Files:** `crates/nulis-language/src/lib.rs`; `crates/nulis-core/src/structure/` (new); `crates/nulis-core/src/editor/structure.rs` (new); `editor.rs`, `editor/types.rs`, `builtin_providers.rs`, `builtin_commands.rs`, `lib.rs`; `crates/nulis-filesystem/src/session.rs`; `apps/desktop/src/{contracts,ipc,App,EditorViewport,session,StructureView,StructureModeSwitch,useStructureTree}.ts(x)` and `styles.css`; docs.

**Tests:**
- Core: building the index for every row kind, comments, CDATA, processing instructions, entities (predefined, numeric, custom), emoji, Windows-1252, a BOM, CRLF, a DOCTYPE, empty and self-closing elements, 1,000-level nesting and the depth limit, a very wide array and paging, the row limit, the size limit, a stale revision, `locate` and `filter` (with truncation), and that no command changes the revision.
- Session: `structureModes` round-trip, validation, left out when empty, and a session without it loading unchanged.
- Interface: default modes, the remembered explicit choice, temporary Raw not being saved, fallback to Raw with the reason, a reveal switching to Raw and landing on its target, the keyboard, filter, expanded rows kept after a Raw edit (including a delete above an expanded row), two panes on one document, and the dirty state unchanged by browsing.

**Measurement (change 3):** an ignored benchmark records the time to build the index and the peak memory of building it for a plist and an XML file just under 8 MiB, and for a file near the row limit. Numbers go in the M56 handover.

**Acceptance:** all checks pass; the docs describe Tree; the handover lists measurements, what was not tested, differences from this plan, and steps for trying it by hand.

**Rollback:** revert the branch. Sessions without `structureModes` are unaffected; a session written by M56 with an explicit choice is refused by the reverted build (the same as by 0.6.0).

### M57 — Plist editing

**Scope:**
- `structure.edit`:
  - edit a key or a scalar value (escaped for XML; checked with `plist_tools`: 64-bit integers, reals, dates, Base64, no duplicate key);
  - change a type (lossless conversions in place, otherwise ask before writing the new type's default; ask before dropping a container's children);
  - add, delete, duplicate, and move up or down (a key and its value always move together);
  - new rows copy the sibling's indentation and the document's line ending;
  - Data shown and edited as Base64 or hex.
- The shared helper (§4.9), recovery (§4.10), macros (§4.11), comments (§4.12), and the edit remap (§4.8).

**Tests:**
- For every kind of edit, the bytes before and after the edited ranges are identical (fixtures with comments, CRLF, tabs, a BOM, a DOCTYPE, unusual spacing).
- One undo restores the original bytes exactly; one redo restores the edit.
- Refusals: stale revision, read-only, invalid value, duplicate key, oversized document, over 1 MiB of inserted text, a character Windows-1252 cannot store, an edit while a macro is recording. Each leaves the document unchanged.
- The comment cases of §4.12; deleting and moving a row above an expanded one, in two panes, then undo and redo; a tree edit being checkpointed.

**Measurement:** one edit on a plist just under 8 MiB.

**Rollback:** revert the branch; M56 keeps working read-only.

### M58 — XML editing

**Scope:** edit attribute values (keeping the quote character, escaping that quote, `&` and `<`) and the text of elements that contain only text, respecting `xml:space="preserve"`. Text with a custom entity reference stays read-only. Mixed content offers **Show in Raw**. Adding, deleting, renaming and moving elements are out of scope.

**Tests, measurement and rollback:** as M57, for XML.

### M59 — Binary plist, read-only Tree

**Scope:**
- Parse `bplist00` in the core, treating every offset, count and object reference as untrusted: bounds-checked trailer and offset table, references within the object count, cycle detection on the current path, at most 1,000 levels, an object limit, and the 8 MiB size limit.
- Tree | Hex replaces Hex alone; Hex stays available.
- `summary()` gains the structure capability for binary plists without offering any text tool on them.
- Session precedence per §4.6.

**Tests:** truncated files, bad offsets, cycles, huge counts and deep nesting give an error, never a panic or a hang; the precedence rules for every document kind.

**Not in it:** writing binary plists.

## 6. Questions for the owner

1. Session compatibility. **Answer (2026-12-25):** store only explicit choices; an older Nulis drops the session only when one exists.
2. Binary plist default. **Answer:** Tree (read-only), with Hex one click away.
3. Macros. **Answer:** refuse tree edits while recording (now in the core, change 6).
4. Mode per document, not per pane. **Answer:** per document.
5. Limits. **Answer:** 1,000,000 rows and 1,000 levels.

## 7. Risks

- **Index memory.** A flat index for 8 MiB can hold about a million rows. M56 measures it and keeps one index per document, built only for Tree.
- **Deferred delivery after a switch to Raw.** A request delivered before the Raw view mounts is lost (§3). M56 tests each reveal path.
- **Older builds and the session.** A downgrade with an explicit choice saved loses the session; release notes warn.

## 8. Release

M56 is user-visible and could ship alone as a read-only preview; the owner decides the version.
