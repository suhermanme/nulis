//! Tree mode's commands (ADR-0027): the structure of a property list or an
//! XML document, read from the core in bounded pages at one revision.
//!
//! The tree is built only when Tree asks for it, without holding the
//! sessions lock, and only the current revision's tree is kept. Nothing
//! here changes a document.

use super::{
    binary_format, decimal_u64, decode_text, shown_capabilities, validate_revision, DocumentId,
    DocumentManager, EditorError, TextEncoding, BINARY_PLIST, MAX_EDIT_BYTES, MAX_TOOL_BYTES,
};
use crate::format_tools::ToolError;
use crate::structure::{PathStep, StructureIndex, StructureKind, StructureRow, Unavailable};
use serde::Serialize;
use std::sync::Arc;

/// The tree of one revision, or why there is none.
#[derive(Debug)]
pub(super) struct CachedStructure {
    identity: Identity,
    built: Arc<Built>,
}

/// What a tree was built from. The bytes are named by the revision; the
/// kind and encoding say how they were read. A reload, encoding change or
/// kind change also starts a new revision, but the cache checks all three
/// so it can never answer from a tree read another way.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Identity {
    pub(super) revision: u64,
    pub(super) kind: StructureKind,
    pub(super) encoding: TextEncoding,
}

#[derive(Debug)]
struct Built {
    index: Result<StructureIndex, Unavailable>,
    offsets: OffsetMap,
}

/// Converts offsets in the decoded text to document bytes and back. UTF-8
/// text is the document's bytes; in a Windows-1252 document each character is
/// one byte, so only characters that decode to several UTF-8 bytes shift them.
#[derive(Debug, Default)]
struct OffsetMap {
    /// (text offset just after a multi-byte character, bytes saved so far), in order.
    shifts: Vec<(usize, usize)>,
}

impl OffsetMap {
    fn for_text(encoding: TextEncoding, text: &str) -> Self {
        if encoding == TextEncoding::Utf8 {
            return Self::default();
        }
        let mut shifts = Vec::new();
        let mut saved = 0;
        for (offset, character) in text.char_indices() {
            let width = character.len_utf8();
            if width > 1 {
                saved += width - 1;
                shifts.push((offset + width, saved));
            }
        }
        Self { shifts }
    }

    fn byte(&self, text_offset: usize) -> u64 {
        let before = self.shifts.partition_point(|(end, _)| *end <= text_offset);
        let saved = before.checked_sub(1).map_or(0, |at| self.shifts[at].1);
        (text_offset - saved) as u64
    }

    fn text_offset(&self, byte: u64) -> usize {
        let byte = usize::try_from(byte).unwrap_or(usize::MAX);
        let before = self
            .shifts
            .partition_point(|(end, saved)| end - saved <= byte);
        let saved = before.checked_sub(1).map_or(0, |at| self.shifts[at].1);
        byte.saturating_add(saved)
    }
}

/// What Tree can show for a document right now.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StructureState {
    #[serde(with = "decimal_u64")]
    pub revision: u64,
    /// "plist", "xml" or "bplist".
    pub kind: String,
    pub available: bool,
    /// Why Tree is unavailable, for the user.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Where the first problem is, as a document byte offset.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem_byte: Option<String>,
    /// How many rows the top of the tree has.
    pub root_count: u32,
    pub row_count: u32,
}

