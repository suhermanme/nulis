//! The structure tree: a bounded, flat index of a property list or an XML
//! document, derived from its text at one revision (ADR-0027).
//!
//! The index never owns the document. Rows name byte spans in the decoded
//! text the index was built from; the editor converts them to document bytes
//! and checks the revision on every request. Building walks the tokens with
//! explicit stacks, so deep nesting cannot overflow the call stack.

pub(crate) mod bplist;
pub mod edit;
mod plist;
mod xml;

use crate::format_tools::ToolError;
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;

/// The most rows one index holds.
pub(crate) const MAX_ROWS: usize = 1_000_000;
/// The deepest nesting the index accepts.
pub(crate) const MAX_DEPTH: usize = 1_000;
/// The most children one page returns.
pub(crate) const MAX_PAGE_ROWS: usize = 500;
/// The most matches a filter returns.
pub(crate) const MAX_FILTER_MATCHES: usize = 2_000;
/// The most characters of a value a row shows. A longer value is cut there
/// and marked `value_truncated`; the interface adds the ellipsis.
const MAX_SHOWN_CHARS: usize = 200;
/// The most characters of one value the filter looks at.
const MAX_FILTER_SCAN_CHARS: usize = 4_096;
const NONE: u32 = u32::MAX;

/// Which tree a document gets.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum StructureKind {
    Plist,
    Xml,
    /// A binary property list (`bplist00`): read-only, and its index's text
    /// holds the keys and values as shown, not the document.
    Bplist,
}

/// What a row is.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RowKind {
    Dictionary,
    Array,
    String,
    Integer,
    Real,
    Boolean,
    Date,
    Data,
    /// A UID, as `NSKeyedArchiver` writes object references (binary plists).
    Uid,
    /// A null object (binary plists).
    Null,
    Element,
    Attribute,
    Text,
    Comment,
    CData,
    Instruction,
    Doctype,
}

/// A row as the builders describe it, with offsets in the text.
/// `Builder::push` stores it as a compact `Node`.
#[derive(Clone, Copy, Debug)]
struct Draft {
    kind: RowKind,
    parent: u32,
    depth: u16,
    /// The whole row (a dictionary entry runs from its key to the end of its value).
    start: usize,
    end: usize,
    /// A plist key's text, an element's or attribute's name, or an
    /// instruction's target.
    key: Option<(usize, usize)>,
    /// A scalar's content, an attribute's value inside its quotes, an
    /// element's text when it holds nothing else, or a comment's body.
    value: Option<(usize, usize)>,
    /// Mixed content, or text with an entity Nulis does not expand.
    read_only: bool,
    /// `xml:space="preserve"` applies.
    preserve: bool,
}

/// Where something is in the indexed text. Offsets are `u32`: the text is at
/// most 8 MiB as bytes (a little more once decoded), far below `u32::MAX`,
/// and every conversion is checked.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Span {
    start: u32,
    end: u32,
}

impl Span {
    fn new((start, end): (usize, usize)) -> Result<Self, Unavailable> {
        let narrow = |offset: usize| {
            u32::try_from(offset).map_err(|_| {
                Unavailable::Limit(format!(
                    "Tree shows documents of up to {} MiB",
                    crate::editor::MAX_TOOL_BYTES / (1024 * 1024)
                ))
            })
        };
        Ok(Self {
            start: narrow(start)?,
            end: narrow(end)?,
        })
    }

    const fn pair(self) -> (usize, usize) {
        (self.start as usize, self.end as usize)
    }
}

/// One row of the index: 52 bytes, so a million rows stay near 50 MB.
#[derive(Clone, Copy, Debug)]
struct Node {
    kind: RowKind,
    read_only: bool,
    preserve: bool,
    depth: u16,
    parent: u32,
    /// Children, as a range of `StructureIndex::children`.
    first_child: u32,
    child_count: u32,
    /// The whole row (a dictionary entry runs from its key to the end of its value).
    span: Span,
    key: Option<Span>,
    value: Option<Span>,
}

