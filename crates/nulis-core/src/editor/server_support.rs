//! What language servers need from documents: a copy of the text taken
//! under the lock (so no server call ever holds it), a revision-checked
//! whole-text replacement for formatting, and which languages have an
//! approved server.

use super::{
    decode_text, replace_whole_text, summary, validate_revision, DocumentId, DocumentManager,
    DocumentSummary, EditorError, TextEncoding, MAX_TOOL_BYTES,
};
use nulis_language::CapabilityKind;
use std::{collections::BTreeMap, path::PathBuf};

/// A document as a language server sees it.
#[derive(Clone, Debug)]
pub struct ServerDocument {
    pub path: PathBuf,
    pub language: String,
    pub revision: u64,
    /// The decoded text (invalid bytes become U+FFFD).
    pub text: String,
    pub encoding: TextEncoding,
    /// The primary caret, as a byte offset into the document.
    pub caret: u64,
    /// After each invalid UTF-8 run: its end in `text` and in the document.
    /// U+FFFD takes three bytes of text, whatever the run took.
    replaced: Vec<(usize, u64)>,
}

impl ServerDocument {
    /// The document byte offset of a byte offset into `text`.
    #[must_use]
    pub fn document_offset(&self, text_offset: usize) -> u64 {
        let text_offset = text_offset.min(self.text.len());
        match self.encoding {
            TextEncoding::Utf8 => {
                let after = self
                    .replaced
                    .partition_point(|&(text, _)| text <= text_offset);
                let (text, document) = after.checked_sub(1).map_or((0, 0), |at| self.replaced[at]);
                document + (text_offset - text) as u64
            }
            // Every Windows-1252 character is one stored byte.
            TextEncoding::Windows1252 => self.text[..text_offset].chars().count() as u64,
        }
    }

    /// The byte offset into `text` of a document byte offset.
    #[must_use]
    pub fn text_offset(&self, document_offset: u64) -> usize {
        match self.encoding {
            TextEncoding::Utf8 => {
                let after = self
                    .replaced
                    .partition_point(|&(_, document)| document <= document_offset);
                let (text, document) = after.checked_sub(1).map_or((0, 0), |at| self.replaced[at]);
                let offset = usize::try_from(document_offset - document)
                    .unwrap_or(usize::MAX)
                    .saturating_add(text)
                    .min(self.text.len());
                // A place inside an invalid run is the start of its U+FFFD.
                (0..=offset)
                    .rev()
                    .find(|&at| self.text.is_char_boundary(at))
                    .unwrap_or(0)
            }
            TextEncoding::Windows1252 => self
                .text
                .char_indices()
                .nth(usize::try_from(document_offset).unwrap_or(usize::MAX))
                .map_or(self.text.len(), |(index, _)| index),
        }
    }
}

impl DocumentManager {
    /// The document for a language server: only saved files up to the tool
    /// size limit have one.
    ///
    /// # Errors
    /// Returns an error for an unknown document or a storage failure.
    pub fn server_document(
        &self,
        document_id: &DocumentId,
    ) -> Result<Option<ServerDocument>, EditorError> {
        let sessions = self
            .sessions
            .lock()
            .map_err(|_| EditorError::StateUnavailable)?;
        let session = sessions
            .get(document_id)
            .ok_or_else(|| EditorError::UnknownDocument(document_id.clone()))?;
        let Some(path) = session.source_path.clone() else {
            return Ok(None);
        };
        let table = session.document.table();
        if table.len() > MAX_TOOL_BYTES {
            return Ok(None);
        }
        let bytes = table.read_vec(0, table.len())?;
        let (text, widths) = decode_text(session.encoding, &bytes);
        let replaced = match session.encoding {
            TextEncoding::Utf8 if std::str::from_utf8(&bytes).is_err() => {
                replaced_runs(&text, &widths)
            }
            _ => Vec::new(),
        };
        Ok(Some(ServerDocument {
            path,
            language: session.language_id.as_str().to_owned(),
            revision: table.revision(),
            text,
            replaced,
            encoding: session.encoding,
            caret: session
                .selections
                .first()
                .map_or(0, |selection| selection.active_byte),
        }))
    }

