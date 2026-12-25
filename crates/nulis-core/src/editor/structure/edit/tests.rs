//! Tree edits through the editor: exact bytes, one undo step, refusals.

use super::super::super::{DocumentId, DocumentManager, EditorError, TextEncoding};
use crate::plist_tools::validate_plist;
use crate::structure::edit::{DataFormat, Direction, PlistType, StructureEdit};
use crate::structure::{PathStep, RowKind};
use std::fs;

/// A property list with a BOM, CRLF, tabs, a DOCTYPE, odd spacing, and a
/// comment in every place plan §4.12 names.
pub(super) const FIXTURE: &str = concat!(
    "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n",
    "<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\r\n",
    "<plist version=\"1.0\">\r\n",
    "<dict>\r\n",
    "\t<!-- about the name -->\r\n",
    "\t<key>Name</key>\r\n",
    "\t<string>Nulis &amp; co</string> <!-- trailing -->\r\n",
    "\r\n",
    "\t<!-- Section: numbers -->\r\n",
    "\r\n",
    "\t<key>Count</key>   <!-- between key and value -->\r\n",
    "\t<integer>42</integer>\r\n",
    "\t<key>List</key>\r\n",
    "\t<array>\r\n",
    "\t\t<string>a</string><string>b</string>\r\n",
    "\t\t<!-- above c -->\r\n",
    "\t\t<string>c</string>\r\n",
    "\t\t<!-- end of list -->\r\n",
    "\t</array>\r\n",
    "\t<key>Empty</key>\r\n",
    "\t<dict/>\r\n",
    "\t<key>Flag</key>\t\t<true/>\r\n",
    "\t<key>Blob</key>\r\n",
    "\t<data>\r\n\tSGVsbG8=\r\n\t</data>\r\n",
    "</dict>\r\n",
    "</plist>\r\n",
);

pub(super) fn manager() -> (tempfile::TempDir, DocumentManager) {
    let root = tempfile::tempdir().expect("root");
    let manager = DocumentManager::new(root.path().join("sessions"));
    (root, manager)
}

pub(super) fn open(manager: &DocumentManager, text: &str) -> DocumentId {
    let document = manager
        .create_untitled("Info.plist".into(), text.into())
        .expect("document");
    manager
        .set_language(&document.document_id, "plist")
        .expect("language");
    document.document_id
}

pub(super) fn bytes(manager: &DocumentManager, id: &DocumentId) -> Vec<u8> {
    let sessions = manager.sessions.lock().expect("sessions");
    let table = sessions[id].document.table();
    table.read_vec(0, table.len()).expect("bytes")
}

pub(super) fn text(manager: &DocumentManager, id: &DocumentId) -> String {
    String::from_utf8(bytes(manager, id)).expect("UTF-8")
}

/// Everything a refused edit must leave alone.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Snapshot {
    pub(super) bytes: Vec<u8>,
    pub(super) revision: u64,
    pub(super) dirty: bool,
    pub(super) can_undo: bool,
    pub(super) can_redo: bool,
}

pub(super) fn snapshot(manager: &DocumentManager, id: &DocumentId) -> Snapshot {
    let sessions = manager.sessions.lock().expect("sessions");
    let session = &sessions[id];
    let table = session.document.table();
    Snapshot {
        bytes: table.read_vec(0, table.len()).expect("bytes"),
        revision: table.revision(),
        dirty: !session.document.is_clean(),
        can_undo: session.document.can_undo(),
        can_redo: session.document.can_redo(),
    }
}

pub(super) fn revision(manager: &DocumentManager, id: &DocumentId) -> u64 {
    manager.structure_state(id).expect("state").revision
}

