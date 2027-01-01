<div align="center">

# vibe-style

Check Rust and Swift source. Apply compiler-validated Rust fixes and Swift numeric formatting.

[![License](https://img.shields.io/badge/License-GPLv3%20or%20later-blue.svg)](LICENSE)
[![Docs](https://img.shields.io/badge/docs-OpenWiki-blue)](openwiki/quickstart.md)
[![Release](https://github.com/acg-box/vibe-style/actions/workflows/release.yml/badge.svg)](https://github.com/acg-box/vibe-style/actions/workflows/release.yml)

[Quick start](#quick-start) · [Style Rules](#style-rules) · [Development](#development)

</div>

## Quick Start

Install the published crate with stable Rust and list the checks in your version.

```sh
cargo install vibe-style --locked
vstyle coverage
```

Run `vstyle curate --language rust --workspace` in a Rust workspace to see findings. See [installation](#installation) for prebuilt binaries and the Codex skill.

## Style Rules

<a id="feature-highlights"></a>

### Rust and Swift Style Checks

- Check Rust module layout, imports, generics, types, logging, spacing, and tests.
- Check Swift syntax in SwiftPM packages and mixed Cargo workspaces.
- Use `curate` to report violations, `tune` to apply supported fixes, and
  `coverage` to list the implemented rules.
- Select Cargo packages, workspace scope, and feature flags. Each Rust file belongs
  to its most specific workspace member. File discovery follows Git ignore rules
  and includes untracked sources.
- Validate Rust binding changes with Cargo checks. If a fix or semantic-validation
  error occurs, `tune` restores its own edits and reports conflicts with external saves.
- Run checks in CI with the composite GitHub Action.

<details>
<summary>Rule catalog</summary>

**File structure**

- `RUST-STYLE-FILE-001` — Use flat module files instead of `mod.rs`.

**Module layout**

- `RUST-STYLE-MOD-001` — Keep top-level item order as `mod`, `use`, `macro_rules!`, `type`, `const`, `static`, `trait`, `enum`, `struct`, `impl`, `fn`.
- `RUST-STYLE-MOD-003` — Place non-`async` functions before `async` functions at the same visibility.
- `RUST-STYLE-MOD-004` — Place module documentation inside the module with `//!`.
- `RUST-STYLE-MOD-005` — Keep each type adjacent to its first `impl`, with no blank line between them.
- `RUST-STYLE-MOD-008` — Place public items before non-public items of the same kind.

**Imports and paths**

- `RUST-STYLE-IMPORT-001` — Group standard-library imports first, third-party imports second, and local or workspace imports last.
- `RUST-STYLE-IMPORT-002` — Separate import groups with one blank line. Keep each group compact and omit group headers.
- `RUST-STYLE-IMPORT-004` — Use qualified paths for free functions and macros.
- `RUST-STYLE-IMPORT-005` — In `error.rs`, do not add `use` imports.
- `RUST-STYLE-IMPORT-006` — Keep `use` items only at file top level or module top level.
- `RUST-STYLE-IMPORT-007` — Use explicit imports. Expand a glob when its bindings are known. Remove an unused private `use super::*` from a test-only `tests` module.
- `RUST-STYLE-IMPORT-008` — For non-function, non-macro symbols in type paths and `#[derive(...)]` attributes, prefer unqualified usage with `use` imports when unambiguous. Keep fully qualified paths when ambiguous.
- `RUST-STYLE-IMPORT-009` — Qualify conflicting bindings and mixed references to different paths with the same name. Preserve an ambiguous import when its intended target cannot be resolved.
- `RUST-STYLE-IMPORT-010` — Use crate-absolute paths for parent-module imports when the module owner is known.
- `RUST-STYLE-IMPORT-011` — Order `#[derive(...)]` entries like imports: `std`/`core`/`alloc` first, then third-party derives, then workspace derives; alphabetize within each group.
- `RUST-STYLE-IMPORT-012` — Do not add crate keep-alive imports `use dep as _;` unless another path in the same package uses that crate.
- `RUST-STYLE-IMPORT-013` — Normalize nested import trees and group local module re-exports. For example, write `use a::{b::{self, c}}` for `use a::{b, b::c}`.
- `RUST-STYLE-IMPORT-014` — Remove named import aliases when their uses can be qualified safely. For an unconditional private alias of a crate module, tune can qualify references in child files before it removes the alias from its owner. It keeps files shared by different targets unchanged for this rewrite.
- `RUST-STYLE-IMPORT-015` — Use `as _` for traits needed only for method resolution and a named import for traits referenced by name.

**Types and generics**

- `RUST-STYLE-IMPL-001` — Use `Self` for the concrete implementing type in method signatures.
- `RUST-STYLE-IMPL-004` — Keep implementations for the same type contiguous.
- `RUST-STYLE-IMPL-005` — Order those implementations by origin. Inherent implementations come first, followed by standard-library, third-party, and local or workspace traits.
- `RUST-STYLE-GENERICS-001` — Move inline type parameter bounds to a `where` clause. Rust `tune` can move unconditional bounds in function signatures.
- `RUST-STYLE-GENERICS-002` — Remove unnecessary turbofish when the type is already explicit in a `let` binding.
- `RUST-STYLE-GENERICS-003` — Canonicalize turbofish paths to `Type::<Args>::Assoc` form.
- `RUST-STYLE-TYPE-001` — Do not add type aliases that are only pure renames.
- `RUST-STYLE-LET-001` — Place immutable `let` bindings before mutable ones when the reorder is semantically safe.

**Logging and runtime safety**

- `RUST-STYLE-LOG-002` — Use structured fields for dynamic values in `tracing` events. The check detects format placeholders in the message.
- `RUST-STYLE-RUNTIME-001` — Do not use `unwrap()` in non-test code.
- `RUST-STYLE-RUNTIME-002` — Supply a nonempty string literal to `expect()` in non-test code.

**Numeric literals**

- `RUST-STYLE-NUM-001` — Separate numeric literal suffixes with an underscore (for example, `10_f32`).
- `RUST-STYLE-NUM-002` — Group unseparated decimal integer parts longer than three digits. The integer part of a decimal float follows the same rule.

**Readability and spacing**

- `RUST-STYLE-READ-002` — Limit Rust function bodies to 120 lines of code. Exclude the signature, the outer braces, blank lines, and comment-only lines. Count all lines of a multiline literal. Rust tune can move self-contained terminal conditional branches and match arms with string or qualified constant patterns into private helpers. It selects the largest eligible branches first and makes the edit only when all resulting bodies fit the limit.
- `RUST-STYLE-SPACE-003` — Do not insert blank lines within the same statement type. Use exactly one blank line between different statement types. Keep constant declaration groups compact only within the same visibility batch.
- `RUST-STYLE-SPACE-004` — Insert one blank line before a return or final tail expression in a multi-statement body.
- `RUST-STYLE-SPACE-005` — Separate visibility batches of the same item kind with one blank line.

**Tests**

- `RUST-STYLE-TEST-001` — Use descriptive `snake_case` test names.
- `RUST-STYLE-TEST-002` — Reserve `#[cfg(test)] mod _test` for anonymous keep-alive imports (`as _`).

**Swift**

- `SWIFT-STYLE-FILE-001` — Use flat Swift entry files instead of `mod.swift`.
- `SWIFT-STYLE-IMPORT-004` — Import Swift modules instead of individual symbols.
- `SWIFT-STYLE-TYPE-001` — Report simple and module-qualified type renames.
- `SWIFT-STYLE-RUNTIME-002` — Report postfix force unwraps in non-test code.
- `SWIFT-STYLE-RUNTIME-003` — Report forced casts (`as!`) in non-test code.
- `SWIFT-STYLE-RUNTIME-004` — Report forced try expressions (`try!`) in non-test code.
- `SWIFT-STYLE-NUM-002` — Apply the same decimal integer-part grouping rule as Rust.
- `SWIFT-STYLE-READ-002` — Apply the same 120-code-line function body limit as Rust.

Swift rules use the Swift syntax tree. The checks include expressions inside string interpolations and exclude comment text and literal text.

**How related Rust rules interact**

| Rules | Responsibility |
| --- | --- |
| `IMPORT-001`, `IMPORT-002`, `IMPORT-013` | The first two rules check import order and spacing. One layout edit can fix both. The third changes the structure inside a use tree. |
| `IMPORT-014`, `IMPORT-015`, `IMPORT-004` | Check named aliases, anonymous trait bindings, and callable qualification independently. |
| `IMPORT-008`, `IMPORT-009` | Shorten an unambiguous path when the rule permits it. Check for competing bindings before reporting ambiguity. A public re-export can have callers outside the file. |
| `MOD-005`, `IMPL-004`, `IMPL-005` | Place the first implementation next to its type. Keep the implementations for that type together and in trait order. |
| `READ-002`, `SPACE-003`, `SPACE-004` | Measure Rust body code independently of the blank lines used to separate statements and tail expressions. |

</details>

<a id="status"></a>

### What the checkers cover

The Rust checker supports syntax analysis, semantic validation, and automatic fixes.
Swift `tune` groups decimal digits in numeric tokens. The other Swift rules report findings for review.
In a pure SwiftPM project, vstyle finds the enclosing
`Package.swift` and scans Swift files, including untracked sources. It respects
Git ignore patterns and skips SwiftPM build output. Cargo package and feature
options apply to Cargo workspaces.

Rule behavior is defined by the checker source and its tests. Run `vstyle coverage`
for the active rule list. Serde default attributes are preserved, including defaults
on `Option<T>` fields.

Type-alias fixes follow module-qualified type bindings and preserve private target
paths. Ambiguous bindings and public aliases in library modules need manual changes.
Cargo validation checks the selected build configuration. Use runtime tests and
additional feature configurations for behavior that depends on them.

<a id="usage"></a>

### Installation

#### Build from Source

Use the stable Rust toolchain selected by `rust-toolchain.toml`.

```sh
# Clone the repository.
git clone https://github.com/acg-box/vibe-style
cd vibe-style

# Build both binaries with the shipping release profile.
cargo build --profile final-release --locked --bins

# Install both binaries from the local package.
cargo install --path apps/vibe-style --locked
```

The build writes `vstyle` and `cargo-vstyle` to `target/final-release/`.
After installation, use either `vstyle ...` or `cargo vstyle ...`.

To compile and install the published crate instead, run:

```sh
cargo install vibe-style --locked
```

The build script obtains the commit ID from Git in a checkout and from Cargo's
`.cargo_vcs_info.json` in a packaged crate. For the original 0.3.0 release, use
a prebuilt archive or see the [0.3.0 installation notes](https://github.com/acg-box/vibe-style/releases/tag/v0.3.0).

#### Codex Skill

To install the matching Codex skill, ask Codex to install `skills/vstyle` from
`acg-box/vibe-style` at tag `v0.3.1`. Use `$vstyle` to request a check or a Rust
fix. The skill uses the repository's style task or an installed vstyle executable.

#### Download Pre-built Binary

Download an archive from [GitHub Releases](https://github.com/acg-box/vibe-style/releases/latest).

- **macOS**: `vibe-style-aarch64-apple-darwin-v<VERSION>.tgz` for Apple Silicon.
- **Windows**: `vibe-style-x86_64-pc-windows-msvc-v<VERSION>.zip` for x86-64 MSVC.
- **Unix**: `vibe-style-x86_64-unknown-linux-gnu-v<VERSION>.tgz` for x86-64 GNU/Linux.

Extract the archive. Copy both binaries to a directory on `PATH`, such as
`~/.cargo/bin` on Unix or `%USERPROFILE%\.cargo\bin` on Windows.

If `cargo-binstall` is available, it can install the prebuilt binaries:

```sh
cargo binstall vibe-style
```

### Configuration

#### Scoped exceptions

Put a rule ID after `// vstyle:off` on a separate line. Put `// vstyle:on`
with the same ID after the exception. An open exception extends to the end
of the file. To exclude a function, put the opening directive before its
attributes and the closing directive after its body. Each directive applies
to the selected rule in either language. Use `vstyle coverage` for the active
IDs. Existing selectors continue to work in the marked region.

| Existing selector | Checks selected |
| --- | --- |
| `RUST-STYLE-MOD-002` | Visibility order (`MOD-008`) and visibility spacing (`SPACE-005`) |
| `RUST-STYLE-MOD-007` | Glob imports (`IMPORT-007`) |
| `RUST-STYLE-IMPORT-002` | Import group layout and import tree normalization (`IMPORT-013`) |
| `RUST-STYLE-IMPORT-003` | Named aliases (`IMPORT-014`) and anonymous trait imports (`IMPORT-015`) |
| `RUST-STYLE-IMPORT-004` | Callable imports and the conflicting-import diagnostics now reported by `IMPORT-009` |
| `RUST-STYLE-IMPL-003` | Implementation contiguity (`IMPL-004`) and trait order (`IMPL-005`) |
| `SWIFT-STYLE-RUNTIME-001` | Force unwrap (`RUNTIME-002`), forced cast (`RUNTIME-003`), and forced try (`RUNTIME-004`) |

```rust
// vstyle:off RUST-STYLE-READ-002
fn upstream_symbol_table(name: &str) -> Option<char> {
    // Keep the table in upstream order.
    todo!()
}
// vstyle:on RUST-STYLE-READ-002
```

`curate` omits matching findings in the marked lines. Rust `tune` preserves
the markers and skips matching edits. If an import rule needs to edit a binding
and its references together, an exception that blocks part of that plan skips
the rule's combined edits for the file.

#### Runtime Settings

Rules are built into the checker. There is no user configuration file.
`curate` and `tune` require `--language rust` or `--language swift`.

Set `VSTYLE_MAX_IMPORT_SUGGESTION_ROUNDS` to control the number of missing-import
suggestion rounds during Rust fixes. The default is `2`. A larger value can require
more `cargo check --message-format=json` runs. Recovery applies a missing import only
when the compiler gives one distinct insertion for that error. It skips competing
paths and suggestions that also require other edits.

Rust `tune` plans rewrites per package and validates each batch with the original
package and feature selection. If a batch fails, tune splits it into smaller groups
to isolate the failing package and recover valid edits. Cargo owns the build cache and checks source,
manifest, dependency, and build-script changes before it reuses compiler results.
vstyle does not store compiler output in a separate persistent cache.

### Interaction

```sh
# Check Rust style across the workspace.
vstyle curate --language rust --workspace

# Check Swift style without changing files.
vstyle curate --language swift --workspace

# Group Swift numeric literals and report remaining findings.
vstyle tune --language swift --workspace

# Apply supported Rust fixes, then fail if violations remain.
vstyle tune --language rust --workspace --strict

# Select packages and features.
vstyle tune --language rust -p api -p db-service --features serde,tracing
vstyle tune --language rust -p api --all-features --no-default-features

# Include semantic recovery details.
vstyle tune --language rust --verbose

# List implemented rule IDs.
vstyle coverage
```

`tune` writes progress to stderr, including when stderr is redirected. It reports
scan phases, fix rounds, scoped fix batches, and semantic validation.

| Command | Exit behavior |
| --- | --- |
| `curate` | Exit `0` when no violations remain; exit `1` when violations are found. |
| `tune` | Exit `0` after a completed run, including when violations remain. |
| `tune --strict` | Exit `1` when violations remain. |
| Internal fix or semantic-validation error | Restore files written by tune and return a failure. Preserve external edits and report conflicts. |

Use the GitHub Action to install a release and run a read-only check:

```yaml
- uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1
- uses: acg-box/vibe-style@8142cc105671e1a72a3a4356386527a2bb2cde40 # v0.3.1
  with:
    language: rust
    workspace: true
    args: --all-features
    version: v0.3.1
```

Set `language: swift` to check Swift files. `version` defaults to `latest`.
Use an explicit release tag for a fixed binary version. Use `version: checkout`
when the action must build the source in its own checkout.

### Update

Update an installation from crates.io:

```sh
cargo install vibe-style --locked --force
```

For a prebuilt installation, download the new release archive and replace both
binaries. For a source installation, pull the new source and repeat the local install
command. Update both the action ref and its `version` input when CI pins a release.

## Development

The root is a virtual Cargo workspace. The [application manifest](apps/vibe-style/Cargo.toml)
inherits shared metadata, dependencies and lint rules. Run workspace commands from the root.

Run `cargo make check-deps` to find unused Rust dependencies with `cargo-machete`
and check the locked dependency graph with `cargo-deny`.

`rust-toolchain.toml` selects stable Rust. Formatting uses nightly rustfmt.
The local tasks require `cargo-make`, `taplo`, and `cargo-nextest`.
Use the host-managed developer tools and the repository toolchain settings.

```sh
# Correct Rust and TOML formatting.
cargo make fmt

# Run formatting, Clippy, style checks, and tests.
cargo make check

# Run the Rust tests.
cargo make test-rust

# Apply Clippy and style fixes.
cargo make lint
```

For a read-only review, run the local build directly.

```sh
cargo run --locked --all-features --bin vstyle -- \
  curate --language rust --workspace --all-features
```

Use the benchmark harnesses when a change affects scan, fix, or semantic-validation performance:

```sh
cargo make bench-release-vstyle
cargo make bench-semantic-vstyle
```

The release harness builds the local `final-release` binary and measures a temporary
source snapshot of `HEAD`. Commit source changes before using it to measure those changes.
The release harness also measures 256 leaf modules, 256 documentation directories, 500 calls to the same qualified function,
and groups of 32 and 128 imported types shared with a child module.
The semantic harness uses a fixture that requires semantic validation and measures
cold and warm Cargo builds. Both runs invoke Cargo. A no-op self-check does not measure
semantic performance. The harnesses share setup and timing code in
`scripts/benchmark-common.bash` and remove their temporary source directories on exit.
Set `VSTYLE_BENCH_PROFILE=release` to compare the standard release profile.

Use fresh local benchmark results for comparisons.

### Architecture

- `apps/vibe-style/src/cli.rs` maps commands, language selection, and Cargo options to the style engine.
- `apps/vibe-style/src/style.rs` exposes the style engine and rule coverage to the CLI.
- `apps/vibe-style/src/style/engine.rs` controls scans, fix rounds, and semantic recovery.
  `apps/vibe-style/src/style/transaction.rs` records source writes and owns rollback.
- `apps/vibe-style/src/style/rules.rs` dispatches Rust rules. `shared.rs` owns source contexts and diagnostics;
  `syntax.rs` owns common Rust syntax helpers.
- `apps/vibe-style/src/style/workspace.rs` owns Cargo package selection and Git ignore file discovery.
- `apps/vibe-style/src/style/imports.rs` coordinates import plans. Its child modules own aliases, scopes,
  use paths, grouping, local imports, qualification, derives, and shortening. Shared
  analysis, reference rewrites, and rule sequencing have separate owners.
- The other `apps/vibe-style/src/style/` modules own rule groups, edit application, and semantic checks.
- `apps/vibe-style/src/style/tests/` groups engine regression tests by responsibility. `apps/vibe-style/tests/` verifies
  command behavior and source transformations, with shared temporary-directory ownership.
- The release workflow builds three platform archives, publishes the GitHub Release,
  checks the released action, and publishes the crate to crates.io.
  Both tag pushes and manual recovery check the selected commit before publication.
  Recovery uses the workflow revision's dependency policy for older tags that lack one.
- Generated documentation starts at [OpenWiki quickstart](openwiki/quickstart.md).
  Documentation routing is described in [agent context](openwiki/workflows/agent-context.md).

<a id="workspace-posture"></a>

### Project Layout

- The root `Cargo.toml` owns the `vibe-style` package, dependencies, and release profiles.
- `apps/vibe-style/src/lib.rs` and `apps/vibe-style/src/cli.rs` share command handling between the two executable entry points.
- `apps/vibe-style/src/style.rs` and `apps/vibe-style/src/style/` own rule checks, file selection, fixes, and semantic validation.
- `apps/vibe-style/tests/` owns integration tests and regression fixtures.
- `scripts/` owns the release and semantic benchmark harnesses.
- `action.yml` owns the composite GitHub Action.
- `Makefile.toml` defines local checks. `.github/workflows/release.yml` defines release jobs.
- `openwiki/` contains generated documentation. Use source code and tests to verify behavior.

<a id="appreciation"></a>
<a id="additional-acknowledgements"></a>

## Acknowledgements

The Rust checker uses [rust-analyzer syntax](https://crates.io/crates/ra_ap_syntax).
The Swift checker uses [tree-sitter-swift](https://crates.io/crates/tree-sitter-swift).

## Support Me

If you find this project helpful and would like to support its development, you can buy me a coffee!

Your support is greatly appreciated and motivates me to keep improving this project.

- **Fiat**
    - [Ko-fi](https://ko-fi.com/hack_ink)
    - [Afdian](https://afdian.com/a/hack_ink)
- **Crypto**
    - **Bitcoin**
        - `bc1pedlrf67ss52md29qqkzr2avma6ghyrt4jx9ecp9457qsl75x247sqcp43c`
    - **Ethereum**
        - `0x3e25247CfF03F99a7D83b28F207112234feE73a6`
    - **Polkadot**
        - `156HGo9setPcU2qhFMVWLkcmtCEGySLwNqa3DaEiYSWtte4Y`

Thank you for your support!

---

<div align="right">

### License

<sup>Licensed under [GPL-3.0-or-later](LICENSE).</sup>

</div>
