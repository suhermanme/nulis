//! XML edits in Tree (M58): attribute values and simple text, as splices.

use super::super::super::{DocumentId, DocumentManager};
use super::tests::{manager, snapshot, text};
use crate::structure::edit::{DataFormat, Direction, PlistType, StructureEdit};
use crate::structure::RowKind;

/// CRLF, both quote characters, references, a raw tab and line break in an
/// attribute, indented text, `xml:space`, CDATA, mixed content, a custom
/// entity, a comment, and an empty element.
pub(super) const XML: &str = concat!(
    "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n",
    "<!DOCTYPE catalog [<!ENTITY brand \"Nulis\">]>\r\n",
    "<catalog version=\"1.0\" note='it&apos;s \"fine\"'>\r\n",
    "  <!-- a comment -->\r\n",
    "  <book id=\"b1\" tags=\"a\tb\r\n     c\" code=\"&#x41;&#66;C\">\r\n",
    "    <title>\r\n      Tom &amp; Jerry\r\n    </title>\r\n",
    "    <pre xml:space=\"preserve\">  two  spaces  </pre>\r\n",
    "    <poem>line one\r\nline two</poem>\r\n",
    "    <raw><![CDATA[a < b]]></raw>\r\n",
    "    <p>Mixed <b>bold</b> text</p>\r\n",
    "    <made>&brand; Editor</made>\r\n",
    "    <empty></empty>\r\n",
    "    <none/>\r\n",
    "  </book>\r\n",
    "</catalog>\r\n",
);

pub(super) fn open_xml(manager: &DocumentManager, text: &str) -> DocumentId {
    let document = manager
        .create_untitled("catalog.xml".into(), text.into())
        .expect("document");
    manager
        .set_language(&document.document_id, "xml")
        .expect("language");
    document.document_id
}

/// A row by names from the root element down; `@name` is an attribute.
pub(super) fn xml_row(
    manager: &DocumentManager,
    id: &DocumentId,
    path: &[&str],
) -> crate::StructureRow {
    let state = manager.structure_state(id).expect("state");
    assert!(state.available, "{:?}", state.reason);
    let mut rows = manager
        .structure_children(id, state.revision, None, 0, 500)
        .expect("top")
        .rows;
    let mut current = None;
    for step in path {
        let (kind, name) = step
            .strip_prefix('@')
            .map_or((RowKind::Element, *step), |name| (RowKind::Attribute, name));
        let found = rows
            .iter()
            .find(|row| row.row.kind == kind && row.row.key.as_deref() == Some(name))
            .unwrap_or_else(|| panic!("no row {step}"))
            .row
            .clone();
        rows = manager
            .structure_children(id, state.revision, Some(found.id), 0, 500)
            .expect("children")
            .rows;
        current = Some(found);
    }
    current.expect("a path")
}

fn set(
    manager: &DocumentManager,
    id: &DocumentId,
    path: &[&str],
    value: &str,
) -> Result<(), String> {
    let row = xml_row(manager, id, path);
    let revision = manager.structure_state(id).expect("state").revision;
    manager
        .structure_edit(
            id,
            revision,
            &StructureEdit::SetValue {
                row: row.id,
                value: value.into(),
                format: DataFormat::Base64,
            },
        )
        .map(|_| ())
        .map_err(|error| error.to_string())
}

/// Sets a value and checks the whole result, the value read back, one undo and one redo.
fn check(path: &[&str], value: &str, from: &str, to: &str) {
    let (_root, manager) = manager();
    let id = open_xml(&manager, XML);
    set(&manager, &id, path, value).unwrap_or_else(|error| panic!("{path:?}: {error}"));
    let after = text(&manager, &id);
    assert_eq!(after, XML.replacen(from, to, 1), "{path:?}");
    assert_eq!(
        XML.matches(from).count(),
        1,
        "the fixture holds {from:?} once"
    );
    let shown = xml_row(&manager, &id, path).value.unwrap_or_default();
    assert_eq!(shown, value, "{path:?} reads back as typed");
    manager.undo(&id).expect("undo");
    assert_eq!(text(&manager, &id), XML, "one undo restores every byte");
    manager.redo(&id).expect("redo");
    assert_eq!(text(&manager, &id), after);
}

#[test]
fn an_attribute_keeps_its_quote_and_escapes_only_what_it_must() {
    check(
        &["catalog", "@version"],
        "2.0",
        "<catalog version=\"1.0\"",
        "<catalog version=\"2.0\"",
    );
    // Double quotes: `"`, `&` and `<` are escaped; `'` and `>` are not.
    check(
        &["catalog", "@version"],
        "say \"hi\" & 'bye' <now> ",
        "<catalog version=\"1.0\"",
        "<catalog version=\"say &quot;hi&quot; &amp; 'bye' &lt;now> \"",
    );
    // Single quotes: `'` is escaped, `"` is not; untouched references stay as written.
    check(
        &["catalog", "@note"],
        "it's \"really\" fine",
        "note='it&apos;s \"fine\"'",
        "note='it&apos;s \"really\" fine'",
    );
}

