use ra_ap_syntax::{
	AstNode, SyntaxKind,
	ast::{
		self, Fn, GenericArg, GenericArgList, GenericParam, GenericParamList, HasAttrs,
		HasGenericArgs, HasGenericParams, HasName, HasTypeBounds, LetStmt, PathSegment, TypeAnchor,
		TypeParam,
	},
};

use crate::style::{
	shared::{self, Edit, FileContext, Violation},
	syntax,
};

const RULE_ID_UNNECESSARY_TURBOFISH: &str = "RUST-STYLE-GENERICS-002";
const RULE_ID_TURBOFISH_CANONICAL: &str = "RUST-STYLE-GENERICS-003";
const MESSAGE: &str = "Remove unnecessary turbofish; type is already explicit in the let binding.";
const CANONICAL_MESSAGE: &str = "Canonicalize turbofish path to `Type::<Args>::Assoc` form.";

#[derive(Debug)]
struct ExplicitTypeInfo {
	name: String,
	generics: Vec<String>,
}

pub(crate) fn check_inline_trait_bounds(
	ctx: &FileContext,
	violations: &mut Vec<Violation>,
	edits: &mut Vec<Edit>,
	emit_edits: bool,
) {
	for list in ctx.source_file.syntax().descendants().filter_map(GenericParamList::cast) {
		let params: Vec<_> = list
			.generic_params()
			.filter_map(|param| match param {
				GenericParam::TypeParam(param) if param.type_bound_list().is_some() => Some(param),
				_ => None,
			})
			.collect();

		if params.is_empty() {
			continue;
		}

		let edit = function_bounds_edit(ctx, &list, &params);

		for param in params {
			let line = shared::line_from_offset(
				&ctx.line_starts,
				usize::from(param.syntax().text_range().start()),
			);

			shared::push_violation(
				violations,
				ctx,
				line,
				"RUST-STYLE-GENERICS-001",
				"Move inline type parameter bounds to the where clause.",
				edit.is_some(),
			);
		}

		if emit_edits && let Some(edit) = edit {
			edits.push(edit);
		}
	}
}

pub(crate) fn check_unnecessary_turbofish(
	ctx: &FileContext,
	violations: &mut Vec<Violation>,
	edits: &mut Vec<Edit>,
	emit_edits: bool,
) {
	for let_stmt in ctx.source_file.syntax().descendants().filter_map(LetStmt::cast) {
		let Some(let_type) = let_stmt.ty() else {
			continue;
		};
		let Some(initializer) = let_stmt.initializer() else {
			continue;
		};
		let explicit_type_text = strip_whitespace(&let_type.syntax().text().to_string());
		let let_line = shared::line_from_offset(
			&ctx.line_starts,
			usize::from(let_type.syntax().text_range().start()),
		);
		let normalized_initializer = unwrap_turbofish_wrappers(initializer);

		match normalized_initializer {
			ast::Expr::MethodCallExpr(method_call) => {
				if let Some(range) = method_call_turbofish_range(&method_call, &explicit_type_text)
				{
					push_unnecessary_turbofish_violation(
						ctx, violations, edits, emit_edits, range, let_line,
					);
				}
			},
			ast::Expr::CallExpr(call_expr) => {
				let Some(path_expr) = call_expr.expr() else {
					continue;
				};
				let ast::Expr::PathExpr(path_expr) = path_expr else {
					continue;
				};
				let Some(type_info) = explicit_type_segment_info(&let_type) else {
					continue;
				};

				if let Some(range) = associated_turbofish_range(&path_expr, &type_info) {
					push_unnecessary_turbofish_violation(
						ctx, violations, edits, emit_edits, range, let_line,
					);
				}
			},
			_ => {},
		}
	}
}

