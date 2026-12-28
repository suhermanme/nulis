# Release checklist

Nulis is currently a locally built application. A public release needs a hosted
CI run and platform-specific signing material. Do not publish CI's unsigned
bundle artifacts as a final release.

## Validate source and dependencies

```sh
npm ci
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
npm run lint
npm run typecheck
npm run test
npm audit --audit-level=high
cargo audit
```

The audit for 0.8.1 (2026-12-29) has zero known vulnerabilities, in Rust and in
npm. RustSec also reports 13 transitive warnings, which `cargo audit` allows:
unmaintained `chrono`, `proc-macro-error`, `ttf-parser`, `zbus_names`, `zvariant`
and `zvariant_derive`; unsound `glib`, `tao` and `tokio`; and yanked versions of
`async-executor`, `clipboard-win`, `field-offset` and `pin-project-lite`. Review their dependency
paths (`cargo tree -i <crate> --target all`) and usage before public distribution.
`paste` left with boa_engine 0.22, and the `fast-float` vulnerability with Boa 0.20.
zbus 5.19.1 fixes RUSTSEC-2026-0724.

The separate `fuzz/` workspace uses nightly Rust and `cargo-fuzz`. Before a
release, run the document model and the binary property list reader for five
minutes each:

```sh
cargo +nightly fuzz run piece_table -- -max_total_time=300
cargo +nightly fuzz run bplist -- -max_total_time=300
```

Add any crashing input as a regression test in the crate that owns the code
(`nulis-document` for `piece_table`, `nulis-core` for `bplist`); see
`fuzz/README.md`. CI also runs both, and `indent_rules`, for 60 seconds each.

## Build and inspect bundles

The CI workflow builds Debian, macOS `.app`, and Windows NSIS artifacts on
their native hosted runners. Review the build logs, install each artifact on
its target OS, test open/edit/save/restart/recovery and keyboard/screen-reader
flows, and compare the artifact hash to the release upload. Run the
performance corpus in `benchmarks/README.md` on target hardware and record
peak resident memory and first-viewport time.

For a local macOS application bundle:

```sh
cd apps/desktop
npx tauri build --bundles app --ci
```

macOS bundles are ad-hoc signed (`bundle.macOS.signingIdentity` is `"-"` in `tauri.conf.json`), locally and in CI. That seals the bundle so Gatekeeper can offer **Open Anyway** under System Settings ▸ Privacy & Security for a downloaded copy, instead of reporting it as damaged; CI verifies the signature on the app and on the copy inside the `.dmg`. For a release without that step, replace `"-"` with an Apple Developer ID identity and provide notarization credentials (`APPLE_SIGNING_IDENTITY`, `APPLE_ID`, and related variables). The installers do not show the license as a click-through agreement: the GPL does not require acceptance to run the program, and its full text is in the application under Help ▸ About Nulis ▸ View License.

## Platform test matrix

`docs/PLATFORM_MATRIX.md` records what CI and people have verified on each operating system. Update it after a check by hand.

## Manual interaction checks (M15–M18, M49, M56–M59)

Automated tests cover the logic; these need a person on each target OS before a milestone in
`IMPROVEMENT_SPEC.md` (M15–M18) or the theme plan in `docs/archive/plans/THEME_IMPLEMENTATION_PLAN.md` (M49) is marked
complete:

- Pointer: double- and triple-click on identifiers, accented text, emoji, tabs, and wrapped lines; drag a selection forward, backward, and across a viewport edge; copy with Option (macOS) or Control; cancel with Escape; confirm a tab drag never starts a text drag.
- IME: compose text next to a selection and after a drag move.
- Line change indicators: unsaved, saved, and deletion markers in every built-in theme and in high-contrast mode; save failure; undo across a save; two panes on one document.
- Workspaces: drag a tab onto each side of the content, split one pane of a workspace, rename it, drag a pane back to the tab strip, resize dividers by pointer and keyboard, restart with one file missing, and use the minimum window size.
- Settings: open from the application menu, the shortcut, the palette, and the toolbar and confirm one window; close with unapplied changes; apply a toolbar change and check the native menu; move the window to a second display, disconnect it, and reopen.
- Assistive technology: tab, pane, divider, toolbar, and settings-section names with VoiceOver, NVDA, and Orca.
- Tree view (M56–M59): switch a property list, an XML file and a binary property list between Tree and Raw or Hex; edit a key, a value, a type, and add, duplicate, move and delete rows in a property list, and an attribute value and element text in XML, checking in Raw that nothing else changed and that Undo restores it; Show in Raw and Show in Hex; a damaged binary property list opens in Hex with the reason; restart with the choice remembered.
- Custom themes (M49): Settings ▸ Appearance ▸ **Duplicate Selected** on a built-in; a color by picker, by typed hex, and by arrow keys, with the panel preview changing and the editor not; the readability notice on a color the floors strengthen, naming the color Nulis will paint; **Save Copy**, then **Save Colors**, **Save Name** and **Save Name & Colors** naming what each writes; **Revert** discarding a draft; **Apply** painting the editor *and* the chrome of every Nulis window (and a built-in painting its own); **Remove Selected** asking first, refusing a built-in, and refusing the theme in use; restart with the copy still listed at the saved colors.

## Publish

Tag and upload only after the signed artifacts have been installed and checked
on supported platforms. Publish checksums, license notices, release notes, and
a private security-reporting channel alongside the downloads. Publishing and
updater metadata are separate approval steps.

Tauri references: [distribution](https://v2.tauri.app/distribute/),
[macOS signing](https://v2.tauri.app/distribute/sign/macos/), and
[Windows signing](https://v2.tauri.app/distribute/sign/windows/).

## Update the Homebrew cask

After the release is published, point `Casks/nulis.rb` at it: set `version` to
the new version and `sha256` to the `Nulis_<version>_universal.dmg` line of the
release's `SHA256SUMS.txt`. Check it from a local tap of your working copy
(Homebrew audits casks only by name), then commit it to `main`:

```sh
brew style Casks/nulis.rb
brew tap nulis/local "$PWD"   # after committing locally; taps read the last commit
brew audit --cask --online nulis/local/nulis
brew untap nulis/local
```

Untap it even when the audit fails: a leftover `nulis/local` tap makes the short name `nulis` ambiguous (*Cask nulis exists in multiple taps*). To audit the published cask, name it in full: `brew audit --cask --online suhermanme/nulis/nulis`.

Users who tapped the repository get the new version with `brew upgrade --cask nulis`.

## What a shipped build depends on

Users install nothing besides Nulis. The core, the interface, the themes, and the help are all inside the executable. The only outside component is the operating system's web engine:

| Platform | Web engine | For the user |
| --- | --- | --- |
| macOS | WebKit, part of macOS | Nothing to install. |
| Windows 11 | WebView2, preinstalled | Nothing to install. |
| Windows 10 | WebView2 | The installer downloads it if it is missing. |
| Linux `.deb` / `.rpm` | WebKitGTK 4.1 | Installed automatically as a package dependency. |
| Linux AppImage | Bundled | Nothing to install. |

On macOS you can confirm that a build links only to system libraries with `otool -L target/release/nulis-desktop`.

## Signing

macOS builds are ad-hoc signed, which lets users allow a downloaded copy with **Open Anyway** (see [INSTALL.md](INSTALL.md#macos)); without a signature macOS reports the app as damaged and offers no way to open it. Builds signed with an Apple Developer ID and notarized, and Windows builds signed with a code-signing certificate, avoid the first-launch prompts.
