//! XML edits as splices (Plan 7, M58): an attribute's value, or the text of
//! an element that holds nothing else. Nothing is added, removed, renamed
//! or moved.
//!
//! Only the characters that change are rewritten. The value is read as an
//! XML parser reads it (`read_units`), compared with what was typed, and the
//! raw text of the changed run alone is replaced. So references, raw tabs
//! and line breaks, and the spaces around trimmed text that the user did not
//! touch stay as written, and the attribute keeps its quote character.

use super::{document_newline, EditPlan, Remap, Select, StructureEdit, TextSplice};
use crate::format_tools::is_xml_char;
use crate::structure::{
    has_custom_entity, read_units, Node, RowKind, StructureIndex, Unit, XML_SPACES,
};

const ONLY_VALUES: &str =
    "In XML, Tree edits attribute values and element text; switch to Raw for anything else";

/// Plans an XML edit. Only `SetValue` is offered.
pub(super) fn plan(index: &StructureIndex, edit: &StructureEdit) -> Result<EditPlan, String> {
    let StructureEdit::SetValue { row, value, .. } = edit else {
        return Err(ONLY_VALUES.to_owned());
    };
    let node = index
        .nodes
        .get(*row as usize)
        .copied()
        .ok_or_else(|| "That row no longer exists; the tree was refreshed".to_owned())?;
    let text = index.text.as_str();
    let (start, end) = editable_value(index, &node)?;
    let attribute = node.kind == RowKind::Attribute;
    let units =
        read_units(&text[start..end], start, attribute).ok_or_else(|| entity_reason(node.kind))?;
    if let Some(bad) = value.chars().find(|character| !is_xml_char(*character)) {
        return Err(format!(
            "The text contains U+{:04X}, a character XML does not allow; nothing was changed",
            u32::from(bad)
        ));
    }
    // The characters shown: all of them, or the text without the spaces around it.
    let is_space = |unit: &Unit| {
        text[unit.start..unit.end]
            .chars()
            .all(|c| XML_SPACES.contains(&c))
    };
    let (low, high) = if attribute || node.preserve {
        (0, units.len())
    } else {
        match units.iter().position(|unit| !is_space(unit)) {
            Some(first) => (
                first,
                units
                    .iter()
                    .rposition(|unit| !is_space(unit))
                    .map_or(first, |last| last + 1),
            ),
            // Only spaces: new text goes before them.
            None => (0, 0),
        }
    };
    let old: Vec<char> = units[low..high].iter().map(|unit| unit.character).collect();
    let new: Vec<char> = value.chars().collect();
    let prefix = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let mut suffix = old[prefix..]
        .iter()
        .rev()
        .zip(new[prefix..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    if prefix == old.len() && prefix == new.len() {
        return Ok(EditPlan {
            splices: Vec::new(),
            select: Select::Old(node.start()),
            remap: Remap::same(),
        });
    }
    // What is read just before the changed run, for `]]>` in text.
    let mut before: Vec<char> = units[..low + prefix]
        .iter()
        .map(|unit| unit.character)
        .collect();
    before.extend(&new[prefix..new.len() - suffix]);
    // `]]>` cannot stand in text: a raw `>` kept after a new `]]` is rewritten too.
    if !attribute && suffix > 0 {
        let kept = units[high - suffix];
        if &text[kept.start..kept.end] == ">" && before.ends_with(&[']', ']']) {
            suffix -= 1;
        }
    }
    let boundary = |at: usize| units.get(at).map_or(end, |unit| unit.start);
    let inserted = &new[prefix..new.len() - suffix];
    let written = if attribute {
        escape_attribute(inserted, text.as_bytes()[start - 1])
    } else {
        let lead: Vec<char> = units[..low + prefix]
            .iter()
            .rev()
            .take(2)
            .map(|unit| unit.character)
            .collect();
        escape_text(inserted, &lead, document_newline(text))
    };
    Ok(EditPlan {
        splices: vec![TextSplice {
            start: boundary(low + prefix),
            end: boundary(high - suffix),
            text: written,
        }],
        select: Select::Old(node.start()),
        remap: Remap::same(),
    })
}

/// The span of a row's value, or why Tree does not edit it.
fn editable_value(index: &StructureIndex, node: &Node) -> Result<(usize, usize), String> {
    let text = index.text.as_str();
    match node.kind {
        RowKind::Attribute => match node.value() {
            Some(span) if !node.read_only => Ok(span),
            _ => Err(entity_reason(node.kind)),
        },
        RowKind::Element => match node.value() {
            Some(span) if !node.read_only => Ok(span),
            Some((start, end)) if has_custom_entity(&text[start..end]) => {
                Err(entity_reason(node.kind))
            }
            Some(_) => Err(ONLY_VALUES.to_owned()),
            None if node.read_only => Err(
                "This element mixes text and elements; edit it in Raw, so nothing is lost"
                    .to_owned(),
            ),
            None => {
                let first = node.first_child as usize;
                let kinds = index.children[first..first + node.child_count as usize]
                    .iter()
                    .map(|child| index.nodes[*child as usize].kind);
                let mut cdata = false;
                let mut other = false;
                for kind in kinds {
                    match kind {
                        RowKind::CData => cdata = true,
                        RowKind::Attribute => {}
                        _ => other = true,
                    }
                }
                Err(if cdata {
                    "This element holds CDATA; edit it in Raw, so it stays exactly as written"
                        .to_owned()
                } else if other {
                    "This element holds other elements or comments; edit its text in Raw".to_owned()
                } else {
                    "This element is written as <name/> and has no text to edit; add text in Raw"
                        .to_owned()
                })
            }
        },
        RowKind::CData => Err("CDATA is edited in Raw, so it stays exactly as written".to_owned()),
        RowKind::Text => {
            Err("This text is part of mixed content; edit it in Raw, so nothing is lost".to_owned())
        }
        _ => Err(ONLY_VALUES.to_owned()),
    }
}

fn entity_reason(kind: RowKind) -> String {
    format!(
        "This {} uses an entity Nulis does not expand; edit it in Raw",
        if kind == RowKind::Attribute {
            "value"
        } else {
            "text"
        }
    )
}

/// Attribute text that reads back as typed: `&`, `<` and the quote
/// character as references, and a tab or line break as `&#9;`, `&#10;` or
/// `&#13;`, which XML would otherwise read as a space.
fn escape_attribute(characters: &[char], quote: u8) -> String {
    let mut out = String::with_capacity(characters.len());
    for character in characters {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '"' if quote == b'"' => out.push_str("&quot;"),
            '\'' if quote == b'\'' => out.push_str("&apos;"),
            '\t' => out.push_str("&#9;"),
            '\n' => out.push_str("&#10;"),
            '\r' => out.push_str("&#13;"),
            other => out.push(*other),
        }
    }
    out
}

/// Element text that reads back as typed: `&` and `<` as references, `>`
/// only after `]]`, a line break as the document writes them, and a lone
/// CR as `&#13;`. `lead` holds the characters read just before, last first.
fn escape_text(characters: &[char], lead: &[char], newline: &str) -> String {
    let mut out = String::with_capacity(characters.len());
    let mut last = [lead.get(1).copied(), lead.first().copied()];
    for character in characters {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' if last == [Some(']'), Some(']')] => out.push_str("&gt;"),
            '\n' => out.push_str(newline),
            '\r' => out.push_str("&#13;"),
            other => out.push(*other),
        }
        last = [last[1], Some(*character)];
    }
    out
}