    /// Replaces the whole text if the document is still at `expected_revision`,
    /// as one undo step; the same text changes nothing.
    ///
    /// # Errors
    /// Returns an error for a stale revision, a read-only document, a
    /// document with bytes that are not valid UTF-8 (`text` cannot hold them,
    /// so they would be lost), or a storage failure.
    pub fn replace_document_text(
        &self,
        document_id: &DocumentId,
        expected_revision: u64,
        text: &str,
    ) -> Result<DocumentSummary, EditorError> {
        let mut sessions = self
            .sessions
            .lock()
            .map_err(|_| EditorError::StateUnavailable)?;
        let session = sessions
            .get_mut(document_id)
            .ok_or_else(|| EditorError::UnknownDocument(document_id.clone()))?;
        validate_revision(session, expected_revision)?;
        let table = session.document.table();
        let bytes = table.read_vec(0, table.len())?;
        if session.encoding == TextEncoding::Utf8 && std::str::from_utf8(&bytes).is_err() {
            return Err(EditorError::InvalidUtf8);
        }
        let current = decode_text(session.encoding, &bytes).0;
        if current != text {
            replace_whole_text(session, text)?;
        }
        Ok(summary(document_id, session))
    }

    /// Whether the document's language has a built-in Beautify (or, with
    /// `compact`, Minify), which goes before a language server's formatting.
    #[must_use]
    pub fn has_builtin_formatter(&self, document_id: &DocumentId, compact: bool) -> bool {
        let Ok(sessions) = self.sessions.lock() else {
            return false;
        };
        let Some(session) = sessions.get(document_id) else {
            return false;
        };
        let kind = if compact {
            CapabilityKind::Compact
        } else {
            CapabilityKind::Format
        };
        self.capability_registry()
            .resolve(&session.language_id, kind)
            .is_some()
    }

    /// Records which languages have an approved server (language ID to
    /// server ID) and refreshes open documents' capabilities.
    pub fn set_language_servers(&self, servers: BTreeMap<String, String>) {
        *self
            .language_servers
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = servers;
        if let Ok(mut sessions) = self.sessions.lock() {
            for session in sessions.values_mut() {
                self.refresh_language_state(session);
            }
        }
    }

    /// The configured language servers and the ones running.
    #[must_use]
    pub fn servers(&self) -> &crate::language_servers::LanguageServers {
        &self.servers
    }

    /// The IDs of every open document.
    #[must_use]
    pub fn open_document_ids(&self) -> Vec<DocumentId> {
        self.sessions
            .lock()
            .map(|sessions| sessions.keys().cloned().collect())
            .unwrap_or_default()
    }
}

/// Where each U+FFFD that stands for invalid bytes ends, in the text and in
/// the document.
fn replaced_runs(text: &str, widths: &[u8]) -> Vec<(usize, u64)> {
    let (mut at, mut document) = (0, 0);
    let mut runs = Vec::new();
    for (character, width) in text.chars().zip(widths) {
        at += character.len_utf8();
        document += u64::from(*width);
        // A run of exactly three bytes moves nothing, but costs nothing either.
        if character == char::REPLACEMENT_CHARACTER {
            runs.push((at, document));
        }
    }
    runs
}

#[cfg(test)]
mod tests {
    use super::super::{DocumentManager, EditorError};
    use std::fs;

    #[test]
    fn invalid_bytes_keep_offsets_right_and_are_never_replaced() {
        let root = tempfile::tempdir().expect("root");
        let path = root.path().join("a.txt");
        let bytes = b"a\xffb\xc3\xa9\xf0\x9fc";
        fs::write(&path, bytes).expect("file");
        let manager = DocumentManager::new(root.path().join("sessions"));
        let opened = manager.open_file(&path).expect("open");
        let document = manager
            .server_document(&opened.document_id)
            .expect("read")
            .expect("document");
        assert_eq!(document.text, "a\u{fffd}b\u{e9}\u{fffd}c");
        for (character, stored) in [("a", 0), ("b", 2), ("\u{e9}", 3), ("c", 7)] {
            let at = document.text.find(character).expect("character");
            assert_eq!(document.document_offset(at), stored, "{character}");
            assert_eq!(document.text_offset(stored), at, "{character}");
        }
        assert_eq!(document.document_offset(document.text.len()), 8);
        assert!(document.text.is_char_boundary(document.text_offset(6)));

        let error = manager
            .replace_document_text(&opened.document_id, opened.revision, "formatted")
            .expect_err("refused");
        assert!(matches!(error, EditorError::InvalidUtf8));
        manager
            .save(&opened.document_id, opened.revision)
            .expect("save");
        assert_eq!(fs::read(&path).expect("file"), bytes);
    }
}