pub(crate) fn check_turbofish_canonicalization(
	ctx: &FileContext,
	violations: &mut Vec<Violation>,
	edits: &mut Vec<Edit>,
	emit_edits: bool,
) {
	for path_expr in
		ctx.source_file.syntax().descendants().filter_map(ra_ap_syntax::ast::PathExpr::cast)
	{
		let Some(path) = path_expr.path() else {
			continue;
		};

		for segment in path.syntax().descendants().filter_map(PathSegment::cast) {
			let Some(type_anchor) = segment.type_anchor() else {
				continue;
			};

			if type_anchor.as_token().is_some() {
				continue;
			}

			let Some(canonical_type) = canonicalize_type_anchor(&type_anchor) else {
				continue;
			};
			let Some(l_angle_token) = type_anchor.l_angle_token() else {
				continue;
			};
			let Some(r_angle_token) = type_anchor.r_angle_token() else {
				continue;
			};
			let start = usize::from(l_angle_token.text_range().start());
			let end_offset = usize::from(r_angle_token.text_range().end());
			let suffix = ctx.text.get(end_offset..).unwrap_or("");

			if !suffix.starts_with("::") {
				continue;
			}

			let end = end_offset.saturating_add(2);
			let line = shared::line_from_offset(&ctx.line_starts, start);

			shared::push_violation(
				violations,
				ctx,
				line,
				RULE_ID_TURBOFISH_CANONICAL,
				CANONICAL_MESSAGE,
				true,
			);

			if !emit_edits {
				continue;
			}
			if end > start {
				edits.push(Edit {
					start,
					end,
					replacement: format!("{canonical_type}::"),
					rule: RULE_ID_TURBOFISH_CANONICAL,
				});
			}
		}
	}
}

fn function_bounds_edit(
	ctx: &FileContext,
	list: &GenericParamList,
	params: &[TypeParam],
) -> Option<Edit> {
	let function = Fn::cast(list.syntax().parent()?)?;
	let clause = function.where_clause();
	let end = if let Some(clause) = &clause {
		clause.where_token()?.text_range().end()
	} else if let Some(body) = function.body() {
		body.syntax().text_range().start()
	} else {
		function.semicolon_token()?.text_range().start()
	};
	let start = usize::from(list.syntax().text_range().start());
	let end = usize::from(end);
	let mut header = ctx.text.get(start..end)?.to_owned();
	let mut bounds = Vec::new();

	for param in params.iter().rev() {
		if param.attrs().next().is_some()
			|| param
				.syntax()
				.descendants_with_tokens()
				.any(|part| part.kind() == SyntaxKind::COMMENT)
		{
			return None;
		}

		let name = param.name()?;
		let list = param.type_bound_list()?;
		let first = usize::from(name.syntax().text_range().end());
		let last = usize::from(list.syntax().text_range().end());

		header.replace_range((first - start)..(last - start), "");
		bounds.push(format!("{}: {}", name.text(), list.syntax().text()));
	}

	bounds.reverse();

	if clause.is_some() {
		header.push(' ');
		header.push_str(&bounds.join(", "));
		header.push(',');
	} else {
		if !header.ends_with(char::is_whitespace) {
			header.push(' ');
		}

		header.push_str("where ");
		header.push_str(&bounds.join(", "));
		header.push(' ');
	}

	Some(Edit { start, end, replacement: header, rule: "RUST-STYLE-GENERICS-001" })
}

fn push_unnecessary_turbofish_violation(
	ctx: &FileContext,
	violations: &mut Vec<Violation>,
	edits: &mut Vec<Edit>,
	emit_edits: bool,
	range: (usize, usize),
	line: usize,
) {
	shared::push_violation(violations, ctx, line, RULE_ID_UNNECESSARY_TURBOFISH, MESSAGE, true);

	if !emit_edits {
		return;
	}

	let (start, end) = range;

	if end > start {
		edits.push(Edit {
			start,
			end,
			replacement: String::new(),
			rule: RULE_ID_UNNECESSARY_TURBOFISH,
		});
	}
}

fn method_call_turbofish_range(
	method_call: &ra_ap_syntax::ast::MethodCallExpr,
	explicit_type_text: &str,
) -> Option<(usize, usize)> {
	let generic_arg_list = method_call.generic_arg_list()?;
	let args = generic_arg_list.generic_args().collect::<Vec<_>>();

	if args.len() != 1 {
		return None;
	}

	let GenericArg::TypeArg(type_arg) = &args[0] else {
		return None;
	};
	let type_arg_type = type_arg.ty()?;
	let method_type = strip_whitespace(&type_arg_type.syntax().text().to_string());

	if method_type != explicit_type_text || method_type.is_empty() {
		return None;
	}

	let range = generic_arg_list.syntax().text_range();

	Some((usize::from(range.start()), usize::from(range.end())))
}