/// A row by its path: keys in a dictionary, positions in an array.
pub(super) fn row(manager: &DocumentManager, id: &DocumentId, path: &[&str]) -> u32 {
    let state = manager.structure_state(id).expect("state");
    assert!(state.available, "{:?}", state.reason);
    let top = manager
        .structure_children(id, state.revision, None, 0, 500)
        .expect("top");
    let mut current = top.rows[0].row.clone();
    for step in path {
        let children = manager
            .structure_children(id, state.revision, Some(current.id), 0, 500)
            .expect("children");
        current = match step.parse::<usize>() {
            Ok(index) if current.kind == RowKind::Array => children.rows[index].row.clone(),
            _ => children
                .rows
                .iter()
                .find(|row| row.row.key.as_deref() == Some(*step))
                .unwrap_or_else(|| panic!("no row {step}"))
                .row
                .clone(),
        };
    }
    current.id
}

pub(super) fn edit(
    manager: &DocumentManager,
    id: &DocumentId,
    edit: &StructureEdit,
) -> Result<super::StructureEditResult, EditorError> {
    manager.structure_edit(id, revision(manager, id), edit)
}

/// Applies an edit and checks the exact result, one undo, and one redo.
fn check(build: impl Fn(&DocumentManager, &DocumentId) -> StructureEdit, expected: &str) {
    let (_root, manager) = manager();
    let id = open(&manager, FIXTURE);
    let request = build(&manager, &id);
    let result = edit(&manager, &id, &request).expect("edit");
    assert!(result.confirm.is_none());
    let after = text(&manager, &id);
    assert_eq!(after, expected, "edit {request:?}");
    validate_plist(&after).expect("still a valid property list");
    manager.undo(&id).expect("undo");
    assert_eq!(
        bytes(&manager, &id),
        FIXTURE.as_bytes(),
        "undo of {request:?}"
    );
    manager.redo(&id).expect("redo");
    assert_eq!(text(&manager, &id), expected, "redo of {request:?}");
}

#[test]
fn the_fixture_has_a_tree() {
    let (_root, manager) = manager();
    let id = open(&manager, FIXTURE);
    validate_plist(FIXTURE).expect("valid");
    let state = manager.structure_state(&id).expect("state");
    assert!(state.available, "{:?}", state.reason);
}

#[test]
fn editing_a_key_changes_only_the_key() {
    check(
        |manager, id| StructureEdit::SetKey {
            row: row(manager, id, &["Count"]),
            key: "Total <all>".into(),
        },
        &FIXTURE.replace("<key>Count</key>", "<key>Total &lt;all&gt;</key>"),
    );
}

#[test]
fn editing_values_changes_only_the_value_element() {
    check(
        |manager, id| StructureEdit::SetValue {
            row: row(manager, id, &["Name"]),
            value: "Tom & Jerry".into(),
            format: DataFormat::Base64,
        },
        &FIXTURE.replace(
            "<string>Nulis &amp; co</string>",
            "<string>Tom &amp; Jerry</string>",
        ),
    );
    check(
        |manager, id| StructureEdit::SetValue {
            row: row(manager, id, &["Count"]),
            value: " -9223372036854775808 ".into(),
            format: DataFormat::Base64,
        },
        &FIXTURE.replace(
            "<integer>42</integer>",
            "<integer>-9223372036854775808</integer>",
        ),
    );
    check(
        |manager, id| StructureEdit::SetValue {
            row: row(manager, id, &["Flag"]),
            value: "false".into(),
            format: DataFormat::Base64,
        },
        &FIXTURE.replace("<true/>", "<false/>"),
    );
    check(
        |manager, id| StructureEdit::SetValue {
            row: row(manager, id, &["Blob"]),
            value: "48 69".into(),
            format: DataFormat::Hex,
        },
        &FIXTURE.replace("<data>\r\n\tSGVsbG8=\r\n\t</data>", "<data>SGk=</data>"),
    );
    check(
        |manager, id| StructureEdit::SetValue {
            row: row(manager, id, &["List", "2"]),
            value: "see".into(),
            format: DataFormat::Base64,
        },
        &FIXTURE.replace("<string>c</string>", "<string>see</string>"),
    );
}

