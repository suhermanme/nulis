//! Changes made to open files by other programs: detection, Reload, and
//! keeping the editor's version. Detection only asks the file system for
//! each file's size, time, and identity; it reads no content.

use super::wide::MAX_CONVERTED_BYTES;
use super::{
    recovery_manifest_path, remove_if_present, summary, DocumentId, DocumentManager,
    DocumentSummary, EditorError, EditorSession, FileEncoding, Selection, SparseNavigationIndex,
    TextEncoding, DEFAULT_HISTORY_BUDGET,
};
use crate::line_changes::ChangeTracker;
use nulis_document::{Document, PieceTable};
use nulis_filesystem::{fingerprint, FileFingerprint, StableSource};
use nulis_large_file::{DiskAppendStore, FileSource, ReadAt as _};
use serde::Serialize;
use std::{
    collections::VecDeque,
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ExternalChangeKind {
    Modified,
    Deleted,
}

/// An open document whose file is no longer the one it was opened or saved as.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalChange {
    pub document_id: DocumentId,
    pub path: String,
    pub kind: ExternalChangeKind,
    /// The document has edits that a Reload would discard.
    pub dirty: bool,
    /// Differs for every new change, so each one can be asked about once.
    pub stamp: String,
}

/// A freshly opened local file, before a document is made of it.
#[derive(Debug)]
pub(super) struct OpenedSource {
    pub reader: FileSource,
    pub source: StableSource,
    pub fingerprint: Option<FileFingerprint>,
    pub additions: DiskAppendStore,
    pub additions_path: PathBuf,
    /// The text as UTF-8, for a file stored in `file_encoding`.
    pub kept_path: Option<PathBuf>,
    pub file_encoding: Option<FileEncoding>,
}

impl OpenedSource {
    /// Opens a file for a document, converting UTF-16 where nothing is lost.
    pub fn open(path: &Path, session_root: &Path) -> Result<Self, EditorError> {
        let mut opened = Self::open_bytes(path, session_root)?;
        let detected =
            FileEncoding::detect(&opened.reader).map_err(|error| EditorError::io(&error))?;
        if let Some(encoding) = detected {
            if opened.reader.len() <= MAX_CONVERTED_BYTES {
                if let Err(error) = opened.convert(encoding) {
                    opened.discard();
                    return Err(error);
                }
            }
        }
        Ok(opened)
    }

    /// Opens a file Nulis has just saved, read the way it was written.
    pub fn open_saved(
        path: &Path,
        session_root: &Path,
        encoding: Option<FileEncoding>,
    ) -> Result<Self, EditorError> {
        let mut opened = Self::open_bytes(path, session_root)?;
        if let Some(encoding) = encoding {
            let converted = opened.convert(encoding);
            if converted.is_err() || opened.file_encoding.is_none() {
                opened.discard();
                return Err(converted
                    .err()
                    .unwrap_or(EditorError::SourceChangedWhileOpening));
            }
        }
        Ok(opened)
    }

    /// Opens `path` as the bytes it holds.
    fn open_bytes(path: &Path, session_root: &Path) -> Result<Self, EditorError> {
        let fingerprint_before = fingerprint(path).map_err(|error| EditorError::io(&error))?;
        fs::create_dir_all(session_root).map_err(|error| EditorError::io(&error))?;
        let source =
            StableSource::open(path, session_root).map_err(|error| EditorError::io(&error))?;
        let reader = source.reader().map_err(|error| EditorError::io(&error))?;
        let source_fingerprint = fingerprint(path).map_err(|error| EditorError::io(&error))?;
        if fingerprint_before != source_fingerprint || source_fingerprint.is_none() {
            return Err(EditorError::SourceChangedWhileOpening);
        }
        let temporary = tempfile::Builder::new()
            .prefix("document-")
            .suffix(".add")
            .tempfile_in(session_root)
            .map_err(|error| EditorError::io(&error))?;
        let (temporary_file, additions_path) = temporary
            .keep()
            .map_err(|error| EditorError::io(&error.error))?;
        drop(temporary_file);
        let additions = match DiskAppendStore::open(&additions_path) {
            Ok(additions) => additions,
            Err(error) => {
                let _ = fs::remove_file(&additions_path);
                return Err(EditorError::io(&error));
            }
        };
        Ok(Self {
            reader,
            source,
            fingerprint: source_fingerprint,
            additions,
            additions_path,
            kept_path: None,
            file_encoding: None,
        })
    }