fn associated_turbofish_range(
	path_expr: &ra_ap_syntax::ast::PathExpr,
	type_info: &ExplicitTypeInfo,
) -> Option<(usize, usize)> {
	let path = path_expr.path()?;
	let mut segments = Vec::<PathSegment>::new();

	if !syntax::collect_simple_path_segments(&path, &mut segments) {
		return None;
	}

	let mut matching: Option<PathSegment> = None;

	for segment in segments {
		if segment.generic_arg_list().is_none() {
			continue;
		}
		if matching.is_some() {
			return None;
		}

		matching = Some(segment);
	}

	let segment = matching?;
	let generic_arg_list = segment.generic_arg_list()?;
	let name = segment.name_ref().map(|name| name.text().to_string())?;

	if name != type_info.name {
		return None;
	}
	if generic_args_as_text(&generic_arg_list) != type_info.generics {
		return None;
	}

	let range = generic_arg_list.syntax().text_range();

	Some((usize::from(range.start()), usize::from(range.end())))
}

fn explicit_type_segment_info(let_type: &ra_ap_syntax::ast::Type) -> Option<ExplicitTypeInfo> {
	let ra_ap_syntax::ast::Type::PathType(path_type) = let_type else {
		return None;
	};
	let path = path_type.path()?;
	let mut segments = Vec::<PathSegment>::new();

	if !syntax::collect_simple_path_segments(&path, &mut segments) {
		return None;
	}

	let last_segment = segments.last()?;
	let name = last_segment.name_ref().map(|name| name.text().to_string())?;
	let generics =
		last_segment.generic_arg_list().map_or_else(Vec::new, |list| generic_args_as_text(&list));

	Some(ExplicitTypeInfo { name, generics })
}

fn generic_args_as_text(generic_arg_list: &GenericArgList) -> Vec<String> {
	generic_arg_list
		.generic_args()
		.map(|arg| strip_whitespace(&arg.syntax().text().to_string()))
		.collect::<Vec<_>>()
}

fn unwrap_turbofish_wrappers(mut expr: ra_ap_syntax::ast::Expr) -> ra_ap_syntax::ast::Expr {
	loop {
		let next = match &expr {
			ast::Expr::ParenExpr(paren_expr) => paren_expr.expr(),
			ast::Expr::TryExpr(try_expr) => try_expr.expr(),
			ast::Expr::AwaitExpr(await_expr) => await_expr.expr(),
			ast::Expr::RefExpr(ref_expr) => ref_expr.expr(),
			_ => None,
		};

		match next {
			Some(next_expr) => expr = next_expr,
			None => return expr,
		}
	}
}

fn canonicalize_type_anchor(type_anchor: &TypeAnchor) -> Option<String> {
	let anchor_type = type_anchor.self_ty()?;
	let ast::Type::PathType(path_type) = anchor_type else {
		return None;
	};
	let path = path_type.path()?;
	let mut segments = Vec::<PathSegment>::new();

	if !syntax::collect_simple_path_segments(&path, &mut segments) {
		return None;
	}

	let mut generic_segments = Vec::<usize>::new();

	for (idx, segment) in segments.iter().enumerate() {
		if segment.generic_arg_list().is_some() {
			generic_segments.push(idx);
		}
	}

	if generic_segments.len() != 1 {
		return None;
	}

	let owner_idx = generic_segments[0];
	let mut rebuilt = String::new();

	for (idx, segment) in segments.iter().enumerate() {
		if idx > 0 {
			rebuilt.push_str("::");
		}
		if idx == owner_idx {
			let name = segment.name_ref()?;
			let generic_args = segment.generic_arg_list()?;

			rebuilt.push_str(name.text().as_ref());
			rebuilt.push_str("::");
			rebuilt.push_str(&generic_args.syntax().text().to_string());
		} else {
			rebuilt.push_str(&segment.syntax().text().to_string());
		}
	}

	Some(rebuilt)
}

fn strip_whitespace(value: &str) -> String {
	value.chars().filter(|ch| !ch.is_whitespace()).collect::<String>()
}
