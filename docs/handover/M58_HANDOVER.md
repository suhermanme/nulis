# M58 handover — editing XML in Tree

Third milestone of `docs/IMPROVEMENT_PLAN_7.md` (ADR-0027). The owner approved it on 2026-12-25, once CI was green on the M57 pull request (#41, all 14 checks). It is on branch `feat/xml-editing-m58`, made from `feat/plist-editing-m57` at `4fa2510`, in one commit. The branch is pushed, with no pull request. The version is unchanged (0.6.0).

Scope, as the plan and the owner's message set it: in XML, Tree edits **attribute values** and the **text of elements that hold only text**. It adds, deletes, renames and moves nothing. CDATA, mixed content and custom entities stay read-only and offer **Show in Raw**. Everything from M57 is reused:
- `apply_splices` (one undo step, revision checks, read-only refused in the core);
- the refresh that keeps the view in place;
- the cell editor, with its rules for line breaks, refused characters and carriage returns.

## What changed

**Core**
- `structure/edit/xml.rs` (new): the XML planner. `structure::edit::plan` sends an XML index there. Only `SetValue` is planned; every other edit is refused with "In XML, Tree edits attribute values and element text; switch to Raw for anything else".
- **Only the characters that change are rewritten.**
  - `read_units` (new, in `structure/mod.rs`) reads a raw value one character at a time, as an XML parser does: references are decoded and line endings read as LF, and in an attribute each tab or line break is read as a space. Each character keeps the span of raw text it came from.
  - The planner compares those characters with what was typed: a common prefix and a common suffix. It replaces only the raw text of the run between them, with one splice.
  - So everything the user did not touch stays as written: references such as `&#x41;` or `&apos;`, raw tabs and line breaks in attributes, and the spaces and line breaks around trimmed text.
- **Attributes** keep their quote character. The new run is escaped only as far as needed:
  - `&` and `<`;
  - the quote character itself (`&quot;` or `&apos;`), and not the other one;
  - a tab, LF or CR as `&#9;`, `&#10;` or `&#13;`, because parsers read raw ones as spaces.
  - `>` is not escaped.
- **Text.**
  - `&` and `<` are escaped, and `>` only after `]]`.
  - If a kept raw `>` would follow a new `]]`, that `>` is rewritten too.
  - A line break is written with the document's line ending, and a lone CR as `&#13;` (the M57 rules).
  - Without `xml:space="preserve"`, the shown (trimmed) text is all that is compared, so the leading and trailing spaces and line breaks are never in the replaced run. With `preserve`, every character is compared.
- **Refusals,** each naming Raw where that is the way to go:
  - CDATA ("This element holds CDATA…", "CDATA is edited in Raw…");
  - mixed content and its text pieces;
  - a custom entity, in text or in an attribute;
  - an element with child elements or comments;
  - `<name/>`, which has no text to edit;
  - comments, processing instructions, the DOCTYPE;
  - a character XML does not allow, by name (as in M57).
- `structure_edit` now accepts XML. The result is checked to be well-formed by building the XML index of the edited text (the M57 check, with "would not be well-formed XML").
- **Row display (changes M56's).**
  - XML text is trimmed of XML's own white space only (space, tab, CR, LF). Before, Rust's `trim` also removed a no-break space and other Unicode spaces at the edges.
  - An attribute value is shown as a parser reads it: a raw tab or line break shows as a space. Before, the raw characters were shown, and Copy Value copied them.
  - Both are needed so that what is shown, what is compared and what is written agree.

**Interface**
- `StructureView`: for XML, `editableFields` offers only the value, of an attribute or of an element that has text and is not read-only.
  - Enter or a double-click on the Value cell opens the editor. The row menu offers **Edit Value**.
  - Keys, types, Add, Duplicate, Move and Delete (menus and keys) are plist-only.
- Read-only XML rows open a dialog that says why and offers **Show in Raw**: CDATA, mixed content and its text, entities, comments, instructions, the DOCTYPE, and `<name/>`. The carriage-return dialog from M57 is now this same dialog, with its own reason.
- `StructureCellEditor`: attribute values and element text are multi-line (Shift+Enter, with the hint), like plist strings and keys.

## Decisions to review

- **New text in an element holding only spaces** (for example `<a>\n  </a>`, shown empty) is inserted before those spaces: `<a>new\n  </a>`. Nothing is dropped. `<a></a>` simply becomes `<a>new</a>`.
- **Spaces typed at the edges of trimmed text are written,** but the row shows text trimmed, so they do not show afterwards. They are not dropped, and the cell shows them when it is opened again only if `xml:space="preserve"` applies.
- **An element inside mixed content that holds only text** (`<b>bold</b>` in `<p>Mixed <b>bold</b> text</p>`) can be edited. Its own content is not mixed; the surrounding text pieces stay read-only.
- **`<name/>` stays read-only** rather than being rewritten as `<name>text</name>`: that would change the element's markup, which is outside "attribute values and simple text".

## Checks run (macOS, 2026-12-25)

After the review fixes:
- `cargo fmt --all --check`: clean.
- `cargo clippy --workspace --all-targets -- -D warnings`: clean.
- `cargo test --workspace`: 547 passed, 0 failed, 4 ignored (the measurements). That is 6 more than at `7cb878d`.
- `npm run lint` and `npm run typecheck`: clean.
- Vitest: desktop 32 files, 358 tests; SDK 1 file, 2 tests. No interface change.
- `npm run build` (frontend and `tauri build`): green.
- `python3 .github/scripts/check-links.py`: 0 broken links.

At `7cb878d`: the same checks, with 541 Rust tests.

## What the tests cover

All of these were written first and failed on `4fa2510` (6 core tests, 3 interface tests). The random test was written after the planner, so it did not fail first; see below for how it was checked.

Core, `editor/structure/edit/xml_tests.rs`. Each `check` compares the whole file with the expected bytes, reads the value back, undoes (every byte restored) and redoes. The fixture has CRLF line endings, both quote characters, references, a raw tab and line break in an attribute, indented text, `xml:space="preserve"`, CDATA, mixed content, a custom entity, a comment, `<empty></empty>` and `<none/>`.
- `an_attribute_keeps_its_quote_and_escapes_only_what_it_must`.
- `a_new_tab_or_line_break_in_an_attribute_is_a_reference_and_old_ones_stay`: the shown value (`a b      c`, `ABC`); one letter changed keeps the raw tab and CRLF; a new tab and line break become `&#9;` and `&#10;`; untouched references stay.
- `text_keeps_the_spaces_and_line_breaks_around_it`: trimmed text in an indented element; a typed line break written as CRLF; one character changed in multi-line text; an empty element; `]]>`.
- `xml_space_preserve_shows_and_keeps_every_space`: the shown value keeps its spaces; edits at the edges change exactly those spaces.
- `confirming_a_value_unchanged_makes_no_edit`: attributes with raw white space and references, trimmed text, preserved text, single quotes.
- `cdata_mixed_content_entities_and_other_edits_are_refused_with_raw_named`. Every refusal leaves bytes, revision, unsaved mark and history unchanged. It covers U+0007, U+001B and U+FFFE, and every plist-only edit.
- `random_edits_change_only_the_value_keep_the_xml_well_formed_and_undo_restores_every_byte`. Fixed seed (`NULIS_EDIT_SEED` tries another), 300 steps on the CRLF fixture and 300 on an LF copy with a BOM.
  - Each step picks any row, sometimes a Delete, and types into its shown value: inserting, removing or replacing a piece among `&`, `<`, `>`, quotes, `]]>`, spaces, tab, LF, CR, CRLF, no-break space, accented letters, CJK and an emoji.
  - After each applied edit, only bytes inside the row's span changed, the file is well-formed, and the value reads back as typed (trimmed of space, tab and LF where Tree trims).
  - In the CRLF file, there are only CRLF line endings.
  - Refused edits change nothing. None is refused by the editor's own well-formedness check, which would mean a planner bug.
  - At the end, undoing every edit restores every byte, and redoing restores the edited text.
  - I also ran 30 other seeds, which all passed.
  - To check that the test can fail, I broke the planner twice on purpose: once without escaping `"` in double quotes, once without the `]]>` guard. It failed both times (steps 23 and 273) and passes with the planner restored.

Interface, `StructureView.test.tsx`. The fake core now also serves XML-shaped rows.
- "in XML, Enter edits an attribute value or an element's text, as one setValue, and keeps line breaks" (includes the Shift+Enter hint and a double-click).
- "in XML, keys, types and the plist edits are not offered" (F2, Alt+Up, ⌘D, ⌘Enter, Delete, and the row menu).
- "in XML, CDATA, mixed content, an entity, a comment and <name/> offer Show in Raw instead of an editor" (also a value with a carriage return; Show in Raw names the row's start; Cancel).

## Measurement

`crates/nulis-core/tests/structure_measure.rs`, `one_xml_edit_time_and_memory`, release build, macOS. It uses the 7.94 MiB, 553,742-row XML sample from M56. With the catalog and the middle book expanded, it times the `setValue` of that book's title text and the reads Tree makes to show the updated row (state, resolve, locate, the page).

| | Run 1 | Run 2 | Run 3 |
| --- | --- | --- | --- |
| Edit | 40 ms | 41 ms | 40 ms |
| Edit to updated row | 40 ms | 41 ms | 40 ms |
| Peak footprint (`/usr/bin/time -l`) | 197.4 MB | 195.7 MB | 195.6 MB |

After the review fixes, three more runs: 42, 42 and 41 ms; peak footprint 197.4, 195.7 and 195.7 MB.

As in M57, nearly all of the time is building and checking the index of the edited text. The reads after it take under 1 ms, because that index is cached. This is the core's share only; IPC and rendering are not timed.

```text
cargo test -p nulis-core --release --test structure_measure --no-run
/usr/bin/time -l target/release/build/nulis-core/*/out/structure_measure-* one_xml_edit --ignored --nocapture
```

## Differences from the plan

- The plan says text with a custom entity reference stays read-only. Attribute values with one are read-only too, for the same reason.
- The plan lists only mixed content for **Show in Raw**. The dialog is offered for every XML row Tree does not edit, with the reason.

## Review of 7cb878d

The owner accepted the four decisions and both display changes on 2026-12-25. Reading 12,000 random edits back with Python's XML parser had found two rare problems. Both are fixed, each with a test that failed first.

**1. Kept characters joined into `]]>`.** The old guard looked only at the first kept character after the changed run, but the `>` can come after a kept `]`. For example, `]x]>` changed to `]]>`, or `a]>b` changed to `]]]>b`. Nulis's own check refused these edits ("would not be well-formed XML").
- Now `escape_joined_cdata_end` looks at the raw text the edit leaves: the two characters before the replaced run, the new run, and the first two kept characters after it. If a kept `>` now follows `]]`, only that `>` is written as `&gt;`. If it follows the run directly, the run is extended by that one byte. If a kept `]` stands between them, the `>` gets a second splice. The characters in between stay as they are. Both splices are one undo step, as before.
- Test: `kept_characters_joined_into_cdata_end_get_only_their_gt_escaped`, with both examples from the review and the two cases the old guard handled. It failed on `7cb878d` with "']]>' is not allowed in text".

**2. A raw CR joined to a raw LF.** In a file with mixed line endings, XML reads `CR LF` as one line break. So `a<CR>xb` with `x` replaced by a line break (written as LF) read back as one line break instead of two. The same happened when the text between a lone CR and an LF was deleted, in text and in an attribute (two spaces read as one).
- Now `keep_line_breaks_apart` adds a carriage return where an edit would bring a raw CR and a raw LF together: `CR CR LF` reads as two line breaks, or two spaces in an attribute. The added CR is in the new run, so no kept byte changes. Where the new run itself ends in a CR (a file whose line ending is CR) and a raw LF follows, an LF is added after it instead.
- Test: `a_raw_cr_never_joins_a_raw_lf_in_a_file_with_mixed_line_endings`: a line break typed after a lone CR, and the text between a lone CR and an LF deleted, in text and in an attribute, in an LF file; and a typed line break before a raw LF in a CR file. It failed on `7cb878d` (`a\r\nb` instead of `a\r\r\nb`).

**The last guard.** Before an edit is applied, the planner reads the edited value back (`read_back`, with the same reader the planner compares with). It refuses the edit, naming Raw, unless the result reads as the characters kept before the value, then the value exactly as typed, then the characters kept after it. With the CR fix switched off, the guard alone refuses the review's example ("could not write this value so that it reads back as typed"). The unit test `the_last_guard_sees_a_line_break_lost_to_a_raw_cr_before_a_raw_lf` (in `xml.rs`) checks `read_back` itself. The guard does not see `]]>`, which reads the same either way; the well-formedness check catches that.

**Found while checking: namespace declarations.** Python's parser, which reads namespaces, also refused `xmlns:ns=""` after a random edit emptied it: XML Namespaces 1.0 does not let a prefix be undeclared. Nulis's own reader does not check namespaces, so its test did not notice. Tree now refuses, with a reason, a value XML Namespaces forbids: an empty `xmlns:prefix`, `xmlns:xml` bound to anything but its own name, any `xmlns:xmlns`, and the two reserved namespace names bound to another prefix. An empty default `xmlns=""` is still allowed. This is a new refusal; please confirm it. Test: `a_namespace_declaration_keeps_a_value_namespaces_allow` (failed first: the edit was accepted).

**Coverage the review asked for.**
- `namespaced_attributes_and_elements_are_edited_by_their_full_names`: `ns:id`, `xml:lang`, `xmlns:ns` and the text of `<ns:item>`. The fixture now has that element and a `<mark>a]>b ]x]></mark>`.
- `windows_1252_xml_is_written_in_its_own_bytes`: text after accented letters (`€` written as byte 0x80) and a single-quoted attribute, read back; a character the encoding cannot store is refused with nothing changed; two undos restore every byte.
- Both passed the first time. They cover behavior that was already right, so they did not fail first.

**The random test, extended.**
- Four fixtures: CRLF; LF with a BOM; **mixed line endings** (LF, CRLF and lone CR by turns, with lone CRs and LFs inside text and an attribute; LF comes first, so a typed line break is written as LF); and **Windows-1252**. Each runs four times from seeds derived from the one given, 1,000 steps each.
- It now compares document bytes (`start_byte`, `end_byte`), not offsets in the decoded text, so it holds in Windows-1252.
- Two new kinds of step aim at joins: a line break added after a line break or space, or the text up to the next one removed; and a `]` brought before a `]>`, by inserting one or removing the text since an earlier `]`.
- A refusal by the last guard fails the test, as one by the editor's own check does.
- Planted bugs: with the `]]>` fix switched off, the default seed fails (CRLF, run 0, step 192). With the CR fix and the guard switched off, it fails (mixed line endings, run 1, step 81). Before the new kinds of step, 20 seeds of 1,000 steps caught the old planner's line-break problem only twice. 30 other seeds pass with the fixed planner.

**Read back with Python.** I wrote every applied edit of four seeds to files (with a temporary change to the test, not committed) and read each before and after file with Python's expat, with namespaces on. 23,191 edits: every file parses, exactly the edited row's value changed, and it reads as typed, with the spaces around trimmed text kept. Windows-1252 files are included. Before the namespace refusal, 288 of the first 11,543 failed with "must not undeclare prefix", and nothing else failed.

## Manual check (owner, 2026-12-25)

The owner tested the review build (`~/Desktop/Nulis.app`, commit `7c9778a`) by hand on macOS and reported that it works. The owner accepted the namespace refusal. **M58 is accepted.**

## Not tested

- Windows and Linux by hand, and screen readers.
- XML parsers other than Python's expat (see "Review of 7cb878d").

## Trying it by hand

The build is `~/Desktop/Nulis.app`. It shares settings, the session and recovery data (`com.nulis.editor`) with `/Applications/Nulis.app`, so quit the installed app first. XML opens in Raw: click **Tree**.

1. Open an XML file with CRLF line endings, attributes in both quote characters, and indented text. In Tree:
   - press Enter on an attribute (`@name`), change it and press Enter;
   - change an element's text the same way.
   Switch to Raw: only the changed characters differ, the quotes and indentation stay, and line endings stay CRLF.
2. Type `"`, `'`, `&` and `<` into a double-quoted attribute, and the same into a single-quoted one. Only `&`, `<` and that attribute's own quote are escaped.
3. Type Shift+Enter in an attribute value: it is written as `&#10;`. In element text it is a real line break.
4. An attribute with a raw line break in it (shown as a space): change one letter elsewhere in it. The raw line break stays.
5. Text with `xml:space="preserve"`: spaces at the edges show, and edits keep them.
6. Press Enter on CDATA, on mixed content (`<p>a <b>b</b> c</p>`), on text with `&custom;`, on a comment, and on `<x/>`. Each explains why and offers Show in Raw. `<b>` inside the paragraph can be edited.
7. Undo and Redo after each edit: one step each, exact text.
8. The 7.94 MiB `big.xml` (see M57's handover for how to write the samples): edit a title deep in the file. The row should update without a noticeable pause, and the view should stay in place.

## Next

M58 is accepted. The M58 pull request is opened against `main` once pull request #41 (M57) is merged. M59 (binary plist, read-only Tree) is approved to start once CI is green on that pull request, on a new branch from `feat/xml-editing-m58`. Nothing is merged by me, and the version is unchanged.
