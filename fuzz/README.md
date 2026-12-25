# Fuzzing

Run the targets with the nightly Rust toolchain and `cargo-fuzz`:

```sh
cargo install cargo-fuzz
cargo +nightly fuzz run piece_table -- -max_total_time=300
cargo +nightly fuzz run indent_rules -- -max_total_time=300
cargo +nightly fuzz run bplist -- -max_total_time=300
```

- `piece_table` compares arbitrary byte replacements against a byte-vector model.
- `indent_rules` runs every indentation rule family on arbitrary text.
- `bplist` reads arbitrary bytes as a binary property list (Plan 7, M59) and reads every row of any tree it builds. It gives half of its inputs the `bplist00` magic, so they get past the first check. Seeds are in `corpus/bplist/`: files written by Python's `plistlib` and Apple's `plutil`, from `crates/nulis-core/tests/bplist/plistlib_cases.json`. No input may panic, hang or use unbounded memory, and a row must never name bytes outside the file.

Crashing inputs are saved under `fuzz/artifacts/<target>/`. Add a minimized regression test to the crate that owns the code before fixing a finding. The normal workspace test suite also runs deterministic generated cases without a nightly toolchain: edit sequences for the piece table, and every prefix and many byte mutations of binary property lists (`nulis-core`, `structure/bplist_tests.rs`).
