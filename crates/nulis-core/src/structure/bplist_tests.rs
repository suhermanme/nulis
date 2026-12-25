//! Binary property lists (M59): every type, shared objects, cycles, limits
//! and damaged files. A small writer here makes the files.

use super::super::{RowKind, StructureIndex, StructureKind, Unavailable, MAX_DEPTH};
use super::{date_text, integer_text};

/// Writes `bplist00` files object by object, so tests can share objects,
/// make cycles and damage what they like.
#[derive(Default)]
pub(crate) struct Writer {
    pub(crate) objects: Vec<Vec<u8>>,
}

fn marker(high: u8, count: usize) -> Vec<u8> {
    if count < 15 {
        vec![(high << 4) | u8::try_from(count).expect("small")]
    } else {
        let mut out = vec![(high << 4) | 0x0F];
        out.extend(int_bytes(i128::try_from(count).expect("count")));
        out
    }
}

/// An integer object, in the fewest bytes plistlib would use.
fn int_bytes(value: i128) -> Vec<u8> {
    let (nibble, bytes): (u8, Vec<u8>) = if value < 0 {
        (
            3,
            i64::try_from(value).expect("fits").to_be_bytes().to_vec(),
        )
    } else if value < 1 << 8 {
        (0, vec![u8::try_from(value).expect("fits")])
    } else if value < 1 << 16 {
        (
            1,
            u16::try_from(value).expect("fits").to_be_bytes().to_vec(),
        )
    } else if value < 1 << 32 {
        (
            2,
            u32::try_from(value).expect("fits").to_be_bytes().to_vec(),
        )
    } else if value < 1 << 63 {
        (
            3,
            i64::try_from(value).expect("fits").to_be_bytes().to_vec(),
        )
    } else {
        (4, value.to_be_bytes().to_vec())
    };
    let mut out = vec![0x10 | nibble];
    out.extend(bytes);
    out
}

impl Writer {
    pub(crate) fn add(&mut self, bytes: Vec<u8>) -> usize {
        self.objects.push(bytes);
        self.objects.len() - 1
    }
    pub(crate) fn ascii(&mut self, text: &str) -> usize {
        let mut out = marker(0x5, text.len());
        out.extend(text.as_bytes());
        self.add(out)
    }
    pub(crate) fn utf16(&mut self, text: &str) -> usize {
        let units: Vec<u16> = text.encode_utf16().collect();
        let mut out = marker(0x6, units.len());
        for unit in units {
            out.extend(unit.to_be_bytes());
        }
        self.add(out)
    }
    pub(crate) fn string(&mut self, text: &str) -> usize {
        if text.is_ascii() {
            self.ascii(text)
        } else {
            self.utf16(text)
        }
    }
    pub(crate) fn int(&mut self, value: i128) -> usize {
        self.add(int_bytes(value))
    }
    pub(crate) fn real(&mut self, value: f64) -> usize {
        let mut out = vec![0x23];
        out.extend(value.to_be_bytes());
        self.add(out)
    }
    pub(crate) fn date(&mut self, seconds: f64) -> usize {
        let mut out = vec![0x33];
        out.extend(seconds.to_be_bytes());
        self.add(out)
    }
    pub(crate) fn data(&mut self, bytes: &[u8]) -> usize {
        let mut out = marker(0x4, bytes.len());
        out.extend(bytes);
        self.add(out)
    }
    pub(crate) fn array(&mut self, items: &[usize]) -> usize {
        let id = self.add(Vec::new());
        self.set_array(id, items);
        id
    }
    /// Fills in an array made earlier (for cycles); references are one byte
    /// up to 255 objects, two above.
    pub(crate) fn set_array(&mut self, id: usize, items: &[usize]) {
        let mut out = marker(0xA, items.len());
        for item in items {
            out.extend(Self::reference(*item));
        }
        self.objects[id] = out;
    }
    pub(crate) fn dict(&mut self, entries: &[(usize, usize)]) -> usize {
        let mut out = marker(0xD, entries.len());
        for (key, _) in entries {
            out.extend(Self::reference(*key));
        }
        for (_, value) in entries {
            out.extend(Self::reference(*value));
        }
        self.add(out)
    }
    /// References are sized when the file is written; containers are
    /// rewritten then. Until then they are two bytes each.
    fn reference(id: usize) -> Vec<u8> {
        u16::try_from(id)
            .expect("test files hold few objects")
            .to_be_bytes()
            .to_vec()
    }
    /// The file, with two-byte references and offsets as small as fit.
    pub(crate) fn finish(&self, top: usize) -> Vec<u8> {
        let mut out = b"bplist00".to_vec();
        let mut offsets = Vec::new();
        for object in &self.objects {
            offsets.push(out.len());
            out.extend(object);
        }
        let table = out.len();
        let offset_size = if table < 1 << 8 {
            1
        } else if table < 1 << 16 {
            2
        } else {
            4
        };
        for offset in &offsets {
            out.extend(&offset.to_be_bytes()[8 - offset_size..]);
        }
        out.extend([0; 6]);
        out.push(u8::try_from(offset_size).expect("small"));
        out.push(2);
        out.extend((self.objects.len() as u64).to_be_bytes());
        out.extend((top as u64).to_be_bytes());
        out.extend((table as u64).to_be_bytes());
        out
    }
}

