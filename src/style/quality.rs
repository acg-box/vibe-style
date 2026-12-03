use std::path::Path;

use ra_ap_syntax::{
	AstNode, AstToken, SyntaxKind,
	ast::{
		self, Fn, HasArgList, HasAttrs, HasModuleItem, HasName, Item, Literal, LiteralKind,
		MacroCall, MethodCallExpr, Module, StmtList,
	},
};

use crate::style::{
	extract,
	shared::{
		self, Edit, FUNCTION_LINE_LIMIT, FileContext, SNAKE_CASE_RE, StyleLanguage, Violation,
	},
	syntax,
};

const NUMERIC_SUFFIXES: [&str; 14] = [
	"usize", "isize", "u128", "i128", "u64", "i64", "u32", "i32", "u16", "i16", "u8", "i8", "f64",
	"f32",
];

pub(crate) fn check_logging_quality(ctx: &FileContext, violations: &mut Vec<Violation>) {
	for macro_call in ctx.source_file.syntax().descendants().filter_map(MacroCall::cast) {
		let Some(path_text) = macro_path_text(&macro_call) else {
			continue;
		};
		let normalized = path_text.replace(' ', "");

		if !matches!(
			normalized.as_str(),
			"tracing::trace"
				| "tracing::debug"
				| "tracing::info"
				| "tracing::warn"
				| "tracing::error"
		) {
			continue;
		}

		let Some(tt) = macro_call.token_tree() else {
			continue;
		};
		// Nested token trees are single arguments at this level. Only a standalone
		// string after an argument boundary is the event's format string.
		let mut parts =
			tt.syntax().children_with_tokens().filter(|part| !part.kind().is_trivia()).peekable();
		let close_kind = tt.right_delimiter_token().map(|close| close.kind());
		let mut at_start = true;

		parts.next();

		while let Some(part) = parts.next() {
			let kind = part.kind();

			if at_start
				&& let Some(literal) = part.into_token().and_then(ast::String::cast)
				&& parts.peek().is_some_and(|next| {
					next.kind() == SyntaxKind::COMMA || Some(next.kind()) == close_kind
				})
				&& let Ok(value) = literal.value()
			{
				if format_has_placeholder(&value) {
					let line = shared::line_from_offset(
						&ctx.line_starts,
						usize::from(macro_call.syntax().text_range().start()),
					);

					shared::push_violation(
						violations,
						ctx,
						line,
						"RUST-STYLE-LOG-002",
						"Use structured fields for dynamic log values.",
						false,
					);
				}

				break;
			}

			at_start = kind == SyntaxKind::COMMA;
		}
	}
}

pub(crate) fn check_expect_unwrap(ctx: &FileContext, violations: &mut Vec<Violation>) {
	if is_test_file(&ctx.path) {
		return;
	}

	let mut external_test_only = None;

	for method_call in ctx.source_file.syntax().descendants().filter_map(MethodCallExpr::cast) {
		let Some(name) = method_call.name_ref().map(|name| name.text().to_string()) else {
			continue;
		};

		if !matches!(name.as_str(), "unwrap" | "expect") {
			continue;
		}
		if method_call_in_test_context(&method_call) {
			continue;
		}
		if *external_test_only.get_or_insert_with(|| ctx.modules.is_test_only(&ctx.path)) {
			return;
		}

		let line = method_call_line(ctx, &method_call);

		match name.as_str() {
			"unwrap" => handle_unwrap_call(ctx, violations, line),
			"expect" => handle_expect_call(ctx, violations, &method_call, line),
			_ => {},
		}
	}
}

