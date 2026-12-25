//! XML edits in Tree (M58): attribute values and simple text, as splices.

use super::super::super::{DocumentId, DocumentManager, TextEncoding};
use super::tests::{bytes, manager, snapshot, text};
use crate::structure::edit::{DataFormat, Direction, PlistType, StructureEdit};
use crate::structure::RowKind;

/// CRLF, both quote characters, references, a raw tab and line break in an
/// attribute, indented text, `xml:space`, CDATA, mixed content, a custom
/// entity, a comment, an empty element, namespaced attributes, and text
/// with `]` and `>` in it.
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
    "    <mark>a]>b ]x]></mark>\r\n",
    "    <ns:item xmlns:ns=\"urn:nulis:test\" ns:id=\"n1\" xml:lang=\"en\">named</ns:item>\r\n",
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

/// Sets a value in a small document, checks every byte and the value read
/// back, and that one undo restores the document.
fn check_in(fixture: &str, path: &[&str], value: &str, expected: &str) {
    let (_root, manager) = manager();
    let id = open_xml(&manager, fixture);
    set(&manager, &id, path, value).unwrap_or_else(|error| panic!("{path:?}: {error}"));
    assert_eq!(text(&manager, &id), expected, "{path:?}");
    let shown = xml_row(&manager, &id, path).value.unwrap_or_default();
    assert_eq!(shown, value, "{path:?} reads back as typed");
    manager.undo(&id).expect("undo");
    assert_eq!(text(&manager, &id), fixture, "one undo restores every byte");
}

#[test]
fn kept_characters_joined_into_cdata_end_get_only_their_gt_escaped() {
    let doc = "<r><a>]x]></a><b>a]>b</b><c>]]x></c><d>]x></d></r>";
    // The `>` follows a kept `]`: only the `>` is rewritten.
    check_in(
        doc,
        &["r", "a"],
        "]]>",
        &doc.replacen("<a>]x]></a>", "<a>]]&gt;</a>", 1),
    );
    check_in(
        doc,
        &["r", "b"],
        "]]]>b",
        &doc.replacen("<b>a]>b</b>", "<b>]]]&gt;b</b>", 1),
    );
    // The `>` follows the changed run directly.
    check_in(
        doc,
        &["r", "c"],
        "]]>",
        &doc.replacen("<c>]]x></c>", "<c>]]&gt;</c>", 1),
    );
    check_in(
        doc,
        &["r", "d"],
        "]]>",
        &doc.replacen("<d>]x></d>", "<d>]]&gt;</d>", 1),
    );
}

#[test]
fn a_raw_cr_never_joins_a_raw_lf_in_a_file_with_mixed_line_endings() {
    // LF is the document's line ending, and lone CRs stand in a value.
    let doc = "<r>\n<a>a\rxb</a>\n<c>p\rq\nr</c>\n<d v=\"p\rq\nr\"/>\n</r>\n";
    // A line break typed after a lone CR.
    check_in(
        doc,
        &["r", "a"],
        "a\n\nb",
        &doc.replacen("a\rxb", "a\r\r\nb", 1),
    );
    // The text between a lone CR and an LF deleted, in text and in an attribute.
    check_in(
        doc,
        &["r", "c"],
        "p\n\nr",
        &doc.replacen("p\rq\nr</c>", "p\r\r\nr</c>", 1),
    );
    check_in(
        doc,
        &["r", "d", "@v"],
        "p  r",
        &doc.replacen("v=\"p\rq\nr\"", "v=\"p\r\r\nr\"", 1),
    );
    // CR is the document's line ending: a typed line break just before a raw LF.
    let doc = "<r>\r<e>a\nb</e>\r</r>\r";
    check_in(
        doc,
        &["r", "e"],
        "ax\n\nb",
        &doc.replacen("a\nb", "ax\r\n\nb", 1),
    );
}