#[test]
fn a_new_tab_or_line_break_in_an_attribute_is_a_reference_and_old_ones_stay() {
    // Shown as an XML parser reads it: the raw tab and line break are spaces.
    let (_root, manager) = manager();
    let id = open_xml(&manager, XML);
    assert_eq!(
        xml_row(&manager, &id, &["catalog", "book", "@tags"])
            .value
            .as_deref(),
        Some("a b      c")
    );
    assert_eq!(
        xml_row(&manager, &id, &["catalog", "book", "@code"])
            .value
            .as_deref(),
        Some("ABC")
    );
    // Changing one letter keeps the raw tab and line break the user did not touch.
    check(
        &["catalog", "book", "@tags"],
        "A b      c",
        "tags=\"a\tb\r\n     c\"",
        "tags=\"A\tb\r\n     c\"",
    );
    // A new tab and line break are written as references, so they read back as typed.
    check(
        &["catalog", "book", "@tags"],
        "a b      c\tand\nmore",
        "tags=\"a\tb\r\n     c\"",
        "tags=\"a\tb\r\n     c&#9;and&#10;more\"",
    );
    // References the user did not touch stay as written.
    check(
        &["catalog", "book", "@code"],
        "ABCD",
        "code=\"&#x41;&#66;C\"",
        "code=\"&#x41;&#66;CD\"",
    );
}

#[test]
fn text_keeps_the_spaces_and_line_breaks_around_it() {
    // Shown trimmed; the line breaks and indentation around it stay.
    check(
        &["catalog", "book", "title"],
        "Tom & Jerry & Spike",
        "      Tom &amp; Jerry\r\n",
        "      Tom &amp; Jerry &amp; Spike\r\n",
    );
    // A line break typed in the text is written as the document's (CRLF).
    check(
        &["catalog", "book", "title"],
        "Tom\n& Jerry",
        "      Tom &amp; Jerry\r\n",
        "      Tom\r\n&amp; Jerry\r\n",
    );
    // Multi-line text: one character changed keeps every line break.
    check(
        &["catalog", "book", "poem"],
        "line one\nline 2",
        "<poem>line one\r\nline two</poem>",
        "<poem>line one\r\nline 2</poem>",
    );
    // An empty element gets its text between the tags.
    check(
        &["catalog", "book", "empty"],
        "now",
        "<empty></empty>",
        "<empty>now</empty>",
    );
    // `]]>` can't stand in text: its `>` is escaped.
    check(
        &["catalog", "book", "empty"],
        "a]]>b",
        "<empty></empty>",
        "<empty>a]]&gt;b</empty>",
    );
}

#[test]
fn xml_space_preserve_shows_and_keeps_every_space() {
    let (_root, manager) = manager();
    let id = open_xml(&manager, XML);
    assert_eq!(
        xml_row(&manager, &id, &["catalog", "book", "pre"])
            .value
            .as_deref(),
        Some("  two  spaces  ")
    );
    check(
        &["catalog", "book", "pre"],
        "  two  spaces   and more ",
        "  two  spaces  </pre>",
        "  two  spaces   and more </pre>",
    );
    check(
        &["catalog", "book", "pre"],
        " two spaces",
        "<pre xml:space=\"preserve\">  two  spaces  </pre>",
        "<pre xml:space=\"preserve\"> two spaces</pre>",
    );
}

#[test]
fn confirming_a_value_unchanged_makes_no_edit() {
    let (_root, manager) = manager();
    let id = open_xml(&manager, XML);
    let before = snapshot(&manager, &id);
    for (path, value) in [
        (&["catalog", "book", "@tags"][..], "a b      c"),
        (&["catalog", "book", "@code"][..], "ABC"),
        (&["catalog", "book", "title"][..], "Tom & Jerry"),
        (&["catalog", "book", "pre"][..], "  two  spaces  "),
        (&["catalog", "@note"][..], "it's \"fine\""),
    ] {
        set(&manager, &id, path, value).expect("no edit");
        assert_eq!(snapshot(&manager, &id), before, "{path:?}");
    }
}

