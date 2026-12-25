//! Rows for a binary property list (`bplist00`), read-only (Plan 7, M59).
//!
//! Every byte is untrusted. The trailer, the offset table, each object's
//! offset, each length and each reference are checked with checked
//! arithmetic before they are used, and nothing is allocated from a count
//! in the file before that count is known to fit in the file.
//!
//! An object may be shared by many parents, so a small file can expand into
//! very many rows. Rows are counted as they are made, against the index's
//! row limit; a reference to an object on the current path is a cycle and
//! stops the build. The values shown are kept once per object, in a text
//! with a size limit, and rows point into it.
//!
//! Row spans are document bytes: an object's first byte to its last (for a
//! container, its own marker and references). Keys and values are spans in
//! the text built here.

use super::{group, Builder, Draft, RowKind, Unavailable, MAX_ROWS, NONE};
use crate::format_tools::ToolError;
use base64::Engine as _;
use std::collections::HashMap;
use std::fmt::Write as _;

/// The magic and version Nulis reads.
const MAGIC: &[u8; 8] = b"bplist00";
const TRAILER_BYTES: usize = 32;
/// The most text the shown values may take, all objects together. A file
/// whose objects overlap could otherwise ask for far more than its size.
const MAX_TEXT_BYTES: usize = 64 * 1024 * 1024;
/// The largest integer read, in bytes (2^7). Writers use at most 16.
const MAX_INTEGER_BYTES: usize = 128;
/// Seconds from 1970-01-01 to 2001-01-01, the epoch binary dates count from.
const EPOCH_2001: i64 = 978_307_200;

fn problem(message: impl Into<String>, offset: usize) -> Unavailable {
    Unavailable::Problem(ToolError {
        message: message.into(),
        offset,
    })
}

/// The file's trailer, checked against the file's size.
#[derive(Clone, Copy, Debug)]
struct Trailer {
    offset_size: usize,
    reference_size: usize,
    objects: usize,
    top: usize,
    table: usize,
}

/// Reads an unsigned big-endian number of 1 to 8 bytes.
fn be(bytes: &[u8]) -> u64 {
    bytes
        .iter()
        .fold(0_u64, |value, byte| (value << 8) | u64::from(*byte))
}

fn trailer(bytes: &[u8]) -> Result<Trailer, Unavailable> {
    if bytes.len() < MAGIC.len() + 1 + TRAILER_BYTES {
        return Err(problem(
            "the file is too short to be a binary property list",
            0,
        ));
    }
    if !bytes.starts_with(b"bplist") {
        return Err(problem("the file does not start with \"bplist\"", 0));
    }
    if &bytes[..MAGIC.len()] != MAGIC {
        let version = String::from_utf8_lossy(&bytes[6..8]).into_owned();
        return Err(problem(
            format!(
                "Nulis reads version 00 of binary property lists; this file is version {version}"
            ),
            6,
        ));
    }
    let at = bytes.len() - TRAILER_BYTES;
    let tail = &bytes[at..];
    let offset_size = usize::from(tail[6]);
    let reference_size = usize::from(tail[7]);
    let too_big = |what: &str, offset: usize| {
        problem(
            format!("the trailer's {what} does not fit in the file"),
            offset,
        )
    };
    if !(1..=8).contains(&offset_size) {
        return Err(problem(
            format!("the trailer gives offsets of {offset_size} bytes; 1 to 8 are allowed"),
            at + 6,
        ));
    }
    if !(1..=8).contains(&reference_size) {
        return Err(problem(
            format!("the trailer gives references of {reference_size} bytes; 1 to 8 are allowed"),
            at + 7,
        ));
    }
    let objects = usize::try_from(be(&tail[8..16])).map_err(|_| too_big("object count", at + 8))?;
    let top = usize::try_from(be(&tail[16..24])).map_err(|_| too_big("top object", at + 16))?;
    let table = usize::try_from(be(&tail[24..32])).map_err(|_| too_big("offset table", at + 24))?;
    if objects == 0 {
        return Err(problem(
            "the trailer says the file holds no objects",
            at + 8,
        ));
    }
    if top >= objects {
        return Err(problem(
            format!("the top object is number {top}, but the file holds {objects}"),
            at + 16,
        ));
    }
    let table_end = objects
        .checked_mul(offset_size)
        .and_then(|size| size.checked_add(table))
        .ok_or_else(|| too_big("offset table", at + 24))?;
    if table < MAGIC.len() || table_end > at {
        return Err(too_big("offset table", at + 24));
    }
    Ok(Trailer {
        offset_size,
        reference_size,
        objects,
        top,
        table,
    })
}