#[test]
fn namespaced_attributes_and_elements_are_edited_by_their_full_names() {
    let item = ["catalog", "book", "ns:item"];
    check(
        &[item[0], item[1], item[2], "@ns:id"],
        "n2 & more",
        "ns:id=\"n1\"",
        "ns:id=\"n2 &amp; more\"",
    );
    check(
        &[item[0], item[1], item[2], "@xml:lang"],
        "en-GB",
        "xml:lang=\"en\"",
        "xml:lang=\"en-GB\"",
    );
    check(
        &[item[0], item[1], item[2], "@xmlns:ns"],
        "urn:nulis:other",
        "xmlns:ns=\"urn:nulis:test\"",
        "xmlns:ns=\"urn:nulis:other\"",
    );
    check(&item, "renamed", ">named</ns:item>", ">renamed</ns:item>");
}

#[test]
fn a_namespace_declaration_keeps_a_value_namespaces_allow() {
    let (_root, manager) = manager();
    let id = open_xml(&manager, XML);
    let before = snapshot(&manager, &id);
    let declaration = ["catalog", "book", "ns:item", "@xmlns:ns"];
    // XML Namespaces 1.0 does not let a prefix be undeclared, or bound to a reserved name.
    for value in [
        "",
        "http://www.w3.org/XML/1998/namespace",
        "http://www.w3.org/2000/xmlns/",
    ] {
        let error = set(&manager, &id, &declaration, value).expect_err("refused");
        assert!(error.contains("namespace"), "{value:?}: {error}");
        assert_eq!(snapshot(&manager, &id), before, "{value:?}");
    }
    // Other attributes may be empty.
    set(
        &manager,
        &id,
        &["catalog", "book", "ns:item", "@xml:lang"],
        "",
    )
    .expect("empty");
}

#[test]
fn windows_1252_xml_is_written_in_its_own_bytes() {
    let (root, manager) = manager();
    let original =
        b"<?xml version=\"1.0\" encoding=\"windows-1252\"?>\n<menu note='caf\xE9'>\n  <dish>cr\xE8me br\xFBl\xE9e</dish>\n</menu>\n";
    let id = open_bytes(&root, &manager, original, TextEncoding::Windows1252);
    // The text after a character beyond ASCII, and an attribute.
    set(
        &manager,
        &id,
        &["menu", "dish"],
        "cr\u{e8}me br\u{fb}l\u{e9}e \u{20ac}5",
    )
    .expect("text");
    set(&manager, &id, &["menu", "@note"], "caf\u{e9}s & bars").expect("attribute");
    assert_eq!(
        bytes(&manager, &id),
        b"<?xml version=\"1.0\" encoding=\"windows-1252\"?>\n<menu note='caf\xE9s &amp; bars'>\n  <dish>cr\xE8me br\xFBl\xE9e \x805</dish>\n</menu>\n"
    );
    assert_eq!(
        xml_row(&manager, &id, &["menu", "dish"]).value.as_deref(),
        Some("cr\u{e8}me br\u{fb}l\u{e9}e \u{20ac}5")
    );
    // A character Windows-1252 cannot store is refused, and nothing changes.
    let before = snapshot(&manager, &id);
    assert!(set(&manager, &id, &["menu", "dish"], "\u{65e5}").is_err());
    assert_eq!(snapshot(&manager, &id), before);
    manager.undo(&id).expect("undo");
    manager.undo(&id).expect("undo");
    assert_eq!(bytes(&manager, &id), original);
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

/// Every row of the tree, read page by page, with its document bytes.
fn all_rows(
    manager: &DocumentManager,
    id: &DocumentId,
) -> Vec<(crate::StructureRow, usize, usize)> {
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
            let bytes = |at: u64| usize::try_from(at).expect("offset");
            rows.push((row.row, bytes(row.start_byte), bytes(row.end_byte)));
        }
    }
    rows
}