#[test]
fn changing_a_type_keeps_a_value_that_fits_and_asks_before_losing_one() {
    check(
        |manager, id| StructureEdit::ChangeType {
            row: row(manager, id, &["Count"]),
            to: PlistType::String,
            confirm: false,
        },
        &FIXTURE.replace("<integer>42</integer>", "<string>42</string>"),
    );
    check(
        |manager, id| StructureEdit::ChangeType {
            row: row(manager, id, &["Count"]),
            to: PlistType::Real,
            confirm: false,
        },
        &FIXTURE.replace("<integer>42</integer>", "<real>42</real>"),
    );

    let (_root, manager) = manager();
    let id = open(&manager, FIXTURE);
    let before = snapshot(&manager, &id);
    let asked = edit(
        &manager,
        &id,
        &StructureEdit::ChangeType {
            row: row(&manager, &id, &["Name"]),
            to: PlistType::Integer,
            confirm: false,
        },
    )
    .expect("asked");
    assert_eq!(
        asked.confirm.as_deref(),
        Some("Changing \u{201c}Name\u{201d} to Integer replaces its value with 0.")
    );
    assert_eq!(snapshot(&manager, &id), before);
    let asked = edit(
        &manager,
        &id,
        &StructureEdit::ChangeType {
            row: row(&manager, &id, &["List"]),
            to: PlistType::String,
            confirm: false,
        },
    )
    .expect("asked");
    assert_eq!(
        asked.confirm.as_deref(),
        Some("Changing \u{201c}List\u{201d} to String removes its 3 items.")
    );
    assert_eq!(snapshot(&manager, &id), before);

    check(
        |manager, id| StructureEdit::ChangeType {
            row: row(manager, id, &["List"]),
            to: PlistType::Dictionary,
            confirm: true,
        },
        &FIXTURE.replace(
            "<array>\r\n\t\t<string>a</string><string>b</string>\r\n\t\t<!-- above c -->\r\n\t\t<string>c</string>\r\n\t\t<!-- end of list -->\r\n\t</array>",
            "<dict/>",
        ),
    );
}

#[test]
fn adding_copies_the_neighbors_indentation_and_line_ending() {
    // After a dictionary entry whose value has a trailing comment.
    check(
        |manager, id| StructureEdit::Add {
            row: row(manager, id, &["Name"]),
            inside: false,
            kind: PlistType::Integer,
            key: Some("Build".into()),
            value: Some("7".into()),
        },
        &FIXTURE.replace(
            "<!-- trailing -->\r\n",
            "<!-- trailing -->\r\n\t<key>Build</key>\r\n\t<integer>7</integer>\r\n",
        ),
    );
    // Inside an array: after its last item, above the closing comment.
    check(
        |manager, id| StructureEdit::Add {
            row: row(manager, id, &["List"]),
            inside: true,
            kind: PlistType::String,
            key: None,
            value: Some("d".into()),
        },
        &FIXTURE.replace(
            "\t\t<string>c</string>\r\n",
            "\t\t<string>c</string>\r\n\t\t<string>d</string>\r\n",
        ),
    );
    // Inside an empty dictionary written as <dict/>; the key is made unique.
    check(
        |manager, id| StructureEdit::Add {
            row: row(manager, id, &["Empty"]),
            inside: true,
            kind: PlistType::Boolean,
            key: None,
            value: None,
        },
        &FIXTURE.replace(
            "\t<dict/>\r\n",
            "\t<dict>\r\n\t\t<key>New item</key>\r\n\t\t<false/>\r\n\t</dict>\r\n",
        ),
    );
    // Two rows on one line: the new one goes after b on the same line.
    check(
        |manager, id| StructureEdit::Add {
            row: row(manager, id, &["List", "0"]),
            inside: false,
            kind: PlistType::Date,
            key: None,
            value: None,
        },
        &FIXTURE.replace(
            "<string>a</string><string>b</string>",
            "<string>a</string> <date>2001-01-01T00:00:00Z</date><string>b</string>",
        ),
    );
}

