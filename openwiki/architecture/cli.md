---
type: CLI Reference
title: vibe-style CLI
description: Command-line contract for curate, tune, and coverage, including cargo-compatible target selection, language requirements, exit behavior, and argument normalization.
tags: [cli, rust, swift, user-workflow]
openwiki:
  roles: [repository, workflow]
  change_kinds: [public-api, behavior]
  source_paths: [apps/vibe-style/src/cli.rs, apps/vibe-style/src/main.rs]
  symbols: [Cli, Command, CargoCliOptions, Cli::run, normalize_args]
  test_paths: [apps/vibe-style/src/cli.rs, apps/vibe-style/src/main.rs]
  invariants: [curate and tune require --language; tune is non-strict-success by default and strict mode fails when violations remain.]
  validation_commands: [cargo test cli]
sources:
  - id: openwiki-source-de0277f3f1f3b167d6995617
    resource: repo://apps/vibe-style/Cargo.toml
  - id: openwiki-source-02b9866f0ab468aa812cb8c0
    resource: repo://apps/vibe-style/src/bin/cargo-vstyle.rs
  - id: openwiki-source-61d4a75ab48f2211d41b77f3
    resource: repo://apps/vibe-style/src/cli.rs
  - id: openwiki-source-e3bea8b8b4567b0417659670
    resource: repo://apps/vibe-style/src/lib.rs
  - id: openwiki-source-0256c73dd96cce1bbb8a6bb7
    resource: repo://apps/vibe-style/src/main.rs
  - id: openwiki-source-651d1fb6c9e49916a916ab51
    resource: repo://Cargo.toml
generated: { by: "codex", at: "2026-12-31T19:12:10.510Z" }
verified:
  - by: openwiki/0.11.0
    at: 2026-12-31T19:12:10.510Z
---

# CLI

`apps/vibe-style/src/cli.rs` defines the `Cli` parser, three commands, cargo-like selection options, and process exit behavior. `apps/vibe-style/src/lib.rs` removes an optional `vstyle` argument in the `cargo-vstyle vstyle ...` shape before Clap parses the command.

## Commands and options

- `curate --language rust|swift` scans and reports violations. It returns failure when any violation exists; `--strict` changes only the message wording for this command.
- `tune --language rust` applies supported fixes and re-checks. It returns success with remaining violations unless `--strict` is supplied. Swift can be selected, but all current Swift violations are manual, so no fix rounds run.
- `coverage` prints every entry in `STYLE_RULE_IDS` as `implemented`.
- `--workspace` selects all supported workspace roots; `-p/--package` selects packages; `--features`, `--all-features`, and `--no-default-features` are passed into Cargo-aware discovery and semantic checks.
- Global `--verbose` includes semantic recovery details. Tune progress is written to stderr even without this flag; it does not report custom compiler-cache counters.

```mermaid
sequenceDiagram
  participant User
  participant Binary as lib.rs
  participant Parser as Cli
  participant Engine as style
  User->>Binary: vstyle or cargo-vstyle arguments
  Binary->>Binary: normalize_args
  Binary->>Parser: parse_from
  Parser->>Engine: run_check or run_fix
  Engine-->>Parser: RunSummary
  Parser-->>User: diagnostics and ExitCode
```

## Change surface and checks

Keep parser fields and conversion in `CargoCliOptions::as_options` synchronized with `CargoOptions`. If adding a command, update `Command`, `Cli::run`, help text, and focused parser tests in `apps/vibe-style/src/cli.rs`; if the cargo-subcommand shape changes, update `normalize_args` and its unit test in `apps/vibe-style/src/main.rs`. Validate with `cargo test cli` or the narrower `cargo test --bin vstyle cli::tests::parses_tune_subcommand` when appropriate.