/// The shown value with a piece inserted, removed, or replaced somewhere;
/// or with a line break added or the text removed next to a line break, or
/// a `]` brought before a `]>`, where joins go wrong.
fn typed(random: &mut Random, shown: &str) -> String {
    let mut characters: Vec<char> = shown.chars().collect();
    let at = random.below(characters.len() + 1);
    let piece: Vec<char> = PIECES[random.below(PIECES.len())].chars().collect();
    let positions = |wanted: &[char]| -> Vec<usize> {
        (0..characters.len())
            .filter(|at| wanted.contains(&characters[*at]))
            .collect()
    };
    match random.below(6) {
        0 if at < characters.len() => {
            let length = 1 + random.below((characters.len() - at).min(4));
            characters.drain(at..at + length);
        }
        1 if at < characters.len() => {
            characters.splice(at..=at, piece);
        }
        2 => characters = piece,
        4 => {
            let breaks = positions(&['\n', ' ']);
            if let Some(&from) = breaks.get(random.below(breaks.len().max(1))) {
                let next = breaks
                    .iter()
                    .find(|at| **at > from)
                    .copied()
                    .unwrap_or(characters.len());
                if random.below(2) == 0 {
                    characters.insert(from + 1, '\n');
                } else {
                    characters.drain(from + 1..next);
                }
            }
        }
        5 => {
            // Before a `]>`: a new `]`, or the text since the `]` before it removed.
            let pairs: Vec<usize> = (1..characters.len())
                .filter(|at| characters[at - 1] == ']' && characters[*at] == '>')
                .map(|at| at - 1)
                .collect();
            if let Some(&pair) = pairs.get(random.below(pairs.len().max(1))) {
                match (0..pair).rev().find(|at| characters[*at] == ']') {
                    Some(earlier) if random.below(2) == 0 => {
                        characters.drain(earlier + 1..pair);
                    }
                    _ => characters.insert(pair, ']'),
                }
            }
        }
        _ => {
            characters.splice(at..at, piece);
        }
    }
    characters.into_iter().collect()
}

/// Opens a fixture's bytes from a file in an encoding, as XML.
fn open_bytes(
    root: &tempfile::TempDir,
    manager: &DocumentManager,
    fixture: &[u8],
    encoding: TextEncoding,
) -> DocumentId {
    let path = root.path().join("random.xml");
    std::fs::write(&path, fixture).expect("write");
    let id = manager.open_file(&path).expect("open").document_id;
    manager.set_language(&id, "xml").expect("language");
    if encoding != TextEncoding::Utf8 {
        manager.set_encoding(&id, encoding).expect("encoding");
    }
    id
}

#[allow(clippy::too_many_lines)]
fn random_xml_edits(name: &str, fixture: &[u8], encoding: TextEncoding, seed: u64) {
    const STEPS: usize = 1_000;
    let (root, manager) = manager();
    let id = open_bytes(&root, &manager, fixture, encoding);
    // Files that use CRLF alone must keep using it alone.
    let only_crlf = {
        let pairs = fixture.windows(2).filter(|pair| pair == b"\r\n").count();
        let lone = String::from_utf8_lossy(fixture).replace("\r\n", "");
        pairs > 0 && !lone.contains(['\r', '\n'])
    };
    let mut random = Random(seed);
    let mut applied = 0_usize;
    let mut refused = 0_usize;
    for step in 0..STEPS {
        let rows = all_rows(&manager, &id);
        let (target, target_start, target_end) = rows[random.below(rows.len())].clone();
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
        let old = bytes(&manager, &id);
        let revision = manager.structure_state(&id).expect("state").revision;
        match manager.structure_edit(&id, revision, &request) {
            Ok(result) if result.document.is_some() => {
                applied += 1;
                let new = bytes(&manager, &id);
                let shown_new = String::from_utf8_lossy(&new);
                // Only the row's own bytes changed.
                let same_start = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
                let same_end = old
                    .iter()
                    .rev()
                    .zip(new.iter().rev())
                    .take_while(|(a, b)| a == b)
                    .count();
                let changed_end = old.len().saturating_sub(same_end).max(same_start);
                assert!(
                    target_start <= same_start && changed_end <= target_end,
                    "{name}, step {step}, {request:?}: bytes {same_start}..{changed_end} are outside the row {target_start}..{target_end}",
                );
                // Still well-formed, and the value reads back as typed.
                let state = manager.structure_state(&id).expect("state");
                assert!(
                    state.available,
                    "{name}, step {step}, {request:?}: {:?}\n{shown_new}",
                    state.reason
                );
                let row = all_rows(&manager, &id)
                    .into_iter()
                    .find(|(_, start, _)| *start == target_start)
                    .expect("the row is still there")
                    .0;
                let expected = if target.kind == RowKind::Attribute || target.preserve {
                    value.clone()
                } else {
                    value.trim_matches([' ', '\t', '\n']).to_owned()
                };
                assert_eq!(
                    row.value.unwrap_or_default(),
                    expected,
                    "{name}, step {step}, {request:?}\n{shown_new}"
                );
                if only_crlf {
                    assert!(
                        !shown_new.replace("\r\n", "").contains(['\n', '\r']),
                        "{name}, step {step}: only CRLF"
                    );
                }
            }
            Ok(_) => assert_eq!(
                snapshot(&manager, &id),
                before,
                "{name}, step {step}: {request:?}"
            ),
            Err(error) => {
                // The editor's own check, or the planner's last guard, catching
                // a planned edit would be a planner bug.
                let error = error.to_string();
                assert!(
                    !error.contains("would not be") && !error.contains("reads back"),
                    "{name}, step {step}, {request:?}: {error}"
                );
                refused += 1;
                assert_eq!(
                    snapshot(&manager, &id),
                    before,
                    "{name}, step {step}: {request:?}"
                );
            }
        }
    }
    assert!(
        applied > STEPS / 5,
        "{name}: only {applied} edits applied ({refused} refused)"
    );
    let edited = bytes(&manager, &id);
    for _ in 0..applied {
        manager.undo(&id).expect("undo");
    }
    assert_eq!(
        bytes(&manager, &id),
        fixture,
        "{name}: undo restores every byte"
    );
    for _ in 0..applied {
        manager.redo(&id).expect("redo");
    }
    assert_eq!(bytes(&manager, &id), edited);
}