/// What one object is, with the bytes it is written in.
#[derive(Clone, Copy, Debug)]
enum Object {
    Null,
    Boolean(bool),
    /// A big-endian integer of `length` bytes at `at`.
    Integer {
        at: usize,
        length: usize,
    },
    Real(f64),
    Date(f64),
    Data {
        at: usize,
        length: usize,
    },
    Ascii {
        at: usize,
        length: usize,
    },
    /// `units` UTF-16 code units, big-endian.
    Utf16 {
        at: usize,
        units: usize,
    },
    Uid {
        at: usize,
        length: usize,
    },
    /// `count` references at `at` (a dictionary: its keys, then its values).
    Array {
        at: usize,
        count: usize,
    },
    Dictionary {
        at: usize,
        count: usize,
    },
}

/// An object and the byte range it is written in.
#[derive(Clone, Copy, Debug)]
struct Located {
    object: Object,
    start: usize,
    end: usize,
}

struct File<'a> {
    bytes: &'a [u8],
    trailer: Trailer,
    /// Objects end before the trailer.
    data_end: usize,
}

impl File<'_> {
    /// Where object `id` starts.
    fn offset(&self, id: usize) -> Result<usize, Unavailable> {
        let size = self.trailer.offset_size;
        // `id < objects` and the table fits in the file (checked in `trailer`).
        let at = self.trailer.table + id * size;
        let offset = be(&self.bytes[at..at + size]);
        match usize::try_from(offset) {
            Ok(offset) if (MAGIC.len()..self.data_end).contains(&offset) => Ok(offset),
            _ => Err(problem(
                format!("object {id}'s offset ({offset}) is outside the file's objects"),
                at,
            )),
        }
    }

    /// The object a reference at `at` names.
    fn reference(&self, at: usize) -> Result<usize, Unavailable> {
        let size = self.trailer.reference_size;
        let id = be(&self.bytes[at..at + size]);
        match usize::try_from(id) {
            Ok(id) if id < self.trailer.objects => Ok(id),
            _ => Err(problem(
                format!(
                    "a reference names object {id}, but the file holds {}",
                    self.trailer.objects
                ),
                at,
            )),
        }
    }

    /// `length` bytes from `at`, if they lie before the trailer.
    fn span(&self, at: usize, length: usize, what: &str) -> Result<usize, Unavailable> {
        at.checked_add(length)
            .filter(|end| *end <= self.data_end)
            .ok_or_else(|| problem(format!("{what} runs past the end of the objects"), at))
    }

    /// A length or count from a marker's low nibble, or from the integer
    /// object after it when the nibble is 0xF. Returns it and where the
    /// object's content starts.
    fn length(&self, start: usize, nibble: u8) -> Result<(usize, usize), Unavailable> {
        if nibble != 0x0F {
            return Ok((usize::from(nibble), start + 1));
        }
        let at = start + 1;
        let marker = *self
            .bytes
            .get(at)
            .filter(|_| at < self.data_end)
            .ok_or_else(|| problem("a length runs past the end of the objects", at))?;
        if marker >> 4 != 0x1 || marker & 0x0F > 3 {
            return Err(problem(
                format!(
                    "a length is written as 0x{marker:02X}, not as an integer of up to 8 bytes"
                ),
                at,
            ));
        }
        let size = 1_usize << (marker & 0x0F);
        let end = self.span(at + 1, size, "a length")?;
        let length = usize::try_from(be(&self.bytes[at + 1..end]))
            .map_err(|_| problem("a length is too large", at))?;
        Ok((length, end))
    }

    /// Data or a string: a length, then that many bytes or UTF-16 units.
    fn sized(&self, start: usize, high: u8, low: u8) -> Result<Located, Unavailable> {
        let (count, at) = self.length(start, low)?;
        let bytes = if high == 0x6 {
            count
                .checked_mul(2)
                .ok_or_else(|| problem("a string is too long", start))?
        } else {
            count
        };
        let end = self.span(at, bytes, "a value")?;
        let object = match high {
            0x4 => Object::Data { at, length: count },
            0x5 => Object::Ascii { at, length: count },
            _ => Object::Utf16 { at, units: count },
        };
        Ok(Located { object, start, end })
    }

    /// An array or a dictionary: a count, then its references.
    fn container(&self, start: usize, high: u8, low: u8) -> Result<Located, Unavailable> {
        let (count, at) = self.length(start, low)?;
        let references = if high == 0xD {
            count.checked_mul(2)
        } else {
            Some(count)
        }
        .and_then(|references| references.checked_mul(self.trailer.reference_size))
        .ok_or_else(|| problem("a container is too large", start))?;
        let end = self.span(at, references, "a container's references")?;
        let object = if high == 0xA {
            Object::Array { at, count }
        } else {
            Object::Dictionary { at, count }
        };
        Ok(Located { object, start, end })
    }

    fn read(&self, id: usize) -> Result<Located, Unavailable> {
        let start = self.offset(id)?;
        let marker = self.bytes[start];
        let (high, low) = (marker >> 4, marker & 0x0F);
        let fixed = |object: Object, size: usize| -> Result<Located, Unavailable> {
            let end = self.span(start + 1, size, "a value")?;
            Ok(Located { object, start, end })
        };
        let float = |size: usize| -> Result<f64, Unavailable> {
            let end = self.span(start + 1, size, "a number")?;
            let raw = &self.bytes[start + 1..end];
            Ok(if size == 4 {
                f64::from(f32::from_be_bytes([raw[0], raw[1], raw[2], raw[3]]))
            } else {
                let mut eight = [0_u8; 8];
                eight.copy_from_slice(raw);
                f64::from_be_bytes(eight)
            })
        };
        match (high, low) {
            (0x0, 0x0) => fixed(Object::Null, 0),
            (0x0, 0x8) => fixed(Object::Boolean(false), 0),
            (0x0, 0x9) => fixed(Object::Boolean(true), 0),
            (0x1, _) => {
                let length = 1_usize << low.min(7);
                if usize::from(low) > 7 {
                    return Err(problem(
                        format!(
                            "an integer of 2^{low} bytes is larger than Nulis reads ({MAX_INTEGER_BYTES} bytes)"
                        ),
                        start,
                    ));
                }
                fixed(
                    Object::Integer {
                        at: start + 1,
                        length,
                    },
                    length,
                )
            }
            (0x2, 2 | 3) => {
                let size = 1_usize << low;
                Ok(Located {
                    object: Object::Real(float(size)?),
                    start,
                    end: start + 1 + size,
                })
            }
            (0x3, 0x3) => Ok(Located {
                object: Object::Date(float(8)?),
                start,
                end: start + 9,
            }),
            (0x4..=0x6, _) => self.sized(start, high, low),
            (0x8, _) => {
                let length = usize::from(low) + 1;
                fixed(
                    Object::Uid {
                        at: start + 1,
                        length,
                    },
                    length,
                )
            }
            (0xA | 0xD, _) => self.container(start, high, low),
            _ => Err(problem(
                format!("object {id} has the type 0x{marker:02X}, which Nulis does not read"),
                start,
            )),
        }
    }
}