#[test]
fn deleting_takes_the_comments_that_belong_to_the_row() {
    // The first row of the dictionary: the comment above it and the one after it go too.
    check(
        |manager, id| StructureEdit::Delete {
            row: row(manager, id, &["Name"]),
        },
        &FIXTURE.replace(
            "\t<!-- about the name -->\r\n\t<key>Name</key>\r\n\t<string>Nulis &amp; co</string> <!-- trailing -->\r\n",
            "",
        ),
    );
    // A comment between key and value goes; the section comment above stays.
    check(
        |manager, id| StructureEdit::Delete {
            row: row(manager, id, &["Count"]),
        },
        &FIXTURE.replace(
            "\t<key>Count</key>   <!-- between key and value -->\r\n\t<integer>42</integer>\r\n",
            "",
        ),
    );
    // The comment directly above goes; the one before the closing tag stays.
    check(
        |manager, id| StructureEdit::Delete {
            row: row(manager, id, &["List", "2"]),
        },
        &FIXTURE.replace("\t\t<!-- above c -->\r\n\t\t<string>c</string>\r\n", ""),
    );
    // Two rows on one line: only b and the space before it.
    check(
        |manager, id| StructureEdit::Delete {
            row: row(manager, id, &["List", "1"]),
        },
        &FIXTURE.replace("<string>a</string><string>b</string>", "<string>a</string>"),
    );
}

#[test]
fn duplicating_copies_the_row_with_a_new_key() {
    check(
        |manager, id| StructureEdit::Duplicate {
            row: row(manager, id, &["Count"]),
        },
        &FIXTURE.replace(
            "\t<integer>42</integer>\r\n",
            "\t<integer>42</integer>\r\n\t<key>Count copy</key>   <!-- between key and value -->\r\n\t<integer>42</integer>\r\n",
        ),
    );
    check(
        |manager, id| StructureEdit::Duplicate {
            row: row(manager, id, &["List", "2"]),
        },
        &FIXTURE.replace(
            "\t\t<string>c</string>\r\n",
            "\t\t<string>c</string>\r\n\t\t<string>c</string>\r\n",
        ),
    );
}

#[test]
fn moving_swaps_rows_with_their_comments_and_leaves_section_comments() {
    // Count moves above Name: Name's comments go with Name, the section comment stays.
    check(
        |manager, id| StructureEdit::Move {
            row: row(manager, id, &["Count"]),
            direction: Direction::Up,
        },
        &FIXTURE.replace(
            "\t<!-- about the name -->\r\n\t<key>Name</key>\r\n\t<string>Nulis &amp; co</string> <!-- trailing -->\r\n\r\n\t<!-- Section: numbers -->\r\n\r\n\t<key>Count</key>   <!-- between key and value -->\r\n\t<integer>42</integer>\r\n",
            "\t<key>Count</key>   <!-- between key and value -->\r\n\t<integer>42</integer>\r\n\r\n\t<!-- Section: numbers -->\r\n\r\n\t<!-- about the name -->\r\n\t<key>Name</key>\r\n\t<string>Nulis &amp; co</string> <!-- trailing -->\r\n",
        ),
    );
    // c, with the comment above it, moves above b; the closing comment stays.
    check(
        |manager, id| StructureEdit::Move {
            row: row(manager, id, &["List", "2"]),
            direction: Direction::Up,
        },
        &FIXTURE.replace(
            "<string>a</string><string>b</string>\r\n\t\t<!-- above c -->\r\n\t\t<string>c</string>",
            "<string>a</string><!-- above c -->\r\n\t\t<string>c</string>\r\n\t\t<string>b</string>",
        ),
    );
    // Two rows on one line.
    check(
        |manager, id| StructureEdit::Move {
            row: row(manager, id, &["List", "0"]),
            direction: Direction::Down,
        },
        &FIXTURE.replace(
            "<string>a</string><string>b</string>",
            "<string>b</string><string>a</string>",
        ),
    );
}