/// The fixture with LF, CRLF and lone CR line endings by turns, and lone
/// CRs and LFs inside values.
fn mixed_line_endings() -> String {
    // LF first, so a typed line break is written as LF.
    let endings = ["\n", "\r\n", "\r"];
    XML.replace("line one\r\nline two", "a\rb\nc\r\rd\r\ne\rf\ng")
        .replace("a\tb\r\n     c", "a\rb\nc\r\rd\r\ne")
        .replace("Tom &amp; Jerry", "Tom\r&amp;\nJerry\r")
        .split("\r\n")
        .zip(endings.iter().cycle())
        .map(|(line, ending)| [line, ending].concat())
        .collect::<String>()
        .trim_end()
        .to_owned()
        + "\n"
}

/// The fixture as Windows-1252 bytes, with characters beyond ASCII in it.
fn windows_1252() -> Vec<u8> {
    XML.replace("encoding=\"UTF-8\"", "encoding=\"windows-1252\"")
        .replace("Tom &amp; Jerry", "Tom &amp; J\u{e9}r\u{f4}me \u{20ac}")
        .replace("tags=\"a", "tags=\"\u{e0}")
        .chars()
        .map(|character| match character {
            '\u{20ac}' => 0x80,
            _ => u8::try_from(u32::from(character)).expect("in Latin-1"),
        })
        .collect()
}

#[test]
fn random_edits_change_only_the_value_keep_the_xml_well_formed_and_undo_restores_every_byte() {
    // `NULIS_EDIT_SEED` tries another seed; the default keeps the test repeatable.
    let seed = std::env::var("NULIS_EDIT_SEED")
        .ok()
        .and_then(|seed| seed.parse().ok())
        .unwrap_or(0x5eed_2026_1225_0058_u64);
    let mixed = mixed_line_endings();
    let lf = format!("\u{feff}{}", XML.replace("\r\n", "\n"));
    let latin = windows_1252();
    let fixtures: [(&str, &[u8], TextEncoding); 4] = [
        ("CRLF", XML.as_bytes(), TextEncoding::Utf8),
        // LF line endings and a BOM.
        ("LF and BOM", lf.as_bytes(), TextEncoding::Utf8),
        // LF, CRLF and lone CR, inside values too.
        ("mixed line endings", mixed.as_bytes(), TextEncoding::Utf8),
        // Windows-1252: characters it cannot store are refused.
        ("Windows-1252", &latin, TextEncoding::Windows1252),
    ];
    for (number, (name, fixture, encoding)) in (0_u64..).zip(fixtures) {
        // Four runs each, from seeds derived from the one given.
        for run in 0..4_u64 {
            let derived = seed ^ (number << 16 | run).wrapping_mul(0x9e37_79b9_7f4a_7c15);
            random_xml_edits(&format!("{name}, run {run}"), fixture, encoding, derived);
        }
    }
}
