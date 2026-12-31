use std::{cmp::Reverse, collections::HashSet};

use ra_ap_syntax::{
	AstNode, SyntaxKind,
	ast::{
		self, AssocItemList, BlockExpr, ElseBranch, Expr, Fn, HasAttrs, HasGenericParams, HasName,
		IdentPat, Impl, ImplTraitType, LiteralKind, MacroCall, RefType,
	},
};

use crate::style::{
	quality,
	shared::{Edit, FUNCTION_LINE_LIMIT, FileContext},
	syntax,
};

enum CallSite {
	Arm { comma: bool },
	Condition,
}

// A branch in tail position has the same return and ? target as the function.
pub(crate) fn terminal_branch(ctx: &FileContext, function: &Fn, body_lines: usize) -> Option<Edit> {
	if function.attrs().next().is_some()
		|| function.generic_param_list().is_some()
		|| function.where_clause().is_some()
		|| function.const_token().is_some()
		|| function.unsafe_token().is_some()
		|| function.async_token().is_some()
		|| function.abi().is_some()
		|| function.gen_token().is_some()
	{
		return None;
	}

	let parent = function.syntax().parent()?;
	let method = if AssocItemList::can_cast(parent.kind()) {
		let owner = parent.parent().and_then(Impl::cast)?;

		if owner.trait_().is_some() {
			return None;
		}

		true
	} else if matches!(parent.kind(), SyntaxKind::SOURCE_FILE | SyntaxKind::ITEM_LIST) {
		false
	} else {
		return None;
	};
	let params = function.param_list()?;
	let receiver = params.self_param();

	if receiver.as_ref().is_some_and(|param| param.amp_token().is_none() || param.ty().is_some()) {
		return None;
	}

	let return_type = function.ret_type();

	if return_type.as_ref().is_some_and(|ret| {
		ret.syntax().descendants().any(|node| {
			ImplTraitType::can_cast(node.kind())
				|| (receiver.is_none()
					&& RefType::cast(node).is_some_and(|ty| ty.lifetime().is_none()))
		})
	}) {
		return None;
	}

	let ret = return_type.map(|ret| ret.syntax().text().to_string()).unwrap_or_default();
	let list = function.body()?.stmt_list()?;
	let tail = list.tail_expr()?;

	// A locally declared type, use or macro can change name resolution when moved.
	if list.statements().any(|stmt| {
		matches!(stmt, ast::Stmt::Item(_))
			|| stmt.syntax().descendants().any(|n| MacroCall::can_cast(n.kind()))
	}) {
		return None;
	}

	let locals: HashSet<_> = function
		.syntax()
		.descendants()
		.filter(|node| node.text_range().end() <= tail.syntax().text_range().start())
		.filter_map(IdentPat::cast)
		.filter_map(|pat| pat.name())
		.map(|name| syntax::normalize_ident(name.text()).to_owned())
		.collect();
	let name = function.name()?;
	let selected = select_branches(
		ctx,
		&tail,
		syntax::normalize_ident(name.text()),
		&locals,
		body_lines - FUNCTION_LINE_LIMIT,
	)?;
	let range = function.syntax().text_range();
	let (start, end) = (usize::from(range.start()), usize::from(range.end()));
	let indent = ctx.text[..start].rsplit('\n').next()?;

	if !indent.trim().is_empty() {
		return None;
	}

	let params = receiver.as_ref().map(|p| p.syntax().text().to_string()).unwrap_or_default();
	let ret = if ret.is_empty() { ret } else { format!("{ret} ") };
	let mut replacement = String::new();
	let mut helpers = String::new();
	let mut cursor = start;

	for (block, helper, site) in selected {
		let range = block.syntax().text_range();

		replacement.push_str(&ctx.text[cursor..usize::from(range.start())]);

		let call = if method {
			format!("Self::{helper}({})", if receiver.is_some() { "self" } else { "" })
		} else {
			format!("{helper}()")
		};

		replacement.push_str(&match site {
			CallSite::Condition => format!("{{ {call} }}"),
			CallSite::Arm { comma: false } => format!("{call},"),
			CallSite::Arm { comma: true } => call,
		});

		cursor = usize::from(range.end());

		helpers.push_str(&format!(
			"\n\n{indent}fn {helper}({params}) {ret}{}",
			moved_block(&block, indent)
		));
	}

	replacement.push_str(&ctx.text[cursor..end]);
	replacement.push_str(&helpers);

	Some(Edit { start, end, replacement, rule: "RUST-STYLE-READ-002" })
}