impl Node {
    const fn start(&self) -> usize {
        self.span.start as usize
    }

    const fn end(&self) -> usize {
        self.span.end as usize
    }

    fn key(&self) -> Option<(usize, usize)> {
        self.key.map(Span::pair)
    }

    fn value(&self) -> Option<(usize, usize)> {
        self.value.map(Span::pair)
    }
}

/// A row as the interface receives it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StructureRow {
    /// The row's number in this revision's index.
    pub id: u32,
    pub kind: RowKind,
    pub depth: u16,
    /// The position among its parent's children.
    pub index: u32,
    pub child_count: u32,
    /// The plist key, or the element, attribute, or instruction name, as written.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// The value for display: entities decoded, shortened when long.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// The value was shortened for display.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub value_truncated: bool,
    /// Tree cannot edit this row (mixed content, an unexpanded entity, a comment).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub read_only: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub preserve: bool,
    /// Offsets in the decoded text; the editor turns them into document bytes.
    #[serde(skip)]
    pub start: usize,
    #[serde(skip)]
    pub end: usize,
}

/// One step from a row to a child, kept by the interface to find an
/// expanded or selected row again after the text changes.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PathStep {
    /// The child's position.
    pub index: u32,
    /// A dictionary entry's key; it is matched before the position.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// An element's name, which must still match.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// How many children the parent had; a position is trusted only when it is the same.
    pub siblings: u32,
}

/// A structure index for one revision of one document.
#[derive(Debug)]
pub(crate) struct StructureIndex {
    pub(crate) kind: StructureKind,
    pub(crate) text: String,
    nodes: Vec<Node>,
    children: Vec<u32>,
    /// Rows at the top of the tree.
    roots: Vec<u32>,
}

/// Why a document has no tree.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Unavailable {
    /// The text is not a well-formed document (or not a valid property list).
    Problem(ToolError),
    /// Over a limit; the message names it.
    Limit(String),
}

impl From<ToolError> for Unavailable {
    fn from(error: ToolError) -> Self {
        Self::Problem(error)
    }
}

/// Collects nodes in document order; children are linked afterwards.
struct Builder {
    nodes: Vec<Node>,
}

impl Builder {
    fn new() -> Self {
        Self { nodes: Vec::new() }
    }

    fn push(&mut self, draft: Draft) -> Result<u32, Unavailable> {
        if self.nodes.len() >= MAX_ROWS {
            return Err(Unavailable::Limit(format!(
                "Tree shows documents of up to {} rows",
                group(MAX_ROWS)
            )));
        }
        if usize::from(draft.depth) > MAX_DEPTH {
            return Err(Unavailable::Limit(format!(
                "Tree shows documents nested up to {} levels deep",
                group(MAX_DEPTH)
            )));
        }
        let node = Node {
            kind: draft.kind,
            read_only: draft.read_only,
            preserve: draft.preserve,
            depth: draft.depth,
            parent: draft.parent,
            first_child: NONE,
            child_count: 0,
            span: Span::new((draft.start, draft.end))?,
            key: draft.key.map(Span::new).transpose()?,
            value: draft.value.map(Span::new).transpose()?,
        };
        let id = u32::try_from(self.nodes.len()).map_err(|_| {
            Unavailable::Limit(format!(
                "Tree shows documents of up to {} rows",
                group(MAX_ROWS)
            ))
        })?;
        self.nodes.push(node);
        Ok(id)
    }

    /// Moves a container's end to its closing tag, once that is read.
    fn set_end(&mut self, id: u32, end: usize) -> Result<(), Unavailable> {
        let start = self.nodes[id as usize].start();
        self.nodes[id as usize].span = Span::new((start, end))?;
        Ok(())
    }

