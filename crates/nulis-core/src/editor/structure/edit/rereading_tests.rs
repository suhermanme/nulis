//! Tree edits across a reload, an encoding change and a View As change, and
//! confirming values that are long or written in an unusual way (the review
//! of pull request #40, carried into M57).

use super::super::super::{DocumentId, DocumentManager, EditorError, TextEncoding};
use super::tests::{bytes, manager, open, row, snapshot, text, FIXTURE};
use crate::structure::edit::{DataFormat, Direction, StructureEdit};
use crate::structure::PathStep;
use std::fs;

fn open_file(
    root: &tempfile::TempDir,
    manager: &DocumentManager,
    text: &str,
) -> (std::path::PathBuf, DocumentId) {
    let path = root.path().join("Info.plist");
    fs::write(&path, text).expect("write");
    (
        path.clone(),
        manager.open_file(&path).expect("open").document_id,
    )
}

fn no_mark() -> &'static str {
    FIXTURE.trim_start_matches('\u{feff}')
}

fn set_value(row: u32, value: &str) -> StructureEdit {
    StructureEdit::SetValue {
        row,
        value: value.into(),
        format: DataFormat::Base64,
    }
}

/// The file changed outside: an entry was added before `Count`, so rows move.
fn changed_outside() -> String {
    FIXTURE.replace(
        "\t<key>Count</key>",
        "\t<key>Added</key>\r\n\t<string>outside</string>\r\n\t<key>Count</key>",
    )
}

#[test]
fn after_a_reload_an_edit_lands_on_the_right_entry_of_the_new_file() {
    let (root, manager) = manager();
    let (path, id) = open_file(&root, &manager, FIXTURE);
    let before = manager.structure_state(&id).expect("state");
    let count_before = row(&manager, &id, &["Count"]);
    fs::write(&path, changed_outside()).expect("write");
    let reloaded = manager.reload(&id, false).expect("reload");
    assert!(reloaded.revision > before.revision);
    let count = row(&manager, &id, &["Count"]);
    assert_ne!(count, count_before, "the rows moved");
    let at = manager.structure_state(&id).expect("state").revision;
    manager
        .structure_edit(&id, at, &set_value(count, "7"))
        .expect("edit");
    assert_eq!(
        text(&manager, &id),
        changed_outside().replace("<integer>42</integer>", "<integer>7</integer>")
    );
    manager.undo(&id).expect("undo");
    assert_eq!(bytes(&manager, &id), changed_outside().as_bytes());
}

#[test]
fn an_edit_prepared_before_a_reload_encoding_change_or_view_as_is_refused() {
    let (root, manager) = manager();
    // Without the byte order mark, which Windows-1252 would read as text before the root.
    let (path, id) = open_file(&root, &manager, no_mark());

    // Reload.
    let at = manager.structure_state(&id).expect("state").revision;
    let count = row(&manager, &id, &["Count"]);
    fs::write(&path, changed_outside().trim_start_matches('\u{feff}')).expect("write");
    manager.reload(&id, false).expect("reload");
    let before = snapshot(&manager, &id);
    let refused = manager.structure_edit(&id, at, &set_value(count, "7"));
    assert!(
        matches!(refused, Err(EditorError::StaleRevision { .. })),
        "{refused:?}"
    );
    assert_eq!(snapshot(&manager, &id), before);

    // Encoding.
    let at = manager.structure_state(&id).expect("state").revision;
    let count = row(&manager, &id, &["Count"]);
    manager
        .set_encoding(&id, TextEncoding::Windows1252)
        .expect("encoding");
    let before = snapshot(&manager, &id);
    let refused = manager.structure_edit(&id, at, &set_value(count, "7"));
    assert!(
        matches!(refused, Err(EditorError::StaleRevision { .. })),
        "{refused:?}"
    );
    assert_eq!(snapshot(&manager, &id), before);

    // View As XML, and back.
    let at = manager.structure_state(&id).expect("state").revision;
    let count = row(&manager, &id, &["Count"]);
    manager.set_language(&id, "xml").expect("language");
    let before = snapshot(&manager, &id);
    assert!(manager
        .structure_edit(&id, at, &set_value(count, "7"))
        .is_err());
    manager.set_language(&id, "plist").expect("language");
    let refused = manager.structure_edit(&id, at, &set_value(count, "7"));
    assert!(
        matches!(refused, Err(EditorError::StaleRevision { .. })),
        "{refused:?}"
    );
    assert_eq!(snapshot(&manager, &id).bytes, before.bytes);
    assert!(!snapshot(&manager, &id).dirty);
}

