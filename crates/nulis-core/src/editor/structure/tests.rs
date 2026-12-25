use super::super::{DocumentManager, EditorError, TextEncoding};
use crate::structure::{PathStep, RowKind};
use std::fs;

const PLIST: &str = "<?xml version=\"1.0\"?>\n<plist version=\"1.0\">\n<dict>\n\t<key>Name</key>\n\t<string>Nulis</string>\n\t<key>List</key>\n\t<array><integer>1</integer><integer>2</integer></array>\n</dict>\n</plist>\n";

fn open(manager: &DocumentManager, name: &str, text: &str) -> super::super::DocumentId {
    let document = manager
        .create_untitled(name.into(), text.into())
        .expect("document");
    let extension = name.rsplit('.').next().unwrap_or_default();
    manager
        .set_language(&document.document_id, extension)
        .expect("language");
    document.document_id
}

#[test]
fn reading_the_tree_never_changes_the_document() {
    let root = tempfile::tempdir().expect("root");
    let manager = DocumentManager::new(root.path().join("sessions"));
    let id = open(&manager, "Info.plist", PLIST);
    let before = manager.summary(&id).expect("summary");
    assert_eq!(
        before
            .capabilities
            .structure
            .as_ref()
            .map(|s| (s.kind.as_str(), s.default_mode.as_str())),
        Some(("plist", "tree"))
    );

    let state = manager.structure_state(&id).expect("state");
    assert!(state.available);
    assert_eq!((state.root_count, state.row_count), (1, 5));
    let top = manager
        .structure_children(&id, state.revision, None, 0, 10)
        .expect("top");
    let dict = top.rows[0].row.id;
    let entries = manager
        .structure_children(&id, state.revision, Some(dict), 0, 10)
        .expect("entries");
    assert_eq!(entries.total, 2);
    assert_eq!(entries.rows[0].row.key.as_deref(), Some("Name"));
    let name_start = PLIST.find("<key>Name").expect("name") as u64;
    assert_eq!(entries.rows[0].start_byte, name_start);
    manager
        .structure_filter(&id, state.revision, "nul")
        .expect("filter");
    let located = manager
        .structure_locate(&id, state.revision, name_start + 6)
        .expect("locate");
    assert_eq!(
        located
            .ancestry
            .iter()
            .map(|row| row.row.kind)
            .collect::<Vec<_>>(),
        vec![RowKind::Dictionary, RowKind::String]
    );

    let after = manager.summary(&id).expect("summary");
    assert_eq!(after.revision, before.revision);
    assert_eq!(after.dirty, before.dirty);
}

#[test]
fn a_request_for_an_older_revision_is_refused() {
    let root = tempfile::tempdir().expect("root");
    let manager = DocumentManager::new(root.path().join("sessions"));
    let id = open(&manager, "Info.plist", PLIST);
    let state = manager.structure_state(&id).expect("state");
    manager
        .set_selections(
            &id,
            vec![super::super::Selection::caret(PLIST.len() as u64)],
        )
        .expect("caret");
    let edited = manager
        .insert_text(&id, state.revision, "\n", false)
        .expect("edit");
    let refused = manager.structure_children(&id, state.revision, None, 0, 10);
    assert!(
        matches!(refused, Err(EditorError::StaleRevision { .. })),
        "{refused:?} after {} -> {}",
        state.revision,
        edited.revision
    );
    // The new revision gets a new tree.
    let fresh = manager.structure_state(&id).expect("fresh");
    assert!(fresh.revision > state.revision);
    assert!(manager
        .structure_children(&id, fresh.revision, None, 0, 10)
        .is_ok());
}

#[test]
fn a_document_that_does_not_parse_says_why_and_where() {
    let root = tempfile::tempdir().expect("root");
    let manager = DocumentManager::new(root.path().join("sessions"));
    let text = "<plist><dict><key>a</key><integer>nope</integer></dict></plist>";
    let id = open(&manager, "Bad.plist", text);
    let state = manager.structure_state(&id).expect("state");
    assert!(!state.available);
    assert!(state.reason.expect("reason").contains("integer"));
    assert_eq!(
        state.problem_byte,
        Some(text.find("nope").expect("nope").to_string())
    );
    assert!(matches!(
        manager.structure_children(&id, state.revision, None, 0, 10),
        Err(EditorError::Tool(message)) if message.starts_with("Tree is unavailable")
    ));
}

#[test]
fn a_document_over_the_size_limit_stays_in_raw() {
    let root = tempfile::tempdir().expect("root");
    let path = root.path().join("big.xml");
    let mut text = String::from("<a>");
    while text.len() <= 8 * 1024 * 1024 {
        text.push_str("<b>0123456789</b>\n");
    }
    text.push_str("</a>");
    fs::write(&path, &text).expect("write");
    let manager = DocumentManager::new(root.path().join("sessions"));
    let id = manager.open_file(&path).expect("open").document_id;
    let state = manager.structure_state(&id).expect("state");
    assert!(!state.available);
    assert_eq!(
        state.reason.as_deref(),
        Some("Tree shows documents of up to 8 MiB")
    );
    assert_eq!(state.problem_byte, None);
}

