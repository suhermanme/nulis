//! Binary property lists in Tree, through the editor (Plan 7, M59).

use super::super::{DocumentManager, TextEncoding};
use crate::structure::bplist::tests::{every_type, Writer};
use crate::structure::edit::{DataFormat, StructureEdit};
use crate::structure::RowKind;
use std::fs;

fn open(
    manager: &DocumentManager,
    root: &tempfile::TempDir,
    bytes: &[u8],
) -> super::super::DocumentId {
    let path = root.path().join("Preferences.plist");
    fs::write(&path, bytes).expect("write");
    manager.open_file(&path).expect("open").document_id
}

#[test]
fn a_binary_property_list_shows_a_read_only_tree_named_by_document_bytes() {
    let root = tempfile::tempdir().expect("root");
    let manager = DocumentManager::new(root.path().join("sessions"));
    let bytes = every_type();
    let id = open(&manager, &root, &bytes);
    let state = manager.structure_state(&id).expect("state");
    assert!(state.available, "{:?}", state.reason);
    assert_eq!(state.kind, "bplist");
    assert_eq!((state.root_count, state.row_count), (1, 22));
    let top = manager
        .structure_children(&id, state.revision, None, 0, 10)
        .expect("top");
    let dict = &top.rows[0];
    assert_eq!(dict.row.kind, RowKind::Dictionary);
    let entries = manager
        .structure_children(&id, state.revision, Some(dict.row.id), 0, 500)
        .expect("entries")
        .rows;
    // Each row names its object's bytes: Show in Hex goes there.
    for entry in &entries {
        let start = usize::try_from(entry.start_byte).expect("offset");
        let end = usize::try_from(entry.end_byte).expect("offset");
        assert!(
            8 <= start && start < end && end <= bytes.len() - 32,
            "{entry:?}"
        );
        assert!(entry.row.read_only);
    }
    let utf16 = entries
        .iter()
        .find(|entry| entry.row.key.as_deref() == Some("utf16"))
        .expect("utf16");
    assert_eq!(
        bytes[usize::try_from(utf16.start_byte).expect("offset")] >> 4,
        0x6
    );
    // Copy Value and Copy Path.
    let details = manager
        .structure_details(&id, state.revision, utf16.row.id)
        .expect("details");
    assert_eq!(details.path, "/utf16");
    assert_eq!(
        details.value.as_deref(),
        Some("caf\u{e9} \u{1f600} \u{65e5}\u{672c}")
    );
    // The filter.
    let found = manager
        .structure_filter(&id, state.revision, "uid")
        .expect("filter");
    assert_eq!(found.matched.len(), 1);
    // No text offset names a row in a binary file.
    let located = manager
        .structure_locate(&id, state.revision, utf16.start_byte)
        .expect("locate");
    assert_eq!(located.ancestry, vec![]);
    // Edits are refused, and nothing changes.
    let before = manager.summary(&id).expect("summary");
    let error = manager
        .structure_edit(
            &id,
            state.revision,
            &StructureEdit::SetValue {
                row: utf16.row.id,
                value: "x".into(),
                format: DataFormat::Base64,
            },
        )
        .expect_err("read-only");
    assert!(error.to_string().contains("read-only"), "{error}");
    assert_eq!(manager.summary(&id).expect("summary"), before);
}

#[test]
fn a_damaged_binary_property_list_gives_the_reason_and_the_byte() {
    let root = tempfile::tempdir().expect("root");
    let manager = DocumentManager::new(root.path().join("sessions"));
    let mut w = Writer::default();
    let top = w.array(&[]);
    w.set_array(top, &[top]);
    let id = open(&manager, &root, &w.finish(top));
    let state = manager.structure_state(&id).expect("state");
    assert!(!state.available);
    assert!(state
        .reason
        .as_deref()
        .unwrap_or_default()
        .contains("contains itself"));
    assert_eq!(state.problem_byte.as_deref(), Some("8"));
    manager.close_document(&id, true).expect("close");
    // A file over the row limit says so, with no byte to show.
    let mut w = Writer::default();
    let mut below = w.int(1);
    for _ in 0..6 {
        below = w.array(&[below; 12]);
    }
    let id = open(&manager, &root, &w.finish(below));
    let state = manager.structure_state(&id).expect("state");
    assert!(!state.available);
    assert!(state
        .reason
        .as_deref()
        .unwrap_or_default()
        .contains("1,000,000 rows"));
    assert_eq!(state.problem_byte, None);
}

#[test]
fn the_encoding_does_not_change_how_a_binary_property_list_reads() {
    let root = tempfile::tempdir().expect("root");
    let manager = DocumentManager::new(root.path().join("sessions"));
    let id = open(&manager, &root, &every_type());
    let utf8 = manager.structure_state(&id).expect("state");
    manager
        .set_encoding(&id, TextEncoding::Windows1252)
        .expect("encoding");
    let latin = manager.structure_state(&id).expect("state");
    assert!(latin.available);
    assert_eq!(latin.row_count, utf8.row_count);
    let rows = |revision| {
        manager
            .structure_filter(&id, revision, "caf")
            .expect("filter")
            .rows
            .into_iter()
            .map(|row| (row.row.value, row.start_byte))
            .collect::<Vec<_>>()
    };
    let after = rows(latin.revision);
    assert!(after
        .iter()
        .any(|(value, _)| value.as_deref() == Some("caf\u{e9} \u{1f600} \u{65e5}\u{672c}")));
}

#[test]
fn a_binary_property_list_over_the_size_limit_has_no_tree() {
    let root = tempfile::tempdir().expect("root");
    let manager = DocumentManager::new(root.path().join("sessions"));
    let mut writer = Writer::default();
    let over = usize::try_from(super::super::MAX_TOOL_BYTES).expect("small") + 1;
    let data = writer.data(&vec![7; over]);
    let top = writer.array(&[data]);
    let id = open(&manager, &root, &writer.finish(top));
    let state = manager.structure_state(&id).expect("state");
    assert!(!state.available);
    assert_eq!(state.kind, "bplist");
    assert_eq!(
        state.reason.as_deref(),
        Some("Tree shows documents of up to 8 MiB")
    );
    assert_eq!(state.problem_byte, None);
}