/// The shown values, each object's written once.
struct Values {
    text: String,
    /// Where an object's shown value is in `text`, by its offset in the file.
    by_offset: HashMap<usize, (usize, usize)>,
}

impl Values {
    fn add(&mut self, offset: usize, value: &str) -> Result<(usize, usize), Unavailable> {
        if self.text.len().saturating_add(value.len()) > MAX_TEXT_BYTES {
            return Err(Unavailable::Limit(format!(
                "Tree shows binary property lists whose values take up to {} MiB as text",
                MAX_TEXT_BYTES / (1024 * 1024)
            )));
        }
        let start = self.text.len();
        self.text.push_str(value);
        let span = (start, self.text.len());
        self.by_offset.insert(offset, span);
        Ok(span)
    }

    /// The shown value of a scalar, written once per object.
    fn of(
        &mut self,
        file: &File<'_>,
        located: &Located,
    ) -> Result<Option<(usize, usize)>, Unavailable> {
        if let Some(span) = self.by_offset.get(&located.start) {
            return Ok(Some(*span));
        }
        let bytes = file.bytes;
        let shown = match located.object {
            Object::Null | Object::Array { .. } | Object::Dictionary { .. } => return Ok(None),
            Object::Boolean(value) => if value { "true" } else { "false" }.to_owned(),
            Object::Integer { at, length } => integer_text(&bytes[at..at + length]),
            Object::Real(value) => real_text(value),
            Object::Date(seconds) => date_text(seconds),
            Object::Data { at, length } => {
                base64::engine::general_purpose::STANDARD.encode(&bytes[at..at + length])
            }
            Object::Ascii { at, length } => {
                let raw = &bytes[at..at + length];
                if let Some(bad) = raw.iter().position(|byte| !byte.is_ascii()) {
                    return Err(problem(
                        format!(
                            "an ASCII string holds the byte 0x{:02X}, which is not ASCII",
                            raw[bad]
                        ),
                        at + bad,
                    ));
                }
                String::from_utf8_lossy(raw).into_owned()
            }
            Object::Utf16 { at, units } => {
                let raw = &bytes[at..at + units * 2];
                let code_units = raw
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|pair| u16::from_be_bytes(*pair));
                let mut out = String::with_capacity(units);
                for (index, decoded) in char::decode_utf16(code_units).enumerate() {
                    match decoded {
                        Ok(character) => out.push(character),
                        Err(_) => {
                            return Err(problem(
                                "a UTF-16 string holds half of a surrogate pair",
                                at + index * 2,
                            ))
                        }
                    }
                }
                out
            }
            Object::Uid { at, length } => {
                let raw = &bytes[at..at + length];
                if raw.len() > 16 {
                    return Err(problem("a UID is longer than 16 bytes", at));
                }
                raw.iter()
                    .fold(0_u128, |value, byte| (value << 8) | u128::from(*byte))
                    .to_string()
            }
        };
        self.add(located.start, &shown).map(Some)
    }
}

