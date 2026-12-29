//! Crash recovery: checkpoints of unsaved documents in the session folder,
//! the list offered at the next start, and restoring or discarding one.

use super::{
    external_changes::{keep_source_bytes, KEPT_EXTENSION},
    indentation, remove_if_present, summary, ChangeTracker, DocumentId, DocumentManager,
    DocumentSummary, EditorError, EditorSession, FileEncoding, RecoveryCandidate, Selection,
    SparseNavigationIndex, TextEncoding, DEFAULT_HISTORY_BUDGET,
};
use nulis_document::{Document, PieceTable, PieceTableSnapshot};
use nulis_filesystem::{fingerprint, save_atomic, FileFingerprint, StableSource};
use nulis_large_file::DiskAppendStore;
use nulis_syntax::LanguageId;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, VecDeque};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

impl DocumentManager {
    /// Durably checkpoints edits without copying an entire source file.
    ///
    /// # Errors
    /// Returns an error for an unknown document or an invalid recovery source.
    pub fn checkpoint_recovery(&self, document_id: &DocumentId) -> Result<(), EditorError> {
        let mut sessions = self
            .sessions
            .lock()
            .map_err(|_| EditorError::StateUnavailable)?;
        let session = sessions
            .get_mut(document_id)
            .ok_or_else(|| EditorError::UnknownDocument(document_id.clone()))?;
        if session.document.is_clean() {
            // Undo led back to what is saved: an earlier checkpoint is out of
            // date. An untitled document has no file, so it keeps one.
            if session.original_path.is_none() {
                if let Some(id) = session.recovery_id.take() {
                    remove_if_present(&recovery_manifest_path(&self.session_root, &id))?;
                }
                return Ok(());
            }
            if session.recovery_id.is_none() {
                return Ok(());
            }
        }
        let additions = session
            .additions_path
            .clone()
            .ok_or_else(|| EditorError::Recovery("no persistent edit store".into()))?;
        let recovery_id = match &session.recovery_id {
            Some(id) => id.clone(),
            None => additions
                .file_stem()
                .and_then(|stem| stem.to_str())
                .ok_or_else(|| EditorError::Recovery("invalid session filename".into()))?
                .to_owned(),
        };
        if !valid_recovery_id(&recovery_id) {
            return Err(EditorError::Recovery("invalid recovery identifier".into()));
        }
        session
            .document
            .table_mut()
            .sync_additions()
            .map_err(|error| EditorError::io(&error))?;
        let (bytes_path, kept) = recovery_source(session)?;
        let source_fingerprint = fingerprint(&bytes_path)
            .map_err(|error| EditorError::io(&error))?
            .ok_or_else(|| EditorError::Recovery("recovery source is missing".into()))?;
        let record = EditorRecoveryRecord {
            format_version: RECOVERY_FORMAT_VERSION,
            recovery_id: recovery_id.clone(),
            name: session.name.clone(),
            source_path: session.source_path.clone().unwrap_or(bytes_path.clone()),
            document_path: session.source_path.clone(),
            kept_source: kept.then(|| KeptSource {
                path: bytes_path,
                replaces: session.source_fingerprint.clone(),
            }),
            untitled: session.original_path.is_some(),
            source_fingerprint,
            additions_path: additions,
            clean_revision: session
                .document
                .is_clean()
                .then(|| session.document.table().revision()),
            encoding: session.encoding,
            file_encoding: session.file_encoding,
            language_id: session.language_id.as_str().to_owned(),
            table: session.document.table().snapshot(),
            unsaved_changes: session
                .changes
                .status()
                .available
                .then(|| session.changes.unsaved_ranges()),
        };
        let bytes = serde_json::to_vec(&record)
            .map_err(|error| EditorError::Recovery(error.to_string()))?;
        if bytes.len() as u64 > MAX_RECOVERY_MANIFEST_BYTES {
            return Err(EditorError::Recovery(
                "recovery manifest is too large".into(),
            ));
        }
        let path = recovery_manifest_path(&self.session_root, &recovery_id);
        fs::create_dir_all(self.session_root.join("recovery"))
            .map_err(|error| EditorError::io(&error))?;
        let expected = fingerprint(&path).map_err(|error| EditorError::io(&error))?;
        save_atomic(&path, expected.as_ref(), |file| {
            file.write_all(&bytes)?;
            u64::try_from(bytes.len()).map_err(std::io::Error::other)
        })
        .map_err(|error| EditorError::Recovery(error.to_string()))?;
        session.recovery_id = Some(recovery_id);
        Ok(())
    }

