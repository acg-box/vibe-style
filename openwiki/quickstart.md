---
type: repository guide
title: vibe-style Wiki Quickstart
description: Canonical map for the vibe-style Rust and Swift style checker, its rule contracts, fix engine, integrations, release workflows, and validation routes.
tags: [vibe-style, navigation, rust, swift]
verified:
  - by: openwiki/0.11.0
    at: 2027-01-01T06:34:27.133Z
sources:
  - id: openwiki-source-8037e2358a2c4f9b2c722a11
    resource: repo://AGENTS.md
  - id: openwiki-source-61d4a75ab48f2211d41b77f3
    resource: repo://apps/vibe-style/src/cli.rs
  - id: openwiki-source-25f1921e8ade549e1f7c4261
    resource: repo://apps/vibe-style/src/style.rs
  - id: openwiki-source-d715f79fd4740d037a7c536a
    resource: repo://apps/vibe-style/src/style/engine.rs
  - id: openwiki-source-4ca29120a417a44a82d96b8e
    resource: repo://apps/vibe-style/src/style/rules.rs
  - id: openwiki-source-67f64a2d1c70d4d4958e19b6
    resource: repo://apps/vibe-style/src/style/shared.rs
  - id: openwiki-source-d6d4f145b407d4fa9f2fb15f
    resource: repo://apps/vibe-style/src/style/workspace.rs
  - id: openwiki-source-651d1fb6c9e49916a916ab51
    resource: repo://Cargo.toml
  - id: openwiki-source-c8b1a2a9f2113ec43d4066da
    resource: repo://Makefile.toml
  - id: openwiki-source-111747efc627ea82ca555afb
    resource: repo://scripts/bench-release-vstyle.sh
  - id: openwiki-source-59a609e749db71d05073a492
    resource: repo://scripts/bench-semantic-vstyle.sh
generated: { by: "codex", at: "2027-01-01T06:34:27.133Z" }
---

# vibe-style Wiki Quickstart

`vibe-style` provides a Rust executable and a Cargo subcommand. They check Rust and Swift source, report rule IDs, and apply supported fixes. Use this map to find the source and tests for each task.

## Map

- [Architecture overview](architecture/overview.md) explains composition and end-to-end flow.
- [CLI](architecture/cli.md) covers `vstyle`, `cargo-vstyle`, `curate`, `tune`, and `coverage`.
- [Engine](architecture/engine.md) covers discovery, diagnostics, fix rounds, concurrency, and convergence.
- [Rules](architecture/rules.md) describes the rule families. See [style rule backends](specifications/style-rule-backends.md) for their contracts. Use `vstyle coverage` for the current list of IDs.
- [Semantic validation](architecture/semantic-validation.md) covers real Cargo checks, bounded recovery, and rollback.
- [Swift](architecture/swift.md) covers the source-text lane and applicability boundary.
- [Automation and release](architecture/testing-and-automation.md) covers local tasks, the GitHub Action and release builds.
- [Backend specification](specifications/style-rule-backends.md), [derive interaction](specifications/style-import-derive-interactions.md), [Swift applicability](specifications/swift-style-rule-applicability.md), and [tune failure atomicity](specifications/tune-failure-atomicity.md) are normative.
- [Benchmark runbook](operations/benchmark-tracking.md) routes performance evidence.
- [Documentation map](workflows/documentation-map.md) records the full former `docs/` migration and document contracts.
- [Agent context](workflows/agent-context.md) records documentation ownership and safe-change boundaries.
- [Decisions](decisions/index.md) is the rationale lane; it is currently empty because no durable decision topic existed.

## Task routing

| Intent | Canonical page | Entrypoints and symbols | Focused evidence | Minimal validation |
| --- | --- | --- | --- | --- |
| Add or change a rule | [Rules](architecture/rules.md) | `apps/vibe-style/src/style/shared.rs`, family checker, `STYLE_RULE_IDS` | matching integration test or family unit tests | `cargo test --all-targets --all-features` |
| Change CLI behavior | [CLI](architecture/cli.md) | `apps/vibe-style/src/cli.rs`, `apps/vibe-style/src/main.rs` | CLI parser tests | `cargo test cli` |
| Change file selection | [Engine](architecture/engine.md) | `workspace::resolve_files` in `apps/vibe-style/src/style/workspace.rs` | Swift and workspace fixtures | `cargo test --test swift_curate` |
| Change auto-fix convergence | [Engine](architecture/engine.md) | `apps/vibe-style/src/style/engine.rs`, `run_fix`, `run_fix_round` | `apps/vibe-style/tests/let_mut_reorder.rs`, `type_alias_rename.rs` | `cargo test --test let_mut_reorder --test type_alias_rename` |
| Change compiler-backed behavior or tune rollback | [Semantic validation](architecture/semantic-validation.md) and [tune failure atomicity](specifications/tune-failure-atomicity.md) | `apps/vibe-style/src/style/semantic.rs`, `apps/vibe-style/src/style/engine.rs` | `apps/vibe-style/tests/let_mut_reorder.rs`, snapshot tests | `cargo test --test let_mut_reorder` |
| Change Swift support | [Swift](architecture/swift.md) and [Swift applicability](specifications/swift-style-rule-applicability.md) | `apps/vibe-style/src/style/swift.rs` | `apps/vibe-style/tests/swift_curate.rs` | `cargo test --test swift_curate` |
| Change import or derive ordering | [Rules](architecture/rules.md) and [derive interaction](specifications/style-import-derive-interactions.md) | `apps/vibe-style/src/style/imports.rs`, `apps/vibe-style/src/style/imports/` | `apps/vibe-style/src/style/tests/` import groups | `cargo test --all-targets` |
| Change release or Action behavior | [Automation and release](architecture/testing-and-automation.md) | `action.yml`, `.github/workflows/release.yml` | workflow review | `cargo build --profile final-release --locked --bins` |
| Choose benchmark evidence | [Benchmark runbook](operations/benchmark-tracking.md) | `scripts/bench-*.sh` | committed source snapshots and local results | selected benchmark command |
| Change documentation | [Agent context](workflows/agent-context.md) and [Documentation map](workflows/documentation-map.md) | `/openwiki` | link and coverage review | `openwiki code --update --print` |

## Install and use

Use the stable toolchain selected by `rust-toolchain.toml`. Build with `cargo build --profile final-release --locked --bins`. Find `vstyle` and `cargo-vstyle` in the `final-release` directory under the Cargo target directory.

```sh
vstyle curate --language rust
vstyle tune --language rust --strict
vstyle coverage
```

`curate` exits with status 1 if it finds violations. `tune` applies fixes. Add `--strict` to make remaining violations fail the command. Specify `--language` for both commands. Use `--workspace`, `-p/--package`, `--features`, `--all-features` and `--no-default-features` to select the scope.

Run `cargo make lint` to apply Clippy fixes and run strict `vstyle tune` from the current source. Run `cargo make fmt` to format Rust and TOML. Run `cargo make test` for nextest. `cargo make check` runs these tasks in that order and can change files. Review the diff before you commit. Run `cargo make check-deps` separately to inspect dependencies.

## Backlog

Run the [benchmark scripts](operations/benchmark-tracking.md) to collect fresh results. Keep the results with the change that they measure.

## Keep the guide current

When a decision changes, record its rationale on the page that owns it.
After implementation, check the behavior against the source and tests.
Use [the repository instructions](../AGENTS.md#project-knowledge) to update
affected pages through OpenWiki before delivery. Codex checks for missed
updates on Sundays.