#[test]
fn cdata_mixed_content_entities_and_other_edits_are_refused_with_raw_named() {
    let (_root, manager) = manager();
    let id = open_xml(&manager, XML);
    let before = snapshot(&manager, &id);
    let refused = |path: &[&str], value: &str| {
        let error = set(&manager, &id, path, value).expect_err("refused");
        assert!(error.contains("Raw"), "{path:?}: {error}");
        assert_eq!(snapshot(&manager, &id), before, "{path:?}");
        error
    };
    assert!(refused(&["catalog", "book", "raw"], "x").contains("CDATA"));
    assert!(refused(&["catalog", "book", "p"], "x").contains("mix"));
    assert!(refused(&["catalog", "book", "made"], "x").contains("entity"));
    assert!(refused(&["catalog", "book"], "x").contains("elements"));
    refused(&["catalog", "book", "none"], "x");
    // A character XML does not allow, by name.
    for (path, value, name) in [
        (&["catalog", "@version"][..], "a\u{7}b", "U+0007"),
        (&["catalog", "book", "title"][..], "\u{1b}[31m", "U+001B"),
        (&["catalog", "book", "pre"][..], "\u{fffe}", "U+FFFE"),
    ] {
        let error = set(&manager, &id, path, value).expect_err("refused");
        assert!(error.contains(name), "{path:?}: {error}");
        assert_eq!(snapshot(&manager, &id), before, "{path:?}");
    }
    // Rows that are not values, and every edit but a value's.
    let state = manager.structure_state(&id).expect("state");
    let book = xml_row(&manager, &id, &["catalog", "book"]);
    let rows = manager
        .structure_children(&id, state.revision, Some(book.id), 0, 500)
        .expect("children")
        .rows;
    let title = xml_row(&manager, &id, &["catalog", "book", "title"]);
    let version = xml_row(&manager, &id, &["catalog", "@version"]);
    let mut requests = vec![
        StructureEdit::SetKey {
            row: version.id,
            key: "v".into(),
        },
        StructureEdit::ChangeType {
            row: title.id,
            to: PlistType::Integer,
            confirm: true,
        },
        StructureEdit::Add {
            row: title.id,
            inside: false,
            kind: PlistType::String,
            key: None,
            value: None,
        },
        StructureEdit::Delete { row: title.id },
        StructureEdit::Duplicate { row: title.id },
        StructureEdit::Move {
            row: title.id,
            direction: Direction::Down,
        },
    ];
    let p = rows
        .iter()
        .find(|row| row.row.key.as_deref() == Some("p"))
        .expect("p");
    let pieces = manager
        .structure_children(&id, state.revision, Some(p.row.id), 0, 500)
        .expect("pieces")
        .rows;
    let comment = manager
        .structure_children(
            &id,
            state.revision,
            Some(xml_row(&manager, &id, &["catalog"]).id),
            0,
            500,
        )
        .expect("catalog")
        .rows
        .into_iter()
        .find(|row| row.row.kind == RowKind::Comment)
        .expect("comment");
    // The text pieces of mixed content (`<b>` itself holds only text and can be edited).
    let texts = pieces
        .iter()
        .filter(|row| row.row.kind == RowKind::Text)
        .map(|row| row.row.id);
    assert_eq!(texts.clone().count(), 2);
    for row in texts.chain([comment.row.id]) {
        requests.push(StructureEdit::SetValue {
            row,
            value: "x".into(),
            format: DataFormat::Base64,
        });
    }
    for request in requests {
        let error = manager
            .structure_edit(&id, state.revision, &request)
            .expect_err("refused")
            .to_string();
        assert!(error.contains("Raw"), "{request:?}: {error}");
        assert_eq!(snapshot(&manager, &id), before, "{request:?}");
    }
}

/// A small, fixed-seed generator, so a failure repeats exactly.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    fn below(&mut self, bound: usize) -> usize {
        usize::try_from(self.next() % bound as u64).unwrap_or(0)
    }
}

/// Pieces typed into values: the characters XML escapes, spaces and line
/// breaks at the edges, `]]>`, a lone CR, and characters beyond ASCII.
const PIECES: &[&str] = &[
    "a",
    "Z",
    "&",
    "<",
    ">",
    "\"",
    "'",
    "]]>",
    "]",
    " ",
    "  ",
    "\t",
    "\n",
    "\r",
    "\r\n",
    "caf\u{e9}",
    "\u{65e5}\u{672c}",
    "\u{1f600}",
    "&amp;",
    "x y",
    "\u{a0}",
];

/// Every row of the tree, read page by page.
fn all_rows(manager: &DocumentManager, id: &DocumentId) -> Vec<crate::StructureRow> {
    let state = manager.structure_state(id).expect("state");
    assert!(state.available, "{:?}", state.reason);
    let mut rows = Vec::new();
    let mut pending = vec![None];
    while let Some(parent) = pending.pop() {
        let page = manager
            .structure_children(id, state.revision, parent, 0, 500)
            .expect("children");
        for row in page.rows {
            if row.row.child_count > 0 {
                pending.push(Some(row.row.id));
            }
            rows.push(row.row);
        }
    }
    rows
}

