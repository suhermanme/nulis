# Architecture decision record

## ADR-0001 — Rust headless core with a thin Tauri adapter

**Status:** Accepted (M00)

The core is a Rust workspace independent of Tauri. Tauri commands translate versioned DTOs and delegate to `nulis-core`. This permits alternative UIs, core tests without a webview, and a narrow native security boundary.

## ADR-0002 — Byte-addressed storage with 64-bit offsets

**Status:** Accepted (M00)

Canonical storage is bytes and every persistent file position is `u64`. Text character/grapheme/line mapping is derived through encoding-aware indexes. This preserves malformed input, supports binary editing, and avoids 32-bit limits.

## ADR-0003 — Piece tree over immutable source and append-only add storage

**Status:** Implemented in M01

Use a deterministic implicit treap with aggregate byte lengths over immutable original and append-store pieces. File-backed sources expose positional bounded reads; opening reads metadata only. Piece-local newline aggregates may be added after the sparse index measurements show whether maintaining them on every edit is worthwhile.

## ADR-0009 — Safe replacement uses reviewed platform primitives

**Status:** Implemented in M01

Safe-save output uses an exclusively created sibling temporary, output-length validation, file sync, a second concurrent-change check, and `tempfile` persistence. Existing destinations use atomic replacement (`rename` on Unix and `MoveFileExW` with replacement on Windows); new destinations use a no-clobber path. Nulis never implements replacement as delete-then-rename. `tempfile` 3.x is MIT/Apache-2.0 and supports the workspace's Rust baseline.

## ADR-0010 — Recovery stores public piece snapshots after add-buffer sync

**Status:** Implemented in M01

Recovery manifests contain versioned source ranges, source identity, and append-store metadata rather than private treap nodes or copied source bytes. The append store is synced before the manifest is atomically replaced. Reopen validates source identity and all ranges; an append tail not referenced by the last committed manifest is allowed and can be reclaimed later.

## ADR-0011 — UI reads bounded revisioned viewport snapshots

**Status:** Implemented as the M02 foundation

The desktop UI receives opaque document IDs and byte-capped viewport snapshots, never the complete authoritative document. Mutation commands carry the observed revision and fail when stale. Viewport cursors include byte, line, and long-line continuation state. Selection state is a vector of independent anchor/active byte ranges even while the initial UI exposes one caret. JSON represents every 64-bit coordinate and revision as a decimal string; TypeScript uses `bigint` for arithmetic and never narrows it to `number`.

## ADR-0012 — Native file selection is narrow and storage remains core-owned

**Status:** Implemented in M02

The desktop uses the official Tauri dialog plugin only to select open and save paths and grants only its open/save-dialog permissions. Selected open paths pass to centralized `file.open`; selected save destinations pass to `file.saveAs`, while `file.save` reuses the core-owned source path. The Rust core opens immutable sources without materializing them, creates append stores in the platform application-data session directory, and performs fingerprint-checked atomic saves. The webview receives bounded decoded viewport data and path selections, not general filesystem authority or whole-file content. Version 2.2.0 of the dialog plugin is pinned because it supports the workspace Rust baseline; upgrades require an explicit toolchain compatibility review.

## ADR-0013 — Clipboard transfer is bounded and cut is copy-before-delete

**Status:** Implemented in M02 for the primary text selection

The core returns at most 8 MiB of selected text together with the revision it observed. The UI receives only native text-write permission; it cannot read or clear the system clipboard and has no image/HTML clipboard capabilities. Cut first completes the clipboard write and only then requests deletion against the returned revision. A failed clipboard write leaves the document unchanged, while an intervening edit causes stale-revision rejection instead of deleting unexpected content. Invalid UTF-8 is surfaced explicitly when represented with replacement characters.

## ADR-0014 — View navigation uses bounded observed checkpoints

**Status:** Implemented in M02

Document sessions retain at most 8,192 known line-start coordinates gathered from bounded snapshots. Arbitrary byte reveal and one-based line lookup scan from the nearest known coordinate with a fixed 64 KiB buffer; edits clear the coordinates. A complete per-line table is deliberately excluded because it would make memory proportional to line count. The tradeoff is that a first random jump into an unvisited region can take linear time while remaining bounded in memory; future background indexing may add cancellable acceleration without changing the viewport API.