/// A row with its span as document byte offsets.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StructureRowView {
    #[serde(flatten)]
    pub row: StructureRow,
    #[serde(with = "decimal_u64")]
    pub start_byte: u64,
    #[serde(with = "decimal_u64")]
    pub end_byte: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StructurePage {
    #[serde(with = "decimal_u64")]
    pub revision: u64,
    pub rows: Vec<StructureRowView>,
    /// How many children the parent has in all.
    pub total: u32,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StructureLocation {
    #[serde(with = "decimal_u64")]
    pub revision: u64,
    /// The innermost row containing the byte, and the rows above it from the top.
    pub ancestry: Vec<StructureRowView>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StructureFilterResult {
    #[serde(with = "decimal_u64")]
    pub revision: u64,
    /// Matching rows and their ancestors, in document order.
    pub rows: Vec<StructureRowView>,
    pub matched: Vec<u32>,
    /// More rows matched than were returned.
    pub truncated: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StructureResolveResult {
    #[serde(with = "decimal_u64")]
    pub revision: u64,
    /// Each path's row in this revision, or `None` when it is not certain.
    pub rows: Vec<Option<StructureRowView>>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StructureDetails {
    #[serde(with = "decimal_u64")]
    pub revision: u64,
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
}

/// A row count for the interface. Counts never pass `MAX_ROWS`, far below `u32::MAX`.
fn count(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

fn size_limit_message() -> String {
    format!(
        "Tree shows documents of up to {} MiB",
        MAX_TOOL_BYTES / (1024 * 1024)
    )
}

fn build(kind: StructureKind, encoding: TextEncoding, bytes: Vec<u8>) -> Built {
    if kind == StructureKind::Bplist {
        // Rows name document bytes already; the encoding does not apply.
        return Built {
            index: StructureIndex::build_binary(&bytes),
            offsets: OffsetMap::default(),
        };
    }
    let text = match encoding {
        TextEncoding::Utf8 => {
            String::from_utf8(bytes).map_err(|error| error.utf8_error().valid_up_to())
        }
        TextEncoding::Windows1252 => Ok(decode_text(encoding, &bytes).0),
    };
    match text {
        Ok(text) => {
            let offsets = OffsetMap::for_text(encoding, &text);
            Built {
                index: StructureIndex::build(kind, text),
                offsets,
            }
        }
        Err(valid) => Built {
            index: Err(Unavailable::Problem(ToolError {
                message: "the file is not valid UTF-8 here".into(),
                offset: valid,
            })),
            offsets: OffsetMap::default(),
        },
    }
}

impl Built {
    fn view(&self, row: StructureRow) -> StructureRowView {
        StructureRowView {
            start_byte: self.offsets.byte(row.start),
            end_byte: self.offsets.byte(row.end),
            row,
        }
    }

    fn index(&self) -> Result<&StructureIndex, EditorError> {
        self.index.as_ref().map_err(|unavailable| {
            EditorError::Tool(match unavailable {
                Unavailable::Problem(problem) => {
                    format!("Tree is unavailable: {}", problem.message)
                }
                Unavailable::Limit(message) => message.clone(),
            })
        })
    }
}

/// The kind of tree the document shows now, if any.
pub(super) fn session_kind(session: &super::EditorSession) -> Option<StructureKind> {
    match binary_format(session) {
        Some(BINARY_PLIST) => return Some(StructureKind::Bplist),
        Some(_) => return None,
        None => {}
    }
    match session.capabilities.structure.as_ref()?.kind.as_str() {
        "plist" => Some(StructureKind::Plist),
        "xml" => Some(StructureKind::Xml),
        _ => None,
    }
}

impl DocumentManager {
    /// The tree at the current revision, which must be `expected` when given.
    fn structure(
        &self,
        document_id: &DocumentId,
        expected: Option<u64>,
    ) -> Result<(u64, String, Arc<Built>), EditorError> {
        self.structure_identified(document_id, expected)
            .map(|(identity, kind, built)| (identity.revision, kind, built))
    }

    /// The tree at the current revision, with what it was built from.
    fn structure_identified(
        &self,
        document_id: &DocumentId,
        expected: Option<u64>,
    ) -> Result<(Identity, String, Arc<Built>), EditorError> {
        let (identity, kind_name, bytes) = {
            let sessions = self
                .sessions
                .lock()
                .map_err(|_| EditorError::StateUnavailable)?;
            let session = sessions
                .get(document_id)
                .ok_or_else(|| EditorError::UnknownDocument(document_id.clone()))?;
            if let Some(expected) = expected {
                validate_revision(session, expected)?;
            }
            let kind_name = shown_capabilities(session)
                .structure
                .map(|structure| structure.kind)
                .unwrap_or_default();
            let Some(kind) = session_kind(session) else {
                return Err(EditorError::Tool("This document has no tree view".into()));
            };
            let table = session.document.table();
            let identity = Identity {
                revision: table.revision(),
                kind,
                encoding: session.encoding,
            };
            if let Some(built) = self.cached_structure(document_id, identity) {
                return Ok((identity, kind_name, built));
            }
            let bytes = if table.len() > MAX_TOOL_BYTES {
                None
            } else {
                Some(table.read_vec(0, table.len())?)
            };
            (identity, kind_name, bytes)
        };
        // Parsing runs with no lock held.
        let built = Arc::new(match bytes {
            Some(bytes) => build(identity.kind, identity.encoding, bytes),
            None => Built {
                index: Err(Unavailable::Limit(size_limit_message())),
                offsets: OffsetMap::default(),
            },
        });
        // The document must still be open and read the same way. The tree is
        // cached under the sessions lock, so a document that closed while it
        // was built is never cached (closing removes the session first).
        let sessions = self
            .sessions
            .lock()
            .map_err(|_| EditorError::StateUnavailable)?;
        let session = sessions
            .get(document_id)
            .ok_or_else(|| EditorError::UnknownDocument(document_id.clone()))?;
        let actual = session.document.table().revision();
        if actual != identity.revision {
            return Err(EditorError::StaleRevision {
                expected: identity.revision,
                actual,
            });
        }
        if session_kind(session) != Some(identity.kind) || session.encoding != identity.encoding {
            return Err(EditorError::Tool(
                "The document's encoding or kind changed while Tree was reading it; try again"
                    .into(),
            ));
        }
        if let Ok(mut cache) = self.structure_cache.lock() {
            cache.insert(
                document_id.clone(),
                CachedStructure {
                    identity,
                    built: Arc::clone(&built),
                },
            );
        }
        drop(sessions);
        Ok((identity, kind_name, built))
    }

    fn cached_structure(&self, document_id: &DocumentId, identity: Identity) -> Option<Arc<Built>> {
        let cache = self.structure_cache.lock().ok()?;
        cache
            .get(document_id)
            .filter(|cached| cached.identity == identity)
            .map(|cached| Arc::clone(&cached.built))
    }

    /// Drops a closed document's tree.
    pub(super) fn forget_structure(&self, document_id: &DocumentId) {
        if let Ok(mut cache) = self.structure_cache.lock() {
            cache.remove(document_id);
        }
    }

    /// Whether Tree can show the document now, and if not, why and where.
    ///
    /// # Errors
    /// Returns an error for an unknown document or one without a tree view.
    pub fn structure_state(&self, document_id: &DocumentId) -> Result<StructureState, EditorError> {
        let (revision, kind, built) = self.structure(document_id, None)?;
        Ok(match &built.index {
            Ok(index) => StructureState {
                revision,
                kind,
                available: true,
                reason: None,
                problem_byte: None,
                root_count: index.page(None, 0, 1).map_or(0, |(_, total)| count(total)),
                row_count: count(index.row_count()),
            },
            Err(Unavailable::Problem(problem)) => StructureState {
                revision,
                kind,
                available: false,
                reason: Some(problem.message.clone()),
                problem_byte: Some(built.offsets.byte(problem.offset).to_string()),
                root_count: 0,
                row_count: 0,
            },
            Err(Unavailable::Limit(message)) => StructureState {
                revision,
                kind,
                available: false,
                reason: Some(message.clone()),
                problem_byte: None,
                root_count: 0,
                row_count: 0,
            },
        })
    }

    /// A page of a row's children (`parent: None` for the top rows).
    ///
    /// # Errors
    /// Returns an error for a stale revision, an unknown row, or no tree.
    pub fn structure_children(
        &self,
        document_id: &DocumentId,
        expected_revision: u64,
        parent: Option<u32>,
        offset: usize,
        limit: usize,
    ) -> Result<StructurePage, EditorError> {
        let (revision, _, built) = self.structure(document_id, Some(expected_revision))?;
        let (rows, total) = built
            .index()?
            .page(parent, offset, limit)
            .ok_or_else(|| EditorError::Tool("That row no longer exists".into()))?;
        Ok(StructurePage {
            revision,
            rows: rows.into_iter().map(|row| built.view(row)).collect(),
            total: count(total),
        })
    }

    /// The innermost row containing a document byte, with its ancestors.
    ///
    /// # Errors
    /// Returns an error for a stale revision or no tree.
    pub fn structure_locate(
        &self,
        document_id: &DocumentId,
        expected_revision: u64,
        byte: u64,
    ) -> Result<StructureLocation, EditorError> {
        let (revision, _, built) = self.structure(document_id, Some(expected_revision))?;
        let index = built.index()?;
        let ancestry = index
            .locate(built.offsets.text_offset(byte))
            .map(|id| {
                index
                    .ancestry(id)
                    .into_iter()
                    .filter_map(|step| index.row_by_id(step))
                    .map(|row| built.view(row))
                    .collect()
            })
            .unwrap_or_default();
        Ok(StructureLocation { revision, ancestry })
    }

    /// Rows matching a filter, with their ancestors.
    ///
    /// # Errors
    /// Returns an error for a stale revision or no tree.
    pub fn structure_filter(
        &self,
        document_id: &DocumentId,
        expected_revision: u64,
        query: &str,
    ) -> Result<StructureFilterResult, EditorError> {
        let (revision, _, built) = self.structure(document_id, Some(expected_revision))?;
        let (rows, matched, truncated) = built.index()?.filter(query);
        Ok(StructureFilterResult {
            revision,
            rows: rows.into_iter().map(|row| built.view(row)).collect(),
            matched,
            truncated,
        })
    }

    /// Finds rows again from paths taken in an earlier revision.
    ///
    /// # Errors
    /// Returns an error for a stale revision or no tree.
    pub fn structure_resolve(
        &self,
        document_id: &DocumentId,
        expected_revision: u64,
        from_revision: Option<u64>,
        paths: &[Vec<PathStep>],
    ) -> Result<StructureResolveResult, EditorError> {
        let (revision, _, built) = self.structure(document_id, Some(expected_revision))?;
        let index = built.index()?;
        // Tree edits since `from_revision` say exactly where rows went.
        let moves = match from_revision {
            Some(from) => self.structure_moves_between(document_id, from, revision)?,
            None => None,
        };
        Ok(StructureResolveResult {
            revision,
            rows: paths
                .iter()
                .map(|path| {
                    let mut path = path.clone();
                    if let Some(moves) = &moves {
                        if !moves.iter().all(|remap| remap.apply(&mut path)) {
                            return None;
                        }
                    }
                    index
                        .resolve(&path)
                        .and_then(|id| index.row_by_id(id))
                        .map(|row| built.view(row))
                })
                .collect(),
        })
    }

    /// A row's whole value and its path, for Copy Value and Copy Path.
    ///
    /// # Errors
    /// Returns an error for a stale revision, an unknown row, a value over
    /// 1 MiB, or no tree.
    pub fn structure_details(
        &self,
        document_id: &DocumentId,
        expected_revision: u64,
        row: u32,
    ) -> Result<StructureDetails, EditorError> {
        let (revision, _, built) = self.structure(document_id, Some(expected_revision))?;
        let index = built.index()?;
        let path = index
            .path_text(row)
            .ok_or_else(|| EditorError::Tool("That row no longer exists".into()))?;
        let value = match index.full_value(row, MAX_EDIT_BYTES) {
            None => None,
            Some(Ok(value)) => Some(value),
            Some(Err(length)) => return Err(EditorError::EditTooLarge(length)),
        };
        Ok(StructureDetails {
            revision,
            path,
            value,
        })
    }

    /// Bytes the cached tree's tables hold (for measurements).
    #[cfg(test)]
    pub(crate) fn structure_table_bytes(&self, document_id: &DocumentId) -> Option<usize> {
        let cache = self.structure_cache.lock().ok()?;
        let cached = cache.get(document_id)?;
        cached
            .built
            .index
            .as_ref()
            .ok()
            .map(StructureIndex::table_bytes)
    }
}

mod edit;
pub use edit::StructureEditResult;
pub(super) use edit::{forget_structure_moves, record_history_move, StructureMove, StructureStep};

#[cfg(test)]
mod bplist_tests;
#[cfg(test)]
mod tests;
