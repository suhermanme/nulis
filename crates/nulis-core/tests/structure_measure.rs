//! Measures opening Tree (Plan 7, M56): the time to build the tree of an
//! ~8 MiB property list, an ~8 MiB XML file and a file near the row limit.
//!
//! Ignored by default. The workspace forbids `unsafe`, so there is no
//! counting allocator: peak memory is measured from outside, as the peak
//! resident size with and without building the tree. `NULIS_MEASURE` names
//! one case (plist, xml or rows), and `NULIS_MEASURE_TREE=0` opens the file
//! without building the tree. `NULIS_MEASURE_WRITE=<folder>` also writes
//! each generated file there, to open the same files in the app by hand:
//!
//! ```text
//! cargo test -p nulis-core --release --test structure_measure --no-run
//! NULIS_MEASURE=plist /usr/bin/time -l target/release/deps/structure_measure-* \
//!     --ignored --nocapture
//! ```
//!
//! `one_tree_edit_time_and_memory` (Plan 7, M57) times one Tree edit of
//! that property list, from the request Enter sends to the edited row read
//! again: the edit, the new revision's state, expanded rows found again,
//! the row located and its page read. `NULIS_MEASURE_EDIT=0` does all but
//! the edit, for the peak without it:
//!
//! ```text
//! /usr/bin/time -l target/release/deps/structure_measure-* \
//!     one_tree_edit --ignored --nocapture
//! ```

use nulis_core::{DocumentManager, PathStep, StructureEdit};
use std::fmt::Write as _;
use std::process::Command;
use std::time::Instant;

/// This process's resident size in KiB, as `ps` reports it.
fn resident_kib() -> u64 {
    Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .ok()
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .and_then(|text| text.trim().parse().ok())
        .unwrap_or(0)
}

const TARGET: usize = 8 * 1024 * 1024 - 64 * 1024;

fn plist() -> String {
    let mut text = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<array>\n",
    );
    let mut item = 0_u64;
    while text.len() < TARGET {
        let _ = write!(
            text,
            "\t<dict>\n\t\t<key>Name</key>\n\t\t<string>Item {item} &amp; more</string>\n\t\t<key>Count</key>\n\t\t<integer>{item}</integer>\n\t\t<key>On</key>\n\t\t<true/>\n\t\t<key>Tags</key>\n\t\t<array><string>a</string><string>b</string></array>\n\t</dict>\n"
        );
        item += 1;
    }
    text.push_str("</array>\n</plist>\n");
    text
}

fn xml() -> String {
    let mut text = String::from("<?xml version=\"1.0\"?>\n<catalog>\n");
    let mut item = 0_u64;
    while text.len() < TARGET {
        let _ = write!(
            text,
            "  <book id=\"b{item}\" lang=\"en\">\n    <title>Book {item}</title>\n    <!-- note -->\n    <price currency=\"EUR\">{item}.50</price>\n    <p>Mixed <b>text</b> here</p>\n  </book>\n"
        );
        item += 1;
    }
    text.push_str("</catalog>\n");
    text
}

/// About 990,000 rows: `<a/>` rows under one element.
fn many_rows() -> String {
    let mut text = String::from("<r>");
    for _ in 0..989_000 {
        text.push_str("<a/>");
    }
    text.push_str("</r>");
    text
}

/// A binary property list writer for the measurement: 4-byte offsets and
/// references, objects added in order, containers given by object number.
#[derive(Default)]
struct BinaryWriter {
    bytes: Vec<u8>,
    offsets: Vec<u32>,
}

impl BinaryWriter {
    fn object(&mut self, encoded: &[u8]) -> u32 {
        if self.bytes.is_empty() {
            self.bytes.extend(b"bplist00");
        }
        self.offsets
            .push(u32::try_from(self.bytes.len()).expect("small"));
        self.bytes.extend(encoded);
        u32::try_from(self.offsets.len() - 1).expect("few")
    }
    fn header(high: u8, count: usize) -> Vec<u8> {
        if count < 15 {
            vec![(high << 4) | u8::try_from(count).expect("small")]
        } else {
            let mut out = vec![(high << 4) | 0x0F, 0x12];
            out.extend(u32::try_from(count).expect("count").to_be_bytes());
            out
        }
    }
    fn string(&mut self, text: &str) -> u32 {
        let mut out;
        if text.is_ascii() {
            out = Self::header(0x5, text.len());
            out.extend(text.as_bytes());
        } else {
            let units: Vec<u16> = text.encode_utf16().collect();
            out = Self::header(0x6, units.len());
            for unit in units {
                out.extend(unit.to_be_bytes());
            }
        }
        self.object(&out)
    }
    fn int(&mut self, value: u32) -> u32 {
        let mut out = vec![0x12];
        out.extend(value.to_be_bytes());
        self.object(&out)
    }
    fn container(&mut self, high: u8, count: usize, references: &[u32]) -> u32 {
        let mut out = Self::header(high, count);
        for reference in references {
            out.extend(reference.to_be_bytes());
        }
        self.object(&out)
    }
    fn finish(mut self, top: u32) -> Vec<u8> {
        let table = self.bytes.len() as u64;
        for offset in &self.offsets {
            self.bytes.extend(offset.to_be_bytes());
        }
        self.bytes.extend([0, 0, 0, 0, 0, 0, 4, 4]);
        self.bytes.extend((self.offsets.len() as u64).to_be_bytes());
        self.bytes.extend(u64::from(top).to_be_bytes());
        self.bytes.extend(table.to_be_bytes());
        self.bytes
    }
}