## ADR-0015 — Streaming regex requires a finite match bound

**Status:** Implemented in M04

Literal and regex search use 64 KiB random-access windows with only pattern-sized overlap. A regex is accepted only when static analysis proves a finite maximum match width no larger than 1 MiB. This supports bounded multiline expressions while rejecting unbounded quantifiers that could otherwise require retaining an arbitrarily large candidate or produce incorrect results at a window boundary. Search result pages, recursive file counts, Replace All match counts, and replacement bytes each have explicit caps. Regex anchors receive surrounding source context so chunk edges do not become false document or line boundaries.

## ADR-0016 — Rectangles remain descriptors, not expanded selections

**Status:** Implemented in M05

Rectangular selection state stores two byte corners plus logical lines and scalar columns in one fixed-size descriptor. Line-local byte ranges are derived only for rendering or an editing operation and are capped at 100,000 rows; they never become authoritative entries in the 1,024-element normal selection vector. This keeps idle selection state constant-size for extremely tall blocks while allowing atomic piece-table batches, row-distributed paste, encoding-aware columns, and virtual-space padding. Display-cell semantics for tabs remain a future renderer enhancement; the authoritative column unit is a decoded scalar.

## ADR-0017 — Syntax trees are viewport-scoped and language modules are declarative

**Status:** Implemented in M06

Tree-sitter parses only the byte-capped viewport window and the resulting tree is discarded after bounded highlights, folds, symbols, and bracket pairs are extracted. Nulis does not retain a full-document parse tree because that would make syntax memory proportional to file size and complicate edits across multi-gigabyte documents. Language modules register detection metadata and declarative node-kind mappings behind `nulis-syntax`; storage and UI code know only stable language IDs and token DTOs. JSON is built in to exercise the contract, while plain text remains a zero-parser fallback. The known tradeoff is window-local structural context, accepted in favor of deterministic resource limits.

## ADR-0018 — Workspace traversal and session persistence remain core-owned

**Status:** Implemented in M08

The desktop may choose a workspace root through the native dialog, but enumeration and file resolution belong to `nulis-filesystem` behind centralized commands. Requests use relative paths, reject roots and parent components, check every component for symlinks, and return one bounded sorted directory at a time. This preserves the narrow webview boundary and prevents the explorer from acquiring ambient filesystem access.

Workbench composition is persisted separately from authoritative document/recovery state. A versioned, size-capped session records only the workspace root, source-backed open paths, active/split paths, sidebar layout, panel, and view modes. It is validated and atomically replaced below application data. Opaque document IDs are never persisted; startup reopens each path and constructs a fresh mapping. Untitled recovery remains the responsibility of the durable recovery system rather than this layout snapshot.

## ADR-0019 — Comparison is paged and merge reuses document transactions

**Status:** Implemented in M09

Text diff is exact within explicitly bounded line windows rather than retaining a full-document edit graph. Binary diff and file equality stream fixed-size chunks. This preserves source-size-independent memory and makes incomplete comparison explicit through continuation cursors; the accepted tradeoff is that alignment is recalculated at page boundaries. Compare coordinates stay byte-native and lossless across IPC.

A merge hunk is not a second mutation system. The core reads a capped source range, verifies the target revision, and applies one ordinary piece-table replacement so undo/redo, bookmark relocation, selection state, and navigation invalidation remain consistent. Folder traversal is separately capability-owned by `nulis-filesystem`, is deterministic and capped, and never follows symbolic links.

## ADR-0020 — Automation is bounded data before executable code

**Status:** Accepted for M11

Recorded macros are versioned command-and-JSON sequences, not source code. Validation caps action count, aggregate bytes, per-action arguments, and JSON depth before playback. Only an explicit recordable-command allowlist is captured after successful command execution and the same allowlist is enforced again during playback, preventing tampered storage from acquiring unrelated command capabilities. Observed editor revisions become a reserved placeholder that is resolved from authoritative document state immediately before replay, so macros do not weaken stale-write protection. The library is atomically persisted below application data with 128-macro and 1 MiB total caps. Playback invokes the existing command registry serially with one inherited context, checks cancellation between actions, stops at the first failure, and does not retain command results.