    /// Checkpoints every document with unsaved edits, for when the system
    /// ends the application without closing its window. One that cannot be
    /// checkpointed does not stop the others.
    pub fn checkpoint_unsaved(&self) {
        let unsaved = self.sessions.lock().map_or_else(
            |_| Vec::new(),
            |sessions| {
                sessions
                    .iter()
                    .filter(|(_, session)| !session.document.is_clean())
                    .map(|(id, _)| id.clone())
                    .collect()
            },
        );
        for id in unsaved {
            let _ = self.checkpoint_recovery(&id);
        }
    }

    /// Lists valid recovery checkpoints from previous sessions, including
    /// checkpoints whose original source changed.
    ///
    /// # Errors
    /// Returns an error if the recovery directory cannot be read.
    pub fn recovery_candidates(&self) -> Result<Vec<RecoveryCandidate>, EditorError> {
        let directory = self.session_root.join("recovery");
        let entries = match fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(EditorError::io(&error)),
        };
        let open = self.open_recovery_ids()?;
        let mut candidates = Vec::new();
        for entry in entries.take(MAX_RECOVERY_DIRECTORY_ENTRIES) {
            let entry = entry.map_err(|error| EditorError::io(&error))?;
            let Some(id) = entry
                .path()
                .file_stem()
                .and_then(|stem| stem.to_str())
                .map(str::to_owned)
            else {
                continue;
            };
            if open.contains(&id) {
                continue;
            }
            if let Ok(record) = self.load_recovery_record(&id) {
                let source_changed = fingerprint(record.bytes_path()).ok().flatten()
                    != Some(record.source_fingerprint.clone());
                candidates.push(RecoveryCandidate {
                    recovery_id: id,
                    name: record.name,
                    source_path: record
                        .document_path
                        .map(|path| path.to_string_lossy().into_owned()),
                    source_changed,
                    byte_len: record.table.document_len,
                });
                if candidates.len() == MAX_RECOVERY_CANDIDATES {
                    break;
                }
            }
        }
        candidates.sort_by(|left, right| left.name.cmp(&right.name));
        Ok(candidates)
    }

    /// Checkpoints that belong to documents open now. They are not left over
    /// from an earlier session, and a second document must never share the
    /// edit store of an open one.
    fn open_recovery_ids(&self) -> Result<BTreeSet<String>, EditorError> {
        Ok(self
            .sessions
            .lock()
            .map_err(|_| EditorError::StateUnavailable)?
            .values()
            .filter_map(|session| session.recovery_id.clone())
            .collect())
    }

    /// Restores one validated checkpoint into an editable document.
    ///
    /// # Errors
    /// Returns an error for an invalid checkpoint, changed source, or missing append store.
    pub fn restore_recovery(&self, recovery_id: &str) -> Result<DocumentSummary, EditorError> {
        if self.open_recovery_ids()?.contains(recovery_id) {
            return Err(EditorError::Recovery("the document is already open".into()));
        }
        let record = self.load_recovery_record(recovery_id)?;
        let own = record.untitled || record.kept_source.is_some();
        let bytes_path = record.bytes_path();
        let source = if own {
            StableSource::open_own(bytes_path)
        } else {
            StableSource::open(bytes_path, &self.session_root)
        }
        .map_err(|error| EditorError::io(&error))?;
        if fingerprint(bytes_path).map_err(|error| EditorError::io(&error))?
            != Some(record.source_fingerprint.clone())
        {
            return Err(EditorError::Recovery("the original file changed".into()));
        }
        let reader = source.reader().map_err(|error| EditorError::io(&error))?;
        let additions = DiskAppendStore::open(&record.additions_path)
            .map_err(|error| EditorError::io(&error))?;
        let table = PieceTable::from_snapshot(
            std::sync::Arc::new(reader),
            Box::new(additions),
            &record.table,
        )?;
        let language_id = LanguageId::new(record.language_id)?;
        // Checkpoints do not record whether the language was chosen by hand;
        // one that detection would not pick was.
        let language_override = language_id
            != self.languages().detect_path(
                record
                    .document_path
                    .as_deref()
                    .unwrap_or_else(|| Path::new(&record.name)),
            );
        let changes = record
            .unsaved_changes
            .as_deref()
            .map_or_else(ChangeTracker::unavailable, |ranges| {
                ChangeTracker::from_unsaved(ranges, table.len())
            });
        // Undo history is not recovered, so a recovered edit stays unsaved.
        let recovered_clean = record.clean_revision == Some(table.revision());
        let mut document = Document::new(table, DEFAULT_HISTORY_BUDGET);
        if !recovered_clean {
            document.mark_unsaved();
        }
        let number = self.next_id.fetch_add(1, Ordering::Relaxed) + 1;
        let id = DocumentId(format!("document-{number}"));
        let detected_indent = indentation::detect_document_unit(document.table(), record.encoding);
        let language_id_for_indent = language_id.clone();
        let capabilities = self.document_capabilities(&language_id);
        let (kept_path, source_fingerprint) = match record.kept_source {
            Some(kept) => (Some(kept.path), kept.replaces),
            None => (None, Some(record.source_fingerprint)),
        };
        let session = EditorSession {
            name: record.name,
            source_path: record.document_path,
            source_fingerprint,
            source,
            file_diverged: kept_path.is_some(),
            kept_path,
            original_path: record.untitled.then_some(record.source_path),
            additions_path: Some(record.additions_path),
            recovery_id: Some(recovery_id.to_owned()),
            document,
            encoding: record.encoding,
            file_encoding: record.file_encoding,
            language_id,
            language_override,
            capabilities,
            detected_indent,
            indentation: self.document_indentation(&language_id_for_indent, detected_indent),
            snippet: None,
            selections: vec![Selection::caret(0)],
            rectangular_selection: None,
            preferred_scalar_columns: vec![None],
            bookmarks: BTreeSet::new(),
            bookmark_undo: VecDeque::new(),
            bookmark_redo: VecDeque::new(),
            changes,
            navigation_index: SparseNavigationIndex::default(),
            structure_moves: std::collections::VecDeque::new(),
        };
        let result = summary(&id, &session);
        self.sessions
            .lock()
            .map_err(|_| EditorError::StateUnavailable)?
            .insert(id, session);
        Ok(result)
    }

    /// Removes a recovery checkpoint after explicit user dismissal.
    ///
    /// # Errors
    /// Returns an error for an invalid identifier or filesystem failure.
    pub fn discard_recovery(&self, recovery_id: &str) -> Result<(), EditorError> {
        if self.open_recovery_ids()?.contains(recovery_id) {
            return Err(EditorError::Recovery("the document is open".into()));
        }
        let record = self.load_recovery_record(recovery_id)?;
        remove_if_present(&recovery_manifest_path(&self.session_root, recovery_id))?;
        remove_if_present(&record.additions_path)?;
        if record.untitled || record.kept_source.is_some() {
            remove_if_present(record.bytes_path())?;
        }
        Ok(())
    }

    fn load_recovery_record(&self, recovery_id: &str) -> Result<EditorRecoveryRecord, EditorError> {
        if !valid_recovery_id(recovery_id) {
            return Err(EditorError::Recovery("invalid recovery identifier".into()));
        }
        let path = recovery_manifest_path(&self.session_root, recovery_id);
        let metadata = fs::symlink_metadata(&path).map_err(|error| EditorError::io(&error))?;
        if !metadata.is_file() || metadata.len() > MAX_RECOVERY_MANIFEST_BYTES {
            return Err(EditorError::Recovery("invalid recovery manifest".into()));
        }
        let record: EditorRecoveryRecord =
            serde_json::from_slice(&fs::read(&path).map_err(|error| EditorError::io(&error))?)
                .map_err(|error| EditorError::Recovery(error.to_string()))?;
        if record.format_version != RECOVERY_FORMAT_VERSION || record.recovery_id != recovery_id {
            return Err(EditorError::Recovery(
                "unsupported recovery manifest".into(),
            ));
        }
        if record.untitled && (record.document_path.is_some() || record.kept_source.is_some()) {
            return Err(EditorError::Recovery(
                "invalid untitled recovery source".into(),
            ));
        }
        // The file itself holds UTF-16, never the text the edits belong to.
        if record.file_encoding.is_some()
            && (record.kept_source.is_none() || record.encoding != TextEncoding::Utf8)
        {
            return Err(EditorError::Recovery("invalid converted source".into()));
        }
        if !record.untitled && record.document_path.as_ref() != Some(&record.source_path) {
            return Err(EditorError::Recovery(
                "invalid document recovery source".into(),
            ));
        }
        let root = self
            .session_root
            .canonicalize()
            .map_err(|error| EditorError::io(&error))?;
        let additions = record
            .additions_path
            .canonicalize()
            .map_err(|error| EditorError::io(&error))?;
        if !additions.starts_with(&root) || !additions.is_file() {
            return Err(EditorError::Recovery("invalid recovery edit store".into()));
        }
        if record.untitled || record.kept_source.is_some() {
            let bytes_path = record.bytes_path();
            let expected = if record.untitled {
                "base"
            } else {
                KEPT_EXTENSION
            };
            let parent = bytes_path
                .parent()
                .ok_or_else(|| EditorError::Recovery("invalid untitled source".into()))?
                .canonicalize()
                .map_err(|error| EditorError::io(&error))?;
            if parent != root
                || bytes_path
                    .extension()
                    .is_none_or(|extension| extension != expected)
            {
                return Err(EditorError::Recovery("invalid untitled source".into()));
            }
            match fs::symlink_metadata(bytes_path) {
                Ok(metadata) if metadata.is_file() => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                _ => return Err(EditorError::Recovery("invalid untitled source".into())),
            }
        }
        Ok(record)
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct EditorRecoveryRecord {
    format_version: u32,
    recovery_id: String,
    name: String,
    source_path: PathBuf,
    document_path: Option<PathBuf>,
    untitled: bool,
    /// Identity of the file holding the original bytes: `kept_source` when
    /// there is one, else `source_path`.
    source_fingerprint: FileFingerprint,
    /// Set once the document's file no longer holds the bytes it was opened with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    kept_source: Option<KeptSource>,
    additions_path: PathBuf,
    clean_revision: Option<u64>,
    encoding: TextEncoding,
    /// How the document's file stores the text that `kept_source` has as UTF-8.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    file_encoding: Option<FileEncoding>,
    language_id: String,
    table: PieceTableSnapshot,
    /// Unsaved line change ranges; absent in older checkpoints and whenever
    /// the markers could not be computed.
    #[serde(default)]
    unsaved_changes: Option<Vec<(u64, u64)>>,
}

impl EditorRecoveryRecord {
    /// The file the unedited parts of the text are read from.
    fn bytes_path(&self) -> &Path {
        self.kept_source
            .as_ref()
            .map_or(&self.source_path, |kept| &kept.path)
    }
}

/// Nulis's own copy of a document's original bytes.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct KeptSource {
    path: PathBuf,
    /// The version on disk the next Save may replace; none when it was removed.
    replaces: Option<FileFingerprint>,
}

