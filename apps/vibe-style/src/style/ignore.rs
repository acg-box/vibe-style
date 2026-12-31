use std::collections::{HashMap, HashSet};

use ra_ap_syntax::{AstNode, SourceFile, SyntaxKind};

use crate::style::shared::{self, Edit, STYLE_RULE_IDS, Violation};

// Historical selectors remain valid in source comments. Coverage lists active IDs only.
const RULE_SUCCESSORS: &[(&str, &[&str])] = &[
	("RUST-STYLE-MOD-002", &["RUST-STYLE-MOD-008", "RUST-STYLE-SPACE-005"]),
	("RUST-STYLE-MOD-007", &["RUST-STYLE-IMPORT-007"]),
	("RUST-STYLE-IMPORT-002", &["RUST-STYLE-IMPORT-013"]),
	("RUST-STYLE-IMPORT-003", &["RUST-STYLE-IMPORT-014", "RUST-STYLE-IMPORT-015"]),
	("RUST-STYLE-IMPL-003", &["RUST-STYLE-IMPL-004", "RUST-STYLE-IMPL-005"]),
	(
		"SWIFT-STYLE-RUNTIME-001",
		&["SWIFT-STYLE-RUNTIME-002", "SWIFT-STYLE-RUNTIME-003", "SWIFT-STYLE-RUNTIME-004"],
	),
];

#[derive(Debug, Default)]
pub(crate) struct IgnoreScopes {
	ranges: Vec<(&'static str, usize, usize)>,
	markers: Vec<usize>,
}
impl IgnoreScopes {
	pub(crate) fn rust(source: &SourceFile, text: &str, lines: &[usize]) -> Self {
		if !text.contains("// vstyle:") {
			return Self::default();
		}

		let comments = source.syntax().descendants_with_tokens().filter_map(|element| {
			let token = element.into_token()?;

			if token.kind() != SyntaxKind::COMMENT {
				return None;
			}

			let start = usize::from(token.text_range().start());
			let line = shared::line_from_offset(lines, start);

			text[lines[line - 1]..start].trim().is_empty().then(|| (line, token.text().to_owned()))
		});

		Self::from_comments(comments)
	}

	pub(crate) fn from_comments(comments: impl Iterator<Item = (usize, String)>) -> Self {
		let mut open = HashMap::new();
		let mut scopes = Self::default();

		for (line, comment) in comments {
			let Some(directive) = comment.trim().strip_prefix("// vstyle:") else { continue };
			let Some((action, rule)) = directive.split_once(char::is_whitespace) else { continue };
			let Some(rule) = STYLE_RULE_IDS
				.iter()
				.copied()
				.chain(RULE_SUCCESSORS.iter().map(|(old, _)| *old))
				.find(|id| *id == rule.trim())
			else {
				continue;
			};

			match action {
				"off" => {
					open.entry(rule).or_insert(line);
				},
				"on" =>
					if let Some(start) = open.remove(rule) {
						scopes.ranges.push((rule, start, line));
					},
				_ => continue,
			}

			scopes.markers.push(line);
		}

		scopes.ranges.extend(open.into_iter().map(|(rule, start)| (rule, start, usize::MAX)));

		scopes
	}

	pub(crate) fn is_empty(&self) -> bool {
		self.markers.is_empty()
	}

	pub(crate) fn blocks_import_suggestion(&self, line: usize) -> bool {
		self.ranges.iter().any(|&(id, first, last)| {
			(id.starts_with("RUST-STYLE-IMPORT-") || id == "RUST-STYLE-MOD-007")
				&& (first..=last).contains(&line)
		})
	}

	pub(crate) fn filter_violations(&self, violations: &mut Vec<Violation>) {
		if !self.ranges.is_empty() {
			violations.retain(|v| !self.intersects(v.rule, v.line, v.line));
		}
	}

	pub(crate) fn intersects(&self, rule: &str, first: usize, last: usize) -> bool {
		self.ranges.iter().any(|&(id, start, end)| {
			(id == rule
				|| RULE_SUCCESSORS.iter().any(|(old, next)| *old == id && next.contains(&rule)))
				&& first <= end
				&& start <= last
		})
	}