    /// Links every node under its parent, keeping document order.
    fn finish(mut self, kind: StructureKind, text: String) -> StructureIndex {
        let mut counts = vec![0_u32; self.nodes.len()];
        let mut roots = Vec::new();
        for (id, node) in self.nodes.iter().enumerate() {
            if node.parent == NONE {
                roots.push(narrow(id));
            } else {
                counts[node.parent as usize] += 1;
            }
        }
        let mut next = 0_u32;
        for (node, count) in self.nodes.iter_mut().zip(&counts) {
            node.first_child = next;
            node.child_count = *count;
            next += count;
        }
        let mut filled = vec![0_u32; self.nodes.len()];
        let mut children = vec![0_u32; next as usize];
        for id in 0..self.nodes.len() {
            let parent = self.nodes[id].parent;
            if parent != NONE {
                let slot = self.nodes[parent as usize].first_child + filled[parent as usize];
                children[slot as usize] = narrow(id);
                filled[parent as usize] += 1;
            }
        }
        // The index lives as long as its revision: give back what growing left over.
        self.nodes.shrink_to_fit();
        roots.shrink_to_fit();
        StructureIndex {
            kind,
            text,
            nodes: self.nodes,
            children,
            roots,
        }
    }
}

fn group(value: usize) -> String {
    let digits = value.to_string();
    let mut out = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

impl StructureIndex {
    /// Builds the index for decoded text (not for a binary property list).
    pub(crate) fn build(kind: StructureKind, text: String) -> Result<Self, Unavailable> {
        let builder = match kind {
            StructureKind::Plist => plist::build(&text)?,
            StructureKind::Xml => xml::build(&text)?,
            StructureKind::Bplist => {
                return Self::build_binary(text.as_bytes());
            }
        };
        Ok(builder.finish(kind, text))
    }

    /// Builds the index for a binary property list's bytes. Row spans are
    /// document bytes; keys and values point into a text made from the file.
    pub(crate) fn build_binary(bytes: &[u8]) -> Result<Self, Unavailable> {
        let (builder, text) = bplist::build(bytes)?;
        Ok(builder.finish(StructureKind::Bplist, text))
    }

    /// A key or value as written in the index's text, read: entities decoded
    /// in a property list's XML, as is in a binary property list's text.
    fn readable(&self, (start, end): (usize, usize)) -> String {
        match self.kind {
            StructureKind::Bplist => self.text[start..end].to_owned(),
            _ => decode_entities(&self.text[start..end]).0,
        }
    }

    pub(crate) fn row_count(&self) -> usize {
        self.nodes.len()
    }

    /// Bytes held by the index's own tables (the text not included).
    #[cfg(test)]
    pub(crate) fn table_bytes(&self) -> usize {
        self.nodes.capacity() * std::mem::size_of::<Node>()
            + (self.children.capacity() + self.roots.capacity()) * std::mem::size_of::<u32>()
    }

    fn child_ids(&self, parent: Option<u32>) -> Option<&[u32]> {
        match parent {
            None => Some(&self.roots),
            Some(id) => {
                let node = self.nodes.get(id as usize)?;
                let start = node.first_child as usize;
                self.children.get(start..start + node.child_count as usize)
            }
        }
    }

    /// One page of a row's children (`None`: the top rows), and how many there are.
    pub(crate) fn page(
        &self,
        parent: Option<u32>,
        offset: usize,
        limit: usize,
    ) -> Option<(Vec<StructureRow>, usize)> {
        let ids = self.child_ids(parent)?;
        let limit = limit.clamp(1, MAX_PAGE_ROWS);
        let rows = ids
            .iter()
            .enumerate()
            .skip(offset)
            .take(limit)
            .map(|(index, id)| self.row(*id, narrow(index)))
            .collect();
        Some((rows, ids.len()))
    }

    fn position(&self, id: u32) -> u32 {
        let parent = self.nodes[id as usize].parent;
        let ids = self
            .child_ids((parent != NONE).then_some(parent))
            .unwrap_or(&[]);
        narrow(ids.iter().position(|child| *child == id).unwrap_or(0))
    }

    /// A row by ID, for the interface.
    pub(crate) fn row_by_id(&self, id: u32) -> Option<StructureRow> {
        ((id as usize) < self.nodes.len()).then(|| self.row(id, self.position(id)))
    }

    fn row(&self, id: u32, index: u32) -> StructureRow {
        let node = self.nodes[id as usize];
        let key = node.key().map(|(start, end)| match node.kind {
            // A plist key shows decoded, like any text.
            RowKind::Dictionary
            | RowKind::Array
            | RowKind::String
            | RowKind::Integer
            | RowKind::Real
            | RowKind::Boolean
            | RowKind::Date
            | RowKind::Data
                if self.kind != StructureKind::Xml =>
            {
                self.readable((start, end))
            }
            _ => self.text[start..end].to_owned(),
        });
        let (value, value_truncated) = match self.value_text(&node) {
            Some(full) => {
                let mut chars = full.chars();
                let shown: String = chars.by_ref().take(MAX_SHOWN_CHARS).collect();
                let cut = chars.next().is_some();
                (Some(shown), cut)
            }
            None => (None, false),
        };
        StructureRow {
            id,
            kind: node.kind,
            depth: node.depth,
            index,
            child_count: node.child_count,
            key,
            value,
            value_truncated,
            read_only: node.read_only,
            preserve: node.preserve,
            start: node.start(),
            end: node.end(),
        }
    }

    /// The value as the tree shows it, before shortening.
    fn value_text(&self, node: &Node) -> Option<String> {
        let (start, end) = node.value()?;
        let raw = &self.text[start..end];
        if self.kind == StructureKind::Bplist {
            return Some(raw.to_owned());
        }
        Some(match node.kind {
            RowKind::Comment | RowKind::CData | RowKind::Instruction | RowKind::Doctype => {
                raw.to_owned()
            }
            RowKind::Data => raw.split_whitespace().collect(),
            // As an XML parser reads it: each tab or line break is a space.
            RowKind::Attribute => read_units(raw, 0, true).map_or_else(
                || plain_text(raw),
                |units| units.iter().map(|unit| unit.character).collect(),
            ),
            // Trimmed of XML's own spaces only (not, say, a no-break space).
            RowKind::Element | RowKind::Text if !node.preserve => {
                decode_entities(raw.trim_matches(XML_SPACES)).0
            }
            _ => plain_text(raw),
        })
    }

    /// A row's whole value, as Copy Value copies it, at most `limit` bytes.
    pub(crate) fn full_value(&self, id: u32, limit: usize) -> Option<Result<String, usize>> {
        let node = self.nodes.get(id as usize)?;
        let value = self.value_text(node)?;
        Some(if value.len() > limit {
            Err(value.len())
        } else {
            Ok(value)
        })
    }

    /// Where a row is, written the usual way for its kind: a JSON Pointer
    /// for a property list (`/List/1/Name`), an `XPath` for XML
    /// (`/page/title[2]/@lang`).
    pub(crate) fn path_text(&self, id: u32) -> Option<String> {
        if id as usize >= self.nodes.len() {
            return None;
        }
        let mut out = String::new();
        for step in self.ancestry(id) {
            let node = self.nodes[step as usize];
            let parent = (node.parent != NONE).then_some(node.parent);
            match self.kind {
                StructureKind::Plist | StructureKind::Bplist => {
                    // The top value is the document itself: "/" alone names it.
                    let Some(parent) = parent else { continue };
                    out.push('/');
                    if self.nodes[parent as usize].kind == RowKind::Dictionary {
                        let key = node
                            .key()
                            .map_or_else(String::new, |range| self.readable(range));
                        out.push_str(&key.replace('~', "~0").replace('/', "~1"));
                    } else {
                        out.push_str(&self.position(step).to_string());
                    }
                }
                StructureKind::Xml => {
                    out.push('/');
                    let name =
                        |node: &Node| node.key().map_or("", |(start, end)| &self.text[start..end]);
                    let siblings = self.child_ids(parent).unwrap_or(&[]);
                    let same = |kind: RowKind, wanted: &str| {
                        siblings
                            .iter()
                            .map(|sibling| self.nodes[*sibling as usize])
                            .filter(|sibling| {
                                sibling.kind == kind
                                    && (kind != RowKind::Element || name(sibling) == wanted)
                            })
                            .count()
                    };
                    let nth = |kind: RowKind, wanted: &str| {
                        siblings
                            .iter()
                            .take_while(|sibling| **sibling != step)
                            .map(|sibling| self.nodes[*sibling as usize])
                            .filter(|sibling| {
                                sibling.kind == kind
                                    && (kind != RowKind::Element || name(sibling) == wanted)
                            })
                            .count()
                            + 1
                    };
                    let (label, kind) = match node.kind {
                        RowKind::Element => (name(&node).to_owned(), RowKind::Element),
                        RowKind::Attribute => {
                            out.push('@');
                            out.push_str(name(&node));
                            continue;
                        }
                        RowKind::Comment => ("comment()".to_owned(), RowKind::Comment),
                        RowKind::Instruction => (
                            format!("processing-instruction('{}')", name(&node)),
                            RowKind::Instruction,
                        ),
                        RowKind::Doctype => ("doctype()".to_owned(), RowKind::Doctype),
                        // CDATA and text read as text nodes.
                        _ => ("text()".to_owned(), node.kind),
                    };
                    out.push_str(&label);
                    let wanted = name(&node).to_owned();
                    if same(kind, &wanted) > 1 {
                        let _ = write!(out, "[{}]", nth(kind, &wanted));
                    }
                }
            }
        }
        if out.is_empty() {
            out.push('/');
        }
        Some(out)
    }

    /// The innermost row whose span contains `offset` (a text offset). A
    /// binary property list's objects are not nested in the file, so no
    /// row is found by offset there.
    pub(crate) fn locate(&self, offset: usize) -> Option<u32> {
        if self.kind == StructureKind::Bplist {
            return None;
        }
        let mut found = None;
        let mut level: &[u32] = &self.roots;
        loop {
            // Children are in document order and do not overlap.
            let candidate = level.partition_point(|id| self.nodes[*id as usize].start() <= offset);
            let Some(id) = candidate.checked_sub(1).map(|at| level[at]) else {
                return found;
            };
            let node = self.nodes[id as usize];
            if offset >= node.end() && !(offset == node.end() && node.start() == node.end()) {
                return found;
            }
            found = Some(id);
            level = self.child_ids(Some(id)).unwrap_or(&[]);
        }
    }

    /// The IDs from the top down to `id`, `id` included.
    pub(crate) fn ancestry(&self, id: u32) -> Vec<u32> {
        let mut chain = Vec::new();
        let mut current = id;
        while current != NONE && (current as usize) < self.nodes.len() {
            chain.push(current);
            current = self.nodes[current as usize].parent;
        }
        chain.reverse();
        chain
    }

    /// The steps from the top to `id`, for finding it again after an edit.
    /// (The interface builds the same steps from the rows it has.)
    #[cfg(test)]
    pub(crate) fn path(&self, id: u32) -> Vec<PathStep> {
        self.ancestry(id)
            .into_iter()
            .map(|step| {
                let node = self.nodes[step as usize];
                let parent = (node.parent != NONE).then_some(node.parent);
                let siblings = narrow(self.child_ids(parent).map_or(0, <[u32]>::len));
                let index = self.position(step);
                let named = |range: Option<(usize, usize)>| {
                    range.map(|(start, end)| self.text[start..end].to_owned())
                };
                let in_dictionary = parent
                    .is_some_and(|parent| self.nodes[parent as usize].kind == RowKind::Dictionary);
                PathStep {
                    index,
                    key: if in_dictionary {
                        node.key().map(|range| self.readable(range))
                    } else {
                        None
                    },
                    name: if matches!(node.kind, RowKind::Element | RowKind::Attribute) {
                        named(node.key())
                    } else {
                        None
                    },
                    siblings,
                }
            })
            .collect()
    }

    /// Finds a row from steps taken in another revision. A dictionary entry
    /// is found by its key; anything else by its position, trusted only when
    /// its parent has as many children as before and its name still matches.
    /// `None` when any step is uncertain.
    pub(crate) fn resolve(&self, steps: &[PathStep]) -> Option<u32> {
        let mut parent = None;
        let mut found = None;
        for step in steps {
            let ids = self.child_ids(parent)?;
            let id = if let Some(key) = &step.key {
                let mut matches = ids.iter().filter(|id| {
                    self.nodes[**id as usize]
                        .key()
                        .is_some_and(|range| self.readable(range) == *key)
                });
                let first = *matches.next()?;
                if matches.next().is_some() {
                    return None;
                }
                first
            } else {
                if narrow(ids.len()) != step.siblings {
                    return None;
                }
                let id = *ids.get(step.index as usize)?;
                if let Some(name) = &step.name {
                    let node = self.nodes[id as usize];
                    if node.key().map(|(start, end)| &self.text[start..end]) != Some(name.as_str())
                    {
                        return None;
                    }
                }
                id
            };
            found = Some(id);
            parent = Some(id);
        }
        found
    }

    /// Rows whose key, name, or value contains `query` (case ignored), with
    /// their ancestors, in document order. Returns the rows, the IDs that
    /// matched, and whether the matches were cut off.
    pub(crate) fn filter(&self, query: &str) -> (Vec<StructureRow>, Vec<u32>, bool) {
        let needle = query.trim().to_lowercase();
        if needle.is_empty() {
            return (Vec::new(), Vec::new(), false);
        }
        let mut keep = vec![false; self.nodes.len()];
        let mut matched = Vec::new();
        let mut truncated = false;
        for (id, node) in self.nodes.iter().enumerate() {
            let hit = |range: Option<(usize, usize)>| {
                range.is_some_and(|(start, end)| {
                    let text: String = self.text[start..end]
                        .chars()
                        .take(MAX_FILTER_SCAN_CHARS)
                        .collect();
                    let text = if self.kind == StructureKind::Bplist {
                        text
                    } else {
                        decode_entities(&text).0
                    };
                    text.to_lowercase().contains(&needle)
                })
            };
            if hit(node.key()) || hit(node.value()) {
                if matched.len() == MAX_FILTER_MATCHES {
                    truncated = true;
                    break;
                }
                matched.push(narrow(id));
                let mut current = narrow(id);
                while current != NONE && !keep[current as usize] {
                    keep[current as usize] = true;
                    current = self.nodes[current as usize].parent;
                }
            }
        }
        // Pre-order over kept rows, with an explicit stack.
        let mut rows = Vec::new();
        let mut stack: Vec<(u32, u32)> = self
            .roots
            .iter()
            .enumerate()
            .rev()
            .map(|(index, id)| (*id, narrow(index)))
            .collect();
        while let Some((id, index)) = stack.pop() {
            if !keep[id as usize] {
                continue;
            }
            rows.push(self.row(id, index));
            if let Some(children) = self.child_ids(Some(id)) {
                for (position, child) in children.iter().enumerate().rev() {
                    if keep[*child as usize] {
                        stack.push((*child, narrow(position)));
                    }
                }
            }
        }
        (rows, matched, truncated)
    }
}

/// A row id or count as stored. The builder stops at `MAX_ROWS`, far below
/// `u32::MAX`, so this never saturates for a tree that was built.
fn narrow(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

/// Line endings as XML parsers read them: CRLF and a lone CR become LF.
/// A CR written as `&#13;` is a reference, so it survives this.
pub(crate) fn normalize_line_ends(raw: &str) -> std::borrow::Cow<'_, str> {
    if raw.contains('\r') {
        std::borrow::Cow::Owned(raw.replace("\r\n", "\n").replace('\r', "\n"))
    } else {
        std::borrow::Cow::Borrowed(raw)
    }
}

/// Decodes the predefined and numeric entities, after reading line endings
/// as XML does. A reference to any other entity is left as written, and the
/// second value is true when one was.
pub(crate) fn decode_entities(raw: &str) -> (String, bool) {
    let raw = normalize_line_ends(raw);
    if !raw.contains('&') {
        return (raw.into_owned(), false);
    }
    let mut out = String::with_capacity(raw.len());
    let mut custom = false;
    let mut rest: &str = &raw;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        let after = &rest[at..];
        let Some(close) = after.find(';') else {
            out.push_str(after);
            return (out, custom);
        };
        let body = &after[1..close];
        let decoded = match body {
            "lt" => Some('<'),
            "gt" => Some('>'),
            "amp" => Some('&'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => body
                .strip_prefix("#x")
                .or_else(|| body.strip_prefix("#X"))
                .and_then(|hex| u32::from_str_radix(hex, 16).ok())
                .or_else(|| body.strip_prefix('#').and_then(|dec| dec.parse().ok()))
                .and_then(char::from_u32),
        };
        if let Some(character) = decoded {
            out.push(character);
        } else {
            custom = true;
            out.push_str(&after[..=close]);
        }
        rest = &after[close + 1..];
    }
    out.push_str(rest);
    (out, custom)
}

/// Text content as it reads: entities decoded, CDATA sections unwrapped.
pub(crate) fn plain_text(raw: &str) -> String {
    let mut out = String::new();
    let mut rest = raw;
    while let Some(at) = rest.find("<![CDATA[") {
        out.push_str(&decode_entities(&rest[..at]).0);
        let inside = &rest[at + 9..];
        let end = inside.find("]]>").unwrap_or(inside.len());
        out.push_str(&normalize_line_ends(&inside[..end]));
        rest = inside.get(end + 3..).unwrap_or("");
    }
    out.push_str(&decode_entities(rest).0);
    out
}

/// The characters XML counts as white space.
pub(crate) const XML_SPACES: [char; 4] = [' ', '\t', '\r', '\n'];

/// One character of a value as an XML parser reads it, and the text it is
/// written as (offsets in the indexed text).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Unit {
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) character: char,
}