/// About 8 MiB of binary property list: an array of dictionaries like
/// `plist()`'s, each with its own name, count and tags (about 750,000 rows).
fn binary_plist() -> Vec<u8> {
    let mut writer = BinaryWriter::default();
    let keys = ["Name", "Count", "On", "Tags"].map(|key| writer.string(key));
    let on = writer.object(&[0x09]);
    let (a, b) = (writer.string("a"), writer.string("b"));
    let mut items = Vec::new();
    // Each item takes about 80 bytes with its offsets.
    while writer.bytes.len() + writer.offsets.len() * 4 + items.len() * 4 < TARGET - 64 {
        let item = u32::try_from(items.len()).expect("few");
        let name = writer.string(&format!("Item {item} & more"));
        let count = writer.int(item);
        let tags = writer.container(0xA, 2, &[a, b]);
        let mut references = keys.to_vec();
        references.extend([name, count, on, tags]);
        items.push(writer.container(0xD, 4, &references));
    }
    let top = writer.container(0xA, items.len(), &items);
    writer.finish(top)
}

/// About 8 MiB in 64 long UTF-16 strings with emoji: few rows, much text.
fn binary_plist_strings() -> Vec<u8> {
    let mut writer = BinaryWriter::default();
    let chunk = "caf\u{e9} \u{1f600} ".repeat(8_000);
    let strings: Vec<u32> = (0..64).map(|_| writer.string(&chunk)).collect();
    let top = writer.container(0xA, strings.len(), &strings);
    writer.finish(top)
}

/// A few kilobytes that expand to 999,001 rows: 1,000 references to one
/// array of 998 references to one string.
fn binary_plist_shared() -> Vec<u8> {
    let mut writer = BinaryWriter::default();
    let leaf = writer.string("shared");
    let inner = writer.container(0xA, 998, &[leaf; 998]);
    let top = writer.container(0xA, 1_000, &[inner; 1_000]);
    writer.finish(top)
}

fn measure(name: &str, file: &str, text: &[u8], build: bool) {
    let root = tempfile::tempdir().expect("root");
    let path = root.path().join(file);
    std::fs::write(&path, text).expect("write");
    let manager = DocumentManager::new(root.path().join("sessions"));
    let document = manager.open_file(&path).expect("open");
    if !build {
        println!("{name}: opened without building the tree");
        return;
    }
    let before = resident_kib();
    let started = Instant::now();
    let state = manager
        .structure_state(&document.document_id)
        .expect("state");
    let elapsed = started.elapsed();
    let after = resident_kib();
    assert!(state.available, "{name}: {:?}", state.reason);
    let page_started = Instant::now();
    manager
        .structure_children(&document.document_id, state.revision, None, 0, 500)
        .expect("page");
    let page = page_started.elapsed();
    let filter_started = Instant::now();
    let filtered = manager
        .structure_filter(&document.document_id, state.revision, "zzz-no-match")
        .expect("filter");
    let filter = filter_started.elapsed();
    assert_eq!(filtered.matched.len(), 0);
    #[allow(clippy::cast_precision_loss)] // A size for a report.
    let mib = text.len() as f64 / (1024.0 * 1024.0);
    println!(
        "{name}: {mib:.2} MiB, {} rows, open {:.0} ms, first page {:.2} ms, full filter {:.0} ms, resident {} -> {} KiB",
        state.row_count,
        elapsed.as_secs_f64() * 1000.0,
        page.as_secs_f64() * 1000.0,
        filter.as_secs_f64() * 1000.0,
        before,
        after,
    );
}