#[test]
fn windows_1252_text_before_the_value_keeps_its_bytes() {
    let (root, manager) = manager();
    let path = root.path().join("legacy.plist");
    let head = b"<?xml version=\"1.0\" encoding=\"windows-1252\"?>\n<plist version=\"1.0\">\n<dict>\n\t<key>Caf\xE9</key>\n\t<string>cr\xE8me br\xFBl\xE9e</string>\n\t<key>Price</key>\n\t<string>";
    let tail = b"</string>\n</dict>\n</plist>\n";
    let original = [&head[..], b"4", &tail[..]].concat();
    fs::write(&path, &original).expect("write");
    let id = manager.open_file(&path).expect("open").document_id;
    manager.set_language(&id, "plist").expect("language");
    manager
        .set_encoding(&id, TextEncoding::Windows1252)
        .expect("encoding");
    let price = row(&manager, &id, &["Price"]);
    edit(
        &manager,
        &id,
        &StructureEdit::SetValue {
            row: price,
            value: "5 \u{20ac}".into(),
            format: DataFormat::Base64,
        },
    )
    .expect("edit");
    assert_eq!(
        bytes(&manager, &id),
        [&head[..], b"5 \x80", &tail[..]].concat()
    );
    // A key before it, with a non-ASCII character in it.
    let cafe = row(&manager, &id, &["Caf\u{e9}"]);
    edit(
        &manager,
        &id,
        &StructureEdit::SetKey {
            row: cafe,
            key: "Caf\u{e9}s".into(),
        },
    )
    .expect("key");
    let after = bytes(&manager, &id);
    let key_at = after
        .windows(10)
        .position(|window| window == b"Caf\xE9s</key")
        .expect("new key");
    assert_eq!(&after[key_at - 5..key_at], b"<key>");
    manager.undo(&id).expect("undo");
    manager.undo(&id).expect("undo");
    assert_eq!(bytes(&manager, &id), original);
    // A character Windows-1252 cannot store is refused.
    let before = snapshot(&manager, &id);
    let refused = edit(
        &manager,
        &id,
        &StructureEdit::SetValue {
            row: row(&manager, &id, &["Price"]),
            value: "\u{65e5}".into(),
            format: DataFormat::Base64,
        },
    );
    assert!(refused.is_err());
    assert_eq!(snapshot(&manager, &id), before);
}