#[test]
fn windows_1252_rows_name_document_bytes() {
    let root = tempfile::tempdir().expect("root");
    let path = root.path().join("legacy.xml");
    // "é" is one byte here and two in UTF-8.
    let bytes = b"<a t='\xE9\xE9'>caf\xE9<b>x</b></a>".to_vec();
    fs::write(&path, &bytes).expect("write");
    let manager = DocumentManager::new(root.path().join("sessions"));
    let id = manager.open_file(&path).expect("open").document_id;
    manager
        .set_encoding(&id, TextEncoding::Windows1252)
        .expect("encoding");
    let state = manager.structure_state(&id).expect("state");
    assert!(state.available, "{:?}", state.reason);
    let top = manager
        .structure_children(&id, state.revision, None, 0, 10)
        .expect("top");
    let a = &top.rows[0];
    assert_eq!((a.start_byte, a.end_byte), (0, bytes.len() as u64));
    let children = manager
        .structure_children(&id, state.revision, Some(a.row.id), 0, 10)
        .expect("children");
    let attribute = &children.rows[0];
    assert_eq!(attribute.row.value.as_deref(), Some("éé"));
    assert_eq!((attribute.start_byte, attribute.end_byte), (3, 9));
    let b = children
        .rows
        .iter()
        .find(|row| row.row.key.as_deref() == Some("b"))
        .expect("b");
    let b_at = bytes
        .windows(3)
        .position(|window| window == b"<b>")
        .expect("b") as u64;
    assert_eq!(b.start_byte, b_at);
    let located = manager
        .structure_locate(&id, state.revision, b_at + 3)
        .expect("locate");
    assert_eq!(
        located
            .ancestry
            .last()
            .and_then(|row| row.row.key.as_deref()),
        Some("b")
    );
}

#[test]
fn rows_are_found_again_by_path_after_an_edit_above_them() {
    let root = tempfile::tempdir().expect("root");
    let manager = DocumentManager::new(root.path().join("sessions"));
    let id = open(&manager, "Info.plist", PLIST);
    let state = manager.structure_state(&id).expect("state");
    let path = vec![
        PathStep {
            index: 0,
            key: None,
            name: None,
            siblings: 1,
        },
        PathStep {
            index: 1,
            key: Some("List".into()),
            name: None,
            siblings: 2,
        },
    ];
    // A new entry above List moves it to position 2.
    let at = PLIST.find("\t<key>Name").expect("name") as u64;
    manager
        .set_selections(&id, vec![super::super::Selection::caret(at)])
        .expect("caret");
    let edited = manager
        .insert_text(&id, state.revision, "<key>New</key><true/>", false)
        .expect("edit");
    let found = manager
        .structure_resolve(&id, edited.revision, None, &[path])
        .expect("resolve");
    let row = found.rows[0].as_ref().expect("List again");
    assert_eq!(row.row.key.as_deref(), Some("List"));
    assert_eq!(row.row.index, 2);
}

#[test]
fn closing_a_document_drops_its_tree() {
    let root = tempfile::tempdir().expect("root");
    let manager = DocumentManager::new(root.path().join("sessions"));
    let id = open(&manager, "Info.plist", PLIST);
    manager.structure_state(&id).expect("state");
    assert!(manager.structure_table_bytes(&id).is_some());
    manager.close_document(&id, true).expect("close");
    assert!(manager.structure_table_bytes(&id).is_none());
}

#[test]
fn a_document_without_a_tree_view_is_refused() {
    let root = tempfile::tempdir().expect("root");
    let manager = DocumentManager::new(root.path().join("sessions"));
    let id = open(&manager, "notes.plaintext", "hello");
    assert!(matches!(
        manager.structure_state(&id),
        Err(EditorError::Tool(_))
    ));
}

fn first_values(manager: &DocumentManager, id: &super::super::DocumentId) -> Vec<Option<String>> {
    let state = manager.structure_state(id).expect("state");
    assert!(state.available, "{state:?}");
    let top = manager
        .structure_children(id, state.revision, None, 0, 10)
        .expect("top");
    manager
        .structure_children(id, state.revision, Some(top.rows[0].row.id), 0, 10)
        .expect("rows")
        .rows
        .into_iter()
        .map(|row| row.row.value)
        .collect()
}

#[test]
fn a_reload_shows_the_new_file() {
    let root = tempfile::tempdir().expect("root");
    let manager = DocumentManager::new(root.path().join("sessions"));
    let path = root.path().join("a.plist");
    fs::write(&path, PLIST).expect("write");
    let id = manager.open_file(&path).expect("open").document_id;
    assert_eq!(first_values(&manager, &id)[0].as_deref(), Some("Nulis"));
    fs::write(&path, PLIST.replace("Nulis", "Changed outside")).expect("write");
    manager.reload(&id, false).expect("reload");
    assert_eq!(
        first_values(&manager, &id)[0].as_deref(),
        Some("Changed outside")
    );
}