    /// Reads from a UTF-8 copy from now on, kept beside the edit store where
    /// recovery finds it. Leaves a file that would not survive that as it is.
    fn convert(&mut self, encoding: FileEncoding) -> Result<(), EditorError> {
        let path = self.additions_path.with_extension(KEPT_EXTENSION);
        self.kept_path = Some(path.clone());
        let converted = fs::File::create(&path)
            .and_then(|mut file| {
                let whole = encoding.to_utf8(&self.reader, &mut file)?;
                file.sync_all()?;
                Ok(whole)
            })
            .map_err(|error| EditorError::io(&error))?;
        // A file read directly may have been written to in the meantime.
        if !self.source.is_intact() {
            return Err(EditorError::SourceChangedWhileOpening);
        }
        if !converted {
            self.kept_path = None;
            return remove_if_present(&path);
        }
        let source = StableSource::open_own(&path).map_err(|error| EditorError::io(&error))?;
        self.reader = source.reader().map_err(|error| EditorError::io(&error))?;
        self.source = source;
        self.file_encoding = Some(encoding);
        Ok(())
    }

    /// Removes the files made for a document that is not going to exist.
    pub fn discard(self) {
        let Self {
            reader,
            source,
            additions,
            additions_path,
            kept_path,
            ..
        } = self;
        // Closed first: Windows does not remove a file that is open.
        drop((reader, source, additions));
        for path in kept_path.iter().chain([&additions_path]) {
            let _ = fs::remove_file(path);
        }
    }
}

impl DocumentManager {
    /// Opens `path` as a disk-backed file.
    pub(super) fn open_source(&self, path: &Path) -> Result<OpenedSource, EditorError> {
        OpenedSource::open(path, &self.session_root)
    }

    /// Lists open local documents whose file was changed or removed outside
    /// Nulis since it was opened, saved, reloaded, or last kept.
    ///
    /// # Errors
    /// Returns an error if document state is unavailable.
    pub fn external_changes(&self) -> Result<Vec<ExternalChange>, EditorError> {
        let sessions = self
            .sessions
            .lock()
            .map_err(|_| EditorError::StateUnavailable)?;
        let mut changes = sessions
            .iter()
            // A file being saved is changing because of Nulis itself.
            .filter(|(_, session)| !session.document.is_saving())
            .filter_map(|(id, session)| {
                let path = session.source_path.as_ref()?;
                // None once a removed file was kept: it is news if it comes back.
                let expected = session.source_fingerprint.as_ref();
                // A file that cannot be examined right now is not reported.
                let current = fingerprint(path).ok()?;
                if current.as_ref() == expected {
                    return None;
                }
                let kind = if current.is_none() {
                    ExternalChangeKind::Deleted
                } else {
                    ExternalChangeKind::Modified
                };
                Some(ExternalChange {
                    document_id: id.clone(),
                    path: path.to_string_lossy().into_owned(),
                    kind,
                    dirty: !session.document.is_clean(),
                    stamp: format!("{expected:?} {current:?}"),
                })
            })
            .collect::<Vec<_>>();
        changes.sort_by(|left, right| left.path.cmp(&right.path));
        Ok(changes)
    }

