---
type: Normative Specification
title: Style Rule Backend Classification
description: Complete primary evidence backend classification for all 42 registered Rust and Swift style rule IDs.
tags: [specification, rules, backends]
openwiki:
  roles: [domain, architecture]
  change_kinds: [rules, backend]
  source_paths: [apps/vibe-style/src/style/shared.rs, apps/vibe-style/src/style/swift.rs, apps/vibe-style/src/style/semantic.rs]
  symbols: [STYLE_RULE_IDS]
  invariants: [Each registered ID has one documented primary backend classification.]
sources:
  - id: openwiki-source-b8e926e0552aa0c8ea99b37f
    resource: repo://apps/vibe-style/src/style/imports/aliases.rs
  - id: openwiki-source-32497351970a98c4542f80e0
    resource: repo://apps/vibe-style/src/style/imports/analysis.rs
  - id: openwiki-source-e4246a4b8dfabfe17a492157
    resource: repo://apps/vibe-style/src/style/quality.rs
  - id: openwiki-source-4deeed74e448a6fa18749881
    resource: repo://apps/vibe-style/src/style/semantic.rs
  - id: openwiki-source-67f64a2d1c70d4d4958e19b6
    resource: repo://apps/vibe-style/src/style/shared.rs
  - id: openwiki-source-79aa67fef8cda1e0a7f01b73
    resource: repo://apps/vibe-style/src/style/swift.rs
  - id: openwiki-source-2c7742cda347fe7624a3ca73
    resource: repo://apps/vibe-style/src/style/tests/rules.rs
  - id: openwiki-source-742ff27c5b67146d79086f9e
    resource: repo://apps/vibe-style/src/style/types/renames.rs
  - id: openwiki-source-4cb7cac5c6f49840b5c03a3b
    resource: repo://apps/vibe-style/tests/type_alias_rename.rs
generated: { by: "codex", at: "2026-12-31T19:12:10.510Z" }
verified:
  - by: openwiki/0.11.0
    at: 2026-12-31T19:12:10.510Z
---

# Style Rule Backend Classification

**Purpose:** Document the primary evidence backend for every style rule registered in `apps/vibe-style/src/style/shared.rs`.

**Status:** normative.

**Read this when:** changing execution, benchmarking, or review logic that depends on backend type. This document does not redefine rule semantics.

## Definitions

- **AST-backed:** primary signal from `ra_ap_syntax` `SourceFile` nodes and tokens.
- **Layout-backed:** primary signal from `FileContext.text`, `FileContext.lines`, token heuristics, or regex.
- **Path-backed:** primary signal from the checked file path.
- **Semantic-backed:** compiler output from `cargo check --message-format=json` or compiler-error diffs participates in validation.
- **Swift source-text-backed:** stable Swift source-text scanning without SwiftSyntax or Swift compiler semantic output.

## Complete classification

**Path-backed:** `RUST-STYLE-FILE-001`.

**AST-backed:** `RUST-STYLE-MOD-004`, `RUST-STYLE-MOD-007`, `RUST-STYLE-IMPORT-001`, `RUST-STYLE-IMPORT-002`, `RUST-STYLE-IMPORT-003`, `RUST-STYLE-IMPORT-004`, `RUST-STYLE-IMPORT-005`, `RUST-STYLE-IMPORT-006`, `RUST-STYLE-IMPORT-007`, `RUST-STYLE-IMPORT-008`, `RUST-STYLE-IMPORT-009`, `RUST-STYLE-IMPORT-010`, `RUST-STYLE-IMPORT-011`, `RUST-STYLE-IMPORT-012`, `RUST-STYLE-GENERICS-001`, `RUST-STYLE-GENERICS-002`, `RUST-STYLE-GENERICS-003`, `RUST-STYLE-TYPE-001`, `RUST-STYLE-LOG-002`, `RUST-STYLE-RUNTIME-001`, `RUST-STYLE-RUNTIME-002`, `RUST-STYLE-NUM-001`, `RUST-STYLE-NUM-002`, `RUST-STYLE-READ-002`, `RUST-STYLE-TEST-001`, `RUST-STYLE-TEST-002`.

**Layout-backed:** `RUST-STYLE-SPACE-003`, `RUST-STYLE-SPACE-004`.

**Hybrid AST-backed + layout-backed:** `RUST-STYLE-MOD-001`, `RUST-STYLE-MOD-002`, `RUST-STYLE-MOD-003`, `RUST-STYLE-MOD-005`, `RUST-STYLE-IMPL-001`, `RUST-STYLE-IMPL-003`.

**Semantic-backed:** `RUST-STYLE-LET-001` (AST edit generation with compiler-error diff validation during `tune`).

**Swift source-text-backed:** `SWIFT-STYLE-FILE-001`, `SWIFT-STYLE-IMPORT-004`, `SWIFT-STYLE-TYPE-001`, `SWIFT-STYLE-RUNTIME-001`, `SWIFT-STYLE-NUM-002`, `SWIFT-STYLE-READ-002`.

Update this list whenever `STYLE_RULE_IDS` or a rule's primary evidence source changes. Validate with the focused family tests and the shared all-target test when registration or dispatch changes.

`rules.rs` owns Rust dispatch. Numeric rules use a single syntax-token pass for ordinary literals and macro token trees. The registry has 36 Rust IDs and six Swift IDs. Serde default attributes are preserved and have no dedicated active rule. Import policy is distributed across `apps/vibe-style/src/style/imports/`, while compiler validation remains in `semantic.rs`.

## Binding and validation scope

The AST classification describes the primary detector and edit source. `TYPE-001` uses module-qualified type bindings, and import policy reserves conflicting generic parameter names. These static checks are not a complete compiler name resolver. Ambiguous or unsupported transformations stay manual or enter compiler-backed recovery.

Cargo validates the selected build configuration after binding changes. Runtime-output regressions cover namespace collisions and generic shadows that can still compile with changed behavior. Additional feature configurations and runtime contracts require their own validation.
