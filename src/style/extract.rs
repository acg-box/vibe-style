use std::collections::HashSet;

use ra_ap_syntax::{
	AstNode, SyntaxKind,
	ast::{
		self, AssocItemList, BlockExpr, Expr, Fn, HasAttrs, HasGenericParams, HasName, IdentPat,
		Impl, ImplTraitType, LiteralKind, MacroCall, RefType,
	},
};

use crate::style::{
	quality,
	shared::{Edit, FUNCTION_LINE_LIMIT, FileContext},
	syntax,
};

// A terminal match arm has the same return and ? target as the function.
// A literal pattern introduces no bindings to pass to its helper.
pub(crate) fn terminal_arm(ctx: &FileContext, function: &Fn, body_lines: usize) -> Option<Edit> {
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
	let Expr::MatchExpr(dispatch) = list.tail_expr()? else { return None };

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
		.filter(|node| node.text_range().end() <= dispatch.syntax().text_range().start())
		.filter_map(IdentPat::cast)
		.filter_map(|pat| pat.name())
		.map(|name| syntax::normalize_ident(name.text()).to_owned())
		.collect();
	let name = function.name()?;

	for arm in dispatch.match_arm_list()?.arms() {
		let Some(Expr::BlockExpr(block)) = arm.expr() else { continue };
		let Some(label) = arm.pat().and_then(literal_label) else { continue };

		if block.syntax().first_token()?.text() != "{"
			|| arm.guard().is_some()
			|| arm.attrs().next().is_some()
			|| block.attrs().next().is_some()
		{
			continue;
		}

		let lines = quality::body_code_lines(ctx, &block.stmt_list()?);

		if !(2..=FUNCTION_LINE_LIMIT).contains(&lines)
			|| lines.saturating_sub(1) < body_lines.saturating_sub(FUNCTION_LINE_LIMIT)
		{
			continue;
		}

		let helper = format!("{}_{label}", syntax::normalize_ident(name.text()));

		if ctx.text.contains(&helper) || refers_to_locals(&block, &locals) {
			continue;
		}

		let fn_range = function.syntax().text_range();
		let arm_range = block.syntax().text_range();
		let (start, end) = (usize::from(fn_range.start()), usize::from(fn_range.end()));
		let (a, b) = (usize::from(arm_range.start()), usize::from(arm_range.end()));
		let indent = ctx.text[..start].rsplit('\n').next()?;

		if !indent.trim().is_empty() {
			continue;
		}

		let params = receiver.as_ref().map(|p| p.syntax().text().to_string()).unwrap_or_default();
		let call = if method {
			format!("Self::{helper}({})", if receiver.is_some() { "self" } else { "" })
		} else {
			format!("{helper}()")
		};
		let comma = if arm.comma_token().is_none() { "," } else { "" };
		let block_text = moved_block(&block, indent);
		let replacement = format!(
			"{}{call}{comma}{}\n\n{indent}fn {helper}({params}) {}{block_text}",
			&ctx.text[start..a],
			&ctx.text[b..end],
			if ret.is_empty() { String::new() } else { format!("{ret} ") }
		);

		return Some(Edit { start, end, replacement, rule: "RUST-STYLE-READ-002" });
	}

	None
}

fn literal_label(pat: ast::Pat) -> Option<String> {
	let lit = match pat {
		ast::Pat::LiteralPat(lit) => lit,
		ast::Pat::OrPat(or) => {
			if !or.pats().all(|pat| matches!(pat, ast::Pat::LiteralPat(_))) {
				return None;
			}

			let ast::Pat::LiteralPat(lit) = or.pats().next()? else { return None };

			lit
		},
		_ => return None,
	};
	let LiteralKind::String(lit) = lit.literal()?.kind() else { return None };
	let value = lit.value().ok()?;

	(!value.is_empty() && value.bytes().all(|ch| ch.is_ascii_alphanumeric() || ch == b'_'))
		.then(|| value.to_ascii_lowercase())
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
