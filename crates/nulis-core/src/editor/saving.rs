//! Save and Save As. The file is written without holding the documents' lock,
//! so a slow disk holds up only the document being saved.

use super::{
    recovery_manifest_path, summary, validate_revision, DocumentId, DocumentManager,
    DocumentSummary, EditorError, EditorSession,
};
use nulis_document::PieceTable;
use nulis_filesystem::{
    fingerprint, is_rewritten_in_place, save_atomic, FileFingerprint, StableSource,
};
use nulis_large_file::DiskAppendStore;
use std::{
    fs,
    path::{Path, PathBuf},
};

/// A save that has begun. The document's content is held still until this
/// is dropped.
struct PendingSave<'a> {
    manager: &'a DocumentManager,
    document_id: DocumentId,
    destination: PathBuf,
    /// The version of the file this save may replace.
    expected: Option<FileFingerprint>,
    /// The text to write, readable without the documents' lock. None when
    /// writing changes the bytes the open document reads from.
    content: Option<PieceTable>,
    save_as: bool,
}

impl Drop for PendingSave<'_> {
    fn drop(&mut self) {
        let mut sessions = self
            .manager
            .sessions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(session) = sessions.get_mut(&self.document_id) {
            session.document.set_saving(false);
        }
        drop(sessions);
        self.manager.save_finished.notify_all();
    }
}

impl DocumentManager {
    /// Saves an existing document over its source using the opened fingerprint.
    ///
    /// # Errors
    /// Returns an error for a stale revision, untitled document, external change,
    /// or filesystem failure.
    pub fn save(
        &self,
        document_id: &DocumentId,
        expected_revision: u64,
    ) -> Result<DocumentSummary, EditorError> {
        self.begin_save(document_id, expected_revision, None)?
            .finish()
    }

    /// Saves a document to an explicit path and adopts that path for future saves.
    ///
    /// # Errors
    /// Returns an error for a stale revision, invalid destination, concurrent
    /// destination change, or filesystem failure.
    pub fn save_as(
        &self,
        document_id: &DocumentId,
        expected_revision: u64,
        destination: &Path,
    ) -> Result<DocumentSummary, EditorError> {
        if destination.as_os_str().is_empty() || destination.file_name().is_none() {
            return Err(EditorError::InvalidSavePath(
                destination.to_string_lossy().into_owned(),
            ));
        }
        self.begin_save(document_id, expected_revision, Some(destination))?
            .finish()
    }

    /// Waits until no save is writing this document, so that a command given
    /// during one is carried out after it instead of being refused.
    pub fn wait_for_save(&self, document_id: &DocumentId) {
        if let Ok(sessions) = self.sessions.lock() {
            drop(self.save_finished.wait_while(sessions, |sessions| {
                sessions
                    .get(document_id)
                    .is_some_and(|session| session.document.is_saving())
            }));
        }
    }

    fn begin_save(
        &self,
        document_id: &DocumentId,
        expected_revision: u64,
        save_as: Option<&Path>,
    ) -> Result<PendingSave<'_>, EditorError> {
        let mut sessions = self
            .sessions
            .lock()
            .map_err(|_| EditorError::StateUnavailable)?;
        let session = sessions
            .get_mut(document_id)
            .ok_or_else(|| EditorError::UnknownDocument(document_id.clone()))?;
        if session.document.is_saving() {
            return Err(EditorError::Saving);
        }
        validate_revision(session, expected_revision)?;
        let destination = match save_as {
            Some(path) => path.to_path_buf(),
            None => session
                .source_path
                .clone()
                .ok_or(EditorError::SavePathRequired)?,
        };
        if save_as.is_some()
            && (session.additions_path.as_ref() == Some(&destination)
                || session.original_path.as_ref() == Some(&destination))
        {
            return Err(EditorError::InvalidSavePath(
                destination.display().to_string(),
            ));
        }
        let expected = if session.source_path.as_ref() == Some(&destination) {
            session.source_fingerprint.clone()
        } else {
            fingerprint(&destination).map_err(|error| EditorError::io(&error))?
        };
        // Never write another program's bytes as if they were this document's.
        if !session.source.is_intact() {
            return Err(EditorError::SourceOverwritten);
        }
        let content = if !session.source.is_private() && is_rewritten_in_place(&destination) {
            None
        } else {
            Some(readable_copy(session)?)
        };
        session.document.set_saving(true);
        Ok(PendingSave {
            manager: self,
            document_id: document_id.clone(),
            destination,
            expected,
            content,
            save_as: save_as.is_some(),
        })
    }
}