    /// Keeps the editor's version of a document whose file changed outside:
    /// the change is no longer reported, and the next Save replaces the file
    /// (or creates it again if it was removed). The document counts as
    /// unsaved from then on, because the disk no longer holds its text.
    ///
    /// # Errors
    /// Returns an error for an unknown document, one without a local file, or
    /// one whose bytes were overwritten before Nulis had a copy of them.
    pub fn keep_external_version(
        &self,
        document_id: &DocumentId,
    ) -> Result<DocumentSummary, EditorError> {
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
        let path = session
            .source_path
            .clone()
            .ok_or(EditorError::SavePathRequired)?;
        let current = fingerprint(&path).map_err(|error| EditorError::io(&error))?;
        if current != session.source_fingerprint {
            if !session.source.is_intact() {
                return Err(EditorError::SourceOverwritten);
            }
            // Without a copy (a very large file) the text is still right, but
            // checkpoints are refused instead of pointing at the wrong bytes.
            let _ = keep_source_bytes(session);
            session.source_fingerprint = current;
            session.file_diverged = true;
            session.document.mark_unsaved();
        }
        Ok(summary(document_id, session))
    }

    /// Replaces a document's content with its file as it is now, in the same
    /// document (so tabs and views stay). Undo history and line-change
    /// markers start over; carets and bookmarks keep their byte positions
    /// where the new content is long enough.
    ///
    /// # Errors
    /// Returns an error for a document without a local file, one with unsaved
    /// edits unless `discard` is set, or a file that cannot be opened.
    pub fn reload(
        &self,
        document_id: &DocumentId,
        discard: bool,
    ) -> Result<DocumentSummary, EditorError> {
        let path = {
            let sessions = self
                .sessions
                .lock()
                .map_err(|_| EditorError::StateUnavailable)?;
            let session = sessions
                .get(document_id)
                .ok_or_else(|| EditorError::UnknownDocument(document_id.clone()))?;
            if !discard && !session.document.is_clean() {
                return Err(EditorError::Recovery(
                    "unsaved edits require confirmation before reloading".into(),
                ));
            }
            session
                .source_path
                .clone()
                .ok_or(EditorError::SavePathRequired)?
        };
        // Opened outside the lock: the file may be large or slow to reach.
        let opened = self.open_source(&path)?;
        let mut sessions = self
            .sessions
            .lock()
            .map_err(|_| EditorError::StateUnavailable)?;
        let Some(session) = sessions.get_mut(document_id) else {
            opened.discard();
            return Err(EditorError::UnknownDocument(document_id.clone()));
        };
        if session.document.is_saving() {
            opened.discard();
            return Err(EditorError::Saving);
        }
        // Never reuse a revision: the reloaded text is a new revision of this document.
        let revision = session.document.table().revision().wrapping_add(1);
        let read_only = session.document.is_read_only();
        let len = opened.reader.len();
        let old_additions = session.additions_path.replace(opened.additions_path);
        session.document = Document::new(
            PieceTable::new(
                std::sync::Arc::new(opened.reader),
                Box::new(opened.additions),
            ),
            DEFAULT_HISTORY_BUDGET,
        );
        session.document.table_mut().set_revision(revision);
        if read_only {
            session.document.set_read_only(true);
        }
        session.source_fingerprint = opened.fingerprint;
        session.source = opened.source;
        session.file_diverged = false;
        let old_kept = std::mem::replace(&mut session.kept_path, opened.kept_path);
        if let Some(kept) = old_kept {
            let _ = remove_if_present(&kept);
        }
        session.file_encoding = opened.file_encoding;
        if session.file_encoding.is_some() {
            session.encoding = TextEncoding::Utf8;
        }
        let clamp = |offset: u64| offset.min(len);
        session.selections = session
            .selections
            .iter()
            .map(|selection| Selection {
                anchor_byte: clamp(selection.anchor_byte),
                active_byte: clamp(selection.active_byte),
            })
            .collect();
        session.rectangular_selection = None;
        session.preferred_scalar_columns = vec![None; session.selections.len()];
        session.bookmarks.retain(|offset| *offset <= len);
        session.bookmark_undo = VecDeque::new();
        session.bookmark_redo = VecDeque::new();
        super::structure::forget_structure_moves(session);
        session.changes = ChangeTracker::default();
        session.navigation_index = SparseNavigationIndex::default();
        // Discarded edits must not come back as a recovery choice.
        if let Some(id) = session.recovery_id.take() {
            let _ = remove_if_present(&recovery_manifest_path(&self.session_root, &id));
        }
        let result = summary(document_id, session);
        drop(sessions);
        if let Some(old) = old_additions {
            let _ = remove_if_present(&old);
        }
        Ok(result)
    }
}

