//! `structure.edit`: a Tree edit applied as splices (Plan 7, M57).
//!
//! The edit is planned and checked without the sessions lock: the planner
//! names the ranges that change, and the index of the edited text is built
//! to prove the result is still a valid property list. Only then is the
//! lock taken, the revision checked again, the text encoded, and the
//! splices applied as one undo step.

use super::super::splices::{apply_splices, CaretAfter, Splice};
use super::super::{
    encode_text, summary, DocumentId, DocumentManager, DocumentSummary, EditorError, EditorSession,
    HistoryDirection, HistoryEntry, MAX_EDIT_BYTES, MAX_TOOL_BYTES,
};
use super::{session_kind, Built, CachedStructure, Identity, OffsetMap};
use crate::structure::edit::{self as planner, Planned, Remap, Select, StructureEdit, TextSplice};
use crate::structure::{StructureIndex, StructureKind, Unavailable};
use serde::Serialize;
use std::sync::Arc;

/// How many recent Tree revision changes a document keeps.
const MAX_STRUCTURE_MOVES: usize = 64;

/// What a Tree edit did.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StructureEditResult {
    /// The document after the edit; absent when nothing changed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub document: Option<DocumentSummary>,
    /// A question to ask first: the edit would lose a value or items.
    /// Nothing was changed; send the edit again with `confirm` to go ahead.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub confirm: Option<String>,
    /// Where the edited, new or next row starts, as a document byte, for the selection.
    #[serde(
        skip_serializing_if = "Option::is_none",
        with = "super::super::decimal_u64_option"
    )]
    pub select_byte: Option<u64>,
}

/// How a Tree edit moved rows, kept with its undo step.
#[derive(Clone, Debug)]
pub(in crate::editor) struct StructureStep {
    remap: Remap,
    /// The content state the edit left; undo and redo of this step start or end there.
    after: u64,
}

/// One revision change made by a Tree edit, its undo or its redo.
#[derive(Clone, Debug)]
pub(in crate::editor) struct StructureMove {
    from: u64,
    to: u64,
    remap: Remap,
}

fn push_move(session: &mut EditorSession, step: StructureMove) {
    if session.structure_moves.len() >= MAX_STRUCTURE_MOVES {
        session.structure_moves.pop_front();
    }
    session.structure_moves.push_back(step);
}

/// Forgets how rows moved: after a reload, or when the bytes are read
/// another way (encoding or tree kind). Rows found before then are matched
/// again by the M56 rule; no remap from before is ever applied after.
pub(in crate::editor) fn forget_structure_moves(session: &mut EditorSession) {
    session.structure_moves.clear();
    for entry in session
        .bookmark_undo
        .iter_mut()
        .chain(session.bookmark_redo.iter_mut())
    {
        entry.structure = None;
    }
}

/// After undo or redo: if the step was a Tree edit's, record how rows moved.
pub(in crate::editor) fn record_history_move(
    session: &mut EditorSession,
    entry: &HistoryEntry,
    direction: HistoryDirection,
    revision_before: u64,
    state_before: u64,
) {
    let Some(step) = &entry.structure else {
        return;
    };
    let remap = match direction {
        // Undoing the step starts from the state the edit left.
        HistoryDirection::Undo if step.after == state_before => step.remap.inverse(),
        // Redoing it ends there.
        HistoryDirection::Redo if step.after == session.document.content_state() => {
            step.remap.clone()
        }
        _ => return,
    };
    let to = session.document.table().revision();
    push_move(
        session,
        StructureMove {
            from: revision_before,
            to,
            remap,
        },
    );
}