#[test]
#[allow(clippy::too_many_lines)] // One table of every refusal, each checked the same way.
fn refused_edits_change_nothing() {
    let (root, manager) = manager();
    let id = open(&manager, FIXTURE);
    // One accepted edit first, so there is history and an unsaved mark to keep.
    edit(
        &manager,
        &id,
        &StructureEdit::SetValue {
            row: row(&manager, &id, &["Count"]),
            value: "43".into(),
            format: DataFormat::Base64,
        },
    )
    .expect("first edit");
    let before = snapshot(&manager, &id);
    let current = revision(&manager, &id);
    let count = row(&manager, &id, &["Count"]);
    let name = row(&manager, &id, &["Name"]);
    let root_row = row(&manager, &id, &[]);
    let set = |value: &str| StructureEdit::SetValue {
        row: count,
        value: value.into(),
        format: DataFormat::Base64,
    };
    let refusals: Vec<(&str, u64, StructureEdit)> = vec![
        ("stale revision", current - 1, set("1")),
        ("not a number", current, set("forty")),
        ("too big for 64 bits", current, set("18446744073709551616")),
        (
            "a bad date",
            current,
            StructureEdit::ChangeType {
                row: count,
                to: PlistType::Date,
                confirm: false,
            },
        ),
        (
            "duplicate key",
            current,
            StructureEdit::SetKey {
                row: count,
                key: "Name".into(),
            },
        ),
        (
            "duplicate key on add",
            current,
            StructureEdit::Add {
                row: name,
                inside: false,
                kind: PlistType::String,
                key: Some("List".into()),
                value: None,
            },
        ),
        (
            "bad Base64",
            current,
            StructureEdit::SetValue {
                row: row(&manager, &id, &["Blob"]),
                value: "not base64!".into(),
                format: DataFormat::Base64,
            },
        ),
        (
            "odd hex",
            current,
            StructureEdit::SetValue {
                row: row(&manager, &id, &["Blob"]),
                value: "ABC".into(),
                format: DataFormat::Hex,
            },
        ),
        (
            "the top value",
            current,
            StructureEdit::Delete { row: root_row },
        ),
        (
            "first item up",
            current,
            StructureEdit::Move {
                row: name,
                direction: Direction::Up,
            },
        ),
        (
            "an unknown row",
            current,
            StructureEdit::Delete { row: 9_999 },
        ),
        (
            "over 1 MiB inserted",
            current,
            StructureEdit::SetValue {
                row: name,
                value: "x".repeat(super::MAX_EDIT_BYTES + 1),
                format: DataFormat::Base64,
            },
        ),
    ];
    for (name, at, request) in refusals {
        let refused = manager.structure_edit(&id, at, &request);
        if name != "a bad date" {
            assert!(refused.is_err(), "{name}: {refused:?}");
        }
        assert_eq!(snapshot(&manager, &id), before, "{name}");
    }

    manager.toggle_read_only(&id).expect("read-only");
    let before = snapshot(&manager, &id);
    assert!(matches!(
        edit(&manager, &id, &set("44")),
        Err(EditorError::ReadOnly)
    ));
    assert_eq!(snapshot(&manager, &id), before);

    // A document over 8 MiB has no tree, so nothing to edit.
    let path = root.path().join("big.plist");
    let mut big = String::from("<?xml version=\"1.0\"?>\n<plist version=\"1.0\">\n<array>\n");
    while big.len() <= 8 * 1024 * 1024 {
        big.push_str("\t<string>filler filler filler filler</string>\n");
    }
    big.push_str("</array>\n</plist>\n");
    fs::write(&path, &big).expect("write");
    let big_id = manager.open_file(&path).expect("open").document_id;
    manager.set_language(&big_id, "plist").expect("language");
    let state = manager.structure_state(&big_id).expect("state");
    assert!(!state.available);
    let before = snapshot(&manager, &big_id);
    assert!(manager
        .structure_edit(&big_id, state.revision, &StructureEdit::Delete { row: 1 })
        .is_err());
    assert_eq!(snapshot(&manager, &big_id), before);
}