/// The path of `Count` and of the first `List` item, as a pane keeps them.
fn paths() -> Vec<Vec<PathStep>> {
    let top = PathStep {
        index: 0,
        key: None,
        name: None,
        siblings: 1,
    };
    vec![
        vec![
            top.clone(),
            PathStep {
                index: 1,
                key: Some("Count".into()),
                name: None,
                siblings: 5,
            },
        ],
        vec![
            top.clone(),
            PathStep {
                index: 2,
                key: Some("List".into()),
                name: None,
                siblings: 5,
            },
            PathStep {
                index: 0,
                key: None,
                name: None,
                siblings: 3,
            },
        ],
    ]
}

#[test]
fn row_moves_never_cross_a_reload_an_encoding_change_or_view_as() {
    for change in ["reload", "encoding", "language"] {
        let (root, manager) = manager();
        let (path, id) = open_file(&root, &manager, no_mark());
        // A Tree edit records how rows moved: "a" goes down one place.
        let first = row(&manager, &id, &["List", "0"]);
        let read_at = manager.structure_state(&id).expect("state").revision;
        manager
            .structure_edit(
                &id,
                read_at,
                &StructureEdit::Move {
                    row: first,
                    direction: Direction::Down,
                },
            )
            .expect("move");
        let moved_at = manager.structure_state(&id).expect("state").revision;
        assert!(manager
            .structure_moves_between(&id, read_at, moved_at)
            .expect("moves")
            .is_some());
        match change {
            "reload" => {
                fs::write(&path, no_mark()).expect("write");
                manager.reload(&id, true).expect("reload");
            }
            "encoding" => {
                manager
                    .set_encoding(&id, TextEncoding::Windows1252)
                    .expect("encoding");
            }
            _ => {
                manager.set_language(&id, "xml").expect("language");
                manager.set_language(&id, "plist").expect("language");
            }
        }
        let now = manager.structure_state(&id).expect("state").revision;
        assert_eq!(
            manager
                .structure_moves_between(&id, read_at, now)
                .expect("moves"),
            None,
            "{change}"
        );
        assert_eq!(
            manager
                .structure_moves_between(&id, moved_at, now)
                .expect("moves"),
            None,
            "{change}"
        );
        assert!(
            manager.sessions.lock().expect("sessions")[&id]
                .structure_moves
                .is_empty(),
            "{change}"
        );
        // A pane that read the tree before the change finds its rows by the M56 rule only.
        let found = manager
            .structure_resolve(&id, now, Some(read_at), &paths())
            .expect("resolve");
        assert!(found.rows[0].is_some(), "{change}: Count by its key");
        if change != "reload" {
            // Undoing the earlier Tree edit records no move from before the change.
            let undone = manager.undo(&id).expect("undo").revision;
            assert_eq!(
                manager
                    .structure_moves_between(&id, now, undone)
                    .expect("moves"),
                None,
                "{change}"
            );
        }
    }
}

#[test]
fn row_moves_are_bounded_and_dropped_on_close() {
    let (_root, manager) = manager();
    let id = open(&manager, FIXTURE);
    for _ in 0..80 {
        let first = row(&manager, &id, &["List", "0"]);
        let at = manager.structure_state(&id).expect("state").revision;
        manager
            .structure_edit(
                &id,
                at,
                &StructureEdit::Move {
                    row: first,
                    direction: Direction::Down,
                },
            )
            .expect("move");
    }
    assert_eq!(
        manager.sessions.lock().expect("sessions")[&id]
            .structure_moves
            .len(),
        64
    );
    manager.close_document(&id, true).expect("close");
    assert!(matches!(
        manager.structure_moves_between(&id, 0, 1),
        Err(EditorError::UnknownDocument(_))
    ));
}