impl PendingSave<'_> {
    /// Writes the file, then makes the document read from it.
    fn finish(self) -> Result<DocumentSummary, EditorError> {
        let write = |table: &PieceTable| {
            save_atomic(&self.destination, self.expected.as_ref(), |file| {
                table.write_to(file)
            })
            .map_err(|error| EditorError::Save(error.to_string()))
        };
        let written = self.content.as_ref().map(write).transpose()?;
        let mut sessions = self
            .manager
            .sessions
            .lock()
            .map_err(|_| EditorError::StateUnavailable)?;
        let session = sessions
            .get_mut(&self.document_id)
            .ok_or_else(|| EditorError::UnknownDocument(self.document_id.clone()))?;
        let saved = match written {
            Some(saved) => saved,
            None => write(session.document.table())?,
        };
        session.source_fingerprint = Some(saved);
        if self.save_as {
            session.name = self.destination.file_name().map_or_else(
                || self.destination.display().to_string(),
                |name| name.to_string_lossy().into_owned(),
            );
            session.source_path = Some(self.destination.clone());
            session.language_id = self.manager.languages().detect_path(&self.destination);
            session.language_override = false;
            self.manager.refresh_language_state(session);
        }
        let root = &self.manager.session_root;
        if let Err(error) = rebase_saved_session(session, root, &self.destination) {
            // The file is written all the same. The document can go on reading
            // the bytes it was opened with, as after Keep Mine.
            if session.original_path.is_some() || !session.source.is_intact() {
                return Err(error);
            }
            session.file_diverged = true;
            session.document.mark_clean();
            session.changes.mark_saved();
            if let Some(id) = session.recovery_id.take() {
                let _ = fs::remove_file(recovery_manifest_path(root, &id));
            }
        }
        Ok(summary(&self.document_id, session))
    }
}

/// The document's text as it is now, read through handles of its own.
fn readable_copy(session: &EditorSession) -> Result<PieceTable, EditorError> {
    let additions = session
        .additions_path
        .as_ref()
        .ok_or_else(|| EditorError::Recovery("no persistent edit store".into()))?;
    let reader = session
        .source
        .reader()
        .map_err(|error| EditorError::io(&error))?;
    let additions = DiskAppendStore::open(additions).map_err(|error| EditorError::io(&error))?;
    Ok(PieceTable::from_snapshot(
        std::sync::Arc::new(reader),
        Box::new(additions),
        &session.document.table().snapshot(),
    )?)
}

