use std::collections::{HashMap, HashSet};

use ra_ap_syntax::{
	AstNode,
	ast::{HasAttrs, HasName, Item, ItemList, MacroCall, Module},
};

use crate::style::{
	shared::{self, Edit, FileContext, TopItem, TopKind, Violation},
	syntax,
};

#[derive(Clone)]
struct ModuleReorderEntry {
	has_blank_before: bool,
	type_owner: Option<String>,
	order: usize,
	line: usize,
	kind: TopKind,
	bucket: usize,
	hoist_for_macro_scope: bool,
	is_pub: bool,
	visibility: String,
	is_async: bool,
	text: String,
}

#[derive(Clone)]
struct ScopeTopItem {
	type_owner: Option<String>,
	kind: TopKind,
	line: usize,
	start_offset: usize,
	end_offset: usize,
	hoist_for_macro_scope: bool,
	is_pub: bool,
	visibility: String,
	is_async: bool,
	is_test_only: bool,
}

#[derive(Default)]
struct ModuleReorderLines {
	mod001: Vec<usize>,
	mod008: Vec<usize>,
	mod003: Vec<usize>,
}

pub(crate) fn check_module_order(
	ctx: &FileContext,
	violations: &mut Vec<Violation>,
	edits: &mut Vec<Edit>,
	emit_edits: bool,
) {
	check_module_doc_comments(ctx, violations);

	let items_for_order = collect_non_cfg_test_top_items(ctx);
	let (planned_reorder_edits, mod001_fixable_lines, mod008_fixable_lines, mod003_fixable_lines) =
		build_module_reorder_plans(ctx);

	if emit_edits {
		edits.extend(planned_reorder_edits);
	}

	push_mod001_order_violations(ctx, violations, &items_for_order, &mod001_fixable_lines);
	push_mod008_visibility_violations(ctx, violations, &items_for_order, &mod008_fixable_lines);
	push_mod003_async_violations(ctx, violations, &items_for_order, &mod003_fixable_lines);
	check_test_module_placement(ctx, violations, edits, emit_edits);

	for pair in ctx.top_items.windows(2) {
		let (prev, next) = (&pair[0], &pair[1]);

		check_item_gap(
			ctx,
			(prev.kind, &prev.visibility, prev.end_line),
			(next.kind, &next.visibility, next.start_line),
			violations,
			edits,
			emit_edits,
		);
	}

	check_nested_module_item_order(ctx, violations, edits, emit_edits);
}

fn check_module_doc_comments(ctx: &FileContext, violations: &mut Vec<Violation>) {
	for item in ctx.source_file.syntax().descendants().filter_map(Item::cast) {
		if !matches!(item, Item::Module(_)) {
			continue;
		}

		let Some(doc_line) = module_doc_attr_line(ctx, &item) else {
			continue;
		};

		shared::push_violation(
			violations,
			ctx,
			doc_line,
			"RUST-STYLE-MOD-004",
			"Do not write module docs as outer comments on `mod`; place module docs inside the module with `//!`.",
			false,
		);
	}
}

fn module_doc_attr_line(ctx: &FileContext, item: &Item) -> Option<usize> {
	let token = item.doc_comments().find_map(|comment| comment.outer_doc_comment_token())?;

	Some(shared::line_from_offset(&ctx.line_starts, usize::from(token.text_range().start())))
}

fn collect_non_cfg_test_top_items(ctx: &FileContext) -> Vec<&TopItem> {
	ctx.top_items.iter().filter(|item| !item.is_test_only).collect::<Vec<_>>()
}

fn push_mod001_order_violations(
	ctx: &FileContext,
	violations: &mut Vec<Violation>,
	items_for_order: &[&TopItem],
	mod001_fixable_lines: &HashSet<usize>,
) {
	let mut order_seen: Vec<usize> = Vec::new();

	for item in items_for_order {
		let Some(order) = order_bucket(item.kind) else {
			continue;
		};

		if let Some(last) = order_seen.last().copied()
			&& order < last
		{
			shared::push_violation(
				violations,
				ctx,
				item.line,
				"RUST-STYLE-MOD-001",
				"Top-level module item order does not match the required order.",
				mod001_fixable_lines.contains(&item.line),
			);
		}

		order_seen.push(order);
	}
}

