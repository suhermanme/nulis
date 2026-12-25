//! Property list edits as splices (Plan 7, M57; ADR-0027).
//!
//! An edit is planned against one revision's index and its text: it names
//! the few ranges of the text that change and what they become. Nothing
//! else is rewritten, so comments, spacing, quoting, key order and line
//! endings outside those ranges stay byte for byte. The editor checks the
//! result by building the index of the edited text before it applies the
//! splices as one undo step.
//!
//! Comments follow the rows they belong to (plan §4.12):
//! - a comment between a key and its value is inside the row;
//! - a comment after a value on the same line belongs to that row;
//! - comments directly above a row, with no blank line between, belong to it;
//! - a comment after a blank line is a section comment and stays in place;
//! - a comment before a closing tag stays with its dictionary or array.

use super::{decode_entities, plain_text, Node, RowKind, StructureIndex, NONE};
use crate::plist_tools::scalar_problem;
use base64::Engine;
use serde::{Deserialize, Serialize};

/// The value types of a property list.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PlistType {
    String,
    Integer,
    Real,
    Boolean,
    Date,
    Data,
    Dictionary,
    Array,
}

impl PlistType {
    fn of(kind: RowKind) -> Option<Self> {
        Some(match kind {
            RowKind::String => Self::String,
            RowKind::Integer => Self::Integer,
            RowKind::Real => Self::Real,
            RowKind::Boolean => Self::Boolean,
            RowKind::Date => Self::Date,
            RowKind::Data => Self::Data,
            RowKind::Dictionary => Self::Dictionary,
            RowKind::Array => Self::Array,
            _ => return None,
        })
    }

    const fn element(self) -> &'static str {
        match self {
            Self::String => "string",
            Self::Integer => "integer",
            Self::Real => "real",
            Self::Boolean => "boolean",
            Self::Date => "date",
            Self::Data => "data",
            Self::Dictionary => "dict",
            Self::Array => "array",
        }
    }

    const fn label(self) -> &'static str {
        match self {
            Self::String => "String",
            Self::Integer => "Integer",
            Self::Real => "Real",
            Self::Boolean => "Boolean",
            Self::Date => "Date",
            Self::Data => "Data",
            Self::Dictionary => "Dictionary",
            Self::Array => "Array",
        }
    }

    const fn is_container(self) -> bool {
        matches!(self, Self::Dictionary | Self::Array)
    }

    /// The element a new value of this type starts as.
    const fn default_element(self) -> &'static str {
        match self {
            Self::String => "<string></string>",
            Self::Integer => "<integer>0</integer>",
            Self::Real => "<real>0</real>",
            Self::Boolean => "<false/>",
            // The reference date of property lists.
            Self::Date => "<date>2001-01-01T00:00:00Z</date>",
            Self::Data => "<data></data>",
            Self::Dictionary => "<dict/>",
            Self::Array => "<array/>",
        }
    }
}

/// How a Data value is typed in.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum DataFormat {
    #[default]
    Base64,
    Hex,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Direction {
    Up,
    Down,
}

/// One Tree edit, naming its row by ID in the revision it was read from.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
pub enum StructureEdit {
    /// A dictionary entry's key.
    SetKey {
        row: u32,
        key: String,
    },
    /// A scalar's value, written as the tree shows it.
    SetValue {
        row: u32,
        value: String,
        #[serde(default)]
        format: DataFormat,
    },
    /// A value's type. A change that would lose the value or a container's
    /// items asks first: it is planned only with `confirm`.
    ChangeType {
        row: u32,
        to: PlistType,
        #[serde(default)]
        confirm: bool,
    },
    /// A new value after `row`, or inside it as its last item.
    Add {
        row: u32,
        #[serde(default)]
        inside: bool,
        kind: PlistType,
        #[serde(default)]
        key: Option<String>,
        #[serde(default)]
        value: Option<String>,
    },
    Delete {
        row: u32,
    },
    /// A copy after the row; a dictionary entry's copy gets a new key.
    Duplicate {
        row: u32,
    },
    /// Swaps the row with its neighbor; a key and its value move together.
    Move {
        row: u32,
        direction: Direction,
    },
}

/// One replacement in the indexed text.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct TextSplice {
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) text: String,
}

/// Where the edited row starts afterwards, for the caret and the selection.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Select {
    /// A text offset outside every splice, in the text before the edit.
    Old(usize),
    /// `offset` bytes into the new text of the splice at this position
    /// (splices in document order).
    New { splice: usize, offset: usize },
}

/// How rows below one parent moved, so expanded and selected rows can be
/// found again exactly (plan §4.8).
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Change {
    Same,
    Insert {
        at: u32,
    },
    Remove {
        at: u32,
    },
    Move {
        from: u32,
        to: u32,
    },
    Rekey {
        at: u32,
        old: String,
        new: String,
    },
    /// The row stays; its items are gone.
    Clear {
        at: u32,
    },
}