#[test]
fn a_long_value_is_edited_from_its_full_text() {
    let (root, manager) = manager();
    let long = "abcdefghijklmnopqrstuvwxyz".repeat(10);
    let file = FIXTURE.replace("Nulis &amp; co", &long);
    let (_path, id) = open_file(&root, &manager, &file);
    let name = row(&manager, &id, &["Name"]);
    let state = manager.structure_state(&id).expect("state");
    let shown = manager
        .structure_children(&id, state.revision, Some(0), 0, 10)
        .expect("rows")
        .rows
        .into_iter()
        .find(|row| row.row.id == name)
        .expect("Name");
    assert!(shown.row.value_truncated);
    assert_eq!(
        shown.row.value.as_deref(),
        Some(&long[..200]),
        "the row holds no ellipsis"
    );
    // The cell editor starts from the whole value.
    let full = manager
        .structure_details(&id, state.revision, name)
        .expect("details")
        .value
        .expect("value");
    assert_eq!(full, long);

    // Confirmed without a change: no edit, no undo step, no unsaved mark.
    let before = snapshot(&manager, &id);
    let result = manager
        .structure_edit(&id, state.revision, &set_value(name, &full))
        .expect("unchanged");
    assert!(result.document.is_none());
    assert_eq!(snapshot(&manager, &id), before);

    // Confirmed with a change: the whole new value is written.
    let changed = format!("{long}!");
    manager
        .structure_edit(&id, state.revision, &set_value(name, &changed))
        .expect("edit");
    assert_eq!(text(&manager, &id), file.replace(&long, &changed));
    assert!(!text(&manager, &id).contains('…'));
}

#[test]
fn confirming_a_value_written_in_an_unusual_way_changes_nothing() {
    let file = FIXTURE
        .replace(
            "<string>Nulis &amp; co</string>",
            "<string><![CDATA[a<b]]> &#65;&#x42;</string>",
        )
        .replace("<integer>42</integer>", "<integer>0x1F</integer>")
        .replace("<string>c</string>", "<real> 1.50 </real>")
        .replace("<true/>", "<true></true>");
    crate::plist_tools::validate_plist(&file).expect("the fixture is valid");
    let (root, manager) = manager();
    let (_path, id) = open_file(&root, &manager, &file);
    let state = manager.structure_state(&id).expect("state");
    let before = snapshot(&manager, &id);
    assert!(!before.dirty && !before.can_undo);
    for path in [
        &["Name"][..],
        &["Count"],
        &["List", "2"],
        &["Flag"],
        &["Blob"],
    ] {
        let id_of = row(&manager, &id, path);
        let shown = manager
            .structure_details(&id, state.revision, id_of)
            .expect("details")
            .value
            .unwrap_or_default();
        let result = manager
            .structure_edit(&id, state.revision, &set_value(id_of, &shown))
            .unwrap_or_else(|error| panic!("{path:?} = {shown:?}: {error:?}"));
        assert!(result.document.is_none(), "{path:?} = {shown:?}");
        assert_eq!(snapshot(&manager, &id), before, "{path:?}");
    }
    // The same Data typed as hex, and a Boolean typed another way, are no change either.
    let blob = row(&manager, &id, &["Blob"]);
    let hex = StructureEdit::SetValue {
        row: blob,
        value: "48 65 6C 6C 6F".into(),
        format: DataFormat::Hex,
    };
    assert!(manager
        .structure_edit(&id, state.revision, &hex)
        .expect("hex")
        .document
        .is_none());
    let flag = row(&manager, &id, &["Flag"]);
    assert!(manager
        .structure_edit(&id, state.revision, &set_value(flag, "YES"))
        .expect("yes")
        .document
        .is_none());
    assert_eq!(snapshot(&manager, &id), before);
}