/// Where the caret goes, in document bytes after the edit.
fn caret_byte(
    select: Select,
    texts: &[TextSplice],
    batch: &[Splice],
    offsets: &OffsetMap,
    encode: impl Fn(&str) -> Result<Vec<u8>, EditorError>,
) -> Result<u64, EditorError> {
    let growth = |splice: &Splice| -> i128 {
        i128::try_from(splice.bytes.len()).unwrap_or(i128::MAX)
            - i128::from(splice.end - splice.start)
    };
    let shifted = match select {
        Select::Old(offset) => {
            let byte = offsets.byte(offset);
            i128::from(byte)
                + batch
                    .iter()
                    .filter(|splice| splice.end <= byte && splice.start < byte)
                    .map(growth)
                    .sum::<i128>()
        }
        Select::New { splice, offset } => {
            let text = texts.get(splice).ok_or(EditorError::OffsetOverflow)?;
            let target = batch.get(splice).ok_or(EditorError::OffsetOverflow)?;
            let before: i128 = batch[..splice].iter().map(growth).sum();
            let within = encode(&text.text[..offset])?.len();
            i128::from(target.start) + before + i128::try_from(within).unwrap_or(0)
        }
    };
    u64::try_from(shifted).map_err(|_| EditorError::OffsetOverflow)
}

impl DocumentManager {
    /// Applies one Tree edit to a property list, or an attribute value or
    /// element text in XML, as one undo step.
    ///
    /// # Errors
    /// Refuses, changing nothing, for a stale revision, a read-only
    /// document, an unknown row, an invalid value, a duplicate key, a
    /// document over 8 MiB, over 1 MiB of inserted text, a character the
    /// document's encoding cannot store, or a result that would not be a
    /// valid property list.
    pub fn structure_edit(
        &self,
        document_id: &DocumentId,
        expected_revision: u64,
        edit: &StructureEdit,
    ) -> Result<StructureEditResult, EditorError> {
        let (identity, kind, built) =
            self.structure_identified(document_id, Some(expected_revision))?;
        let (tree, valid) = match kind.as_str() {
            "plist" => (StructureKind::Plist, "a valid property list"),
            "xml" => (StructureKind::Xml, "well-formed XML"),
            "bplist" => {
                return Err(EditorError::Tool(
                    "Tree shows binary property lists read-only; Nulis does not write them".into(),
                ))
            }
            _ => {
                return Err(EditorError::Tool(
                    "Tree edits property lists and XML only; switch to Raw to change this document"
                        .into(),
                ))
            }
        };
        self.refuse_read_only(document_id)?;
        let index = built.index()?;
        let mut plan = match planner::plan(index, edit).map_err(EditorError::Tool)? {
            Planned::Confirm(question) => {
                return Ok(StructureEditResult {
                    document: None,
                    confirm: Some(question),
                    select_byte: None,
                })
            }
            Planned::Edit(plan) => plan,
        };
        plan.splices
            .sort_by_key(|splice| (splice.start, splice.end));
        if plan.splices.is_empty() {
            return Ok(StructureEditResult {
                document: None,
                confirm: None,
                select_byte: None,
            });
        }
        let edited = planner::apply_to_text(&index.text, &plan.splices);
        if edited.len() as u64 > MAX_TOOL_BYTES {
            return Err(EditorError::Tool(format!(
                "The edited document would be over {} MiB, the most Tree works with",
                MAX_TOOL_BYTES / (1024 * 1024)
            )));
        }
        // The result must still be a valid property list, or well-formed XML.
        let edited_index = StructureIndex::build(tree, edited).map_err(|unavailable| {
            EditorError::Tool(match unavailable {
                Unavailable::Problem(problem) => format!(
                    "Nulis refused this edit: the result would not be {valid} ({})",
                    problem.message
                ),
                Unavailable::Limit(message) => message,
            })
        })?;
        // The next request reads the tree already built for the check.
        let offsets = OffsetMap::for_text(identity.encoding, &edited_index.text);
        let checked = Arc::new(Built {
            index: Ok(edited_index),
            offsets,
        });
        self.apply_planned(document_id, identity, &built.offsets, plan, checked)
    }