Scripts request capabilities but receive only a separate host-created grant. The initial grant model is deny-by-default, command execution requires an exact allowlist match, and resource budgets cover source, memory, wall time, host calls, and output. The contract intentionally defines no ambient filesystem, network, process, environment, credential, terminal, or remote access. A runtime may be selected only if it can enforce these limits and route every host operation through the grant.

## ADR-0021 — Sandboxed scripts use a reduced raw Rhai engine

**Status:** Accepted for M11

Nulis pins Rhai 1.26.1 and creates only `Engine::new_raw`, without a standard package or module resolver. Cargo features compile out modules, arrays, maps, closures, custom syntax, and script-defined functions. Scripts retain variables, conditions, loops, primitive operators, bounded strings, and eight explicitly registered `nulis_*` functions; structured host arguments and results cross as bounded JSON strings. This is intentionally smaller than general-purpose Rhai and keeps native authority visible at registration sites.

Each run validates that the host-created grant is a subset of the script request, applies deterministic operation fuel plus elapsed-time and cancellation checks, and caps variables, expression depth, interned strings, string size, host calls, JSON depth/bytes, and output. A host adapter receives the same execution guard so it can cooperatively stop bounded native work. The structural-memory budget determines the maximum string payload; removing collections and script functions prevents recursive data or call-stack amplification. Persistence keeps definitions and approvals separate, definition changes revoke approval, and core adapters expose only bounded document/workspace/settings/message operations plus the audited macro-safe command set.

## ADR-0022 — Plugins use disposable JavaScript worker processes

**Status:** Accepted for M12

Nulis executes API-v1 plugins in a fresh child process per activation rather than loading third-party native code or evaluating it in the long-lived core. The desktop executable doubles as the worker entry point, avoiding a separately packaged sidecar while keeping the GUI/webview and core orchestration out of the plugin process. A pinned Boa 0.19.1 engine is used without its runtime layer, so the JavaScript realm receives no Node, Web, module-loader, filesystem, network, process, environment, or native IPC facilities.

Packages are folders containing a strict manifest and one self-contained JavaScript entry. Installation copies only those validated files. User grants are persisted separately against a SHA-256 digest of both files; a byte change invalidates approval. Contributions are visible only while approved, runtime command registrations must exactly equal manifest declarations, and returned host-operation requests are authorized again at the core boundary. The first stable permission is deliberately narrow (`showMessage`). Process death, parent-enforced deadlines/cancellation, engine limits, and bounded JSON isolate failures; OS-level per-worker memory quotas and signed distribution remain M14 work.

## ADR-0023 — Customization is validated command data, not UI-specific behavior

**Status:** Accepted for M13

Appearance, keybindings, File-menu entries, and toolbar entries live in one schema-versioned native document. Shortcuts use a portable `Primary`/`Shift`/`Alt` grammar and every configurable action remains a command ID resolved against current core descriptors. The browser menu, macOS native menu, toolbar, and keyboard dispatcher project the same document, preventing separate shortcut or menu action paths from drifting. Storage is size/count bounded, strictly validated, and atomically replaced.

Themes likewise remain declarative immutable data. A fixed complete semantic vocabulary avoids partially themed surfaces and runtime fallback ambiguity. User installation accepts only explicitly selected, bounded regular JSON files, rejects built-in shadowing and duplicate IDs, and copies validated data under application control. Arbitrary CSS, scripts, imports, URLs, and plugin execution are not part of the theme contract.

## ADR-0004 — Commands are the application action boundary

**Status:** Accepted (M00)

Menus, shortcuts, palette entries, macros, and plugins invoke registered commands. The registry validates globally unique IDs and exposes metadata independently from handlers.

## ADR-0005 — Layered JSON settings with schema versions

**Status:** Accepted (M00)

Settings merge in order: defaults, user, workspace, language. Each persisted document carries a schema version and migrations run before values enter the store. JSON is chosen for frontend tooling and editable representation.

## ADR-0006 — Versioned JSON-compatible IPC contracts

**Status:** Accepted (M00)

