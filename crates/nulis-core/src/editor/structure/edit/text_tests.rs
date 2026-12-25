//! Text in keys and values: line breaks, a lone CR, and characters XML
//! does not allow (the M57 review).

use super::super::super::DocumentManager;
use super::tests::{bytes, manager, open, row, snapshot, text, FIXTURE};
use crate::plist_tools::validate_plist;
use crate::structure::edit::{DataFormat, PlistType, StructureEdit};

fn set_value(row: u32, value: &str) -> StructureEdit {
    StructureEdit::SetValue {
        row,
        value: value.into(),
        format: DataFormat::Base64,
    }
}

fn shown(manager: &DocumentManager, id: &super::super::super::DocumentId, row: u32) -> String {
    let at = manager.structure_state(id).expect("state").revision;
    manager
        .structure_details(id, at, row)
        .expect("details")
        .value
        .unwrap_or_default()
}

/// FIXTURE (CRLF) with a three-line string under `Name`.
fn multi_line(newline: &str) -> String {
    let fixture = if newline == "\n" {
        FIXTURE.replace("\r\n", "\n")
    } else {
        FIXTURE.to_owned()
    };
    fixture.replace(
        "Nulis &amp; co",
        &format!("line 1{newline}line 2{newline}line 3"),
    )
}

#[test]
fn changing_one_character_of_a_multi_line_value_keeps_every_line_break() {
    for newline in ["\r\n", "\n"] {
        let (_root, manager) = manager();
        let file = multi_line(newline);
        let id = open(&manager, &file);
        let name = row(&manager, &id, &["Name"]);
        // XML reads any line ending as LF, so the value is shown with LF.
        assert_eq!(shown(&manager, &id, name), "line 1\nline 2\nline 3");
        let before = snapshot(&manager, &id);
        let at = manager.structure_state(&id).expect("state").revision;
        // Confirmed as shown: no edit, even in a CRLF file.
        let same = manager
            .structure_edit(&id, at, &set_value(name, "line 1\nline 2\nline 3"))
            .expect("same");
        assert!(same.document.is_none(), "{newline:?}");
        assert_eq!(snapshot(&manager, &id), before);
        // One character changed: line breaks are written as the document writes them.
        manager
            .structure_edit(&id, at, &set_value(name, "line 1\nline X\nline 3"))
            .expect("edit");
        assert_eq!(
            text(&manager, &id),
            file.replace("line 2", "line X"),
            "{newline:?}"
        );
        validate_plist(&text(&manager, &id)).expect("valid");
        manager.undo(&id).expect("undo");
        assert_eq!(bytes(&manager, &id), file.as_bytes());
    }
}

#[test]
fn a_lone_cr_is_written_as_a_reference_and_reads_back_as_typed() {
    let (_root, manager) = manager();
    let id = open(&manager, FIXTURE);
    let name = row(&manager, &id, &["Name"]);
    let at = manager.structure_state(&id).expect("state").revision;
    manager
        .structure_edit(&id, at, &set_value(name, "a\rb\nc"))
        .expect("edit");
    assert!(text(&manager, &id).contains("<string>a&#13;b\r\nc</string>"));
    let name = row(&manager, &id, &["Name"]);
    assert_eq!(shown(&manager, &id, name), "a\rb\nc");
    // A key with a line break is written the same way.
    let count = row(&manager, &id, &["Count"]);
    let at = manager.structure_state(&id).expect("state").revision;
    manager
        .structure_edit(
            &id,
            at,
            &StructureEdit::SetKey {
                row: count,
                key: "two\nlines".into(),
            },
        )
        .expect("key");
    assert!(text(&manager, &id).contains("<key>two\r\nlines</key>"));
    validate_plist(&text(&manager, &id)).expect("valid");
}

#[test]
fn characters_xml_does_not_allow_are_refused_by_name() {
    let (_root, manager) = manager();
    let id = open(&manager, FIXTURE);
    for bad in ['\u{7}', '\u{0}', '\u{1b}', '\u{fffe}', '\u{ffff}', '\u{b}'] {
        let typed = format!("terminal {bad}[0m output");
        let name = row(&manager, &id, &["Name"]);
        let count = row(&manager, &id, &["Count"]);
        let list = row(&manager, &id, &["List"]);
        let at = manager.structure_state(&id).expect("state").revision;
        let before = snapshot(&manager, &id);
        let name_code = format!("U+{:04X}", u32::from(bad));
        for request in [
            set_value(name, &typed),
            StructureEdit::SetKey {
                row: count,
                key: typed.clone(),
            },
            StructureEdit::Add {
                row: name,
                inside: false,
                kind: PlistType::String,
                key: Some(typed.clone()),
                value: None,
            },
            StructureEdit::Add {
                row: list,
                inside: true,
                kind: PlistType::String,
                key: None,
                value: Some(typed.clone()),
            },
        ] {
            let error = manager
                .structure_edit(&id, at, &request)
                .expect_err("refused");
            let message = format!("{error:?}");
            assert!(
                message.contains(&name_code) && message.contains("XML does not allow"),
                "{request:?}: {message}"
            );
            assert_eq!(snapshot(&manager, &id), before, "{request:?}");
        }
    }
}

#[test]
fn a_duplicated_key_with_a_line_break_follows_the_document_line_ending() {
    let (_root, manager) = manager();
    let id = open(&manager, FIXTURE);
    let count = row(&manager, &id, &["Count"]);
    let at = manager.structure_state(&id).expect("state").revision;
    manager
        .structure_edit(
            &id,
            at,
            &StructureEdit::SetKey {
                row: count,
                key: "two\nlines".into(),
            },
        )
        .expect("key");
    let count = row(&manager, &id, &["two\nlines"]);
    let at = manager.structure_state(&id).expect("state").revision;
    manager
        .structure_edit(&id, at, &StructureEdit::Duplicate { row: count })
        .expect("duplicate");
    let after = text(&manager, &id);
    assert!(after.contains("<key>two\r\nlines copy</key>"), "{after}");
    assert!(
        !after.replace("\r\n", "").contains('\n'),
        "only CRLF line endings"
    );
    validate_plist(&after).expect("valid");
}