    /// Under the lock: checks the revision again, encodes the text, applies
    /// the splices as one undo step, and records how rows moved.
    /// The checked tree of the result is cached for the new revision while
    /// the lock is held, so a document closed meanwhile keeps no tree.
    fn apply_planned(
        &self,
        document_id: &DocumentId,
        identity: Identity,
        offsets: &OffsetMap,
        plan: planner::EditPlan,
        checked: Arc<Built>,
    ) -> Result<StructureEditResult, EditorError> {
        let revision = identity.revision;
        let mut sessions = self
            .sessions
            .lock()
            .map_err(|_| EditorError::StateUnavailable)?;
        let session = sessions
            .get_mut(document_id)
            .ok_or_else(|| EditorError::UnknownDocument(document_id.clone()))?;
        let actual = session.document.table().revision();
        if actual != revision {
            return Err(EditorError::StaleRevision {
                expected: revision,
                actual,
            });
        }
        // Also read the same way as when the edit was planned.
        if session_kind(session) != Some(identity.kind) || session.encoding != identity.encoding {
            return Err(EditorError::Tool(
                "The document's encoding or kind changed; nothing was changed".into(),
            ));
        }
        let encoding = session.encoding;
        let encode = |text: &str| encode_text(encoding, text);
        let batch = plan
            .splices
            .iter()
            .map(|splice| {
                Ok(Splice::new(
                    offsets.byte(splice.start),
                    offsets.byte(splice.end),
                    encode(&splice.text)?,
                ))
            })
            .collect::<Result<Vec<_>, EditorError>>()?;
        let caret = caret_byte(plan.select, &plan.splices, &batch, offsets, encode)?;
        apply_splices(session, batch, CaretAfter::At(caret)).map_err(|error| match error {
            EditorError::EditTooLarge(bytes) => EditorError::Tool(format!(
                "This edit would insert {bytes} bytes; Tree inserts at most {} MiB at a time",
                MAX_EDIT_BYTES / (1024 * 1024)
            )),
            other => other,
        })?;
        let new_revision = session.document.table().revision();
        let after = session.document.content_state();
        if let Some(entry) = session.bookmark_undo.back_mut() {
            entry.structure = Some(StructureStep {
                remap: plan.remap.clone(),
                after,
            });
        }
        push_move(
            session,
            StructureMove {
                from: revision,
                to: new_revision,
                remap: plan.remap,
            },
        );
        let select_byte = session
            .selections
            .first()
            .map(|selection| selection.active_byte);
        if let Ok(mut cache) = self.structure_cache.lock() {
            cache.insert(
                document_id.clone(),
                CachedStructure {
                    identity: Identity {
                        revision: new_revision,
                        ..identity
                    },
                    built: checked,
                },
            );
        }
        Ok(StructureEditResult {
            document: Some(summary(document_id, session)),
            confirm: None,
            select_byte,
        })
    }

    fn refuse_read_only(&self, document_id: &DocumentId) -> Result<(), EditorError> {
        let sessions = self
            .sessions
            .lock()
            .map_err(|_| EditorError::StateUnavailable)?;
        let session = sessions
            .get(document_id)
            .ok_or_else(|| EditorError::UnknownDocument(document_id.clone()))?;
        if session.document.is_read_only() {
            return Err(EditorError::ReadOnly);
        }
        Ok(())
    }

    /// The Tree edits that lead from `from` to `to`, oldest first, if every
    /// step between them was one.
    pub(super) fn structure_moves_between(
        &self,
        document_id: &DocumentId,
        from: u64,
        to: u64,
    ) -> Result<Option<Vec<Remap>>, EditorError> {
        let sessions = self
            .sessions
            .lock()
            .map_err(|_| EditorError::StateUnavailable)?;
        let session = sessions
            .get(document_id)
            .ok_or_else(|| EditorError::UnknownDocument(document_id.clone()))?;
        let mut at = from;
        let mut chain = Vec::new();
        while at != to {
            let Some(step) = session.structure_moves.iter().find(|step| step.from == at) else {
                return Ok(None);
            };
            chain.push(step.remap.clone());
            at = step.to;
            if chain.len() > MAX_STRUCTURE_MOVES {
                return Ok(None);
            }
        }
        Ok(Some(chain))
    }
}

#[cfg(test)]
mod rereading_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod text_tests;
#[cfg(test)]
mod xml_tests;