fn select_branches(
	ctx: &FileContext,
	tail: &Expr,
	name: &str,
	locals: &HashSet<String>,
	mut needed: usize,
) -> Option<Vec<(BlockExpr, String, CallSite)>> {
	let mut candidates = Vec::new();

	for (block, label, site) in branches(tail) {
		if block.syntax().first_token()?.text() != "{" || block.attrs().next().is_some() {
			continue;
		}

		let lines = quality::body_code_lines(ctx, &block.stmt_list()?);

		if !(2..=FUNCTION_LINE_LIMIT).contains(&lines) {
			continue;
		}

		let helper = format!("{}_{label}", name);

		if ctx.text.contains(&helper)
			|| refers_to_locals(&block, locals)
			|| !ctx.modules.helper_name_available(&ctx.path, &helper)
		{
			continue;
		}

		candidates.push((lines, block, helper, site));
	}

	candidates.sort_by_key(|(lines, ..)| Reverse(*lines));

	let mut names = HashSet::new();
	let mut selected = Vec::new();

	for (lines, block, helper, site) in candidates {
		if names.insert(helper.clone()) {
			selected.push((block, helper, site));

			needed = needed.saturating_sub(lines - 1);

			if needed == 0 {
				break;
			}
		}
	}

	if needed != 0 {
		return None;
	}

	selected.sort_by_key(|(block, ..)| block.syntax().text_range().start());

	Some(selected)
}

fn branches(tail: &Expr) -> Vec<(BlockExpr, String, CallSite)> {
	match tail {
		Expr::MatchExpr(dispatch) => dispatch
			.match_arm_list()
			.into_iter()
			.flat_map(|list| list.arms())
			.filter_map(|arm| {
				if arm.guard().is_some() || arm.attrs().next().is_some() {
					return None;
				}

				let Expr::BlockExpr(block) = arm.expr()? else { return None };

				Some((
					block,
					pattern_label(arm.pat()?)?,
					CallSite::Arm { comma: arm.comma_token().is_some() },
				))
			})
			.collect(),
		Expr::IfExpr(branch) => {
			let name = match branch.condition() {
				Some(Expr::PathExpr(path)) =>
					path.path().and_then(|p| p.segment()).and_then(|s| s.name_ref()),
				Some(Expr::MethodCallExpr(call)) => call.name_ref(),
				_ => None,
			};
			let Some(name) = name else { return Vec::new() };
			let label = syntax::normalize_ident(name.text());
			let mut branches = Vec::new();

			if let Some(block) = branch.then_branch() {
				branches.push((block, label.to_ascii_lowercase(), CallSite::Condition));
			}
			if let Some(ElseBranch::Block(block)) = branch.else_branch() {
				branches.push((
					block,
					format!("not_{}", label.to_ascii_lowercase()),
					CallSite::Condition,
				));
			}

			branches
		},
		_ => Vec::new(),
	}
}

fn pattern_label(pat: ast::Pat) -> Option<String> {
	let label = match pat {
		ast::Pat::PathPat(pat) => {
			let path = pat.path()?;

			path.qualifier()?;

			syntax::normalize_ident(path.segment()?.name_ref()?.text()).to_owned()
		},
		ast::Pat::LiteralPat(pat) => {
			let LiteralKind::String(lit) = pat.literal()?.kind() else { return None };

			lit.value().ok()?.into_owned()
		},
		ast::Pat::OrPat(or) => {
			let mut labels = or.pats().map(pattern_label);
			let first = labels.next()??;

			return labels.all(|label| label.is_some()).then_some(first);
		},
		_ => return None,
	};

	(!label.is_empty() && label.bytes().all(|ch| ch.is_ascii_alphanumeric() || ch == b'_'))
		.then(|| label.to_ascii_lowercase())
}

fn refers_to_locals(block: &BlockExpr, locals: &HashSet<String>) -> bool {
	block.syntax().descendants_with_tokens().filter_map(|part| part.into_token()).any(|token| {
		!token.kind().is_trivia()
			&& token
				.text()
				.split(|c: char| !(c.is_alphanumeric() || c == '_'))
				.any(|word| locals.contains(word))
	}) || block.syntax().descendants().any(|node| MacroCall::can_cast(node.kind()))
}

fn moved_block(block: &BlockExpr, indent: &str) -> String {
	let text = block.syntax().text().to_string();
	let original = text.lines().last().unwrap_or_default().trim_end_matches('}');
	let prefix = format!("\n{original}");
	let replacement = format!("\n{indent}");

	block
		.syntax()
		.descendants_with_tokens()
		.filter_map(|part| part.into_token())
		.map(|token| {
			if token.kind() == SyntaxKind::WHITESPACE {
				token.text().replace(&prefix, &replacement)
			} else {
				token.text().to_owned()
			}
		})
		.collect()
}