pub(crate) fn check_numeric_literals(
	ctx: &FileContext,
	violations: &mut Vec<Violation>,
	edits: &mut Vec<Edit>,
	emit_edits: bool,
) {
	for token in ctx
		.source_file
		.syntax()
		.descendants_with_tokens()
		.filter_map(|element| element.into_token())
		.filter(|token| matches!(token.kind(), SyntaxKind::INT_NUMBER | SyntaxKind::FLOAT_NUMBER))
	{
		let literal_text = token.text().to_string();

		if literal_text.is_empty() || !literal_text.as_bytes()[0].is_ascii_digit() {
			continue;
		}

		let range = token.text_range();
		let start = usize::from(range.start());
		let end = usize::from(range.end());

		if start >= end {
			continue;
		}

		let line = shared::line_from_offset(&ctx.line_starts, start);

		if let Some(suffix_start) = numeric_suffix_start(&literal_text) {
			let body = &literal_text[..suffix_start];

			if is_decimal_body(body) && !body.ends_with('_') {
				shared::push_violation(
					violations,
					ctx,
					line,
					"RUST-STYLE-NUM-001",
					"Numeric suffixes must be separated by an underscore (for example 10_f32).",
					true,
				);

				if emit_edits {
					edits.push(Edit {
						start: start + suffix_start,
						end: start + suffix_start,
						replacement: "_".to_owned(),
						rule: "RUST-STYLE-NUM-001",
					});
				}
			}
		}

		let number = numeric_suffix_start(&literal_text).map_or(literal_text.as_str(), |start| {
			literal_text[..start].strip_suffix('_').unwrap_or(&literal_text[..start])
		});
		let Some(int_part) = shared::ungrouped_decimal_digits(number) else { continue };

		shared::push_violation(
			violations,
			ctx,
			line,
			"RUST-STYLE-NUM-002",
			"Integers with more than three digits must use underscore separators.",
			true,
		);

		if emit_edits {
			edits.push(Edit {
				start,
				end: start + int_part.len(),
				replacement: shared::add_numeric_grouping(int_part),
				rule: "RUST-STYLE-NUM-002",
			});
		}
	}
}

pub(crate) fn function_ranges(ctx: &FileContext) -> Vec<(usize, usize)> {
	let mut ranges = Vec::new();

	for function in ctx.source_file.syntax().descendants().filter_map(Fn::cast) {
		let Some(body) = function.body() else {
			continue;
		};
		let (start_line, end_line) =
			shared::text_range_to_lines(&ctx.line_starts, body.syntax().text_range());

		ranges.push((start_line.saturating_sub(1), end_line.saturating_sub(1)));
	}

	ranges
}

pub(crate) fn check_function_length(
	ctx: &FileContext,
	violations: &mut Vec<Violation>,
	edits: &mut Vec<Edit>,
	emit_edits: bool,
) {
	for function in ctx.source_file.syntax().descendants().filter_map(Fn::cast) {
		let Some(body) = function.body().and_then(|body| body.stmt_list()) else { continue };
		let (first, last) =
			shared::text_range_to_lines(&ctx.line_starts, body.syntax().text_range());

		if last - first < FUNCTION_LINE_LIMIT {
			continue;
		}

		let count = body_code_lines(ctx, &body);

		if count > FUNCTION_LINE_LIMIT {
			let plan = extract::terminal_branch(ctx, &function, count)
				.filter(|edit| !ctx.ignores.blocks_edit(edit, &ctx.line_starts));

			shared::check_body_line_count(
				&ctx.path,
				first,
				count,
				StyleLanguage::Rust,
				plan.is_some(),
				violations,
			);

			if let Some(edit) = plan
				&& emit_edits
			{
				edits.push(edit);
			}
		}
	}
}

pub(crate) fn body_code_lines(ctx: &FileContext, body: &StmtList) -> usize {
	let mut count = 0;
	let mut previous = 0;
	let open = body.l_curly_token();
	let close = body.r_curly_token();

	for token in body.syntax().descendants_with_tokens().filter_map(|part| part.into_token()) {
		if token.kind().is_trivia()
			|| Some(&token) == open.as_ref()
			|| Some(&token) == close.as_ref()
		{
			continue;
		}

		let (start, end) = shared::text_range_to_lines(&ctx.line_starts, token.text_range());

		count += (end + 1).saturating_sub(start.max(previous + 1));
		previous = end;
	}

	count
}