/// The character a reference's body (`amp`, `#x41`) names, if Nulis knows it.
fn reference_char(body: &str) -> Option<char> {
    match body {
        "lt" => Some('<'),
        "gt" => Some('>'),
        "amp" => Some('&'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        _ => {
            let number = body.strip_prefix('#')?;
            let code = match number.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => number.parse().ok()?,
            };
            char::from_u32(code)
        }
    }
}

/// Reads the raw text of a value that starts at `offset`, one character
/// at a time: references decoded and line endings read as LF, as XML does;
/// in an attribute, each tab or line break is read as a space. None when
/// it refers to an entity Nulis does not expand.
pub(crate) fn read_units(raw: &str, offset: usize, attribute: bool) -> Option<Vec<Unit>> {
    let mut units = Vec::with_capacity(raw.len());
    let mut at = 0;
    while let Some(character) = raw[at..].chars().next() {
        let (length, read) = match character {
            '&' => {
                let close = raw[at..].find(';')?;
                (close + 1, reference_char(&raw[at + 1..at + close])?)
            }
            '\r' => (
                if raw[at + 1..].starts_with('\n') {
                    2
                } else {
                    1
                },
                if attribute { ' ' } else { '\n' },
            ),
            '\n' | '\t' if attribute => (1, ' '),
            other => (other.len_utf8(), other),
        };
        units.push(Unit {
            start: offset + at,
            end: offset + at + length,
            character: read,
        });
        at += length;
    }
    Some(units)
}

/// Whether text refers to an entity Nulis does not expand.
pub(crate) fn has_custom_entity(raw: &str) -> bool {
    raw.contains('&') && decode_entities(raw).1
}

#[cfg(test)]
mod tests;