/// A change below the row at `parent` (child positions from the top; empty: the top rows).
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Remap {
    pub(crate) parent: Vec<u32>,
    pub(crate) change: Change,
}

impl Remap {
    fn same() -> Self {
        Self {
            parent: Vec::new(),
            change: Change::Same,
        }
    }

    /// The remap that undoes this one.
    pub(crate) fn inverse(&self) -> Self {
        let change = match &self.change {
            Change::Same | Change::Clear { .. } => Change::Same,
            Change::Insert { at } => Change::Remove { at: *at },
            Change::Remove { at } => Change::Insert { at: *at },
            Change::Move { from, to } => Change::Move {
                from: *to,
                to: *from,
            },
            Change::Rekey { at, old, new } => Change::Rekey {
                at: *at,
                old: new.clone(),
                new: old.clone(),
            },
        };
        Self {
            parent: self.parent.clone(),
            change,
        }
    }

    /// Moves a path of `(position, key, siblings)` steps, written at the
    /// revision before the change, to the revision after it. Returns false
    /// when the row is gone.
    pub(crate) fn apply(&self, steps: &mut [super::PathStep]) -> bool {
        let depth = self.parent.len();
        if steps.len() <= depth
            || self
                .parent
                .iter()
                .zip(steps.iter())
                .any(|(index, step)| step.index != *index)
        {
            return true;
        }
        let below = steps.len() > depth + 1;
        let step = &mut steps[depth];
        match &self.change {
            Change::Same => {}
            Change::Insert { at } => {
                if step.index >= *at {
                    step.index += 1;
                }
                step.siblings += 1;
            }
            Change::Remove { at } => {
                if step.index == *at {
                    return false;
                }
                if step.index > *at {
                    step.index -= 1;
                }
                step.siblings = step.siblings.saturating_sub(1);
            }
            Change::Move { from, to } => {
                if step.index == *from {
                    step.index = *to;
                } else if from < to && step.index > *from && step.index <= *to {
                    step.index -= 1;
                } else if to < from && step.index >= *to && step.index < *from {
                    step.index += 1;
                }
            }
            Change::Rekey { at, old, new } => {
                if step.index == *at && step.key.as_deref() == Some(old.as_str()) {
                    step.key = Some(new.clone());
                }
            }
            Change::Clear { at } => {
                if step.index == *at && below {
                    return false;
                }
            }
        }
        true
    }
}

/// A planned edit.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct EditPlan {
    pub(crate) splices: Vec<TextSplice>,
    pub(crate) select: Select,
    pub(crate) remap: Remap,
}

/// What planning gives: the edit, or a question to ask before it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Planned {
    Edit(EditPlan),
    Confirm(String),
}

/// Plans `edit` against a property list's index.
///
/// # Errors
/// Returns the reason, for the user, when the edit is refused.
pub(crate) fn plan(index: &StructureIndex, edit: &StructureEdit) -> Result<Planned, String> {
    let planner = Planner {
        index,
        text: &index.text,
    };
    match edit {
        StructureEdit::SetKey { row, key } => planner.set_key(*row, key).map(Planned::Edit),
        StructureEdit::SetValue { row, value, format } => {
            planner.set_value(*row, value, *format).map(Planned::Edit)
        }
        StructureEdit::ChangeType { row, to, confirm } => planner.change_type(*row, *to, *confirm),
        StructureEdit::Add {
            row,
            inside,
            kind,
            key,
            value,
        } => planner
            .add(*row, *inside, *kind, key.as_deref(), value.as_deref())
            .map(Planned::Edit),
        StructureEdit::Delete { row } => planner.delete(*row).map(Planned::Edit),
        StructureEdit::Duplicate { row } => planner.duplicate(*row).map(Planned::Edit),
        StructureEdit::Move { row, direction } => {
            planner.move_row(*row, *direction).map(Planned::Edit)
        }
    }
}

/// Applies splices to a copy of the text, for checking the result.
pub(crate) fn apply_to_text(text: &str, splices: &[TextSplice]) -> String {
    let mut sorted: Vec<&TextSplice> = splices.iter().collect();
    sorted.sort_by_key(|splice| (splice.start, splice.end));
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for splice in sorted {
        out.push_str(&text[at..splice.start]);
        out.push_str(&splice.text);
        at = splice.end;
    }
    out.push_str(&text[at..]);
    out
}