/// Every row as (depth, kind, key, value), in order.
fn rows(index: &StructureIndex) -> Vec<(u16, RowKind, Option<String>, Option<String>)> {
    let mut out = Vec::new();
    let mut stack: Vec<u32> = index.roots.iter().rev().copied().collect();
    while let Some(id) = stack.pop() {
        let row = index.row_by_id(id).expect("row");
        out.push((row.depth, row.kind, row.key.clone(), row.value.clone()));
        if let Some(children) = index.child_ids(Some(id)) {
            stack.extend(children.iter().rev());
        }
    }
    out
}

fn problem(bytes: &[u8]) -> (String, usize) {
    match StructureIndex::build_binary(bytes) {
        Err(Unavailable::Problem(error)) => (error.message, error.offset),
        Err(Unavailable::Limit(message)) => panic!("a limit, not a problem: {message}"),
        Ok(_) => panic!("built"),
    }
}

fn limit(bytes: &[u8]) -> String {
    match StructureIndex::build_binary(bytes) {
        Err(Unavailable::Limit(message)) => message,
        Err(Unavailable::Problem(error)) => panic!("a problem, not a limit: {}", error.message),
        Ok(_) => panic!("built"),
    }
}

/// A file holding one of every type.
pub(crate) fn every_type() -> Vec<u8> {
    let mut w = Writer::default();
    let mut entries = Vec::new();
    let mut entry = |w: &mut Writer, key: &str, value: usize| {
        let key = w.string(key);
        entries.push((key, value));
    };
    let v = w.ascii("plain");
    entry(&mut w, "ascii", v);
    let v = w.utf16("caf\u{e9} \u{1f600} \u{65e5}\u{672c}");
    entry(&mut w, "utf16", v);
    for (key, value) in [
        ("byte", 255_i128),
        ("short", 65_535),
        ("word", 4_294_967_295),
        ("long", i128::from(i64::MAX)),
        ("negative", -1),
        ("min", i128::from(i64::MIN)),
        ("unsigned64", i128::from(u64::MAX)),
    ] {
        let v = w.int(value);
        entry(&mut w, key, v);
    }
    let v = w.add(vec![0x22, 0x3d, 0xcc, 0xcc, 0xcd]);
    entry(&mut w, "real32", v);
    let v = w.real(-0.000_123_4);
    entry(&mut w, "real64", v);
    let v = w.date(-1_009_843_199.25);
    entry(&mut w, "date", v);
    let v = w.data(b"Hello");
    entry(&mut w, "data", v);
    let v = w.add(vec![0x09]);
    entry(&mut w, "yes", v);
    let v = w.add(vec![0x08]);
    entry(&mut w, "no", v);
    let v = w.add(vec![0x81, 0x01, 0x00]);
    entry(&mut w, "uid", v);
    let v = w.add(vec![0x00]);
    entry(&mut w, "null", v);
    let a = w.int(1);
    let b = w.ascii("two");
    let v = w.array(&[a, b]);
    entry(&mut w, "list", v);
    let v = w.dict(&[]);
    entry(&mut w, "\u{1f511} key", v);
    let top = w.dict(&entries);
    w.finish(top)
}

