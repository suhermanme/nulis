use super::super::{DocumentId, DocumentManager, EditorError, MAX_EDIT_BYTES};
use super::{apply_splices, CaretAfter, Splice};

const TEXT: &str = "alpha\r\nbeta\r\ngamma\r\ndelta\r\n";

fn open(manager: &DocumentManager, text: &str) -> DocumentId {
    manager
        .create_untitled("notes.txt".into(), text.into())
        .expect("document")
        .document_id
}

/// Everything a refused edit must leave alone.
#[derive(Debug, PartialEq, Eq)]
struct Snapshot {
    bytes: Vec<u8>,
    revision: u64,
    dirty: bool,
    can_undo: bool,
    can_redo: bool,
    history: usize,
    bookmarks: Vec<u64>,
}

fn snapshot(manager: &DocumentManager, id: &DocumentId) -> Snapshot {
    let sessions = manager.sessions.lock().expect("sessions");
    let session = &sessions[id];
    let table = session.document.table();
    Snapshot {
        bytes: table.read_vec(0, table.len()).expect("bytes"),
        revision: table.revision(),
        dirty: !session.document.is_clean(),
        can_undo: session.document.can_undo(),
        can_redo: session.document.can_redo(),
        history: session.bookmark_undo.len(),
        bookmarks: session.bookmarks.iter().copied().collect(),
    }
}

fn apply(
    manager: &DocumentManager,
    id: &DocumentId,
    batch: Vec<Splice>,
    caret: CaretAfter,
) -> Result<u64, EditorError> {
    let mut sessions = manager.sessions.lock().expect("sessions");
    let session = sessions.get_mut(id).expect("session");
    apply_splices(session, batch, caret)?;
    Ok(session.selections[0].active_byte)
}

fn splice(start: u64, end: u64, bytes: &str) -> Splice {
    Splice::new(start, end, bytes.as_bytes().to_vec())
}

#[test]
fn a_batch_changes_only_its_ranges_and_is_one_undo_step() {
    let root = tempfile::tempdir().expect("root");
    let manager = DocumentManager::new(root.path().join("sessions"));
    let id = open(&manager, TEXT);
    let before = snapshot(&manager, &id);
    // Given out of order: replace "beta", delete "gamma\r\n", insert before "delta".
    let caret = apply(
        &manager,
        &id,
        vec![
            splice(20, 20, "new\r\n"),
            splice(7, 11, "BETA!"),
            splice(13, 20, ""),
        ],
        CaretAfter::EndOf(2),
    )
    .expect("applied");
    let after = snapshot(&manager, &id);
    assert_eq!(after.bytes, b"alpha\r\nBETA!\r\nnew\r\ndelta\r\n");
    // The caret follows the inserted line, in the edited document.
    assert_eq!(caret, 19);
    assert!(after.dirty);
    assert_eq!(after.history, before.history + 1);

    manager.undo(&id).expect("undo");
    assert_eq!(snapshot(&manager, &id).bytes, before.bytes);
    assert_eq!(snapshot(&manager, &id).dirty, before.dirty);
    manager.redo(&id).expect("redo");
    assert_eq!(snapshot(&manager, &id).bytes, after.bytes);
}

#[test]
fn the_caller_chooses_the_caret() {
    let root = tempfile::tempdir().expect("root");
    let manager = DocumentManager::new(root.path().join("sessions"));
    let id = open(&manager, TEXT);
    let batch = || vec![splice(0, 5, "A"), splice(7, 11, "Bee")];
    assert_eq!(
        apply(&manager, &id, batch(), CaretAfter::EndOf(1)).expect("end"),
        6
    );
    manager.undo(&id).expect("undo");
    assert_eq!(
        apply(&manager, &id, batch(), CaretAfter::At(2)).expect("at"),
        2
    );
}

#[test]
fn bookmarks_move_with_the_text_and_come_back_on_undo() {
    let root = tempfile::tempdir().expect("root");
    let manager = DocumentManager::new(root.path().join("sessions"));
    let id = open(&manager, TEXT);
    {
        let mut sessions = manager.sessions.lock().expect("sessions");
        let session = sessions.get_mut(&id).expect("session");
        session.bookmarks.extend([7, 20]);
    }
    apply(
        &manager,
        &id,
        vec![splice(0, 0, "zero\r\n"), splice(13, 20, "")],
        CaretAfter::EndOf(0),
    )
    .expect("applied");
    // "beta" moves down six bytes; "delta" moves up one (six in, seven out).
    assert_eq!(snapshot(&manager, &id).bookmarks, vec![13, 19]);
    manager.undo(&id).expect("undo");
    assert_eq!(snapshot(&manager, &id).bookmarks, vec![7, 20]);
}

#[test]
fn a_refused_batch_changes_nothing() {
    let root = tempfile::tempdir().expect("root");
    let manager = DocumentManager::new(root.path().join("sessions"));
    let id = open(&manager, TEXT);
    // One edit first, so there is history and an unsaved mark to keep.
    apply(&manager, &id, vec![splice(0, 0, "#")], CaretAfter::EndOf(0)).expect("first");
    let before = snapshot(&manager, &id);
    let too_large = "x".repeat(MAX_EDIT_BYTES / 2 + 1);
    let refusals: Vec<(&str, Vec<Splice>, CaretAfter)> = vec![
        (
            "overlap",
            vec![splice(2, 6, "a"), splice(5, 8, "b")],
            CaretAfter::EndOf(0),
        ),
        (
            "two insertions at one place",
            vec![splice(3, 3, "a"), splice(3, 3, "b")],
            CaretAfter::EndOf(0),
        ),
        ("backwards", vec![splice(6, 2, "a")], CaretAfter::EndOf(0)),
        (
            "outside the document",
            vec![splice(2, 4, "a"), splice(25, 99, "b")],
            CaretAfter::EndOf(0),
        ),
        (
            "over 1 MiB inserted in all",
            vec![splice(0, 0, &too_large), splice(5, 5, &too_large)],
            CaretAfter::EndOf(0),
        ),
        (
            "a caret naming no splice",
            vec![splice(0, 1, "a")],
            CaretAfter::EndOf(3),
        ),
    ];
    for (name, batch, caret) in refusals {
        assert!(apply(&manager, &id, batch, caret).is_err(), "{name}");
        assert_eq!(snapshot(&manager, &id), before, "{name}");
    }

    manager.toggle_read_only(&id).expect("read-only");
    let before = snapshot(&manager, &id);
    assert!(matches!(
        apply(&manager, &id, vec![splice(0, 1, "a")], CaretAfter::EndOf(0)),
        Err(EditorError::ReadOnly)
    ));
    assert_eq!(snapshot(&manager, &id), before);
}

#[test]
fn an_empty_batch_is_no_edit() {
    let root = tempfile::tempdir().expect("root");
    let manager = DocumentManager::new(root.path().join("sessions"));
    let id = open(&manager, TEXT);
    let before = snapshot(&manager, &id);
    apply(&manager, &id, Vec::new(), CaretAfter::At(0)).expect("nothing");
    assert_eq!(snapshot(&manager, &id), before);
}