fn push_mod008_visibility_violations(
	ctx: &FileContext,
	violations: &mut Vec<Violation>,
	items_for_order: &[&TopItem],
	mod008_fixable_lines: &HashSet<usize>,
) {
	let mut non_pub_seen: HashMap<TopKind, bool> = HashMap::new();
	let mut seen_visibility_batches: HashMap<TopKind, HashSet<String>> = HashMap::new();
	let mut active_visibility_batch: HashMap<TopKind, String> = HashMap::new();

	for item in items_for_order {
		let seen_non_pub = non_pub_seen.get(&item.kind).copied().unwrap_or(false);
		let mut has_mod008_violation = false;

		if item.is_pub && seen_non_pub {
			has_mod008_violation = true;
		}
		if !item.is_pub {
			non_pub_seen.insert(item.kind, true);
		}

		let previous_visibility = active_visibility_batch.get(&item.kind);

		if previous_visibility != Some(&item.visibility) {
			let seen_for_kind = seen_visibility_batches.entry(item.kind).or_default();

			if seen_for_kind.contains(&item.visibility) {
				has_mod008_violation = true;
			}

			seen_for_kind.insert(item.visibility.clone());
			active_visibility_batch.insert(item.kind, item.visibility.clone());
		}
		if has_mod008_violation {
			shared::push_violation(
				violations,
				ctx,
				item.line,
				"RUST-STYLE-MOD-008",
				"Place pub items before non-pub items within the same group.",
				mod008_fixable_lines.contains(&item.line),
			);
		}
	}
}

fn push_mod003_async_violations(
	ctx: &FileContext,
	violations: &mut Vec<Violation>,
	items_for_order: &[&TopItem],
	mod003_fixable_lines: &HashSet<usize>,
) {
	let mut async_seen = HashMap::new();

	async_seen.insert(true, false);
	async_seen.insert(false, false);

	for item in items_for_order {
		if item.kind != TopKind::Fn {
			continue;
		}

		let key = item.is_pub;

		if item.is_async {
			async_seen.insert(key, true);
		} else if async_seen.get(&key).copied().unwrap_or(false) {
			shared::push_violation(
				violations,
				ctx,
				item.line,
				"RUST-STYLE-MOD-003",
				"Place non-async functions before async functions at the same visibility.",
				mod003_fixable_lines.contains(&item.line),
			);
		}
	}
}

fn check_test_module_placement(
	ctx: &FileContext,
	violations: &mut Vec<Violation>,
	edits: &mut Vec<Edit>,
	emit_edits: bool,
) {
	let Some(last) = ctx.top_items.iter().rposition(|item| !item.is_test_only) else { return };
	let Some(first) = ctx.top_items[..last].iter().position(|item| item.is_test_only) else {
		return;
	};
	let items = &ctx.top_items[first..=last];
	let (mut production, tests): (Vec<_>, Vec<_>) =
		items.iter().partition(|item| !item.is_test_only);

	production.extend(&tests);

	let edit = shared::reorder_items(ctx, items, &production, "RUST-STYLE-MOD-001");

	for item in tests {
		shared::push_violation(
			violations,
			ctx,
			item.line,
			"RUST-STYLE-MOD-001",
			"Place test-only modules after all non-test items.",
			edit.is_some(),
		);
	}

	if emit_edits && let Some(edit) = edit {
		edits.push(edit);
	}
}

fn order_bucket(kind: TopKind) -> Option<usize> {
	match kind {
		TopKind::Mod => Some(0),
		TopKind::Use => Some(1),
		TopKind::MacroRules => Some(2),
		TopKind::Type => Some(3),
		TopKind::Const => Some(4),
		TopKind::Static => Some(5),
		TopKind::Trait => Some(6),
		TopKind::Enum | TopKind::Struct | TopKind::Impl => Some(8),
		TopKind::Fn => Some(10),
		TopKind::Other => None,
	}
}

fn separator_blank_only(ctx: &FileContext, prev: &TopItem, next: &TopItem) -> bool {
	if prev.end_line >= next.start_line.saturating_sub(1) {
		return true;
	}

	ctx.lines[prev.end_line..next.start_line.saturating_sub(1)]
		.iter()
		.all(|line| line.trim().is_empty())
}