M00 uses serde DTOs mirrored in a single TypeScript contract module, with an explicit protocol version and contract tests. A generated schema is planned before the contract grows substantially.

## ADR-0007 — Plugins begin out-of-process/capability-first

**Status:** Accepted as design direction

The API uses manifests, activation events, permissions, and serializable messages. Native in-process plugins are excluded from the default trust model. An embedded script runtime may be used only with explicit host capabilities and resource budgets.

## ADR-0008 — Centralized identity

**Status:** Accepted (M00)

Human name, package names, and `com.nulis.editor` live in root/package/Tauri configuration and the core application descriptor. Platform-specific code consumes these values rather than scattering identifiers.

## ADR-0009 — Line change markers reuse theme status colors

**Status:** Accepted (M16), to be revisited

The line change indicator needs distinct unsaved, saved, and deletion markers. Adding three required theme keys would invalidate every installed user theme and the 97 converted built-ins. Markers therefore map to each theme's existing `ui.danger` (unsaved), `ui.success` (saved), and `ui.danger` (deletion) colors through the `--lci-*` CSS variables. Unsaved and saved lines are both thin solid bars, red then green, by user request; deletions are a notch. Because the two bars differ only in color, the state is also given in each marker's tooltip and in the status bar, and forced-colors mode keeps a solid versus outlined bar. Dedicated optional theme keys can be added later without breaking stored themes.

## ADR-0010 — Settings is a second window with a per-window command allowlist

**Status:** Accepted (M18)

Tauri application commands are callable from every window. Rather than give the Settings webview the editor's boundary, the adapter checks the calling window's label on each command: Settings may run eight customization, theme, and listing commands and nothing that reads or changes documents, the workspace, the terminal, or remote profiles. Its frame is persisted and bounds-checked natively so the webview needs no window-management permissions.

## ADR-0011 — Most languages are lexer tables, not grammars

**Status:** Accepted

Broad language coverage through Tree-sitter would add a pinned grammar crate per language, several megabytes of generated parsers, and grammars that do not exist or are unmaintained for some targets (Batch, VBScript, AppleScript, Oracle SQL). A table-driven lexer gives comments, strings, numbers, keywords, types, calls, brackets, and brace folds for a language in a few dozen lines of data with no dependency. It cannot provide symbols or grammar-accurate constructs; a language that needs those can still register a Tree-sitter module under the same ID.

## ADR-0012 — Places may list any directory

**Status:** Accepted

The opened-folder explorer is confined to a canonical root and refuses symlinks. A Places view in the style of other editors has to reach the whole machine, so `places.list` accepts any absolute path. This does not widen what the editor window can read: `file.open` already opens any path. Listings stay bounded, expose names and sizes only, and remain unavailable to the Settings window.

## ADR-0013 — Pages are laid out once, in the core, for both Print and PDF

**Status:** Accepted (M36–M39)

Printing through the webview alone would mean rendering the whole document as HTML, which fails on files larger than memory and lays out pages differently on each system's engine. Instead `nulis-print` paginates in Rust: a streaming `Paginator` reads the document in bounded windows (64 KiB with highlighting, 256 KiB without) and produces pages of rows on a fixed grid of character cells. Export to PDF writes those pages straight to disk with `pdf-writer`, one object at a time, so memory stays flat at any size. Print sends the same pages, as text pieces placed on the grid, to a separate Print Preview window that draws them as fixed-size HTML pages and calls the system print dialog. Both therefore break lines and pages identically.

Consequences: pages use one bundled font (JetBrains Mono, embedded whole) with installed TrueType fonts as fallback and no text shaping, so joined and reordering scripts do not print correctly. Print keeps its pages in memory until the preview closes, so it stops at 5,000 pages; Export to PDF has no page limit. The Print Preview window may read only the prepared pages, or the Markdown text of the document the editor chose, and cannot open, save, or export. Page Setup values are stored with the other view preferences in the editor and checked by the core on every use; they are not part of `settings.json`.

## ADR-0014 — Language features are capabilities with providers

**Status:** Accepted (M41, plan 4; approved 2026-10-23)

