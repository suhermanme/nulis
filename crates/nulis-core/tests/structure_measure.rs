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

use nulis_core::DocumentManager;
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

fn measure(name: &str, file: &str, text: &str, build: bool) {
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
    let keep = |file: &str, text: &str| {
        if let Some(folder) = &folder {
            std::fs::write(folder.join(file), text).expect("write the generated file");
        }
    };
    if wanted("plist") {
        let text = plist();
        keep("big.plist", &text);
        measure("plist", "big.plist", &text, build);
    }
    if wanted("xml") {
        let text = xml();
        keep("big.xml", &text);
        measure("xml", "big.xml", &text, build);
    }
    if wanted("rows") {
        let text = many_rows();
        keep("rows.xml", &text);
        measure("near row limit", "rows.xml", &text, build);
    }
}
