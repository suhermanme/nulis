//! Binary property lists in Tree (Plan 7, M59) compared with Python's
//! plistlib: each file in `tests/bplist/plistlib_cases.json` is opened as a
//! file, and every row Tree shows (depth, kind, key, value) must match the
//! rows plistlib read from it. The files were written by plistlib and by
//! Apple's own writer; `tests/bplist/plistlib_cases.py` writes them.
//!
//! `NULIS_BPLIST_CASES=<file>` compares another set of cases, such as a
//! larger one written with `--count`.

use nulis_core::DocumentManager;
use serde_json::Value;

/// Every row as (depth, kind, key, value), read page by page from the top.
fn tree_rows(manager: &DocumentManager, id: &nulis_core::DocumentId) -> Vec<Value> {
    let state = manager.structure_state(id).expect("state");
    assert!(state.available, "{:?}", state.reason);
    assert_eq!(state.kind, "bplist");
    let mut out = Vec::new();
    // (parent, next offset), innermost last; rows are emitted in order.
    let mut stack: Vec<(Option<u32>, usize)> = vec![(None, 0)];
    while let Some((parent, offset)) = stack.pop() {
        let page = manager
            .structure_children(id, state.revision, parent, offset, 1)
            .expect("page");
        let Some(row) = page.rows.into_iter().next() else {
            continue;
        };
        if offset + 1 < page.total as usize {
            stack.push((parent, offset + 1));
        }
        let row = row.row;
        out.push(serde_json::json!([
            row.depth,
            row.kind,
            row.key,
            row.value,
            row.value_truncated
        ]));
        if row.child_count > 0 {
            stack.push((Some(row.id), 0));
        }
    }
    out
}

/// Two shown values agree: reals as numbers (plistlib prints `1e+16`, Nulis
/// `1e16`; both read back as the same number), anything else as text.
fn same(kind: &Value, ours: &Value, theirs: &Value) -> bool {
    if kind == "real" {
        let number = |value: &Value| {
            value.as_str().and_then(|text| match text {
                "nan" => Some(f64::NAN),
                "inf" => Some(f64::INFINITY),
                "-inf" => Some(f64::NEG_INFINITY),
                _ => text.parse::<f64>().ok(),
            })
        };
        match (number(ours), number(theirs)) {
            (Some(a), Some(b)) => (a.is_nan() && b.is_nan()) || a.to_bits() == b.to_bits(),
            _ => false,
        }
    } else {
        ours == theirs
    }
}

#[test]
fn binary_plists_read_as_plistlib_reads_them() {
    let path = std::env::var("NULIS_BPLIST_CASES").unwrap_or_else(|_| {
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/bplist/plistlib_cases.json"
        )
        .to_owned()
    });
    let cases = std::fs::read_to_string(&path).expect("cases");
    let root = tempfile::tempdir().expect("root");
    let manager = DocumentManager::new(root.path().join("sessions"));
    let mut compared = 0_usize;
    let mut rows_compared = 0_usize;
    let cases: Vec<Value> = serde_json::from_str(&cases).expect("cases");
    for case in &cases {
        let name = case["name"].as_str().expect("name");
        let bytes = base64_decode(case["file"].as_str().expect("file"));
        let file = root.path().join(format!("{name}.plist"));
        std::fs::write(&file, &bytes).expect("write");
        let id = manager.open_file(&file).expect("open").document_id;
        let ours = tree_rows(&manager, &id);
        let theirs = case["rows"].as_array().expect("rows");
        assert_eq!(ours.len(), theirs.len(), "{name}: row count");
        for (number, (a, b)) in ours.iter().zip(theirs).enumerate() {
            let agree = a[0] == b[0]
                && a[1] == b[1]
                && a[2] == b[2]
                && (same(&b[1], &a[3], &b[3])
                    || (a[3].is_null() && b[3].is_null())
                    // A long value is shown shortened: it must start the same.
                    || (a[4] == true
                        && b[3]
                            .as_str()
                            .zip(a[3].as_str())
                            .is_some_and(|(full, shown)| full.starts_with(shown))));
            assert!(agree, "{name}, row {number}: Nulis {a}, plistlib {b}");
        }
        rows_compared += ours.len();
        compared += 1;
        manager.close_document(&id, true).expect("close");
    }
    assert!(compared > 0, "no cases in {path}");
    eprintln!("{compared} files, {rows_compared} rows compared with plistlib");
}

/// Standard Base64, as Python writes it (the test needs no other crate).
fn base64_decode(text: &str) -> Vec<u8> {
    let value = |byte: u8| -> u32 {
        match byte {
            b'A'..=b'Z' => u32::from(byte - b'A'),
            b'a'..=b'z' => u32::from(byte - b'a') + 26,
            b'0'..=b'9' => u32::from(byte - b'0') + 52,
            b'+' => 62,
            b'/' => 63,
            _ => 0,
        }
    };
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    for chunk in text.as_bytes().chunks(4) {
        let pad = chunk.len() - chunk.iter().take_while(|byte| **byte != b'=').count();
        let bits = chunk
            .iter()
            .fold(0_u32, |acc, byte| (acc << 6) | value(*byte));
        let bytes = bits.to_be_bytes();
        out.extend(&bytes[1..4 - pad]);
    }
    out
}