pub(crate) fn check_test_rules(ctx: &FileContext, violations: &mut Vec<Violation>) {
	for function in ctx.source_file.syntax().descendants().filter_map(Fn::cast) {
		if !is_test_function(&function) {
			continue;
		}

		let name = function.name().map(|name| name.text().to_string()).unwrap_or_default();

		if !SNAKE_CASE_RE.is_match(&name) || !name.contains('_') {
			let line = shared::line_from_offset(
				&ctx.line_starts,
				usize::from(function.syntax().text_range().start()),
			);

			shared::push_violation(
				violations,
				ctx,
				line,
				"RUST-STYLE-TEST-001",
				"Test function names should be descriptive snake_case.",
				false,
			);
		}
	}
	for module in ctx.source_file.syntax().descendants().filter_map(Module::cast) {
		let Some(name) = module.name().map(|name| name.text().to_string()) else {
			continue;
		};

		if name != "_test" {
			continue;
		}
		if !syntax::is_test_only(module.attrs()) {
			continue;
		}

		if let Some(list) = module.item_list()
			&& let Some(item) = list.items().find(|item| match item {
				Item::Use(import) => import
					.use_tree()
					.and_then(|tree| syntax::parse_use_bindings(&tree.syntax().text().to_string()))
					.is_some_and(|bindings| {
						bindings.iter().any(|binding| binding.alias.as_deref() != Some("_"))
					}),
				_ => true,
			}) {
			let line = shared::line_from_offset(
				&ctx.line_starts,
				usize::from(item.syntax().text_range().start()),
			);

			shared::push_violation(
				violations,
				ctx,
				line,
				"RUST-STYLE-TEST-002",
				"The test-only _test module is reserved for keep-alive imports.",
				false,
			);
		}
	}
}

fn method_call_line(ctx: &FileContext, method_call: &MethodCallExpr) -> usize {
	shared::line_from_offset(
		&ctx.line_starts,
		usize::from(method_call.syntax().text_range().start()),
	)
}

fn handle_unwrap_call(ctx: &FileContext, violations: &mut Vec<Violation>, line: usize) {
	shared::push_violation(
		violations,
		ctx,
		line,
		"RUST-STYLE-RUNTIME-001",
		"Do not use unwrap() in non-test code.",
		false,
	);
}

fn handle_expect_call(
	ctx: &FileContext,
	violations: &mut Vec<Violation>,
	method_call: &MethodCallExpr,
	line: usize,
) {
	let literal = method_call
		.arg_list()
		.and_then(|args| args.args().next())
		.and_then(|arg| Literal::cast(arg.syntax().clone()))
		.and_then(|lit| match lit.kind() {
			LiteralKind::String(value) => Some(value),
			_ => None,
		});
	let message = match literal.as_ref().and_then(|literal| literal.value().ok()) {
		Some(value) if !value.trim().is_empty() => return,
		Some(_) => "expect() message must not be empty.",
		None => "expect() must use a nonempty string literal message.",
	};

	shared::push_violation(violations, ctx, line, "RUST-STYLE-RUNTIME-002", message, false);
}

fn format_has_placeholder(text: &str) -> bool {
	let mut chars = text.chars();

	while let Some(ch) = chars.next() {
		if ch == '{' && chars.next() != Some('{') {
			return true;
		}
	}

	false
}

fn is_test_function(function: &Fn) -> bool {
	function.attrs().any(|attr| {
		attr.path()
			.and_then(|path| path.segment()?.name_ref())
			.is_some_and(|name| name.text() == "test")
	})
}

fn macro_path_text(macro_call: &MacroCall) -> Option<String> {
	macro_call.path().map(|path| path.syntax().text().to_string())
}

fn is_test_file(path: &Path) -> bool {
	let text = path.to_string_lossy().replace('\\', "/");

	text.split('/').any(|part| part == "tests")
		|| text.ends_with("_test.rs")
		|| text.ends_with("_tests.rs")
		|| text.rsplit('/').next() == Some("tests.rs")
}

fn method_call_in_test_context(call: &MethodCallExpr) -> bool {
	for node in call.syntax().ancestors() {
		if let Some(module) = Module::cast(node.clone())
			&& syntax::is_test_only(module.attrs())
		{
			return true;
		}
		if let Some(function) = Fn::cast(node)
			&& (syntax::is_test_only(function.attrs()) || is_test_function(&function))
		{
			return true;
		}
	}

	false
}

fn numeric_suffix_start(literal: &str) -> Option<usize> {
	for suffix in NUMERIC_SUFFIXES {
		if literal.ends_with(suffix) {
			return Some(literal.len().saturating_sub(suffix.len()));
		}
	}

	None
}

fn is_decimal_body(body: &str) -> bool {
	if body.is_empty() || body.starts_with('.') || body.ends_with('.') || body.contains("..") {
		return false;
	}

	let dot_count = body.bytes().filter(|byte| *byte == b'.').count();

	if dot_count > 1 {
		return false;
	}

	body.bytes().all(|byte| byte.is_ascii_digit() || byte == b'_' || byte == b'.')
}
