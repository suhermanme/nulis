# M59 handover — binary property lists in a read-only Tree

Fourth and last milestone of `docs/IMPROVEMENT_PLAN_7.md` (ADR-0027). The owner approved it on 2026-12-25, once CI was green on the M58 pull request (#42, all 14 checks). It is on branch `feat/binary-plist-m59`, made from `feat/xml-editing-m58` at `a1b040d`, in one commit. The branch is pushed, with a pull request against `main`. Nothing is merged, and the version is unchanged (0.6.0).

Scope, as the plan (M59, §4.6 change 8) and the owner's message set it:
- a `bplist00` file opens as a read-only **Tree**, with **Hex** one click away;
- every byte is untrusted;
- cycles and shared objects are handled;
- every plist type is shown;
- Copy Value, Copy Path and the filter work, **Show in Raw** becomes **Show in Hex**, and no text tool is offered;
- a damaged file opens in Hex with the reason.

Writing binary property lists is out of scope.

## What changed

**Core**
- `structure/bplist.rs` (new): the reader. It builds the same `StructureIndex` as plist and XML, as `StructureKind::Bplist`.
  - **Trailer and offset table.** The trailer's offset size and reference size must be 1 to 8, the object count at least 1, and the top object below the count. The offset table must start after the 8-byte header and end before the trailer. All of this uses checked arithmetic, so a count of 2^64 − 1 is an error, never an overflow.
  - **Objects.** Every offset must lie between the header and the offset table, and every reference must be below the object count. A length or count must fit in the bytes left before the offset table *before* anything is read or reserved, so a count in the file never decides an allocation by itself. An extended length (nibble `F`) must be an integer of at most 8 bytes.
  - **Cycles and sharing.** Containers are walked with an explicit stack, so no recursion. An object already on the current path is a cycle: "object N contains itself, so the tree would never end". An object shared by many parents is a row in each place. Every row is counted against the 1,000,000-row limit when it is pushed, so a few hundred bytes that would expand into 16^10 rows stop at row 1,000,001 with "Tree shows up to 1,000,000 rows; this file's objects, counted once for each place they appear, make more". The 1,000-level limit and the 8 MiB document limit apply as for every Tree.
  - **Types.**
    - Null, booleans, integers, reals, dates, data, ASCII and UTF-16 strings, UIDs, arrays and dictionaries.
    - Integers: 1, 2 and 4 bytes are unsigned. 8 bytes and more are signed two's complement, as Python's `plistlib` reads them. Up to 128 bytes are converted to decimal exactly; larger ones are an error.
    - Reals: shortest round trip, with `nan`, `inf` and `-inf`.
    - Dates: ISO 8601 in UTC with a `Z`, also before 1970, with microseconds rounded exactly as `plistlib` (CPython's `timedelta`) rounds them. A date beyond years 1–9999 shows as "not a date: N seconds from 2001-01-01".
    - Data: Base64, as in `<data>`.
    - UTF-16: emoji and other surrogate pairs; a lone surrogate is an error. ASCII strings with a byte above 127 are an error.
    - UID: decimal.
    - A dictionary key that is not a string is an error.
    - An unknown marker is an error that names it ("object N has the type 0xXX, which Nulis does not read"). A version other than `00` is refused by name. There is never a guessed value.
  - **Rows and text.** Row spans are the objects' document bytes. Keys and values point into a text made from the file, in which each object's shown value is stored once, by file offset, up to 64 MiB. Every row is read-only.
- `structure/mod.rs`:
  - `RowKind` gains `Uid` and `Null`.
  - Keys, paths, values and the filter read Bplist text as is. Entities are decoded only for XML-based kinds.
  - `locate` (a text offset to a row) returns nothing for Bplist.
  - `build_binary` builds from bytes.
- `editor.rs`: `shown_capabilities` gives a binary property list only `structure { kind: "bplist", defaultMode: "tree" }`, so no validate, format or other text tool is offered. Compiled AppleScript keeps no capabilities. `builtin_providers.rs` adds the `bplist` default.
- `editor/structure.rs`: a binary property list is built from its bytes whatever the text encoding, with an identity offset map. `editor/structure/edit.rs` refuses every edit with "Tree shows binary property lists read-only; Nulis does not write them".
- `lib.rs`:
  - IPC protocol **52**, from 51.
  - `read_binary_plist_tree` (hidden): the fuzz target's entry point. It builds the tree from bytes and reads every row's bytes, path and value, plus a filter.
- `fuzz/fuzz_targets/bplist.rs` (new), with seeds in `fuzz/corpus/bplist/`. CI's fuzz job runs it for 60 seconds, like the other two targets. `fuzz/Cargo.toml` now depends on `nulis-core`. `fuzz/Cargo.lock` gains the crates that brings in, all at the versions already in the workspace's `Cargo.lock`. It also moves cc, libc, serde, regex and a few others to those versions; the old fuzz lock listed the internal crates at 0.5.4.

**Interface**
- `contracts.ts`: `StructureKind` (`plist | xml | bplist`); `StructureRowKind` gains `uid` and `null`.
- `documentDisplay.ts` (new) holds the display rules in one tested place. `displayOf` decides Tree, text or Hex. `restoredModes` applies the session precedence. `savedViewMode` always saves `hex` for a binary property list.
  - **Binary property list:** the structure mode decides. Tree, or `raw`, which shows Hex. `viewModes` is ignored on load.
  - **Plist and XML:** `structureModes` decides Tree or Raw, and `viewModes` decides text or Hex.
  - **Every other document:** `viewModes` alone.
  - An existing session with `hex` and no `structureModes` entry opens in Tree. Older versions still see `hex` and open the file in the hexadecimal editor.
- `StructureModeSwitch`: for a binary property list the switch reads **Tree | Hex** (group "Tree or Hex"). `otherViewName(kind)` names the other view.
- `StructureView`:
  - every "Show in Raw" (row menu, toolbar, the unavailable message, the read-only dialog) reads **Show in Hex** for a binary property list;
  - UID and Null type names;
  - keys head the first column as for a property list.
  - Nothing new was needed for read-only: every row is read-only, so no editor, edit menu item or edit key does anything.
- `HexViewport`: `revealOffset` (the first page starts at that byte's row) and `modeSwitch` (the Tree | Hex switch, first in the hex toolbar).
- `App.tsx`:
  - The display comes from `displayOf`.
  - The toolbar's Hex button, *Toggle Text / Hex Editor* and the Tree's own switch all choose `raw` (Hex) from a binary property list's Tree.
  - Show in Hex, and a damaged file's problem byte, open Hex at that byte. Switching from Tree to Hex opens at the selected row's object, or at the start with no row selected, never at an older reveal. This also fixes a stale offset I found while writing the handover; see below.
  - The status bar says "… is a binary property list: shown read-only as a tree".

## Decisions to review

- **8-byte and longer integers are signed**, as `plistlib` reads them; I followed `plistlib` because the owner asked for the comparison with it. Apple's `plutil` writes integers above 2^63 − 1 in 16 bytes with the high half zero, which reads the same either way; the 1,000 `plutil` files in the local run agree. I did not check how Apple's own reader treats a 16-byte integer whose high half is not zero.
- **Non-ASCII bytes in an ASCII string are an error**, not decoded as Latin-1. plistlib decodes them as ASCII and fails the same way.
- **Data is shown as Base64** (Copy Value copies Base64), like `<data>` in an XML property list.
- **Shared objects keep their own value once.** Copy Value and the filter see the same value in every place; Show in Hex goes to the one object.
- **A damaged file, and a file over a limit, open in Hex**, with the reason in the status bar. When the reason has a byte (a bad offset, a cycle), Hex opens there. The row limit and the size limit have no byte, so Hex opens at the start.
- **Hex chosen over Tree is remembered per file** as `structureModes: raw`, like Raw for a property list.

## Checks run (macOS, 2026-12-25)

- `cargo fmt --all --check`: clean.
- `cargo clippy --workspace --all-targets --locked -- -D warnings`: clean.
- `cargo +1.91 check --workspace --all-targets --locked` (the MSRV): clean.
- `cargo test --workspace --locked`: 562 passed, 0 failed, 4 ignored (the measurements). That is 15 more than at M58: 10 reader tests, 4 editor tests and the plistlib comparison.
- `npm run lint` and `npm run typecheck`: clean.
- Vitest: desktop 33 files, 366 tests (8 more); SDK 1 file, 2 tests.
- `npm run build` (frontend and `tauri build`): green.
- `python3 .github/scripts/check-links.py`: 0 broken links.
- Fuzzing, locally with nightly and `cargo-fuzz` (both newly installed on this machine), seeded from `fuzz/corpus/bplist/`:
  - **First run: stopped after 11 inputs.** It flagged "object 0's offset (40960) is outside the file's objects". That is a correct refusal, not a bug. My first version of the target matched the words "outside the file" in any refusal. The target now fails only on refusals the entry point marks `inconsistent:` (a row outside the file, a missing row or path).
  - **Second run: 1,706,471 inputs in 601 seconds, no crash, timeout or memory-limit hit** (`-timeout=10 -rss_limit_mb=2048`; inputs up to 4,096 bytes). The process's resident memory rose slowly from 591 to 646 MB over the run, which I read as the allocator keeping its high-water mark after trees of up to a million rows; no input came near the limit.
  - **Third run: 60 seconds,** as CI runs it, after `fuzz/Cargo.lock` was settled: 173,536 inputs, clean. `cargo +nightly build --locked` in `fuzz/` leaves the lock unchanged.

## What the tests cover

**The parser tests were written after the reader, so they did not fail first.** To check that they can fail, I broke the reader on purpose three times, one at a time, and restored it after each:
1. **8-byte integers read as unsigned.** Two unit tests failed, and the `plistlib` comparison failed.
2. **No cycle check.** Two unit tests failed: the cycle tests. The comparison passed, as expected, because plistlib cannot write a cycle.
3. **The end of the offset table not checked against the trailer.** The unit tests aborted with "memory allocation of 72057594037927977 bytes failed", from the mutation test. That is exactly the bug the check prevents.

The interface tests for the switch, the labels and the display were written with the code. The app test for the stale Hex offset was checked by removing the fix: it then failed.

Core, `structure/bplist_tests.rs`. A small writer makes the files, with 2-byte references.
- `every_type_reads_as_plistlib_reads_it`: one of each type, among them:
  - UTF-16 with accents, an emoji and CJK;
  - integers of 1, 2, 4 and 8 bytes, including −1, −2^63, 2^63 − 1, and 2^64 − 1 in 16 bytes;
  - 32- and 64-bit reals; a date before 1970 with a fraction;
  - data, a UID, null, and an emoji key.

  It also checks that every row is read-only with its object's bytes, Copy Path (`/list/1`), and a filter that ignores case.
- `integers_of_every_size_and_sign`: 1, 4, 8, 16 and 32 bytes, from −2^255 to 2^255 − 1, exactly.
- `dates_before_1970_with_fractions_and_dates_that_are_not`: the 2001 epoch, 1970, half a second before 1970, one microsecond, year 1; 10^300, NaN and a second before year 1 are "not a date".
- `a_shared_object_is_a_row_in_each_place_and_its_value_is_kept_once`.
- `shared_objects_that_expand_past_the_row_limit_stop_with_a_message`: 16^10 rows from 11 objects, stopped within 10 seconds.
- `a_cycle_stops_the_build_and_names_the_object`: direct (at byte 8), and through a dictionary; sharing without a cycle is fine.
- `nesting_deeper_than_the_limit_stops_with_a_message`: 1,000 levels read; 1,001 hit the limit.
- `a_damaged_trailer_or_offset_table_is_refused_before_anything_is_allocated`:
  - too short, a bad magic, version `01`;
  - offset sizes of 0 and 9, a reference size of 0;
  - no objects, object counts of 2^64 − 1 and 2^63 − 1, a top object past the count;
  - an offset table at 2^64 − 1 and inside the header;
  - an offset past the objects and one inside the header.
- `damaged_objects_are_refused_with_the_reason_and_the_byte`:
  - unknown markers (`0x70`, `0x0F`, `0x0C`, a 2-byte real `0x21`);
  - an integer of 2^15 bytes;
  - a real, a string and an array that run past the objects;
  - a length written with the wrong marker, a length of 2^64 − 1, an array count that overflows;
  - a non-ASCII byte in an ASCII string, a lone surrogate;
  - a reference to an object that does not exist, a key that is not a string.
- `every_prefix_and_every_byte_changed_gives_rows_or_a_reason_never_a_panic`: every prefix of the every-type file, and each of its bytes set in turn to 10 values that matter (0, 1, `0x0F`, `0x10`, `0x5F`, `0x7F`, `0x80`, `0xAF`, `0xDF`, `0xFF`).

Core, `editor/structure/bplist_tests.rs`, through the `DocumentManager`:
- a read-only tree whose rows name document bytes, with details, filter, no text locate, and every edit refused;
- a damaged file reports the reason and the problem byte (cycle: byte 8; row limit: no byte);
- the text encoding does not change how a binary property list reads;
- a file over 8 MiB reports "Tree shows documents of up to 8 MiB".

`editor/tests.rs`: a binary property list's summary has only the structure capability (`bplist`, Tree). This test changed on purpose: before M59 it expected no capabilities.

**Comparison with plistlib,** `tests/bplist_plistlib.rs`, through the public API. `tests/bplist/plistlib_cases.py` (run with `python3 -I`) generates files from a fixed seed:
- random nested values of every plistlib type, including emoji, big and negative integers, dates before 1970 and with microseconds, and empty containers;
- every fifth file shaped like an `NSKeyedArchiver` archive with UIDs;
- every third file also written by Apple's `plutil -convert binary1`.

It stores each file with plistlib's own reading as rows. The Rust test opens each file in Nulis and compares every row's depth, kind, key and value. Reals are compared as numbers, and values Nulis cuts at 200 characters by prefix.
- Checked in (`plistlib_cases.json`, 80 files, 20 of them by `plutil`): 5,181 rows, all equal.
- Run locally and not checked in (seed 7, 3,000 cases): 4,000 files, 1,000 of them written by `plutil`, 273,554 rows, all equal.

**Fuzzing,** `fuzz/fuzz_targets/bplist.rs`: see "Checks run" for the runs. Every row a built tree reports must name bytes inside the file and have a path. Any other refusal is fine.

Interface:
- `StructureView.test.tsx`:
  - "a binary property list shows a read-only tree, with Hex as its other view": UID and Null, the Tree | Hex switch choosing `raw`, no editor from Enter, F2, Delete, ⌘D, Alt+↑, ⌘Enter or a double-click, a row menu of only Copy Value, Copy Path and Show in Hex, Show in Hex naming the row's byte, and no edit requests;
  - "a damaged binary property list offers Show in Hex at the problem".
- `App.test.tsx`:
  - "a binary property list opens in Tree, and Hex opens at the selected row's object": the status text, no text tools, Show in Hex at the row, Tree | Hex in Hex, and the toolbar button and the Tree's switch opening at the newly selected row, not at the earlier one;
  - "a damaged binary property list opens in Hex at the problem, with the reason";
  - the old binary test is now "a binary file without a tree opens in the hexadecimal editor".
- `documentDisplay.test.ts`: the precedence for binary property lists, plist and XML, and other documents, including an old session with `hex` and no structure mode.
- `session.test.ts`: a binary property list saves `hex` and the structure mode, and restores Tree or Hex from it.
- `useStructureModes.test.tsx`: a binary property list's mode defaults to Tree and keeps `raw`. A binary file without the capability has none. This test changed on purpose: before M59, every binary file had no mode.

## Measurement

`crates/nulis-core/tests/structure_measure.rs`, `opening_tree_time_and_memory`, release build, macOS, three runs each. `NULIS_MEASURE` picks the case. It opens the file and times `structure.state` (the build), the first page and a filter that matches nothing. This is the core's share only; IPC and rendering are not timed.

| Case | File | Rows | Build | Filter | Peak footprint | Without Tree |
| --- | --- | --- | --- | --- | --- | --- |
| `bplist`: an array of dictionaries like the M56 plist sample | 7.94 MiB | 648,250 | 40–42 ms | 29–30 ms | 74.6–77.1 MB | 14.8 MB |
| `bplist-strings`: 64 long UTF-16 strings with emoji | 7.81 MiB | 65 | 9 ms | 1 ms | 27.9–28.0 MB | 13.9 MB |
| `bplist-shared`: 1,000 references to one array of 998 references | 8,063 bytes | 999,001 | 28–52 ms | 31–35 ms | 68.5–68.6 MB | — |

The first page took under 0.01 ms in every case. For comparison, the 7.94 MiB XML property list in M56 (265,532 rows) built in 42–43 ms with 97.7 MB resident. The shared case shows that a tiny file near the row limit costs about as much as a large one. A file past the limit is refused as soon as row 1,000,001 is counted (`shared_objects_that_expand_past_the_row_limit_stop_with_a_message`).

```text
cargo test -p nulis-core --release --test structure_measure --no-run
NULIS_MEASURE=bplist /usr/bin/time -l target/release/build/nulis-core/*/out/structure_measure-* opening_tree --ignored --nocapture
```

`NULIS_MEASURE_WRITE=<folder>` writes the generated files there, for trying them by hand.

## Differences from the plan

- The plan's test list is covered, and more: the plistlib comparison and the fuzz target were the owner's additions.
- The plan names an "object limit". The row limit is the one that matters, since every object is at least one row, so I did not add a separate object count limit. The object count itself is bounded by the file: each offset takes at least one byte of the table.
- **Fixed while writing the handover, not in the plan:** the hex view starts at the last reveal target whenever it mounts, and nothing cleared it. After one Show in Hex, every later Tree → Hex would have opened at that old object. Switching from a binary property list's Tree now sets the target to the selected row, or clears it. The text editor has the same habit with its own reveal target. I left that alone because it is older than M59 and outside its scope.

## Manual check (owner, 2026-12-25)

The owner tested the build (`~/Desktop/Nulis.app`, commit `e630dde`) by hand on macOS with 18 binary property lists: 4 valid, 7 damaged and 7 hostile. The valid ones show the right tree. All the damaged and hostile ones open in Hex without a crash or freeze.

## Not tested

- Windows and Linux by hand, and screen readers.
- Binary property lists written by tools other than plistlib and `plutil`, apart from the hand-made files in the unit tests.
- Integers longer than 16 bytes written by another tool. plistlib cannot write them, so only the unit tests cover them.
- The fuzz target in CI. It runs there for the first time when the branch's CI runs.

## Trying it by hand

The build is `~/Desktop/Nulis.app`. It shares settings, the session and recovery data (`com.nulis.editor`) with `/Applications/Nulis.app`, so quit the installed app first.

1. Open a binary property list, for example a copy of `~/Library/Preferences/com.apple.finder.plist`. Do not edit the original; Nulis does not write it anyway. It opens in **Tree**, read-only, and the status bar says so. The switch reads **Tree | Hex**.
2. Expand rows. Check a string with accents or emoji, a date, data (Base64) and a large number.
3. Right-click a row: only **Copy Value**, **Copy Path** and **Show in Hex**. Show in Hex opens the bytes at that object. **Tree** goes back.
4. Select a row and click the toolbar's hexadecimal button: Hex opens at that row's object.
5. Type in the filter: matching rows show with the rows above them.
6. An `NSKeyedArchiver` file (for example a `.plist` in `~/Library/Saved Application State`, or any archive an app wrote) shows **UID** rows.
7. Quit and reopen Nulis with the file open. It comes back in the view you left it in, Tree or Hex.
8. Damage a copy: in Hex on a copy of the file, or with `printf '\xff' | dd of=copy.plist bs=1 seek=8 conv=notrunc`. Reopen it: it opens in Hex, at the problem when there is one, with the reason in the status bar.
9. With `NULIS_MEASURE_WRITE`, write `big-binary.plist` and `shared-binary.plist` (see Measurement). Both open in Tree without a noticeable pause. An XML property list, XML file and compiled AppleScript behave as before.

## Next

The owner checked M59 by hand (see above). Pull request #42 (M58) is merged into `main` as `d50c26c`, whose tree is the same as this branch's base, so no rebase was needed. The M59 pull request is opened against `main`. Nothing is merged by me, and the version is unchanged.