#[test]
#[allow(clippy::too_many_lines)] // One story: edits, undo and redo, seen from two panes.
fn rows_are_found_again_after_each_edit_and_its_undo_and_redo() {
    let (_root, manager) = manager();
    let id = open(&manager, FIXTURE);
    let state = manager.structure_state(&id).expect("state");
    // Two panes: one has List expanded with c selected; the other Empty expanded and Blob selected.
    let step = |index: u32, key: Option<&str>, siblings: u32| PathStep {
        index,
        key: key.map(str::to_owned),
        name: None,
        siblings,
    };
    let list = vec![step(0, None, 1), step(2, Some("List"), 6)];
    let c = vec![step(0, None, 1), step(2, Some("List"), 6), step(2, None, 3)];
    let empty = vec![step(0, None, 1), step(3, Some("Empty"), 6)];
    let blob = vec![step(0, None, 1), step(5, Some("Blob"), 6)];
    let panes = [
        vec![list.clone(), c.clone()],
        vec![empty.clone(), blob.clone()],
    ];
    let names = |revision_from: u64| -> Vec<Vec<Option<String>>> {
        let at = manager.structure_state(&id).expect("state").revision;
        panes
            .iter()
            .map(|paths| {
                manager
                    .structure_resolve(&id, at, Some(revision_from), paths)
                    .expect("resolve")
                    .rows
                    .into_iter()
                    .map(|row| row.map(|row| row.row.key.or(row.row.value).unwrap_or_default()))
                    .collect()
            })
            .collect()
    };
    let all = |a: &str, b: &str, c: &str, d: &str| {
        vec![
            vec![Some(a.to_owned()), Some(b.to_owned())],
            vec![Some(c.to_owned()), Some(d.to_owned())],
        ]
    };
    let start = state.revision;
    // Insert an item before c: by position alone c would be lost (the count changed).
    edit(
        &manager,
        &id,
        &StructureEdit::Add {
            row: row(&manager, &id, &["List", "0"]),
            inside: false,
            kind: PlistType::String,
            key: None,
            value: Some("new".into()),
        },
    )
    .expect("add");
    assert_eq!(names(start), all("List", "c", "Empty", "Blob"));
    // Without the record of the edit, the position rule cannot be sure.
    let at = manager.structure_state(&id).expect("state").revision;
    let unsure = manager
        .structure_resolve(&id, at, None, std::slice::from_ref(&c))
        .expect("resolve");
    assert_eq!(unsure.rows, vec![None]);

    manager.undo(&id).expect("undo");
    assert_eq!(names(start), all("List", "c", "Empty", "Blob"));
    let undone = manager.structure_state(&id).expect("state").revision;
    manager.redo(&id).expect("redo");
    assert_eq!(names(start), all("List", "c", "Empty", "Blob"));
    assert_eq!(names(undone), all("List", "c", "Empty", "Blob"));
    manager.undo(&id).expect("undo again");

    // Delete Count (above List), duplicate a, move c up, then undo each.
    let base = manager.structure_state(&id).expect("state").revision;
    edit(
        &manager,
        &id,
        &StructureEdit::Delete {
            row: row(&manager, &id, &["Count"]),
        },
    )
    .expect("delete");
    edit(
        &manager,
        &id,
        &StructureEdit::Duplicate {
            row: row(&manager, &id, &["List", "0"]),
        },
    )
    .expect("duplicate");
    edit(
        &manager,
        &id,
        &StructureEdit::Move {
            row: row(&manager, &id, &["List", "3"]),
            direction: Direction::Up,
        },
    )
    .expect("move");
    assert_eq!(names(base), all("List", "c", "Empty", "Blob"));
    let moved = text(&manager, &id);
    assert!(moved.contains("<string>a</string> <string>a</string>"));
    manager.undo(&id).expect("undo move");
    manager.undo(&id).expect("undo duplicate");
    manager.undo(&id).expect("undo delete");
    assert_eq!(bytes(&manager, &id), FIXTURE.as_bytes());
    assert_eq!(names(base), all("List", "c", "Empty", "Blob"));

    // A deleted row is gone in every pane that had it.
    let before_delete = manager.structure_state(&id).expect("state").revision;
    edit(
        &manager,
        &id,
        &StructureEdit::Delete {
            row: row(&manager, &id, &["List", "2"]),
        },
    )
    .expect("delete c");
    let found = names(before_delete);
    assert_eq!(found[0], vec![Some("List".to_owned()), None]);
    assert_eq!(
        found[1],
        vec![Some("Empty".to_owned()), Some("Blob".to_owned())]
    );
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

    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }
}