/// An integer as binary property lists store it: 1, 2 and 4 bytes are
/// unsigned; 8 bytes and more are signed (two's complement).
fn integer_text(raw: &[u8]) -> String {
    let negative = raw.len() >= 8 && raw[0] & 0x80 != 0;
    // The magnitude, as 32-bit limbs, most significant first.
    let mut magnitude: Vec<u8> = if negative {
        // Two's complement: invert and add one.
        let mut inverted: Vec<u8> = raw.iter().map(|byte| !byte).collect();
        for byte in inverted.iter_mut().rev() {
            let (sum, carry) = byte.overflowing_add(1);
            *byte = sum;
            if !carry {
                break;
            }
        }
        inverted
    } else {
        raw.to_vec()
    };
    // Repeated division by 10^9, from the most significant byte down.
    let mut groups = Vec::new();
    loop {
        let mut remainder = 0_u64;
        let mut all_zero = true;
        for byte in &mut magnitude {
            let current = (remainder << 8) | u64::from(*byte);
            *byte = u8::try_from(current / 1_000_000_000).unwrap_or(u8::MAX);
            remainder = current % 1_000_000_000;
            all_zero &= *byte == 0;
        }
        groups.push(remainder);
        if all_zero {
            break;
        }
    }
    let mut out = String::new();
    if negative {
        out.push('-');
    }
    let mut groups = groups.into_iter().rev();
    if let Some(first) = groups.next() {
        out.push_str(&first.to_string());
    }
    for group in groups {
        let _ = write!(out, "{group:09}");
    }
    out
}

fn real_text(value: f64) -> String {
    if value.is_nan() {
        "nan".to_owned()
    } else if value.is_infinite() {
        if value > 0.0 { "inf" } else { "-inf" }.to_owned()
    } else {
        // The shortest text that reads back as the same number.
        format!("{value:?}")
    }
}

/// Days from 1970-01-01 to a civil date, and back (proleptic Gregorian).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = u32::try_from(day_of_year - (153 * month_index + 2) / 5 + 1).unwrap_or(1);
    let month = u32::try_from(if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    })
    .unwrap_or(1);
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// Microseconds from 2001 for `seconds`, rounded as Python's `timedelta`
/// rounds them, so a date shows as plistlib reads it: whole seconds exactly,
/// the fraction scaled by 10^6, and what is left rounded half to even. None
/// when `seconds` is not a number or is far outside the years 1 to 9999.
fn date_micros(seconds: f64) -> Option<i64> {
    if !seconds.is_finite() || seconds.abs() > 400_000_000_000.0 {
        return None;
    }
    let whole = seconds.trunc();
    let scaled = (seconds - whole) * 1_000_000.0;
    let scaled_whole = scaled.trunc();
    let left = scaled - scaled_whole;
    // Both fit: |whole| <= 4e11 and |scaled_whole| < 10^6.
    #[allow(clippy::cast_possible_truncation)]
    let mut micros = whole as i64 * 1_000_000 + scaled_whole as i64;
    // Exactly half way: Python rounds to an even total.
    #[allow(clippy::float_cmp)]
    let half = left.abs() == 0.5;
    if half {
        if micros % 2 != 0 {
            micros += if left > 0.0 { 1 } else { -1 };
        }
    } else {
        #[allow(clippy::cast_possible_truncation)]
        let rounded = left.round() as i64;
        micros += rounded;
    }
    Some(micros)
}