/// A key or value as element text that reads back exactly as typed: `&`,
/// `<` and `>` as entities, a line break as the document writes them (XML
/// reads any line ending back as LF), and a CR that is not part of a line
/// break as `&#13;`, which XML would otherwise read as LF. A character XML
/// does not allow is refused, by name.
fn escape_text(text: &str, newline: &str) -> Result<String, String> {
    if let Some(bad) = text
        .chars()
        .find(|character| !crate::format_tools::is_xml_char(*character))
    {
        return Err(format!(
            "The text contains U+{:04X}, a character XML does not allow; nothing was changed",
            u32::from(bad)
        ));
    }
    let mut out = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\n' => out.push_str(newline),
            '\r' => out.push_str("&#13;"),
            other => out.push(other),
        }
    }
    Ok(out)
}

/// `&`, `<` and `>` as entities: text that reads back as typed.
pub(crate) fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            other => out.push(other),
        }
    }
    out
}

const fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t')
}

fn only_space(text: &str) -> bool {
    text.bytes().all(is_space)
}

/// The start of the line holding `at`.
fn line_start(text: &str, at: usize) -> usize {
    text[..at].rfind(['\n', '\r']).map_or(0, |found| found + 1)
}

/// Where the line holding `at` ends, before its line ending.
fn line_end(text: &str, at: usize) -> usize {
    text[at..]
        .find(['\n', '\r'])
        .map_or(text.len(), |found| at + found)
}

/// The length of the line ending at `at`, if one is there.
fn newline_len(text: &str, at: usize) -> usize {
    let rest = &text.as_bytes()[at..];
    match rest {
        [b'\r', b'\n', ..] => 2,
        [b'\r' | b'\n', ..] => 1,
        _ => 0,
    }
}

/// The length of the line ending just before `at`.
fn newline_len_before(text: &str, at: usize) -> usize {
    let before = &text.as_bytes()[..at];
    match before {
        [.., b'\r', b'\n'] => 2,
        [.., b'\r' | b'\n'] => 1,
        _ => 0,
    }
}

/// The document's own line ending: its first one, or LF.
fn document_newline(text: &str) -> &'static str {
    match text.find(['\n', '\r']) {
        Some(at) if text[at..].starts_with("\r\n") => "\r\n",
        Some(at) if text.as_bytes()[at] == b'\r' => "\r",
        _ => "\n",
    }
}

/// Spaces and tabs at the start of the line holding `at`.
fn indentation_at(text: &str, at: usize) -> &str {
    let start = line_start(text, at);
    let line = &text[start..];
    let width = line.bytes().take_while(|byte| is_space(*byte)).count();
    &line[..width]
}

struct Planner<'a> {
    index: &'a StructureIndex,
    text: &'a str,
}

/// The bytes a row covers, and where its value element starts.
#[derive(Clone, Copy, Debug)]
struct Spans {
    /// The row: from its `<key>` (or value) to the end of its value element.
    start: usize,
    end: usize,
    /// The value element.
    value_start: usize,
}