fn is_reorderable_kind(kind: TopKind) -> bool {
	matches!(
		kind,
		TopKind::Mod
			| TopKind::Use
			| TopKind::MacroRules
			| TopKind::Type
			| TopKind::Const
			| TopKind::Static
			| TopKind::Trait
			| TopKind::Enum
			| TopKind::Struct
			| TopKind::Impl
			| TopKind::Fn
	)
}

fn is_const_like_kind(kind: TopKind) -> bool {
	matches!(kind, TopKind::Const | TopKind::Static)
}

fn is_compact_top_level_group_pair(
	prev_kind: TopKind,
	prev_visibility: &str,
	next_kind: TopKind,
	next_visibility: &str,
) -> bool {
	prev_kind == next_kind
		&& prev_visibility == next_visibility
		&& (prev_kind == TopKind::Mod || is_const_like_kind(prev_kind))
}

fn check_item_gap(
	ctx: &FileContext,
	prev: (TopKind, &str, usize),
	next: (TopKind, &str, usize),
	violations: &mut Vec<Violation>,
	edits: &mut Vec<Edit>,
	emit_edits: bool,
) {
	let (prev_kind, prev_visibility, end_line) = prev;
	let (next_kind, next_visibility, start_line) = next;

	if end_line >= start_line {
		return;
	}

	let between = &ctx.lines[end_line..start_line - 1];
	let blanks = between.iter().filter(|line| line.trim().is_empty()).count();
	let fixable = blanks == between.len();
	let (rule, message, replacement) = if is_compact_top_level_group_pair(
		prev_kind,
		prev_visibility,
		next_kind,
		next_visibility,
	) {
		if blanks == 0 {
			return;
		}

		let message = if prev_kind == TopKind::Mod {
			"Do not insert blank lines within module declaration groups."
		} else {
			"Do not insert blank lines within constant declaration groups."
		};

		("RUST-STYLE-SPACE-003", message, "")
	} else if prev_kind == next_kind && prev_visibility != next_visibility {
		if blanks == 1 {
			return;
		}

		(
			"RUST-STYLE-SPACE-005",
			"Insert exactly one blank line between visibility batches within the same item kind.",
			"\n",
		)
	} else {
		if !fixable || blanks <= 1 {
			return;
		}

		("RUST-STYLE-SPACE-003", "Do not insert extra blank lines between top-level items.", "\n")
	};

	shared::push_violation(violations, ctx, start_line, rule, message, fixable);

	if emit_edits && fixable {
		edits.push(Edit {
			start: ctx.line_starts[end_line],
			end: ctx.line_starts[start_line - 1],
			replacement: replacement.to_owned(),
			rule,
		});
	}
}

fn check_nested_module_item_order(
	ctx: &FileContext,
	violations: &mut Vec<Violation>,
	edits: &mut Vec<Edit>,
	emit_edits: bool,
) {
	for module in ctx.source_file.syntax().descendants().filter_map(Module::cast) {
		let Some(item_list) = module.item_list() else {
			continue;
		};
		let items = collect_scope_top_items(ctx, &item_list);

		if items.len() < 2 {
			continue;
		}

		for pair in items.windows(2) {
			let (prev, next) = (&pair[0], &pair[1]);
			let end_line = shared::line_from_offset(&ctx.line_starts, prev.end_offset - 1);

			check_item_gap(
				ctx,
				(prev.kind, &prev.visibility, end_line),
				(next.kind, &next.visibility, next.line),
				violations,
				edits,
				emit_edits,
			);
		}

		check_scope_top_item_runs(ctx, &items, violations, edits, emit_edits);
	}
}