Language-specific behavior is spread over ID checks: `ToolKind` in the core, its copies in TypeScript and the native menu, and `languageId === "markdown"` in the interface. A new pure crate, `nulis-language`, defines capability kinds (highlight, comment, indentation, completion, diagnostics, format, compact, preview, commands, symbols), provider traits, and a registry that resolves providers per language. The interface receives a capability descriptor per document instead of a language ID to compare. Mature algorithms (the JSON/XML/YAML/plist tools, the lexers) stay where they are and are registered as built-in providers. Consequences: one extra crate and an IPC change; adding a language feature no longer touches unrelated editor code. Details: `LANGUAGE_CAPABILITIES.md`.

## ADR-0015 — Indentation and completion run in the core, without a language server

**Status:** Accepted (M41, plan 4; approved 2026-10-23)

The interface holds only a viewport, and edits are revision-checked core commands. Auto-indent (`editor.newline`, outdent-on-type) and completion (`completion.request`) are therefore core commands that read bounded context from the piece table, apply to every caret, and record one undo step. Indentation rules are data evaluated with the linear-time `regex` crate; completion starts from document words, the lexer keyword tables, and built-in snippets. A language server can add providers later but is never required.

## ADR-0016 — Language servers are opt-in, user-configured processes

**Status:** Accepted (M41, plan 4; approved 2026-10-23)

One LSP client (`nulis-lsp`) adapts servers into the same capability contracts. Nulis bundles no servers. A server runs only when the user configures its exact program and arguments in user settings and approves it; workspace files and plugin manifests cannot start one. This keeps packaging unchanged and prevents an opened repository from running code.

## ADR-0017 — External language plugins are declarative first

**Status:** Accepted (M41, plan 4; approved 2026-10-23)

Plugin API v2 adds `contributes.languages`: associations, comments, brackets, lexer tables, indentation rules, keywords and snippets, as bounded, validated data with no code. Executable providers, if added, run only in the existing worker sandbox for whole-document validate/format with user-approved permissions, never per keystroke and never in the webview. API v1 manifests remain valid; Nulis versions that know only v1 reject v2 manifests.

## ADR-0024 — Contrast floors stay, and the panel reports what they paint

**Status:** Accepted (M49 follow-up; owner decision 2026-10-25, from manual acceptance)