#[test]
fn every_type_reads_as_plistlib_reads_it() {
    let index = StructureIndex::build_binary(&every_type()).expect("built");
    assert_eq!(index.kind, StructureKind::Bplist);
    let got = rows(&index);
    let expected: Vec<(u16, RowKind, Option<&str>, Option<&str>)> = vec![
        (0, RowKind::Dictionary, None, None),
        (1, RowKind::String, Some("ascii"), Some("plain")),
        (
            1,
            RowKind::String,
            Some("utf16"),
            Some("caf\u{e9} \u{1f600} \u{65e5}\u{672c}"),
        ),
        (1, RowKind::Integer, Some("byte"), Some("255")),
        (1, RowKind::Integer, Some("short"), Some("65535")),
        (1, RowKind::Integer, Some("word"), Some("4294967295")),
        (
            1,
            RowKind::Integer,
            Some("long"),
            Some("9223372036854775807"),
        ),
        (1, RowKind::Integer, Some("negative"), Some("-1")),
        (
            1,
            RowKind::Integer,
            Some("min"),
            Some("-9223372036854775808"),
        ),
        (
            1,
            RowKind::Integer,
            Some("unsigned64"),
            Some("18446744073709551615"),
        ),
        (
            1,
            RowKind::Real,
            Some("real32"),
            Some("0.10000000149011612"),
        ),
        (1, RowKind::Real, Some("real64"), Some("-0.0001234")),
        (
            1,
            RowKind::Date,
            Some("date"),
            Some("1969-01-01T00:00:00.75Z"),
        ),
        (1, RowKind::Data, Some("data"), Some("SGVsbG8=")),
        (1, RowKind::Boolean, Some("yes"), Some("true")),
        (1, RowKind::Boolean, Some("no"), Some("false")),
        (1, RowKind::Uid, Some("uid"), Some("256")),
        (1, RowKind::Null, Some("null"), None),
        (1, RowKind::Array, Some("list"), None),
        (2, RowKind::Integer, None, Some("1")),
        (2, RowKind::String, None, Some("two")),
        (1, RowKind::Dictionary, Some("\u{1f511} key"), None),
    ];
    let got: Vec<_> = got
        .iter()
        .map(|(depth, kind, key, value)| (*depth, *kind, key.as_deref(), value.as_deref()))
        .collect();
    assert_eq!(got, expected);
    // Every row is read-only, and its span is the object's bytes.
    for id in 0..u32::try_from(index.row_count()).expect("few") {
        let row = index.row_by_id(id).expect("row");
        assert!(row.read_only);
        assert!(row.start >= 8 && row.end > row.start, "{row:?}");
    }
    // Copy Path and the filter.
    let list = (0..22).find(|id| index.row_by_id(*id).unwrap().key.as_deref() == Some("list"));
    let item = index.child_ids(list).expect("items")[1];
    assert_eq!(index.path_text(item).as_deref(), Some("/list/1"));
    let (found, matched, _) = index.filter("CAF\u{c9}");
    assert_eq!(matched.len(), 1);
    assert_eq!(found.len(), 2, "the match and its parent");
}

#[test]
fn integers_of_every_size_and_sign() {
    assert_eq!(integer_text(&[0x00]), "0");
    assert_eq!(integer_text(&[0xff]), "255");
    assert_eq!(integer_text(&[0xff, 0xff, 0xff, 0xff]), "4294967295");
    assert_eq!(integer_text(&[0xff; 8]), "-1");
    assert_eq!(
        integer_text(&(-1_234_567_890_123_i64).to_be_bytes()),
        "-1234567890123"
    );
    assert_eq!(
        integer_text(&i128::MIN.to_be_bytes()),
        i128::MIN.to_string()
    );
    assert_eq!(
        integer_text(&i128::MAX.to_be_bytes()),
        i128::MAX.to_string()
    );
    // 32 bytes: 2^255 - 1 and -2^255.
    let mut big = [0xff_u8; 32];
    big[0] = 0x7f;
    assert_eq!(
        integer_text(&big),
        "57896044618658097711785492504343953926634992332820282019728792003956564819967"
    );
    let mut low = [0_u8; 32];
    low[0] = 0x80;
    assert_eq!(
        integer_text(&low),
        "-57896044618658097711785492504343953926634992332820282019728792003956564819968"
    );
}