	pub(crate) fn blocks_edit(&self, edit: &Edit, lines: &[usize]) -> bool {
		if self.markers.is_empty() {
			return false;
		}

		let first = shared::line_from_offset(lines, edit.start);
		let last = shared::line_from_offset(lines, edit.end.saturating_sub(1).max(edit.start));

		self.markers.iter().any(|line| (first..=last).contains(line))
			|| self.intersects(edit.rule, first, last)
			|| (matches!(
				edit.rule,
				"RUST-STYLE-MOD-001" | "RUST-STYLE-MOD-008" | "RUST-STYLE-MOD-003"
			) && [
				"RUST-STYLE-MOD-001",
				"RUST-STYLE-MOD-008",
				"RUST-STYLE-MOD-003",
				"RUST-STYLE-SPACE-003",
				"RUST-STYLE-SPACE-005",
			]
			.into_iter()
			.any(|rule| self.intersects(rule, first, last)))
			|| (edit.rule == "RUST-STYLE-IMPORT-002"
				&& self.intersects("RUST-STYLE-IMPORT-001", first, last))
	}

	pub(crate) fn filter_edits(
		&self,
		edits: &mut Vec<Edit>,
		violations: &mut [Violation],
		lines: &[usize],
	) {
		if self.markers.is_empty() {
			return;
		}

		// These rules can change a binding in one place and its uses elsewhere.
		let blocked_imports: HashSet<_> = edits
			.iter()
			.filter(|edit| {
				matches!(
					edit.rule,
					"RUST-STYLE-IMPORT-002"
						| "RUST-STYLE-IMPORT-014"
						| "RUST-STYLE-IMPORT-004"
						| "RUST-STYLE-IMPORT-005"
						| "RUST-STYLE-IMPORT-006"
						| "RUST-STYLE-IMPORT-008"
						| "RUST-STYLE-IMPORT-009"
				) && self.blocks_edit(edit, lines)
			})
			.map(|edit| edit.rule)
			.collect();

		edits.retain(|edit| !blocked_imports.contains(edit.rule) && !self.blocks_edit(edit, lines));

		for violation in violations.iter_mut().filter(|v| v.fixable) {
			if blocked_imports.contains(violation.rule)
				|| (violation.rule == "RUST-STYLE-IMPORT-001"
					&& blocked_imports.contains("RUST-STYLE-IMPORT-002"))
			{
				violation.fixable = false;

				violation
					.message
					.push_str(" A scoped exception prevents the complete import rewrite.");
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use std::collections::BTreeSet;

	use crate::style::{ignore::RULE_SUCCESSORS, shared::STYLE_RULE_IDS};

	#[test]
	fn catalog_and_scoped_selectors_match_active_rules() {
		let active: BTreeSet<_> = STYLE_RULE_IDS.iter().copied().collect();
		let catalog =
			include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/", env!("CARGO_PKG_README")))
				.split("<summary>Rule catalog</summary>")
				.nth(1)
				.expect("Find rule catalog.")
				.split("</details>")
				.next()
				.expect("Read catalog.");
		let documented: Vec<_> = catalog
			.lines()
			.filter_map(|line| line.strip_prefix("- `")?.split_once('`').map(|(id, _)| id))
			.collect();

		assert_eq!(documented.len(), active.len());
		assert_eq!(STYLE_RULE_IDS.len(), active.len());
		assert_eq!(documented.into_iter().collect::<BTreeSet<_>>(), active);

		for &(old, successors) in RULE_SUCCESSORS {
			let scopes = super::IgnoreScopes::from_comments(
				[(3, format!("// vstyle:off {old}")), (7, format!("// vstyle:on {old}"))]
					.into_iter(),
			);

			for rule in &active {
				assert_eq!(
					scopes.intersects(rule, 5, 5),
					old == *rule || successors.contains(rule)
				);
				assert!(!scopes.intersects(rule, 8, 8));
			}

			assert!(successors.iter().all(|rule| active.contains(rule)));
		}
	}
}