fn collect_scope_top_items(ctx: &FileContext, item_list: &ItemList) -> Vec<ScopeTopItem> {
	let mut items = Vec::new();

	for item in item_list.syntax().children().filter_map(Item::cast) {
		let text_range = item.syntax().text_range();
		let syntax_start = usize::from(text_range.start());
		let line = shared::line_from_offset(&ctx.line_starts, syntax_start);
		let Some((start_offset, end_offset)) =
			shared::item_text_range(ctx, syntax_start, usize::from(text_range.end()))
		else {
			continue;
		};
		let visibility = shared::item_visibility_key(&item);
		let is_test_only = matches!(item, Item::Module(_)) && syntax::is_test_only(item.attrs());
		let hoist_for_macro_scope = scope_item_should_hoist_for_macro_scope(item_list, &item);

		items.push(ScopeTopItem {
			type_owner: match &item {
				Item::Struct(node) => node.name().map(|name| name.text().to_string()),
				Item::Enum(node) => node.name().map(|name| name.text().to_string()),
				Item::Impl(node) => node.self_ty().and_then(|ty| {
					shared::extract_impl_target_name(&ty.syntax().text().to_string())
				}),
				_ => None,
			},
			kind: shared::classify_top_kind(&item),
			line,
			start_offset,
			end_offset,
			hoist_for_macro_scope,
			is_pub: !visibility.is_empty(),
			visibility,
			is_async: matches!(&item, Item::Fn(func) if func.async_token().is_some()),
			is_test_only,
		});
	}

	items
}

fn scope_item_should_hoist_for_macro_scope(item_list: &ItemList, item: &Item) -> bool {
	let Item::MacroRules(macro_rules) = item else {
		return false;
	};
	let Some(name) = macro_rules.name().map(|name| name.text().to_string()) else {
		return false;
	};

	scope_has_macro_call(item_list, name.as_str())
}

fn scope_has_macro_call(item_list: &ItemList, macro_name: &str) -> bool {
	for macro_call in item_list.syntax().descendants().filter_map(MacroCall::cast) {
		let Some(path_text) = macro_call.path().map(|path| path.syntax().text().to_string()) else {
			continue;
		};
		let Some(last_segment) = path_text.rsplit("::").next() else {
			continue;
		};

		if !syntax::is_same_ident(last_segment.trim(), macro_name) {
			continue;
		}

		return true;
	}

	false
}

fn scope_separator_blank_only(ctx: &FileContext, prev: &ScopeTopItem, next: &ScopeTopItem) -> bool {
	if prev.end_offset >= next.start_offset {
		return true;
	}

	ctx.text
		.get(prev.end_offset..next.start_offset)
		.is_some_and(|between| between.trim().is_empty())
}

fn check_scope_top_item_runs(
	ctx: &FileContext,
	items: &[ScopeTopItem],
	violations: &mut Vec<Violation>,
	edits: &mut Vec<Edit>,
	emit_edits: bool,
) {
	let mut idx = 0_usize;

	while idx < items.len() {
		let end = scope_module_reorder_run_end(ctx, items, idx);
		let run = &items[idx..end];

		if let Some((edit, run_lines)) = build_scope_module_reorder_run_edit(ctx, run) {
			let fixable = !ctx.ignores.blocks_edit(&edit, &ctx.line_starts);

			push_scope_reorder_violations(ctx, violations, &run_lines, fixable);

			if emit_edits && fixable {
				edits.push(edit);
			}
		}

		idx = end;
	}
}

fn scope_module_reorder_run_end(ctx: &FileContext, items: &[ScopeTopItem], start: usize) -> usize {
	let Some(first) = items.get(start) else {
		return start;
	};

	if first.is_test_only || !is_reorderable_kind(first.kind) {
		return start + 1;
	}

	let mut end = start + 1;

	while end < items.len() {
		let previous = &items[end - 1];
		let candidate = &items[end];

		if candidate.is_test_only || !is_reorderable_kind(candidate.kind) {
			break;
		}
		if !scope_separator_blank_only(ctx, previous, candidate) {
			break;
		}

		end += 1;
	}

	end
}

fn build_scope_module_reorder_run_edit(
	ctx: &FileContext,
	run: &[ScopeTopItem],
) -> Option<(Edit, ModuleReorderLines)> {
	if run.len() < 2
		|| run.windows(2).any(|pair| !scope_separator_blank_only(ctx, &pair[0], &pair[1]))
	{
		return None;
	}

	let entries = collect_scope_module_reorder_entries(ctx, run)?;
	let run_lines = collect_module_reorder_lines(&entries);
	let ordered = sorted_module_reorder_entries(&entries);

	if entries.iter().map(|entry| entry.order).eq(ordered.iter().map(|entry| entry.order)) {
		return None;
	}

	let run_start = run.first()?.start_offset;
	let run_end = run.last()?.end_offset;
	let original = ctx.text.get(run_start..run_end)?;
	let replacement = build_module_reorder_replacement(original, &ordered);
	let rule = select_module_reorder_rule(&run_lines);

	Some((Edit { start: run_start, end: run_end, replacement, rule }, run_lines))
}

