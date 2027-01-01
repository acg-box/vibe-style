---
type: Agent Context
title: Agent Context and Documentation Ownership
description: Safe-change boundaries, source-of-truth rules, OpenWiki update workflow, documentation contracts, and validation routing for future repository agents.
tags: [agents, documentation, policy]
openwiki:
  roles: [repository, workflow]
  change_kinds: [documentation, maintenance]
  source_paths: [AGENTS.md, CLAUDE.md, Makefile.toml]
  symbols: [lint, fmt, check, lint-vstyle]
  validation_commands: [cargo make check]
verified:
  - by: openwiki/0.11.0
    at: 2027-01-01T06:34:27.133Z
sources:
  - id: openwiki-source-8037e2358a2c4f9b2c722a11
    resource: repo://AGENTS.md
  - id: openwiki-source-a2371d6362e5db4bc834ad03
    resource: repo://CLAUDE.md
  - id: openwiki-source-c8b1a2a9f2113ec43d4066da
    resource: repo://Makefile.toml
generated: { by: "codex", at: "2027-01-01T06:34:27.133Z" }
---

# Agent Context

Source code and tests are authoritative for behavior. The generated `openwiki/` tree is an evidence index alongside `README.md` and the usage skill in `skills/vstyle/`. It is optional just-in-time context. Use retrieval when the task or a source uncertainty needs it. Prefer the narrowest quiet validation that proves a change and preserve full failure diagnostics.

## Documentation ownership

Use [quickstart](../quickstart.md) as the entrypoint. Route correctness contracts to [specifications](../specifications/style-rule-backends.md), procedures to [benchmark tracking](../operations/benchmark-tracking.md), current implementation to architecture pages, and rationale to the decisions lane. Keep one authoritative page per topic and link rather than duplicate. `index.md` files are reserved for deterministic generation; `_plan.md` is temporary.

Former documentation contracts are preserved in [documentation map](documentation-map.md): specs state purpose, normative status, read boundary, and definitions; runbooks state goal, inputs, dependencies, and verification; references state purpose, read boundary, exclusions, and coverage.

## Safe-change rules

Do not read or document secrets. Do not modify source code during wiki maintenance. Preserve accurate unrelated wiki content. For code changes, start with the affected entrypoint and symbol, follow imports and tests across boundaries, update the owning concept page, and validate the smallest relevant test. Public or runtime changes need consumer-facing validation, not only a defining-module check.

Use the OpenWiki update process when the documentation needs a refresh. Review the resulting diff against the source. The tracked GitHub workflow handles releases. Codex updates the affected pages before delivery and reviews gaps on Sundays. Claude follows `AGENTS.md` for repository guidance.

## Validation ownership

`Makefile.toml` defines the local commands. Run `cargo make lint` for Clippy and vstyle fixes. The `lint-vstyle` task builds the current source with `cargo run --locked` and runs `tune` in strict mode. Run `cargo make fmt` for Rust and TOML formatting. Use `cargo make check` to apply fixes, format files and run tests. Review the diff before committing.