/// A date as ISO 8601 in UTC, to the microsecond, with fractions only when
/// there are some. A date that is not a number, or outside the years 1 to
/// 9999, shows its seconds from 2001 with a label instead.
fn date_text(seconds: f64) -> String {
    let Some(micros) = date_micros(seconds) else {
        return format!("not a date: {} seconds from 2001-01-01", real_text(seconds));
    };
    let total = micros.div_euclid(1_000_000) + EPOCH_2001;
    let fraction = micros.rem_euclid(1_000_000);
    let (year, month, day) = civil_from_days(total.div_euclid(86_400));
    if !(1..=9999).contains(&year) {
        return format!("not a date: {} seconds from 2001-01-01", real_text(seconds));
    }
    let in_day = total.rem_euclid(86_400);
    let mut out = format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}",
        in_day / 3_600,
        in_day / 60 % 60,
        in_day % 60
    );
    if fraction != 0 {
        let digits = format!("{fraction:06}");
        out.push('.');
        out.push_str(digits.trim_end_matches('0'));
    }
    out.push('Z');
    out
}

/// A container being walked: its row, its object, where its references
/// are, how many entries it has and which comes next.
struct Frame {
    row: u32,
    id: usize,
    at: usize,
    count: usize,
    dictionary: bool,
    next: usize,
}

fn row_kind(object: &Object) -> RowKind {
    match object {
        Object::Null => RowKind::Null,
        Object::Boolean(_) => RowKind::Boolean,
        Object::Integer { .. } => RowKind::Integer,
        Object::Real(_) => RowKind::Real,
        Object::Date(_) => RowKind::Date,
        Object::Data { .. } => RowKind::Data,
        Object::Ascii { .. } | Object::Utf16 { .. } => RowKind::String,
        Object::Uid { .. } => RowKind::Uid,
        Object::Array { .. } => RowKind::Array,
        Object::Dictionary { .. } => RowKind::Dictionary,
    }
}

/// Builds the rows of a binary property list, and the text their keys and
/// values point into.
pub(super) fn build(bytes: &[u8]) -> Result<(Builder, String), Unavailable> {
    let trailer = trailer(bytes)?;
    let file = File {
        bytes,
        trailer,
        data_end: bytes.len() - TRAILER_BYTES,
    };
    let mut builder = Builder::new();
    let mut values = Values {
        text: String::new(),
        by_offset: HashMap::new(),
    };
    // Objects on the path from the top to the row being made.
    let mut on_path = vec![false; trailer.objects];
    let mut stack: Vec<Frame> = Vec::new();
    let mut pending = Some((trailer.top, None::<(usize, usize)>, NONE));
    loop {
        let Some((id, key, parent)) = pending.take() else {
            // Next child of the innermost container, or close it.
            let Some(frame) = stack.last_mut() else { break };
            if frame.next == frame.count {
                on_path[frame.id] = false;
                stack.pop();
                continue;
            }
            let size = trailer.reference_size;
            let (key, value_at) = if frame.dictionary {
                let key_at = frame.at + frame.next * size;
                (Some(key_at), frame.at + (frame.count + frame.next) * size)
            } else {
                (None, frame.at + frame.next * size)
            };
            frame.next += 1;
            let row = frame.row;
            let key = match key {
                Some(key_at) => {
                    let key_id = file.reference(key_at)?;
                    let located = file.read(key_id)?;
                    if !matches!(located.object, Object::Ascii { .. } | Object::Utf16 { .. }) {
                        return Err(problem(
                            format!("a dictionary key is object {key_id}, which is not a string"),
                            located.start,
                        ));
                    }
                    values.of(&file, &located)?
                }
                None => None,
            };
            pending = Some((file.reference(value_at)?, key, row));
            continue;
        };
        if on_path[id] {
            return Err(problem(
                format!("object {id} contains itself, so the tree would never end"),
                file.offset(id)?,
            ));
        }
        if builder.nodes.len() >= MAX_ROWS {
            return Err(Unavailable::Limit(format!(
                "Tree shows up to {} rows; this file's objects, counted once for each place they appear, make more",
                group(MAX_ROWS)
            )));
        }
        let located = file.read(id)?;
        let draft = Draft {
            kind: row_kind(&located.object),
            parent,
            depth: u16::try_from(stack.len()).unwrap_or(u16::MAX),
            start: located.start,
            end: located.end,
            key,
            value: values.of(&file, &located)?,
            read_only: true,
            preserve: false,
        };
        let row = builder.push(draft)?;
        match located.object {
            Object::Array { at, count } | Object::Dictionary { at, count } if count > 0 => {
                on_path[id] = true;
                stack.push(Frame {
                    row,
                    id,
                    at,
                    count,
                    dictionary: matches!(located.object, Object::Dictionary { .. }),
                    next: 0,
                });
            }
            _ => {}
        }
    }
    Ok((builder, values.text))
}

#[cfg(test)]
#[path = "bplist_tests.rs"]
pub(crate) mod tests;