impl Planner<'_> {
    fn node(&self, id: u32) -> Result<Node, String> {
        self.index
            .nodes
            .get(id as usize)
            .copied()
            .ok_or_else(|| "That row no longer exists; the tree was refreshed".to_owned())
    }

    fn parent(node: &Node) -> Option<u32> {
        (node.parent != NONE).then_some(node.parent)
    }

    fn siblings(&self, node: &Node) -> &[u32] {
        self.index.child_ids(Self::parent(node)).unwrap_or(&[])
    }

    fn position(&self, id: u32) -> u32 {
        self.index.position(id)
    }

    /// Child positions from the top down to `id`.
    fn path(&self, id: u32) -> Vec<u32> {
        let mut path: Vec<u32> = self
            .index
            .ancestry(id)
            .into_iter()
            .map(|step| self.position(step))
            .collect();
        path.shrink_to_fit();
        path
    }

    fn parent_path(&self, node: &Node) -> Vec<u32> {
        Self::parent(node).map_or_else(Vec::new, |parent| self.path(parent))
    }

    fn type_of(node: &Node) -> Result<PlistType, String> {
        PlistType::of(node.kind).ok_or_else(|| "Only property list values can be edited".to_owned())
    }

    fn key_text(&self, node: &Node) -> Option<String> {
        node.key()
            .map(|(start, end)| decode_entities(&self.text[start..end]).0)
    }

    /// Where the `<key>` element ends.
    fn key_element_end(&self, node: &Node) -> Option<usize> {
        let (start, end) = node.key()?;
        if start == end && self.text[..start].ends_with("/>") {
            return Some(start);
        }
        self.text[end..].find('>').map(|found| end + found + 1)
    }

    /// Skips spaces, line endings, comments and processing instructions.
    fn skip_between(&self, mut at: usize) -> usize {
        loop {
            let rest = &self.text[at..];
            let trimmed = rest.trim_start_matches([' ', '\t', '\r', '\n']);
            at += rest.len() - trimmed.len();
            let close = if trimmed.starts_with("<!--") {
                trimmed.find("-->").map(|found| found + 3)
            } else if trimmed.starts_with("<?") {
                trimmed.find("?>").map(|found| found + 2)
            } else {
                None
            };
            match close {
                Some(length) => at += length,
                None => return at,
            }
        }
    }

    fn spans(&self, node: &Node) -> Spans {
        let value_start = self
            .key_element_end(node)
            .map_or(node.start(), |end| self.skip_between(end));
        let mut end = node.end();
        // `<true></true>`: the row's span ends with the start tag.
        if node.kind == RowKind::Boolean && !self.text[value_start..end].ends_with("/>") {
            if let Some(found) = self.text[end..].find('>') {
                end += found + 1;
            }
        }
        Spans {
            start: node.start(),
            end,
            value_start,
        }
    }

    /// The row with the comments that belong to it, without the indentation
    /// before it or the line ending after it.
    fn extent(&self, spans: Spans) -> (usize, usize) {
        let text = self.text;
        let mut end = spans.end;
        loop {
            let rest = &text[end..];
            let gap = rest.bytes().take_while(|byte| is_space(*byte)).count();
            if rest[gap..].starts_with("<!--") {
                if let Some(close) = rest[gap..].find("-->") {
                    end += gap + close + 3;
                    continue;
                }
            }
            break;
        }
        let mut start = spans.start;
        if only_space(&text[line_start(text, start)..start]) {
            loop {
                let here = line_start(text, start);
                if here == 0 {
                    break;
                }
                let previous_end = here - newline_len_before(text, here);
                let previous =
                    text[line_start(text, previous_end)..previous_end].trim_matches([' ', '\t']);
                if previous.is_empty() || !previous.ends_with("-->") {
                    break;
                }
                let Some(open) = text[..previous_end].rfind("<!--") else {
                    break;
                };
                // One comment, standing on its own lines.
                let comment = text[open..previous_end].trim_end_matches([' ', '\t']);
                if !only_space(&text[line_start(text, open)..open])
                    || comment.find("-->") != Some(comment.len() - 3)
                {
                    break;
                }
                start = open;
            }
        }
        (start, end)
    }

    /// Whether the extent has its lines to itself.
    fn whole_lines(&self, (start, end): (usize, usize)) -> bool {
        only_space(&self.text[line_start(self.text, start)..start])
            && only_space(&self.text[end..line_end(self.text, end)])
    }

    /// The text of the extent's lines, ready to remove: whole lines with
    /// their line ending, or the extent and the spaces before it.
    fn removal(&self, extent: (usize, usize)) -> (usize, usize) {
        let text = self.text;
        if self.whole_lines(extent) {
            let end = line_end(text, extent.1);
            (line_start(text, extent.0), end + newline_len(text, end))
        } else {
            let before = text[..extent.0]
                .bytes()
                .rev()
                .take_while(|byte| is_space(*byte))
                .count();
            (extent.0 - before, extent.1)
        }
    }

    /// One indentation step, as the document writes it.
    fn indent_unit(&self) -> String {
        for (id, node) in self.index.nodes.iter().enumerate() {
            let Some(parent) = Self::parent(node) else {
                continue;
            };
            let own = indentation_at(self.text, node.start());
            let above = indentation_at(self.text, self.index.nodes[parent as usize].start());
            if own.len() > above.len() && own.starts_with(above) {
                return own[above.len()..].to_owned();
            }
            if id > 2_000 {
                break;
            }
        }
        "\t".to_owned()
    }

    fn unique_key(&self, siblings: &[u32], wanted: &str, skip: Option<u32>) -> String {
        let taken = |candidate: &str| {
            siblings.iter().any(|id| {
                Some(*id) != skip
                    && self
                        .key_text(&self.index.nodes[*id as usize])
                        .is_some_and(|key| key == candidate)
            })
        };
        if !taken(wanted) {
            return wanted.to_owned();
        }
        // One of these is free: there are only so many siblings.
        (2..=siblings.len() + 2)
            .map(|number| format!("{wanted} {number}"))
            .find(|candidate| !taken(candidate))
            .unwrap_or_else(|| format!("{wanted} {}", siblings.len() + 2))
    }

    fn set_key(&self, id: u32, key: &str) -> Result<EditPlan, String> {
        let node = self.node(id)?;
        let Some((start, end)) = node.key() else {
            return Err("Only a dictionary entry has a key".into());
        };
        let old = self.key_text(&node).unwrap_or_default();
        if old == key {
            return Ok(Self::unchanged(&node));
        }
        if self.siblings(&node).iter().any(|other| {
            *other != id
                && self
                    .key_text(&self.index.nodes[*other as usize])
                    .is_some_and(|other| other == key)
        }) {
            return Err(format!(
                "This dictionary already has the key \u{201c}{key}\u{201d}"
            ));
        }
        let splice = if start == end && self.text[..start].ends_with("/>") {
            TextSplice {
                start: node.start(),
                end: start,
                text: format!(
                    "<key>{}</key>",
                    escape_text(key, document_newline(self.text))?
                ),
            }
        } else {
            TextSplice {
                start,
                end,
                text: escape_text(key, document_newline(self.text))?,
            }
        };
        Ok(EditPlan {
            splices: vec![splice],
            select: Select::Old(node.start()),
            remap: Remap {
                parent: self.parent_path(&node),
                change: Change::Rekey {
                    at: self.position(id),
                    old,
                    new: key.to_owned(),
                },
            },
        })
    }

    fn unchanged(node: &Node) -> EditPlan {
        EditPlan {
            splices: Vec::new(),
            select: Select::Old(node.start()),
            remap: Remap::same(),
        }
    }

    /// The element text for a scalar typed as the tree shows it.
    fn scalar_element(
        kind: PlistType,
        value: &str,
        format: DataFormat,
        newline: &str,
    ) -> Result<String, String> {
        let name = kind.element();
        Ok(match kind {
            PlistType::String => format!("<string>{}</string>", escape_text(value, newline)?),
            PlistType::Boolean => match value.trim().to_ascii_lowercase().as_str() {
                "true" | "yes" => "<true/>".to_owned(),
                "false" | "no" => "<false/>".to_owned(),
                _ => return Err("A Boolean is true or false".into()),
            },
            PlistType::Data => format!("<data>{}</data>", data_base64(value, format)?),
            PlistType::Integer | PlistType::Real | PlistType::Date => {
                let trimmed = value.trim();
                if let Some(problem) = scalar_problem(name, trimmed) {
                    return Err(problem);
                }
                format!("<{name}>{}</{name}>", escape_text(trimmed, newline)?)
            }
            PlistType::Dictionary | PlistType::Array => {
                return Err("A dictionary or an array has no value of its own".into())
            }
        })
    }

    fn set_value(&self, id: u32, value: &str, format: DataFormat) -> Result<EditPlan, String> {
        let node = self.node(id)?;
        let kind = Self::type_of(&node)?;
        // Confirming a value as the row shows it changes nothing, however it is
        // written (CDATA, `&#65;`, `0x1F`, Base64 over several lines). This is
        // checked first, so a value the file already holds is never refused.
        if self.holds(&node, kind, value, format) {
            return Ok(Self::unchanged(&node));
        }
        let element = Self::scalar_element(kind, value, format, document_newline(self.text))?;
        let spans = self.spans(&node);
        if self.text[spans.value_start..spans.end] == element {
            return Ok(Self::unchanged(&node));
        }
        Ok(EditPlan {
            splices: vec![TextSplice {
                start: spans.value_start,
                end: spans.end,
                text: element,
            }],
            select: Select::Old(node.start()),
            remap: Remap::same(),
        })
    }

    /// Whether the row already holds `value`, as the row shows it: the same
    /// text for strings, numbers and dates, the same truth for a Boolean, and
    /// the same bytes for Data.
    fn holds(&self, node: &Node, kind: PlistType, value: &str, format: DataFormat) -> bool {
        let Some((start, end)) = node.value() else {
            // An empty element (`<string/>`, `<data/>`) holds the empty value.
            return match kind {
                PlistType::Data => {
                    decoded_data(value, format).is_some_and(|bytes| bytes.is_empty())
                }
                PlistType::Boolean => false,
                _ => value.is_empty(),
            };
        };
        let raw = &self.text[start..end];
        match kind {
            PlistType::Boolean => {
                let wanted = match value.trim().to_ascii_lowercase().as_str() {
                    "true" | "yes" => true,
                    "false" | "no" => false,
                    _ => return false,
                };
                raw.trim() == if wanted { "true" } else { "false" }
            }
            PlistType::Data => match (
                decoded_data(raw, DataFormat::Base64),
                decoded_data(value, format),
            ) {
                (Some(held), Some(wanted)) => held == wanted,
                _ => false,
            },
            _ => plain_text(raw) == value,
        }
    }

    /// The value as text, to carry over to another type.
    fn content(&self, node: &Node) -> String {
        match node.kind {
            RowKind::Boolean => node
                .value()
                .map(|(start, end)| self.text[start..end].to_owned())
                .unwrap_or_default(),
            RowKind::Data => node
                .value()
                .map(|(start, end)| self.text[start..end].split_whitespace().collect())
                .unwrap_or_default(),
            _ => node
                .value()
                .map(|(start, end)| plain_text(&self.text[start..end]))
                .unwrap_or_default(),
        }
    }

    fn change_type(&self, id: u32, to: PlistType, confirm: bool) -> Result<Planned, String> {
        let node = self.node(id)?;
        let from = Self::type_of(&node)?;
        if from == to {
            return Ok(Planned::Edit(Self::unchanged(&node)));
        }
        let name = self.key_text(&node).map_or_else(
            || "this value".to_owned(),
            |key| format!("\u{201c}{key}\u{201d}"),
        );
        let (element, lost) = if from.is_container() {
            let lost = (node.child_count > 0).then(|| {
                let items = if node.child_count == 1 {
                    "item"
                } else {
                    "items"
                };
                format!(
                    "Changing {name} to {} removes its {} {items}.",
                    to.label(),
                    node.child_count
                )
            });
            (to.default_element().to_owned(), lost)
        } else {
            let content = self.content(&node);
            let fits = (!to.is_container())
                .then(|| {
                    Self::scalar_element(
                        to,
                        &content,
                        DataFormat::Base64,
                        document_newline(self.text),
                    )
                    .ok()
                })
                .flatten();
            if let Some(element) = fits {
                (element, None)
            } else {
                let lost = (!content.trim().is_empty()).then(|| {
                    format!(
                        "Changing {name} to {} replaces its value with {}.",
                        to.label(),
                        describe_default(to)
                    )
                });
                (to.default_element().to_owned(), lost)
            }
        };
        if let Some(question) = lost {
            if !confirm {
                return Ok(Planned::Confirm(question));
            }
        }
        let spans = self.spans(&node);
        Ok(Planned::Edit(EditPlan {
            splices: vec![TextSplice {
                start: spans.value_start,
                end: spans.end,
                text: element,
            }],
            select: Select::Old(node.start()),
            remap: if node.child_count > 0 {
                Remap {
                    parent: self.parent_path(&node),
                    change: Change::Clear {
                        at: self.position(id),
                    },
                }
            } else {
                Remap::same()
            },
        }))
    }

    /// The text of a new value, with its key in a dictionary.
    fn new_value(
        &self,
        in_dictionary: bool,
        siblings: &[u32],
        kind: PlistType,
        key: Option<&str>,
        value: Option<&str>,
        separator: &str,
    ) -> Result<String, String> {
        let element = match value {
            Some(value) if !kind.is_container() => {
                Self::scalar_element(kind, value, DataFormat::Base64, document_newline(self.text))?
            }
            _ => kind.default_element().to_owned(),
        };
        if !in_dictionary {
            return Ok(element);
        }
        let key = match key {
            Some(key) => {
                if siblings.iter().any(|id| {
                    self.key_text(&self.index.nodes[*id as usize]).as_deref() == Some(key)
                }) {
                    return Err(format!(
                        "This dictionary already has the key \u{201c}{key}\u{201d}"
                    ));
                }
                key.to_owned()
            }
            None => self.unique_key(siblings, "New item", None),
        };
        Ok(format!(
            "<key>{}</key>{separator}{element}",
            escape_text(&key, document_newline(self.text))?
        ))
    }

    /// How a dictionary writes the space between a key and its value.
    fn key_separator(&self, entries: &[u32], fallback: &str) -> String {
        entries
            .iter()
            .find_map(|id| {
                let node = &self.index.nodes[*id as usize];
                let key_end = self.key_element_end(node)?;
                let between = &self.text[key_end..self.spans(node).value_start];
                between
                    .bytes()
                    .all(|byte| matches!(byte, b' ' | b'\t' | b'\r' | b'\n'))
                    .then(|| between.to_owned())
            })
            .unwrap_or_else(|| fallback.to_owned())
    }

    /// Inserts `make(separator)` after a row, on a line of its own when the
    /// row has its own lines.
    fn insert_after(
        &self,
        anchor: &Node,
        make: impl FnOnce(&str) -> Result<String, String>,
        siblings: &[u32],
    ) -> Result<(TextSplice, usize), String> {
        let extent = self.extent(self.spans(anchor));
        let newline = document_newline(self.text);
        let (lead, separator_fallback) = if self.whole_lines(extent) {
            let indent = indentation_at(self.text, extent.0);
            (format!("{newline}{indent}"), format!("{newline}{indent}"))
        } else {
            (" ".to_owned(), String::new())
        };
        let separator = self.key_separator(siblings, &separator_fallback);
        let body = make(&separator)?;
        Ok((
            TextSplice {
                start: extent.1,
                end: extent.1,
                text: format!("{lead}{body}"),
            },
            lead.len(),
        ))
    }

    fn add(
        &self,
        id: u32,
        inside: bool,
        kind: PlistType,
        key: Option<&str>,
        value: Option<&str>,
    ) -> Result<EditPlan, String> {
        let node = self.node(id)?;
        Self::type_of(&node)?;
        let (container_id, container) = if inside {
            if !matches!(node.kind, RowKind::Dictionary | RowKind::Array) {
                return Err("Only a dictionary or an array holds other values".into());
            }
            (id, node)
        } else {
            let parent = Self::parent(&node)
                .ok_or("The top value has no neighbors; add inside it instead")?;
            (parent, self.index.nodes[parent as usize])
        };
        let in_dictionary = container.kind == RowKind::Dictionary;
        let children = self.index.child_ids(Some(container_id)).unwrap_or(&[]);
        let parent_path = self.path(container_id);
        // After the row, or after the container's last item.
        let anchor = if inside {
            children.last().copied()
        } else {
            Some(id)
        };
        if let Some(anchor) = anchor {
            let at = self.position(anchor) + 1;
            let (splice, offset) = self.insert_after(
                &self.index.nodes[anchor as usize],
                |separator| self.new_value(in_dictionary, children, kind, key, value, separator),
                children,
            )?;
            return Ok(EditPlan {
                splices: vec![splice],
                select: Select::New { splice: 0, offset },
                remap: Remap {
                    parent: parent_path,
                    change: Change::Insert { at },
                },
            });
        }
        self.add_first(container, parent_path, in_dictionary, kind, key, value)
    }

    /// The first item of an empty dictionary or array.
    fn add_first(
        &self,
        container: Node,
        parent_path: Vec<u32>,
        in_dictionary: bool,
        kind: PlistType,
        key: Option<&str>,
        value: Option<&str>,
    ) -> Result<EditPlan, String> {
        let newline = document_newline(self.text);
        let spans = self.spans(&container);
        let indent = indentation_at(self.text, spans.value_start).to_owned();
        let child_indent = format!("{indent}{}", self.indent_unit());
        let separator = format!("{newline}{child_indent}");
        let body = self.new_value(in_dictionary, &[], kind, key, value, &separator)?;
        let element = &self.text[spans.value_start..spans.end];
        let name = container.kind_element();
        let (splice, offset) = if element.ends_with("/>") {
            let lead = format!("<{name}>{newline}{child_indent}");
            (
                TextSplice {
                    start: spans.value_start,
                    end: spans.end,
                    text: format!("{lead}{body}{newline}{indent}</{name}>"),
                },
                lead.len(),
            )
        } else {
            let open_end = spans.value_start + element.find('>').map_or(0, |at| at + 1);
            let close_start = spans.value_start + element.rfind("</").unwrap_or(element.len());
            let inner = &self.text[open_end..close_start];
            if inner
                .bytes()
                .all(|byte| matches!(byte, b' ' | b'\t' | b'\r' | b'\n'))
            {
                let lead = format!("{newline}{child_indent}");
                (
                    TextSplice {
                        start: open_end,
                        end: close_start,
                        text: format!("{lead}{body}{newline}{indent}"),
                    },
                    lead.len(),
                )
            } else if only_space(&self.text[line_start(self.text, close_start)..close_start]) {
                // A comment before the closing tag stays where it is, above it.
                let at = line_start(self.text, close_start);
                (
                    TextSplice {
                        start: at,
                        end: at,
                        text: format!("{child_indent}{body}{newline}"),
                    },
                    child_indent.len(),
                )
            } else {
                let lead = format!("{newline}{child_indent}");
                (
                    TextSplice {
                        start: close_start,
                        end: close_start,
                        text: format!("{lead}{body}{newline}{indent}"),
                    },
                    lead.len(),
                )
            }
        };
        Ok(EditPlan {
            splices: vec![splice],
            select: Select::New { splice: 0, offset },
            remap: Remap {
                parent: parent_path,
                change: Change::Insert { at: 0 },
            },
        })
    }

    fn delete(&self, id: u32) -> Result<EditPlan, String> {
        let node = self.node(id)?;
        Self::type_of(&node)?;
        if Self::parent(&node).is_none() {
            return Err("The top value can't be deleted".into());
        }
        let (start, end) = self.removal(self.extent(self.spans(&node)));
        let siblings = self.siblings(&node);
        let at = self.position(id);
        let next = siblings
            .get(at as usize + 1)
            .or_else(|| {
                at.checked_sub(1)
                    .and_then(|before| siblings.get(before as usize))
            })
            .map_or(node.parent, |sibling| *sibling);
        Ok(EditPlan {
            splices: vec![TextSplice {
                start,
                end,
                text: String::new(),
            }],
            select: Select::Old(self.index.nodes[next as usize].start()),
            remap: Remap {
                parent: self.parent_path(&node),
                change: Change::Remove { at },
            },
        })
    }

    fn duplicate(&self, id: u32) -> Result<EditPlan, String> {
        let node = self.node(id)?;
        Self::type_of(&node)?;
        if Self::parent(&node).is_none() {
            return Err("The top value can't be duplicated; it has no neighbors".into());
        }
        let spans = self.spans(&node);
        let mut copy = self.text[spans.start..spans.end].to_owned();
        if let (Some((key_start, key_end)), Some(key)) = (node.key(), self.key_text(&node)) {
            let siblings = self.siblings(&node);
            let new_key = escape(&self.unique_key(siblings, &format!("{key} copy"), None));
            if key_start == key_end && self.text[..key_start].ends_with("/>") {
                let element_end = key_start - spans.start;
                copy.replace_range(..element_end, &format!("<key>{new_key}</key>"));
            } else {
                copy.replace_range(key_start - spans.start..key_end - spans.start, &new_key);
            }
        }
        let (splice, offset) = self.insert_after(&node, |_| Ok(copy), &[])?;
        Ok(EditPlan {
            splices: vec![splice],
            select: Select::New { splice: 0, offset },
            remap: Remap {
                parent: self.parent_path(&node),
                change: Change::Insert {
                    at: self.position(id) + 1,
                },
            },
        })
    }

    fn move_row(&self, id: u32, direction: Direction) -> Result<EditPlan, String> {
        let node = self.node(id)?;
        Self::type_of(&node)?;
        if Self::parent(&node).is_none() {
            return Err("The top value can't be moved".into());
        }
        let siblings = self.siblings(&node);
        let at = self.position(id) as usize;
        let other = match direction {
            Direction::Up => at.checked_sub(1).ok_or("This is already the first item")?,
            Direction::Down => {
                if at + 1 >= siblings.len() {
                    return Err("This is already the last item".into());
                }
                at + 1
            }
        };
        let (first, second) = if other < at { (other, at) } else { (at, other) };
        let first_node = self.index.nodes[siblings[first] as usize];
        let second_node = self.index.nodes[siblings[second] as usize];
        let first_extent = self.extent(self.spans(&first_node));
        let second_extent = self.extent(self.spans(&second_node));
        let first_text = &self.text[first_extent.0..first_extent.1];
        let second_text = &self.text[second_extent.0..second_extent.1];
        // The moved row lands in the other row's place.
        let select = if direction == Direction::Up {
            Select::New {
                splice: 0,
                offset: node.start() - second_extent.0,
            }
        } else {
            Select::New {
                splice: 1,
                offset: node.start() - first_extent.0,
            }
        };
        Ok(EditPlan {
            splices: vec![
                TextSplice {
                    start: first_extent.0,
                    end: first_extent.1,
                    text: second_text.to_owned(),
                },
                TextSplice {
                    start: second_extent.0,
                    end: second_extent.1,
                    text: first_text.to_owned(),
                },
            ],
            select,
            remap: Remap {
                parent: self.parent_path(&node),
                change: Change::Move {
                    from: super::narrow(at),
                    to: super::narrow(other),
                },
            },
        })
    }
}

