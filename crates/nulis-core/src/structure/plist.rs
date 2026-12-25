//! Rows for an XML property list: one per value, a dictionary entry's row
//! running from its `<key>` to the end of its value.

use super::{Builder, Draft, RowKind, Unavailable, NONE};
use crate::format_tools::{XmlKind, XmlToken};
use crate::plist_tools::{plist_tokens, validate_plist_tokens};

fn kind_of(name: &str) -> Option<RowKind> {
    Some(match name {
        "dict" => RowKind::Dictionary,
        "array" => RowKind::Array,
        "string" => RowKind::String,
        "integer" => RowKind::Integer,
        "real" => RowKind::Real,
        "true" | "false" => RowKind::Boolean,
        "date" => RowKind::Date,
        "data" => RowKind::Data,
        _ => return None,
    })
}

/// The end tag that closes the leaf element opened at `open`.
fn closing(tokens: &[XmlToken<'_>], open: usize, name: &str) -> usize {
    tokens[open + 1..]
        .iter()
        .position(|token| token.kind == XmlKind::Close && token.name == name)
        .map_or(open, |offset| open + 1 + offset)
}

pub(super) fn build(text: &str) -> Result<Builder, Unavailable> {
    // A valid property list is also well-formed XML with the shape walked
    // below. Validation and the walk share one pass over the text.
    let tokens = validate_plist_tokens(text, plist_tokens(text)?)?;
    let mut builder = Builder::new();
    // Open dictionaries and arrays, innermost last.
    let mut open: Vec<u32> = Vec::new();
    // The key read for the next value: its text, and where its `<key>` starts.
    let mut pending_key: Option<((usize, usize), usize)> = None;
    let mut index = 0;
    while index < tokens.len() {
        let token = tokens[index];
        match token.kind {
            XmlKind::Open | XmlKind::SelfClosing | XmlKind::Close if token.name == "plist" => {}
            XmlKind::Open if token.name == "key" => {
                let close = closing(&tokens, index, "key");
                pending_key = Some(((token.end, tokens[close].start), token.start));
                index = close;
            }
            XmlKind::SelfClosing if token.name == "key" => {
                pending_key = Some(((token.end, token.end), token.start));
            }
            XmlKind::Open | XmlKind::SelfClosing => {
                let Some(kind) = kind_of(token.name) else {
                    index += 1;
                    continue;
                };
                let parent = open.last().copied().unwrap_or(NONE);
                let depth = u16::try_from(open.len()).unwrap_or(u16::MAX);
                let key = pending_key.take();
                let start = key.map_or(token.start, |(_, at)| at);
                let mut node = Draft {
                    kind,
                    parent,
                    depth,
                    start,
                    end: token.end,
                    key: key.map(|(range, _)| range),
                    value: None,
                    read_only: false,
                    preserve: false,
                };
                if kind == RowKind::Boolean {
                    // The value is the element's own name: true or false.
                    node.value = Some((token.start + 1, token.start + 1 + token.name.len()));
                } else if token.kind == XmlKind::SelfClosing {
                    if !matches!(kind, RowKind::Dictionary | RowKind::Array) {
                        node.value = Some((token.end, token.end));
                    }
                } else if matches!(kind, RowKind::Dictionary | RowKind::Array) {
                    let id = builder.push(node)?;
                    open.push(id);
                    index += 1;
                    continue;
                } else {
                    let close = closing(&tokens, index, token.name);
                    node.value = Some((token.end, tokens[close].start));
                    node.end = tokens[close].end;
                    index = close;
                }
                builder.push(node)?;
            }
            XmlKind::Close if matches!(token.name, "dict" | "array") => {
                if let Some(id) = open.pop() {
                    builder.set_end(id, token.end)?;
                }
            }
            _ => {}
        }
        index += 1;
    }
    Ok(builder)
}
