---
name: vstyle
description: Run vibe-style checks for Rust or Swift, apply requested fixes, and troubleshoot vstyle diagnostics. Use when the user names vstyle or cargo-vstyle, or when the repository uses vibe-style for the requested style check.
---

# Vstyle

Use the repository's vstyle task when it matches the requested language, scope,
and operation. Inspect its command before running it. In the vibe-style repository, `cargo make lint-vstyle`
builds the local checker and applies Rust fixes. For a read-only review, run
`cargo run --locked --all-features --bin vstyle -- curate --language rust --workspace --all-features`.

## Check style

Use `curate` for a read-only check. Run each requested language separately in a
mixed project. Leave files untouched when the user asks only for findings.

| Target | Command |
| --- | --- |
| Rust workspace | `vstyle curate --language rust --workspace` |
| One Cargo package with selected features | `vstyle curate --language rust -p api --features serde,tracing` |
| SwiftPM package or Swift sources across a Cargo workspace | `vstyle curate --language swift --workspace` |

The `cargo vstyle` entry point accepts the same arguments. Both `curate` and
`tune` require a language. Select files by package or workspace. Positional file
paths are unsupported. Use `vstyle coverage` to list implemented rule IDs.

- **Rust.** With no selector, vstyle uses Cargo's default package selection.
  Repeat `-p` to select multiple packages. Each source belongs to its most
  specific workspace member. Match feature flags to the build you want to
  validate. Untracked sources are included when Git ignore rules permit them.
- **Swift.** Use `curate` to check sources. A requested `tune` can group decimal digits. In a pure SwiftPM project, run from the
  directory containing `Package.swift` or a subdirectory. Use the default scope
  or `--workspace` and omit Cargo package and feature flags. The scan respects
  Git ignore patterns even outside a Git repository and skips SwiftPM build output.
  In a mixed Cargo workspace, `--workspace` also includes Swift sources outside
  member directories.

If a pure SwiftPM check reports a missing `Cargo.toml`, inspect the executable
path and `vstyle --version`. Pure SwiftPM discovery is available in vibe-style 0.3.0 and later.
If a current vibe-style checkout is available, run its built `vstyle` by absolute
path **from the Swift project**. Preserve the project's manifests.

A checkout with scoped exceptions accepts standalone `// vstyle:off RULE-ID`
and `// vstyle:on RULE-ID` lines in Rust and Swift sources. Use the exact rule
ID from `vstyle coverage`. The README lists the older selectors and the rules they cover. Place the markers around the smallest region that needs the exception.

## Apply requested fixes

Inspect `git status --short` before a fix. Choose a scope that preserves unrelated
work. For example, run `vstyle tune --language rust -p api --strict` to fix one
package. Use the same package and feature flags as the intended build.

For Swift, run `vstyle tune --language swift --workspace` to group numeric literals. Scoped exceptions apply to each edit.

A completed `tune` run can exit successfully with violations that require manual
edits. Use `--strict` or a matching read-only `curate` to verify the result.
Strict mode returns a failure when violations remain and can retain valid fixes.
On a semantic validation error, read the rollback or conflict diagnostic and
inspect the diff before retrying.

Report the command, language, scope, file count, and remaining rule IDs. For a fix,
include the number of applied edits. If the scan checks zero files or exits before
the file summary, verify the scope or report the execution error.