#[test]
fn dates_before_1970_with_fractions_and_dates_that_are_not() {
    assert_eq!(date_text(0.0), "2001-01-01T00:00:00Z");
    assert_eq!(date_text(-978_307_200.0), "1970-01-01T00:00:00Z");
    assert_eq!(date_text(-978_307_200.5), "1969-12-31T23:59:59.5Z");
    assert_eq!(date_text(0.000_001), "2001-01-01T00:00:00.000001Z");
    assert_eq!(date_text(-63_113_904_000.0), "0001-01-01T00:00:00Z");
    assert_eq!(
        date_text(1e300),
        "not a date: 1e300 seconds from 2001-01-01"
    );
    assert_eq!(
        date_text(f64::NAN),
        "not a date: nan seconds from 2001-01-01"
    );
    assert_eq!(
        date_text(-63_113_904_001.0),
        "not a date: -63113904001.0 seconds from 2001-01-01"
    );
}

#[test]
fn a_shared_object_is_a_row_in_each_place_and_its_value_is_kept_once() {
    let mut w = Writer::default();
    let shared = w.ascii("shared value");
    let inner = w.array(&[shared, shared]);
    let top = w.array(&[shared, inner, inner]);
    let index = StructureIndex::build_binary(&w.finish(top)).expect("built");
    let got = rows(&index);
    assert_eq!(got.len(), 1 + 1 + 3 + 3);
    assert_eq!(
        got.iter()
            .filter(|row| row.3.as_deref() == Some("shared value"))
            .count(),
        5
    );
    assert_eq!(index.text.matches("shared value").count(), 1);
}

#[test]
fn shared_objects_that_expand_past_the_row_limit_stop_with_a_message() {
    // Ten levels of 16 references to the level below: 16^10 rows from 11 objects.
    let mut w = Writer::default();
    let mut below = w.ascii("leaf");
    for _ in 0..10 {
        below = w.array(&[below; 16]);
    }
    let started = std::time::Instant::now();
    let message = limit(&w.finish(below));
    assert!(message.contains("1,000,000 rows"), "{message}");
    assert!(message.contains("each place"), "{message}");
    assert!(started.elapsed() < std::time::Duration::from_secs(10));
}

#[test]
fn a_cycle_stops_the_build_and_names_the_object() {
    let mut w = Writer::default();
    let top = w.array(&[]);
    w.set_array(top, &[top]);
    let (message, offset) = problem(&w.finish(top));
    assert!(message.contains("object 0 contains itself"), "{message}");
    assert_eq!(offset, 8);
    // Through a dictionary, two levels down.
    let mut w = Writer::default();
    let key = w.ascii("k");
    let outer = w.array(&[]);
    let inner = w.dict(&[(key, outer)]);
    w.set_array(outer, &[inner]);
    let (message, _) = problem(&w.finish(outer));
    assert!(message.contains("contains itself"), "{message}");
    // Sharing without a cycle is fine.
    let mut w = Writer::default();
    let leaf = w.int(7);
    let a = w.array(&[leaf]);
    let top = w.array(&[a, a, leaf]);
    StructureIndex::build_binary(&w.finish(top)).expect("built");
}

#[test]
fn nesting_deeper_than_the_limit_stops_with_a_message() {
    let deep = |levels: usize| {
        let mut w = Writer::default();
        let mut below = w.int(1);
        for _ in 0..levels {
            below = w.array(&[below]);
        }
        w.finish(below)
    };
    StructureIndex::build_binary(&deep(MAX_DEPTH)).expect("at the limit");
    let message = limit(&deep(MAX_DEPTH + 1));
    assert!(message.contains("1,000 levels"), "{message}");
}

/// Sets the trailer field at `from_end` bytes before the end.
fn patch(bytes: &mut [u8], from_end: usize, value: &[u8]) {
    let at = bytes.len() - from_end;
    bytes[at..at + value.len()].copy_from_slice(value);
}