Manual acceptance picked `#ff9300` for the text selection, saved it, saw the theme file keep it, and saw the editor paint `#43586B` instead — it read as a save that failed. Four tokens (`editor.selection`, `ui.mutedText`, `ui.icon`, `ui.iconDisabled`) are measured against contrast floors on load, and only those four, so an adjacent pick such as `editor.gutter` paints exactly as typed and the asymmetry is invisible. Removing the floors was considered and refused: they are why the selection, secondary text and icons stay legible in the 97 converted palettes, and dropping them would let an authored theme paint text you cannot read. The remedy is reporting, not a new rule. `Theme::ensure_readable` now returns the colors it strengthened, the read-only `theme.readable` answers the same for an unsaved draft, the panel marks each affected row (**Nulis paints #43586B — Editor Selection stays readable. Your color is saved as typed.**), and the preview box paints the floors-applied palette so preview and editor agree. The contract is unchanged: `theme.save` stores the author's hex untouched, and the floors stay on the read path, exactly as in M33. Consequences: one additive IPC command, deliberately not a mutation (it stores nothing, so it never triggers the other window's reload), and Help text in `USER_GUIDE.md` giving the readable-pick rule.

## ADR-0025 — Theme colors paint every window; the "Apply theme colors" switch is removed

**Status:** Accepted (M49 follow-up; owner decision 2026-10-25, from manual acceptance)

The Appearance panel carried a checkbox beside **Apply**: the theme select plus **Apply** always repainted the editor, and the switch decided whether the theme's colors also exported onto the window root, which is every Nulis window's chrome and the theme across restarts. Its panel default was off while the core's default was on, so a user who pressed **Apply** and left the box alone saw the editor recolor and the window chrome stay behind, with nothing naming the difference. The owner read it as a third apply control and asked for it to go. Applying a theme now always paints the editor and every window: a user theme marks the window root `data-custom="true"`, built-ins export their own palette so their chrome never shifts, and the export is read back from storage at start. `applyUiTheme` leaves the frontend appearance DTO, which is a DTO change, so the IPC protocol moved from 47 to 48. `nulis-settings` keeps the field as `#[serde(default, skip_serializing_if = "Not::not")]`: `deny_unknown_fields` would refuse the documents the switch-era builds wrote, and skipping the off value keeps documents this build writes loadable by a build that predates the switch, which matters because builds share the one application-data store. Consequences: one control per action in the panel; the stored flag decides nothing and is dropped by frontend normalization; a pre-48 build sees no unknown field in a current document.

## ADR-0026 — The minimum Rust is 1.90, checked in CI

**Status:** Accepted (M51, plan 6; owner decision 2026-10-26: keep a minimum version)

`rust-version` said 1.82, but nothing built with 1.82, and it no longer could: Rust 1.82 cannot even parse the manifest of `cssparser-macros` 0.7.1, an edition-2024 crate in the lock. Among the locked dependencies, Tauri 2.12 (`tauri`, `tauri-runtime`, `tauri-utils`, `tauri-build` and the Tauri plugins) and `tree-sitter-language` 0.1.9 declare the highest minimum, 1.90, and `cargo +1.90 check --workspace --all-targets --locked` passes, so 1.90 is the true floor. A new CI job reads `rust-version` from `Cargo.toml` and runs `cargo check` with exactly that toolchain, so the declared version and the tested one cannot drift. Consequences: clippy tailors its lints to the declared minimum, so raising it enabled `manual_is_multiple_of` (two call sites fixed, both with a divisor that is never zero). The constraint that kept M37 from subsetting fonts (`subsetter` 0.2 needs 1.85) no longer applies. A dependency bump that raises the floor fails the new job, and the fix is to raise `rust-version` here and say why.

**Amended (2026-12-25): 1.91.** `boa_engine` 0.22, the plugin host's JavaScript engine (Dependabot #20), declares Rust 1.91, so `rust-version` is 1.91. Rust 1.91 was released in October 2025.


## ADR-0027 — The structure tree is a view; its edits are splices

**Status:** Accepted (plan 7; owner approval 2026-12-25)

Property lists and XML get a Tree mode beside the text editor. A tree editor usually keeps a model of the document and writes the whole file back from it, which drops comments, rewrites whitespace, quoting and key order, and turns a one-value change into a whole-file diff. In Nulis the text stays the only source of truth: the core derives a bounded, flat index from the text at one revision, and the interface asks for pages of rows by revision. A tree edit (from M57) becomes a set of byte splices over the original text, validated in memory first and applied with `replace_many` as one undo step, so every byte outside the edited ranges is unchanged and Undo, recovery and other panes work exactly as for typing. Requests name their revision and are refused when stale; the core enforces Read-Only. The index is built only when Tree is shown, without holding the sessions lock, and keeps only the current revision. No DTD is fetched and no custom entity expanded. Consequences: no new dependency (the existing tokenizer and plist checks are reused); a new `Structure` capability so JSON or YAML could follow; moving or deleting rows must decide which comments go with them (rules in `IMPROVEMENT_PLAN_7.md` §4.12); and the mode is remembered only when the user chooses it, in a new optional session field. Details: `IMPROVEMENT_PLAN_7.md`.

## ADR-0028 — UTF-16 files are converted on opening, never when that loses something

**Status:** Accepted (2026-12-29)

UTF-16 files opened as unreadable bytes. The piece table, search, syntax and every coordinate work on bytes that contain ASCII as single bytes, so reading UTF-16 in place would have touched all of them. Instead a file that begins with a UTF-16 byte order mark is converted to a private UTF-8 copy when it opens, and back when it is saved, with the same byte order and mark. The conversion is strict: a file with a lone surrogate or an odd length, or one that begins like UTF-32, is not converted and opens as its bytes, as before, so opening and saving never changes a file by itself. Without a mark nothing is guessed. Consequences: opening reads the whole file once, so conversion stops at 256 MiB; each save converts the file again; offsets and the size shown are those of the UTF-8 text; the hexadecimal view and the encoding list are not available for these files; and a checkpoint records the file's encoding, so an older Nulis refuses that checkpoint instead of saving UTF-8 over a UTF-16 file.
