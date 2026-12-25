//! The shared edit helper (Plan 7, §4.9): several byte ranges replaced as one
//! undo step, with the editor's bookkeeping done once, in one place.
//!
//! Every byte outside the ranges is left exactly as it was. The batch is
//! checked before anything changes, so a refused batch leaves the text, the
//! revision, the undo history and the unsaved mark as they were.

use super::{
    record_bookmark_edit, relocate_bookmarks, EditorError, EditorSession, Selection, MAX_EDIT_BYTES,
};

/// One replacement: the document bytes `start..end` (before the edit) become `bytes`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Splice {
    pub(super) start: u64,
    pub(super) end: u64,
    pub(super) bytes: Vec<u8>,
}

impl Splice {
    pub(super) fn new(start: u64, end: u64, bytes: Vec<u8>) -> Self {
        Self { start, end, bytes }
    }
}

/// Where the caret goes after the batch; each caller chooses.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum CaretAfter {
    /// After the new bytes of the splice at this position in the batch (in
    /// document order once sorted).
    EndOf(usize),
    /// At a byte of the edited document.
    At(u64),
}

/// Replaces every range of `batch` as one undo step, relocates bookmarks and
/// change markers, records the edit for them, resets the navigation index
/// and preferred columns, and places the caret.
///
/// # Errors
/// Returns an error, changing nothing, when more than [`MAX_EDIT_BYTES`]
/// would be inserted, ranges overlap or run backwards, a range is outside
/// the document, the document is read-only, or the caret names no splice.
pub(super) fn apply_splices(
    session: &mut EditorSession,
    mut batch: Vec<Splice>,
    caret: CaretAfter,
) -> Result<(), EditorError> {
    let mut total = 0_usize;
    for splice in &batch {
        total = total
            .checked_add(splice.bytes.len())
            .ok_or(EditorError::OffsetOverflow)?;
        if total > MAX_EDIT_BYTES {
            return Err(EditorError::EditTooLarge(total));
        }
        if splice.end < splice.start {
            return Err(EditorError::InvalidRange {
                start: splice.start,
                end: splice.end,
            });
        }
    }
    batch.sort_by_key(|splice| (splice.start, splice.end));
    let document_len = session.document.table().len();
    for (index, splice) in batch.iter().enumerate() {
        if splice.end > document_len {
            return Err(EditorError::OffsetOutOfRange {
                offset: splice.end,
                document_len,
            });
        }
        if let Some(next) = batch.get(index + 1) {
            // Two insertions at one place have no order; refuse them too.
            if splice.end > next.start || (splice.start == next.start && splice.end == next.end) {
                return Err(EditorError::Tool(
                    "the edit's ranges overlap; nothing was changed".into(),
                ));
            }
        }
    }
    if batch.is_empty() {
        return Ok(());
    }
    let caret = caret_byte(&batch, caret)?;
    let descending = batch
        .iter()
        .rev()
        .map(|splice| {
            (
                splice.start,
                splice.end - splice.start,
                splice.bytes.clone(),
            )
        })
        .collect::<Vec<_>>();
    session.document.replace_many(&descending)?;
    let bookmark_edits = batch
        .iter()
        .map(|splice| (splice.start, splice.end, splice.bytes.len()))
        .collect::<Vec<_>>();
    relocate_bookmarks(&mut session.bookmarks, &bookmark_edits)?;
    record_bookmark_edit(session, bookmark_edits);
    let caret = caret.min(session.document.table().len());
    session.selections = vec![Selection::caret(caret)];
    session.rectangular_selection = None;
    session.preferred_scalar_columns = vec![None];
    session.navigation_index.reset();
    Ok(())
}

/// Where a splice's new bytes start in the edited document.
fn shifted_start(sorted: &[Splice], index: usize) -> Result<u64, EditorError> {
    let mut position = i128::from(sorted[index].start);
    for splice in &sorted[..index] {
        let inserted =
            i128::try_from(splice.bytes.len()).map_err(|_| EditorError::OffsetOverflow)?;
        position += inserted - i128::from(splice.end - splice.start);
    }
    u64::try_from(position).map_err(|_| EditorError::OffsetOverflow)
}

fn caret_byte(sorted: &[Splice], caret: CaretAfter) -> Result<u64, EditorError> {
    let missing = || EditorError::Tool("the caret names a range the edit does not have".into());
    match caret {
        CaretAfter::At(byte) => Ok(byte),
        CaretAfter::EndOf(index) => {
            let splice = sorted.get(index).ok_or_else(missing)?;
            let length =
                u64::try_from(splice.bytes.len()).map_err(|_| EditorError::OffsetOverflow)?;
            shifted_start(sorted, index)?
                .checked_add(length)
                .ok_or(EditorError::OffsetOverflow)
        }
    }
}

#[cfg(test)]
mod tests;
