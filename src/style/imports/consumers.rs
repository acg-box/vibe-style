use ra_ap_syntax::{
	AstNode, SyntaxKind,
	ast::{HasVisibility, Path, Use, UseTree},
};

use crate::style::{
	imports::scopes,
	shared::{self, Edit, FileContext, Violation},
	syntax,
};

// Rewrite only the qualified prefix. Type arguments, grouped imports, and
// expressions after that prefix keep their original tokens and bindings.
pub(super) fn check_ancestor_aliases(
	ctx: &FileContext,
	violations: &mut Vec<Violation>,
	edits: &mut Vec<Edit>,
	emit_edits: bool,
) {
	if !ctx.text.contains("::") {
		return;
	}

	let Some(aliases) = ctx.modules.ancestor_aliases(&ctx.path, &ctx.text) else { return };

	for path in ctx.source_file.syntax().descendants().filter_map(Path::cast) {
		let Some(name) = path.segment().and_then(|seg| seg.name_ref()) else { continue };

		if !aliases.paths.keys().any(|alias| alias.rsplit("::").next() == Some(name.text())) {
			continue;
		}

		let Some(segments) = syntax::path_segments(&path) else { continue };
		let Some(absolute) =
			scopes::rooted_module_reference(path.syntax(), &aliases.owner, &segments.join("::"))
		else {
			continue;
		};
		let Some(target) = aliases.paths.get(&absolute) else { continue };

		if path
			.syntax()
			.descendants_with_tokens()
			.any(|part| matches!(part.kind(), SyntaxKind::COMMENT | SyntaxKind::GENERIC_ARG_LIST))
		{
			continue;
		}
		if path
			.syntax()
			.ancestors()
			.find_map(Use::cast)
			.is_some_and(|item| item.visibility().is_some())
		{
			continue;
		}

		let range = path.syntax().text_range();
		let start = usize::from(range.start());
		let mut end = usize::from(range.end());
		let mut replacement = target.clone();

		if let Some(tree) = path.syntax().parent().and_then(UseTree::cast) {
			if let Some(children) = tree.use_tree_list() {
				// An unrenamed self import must keep the original binding.
				if let Some(binding) = children.use_trees().find(|child| {
					child.rename().is_none()
						&& child.path().is_some_and(|p| p.syntax().text() == "self")
				}) {
					let bind_end = usize::from(binding.syntax().text_range().end());

					replacement.push_str(&ctx.text[end..bind_end]);
					replacement.push_str(&format!(" as {}", name.text()));

					end = bind_end;
				}
			} else if tree.star_token().is_none() && tree.rename().is_none() {
				replacement.push_str(&format!(" as {}", name.text()));
			}
		}

		let line = shared::line_from_offset(&ctx.line_starts, start);

		shared::push_violation(
			violations,
			ctx,
			line,
			"RUST-STYLE-IMPORT-014",
			"Use the original module path for this private import alias.",
			true,
		);

		if emit_edits {
			edits.push(Edit { start, end, replacement, rule: "RUST-STYLE-IMPORT-014" });
		}
	}
}