fn rebase_saved_session(
    session: &mut EditorSession,
    session_root: &Path,
    destination: &Path,
) -> Result<(), EditorError> {
    let source =
        StableSource::open(destination, session_root).map_err(|error| EditorError::io(&error))?;
    let reader = source.reader().map_err(|error| EditorError::io(&error))?;
    if fingerprint(destination).map_err(|error| EditorError::io(&error))?
        != session.source_fingerprint
    {
        return Err(EditorError::SourceChangedWhileOpening);
    }
    let temporary = tempfile::Builder::new()
        .prefix("document-")
        .suffix(".add")
        .tempfile_in(session_root)
        .map_err(|error| EditorError::io(&error))?;
    let (file, additions_path) = temporary
        .keep()
        .map_err(|error| EditorError::io(&error.error))?;
    drop(file);
    let additions =
        DiskAppendStore::open(&additions_path).map_err(|error| EditorError::io(&error))?;
    session
        .document
        .rebase_saved_source(std::sync::Arc::new(reader), Box::new(additions));
    session.source = source;
    session.file_diverged = false;
    let old_additions = session.additions_path.replace(additions_path);
    let old_original = session.original_path.take();
    session.document.mark_clean();
    session.changes.mark_saved();
    if let Some(id) = session.recovery_id.take() {
        let _ = fs::remove_file(recovery_manifest_path(session_root, &id));
    }
    if let Some(path) = old_additions {
        if path != destination {
            let _ = fs::remove_file(path);
        }
    }
    if let Some(path) = session.kept_path.take() {
        let _ = fs::remove_file(path);
    }
    if let Some(path) = old_original {
        if path != destination {
            let _ = fs::remove_file(path);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::DocumentManager;
    use std::{fs, sync::mpsc, thread, time::Duration};

    #[test]
    fn a_save_holds_up_only_its_own_document() {
        let root = tempfile::tempdir().expect("root");
        let manager = DocumentManager::new(root.path().join("sessions"));
        let (path, other_path) = (root.path().join("a.txt"), root.path().join("b.txt"));
        fs::write(&path, "one").expect("file");
        fs::write(&other_path, "two").expect("file");
        let opened = manager.open_file(&path).expect("open");
        let other = manager.open_file(&other_path).expect("open");
        let id = &opened.document_id;
        let edited = manager
            .insert_text(id, opened.revision, "my ", false)
            .expect("edit");

        let pending = manager
            .begin_save(id, edited.revision, None)
            .expect("begin");
        // Everything else goes on: other documents, and showing this one.
        let changed = manager
            .insert_text(&other.document_id, other.revision, "x", false)
            .expect("edit another document");
        manager
            .save(&other.document_id, changed.revision)
            .expect("save another document");
        assert_eq!(fs::read_to_string(&other_path).expect("read"), "xtwo");
        assert!(manager.summary(id).expect("summary").dirty);
        // This one's text is held still, and a command for it waits.
        assert!(manager.undo(id).is_err());
        assert!(manager.save(id, edited.revision).is_err());
        assert!(manager.reload(id, true).is_err());
        thread::scope(|scope| {
            let (sender, receiver) = mpsc::channel();
            scope.spawn(|| {
                let sender = sender;
                manager.wait_for_save(id);
                sender.send(manager.undo(id)).expect("send");
            });
            assert!(receiver.recv_timeout(Duration::from_millis(100)).is_err());
            // While the file is written, it is not another program's change.
            fs::write(&other_path, "changed outside").expect("write");
            let saved = pending.finish().expect("save");
            assert!(!saved.dirty);
            let undone = receiver
                .recv_timeout(Duration::from_secs(10))
                .expect("waited")
                .expect("undo after the save");
            assert!(undone.dirty);
        });
        assert_eq!(fs::read_to_string(&path).expect("read"), "my one");
        let outside = manager.external_changes().expect("changes");
        assert_eq!(outside.len(), 1);
        assert_eq!(outside[0].document_id, other.document_id);
    }

    #[test]
    fn a_failed_save_lets_the_document_be_edited_and_saved_again() {
        let root = tempfile::tempdir().expect("root");
        let manager = DocumentManager::new(root.path().join("sessions"));
        let path = root.path().join("a.txt");
        fs::write(&path, "one").expect("file");
        let opened = manager.open_file(&path).expect("open");
        let id = &opened.document_id;
        fs::write(&path, "changed outside").expect("write");
        assert!(manager.save(id, opened.revision).is_err());
        let edited = manager
            .insert_text(id, opened.revision, "my ", false)
            .expect("edit");
        let copy = root.path().join("copy.txt");
        let saved = manager.save_as(id, edited.revision, &copy).expect("save");
        assert!(!saved.dirty);
        assert_eq!(fs::read_to_string(&copy).expect("read"), "my one");
    }

    #[cfg(unix)]
    #[test]
    fn a_written_file_is_saved_even_if_nulis_cannot_renew_its_own_files() {
        use std::os::unix::fs::PermissionsExt as _;
        let root = tempfile::tempdir().expect("root");
        let sessions = root.path().join("sessions");
        let manager = DocumentManager::new(sessions.clone());
        let path = root.path().join("a.txt");
        fs::write(&path, "one").expect("file");
        let opened = manager.open_file(&path).expect("open");
        let id = &opened.document_id;
        let edited = manager
            .insert_text(id, opened.revision, "my ", false)
            .expect("edit");
        let mode = |mode| fs::set_permissions(&sessions, fs::Permissions::from_mode(mode));
        mode(0o500).expect("lock");
        if fs::write(sessions.join("probe"), "").is_ok() {
            return; // Running as an administrator: nothing can be locked.
        }
        let saved = manager.save(id, edited.revision);
        mode(0o700).expect("unlock");
        let saved = saved.expect("save");
        assert!(!saved.dirty);
        assert_eq!(manager.external_changes().expect("changes"), vec![]);
        // Editing, recovery and the next save go on as usual.
        let again = manager
            .insert_text(id, saved.revision, "all ", false)
            .expect("edit");
        manager.checkpoint_recovery(id).expect("checkpoint");
        assert!(!manager.save(id, again.revision).expect("save").dirty);
        assert_eq!(fs::read_to_string(&path).expect("read").len(), 10);
    }
}
