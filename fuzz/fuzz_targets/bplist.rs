//! Binary property lists from untrusted bytes (Plan 7, M59): no input may
//! panic, hang or use unbounded memory. Every row of a tree that is built
//! must name bytes inside the file and have a path.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    // Most inputs are refused at the magic: give half of them a valid one.
    let mut bytes = data.to_vec();
    if bytes.first().is_some_and(|byte| byte & 1 == 0) {
        bytes.splice(..bytes.len().min(8), *b"bplist00");
    }
    if let Err(reason) = nulis_core::read_binary_plist_tree(&bytes) {
        // A refusal is fine; a tree whose rows do not hold together is a bug.
        assert!(!reason.starts_with("inconsistent:"), "{reason}");
    }
});