#[test]
fn a_damaged_trailer_or_offset_table_is_refused_before_anything_is_allocated() {
    let good = every_type();
    let check = |bytes: &[u8], wanted: &str| {
        let (message, offset) = problem(bytes);
        assert!(message.contains(wanted), "{message} (wanted {wanted:?})");
        assert!(offset <= bytes.len(), "{offset}");
    };
    check(b"bplist00", "too short");
    check(&[b'x'; 64], "does not start");
    let mut version = good.clone();
    version[7] = b'1';
    check(&version, "version 01");
    for (from_end, value, wanted) in [
        (26, &[0_u8][..], "offsets of 0 bytes"),
        (26, &[9], "offsets of 9 bytes"),
        (25, &[0], "references of 0 bytes"),
        (24, &[0; 8], "no objects"),
        // A count the size of memory: refused, never allocated.
        (24, &[0xff; 8], "offset table"),
        (
            24,
            &[0x7f, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff],
            "offset table",
        ),
        (16, &[0, 0, 0, 0, 0, 0, 0x10, 0], "top object"),
        (8, &[0xff; 8], "offset table"),
        (8, &[0, 0, 0, 0, 0, 0, 0, 3], "offset table"),
    ] {
        let mut bytes = good.clone();
        patch(&mut bytes, from_end, value);
        check(&bytes, wanted);
    }
    // An offset outside the objects.
    let table = usize::try_from(u64::from_be_bytes(
        good[good.len() - 8..].try_into().unwrap(),
    ))
    .unwrap();
    let mut bytes = good.clone();
    bytes[table] = 0xff;
    check(&bytes, "offset");
    let size = usize::from(good[good.len() - 26]);
    let mut bytes = good.clone();
    bytes[table..table + size].fill(0);
    bytes[table + size - 1] = 3;
    check(&bytes, "offset (3)");
}

#[test]
fn damaged_objects_are_refused_with_the_reason_and_the_byte() {
    let one = |object: Vec<u8>| {
        let mut w = Writer::default();
        let id = w.add(object);
        w.finish(id)
    };
    let check = |bytes: Vec<u8>, wanted: &str| {
        let (message, offset) = problem(&bytes);
        assert!(message.contains(wanted), "{message} (wanted {wanted:?})");
        assert!(offset < bytes.len());
    };
    check(one(vec![0x70]), "type 0x70");
    check(one(vec![0x0f]), "type 0x0F");
    check(one(vec![0x0c]), "type 0x0C");
    check(one(vec![0x1f; 1]), "2^15 bytes");
    check(one(vec![0x23, 0, 0]), "runs past");
    check(one(vec![0x21, 0, 0]), "type 0x21");
    check(one(vec![0x5f, 0x23, 0]), "length is written as 0x23");
    check(
        one(vec![
            0x5f, 0x13, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
        ]),
        "runs past",
    );
    check(one(vec![0x52, b'a', 0xe9]), "byte 0xE9");
    check(one(vec![0x61, 0xd8, 0x3d]), "surrogate");
    check(one(vec![0xa2, 0, 0]), "runs past");
    check(
        one(vec![
            0xaf, 0x13, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
        ]),
        "too large",
    );
    // A reference to an object that does not exist.
    check(one(vec![0xa1, 0x00, 0x05]), "names object 5");
    // A key that is not a string.
    let mut w = Writer::default();
    let key = w.int(1);
    let value = w.int(2);
    let top = w.dict(&[(key, value)]);
    check(w.finish(top), "not a string");
}

#[test]
fn every_prefix_and_every_byte_changed_gives_rows_or_a_reason_never_a_panic() {
    let good = every_type();
    for length in 0..good.len() {
        let _ = StructureIndex::build_binary(&good[..length]);
    }
    // Each byte set to a few values that matter: limits, markers, zero.
    for at in 0..good.len() {
        for value in [0x00, 0x01, 0x0f, 0x10, 0x5f, 0x7f, 0x80, 0xaf, 0xdf, 0xff] {
            let mut bytes = good.clone();
            bytes[at] = value;
            let _ = StructureIndex::build_binary(&bytes);
        }
    }
}