/// Where a checkpoint finds the original bytes, and whether that is Nulis's
/// own copy. A file that no longer holds them gets such a copy first.
fn recovery_source(session: &mut EditorSession) -> Result<(PathBuf, bool), EditorError> {
    if let Some(base) = &session.original_path {
        return Ok((base.clone(), false));
    }
    let path = session
        .source_path
        .clone()
        .ok_or_else(|| EditorError::Recovery("the document has no file to recover from".into()))?;
    if session.kept_path.is_none() && !session.file_diverged {
        let current = fingerprint(&path).map_err(|error| EditorError::io(&error))?;
        if current.is_some() && current == session.source_fingerprint {
            return Ok((path, false));
        }
    }
    keep_source_bytes(session).map(|kept| (kept, true))
}

const RECOVERY_FORMAT_VERSION: u32 = 1;

/// Room for a few hundred thousand separate edits since the last save.
const MAX_RECOVERY_MANIFEST_BYTES: u64 = 16 * 1024 * 1024;

const MAX_RECOVERY_CANDIDATES: usize = 128;

const MAX_RECOVERY_DIRECTORY_ENTRIES: usize = 1024;

pub(super) fn recovery_manifest_path(session_root: &Path, recovery_id: &str) -> PathBuf {
    session_root
        .join("recovery")
        .join(format!("{recovery_id}.json"))
}