#[test]
#[ignore = "measurement; run on demand with --release"]
fn opening_tree_time_and_memory() {
    let build = std::env::var("NULIS_MEASURE_TREE").map_or(true, |value| value != "0");
    let only = std::env::var("NULIS_MEASURE").ok();
    let wanted = |case: &str| only.as_deref().is_none_or(|only| only == case);
    let folder = std::env::var_os("NULIS_MEASURE_WRITE").map(std::path::PathBuf::from);
    let keep = |file: &str, text: &[u8]| {
        if let Some(folder) = &folder {
            std::fs::write(folder.join(file), text).expect("write the generated file");
        }
    };
    if wanted("plist") {
        let text = plist();
        keep("big.plist", text.as_bytes());
        measure("plist", "big.plist", text.as_bytes(), build);
    }
    if wanted("xml") {
        let text = xml();
        keep("big.xml", text.as_bytes());
        measure("xml", "big.xml", text.as_bytes(), build);
    }
    if wanted("rows") {
        let text = many_rows();
        keep("rows.xml", text.as_bytes());
        measure("near row limit", "rows.xml", text.as_bytes(), build);
    }
    // Binary property lists near the size limit (M59).
    if wanted("bplist") {
        let bytes = binary_plist();
        assert!(bytes.len() <= 8 * 1024 * 1024, "{} bytes", bytes.len());
        keep("big-binary.plist", &bytes);
        measure("binary plist", "big-binary.plist", &bytes, build);
    }
    if wanted("bplist-strings") {
        let bytes = binary_plist_strings();
        assert!(bytes.len() <= 8 * 1024 * 1024, "{} bytes", bytes.len());
        keep("strings-binary.plist", &bytes);
        measure(
            "binary plist strings",
            "strings-binary.plist",
            &bytes,
            build,
        );
    }
    if wanted("bplist-shared") {
        let bytes = binary_plist_shared();
        keep("shared-binary.plist", &bytes);
        measure("binary plist shared", "shared-binary.plist", &bytes, build);
    }
}

#[test]
#[ignore = "measurement; run on demand with --release"]
#[allow(clippy::too_many_lines)] // One timed sequence, read top to bottom.
fn one_tree_edit_time_and_memory() {
    let edit = std::env::var("NULIS_MEASURE_EDIT").map_or(true, |value| value != "0");
    let text = plist();
    let root = tempfile::tempdir().expect("root");
    let path = root.path().join("big.plist");
    std::fs::write(&path, &text).expect("write");
    let manager = DocumentManager::new(root.path().join("sessions"));
    let document = manager.open_file(&path).expect("open");
    let id = &document.document_id;
    // Tree is open: the top array is expanded, and an item in the middle is expanded and selected.
    let state = manager.structure_state(id).expect("state");
    assert!(state.available);
    let top = manager
        .structure_children(id, state.revision, None, 0, 1)
        .expect("top")
        .rows[0]
        .clone();
    let items = top.row.child_count;
    let middle = items / 2;
    let item = manager
        .structure_children(id, state.revision, Some(top.row.id), middle as usize, 1)
        .expect("item")
        .rows[0]
        .clone();
    let fields = manager
        .structure_children(id, state.revision, Some(item.row.id), 0, 10)
        .expect("fields");
    let count = fields
        .rows
        .iter()
        .find(|row| row.row.key.as_deref() == Some("Count"))
        .expect("Count")
        .clone();
    let expanded = vec![
        vec![PathStep {
            index: 0,
            key: None,
            name: None,
            siblings: 1,
        }],
        vec![
            PathStep {
                index: 0,
                key: None,
                name: None,
                siblings: 1,
            },
            PathStep {
                index: middle,
                key: None,
                name: None,
                siblings: items,
            },
        ],
    ];
    let before = resident_kib();
    let started = Instant::now();
    let (revision, select) = if edit {
        let result = manager
            .structure_edit(
                id,
                state.revision,
                &StructureEdit::SetValue {
                    row: count.row.id,
                    value: "42".into(),
                    format: nulis_core::DataFormat::default(),
                },
            )
            .expect("edit");
        (
            result.document.expect("changed").revision,
            result.select_byte.expect("select"),
        )
    } else {
        (state.revision, count.start_byte)
    };
    let edited = started.elapsed();
    let next = manager.structure_state(id).expect("state after");
    assert_eq!(next.revision, revision);
    let found = manager
        .structure_resolve(id, revision, Some(state.revision), &expanded)
        .expect("resolve");
    assert!(
        found.rows.iter().all(Option::is_some),
        "the expanded rows are found again"
    );
    let located = manager
        .structure_locate(id, revision, select)
        .expect("locate");
    let row = located.ancestry.last().expect("row").clone();
    let parent = located.ancestry[located.ancestry.len() - 2].row.id;
    let page = manager
        .structure_children(id, revision, Some(parent), 0, 500)
        .expect("page");
    let total = started.elapsed();
    let after = resident_kib();
    assert!(page.rows.iter().any(|shown| shown.row.id == row.row.id));
    if edit {
        assert_eq!(row.row.value.as_deref(), Some("42"));
    }
    #[allow(clippy::cast_precision_loss)] // A size for a report.
    let mib = text.len() as f64 / (1024.0 * 1024.0);
    println!(
        "edit{}: {mib:.2} MiB, {} rows, edit {:.0} ms, edit to updated row {:.0} ms, resident {} -> {} KiB",
        if edit { "" } else { " skipped" },
        next.row_count,
        edited.as_secs_f64() * 1000.0,
        total.as_secs_f64() * 1000.0,
        before,
        after,
    );
}