/// Gives the document its own named copy of the bytes it reads from, next to
/// its edit store, for a file that no longer holds them.
pub(super) fn keep_source_bytes(session: &mut EditorSession) -> Result<PathBuf, EditorError> {
    if let Some(path) = &session.kept_path {
        return Ok(path.clone());
    }
    let path = session
        .additions_path
        .as_ref()
        .ok_or_else(|| EditorError::Recovery("no persistent edit store".into()))?
        .with_extension(KEPT_EXTENSION);
    let copied = session.source.is_intact()
        && session
            .source
            .write_copy(&path)
            .map_err(|error| EditorError::io(&error))?;
    if !copied {
        return Err(EditorError::Recovery(
            "the original file changed and is too large to copy; save to protect your edits".into(),
        ));
    }
    session.kept_path = Some(path.clone());
    Ok(path)
}

/// File name extension of a document's own copy of its original bytes.
pub(super) const KEPT_EXTENSION: &str = "kept";

#[cfg(test)]
mod tests {
    use super::super::{DocumentManager, Selection};
    use super::ExternalChangeKind;
    use std::{fs, thread, time::Duration};

    /// Rewrites a file so its fingerprint changes even on coarse clocks.
    fn rewrite(path: &std::path::Path, text: &str) {
        thread::sleep(Duration::from_millis(20));
        let temporary = path.with_extension("tmp");
        fs::write(&temporary, text).expect("write");
        fs::rename(&temporary, path).expect("replace");
    }

    fn text(manager: &DocumentManager, id: &super::DocumentId) -> String {
        manager.markdown_preview_source(id).expect("text").text
    }