fn valid_recovery_id(id: &str) -> bool {
    id.starts_with("document-")
        && id.len() <= 64
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

#[cfg(test)]
mod tests {
    use super::super::{DocumentId, DocumentManager};
    use std::fs;

    fn text(manager: &DocumentManager, id: &DocumentId) -> String {
        let viewport = manager
            .server_document(id)
            .expect("document")
            .map(|document| document.text);
        viewport.unwrap_or_else(|| {
            let len = manager.summary(id).expect("summary").byte_len;
            manager
                .set_selections(
                    id,
                    vec![super::Selection {
                        anchor_byte: 0,
                        active_byte: len,
                    }],
                )
                .expect("select");
            manager.selection_text(id).expect("text").text
        })
    }

    #[test]
    fn an_untitled_document_survives_a_second_crash() {
        let root = tempfile::tempdir().expect("root");
        let sessions = root.path().join("sessions");
        let mut recovery_id = {
            let manager = DocumentManager::new(sessions.clone());
            let created = manager
                .create_untitled("Untitled 1".into(), String::new())
                .expect("new");
            manager
                .replace(&created.document_id, created.revision, 0, 0, "0")
                .expect("edit");
            manager.checkpoint_unsaved();
            created.recovery_id.expect("id")
        };
        for next in ["1", "2"] {
            let manager = DocumentManager::new(sessions.clone());
            let restored = manager.restore_recovery(&recovery_id).expect("restore");
            let end = restored.byte_len;
            manager
                .replace(&restored.document_id, restored.revision, end, end, next)
                .expect("edit");
            manager
                .checkpoint_recovery(&restored.document_id)
                .expect("checkpoint after a restore");
            recovery_id = restored.recovery_id.expect("id");
        }
        let manager = DocumentManager::new(sessions);
        let restored = manager.restore_recovery(&recovery_id).expect("restore");
        assert_eq!(text(&manager, &restored.document_id), "012");
    }

    #[test]
    fn a_checkpoint_of_an_open_document_is_not_offered_or_touched() {
        let root = tempfile::tempdir().expect("root");
        let manager = DocumentManager::new(root.path().join("sessions"));
        let created = manager
            .create_untitled("Untitled 1".into(), "draft".into())
            .expect("new");
        manager.checkpoint_unsaved();
        let id = created.recovery_id.expect("id");
        assert_eq!(manager.recovery_candidates().expect("list"), vec![]);
        assert!(manager.restore_recovery(&id).is_err());
        assert!(manager.discard_recovery(&id).is_err());
        assert_eq!(text(&manager, &created.document_id), "draft");
    }

    #[test]
    fn a_long_unsaved_session_can_still_be_checkpointed() {
        const KEYS: u64 = 60_000;
        let root = tempfile::tempdir().expect("root");
        let sessions = root.path().join("sessions");
        let recovery_id = {
            let manager = DocumentManager::new(sessions.clone());
            let mut document = manager
                .create_untitled("Untitled 1".into(), String::new())
                .expect("new");
            for _ in 0..KEYS {
                document = manager
                    .insert_text(&document.document_id, document.revision, "a", false)
                    .expect("type");
            }
            manager
                .checkpoint_recovery(&document.document_id)
                .expect("checkpoint");
            document.recovery_id.expect("id")
        };
        let manifest = super::recovery_manifest_path(&sessions, &recovery_id);
        assert!(fs::metadata(manifest).expect("manifest").len() < 16 * 1024);
        let manager = DocumentManager::new(sessions);
        let restored = manager.restore_recovery(&recovery_id).expect("restore");
        assert_eq!(restored.byte_len, KEYS);
    }
}
