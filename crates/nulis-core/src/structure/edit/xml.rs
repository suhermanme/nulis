//! XML edits as splices (Plan 7, M58): an attribute's value, or the text of
//! an element that holds nothing else. Nothing is added, removed, renamed
//! or moved.
//!
//! Only the characters that change are rewritten. The value is read as an
//! XML parser reads it (`read_units`), compared with what was typed, and the
//! raw text of the changed run alone is replaced. So references, raw tabs
//! and line breaks, and the spaces around trimmed text that the user did not
//! touch stay as written, and the attribute keeps its quote character.

use super::{apply_to_text, document_newline, EditPlan, Remap, Select, StructureEdit, TextSplice};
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
    if attribute {
        let name = node.key().map_or("", |(from, to)| &text[from..to]);
        refuse_value(value, Some(name))?;
    } else {
        refuse_value(value, None)?;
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
    let suffix = old[prefix..]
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
    let boundary = |at: usize| units.get(at).map_or(end, |unit| unit.start);
    let inserted = &new[prefix..new.len() - suffix];
    let mut written = if attribute {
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
    let from = boundary(low + prefix);
    let to = boundary(high - suffix);
    keep_line_breaks_apart(&text[..from], &mut written, &text[to..]);
    let mut splices = vec![TextSplice {
        start: from,
        end: to,
        text: written,
    }];
    if !attribute {
        escape_joined_cdata_end(text, end, &mut splices);
    }
    // The last guard: the value must read back exactly as typed, with every
    // character around it read as before.
    let expected: Vec<char> = units[..low]
        .iter()
        .map(|unit| unit.character)
        .chain(new.iter().copied())
        .chain(units[high..].iter().map(|unit| unit.character))
        .collect();
    if read_back(text, start, end, &splices, attribute).as_deref() != Some(&expected[..]) {
        return Err(
            "Nulis could not write this value so that it reads back as typed; nothing was changed. Edit it in Raw"
                .to_owned(),
        );
    }
    Ok(EditPlan {
        splices,
        select: Select::Old(node.start()),
        remap: Remap::same(),
    })
}

/// `]]>` cannot stand in text: a kept raw `>` that the edit puts after
/// `]]` is written as `&gt;`, and nothing else around it changes. `end` is
/// where the value ends; `splices` holds the one planned splice.
fn escape_joined_cdata_end(text: &str, end: usize, splices: &mut Vec<TextSplice>) {
    let (from, to) = (splices[0].start, splices[0].end);
    let joined = |kept: usize| {
        let mut tail: Vec<u8> = text.as_bytes()[from.saturating_sub(2)..from].to_vec();
        tail.extend(splices[0].text.as_bytes());
        tail.extend(&text.as_bytes()[to..kept]);
        tail.ends_with(b"]]")
    };
    let after = &text.as_bytes()[to..end];
    if after.first() == Some(&b'>') && joined(to) {
        splices[0].text.push_str("&gt;");
        splices[0].end = to + 1;
    } else if after.starts_with(b"]>") && joined(to + 1) {
        splices.push(TextSplice {
            start: to + 1,
            end: to + 2,
            text: "&gt;".to_owned(),
        });
    }
}

/// XML reads a raw CR directly before a raw LF as one line break. Where an
/// edit would bring them together, a CR is added so that each still counts:
/// `CR CR LF` reads as two line breaks (or two spaces in an attribute).
fn keep_line_breaks_apart(before: &str, written: &mut String, after: &str) {
    if written.ends_with('\r') && after.starts_with('\n') {
        written.push('\n');
    }
    if before.ends_with('\r') && written.chars().chain(after.chars()).next() == Some('\n') {
        written.insert(0, '\r');
    }
}

/// The characters of the value from `start` to `end` after the splices, as
/// XML reads them.
fn read_back(
    text: &str,
    start: usize,
    end: usize,
    splices: &[TextSplice],
    attribute: bool,
) -> Option<Vec<char>> {
    let shifted: Vec<TextSplice> = splices
        .iter()
        .map(|splice| TextSplice {
            start: splice.start - start,
            end: splice.end - start,
            text: splice.text.clone(),
        })
        .collect();
    let edited = apply_to_text(&text[start..end], &shifted);
    let units = read_units(&edited, 0, attribute)?;
    Some(units.into_iter().map(|unit| unit.character).collect())
}

/// Refuses a character XML does not allow, and, for an attribute named
/// `name`, a namespace declaration XML Namespaces does not allow.
fn refuse_value(value: &str, name: Option<&str>) -> Result<(), String> {
    if let Some(bad) = value.chars().find(|character| !is_xml_char(*character)) {
        return Err(format!(
            "The text contains U+{:04X}, a character XML does not allow; nothing was changed",
            u32::from(bad)
        ));
    }
    match name.and_then(|name| namespace_problem(name, value)) {
        Some(reason) => Err(reason.to_owned()),
        None => Ok(()),
    }
}

/// Why XML Namespaces 1.0 would refuse this value for a namespace
/// declaration, if it would.
fn namespace_problem(name: &str, value: &str) -> Option<&'static str> {
    const XML_NAMESPACE: &str = "http://www.w3.org/XML/1998/namespace";
    const XMLNS_NAMESPACE: &str = "http://www.w3.org/2000/xmlns/";
    let prefix = match name.strip_prefix("xmlns") {
        Some("") => None,
        Some(rest) => Some(rest.strip_prefix(':')?),
        None => return None,
    };
    match prefix {
        Some("xml") if value != XML_NAMESPACE => {
            Some("The xml prefix is bound to its own namespace and cannot be changed")
        }
        Some("xml") => None,
        Some("xmlns") => Some("The xmlns prefix cannot be declared in XML namespaces"),
        _ if value == XML_NAMESPACE || value == XMLNS_NAMESPACE => {
            Some("That namespace name is reserved for the xml and xmlns prefixes")
        }
        Some(_) if value.is_empty() => Some(
            "A namespace prefix cannot be undeclared in XML 1.0, so its namespace cannot be empty",
        ),
        _ => None,
    }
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

#[cfg(test)]
mod tests {
    use super::{read_back, TextSplice};

    #[test]
    fn the_last_guard_sees_a_line_break_lost_to_a_raw_cr_before_a_raw_lf() {
        // `a CR x b` with `x` replaced by a raw LF reads as one line break, not two.
        let text = "<a>a\rxb</a>";
        let joined = TextSplice {
            start: 5,
            end: 6,
            text: "\n".to_owned(),
        };
        let read = read_back(text, 3, 7, &[joined], false).expect("read");
        assert_eq!(read.iter().collect::<String>(), "a\nb");
        // With a CR added, both are read.
        let apart = TextSplice {
            start: 5,
            end: 6,
            text: "\r\n".to_owned(),
        };
        let read = read_back(text, 3, 7, &[apart], false).expect("read");
        assert_eq!(read.iter().collect::<String>(), "a\n\nb");
        // In an attribute, each is a space.
        let read = read_back(
            "<a v=\"p\rq\nr\">",
            6,
            11,
            &[TextSplice {
                start: 8,
                end: 9,
                text: String::new(),
            }],
            true,
        )
        .expect("read");
        assert_eq!(read.iter().collect::<String>(), "p r");
    }
}