#[test]
fn an_encoding_change_rebuilds_the_tree() {
    let root = tempfile::tempdir().expect("root");
    let manager = DocumentManager::new(root.path().join("sessions"));
    let id = open(&manager, "a.plist", &PLIST.replace("Nulis", "Café"));
    assert_eq!(first_values(&manager, &id)[0].as_deref(), Some("Café"));
    manager
        .set_encoding(&id, TextEncoding::Windows1252)
        .expect("encoding");
    assert_eq!(first_values(&manager, &id)[0].as_deref(), Some("CafÃ©"));
}

#[test]
fn a_language_change_rebuilds_the_tree() {
    let root = tempfile::tempdir().expect("root");
    let manager = DocumentManager::new(root.path().join("sessions"));
    let id = open(&manager, "a.plist", PLIST);
    let before = manager.structure_state(&id).expect("state");
    manager.set_language(&id, "xml").expect("language");
    let after = manager.structure_state(&id).expect("state");
    assert_eq!(after.kind, "xml");
    assert_ne!(after.row_count, before.row_count);
}

#[test]
fn a_reload_never_reuses_a_revision_and_a_request_from_before_it_is_stale() {
    let root = tempfile::tempdir().expect("root");
    let manager = DocumentManager::new(root.path().join("sessions"));
    let path = root.path().join("a.plist");
    fs::write(&path, PLIST).expect("write");
    let opened = manager.open_file(&path).expect("open");
    let id = opened.document_id;
    let before = manager.structure_state(&id).expect("state");
    assert_eq!(before.revision, 0);
    fs::write(&path, PLIST.replace("Nulis", "Changed outside")).expect("write");
    let reloaded = manager.reload(&id, false).expect("reload");
    assert!(
        reloaded.revision > before.revision,
        "a reload starts a new revision"
    );
    assert!(!reloaded.dirty, "a reloaded document is clean");
    assert!(
        manager.undo(&id).expect("undo").revision == reloaded.revision,
        "a reload leaves nothing to undo"
    );
    assert!(matches!(
        manager.structure_children(&id, before.revision, None, 0, 10),
        Err(EditorError::StaleRevision { .. })
    ));
    assert!(matches!(
        manager.insert_text(&id, before.revision, "x", false),
        Err(EditorError::StaleRevision { .. })
    ));
}

#[test]
fn a_request_from_before_an_encoding_or_kind_change_is_stale() {
    let root = tempfile::tempdir().expect("root");
    let manager = DocumentManager::new(root.path().join("sessions"));
    let id = open(&manager, "a.plist", &PLIST.replace("Nulis", "Café"));
    let before = manager.structure_state(&id).expect("state");
    let dirty = manager.summary(&id).expect("summary").dirty;
    let encoded = manager
        .set_encoding(&id, TextEncoding::Windows1252)
        .expect("encoding");
    assert_ne!(encoded.revision, before.revision);
    assert_eq!(
        encoded.dirty, dirty,
        "reading the bytes another way is no edit"
    );
    assert!(matches!(
        manager.structure_children(&id, before.revision, None, 0, 10),
        Err(EditorError::StaleRevision { .. })
    ));
    // Choosing the encoding it already has is no change.
    let again = manager
        .set_encoding(&id, TextEncoding::Windows1252)
        .expect("encoding");
    assert_eq!(again.revision, encoded.revision);

    let as_plist = manager.structure_state(&id).expect("state");
    manager.set_language(&id, "xml").expect("language");
    let as_xml = manager.structure_state(&id).expect("state");
    assert_ne!(as_xml.revision, as_plist.revision);
    assert!(matches!(
        manager.structure_children(&id, as_plist.revision, None, 0, 10),
        Err(EditorError::StaleRevision { .. })
    ));
    // A language with the same tree kind (none here) keeps the revision.
    manager.set_language(&id, "plaintext").expect("language");
    let plain = manager.summary(&id).expect("summary").revision;
    manager.set_language(&id, "markdown").expect("language");
    assert_eq!(manager.summary(&id).expect("summary").revision, plain);
}

#[test]
fn a_tree_built_while_its_document_closes_is_not_kept() {
    let mut text = String::from("<plist version=\"1.0\"><array>");
    for item in 0..60_000 {
        let _ = std::fmt::Write::write_fmt(&mut text, format_args!("<integer>{item}</integer>"));
    }
    text.push_str("</array></plist>");
    for _ in 0..20 {
        let root = tempfile::tempdir().expect("root");
        let manager = std::sync::Arc::new(DocumentManager::new(root.path().join("sessions")));
        let path = root.path().join("a.plist");
        fs::write(&path, &text).expect("write");
        let id = manager.open_file(&path).expect("open").document_id;
        let reader = {
            let manager = std::sync::Arc::clone(&manager);
            let id = id.clone();
            std::thread::spawn(move || {
                let _ = manager.structure_state(&id);
            })
        };
        manager.close_document(&id, true).expect("close");
        reader.join().expect("reader");
        assert_eq!(
            manager.structure_table_bytes(&id),
            None,
            "a closed document keeps no tree"
        );
    }
}