const WORDS: &[&str] = &[
    "alpha",
    "Tom & Jerry",
    "<tag>",
    "caf\u{e9}",
    "\u{65e5}\u{672c}",
    "a]]>b",
    "  spaced  ",
    "",
    "x\"y'z",
    "Name",
    "List",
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

fn random_value(random: &mut Random, kind: RowKind) -> String {
    match kind {
        RowKind::Integer => format!("{}", random.next().cast_signed()),
        RowKind::Real => format!("{}.{}", random.below(1000), random.below(100)),
        RowKind::Boolean => random.pick(&["true", "false"]).to_string(),
        RowKind::Date => format!(
            "20{:02}-0{}-1{}T0{}:30:00Z",
            random.below(99),
            1 + random.below(9),
            random.below(9),
            random.below(9)
        ),
        RowKind::Data => random
            .pick(&["SGVsbG8=", "", "AAEC", "3q2+7w=="])
            .to_string(),
        _ => random.pick(WORDS).to_string(),
    }
}

#[test]
fn random_edits_keep_the_plist_valid_and_undo_restores_every_byte() {
    const TYPES: [PlistType; 8] = [
        PlistType::String,
        PlistType::Integer,
        PlistType::Real,
        PlistType::Boolean,
        PlistType::Date,
        PlistType::Data,
        PlistType::Dictionary,
        PlistType::Array,
    ];
    let (_root, manager) = manager();
    let id = open(&manager, FIXTURE);
    // `NULIS_EDIT_SEED` tries another seed; the default keeps the test repeatable.
    let seed = std::env::var("NULIS_EDIT_SEED")
        .ok()
        .and_then(|seed| seed.parse().ok())
        .unwrap_or(0x5eed_2026_1225_0057_u64);
    let mut random = Random(seed);
    let mut applied = 0_usize;
    let mut refused = 0_usize;
    for step in 0..500 {
        let rows = all_rows(&manager, &id);
        // The top row now and then: changing its type would empty the tree.
        let target = if rows.len() > 1 && random.below(20) != 0 {
            random.pick(&rows[1..]).clone()
        } else {
            rows[0].clone()
        };
        let large = bytes(&manager, &id).len() > 64 * 1024;
        let request = match random.below(10) {
            0 => StructureEdit::SetKey {
                row: target.id,
                key: random.pick(WORDS).to_string(),
            },
            1 | 2 => StructureEdit::SetValue {
                row: target.id,
                value: random_value(&mut random, target.kind),
                format: DataFormat::Base64,
            },
            3 => StructureEdit::ChangeType {
                row: target.id,
                to: *random.pick(&TYPES),
                confirm: random.below(4) == 0,
            },
            4 | 5 => StructureEdit::Add {
                row: target.id,
                inside: random.below(2) == 0,
                kind: *random.pick(&TYPES),
                key: (random.below(2) == 0).then(|| random.pick(WORDS).to_string()),
                value: None,
            },
            6 => StructureEdit::Delete { row: target.id },
            7 if !large => StructureEdit::Duplicate { row: target.id },
            _ => StructureEdit::Move {
                row: target.id,
                direction: if random.below(2) == 0 {
                    Direction::Up
                } else {
                    Direction::Down
                },
            },
        };
        let before = snapshot(&manager, &id);
        match edit(&manager, &id, &request) {
            Ok(result) if result.document.is_some() => {
                applied += 1;
                let after = text(&manager, &id);
                validate_plist(&after)
                    .unwrap_or_else(|error| panic!("step {step}, {request:?}: {error:?}\n{after}"));
                assert!(after.starts_with('\u{feff}'), "step {step}: the BOM stays");
                assert!(
                    !after.replace("\r\n", "").contains(['\n', '\r']),
                    "step {step}, {request:?}: only CRLF line endings"
                );
            }
            Ok(_) => {
                refused += 1;
                assert_eq!(snapshot(&manager, &id), before, "step {step}: {request:?}");
            }
            Err(error) => {
                // The editor's own check catching a planned edit would be a planner bug.
                assert!(
                    !error.to_string().contains("would not be a valid"),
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
    let edited = bytes(&manager, &id);
    for _ in 0..applied {
        manager.undo(&id).expect("undo");
    }
    assert_eq!(bytes(&manager, &id), FIXTURE.as_bytes());
    for _ in 0..applied {
        manager.redo(&id).expect("redo");
    }
    assert_eq!(bytes(&manager, &id), edited);
}