    #[test]
    fn outside_changes_are_reported_until_reloaded() {
        let root = tempfile::tempdir().expect("root");
        let path = root.path().join("notes.txt");
        fs::write(&path, "one\ntwo\nthree").expect("file");
        let manager = DocumentManager::default();
        let id = manager.open_file(&path).expect("open").document_id;
        assert_eq!(manager.external_changes().expect("check").len(), 0);

        rewrite(&path, "new");
        let changes = manager.external_changes().expect("check");
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].kind, ExternalChangeKind::Modified);
        assert!(!changes[0].dirty);

        manager
            .set_selections(&id, vec![Selection::caret(9)])
            .expect("caret");
        let reloaded = manager.reload(&id, false).expect("reload");
        assert_eq!(reloaded.document_id, id, "same document, same tab");
        assert_eq!(text(&manager, &id), "new");
        assert_eq!(manager.external_changes().expect("check").len(), 0);
        assert!(manager.undo(&id).is_ok());
        assert_eq!(text(&manager, &id), "new", "nothing to undo after a reload");
    }

    #[test]
    fn reload_with_unsaved_edits_needs_discard() {
        let root = tempfile::tempdir().expect("root");
        let path = root.path().join("draft.txt");
        fs::write(&path, "disk").expect("file");
        let manager = DocumentManager::default();
        let opened = manager.open_file(&path).expect("open");
        manager
            .insert_text(&opened.document_id, opened.revision, "mine ", false)
            .expect("edit");
        rewrite(&path, "theirs");
        assert!(manager.external_changes().expect("check")[0].dirty);
        assert!(manager.reload(&opened.document_id, false).is_err());
        assert_eq!(text(&manager, &opened.document_id), "mine disk");
        let reloaded = manager.reload(&opened.document_id, true).expect("discard");
        assert!(!reloaded.dirty);
        assert_eq!(text(&manager, &opened.document_id), "theirs");
    }

    #[test]
    fn keeping_the_editor_version_stops_reports_and_lets_save_overwrite() {
        let root = tempfile::tempdir().expect("root");
        let path = root.path().join("kept.txt");
        fs::write(&path, "disk").expect("file");
        let manager = DocumentManager::default();
        let opened = manager.open_file(&path).expect("open");
        let edited = manager
            .insert_text(&opened.document_id, opened.revision, "mine ", false)
            .expect("edit");
        rewrite(&path, "theirs");
        assert!(
            manager.save(&opened.document_id, edited.revision).is_err(),
            "save refuses at first"
        );
        manager
            .keep_external_version(&opened.document_id)
            .expect("keep");
        assert_eq!(manager.external_changes().expect("check").len(), 0);
        manager
            .save(&opened.document_id, edited.revision)
            .expect("save");
        assert_eq!(fs::read_to_string(&path).expect("saved"), "mine disk");
    }

    #[test]
    fn keeping_the_editor_version_survives_a_rewrite_in_place() {
        for theirs in ["XXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXX", "short"] {
            let root = tempfile::tempdir().expect("root");
            let path = root.path().join("notes.txt");
            fs::write(&path, "line one\nline two").expect("file");
            let manager = DocumentManager::new(root.path().join("sessions"));
            let opened = manager.open_file(&path).expect("open");
            let id = opened.document_id.clone();
            let edited = manager
                .insert_text(&id, opened.revision, "mine\n", false)
                .expect("edit");
            thread::sleep(Duration::from_millis(20));
            fs::write(&path, theirs).expect("rewrite in place");
            assert_eq!(text(&manager, &id), "mine\nline one\nline two");
            manager.keep_external_version(&id).expect("keep");
            assert_eq!(text(&manager, &id), "mine\nline one\nline two");
            manager.save(&id, edited.revision).expect("save");
            assert_eq!(
                fs::read_to_string(&path).expect("saved"),
                "mine\nline one\nline two"
            );
        }
    }

    #[test]
    fn a_kept_document_counts_as_unsaved_and_recovers_its_own_text() {
        let root = tempfile::tempdir().expect("root");
        let path = root.path().join("notes.txt");
        let sessions = root.path().join("sessions");
        fs::write(&path, "as opened").expect("file");
        let recovery_id = {
            let manager = DocumentManager::new(sessions.clone());
            let id = manager.open_file(&path).expect("open").document_id;
            thread::sleep(Duration::from_millis(20));
            fs::write(&path, "theirs").expect("rewrite in place");
            assert!(manager.keep_external_version(&id).expect("keep").dirty);
            manager.checkpoint_recovery(&id).expect("checkpoint");
            manager.summary(&id).expect("summary").recovery_id
        }
        .expect("recovery id");
        let manager = DocumentManager::new(sessions.clone());
        assert!(!manager.recovery_candidates().expect("candidates")[0].source_changed);
        let restored = manager.restore_recovery(&recovery_id).expect("restore");
        assert_eq!(text(&manager, &restored.document_id), "as opened");
        assert_eq!(manager.external_changes().expect("check").len(), 0);
        manager
            .save(&restored.document_id, restored.revision)
            .expect("save");
        assert_eq!(fs::read_to_string(&path).expect("saved"), "as opened");
        let left = fs::read_dir(&sessions)
            .expect("sessions")
            .filter_map(Result::ok)
            .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "kept"))
            .count();
        assert_eq!(left, 0, "saving removes the copy");
    }

    #[test]
    fn every_outside_change_has_its_own_stamp() {
        let root = tempfile::tempdir().expect("root");
        let path = root.path().join("notes.txt");
        fs::write(&path, "one").expect("file");
        let manager = DocumentManager::default();
        let id = manager.open_file(&path).expect("open").document_id;
        let mut stamps = std::collections::BTreeSet::new();
        for next in ["second", "third one"] {
            rewrite(&path, next);
            let changes = manager.external_changes().expect("check");
            assert_eq!(changes, manager.external_changes().expect("same change"));
            stamps.insert(changes[0].stamp.clone());
            manager.keep_external_version(&id).expect("keep");
        }
        assert_eq!(stamps.len(), 2);
    }

    #[test]
    fn undoing_to_the_saved_text_leaves_nothing_to_recover() {
        let root = tempfile::tempdir().expect("root");
        let path = root.path().join("notes.txt");
        fs::write(&path, "text").expect("file");
        let sessions = root.path().join("sessions");
        let manager = DocumentManager::new(sessions.clone());
        let opened = manager.open_file(&path).expect("open");
        let id = &opened.document_id;
        let offered_next_time = || {
            DocumentManager::new(sessions.clone())
                .recovery_candidates()
                .expect("list")
        };
        manager
            .insert_text(id, opened.revision, "my ", false)
            .expect("edit");
        manager.checkpoint_recovery(id).expect("checkpoint");
        assert_eq!(offered_next_time().len(), 1);
        let undone = manager.undo(id).expect("undo");
        assert!(!undone.dirty && undone.recovery_id.is_none());
        assert_eq!(offered_next_time(), vec![]);
        // Redo makes the edit unsaved again, and it can be checkpointed again.
        assert!(manager.redo(id).expect("redo").dirty);
        manager.checkpoint_recovery(id).expect("checkpoint");
        assert_eq!(offered_next_time().len(), 1);
        manager.close_document(id, true).expect("close");

        // An untitled document keeps its checkpoint, without the undone text.
        let untitled = manager
            .create_untitled("Untitled".into(), String::new())
            .expect("untitled");
        let id = &untitled.document_id;
        manager
            .insert_text(id, untitled.revision, "draft", false)
            .expect("edit");
        manager.checkpoint_recovery(id).expect("checkpoint");
        manager.undo(id).expect("undo");
        drop(manager);
        let manager = DocumentManager::new(sessions);
        let candidates = manager.recovery_candidates().expect("list");
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].byte_len, 0);
    }

    #[test]
    fn opening_an_open_file_returns_its_document() {
        let root = tempfile::tempdir().expect("root");
        let path = root.path().join("notes.txt");
        fs::write(&path, "text").expect("file");
        let manager = DocumentManager::new(root.path().join("sessions"));
        let first = manager.open_file(&path).expect("open");
        let edited = manager
            .insert_text(&first.document_id, first.revision, "my ", false)
            .expect("edit");
        #[cfg(unix)]
        let link = root.path().join("link.txt");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&path, &link).expect("link");
        // Making a link on Windows needs a special permission.
        #[cfg(not(unix))]
        let link = path.clone();
        let paths = [
            path.clone(),
            root.path().join("./sessions/../notes.txt"),
            link,
        ];
        for same in &paths {
            assert_eq!(manager.open_file(same).expect("open again"), edited);
        }
        // Opened at the same moment, it is still one document.
        manager
            .close_document(&first.document_id, true)
            .expect("close");
        let ids = thread::scope(|scope| {
            let opening: Vec<_> = (0..8)
                .map(|_| scope.spawn(|| manager.open_file(&path).expect("open").document_id))
                .collect();
            opening
                .into_iter()
                .map(|open| open.join().expect("thread"))
                .collect::<std::collections::BTreeSet<_>>()
        });
        assert_eq!(ids.len(), 1);
    }

    #[test]
    fn a_removed_file_is_reported_as_deleted() {
        let root = tempfile::tempdir().expect("root");
        let path = root.path().join("gone.txt");
        fs::write(&path, "x").expect("file");
        let manager = DocumentManager::default();
        manager.open_file(&path).expect("open");
        fs::remove_file(&path).expect("remove");
        let changes = manager.external_changes().expect("check");
        assert_eq!(changes[0].kind, ExternalChangeKind::Deleted);
    }
}
