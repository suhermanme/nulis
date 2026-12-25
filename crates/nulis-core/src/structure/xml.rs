//! Rows for XML: elements with their attributes and simple text, plus
//! read-only rows for comments, CDATA, processing instructions, the DOCTYPE,
//! and the text pieces of mixed content.

use super::{has_custom_entity, Builder, Draft, RowKind, Unavailable, NONE};
use crate::format_tools::{tokenize_xml, XmlKind, XmlToken};

/// What an element directly contains, decided before its rows are made.
#[derive(Clone, Copy, Default)]
struct Content {
    elements: bool,
    /// Comments, CDATA, or processing instructions.
    other: bool,
    text: bool,
}

fn blank(text: &str, token: &XmlToken<'_>) -> bool {
    text[token.start..token.end].trim().is_empty()
}

/// Attributes of a start tag, as (name, value inside its quotes, `xml:space` value).
fn attributes(text: &str, tag: &XmlToken<'_>) -> Vec<((usize, usize), (usize, usize))> {
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    let mut at = tag.start + 1 + tag.name.len();
    let end = tag.end;
    loop {
        while at < end && bytes[at].is_ascii_whitespace() {
            at += 1;
        }
        if at >= end || matches!(bytes[at], b'/' | b'>') {
            return found;
        }
        let name_start = at;
        while at < end
            && !bytes[at].is_ascii_whitespace()
            && !matches!(bytes[at], b'=' | b'/' | b'>')
        {
            at += 1;
        }
        let name_end = at;
        while at < end && bytes[at].is_ascii_whitespace() {
            at += 1;
        }
        if at >= end || bytes[at] != b'=' {
            return found;
        }
        at += 1;
        while at < end && bytes[at].is_ascii_whitespace() {
            at += 1;
        }
        let Some(quote) = bytes
            .get(at)
            .copied()
            .filter(|byte| matches!(byte, b'"' | b'\''))
        else {
            return found;
        };
        let value_start = at + 1;
        let Some(length) = bytes[value_start..end]
            .iter()
            .position(|byte| *byte == quote)
        else {
            return found;
        };
        found.push(((name_start, name_end), (value_start, value_start + length)));
        at = value_start + length + 1;
    }
}

#[allow(clippy::too_many_lines)] // One pass that names every kind of row.
pub(super) fn build(text: &str) -> Result<Builder, Unavailable> {
    let tokens = tokenize_xml(text)?;
    // What each start tag's element directly holds, and the end tag that closes it.
    let mut content = vec![Content::default(); tokens.len()];
    let mut partner = vec![0_usize; tokens.len()];
    let mut stack: Vec<usize> = Vec::new();
    for (index, token) in tokens.iter().enumerate() {
        if let Some(parent) = stack.last().copied() {
            match token.kind {
                XmlKind::Open | XmlKind::SelfClosing => content[parent].elements = true,
                XmlKind::Comment | XmlKind::CData | XmlKind::Instruction => {
                    content[parent].other = true;
                }
                XmlKind::Text if !blank(text, token) => content[parent].text = true,
                _ => {}
            }
        }
        match token.kind {
            XmlKind::Open => stack.push(index),
            XmlKind::Close => {
                if let Some(open) = stack.pop() {
                    partner[open] = index;
                }
            }
            _ => {}
        }
    }

    let mut builder = Builder::new();
    // Open elements: (row, holds only text, `xml:space="preserve"` applies).
    let mut open: Vec<(u32, bool, bool)> = Vec::new();
    for (index, token) in tokens.iter().enumerate() {
        let (parent, simple_parent, preserve) =
            open.last().copied().unwrap_or((NONE, false, false));
        let depth = u16::try_from(open.len()).unwrap_or(u16::MAX);
        let leaf = |kind, key, value| Draft {
            kind,
            parent,
            depth,
            start: token.start,
            end: token.end,
            key,
            value,
            read_only: true,
            preserve,
        };
        match token.kind {
            XmlKind::Instruction => {
                let target_start = token.start + 2;
                let target_end = text[target_start..token.end]
                    .find(|character: char| character.is_whitespace() || character == '?')
                    .map_or(token.end, |length| target_start + length);
                let body_end = token.end.saturating_sub(2).max(target_end);
                builder.push(leaf(
                    RowKind::Instruction,
                    Some((target_start, target_end)),
                    Some((target_end, body_end)),
                ))?;
            }
            XmlKind::Doctype => {
                builder.push(leaf(RowKind::Doctype, None, Some((token.start, token.end))))?;
            }
            XmlKind::Comment => {
                let body = (
                    token.start + 4,
                    token.end.saturating_sub(3).max(token.start + 4),
                );
                builder.push(leaf(RowKind::Comment, None, Some(body)))?;
            }
            XmlKind::CData => {
                let body = (
                    token.start + 9,
                    token.end.saturating_sub(3).max(token.start + 9),
                );
                builder.push(leaf(RowKind::CData, None, Some(body)))?;
            }
            XmlKind::Text => {
                // Text an element holds alone is its value, not a row of its own.
                if simple_parent || parent == NONE || (!preserve && blank(text, token)) {
                    continue;
                }
                builder.push(leaf(RowKind::Text, None, Some((token.start, token.end))))?;
            }
            XmlKind::Open | XmlKind::SelfClosing => {
                let attributes = attributes(text, token);
                let space = attributes.iter().find_map(
                    |((name_start, name_end), (value_start, value_end))| {
                        (&text[*name_start..*name_end] == "xml:space")
                            .then(|| &text[*value_start..*value_end])
                    },
                );
                let preserve = match space {
                    Some("preserve") => true,
                    Some(_) => false,
                    None => preserve,
                };
                let held = content[index];
                let simple = token.kind == XmlKind::Open && !held.elements && !held.other;
                let mixed = held.elements && held.text;
                let close = partner[index];
                let value = simple.then(|| (token.end, tokens[close].start));
                let unexpanded =
                    value.is_some_and(|(start, end)| has_custom_entity(&text[start..end]));
                let id = builder.push(Draft {
                    kind: RowKind::Element,
                    parent,
                    depth,
                    start: token.start,
                    end: if token.kind == XmlKind::Open {
                        tokens[close].end
                    } else {
                        token.end
                    },
                    key: Some((token.start + 1, token.start + 1 + token.name.len())),
                    value,
                    read_only: mixed || unexpanded,
                    preserve,
                })?;
                let attribute_depth = depth.saturating_add(1);
                for (name, value) in attributes {
                    builder.push(Draft {
                        kind: RowKind::Attribute,
                        parent: id,
                        depth: attribute_depth,
                        start: name.0,
                        end: value.1 + 1,
                        key: Some(name),
                        value: Some(value),
                        read_only: has_custom_entity(&text[value.0..value.1]),
                        preserve,
                    })?;
                }
                if token.kind == XmlKind::Open {
                    open.push((id, simple, preserve));
                }
            }
            XmlKind::Close => {
                open.pop();
            }
        }
    }
    Ok(builder)
}
