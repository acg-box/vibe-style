---
type: Rule Family Overview
title: Style Rule Families and Change Surface
description: Registered stable rule IDs, family ownership, backend classification, fixability boundaries, interactions, and test navigation for Rust and Swift checks.
tags: [rules, rust, swift, diagnostics]
openwiki:
  roles: [domain, architecture, testing]
  change_kinds: [rules, public-api, fixes]
  source_paths: [apps/vibe-style/src/style/shared.rs, apps/vibe-style/src/style/rules.rs, apps/vibe-style/src/style/file.rs, apps/vibe-style/src/style/module.rs, apps/vibe-style/src/style/imports.rs, apps/vibe-style/src/style/impls.rs, apps/vibe-style/src/style/generics.rs, apps/vibe-style/src/style/types.rs, apps/vibe-style/src/style/types/renames.rs, apps/vibe-style/src/style/module_tree.rs, apps/vibe-style/src/style/syntax.rs, apps/vibe-style/src/style/bindings.rs, apps/vibe-style/src/style/quality.rs, apps/vibe-style/src/style/spacing.rs, apps/vibe-style/src/style/test_modules.rs, apps/vibe-style/src/style/swift.rs]
  symbols: [STYLE_RULE_IDS, Violation, Edit, push_violation]
  test_paths: [apps/vibe-style/tests/pub_use_self_group.rs, apps/vibe-style/tests/let_mut_reorder.rs, apps/vibe-style/tests/type_alias_rename.rs, apps/vibe-style/tests/mod007_super_import.rs, apps/vibe-style/tests/swift_curate.rs]
  invariants: [Every registered ID is emitted through the shared diagnostic contract; rule IDs are stable and coverage prints the registry; overlapping edits must be resolved before application.]
  validation_commands: [cargo test --all-targets --all-features]
sources:
  - id: openwiki-source-25f1921e8ade549e1f7c4261
    resource: repo://apps/vibe-style/src/style.rs
  - id: openwiki-source-48e356bffe0eaecd0b79451f
    resource: repo://apps/vibe-style/src/style/file.rs
  - id: openwiki-source-bb49a4991d39e9a94aadd7a3
    resource: repo://apps/vibe-style/src/style/impls.rs
  - id: openwiki-source-7566cce8f7e319dad77769fd
    resource: repo://apps/vibe-style/src/style/imports.rs
  - id: openwiki-source-b8e926e0552aa0c8ea99b37f
    resource: repo://apps/vibe-style/src/style/imports/aliases.rs
  - id: openwiki-source-32497351970a98c4542f80e0
    resource: repo://apps/vibe-style/src/style/imports/analysis.rs
  - id: openwiki-source-35e8db1985a130ca02da3a93
    resource: repo://apps/vibe-style/src/style/imports/paths.rs
  - id: openwiki-source-7bd5a3c378cddd277fbe1ffb
    resource: repo://apps/vibe-style/src/style/module.rs
  - id: openwiki-source-4ca29120a417a44a82d96b8e
    resource: repo://apps/vibe-style/src/style/rules.rs
  - id: openwiki-source-67f64a2d1c70d4d4958e19b6
    resource: repo://apps/vibe-style/src/style/shared.rs
  - id: openwiki-source-2cbc1923976294f65038fe60
    resource: repo://apps/vibe-style/src/style/syntax.rs
  - id: openwiki-source-4d53dd86fb6f8690c606b558
    resource: repo://apps/vibe-style/src/style/types.rs
  - id: openwiki-source-742ff27c5b67146d79086f9e
    resource: repo://apps/vibe-style/src/style/types/renames.rs
  - id: openwiki-source-4cb7cac5c6f49840b5c03a3b
    resource: repo://apps/vibe-style/tests/type_alias_rename.rs
generated: { by: "codex", at: "2026-12-31T19:12:10.510Z" }
verified:
  - by: openwiki/0.11.0
    at: 2026-12-31T19:12:10.510Z
---

# Style Rule Families and Change Surface

This page is a rule-family and change-surface overview, not the complete ID catalog. `apps/vibe-style/src/style/shared.rs` is the registry and diagnostic contract. `STYLE_RULE_IDS` contains 42 stable IDs: 36 Rust IDs and six first-batch Swift IDs. A `Violation` carries file, line, rule, message, and fixability; an `Edit` carries byte range, replacement, and owning rule. The exact complete ID classification is canonical in [style rule backends](../specifications/style-rule-backends.md).