/// The shown value with a piece inserted, removed, or replaced somewhere.
fn typed(random: &mut Random, shown: &str) -> String {
    let mut characters: Vec<char> = shown.chars().collect();
    let at = random.below(characters.len() + 1);
    let piece: Vec<char> = PIECES[random.below(PIECES.len())].chars().collect();
    match random.below(4) {
        0 if at < characters.len() => {
            let length = 1 + random.below((characters.len() - at).min(4));
            characters.drain(at..at + length);
        }
        1 if at < characters.len() => {
            characters.splice(at..=at, piece);
        }
        2 => characters = piece,
        _ => {
            characters.splice(at..at, piece);
        }
    }
    characters.into_iter().collect()
}

fn random_xml_edits(fixture: &str, seed: u64) {
    let (_root, manager) = manager();
    let id = open_xml(&manager, fixture);
    let crlf = fixture.contains("\r\n");
    let mut random = Random(seed);
    let mut applied = 0_usize;
    let mut refused = 0_usize;
    for step in 0..300 {
        let rows = all_rows(&manager, &id);
        let target = rows[random.below(rows.len())].clone();
        let shown = target.value.clone().unwrap_or_default();
        let value = typed(&mut random, &shown);
        let request = if random.below(12) == 0 {
            StructureEdit::Delete { row: target.id }
        } else {
            StructureEdit::SetValue {
                row: target.id,
                value: value.clone(),
                format: DataFormat::Base64,
            }
        };
        let before = snapshot(&manager, &id);
        let old = text(&manager, &id);
        let revision = manager.structure_state(&id).expect("state").revision;
        match manager.structure_edit(&id, revision, &request) {
            Ok(result) if result.document.is_some() => {
                applied += 1;
                let new = text(&manager, &id);
                // Only the row's own bytes changed.
                let same_start = old
                    .bytes()
                    .zip(new.bytes())
                    .take_while(|(a, b)| a == b)
                    .count();
                let same_end = old
                    .bytes()
                    .rev()
                    .zip(new.bytes().rev())
                    .take_while(|(a, b)| a == b)
                    .count();
                let changed_end = old.len().saturating_sub(same_end).max(same_start);
                assert!(
                    target.start <= same_start && changed_end <= target.end,
                    "step {step}, {request:?}: bytes {same_start}..{changed_end} are outside the row {}..{}",
                    target.start,
                    target.end
                );
                // Still well-formed, and the value reads back as typed.
                let state = manager.structure_state(&id).expect("state");
                assert!(
                    state.available,
                    "step {step}, {request:?}: {:?}\n{new}",
                    state.reason
                );
                let row = all_rows(&manager, &id)
                    .into_iter()
                    .find(|row| row.start == target.start)
                    .expect("the row is still there");
                let expected = if target.kind == RowKind::Attribute || target.preserve {
                    value.clone()
                } else {
                    value.trim_matches([' ', '\t', '\n']).to_owned()
                };
                assert_eq!(
                    row.value.unwrap_or_default(),
                    expected,
                    "step {step}, {request:?}\n{new}"
                );
                if crlf {
                    assert!(
                        !new.replace("\r\n", "").contains(['\n', '\r']),
                        "step {step}: only CRLF"
                    );
                }
            }
            Ok(_) => assert_eq!(snapshot(&manager, &id), before, "step {step}: {request:?}"),
            Err(error) => {
                // The editor's own check catching a planned edit would be a planner bug.
                assert!(
                    !error.to_string().contains("would not be"),
                    "step {step}, {request:?}: {error}"
                );
                refused += 1;
                assert_eq!(snapshot(&manager, &id), before, "step {step}: {request:?}");
            }
        }
    }
    assert!(
        applied > 100,
        "only {applied} edits applied ({refused} refused)"
    );
    let edited = text(&manager, &id);
    for _ in 0..applied {
        manager.undo(&id).expect("undo");
    }
    assert_eq!(
        text(&manager, &id).as_bytes(),
        fixture.as_bytes(),
        "undo restores every byte"
    );
    for _ in 0..applied {
        manager.redo(&id).expect("redo");
    }
    assert_eq!(text(&manager, &id), edited);
}

#[test]
fn random_edits_change_only_the_value_keep_the_xml_well_formed_and_undo_restores_every_byte() {
    // `NULIS_EDIT_SEED` tries another seed; the default keeps the test repeatable.
    let seed = std::env::var("NULIS_EDIT_SEED")
        .ok()
        .and_then(|seed| seed.parse().ok())
        .unwrap_or(0x5eed_2026_1225_0058_u64);
    random_xml_edits(XML, seed);
    // LF line endings and a BOM.
    random_xml_edits(
        &format!("\u{feff}{}", XML.replace("\r\n", "\n")),
        seed ^ 0xff,
    );
}