fn collect_scope_module_reorder_entries(
	ctx: &FileContext,
	run: &[ScopeTopItem],
) -> Option<Vec<ModuleReorderEntry>> {
	let mut entries = Vec::with_capacity(run.len());

	for (offset, item) in run.iter().enumerate() {
		let slice = ctx.text.get(item.start_offset..item.end_offset)?;

		entries.push(ModuleReorderEntry {
			has_blank_before: offset > 0
				&& item.line
					> shared::line_from_offset(&ctx.line_starts, run[offset - 1].end_offset - 1)
						+ 1,
			type_owner: item.type_owner.clone(),
			order: offset,
			line: item.line,
			kind: item.kind,
			bucket: order_bucket(item.kind).unwrap_or(usize::MAX),
			hoist_for_macro_scope: item.hoist_for_macro_scope,
			is_pub: item.is_pub,
			visibility: item.visibility.clone(),
			is_async: item.is_async,
			text: slice.trim_end_matches('\n').to_owned(),
		});
	}

	Some(entries)
}

fn push_scope_reorder_violations(
	ctx: &FileContext,
	violations: &mut Vec<Violation>,
	run_lines: &ModuleReorderLines,
	fixable: bool,
) {
	for line in &run_lines.mod001 {
		shared::push_violation(
			violations,
			ctx,
			*line,
			"RUST-STYLE-MOD-001",
			"Top-level module item order does not match the required order.",
			fixable,
		);
	}
	for line in &run_lines.mod008 {
		shared::push_violation(
			violations,
			ctx,
			*line,
			"RUST-STYLE-MOD-008",
			"Place pub items before non-pub items within the same group.",
			fixable,
		);
	}
	for line in &run_lines.mod003 {
		shared::push_violation(
			violations,
			ctx,
			*line,
			"RUST-STYLE-MOD-003",
			"Place non-async functions before async functions at the same visibility.",
			fixable,
		);
	}
}

fn build_module_reorder_plans(
	ctx: &FileContext,
) -> (Vec<Edit>, HashSet<usize>, HashSet<usize>, HashSet<usize>) {
	let mut edits = Vec::new();
	let mut mod001_fixable_lines = HashSet::new();
	let mut mod008_fixable_lines = HashSet::new();
	let mut mod003_fixable_lines = HashSet::new();
	let mut idx = 0_usize;

	while idx < ctx.top_items.len() {
		let end = module_reorder_run_end(ctx, idx);
		let run = &ctx.top_items[idx..end];
		let Some((edit, run_lines)) = build_module_reorder_run_edit(ctx, run) else {
			idx = end;

			continue;
		};

		if ctx.ignores.blocks_edit(&edit, &ctx.line_starts) {
			idx = end;

			continue;
		}

		for line in run_lines.mod001 {
			mod001_fixable_lines.insert(line);
		}
		for line in run_lines.mod008 {
			mod008_fixable_lines.insert(line);
		}
		for line in run_lines.mod003 {
			mod003_fixable_lines.insert(line);
		}

		edits.push(edit);

		idx = end;
	}

	(edits, mod001_fixable_lines, mod008_fixable_lines, mod003_fixable_lines)
}

fn module_reorder_run_end(ctx: &FileContext, start: usize) -> usize {
	let Some(first) = ctx.top_items.get(start) else {
		return start;
	};

	if first.is_test_only || !is_reorderable_kind(first.kind) {
		return start + 1;
	}

	let mut end = start + 1;

	while end < ctx.top_items.len() {
		let previous = &ctx.top_items[end - 1];
		let candidate = &ctx.top_items[end];

		if candidate.is_test_only || !is_reorderable_kind(candidate.kind) {
			break;
		}
		if !separator_blank_only(ctx, previous, candidate) {
			break;
		}

		end += 1;
	}

	end
}