## Family ownership

| Family | Implementation | Representative evidence |
| --- | --- | --- |
| File | `apps/vibe-style/src/style/file.rs` | `RUST-STYLE-FILE-001` |
| Modules | `apps/vibe-style/src/style/module.rs` | `RUST-STYLE-MOD-001` through `MOD-007` |
| Imports and derives | `apps/vibe-style/src/style/imports.rs` and `apps/vibe-style/src/style/imports/` | `RUST-STYLE-IMPORT-001` through `IMPORT-012` |
| Impl and generics | `apps/vibe-style/src/style/impls.rs`, `apps/vibe-style/src/style/generics.rs` | `RUST-STYLE-IMPL-*`, `RUST-STYLE-GENERICS-*` |
| Types and bindings | `apps/vibe-style/src/style/types.rs`, `apps/vibe-style/src/style/types/renames.rs`, `apps/vibe-style/src/style/bindings.rs` | `RUST-STYLE-TYPE-001`, `RUST-STYLE-LET-001` |
| Quality/runtime/numbers/readability | `apps/vibe-style/src/style/quality.rs` | `RUST-STYLE-LOG-002`, `RUST-STYLE-RUNTIME-*`, `RUST-STYLE-NUM-*`, `RUST-STYLE-READ-002` |
| Spacing and test modules | `apps/vibe-style/src/style/spacing.rs`, `apps/vibe-style/src/style/test_modules.rs` | `RUST-STYLE-SPACE-*`, `RUST-STYLE-TEST-*` |
| Swift | `apps/vibe-style/src/style/swift.rs` | `SWIFT-STYLE-*` |

`apps/vibe-style/src/style/rules.rs` owns Rust dispatch. Import policy modules share path parsing, symbol inventories, reference rewriting, grouping, and plan sequencing. Serde default attributes are preserved; there is no active Serde-specific rule. The engine regression groups live in `apps/vibe-style/src/style/tests/`, while the integration targets verify binary consumers.

The exact backend classification for every ID is canonical in [style rule backends](../specifications/style-rule-backends.md), and the exact Swift applicability table is canonical in [Swift applicability](../specifications/swift-style-rule-applicability.md). Do not duplicate those full classifications here.

## Shared syntax and binding limits

`syntax.rs` expands import groups, `self` bindings, aliases, raw identifiers, and globs from the Rust AST. Import inventories, impl ordering, error-file qualification, and type-alias planning reuse these bindings. Invalid `Self` imports have a narrow recovery path in `qualification.rs`; general import parsing accepts valid syntax. Module documentation and `macro_rules!` names use AST properties, including Unicode names and inline block documentation.

`TYPE-001` plans use module-qualified type identities from `module_tree.rs`. Public path aliases retain visibility and attributes as reexports; private aliases keep the resolved target path. Type references and associated receivers are eligible, while bare values, enum variants, and macro names keep their namespace. Same-spelling aliases in separate modules are independent. Unresolved targets, local block aliases, duplicate conditional definitions, and unsupported import-owner changes are left for manual repair or compiler-backed recovery.

Import shortening reserves generic type and const parameter names. Import-alias removal and error-file qualification decline transformations when those names conflict with an imported binding. Primitive alias replacement retains a fully qualified primitive path when a local name shadows the primitive. Binding-sensitive regressions compare executable output, because a different binding can still compile.

## Extension recipe

1. Define detection and optional edit collection in the owning family module.
2. Register the stable ID in `STYLE_RULE_IDS` and ensure the rule is dispatched by the appropriate collector.
3. Preserve diagnostic formatting and fixability semantics in `Violation`/`Edit`.
4. If the rule crosses derive, import, compiler, or language boundaries, update the relevant normative specification and semantic fallback behavior.
5. Add a focused fixture test that exercises the violation, fix result, and remaining diagnostics; add consumer-facing CLI coverage only when the public command contract changes.

Run `cargo test --all-targets --all-features` for registry or shared dispatch changes. Use the narrow family integration test first for local rule edits.