impl Node {
    const fn kind_element(&self) -> &'static str {
        match self.kind {
            RowKind::Dictionary => "dict",
            _ => "array",
        }
    }
}

fn describe_default(kind: PlistType) -> &'static str {
    match kind {
        PlistType::String => "an empty string",
        PlistType::Integer | PlistType::Real => "0",
        PlistType::Boolean => "false",
        PlistType::Date => "2001-01-01T00:00:00Z",
        PlistType::Data => "empty data",
        PlistType::Dictionary => "an empty dictionary",
        PlistType::Array => "an empty array",
    }
}

/// Data typed as Base64 or hex, as the Base64 a property list stores.
/// The bytes Data text stands for, or `None` when it is not valid.
fn decoded_data(value: &str, format: DataFormat) -> Option<Vec<u8>> {
    let base64 = data_base64(value, format).ok()?;
    base64::Engine::decode(&base64::engine::general_purpose::STANDARD, base64).ok()
}

fn data_base64(value: &str, format: DataFormat) -> Result<String, String> {
    let compact: String = value.chars().filter(|c| !c.is_whitespace()).collect();
    let engine = base64::engine::general_purpose::STANDARD;
    match format {
        DataFormat::Base64 => engine
            .decode(&compact)
            .map(|_| compact)
            .map_err(|_| "Data must be Base64 text, such as SGVsbG8=".to_owned()),
        DataFormat::Hex => {
            let digits = compact
                .strip_prefix("0x")
                .or_else(|| compact.strip_prefix("0X"))
                .unwrap_or(&compact);
            if digits.len() % 2 != 0 || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                return Err("Hex data needs pairs of digits 0-9 and A-F, such as 48 65 6C".into());
            }
            let bytes = (0..digits.len())
                .step_by(2)
                .map(|at| u8::from_str_radix(&digits[at..at + 2], 16).unwrap_or(0))
                .collect::<Vec<_>>();
            Ok(engine.encode(bytes))
        }
    }
}