fn build_module_reorder_run_edit(
	ctx: &FileContext,
	run: &[TopItem],
) -> Option<(Edit, ModuleReorderLines)> {
	if run.len() < 2 || run.windows(2).any(|pair| !separator_blank_only(ctx, &pair[0], &pair[1])) {
		return None;
	}

	let entries = collect_module_reorder_entries(ctx, run)?;
	let run_lines = collect_module_reorder_lines(&entries);

	if run_lines.mod001.is_empty() && run_lines.mod008.is_empty() && run_lines.mod003.is_empty() {
		return None;
	}

	let ordered = sorted_module_reorder_entries(&entries);

	if entries.iter().map(|entry| entry.order).collect::<Vec<_>>()
		== ordered.iter().map(|entry| entry.order).collect::<Vec<_>>()
	{
		return None;
	}

	let (run_start, _) = shared::item_text_range(ctx, run[0].start_offset, run[0].end_offset)?;
	let run_end = shared::item_text_range(
		ctx,
		run[run.len() - 1].start_offset,
		run[run.len() - 1].end_offset,
	)
	.map(|(_, end_offset)| end_offset)
	.unwrap_or(run_start);
	let original = ctx.text.get(run_start..run_end).unwrap_or_default();
	let replacement = build_module_reorder_replacement(original, &ordered);
	let rule = select_module_reorder_rule(&run_lines);

	Some((Edit { start: run_start, end: run_end, replacement, rule }, run_lines))
}

fn collect_module_reorder_entries(
	ctx: &FileContext,
	run: &[TopItem],
) -> Option<Vec<ModuleReorderEntry>> {
	let mut entries = Vec::with_capacity(run.len());

	for (offset, item) in run.iter().enumerate() {
		let (start, end_offset) = shared::item_text_range(ctx, item.start_offset, item.end_offset)?;
		let slice = ctx.text.get(start..end_offset)?;

		entries.push(ModuleReorderEntry {
			has_blank_before: offset > 0 && item.start_line > run[offset - 1].end_line + 1,
			type_owner: if item.kind == TopKind::Impl {
				item.impl_target.clone()
			} else if matches!(item.kind, TopKind::Struct | TopKind::Enum) {
				item.name.clone()
			} else {
				None
			},
			order: offset,
			line: item.line,
			kind: item.kind,
			bucket: order_bucket(item.kind).unwrap_or(usize::MAX),
			hoist_for_macro_scope: false,
			is_pub: item.is_pub,
			visibility: item.visibility.clone(),
			is_async: item.is_async,
			text: slice.trim_end_matches('\n').to_owned(),
		});
	}

	Some(entries)
}

fn collect_module_reorder_lines(entries: &[ModuleReorderEntry]) -> ModuleReorderLines {
	let mut out = ModuleReorderLines::default();
	let mut last_bucket = None;

	for entry in entries {
		if let Some(last) = last_bucket
			&& entry.bucket < last
		{
			out.mod001.push(entry.line);
		}

		last_bucket = Some(entry.bucket);
	}
	for (idx, entry) in entries.iter().enumerate() {
		if entry.hoist_for_macro_scope && idx > 0 {
			out.mod001.push(entry.line);
		}
	}

	let mut seen_non_pub_by_kind = HashMap::new();
	let mut seen_visibility_batches_by_kind: HashMap<TopKind, HashSet<String>> = HashMap::new();
	let mut active_visibility_batch_by_kind: HashMap<TopKind, String> = HashMap::new();

	for entry in entries {
		let seen_non_pub = seen_non_pub_by_kind.get(&entry.kind).copied().unwrap_or(false);
		let mut has_mod008_violation = false;

		if entry.is_pub && seen_non_pub {
			has_mod008_violation = true;
		}
		if !entry.is_pub {
			seen_non_pub_by_kind.insert(entry.kind, true);
		}

		let previous_visibility = active_visibility_batch_by_kind.get(&entry.kind);

		if previous_visibility != Some(&entry.visibility) {
			let seen_for_kind = seen_visibility_batches_by_kind.entry(entry.kind).or_default();

			if seen_for_kind.contains(&entry.visibility) {
				has_mod008_violation = true;
			}

			seen_for_kind.insert(entry.visibility.clone());
			active_visibility_batch_by_kind.insert(entry.kind, entry.visibility.clone());
		}
		if has_mod008_violation {
			out.mod008.push(entry.line);
		}
	}

	let mut seen_async_by_visibility = HashMap::new();

	seen_async_by_visibility.insert(true, false);
	seen_async_by_visibility.insert(false, false);

	for entry in entries {
		if entry.kind != TopKind::Fn {
			continue;
		}
		if entry.is_async {
			seen_async_by_visibility.insert(entry.is_pub, true);
		} else if seen_async_by_visibility.get(&entry.is_pub).copied().unwrap_or(false) {
			out.mod003.push(entry.line);
		}
	}

	out
}

