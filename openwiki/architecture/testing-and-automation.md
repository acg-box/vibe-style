---
type: Automation Reference
title: Testing, CI, Release, and OpenWiki Automation
description: Repository task entrypoints, focused and broad validation, composite Action behavior, release publication, local benchmark tasks, and scheduled OpenWiki updates.
tags: [testing, ci, release, automation]
openwiki:
  roles: [testing, delivery, operations]
  change_kinds: [ci, release, documentation]
  source_paths: [Makefile.toml, action.yml, .github/workflows/release.yml, scripts/bench-release-vstyle.sh, scripts/bench-semantic-vstyle.sh]
  symbols: [check, lint, test, bench-release-vstyle, bench-semantic-vstyle]
  test_paths: [apps/vibe-style/tests/swift_curate.rs, apps/vibe-style/tests/let_mut_reorder.rs, apps/vibe-style/tests/type_alias_rename.rs, apps/vibe-style/tests/mod007_super_import.rs, apps/vibe-style/src/style/tests/interactions.rs, apps/vibe-style/src/style/tests/layout.rs]
  invariants: [The Action performs read-only curate; local lint uses tune --strict; release publishes both vstyle and cargo-vstyle binaries.]
  validation_commands: [cargo test --all-targets --all-features]
sources:
  - id: openwiki-source-4d1d392666be6dfdd7a91a2e
    resource: repo://.github/workflows/release.yml
  - id: openwiki-source-96d0addee4aedab20d360121
    resource: repo://action.yml
  - id: openwiki-source-887d8dc325067da81edf1b81
    resource: repo://apps/vibe-style/src/style/tests/interactions.rs
  - id: openwiki-source-b8a29e926a019231d0966752
    resource: repo://apps/vibe-style/src/style/tests/layout.rs
  - id: openwiki-source-e9b2df8cd24946f724e863d0
    resource: repo://apps/vibe-style/tests/mod007_super_import.rs
  - id: openwiki-source-4cb7cac5c6f49840b5c03a3b
    resource: repo://apps/vibe-style/tests/type_alias_rename.rs
  - id: openwiki-source-c8b1a2a9f2113ec43d4066da
    resource: repo://Makefile.toml
  - id: openwiki-source-111747efc627ea82ca555afb
    resource: repo://scripts/bench-release-vstyle.sh
  - id: openwiki-source-59a609e749db71d05073a492
    resource: repo://scripts/bench-semantic-vstyle.sh
generated: { by: "codex", at: "2027-01-01T06:34:27.133Z" }
verified:
  - by: openwiki/0.11.0
    at: 2027-01-01T09:01:13.892Z
---

# Testing and Automation

Use `cargo make check` for the full local sequence. It runs `lint`, `fmt` and `test`. The first two steps can edit tracked files. Review the diff. `cargo make test-rust` runs locked nextest for all targets and features. Run `cargo make check-deps` separately for unused dependencies and Cargo policy.

`cargo make lint` applies Clippy fixes and runs the current vstyle source with `cargo run --locked --all-features --bin vstyle -- tune` in strict mode. Use `cargo make fmt` for nightly rustfmt and Taplo. The composite Action runs read-only `curate` for Rust or Swift. It uses workspace mode by default and accepts extra arguments. It can use a release archive or build both local binaries.

Release workflow behavior is owned by `.github/workflows/release.yml`: tag pushes build and publish binary artifacts, run the released composite Action against the exact tag, then publish to crates.io. A manual dispatch accepts an existing release tag, requires an annotated tag that points at the checked-out commit, verifies the released Action, removes downloaded release binaries, requires a clean checkout, and republishes with `cargo publish --locked`; inspect the workflow for the exact target matrix, archive naming and permissions before changing release behavior. The benchmark workflow runs release and semantic steps in one job. Each step retains its own outcome, summary, and artifact lane. A final gate fails if either benchmark failed. Successful run artifacts remain available for 14 days; see [benchmark tracking](../operations/benchmark-tracking.md).

Run `cargo make bench-release-vstyle` or `cargo make bench-semantic-vstyle` to collect performance evidence separately. Use the [documentation procedure](../workflows/agent-context.md#documentation-ownership) for OpenWiki updates.

## Test ownership

`apps/vibe-style/src/style/tests/` groups engine regression cases by responsibility while keeping access to private helpers. The integration tests cover CLI diagnostics, code changes and package boundaries. Their shared `apps/vibe-style/tests/support/fixture.rs` creates unique temporary roots and removes only its owned root on drop.

`apps/vibe-style/tests/type_alias_rename.rs` runs each binding-sensitive fixture before and after `tune` and compares its output. The cases cover enum variants with the same spelling as a type alias, distinct aliases in separate modules, private qualified targets, generic type/value shadows, and import aliases that conflict with generic parameters. These tests catch changes that Cargo can accept while program behavior changes.

`apps/vibe-style/tests/mod007_super_import.rs` checks whole-line inline modules, same-line adjacent test functions, and multiline imports. It runs `cargo test -- --list` after tuning and requires the retained test function to appear. Internal edit regressions cover exact same-line item spans, balanced enclosing braces, complete literal prefixes, Unicode lifetimes, and module documentation with Unicode names or inline block comments.

## Validation routing

- CLI-only: `cargo test cli`.
- Swift-only: `cargo test --test swift_curate`.
- Fix behavior: the relevant fixture test, such as `cargo test --test let_mut_reorder --test type_alias_rename`.
- Shared registry/orchestration: `cargo test --all-targets --all-features`.
- Release packaging: `cargo build --profile final-release --locked --bins` plus release workflow review.
