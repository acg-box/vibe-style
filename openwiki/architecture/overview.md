---
type: Architecture Overview
title: vibe-style Architecture Overview
description: Runtime composition and ownership boundaries for the Rust vstyle and cargo-vstyle binaries, Rust and Swift style lanes, diagnostics, fixes, and semantic validation.
tags: [architecture, rust, swift, runtime]
openwiki:
  roles: [architecture, repository]
  change_kinds: [runtime, public-api]
  source_paths: [Cargo.toml, apps/vibe-style/Cargo.toml, apps/vibe-style/src/lib.rs, apps/vibe-style/src/main.rs, apps/vibe-style/src/style.rs, apps/vibe-style/src/style/engine.rs, apps/vibe-style/src/style/workspace.rs, apps/vibe-style/src/style/rules.rs, apps/vibe-style/src/style/shared.rs, apps/vibe-style/src/style/syntax.rs, apps/vibe-style/src/style/module_tree.rs, apps/vibe-style/src/style/types/renames.rs]
  symbols: [main, Cli, run_check, run_fix, resolve_files, STYLE_RULE_IDS]
  test_paths: [apps/vibe-style/src/main.rs, apps/vibe-style/src/cli.rs]
  invariants: [The vstyle and cargo-vstyle binaries share apps/vibe-style/src/lib.rs and normalize the cargo subcommand argument shape.]
  validation_commands: [cargo test --all-targets --all-features]
sources:
  - id: openwiki-source-de0277f3f1f3b167d6995617
    resource: repo://apps/vibe-style/Cargo.toml
  - id: openwiki-source-02b9866f0ab468aa812cb8c0
    resource: repo://apps/vibe-style/src/bin/cargo-vstyle.rs
  - id: openwiki-source-e3bea8b8b4567b0417659670
    resource: repo://apps/vibe-style/src/lib.rs
  - id: openwiki-source-0256c73dd96cce1bbb8a6bb7
    resource: repo://apps/vibe-style/src/main.rs
  - id: openwiki-source-d715f79fd4740d037a7c536a
    resource: repo://apps/vibe-style/src/style/engine.rs
  - id: openwiki-source-7566cce8f7e319dad77769fd
    resource: repo://apps/vibe-style/src/style/imports.rs
  - id: openwiki-source-00d70fc102ae7d1028abf4bb
    resource: repo://apps/vibe-style/src/style/imports/local.rs
  - id: openwiki-source-61e5c1772a43e8c42d4a6698
    resource: repo://apps/vibe-style/src/style/imports/planning.rs
  - id: openwiki-source-c3bcaad6325a118600ec3d96
    resource: repo://apps/vibe-style/src/style/module_tree.rs
  - id: openwiki-source-e4246a4b8dfabfe17a492157
    resource: repo://apps/vibe-style/src/style/quality.rs
  - id: openwiki-source-4ca29120a417a44a82d96b8e
    resource: repo://apps/vibe-style/src/style/rules.rs
  - id: openwiki-source-2cbc1923976294f65038fe60
    resource: repo://apps/vibe-style/src/style/syntax.rs
  - id: openwiki-source-4d53dd86fb6f8690c606b558
    resource: repo://apps/vibe-style/src/style/types.rs
  - id: openwiki-source-742ff27c5b67146d79086f9e
    resource: repo://apps/vibe-style/src/style/types/renames.rs
  - id: openwiki-source-d6d4f145b407d4fa9f2fb15f
    resource: repo://apps/vibe-style/src/style/workspace.rs
  - id: openwiki-source-651d1fb6c9e49916a916ab51
    resource: repo://Cargo.toml
generated: { by: "codex", at: "2026-12-31T19:12:10.510Z" }
verified:
  - by: openwiki/0.11.0
    at: 2026-12-31T19:12:10.510Z
---

# Architecture Overview

The root is a virtual workspace. `vibe-style` is one Cargo package with two binaries, `vstyle` and `cargo-vstyle`, in `apps/vibe-style/`. Both entry points call `vibe_style::run` in `apps/vibe-style/src/lib.rs`. The style module selects files, runs language-specific detectors, formats stable rule diagnostics, and optionally applies deterministic edits.

## Composition

```mermaid
flowchart LR
  CLI["lib.rs + cli.rs"] --> Facade["style.rs facade"]
  Facade --> Engine["style/engine.rs"]
  Engine --> Workspace["workspace.rs: Cargo + Git discovery"]
  Engine --> Dispatch["rules.rs: Rust dispatch"]
  Engine --> Swift["swift.rs: read-only checks"]
  Engine --> Semantic["semantic.rs: Cargo validation"]
  Engine --> Fixes["fixes.rs: edit application"]
  Dispatch --> RustRules["Rust rule families"]
```

`apps/vibe-style/src/style.rs` is a small CLI facade. `engine.rs` owns scans, fix rounds, state refresh, and transaction recovery. `workspace.rs` owns Cargo metadata, package selection, Git-ignore discovery, and process-local discovery caches. `shared.rs` owns source contexts, diagnostics, edit records, and the 42-entry rule registry: 36 Rust IDs and six Swift IDs. `syntax.rs` owns common token and path helpers, AST import bindings, and generic-parameter names. `module_tree.rs` owns declared file-module identity, including `#[path]` declarations and test-only contexts; import policies and type-alias planning share it. The complete ID-to-backend classification is canonical in [style rule backends](../specifications/style-rule-backends.md).

Rule families are split by responsibility: `file.rs`, `module.rs`, `imports.rs`, `impls.rs`, `generics.rs`, `types.rs`, `bindings.rs`, `quality.rs`, `spacing.rs`, and `test_modules.rs`; Swift has its separate source-text backend in `swift.rs`. `rules.rs` dispatches Rust families. `imports.rs` coordinates policies through child modules: `paths`, `references`, `scopes`, `groups`, and `analysis` own mechanisms; `aliases`, `qualification`, `shortening`, and `derives` own policies; `planning` shares their order with `local` module processing. Private plan records remain in the import coordinator. Compiler-backed validation is isolated in `semantic.rs` and invokes Cargo for each check.

`types/renames.rs` owns the type-alias rewrite plan. It matches module-qualified type identities, respects generic shadows, and preserves private target paths. It leaves bare values, enum variants, and macro names in their own namespaces. Ambiguous conditional definitions and unsupported import-owner changes remain manual cases; selected-configuration Cargo checks remain the engine's validation gate.

## Change navigation

- Change command parsing or exits in [CLI](cli.md), then run the focused CLI tests.
- Change discovery, edit conflict handling, rounds, or convergence in [Engine](engine.md).
- Change a rule contract or registration in [Rules](rules.md) and the normative [backend specification](../specifications/style-rule-backends.md).
- Change compiler validation or recovery in [Semantic validation](semantic-validation.md).
- Change Swift checks only within [Swift](swift.md) and its [applicability specification](../specifications/swift-style-rule-applicability.md).

The package has no separate public library entrypoint: consumers use the binaries or the Cargo subcommand. Release and Action packaging are documented in [testing and automation](testing-and-automation.md).