fn adjacent_type_anchors(entries: &[ModuleReorderEntry]) -> Vec<usize> {
	let mut anchor: Option<&ModuleReorderEntry> = None;

	entries
		.iter()
		.map(|entry| {
			if entry.kind == TopKind::Impl
				&& let Some(owner) = anchor
				&& owner.type_owner.is_some()
				&& owner.type_owner == entry.type_owner
			{
				return owner.order;
			}

			anchor = matches!(entry.kind, TopKind::Struct | TopKind::Enum).then_some(entry);

			entry.order
		})
		.collect()
}

fn sorted_module_reorder_entries(entries: &[ModuleReorderEntry]) -> Vec<ModuleReorderEntry> {
	let mut kind_order = HashMap::new();
	let mut visibility_batch_order_by_kind: HashMap<(TopKind, String), usize> = HashMap::new();
	let mut next_visibility_order_by_kind: HashMap<TopKind, usize> = HashMap::new();

	for entry in entries {
		if !kind_order.contains_key(&entry.kind) {
			let next_order = kind_order.len();

			kind_order.insert(entry.kind, next_order);
		}

		let key = (entry.kind, entry.visibility.clone());

		visibility_batch_order_by_kind.entry(key).or_insert_with(|| {
			let next_order = next_visibility_order_by_kind.get(&entry.kind).copied().unwrap_or(0);

			next_visibility_order_by_kind.insert(entry.kind, next_order + 1);

			next_order
		});
	}

	let anchors = adjacent_type_anchors(entries);
	let mut ordered = entries.to_owned();

	ordered.sort_by_key(|original| {
		let entry = &entries[anchors[original.order]];

		(
			if entry.hoist_for_macro_scope { 0 } else { 1 },
			entry.bucket,
			kind_order.get(&entry.kind).copied().unwrap_or(usize::MAX),
			if entry.is_pub { 0 } else { 1 },
			visibility_batch_order_by_kind
				.get(&(entry.kind, entry.visibility.clone()))
				.copied()
				.unwrap_or(usize::MAX),
			if entry.kind == TopKind::Fn && entry.is_async { 1 } else { 0 },
			original.order,
		)
	});

	ordered
}

fn build_module_reorder_replacement(original: &str, ordered: &[ModuleReorderEntry]) -> String {
	let mut replacement = String::new();

	for (position, entry) in ordered.iter().enumerate() {
		if position > 0 {
			let prev = &ordered[position - 1];
			let is_compact_group = is_compact_top_level_group_pair(
				prev.kind,
				&prev.visibility,
				entry.kind,
				&entry.visibility,
			);
			let is_first_impl = matches!(prev.kind, TopKind::Struct | TopKind::Enum)
				&& entry.kind == TopKind::Impl
				&& prev.type_owner.is_some()
				&& prev.type_owner == entry.type_owner;
			let is_compact_import_group = prev.kind == TopKind::Use
				&& entry.kind == TopKind::Use
				&& prev.order + 1 == entry.order
				&& !entry.has_blank_before;

			if is_compact_group || is_first_impl || is_compact_import_group {
				replacement.push('\n');
			} else {
				replacement.push_str("\n\n");
			}
		}

		replacement.push_str(&entry.text);
	}

	if original.ends_with('\n') {
		replacement.push('\n');
	}

	replacement
}

fn select_module_reorder_rule(lines: &ModuleReorderLines) -> &'static str {
	let has_mod001_violation = !lines.mod001.is_empty();
	let has_mod008_violation = !lines.mod008.is_empty();
	let has_mod003_violation = !lines.mod003.is_empty();

	if has_mod001_violation {
		"RUST-STYLE-MOD-001"
	} else if has_mod003_violation && !has_mod008_violation {
		"RUST-STYLE-MOD-003"
	} else {
		"RUST-STYLE-MOD-008"
	}
}