/// One XML edit (M58): the title text of the book in the middle of the
/// 7.94 MiB catalog, with the catalog and that book expanded, through the
/// reads Tree makes to show the updated row.
#[test]
#[ignore = "measurement; run on demand with --release"]
#[allow(clippy::too_many_lines)] // One timed sequence, read top to bottom.
fn one_xml_edit_time_and_memory() {
    let text = xml();
    let root = tempfile::tempdir().expect("root");
    let path = root.path().join("big.xml");
    std::fs::write(&path, &text).expect("write");
    let manager = DocumentManager::new(root.path().join("sessions"));
    let document = manager.open_file(&path).expect("open");
    let id = &document.document_id;
    let state = manager.structure_state(id).expect("state");
    assert!(state.available, "{:?}", state.reason);
    let catalog = manager
        .structure_children(id, state.revision, None, 0, 10)
        .expect("top")
        .rows
        .into_iter()
        .find(|row| row.row.key.as_deref() == Some("catalog"))
        .expect("catalog");
    let books = catalog.row.child_count;
    let middle = books / 2;
    let book = manager
        .structure_children(id, state.revision, Some(catalog.row.id), middle as usize, 1)
        .expect("book")
        .rows[0]
        .clone();
    let title = manager
        .structure_children(id, state.revision, Some(book.row.id), 0, 10)
        .expect("fields")
        .rows
        .into_iter()
        .find(|row| row.row.key.as_deref() == Some("title"))
        .expect("title");
    let top_index = manager
        .structure_children(id, state.revision, None, 0, 10)
        .expect("top")
        .rows
        .iter()
        .position(|row| row.row.id == catalog.row.id)
        .expect("catalog index");
    let top_count = manager
        .structure_children(id, state.revision, None, 0, 10)
        .expect("top")
        .total;
    let catalog_step = PathStep {
        index: u32::try_from(top_index).expect("index"),
        key: None,
        name: Some("catalog".into()),
        siblings: top_count,
    };
    let expanded = vec![
        vec![catalog_step.clone()],
        vec![
            catalog_step,
            PathStep {
                index: middle,
                key: None,
                name: Some("book".into()),
                siblings: books,
            },
        ],
    ];
    let before = resident_kib();
    let started = Instant::now();
    let result = manager
        .structure_edit(
            id,
            state.revision,
            &StructureEdit::SetValue {
                row: title.row.id,
                value: "A changed title".into(),
                format: nulis_core::DataFormat::default(),
            },
        )
        .expect("edit");
    let revision = result.document.expect("changed").revision;
    let select = result.select_byte.expect("select");
    let edited = started.elapsed();
    let next = manager.structure_state(id).expect("state after");
    assert_eq!(next.revision, revision);
    let found = manager
        .structure_resolve(id, revision, Some(state.revision), &expanded)
        .expect("resolve");
    assert!(
        found.rows.iter().all(Option::is_some),
        "the expanded rows are found again"
    );
    let located = manager
        .structure_locate(id, revision, select)
        .expect("locate");
    let row = located.ancestry.last().expect("row").clone();
    let parent = located.ancestry[located.ancestry.len() - 2].row.id;
    let page = manager
        .structure_children(id, revision, Some(parent), 0, 500)
        .expect("page");
    let total = started.elapsed();
    let after = resident_kib();
    assert!(page.rows.iter().any(|shown| shown.row.id == row.row.id));
    assert_eq!(row.row.value.as_deref(), Some("A changed title"));
    #[allow(clippy::cast_precision_loss)] // A size for a report.
    let mib = text.len() as f64 / (1024.0 * 1024.0);
    println!(
        "xml edit: {mib:.2} MiB, {} rows, edit {:.0} ms, edit to updated row {:.0} ms, resident {} -> {} KiB",
        next.row_count,
        edited.as_secs_f64() * 1000.0,
        total.as_secs_f64() * 1000.0,
        before,
        after,
    );
}
