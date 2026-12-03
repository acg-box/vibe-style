use std::{fs, iter, path::Path};

use color_eyre::{Result, eyre};
use tree_sitter::{Node, Parser};
use tree_sitter_swift::LANGUAGE;

use crate::style::{
	ignore::IgnoreScopes,
	shared::{self, Edit, FUNCTION_LINE_LIMIT, StyleLanguage, Violation},
};

pub(crate) fn collect_violations_from_file(path: &Path) -> Result<Vec<Violation>> {
	let text = fs::read_to_string(path)
		.map_err(|err| eyre::eyre!("Cannot read {}: {err}.", path.display()))?;

	collect_violations_from_text(path, &text)
}

pub(crate) fn group_numeric_literals(path: &Path, text: &str) -> Result<(String, usize)> {
	let (_, edits) = analyze_source(path, text)?;
	let count = edits.len();
	let mut rewritten = text.to_owned();

	// Numeric tokens appear in source order and their ranges are disjoint.
	for edit in edits.into_iter().rev() {
		rewritten.replace_range(edit.start..edit.end, &edit.replacement);
	}

	Ok((rewritten, count))
}

fn collect_violations_from_text(path: &Path, text: &str) -> Result<Vec<Violation>> {
	Ok(analyze_source(path, text)?.0)
}

fn analyze_source(path: &Path, text: &str) -> Result<(Vec<Violation>, Vec<Edit>)> {
	let mut edits = Vec::new();
	let mut parser = Parser::new();

	parser.set_language(&LANGUAGE.into())?;

	let tree =
		parser.parse(text, None).ok_or_else(|| eyre::eyre!("Cannot parse {}.", path.display()))?;
	let production = !is_swift_test_file(path);
	let mut violations = Vec::new();
	let mut comments = Vec::new();

	shared::check_flat_module_file(path, StyleLanguage::Swift, &mut violations);

	for node in nodes(tree.root_node()) {
		let line = node.start_position().row + 1;
		let source = &text[node.byte_range()];
		let (rule, message) = match node.kind() {
			"comment" if source.starts_with("// vstyle:") => {
				if text[..node.start_byte()]
					.rsplit('\n')
					.next()
					.is_some_and(|prefix| prefix.trim().is_empty())
				{
					comments.push((line, source.to_owned()));
				}

				continue;
			},
			"import_declaration"
				if node.children(&mut node.walk()).any(|part| {
					matches!(
						part.kind(),
						"class"
							| "struct"
							| "enum"
							| "protocol"
							| "func"
							| "var"
							| "let"
							| "typealias"
					)
				}) =>
				("SWIFT-STYLE-IMPORT-004", "Import Swift modules instead of individual symbols."),
			"typealias_declaration" if pure_typealias(node) => (
				"SWIFT-STYLE-TYPE-001",
				"Do not add typealias declarations that are only pure renames.",
			),
			"postfix_expression"
				if production
					&& node.child_by_field_name("operation").is_some_and(|op| {
						op.kind() == "bang"
							&& node
								.child_by_field_name("target")
								.is_some_and(|target| target.end_byte() == op.start_byte())
					}) =>
				("SWIFT-STYLE-RUNTIME-002", "Avoid force unwraps in non-test Swift code."),
			"as_operator" if production && source == "as!" =>
				("SWIFT-STYLE-RUNTIME-003", "Avoid forced casts in non-test Swift code."),
			"try_operator" if production && source == "try!" =>
				("SWIFT-STYLE-RUNTIME-004", "Avoid forced try in non-test Swift code."),
			"integer_literal" | "real_literal" => {
				let Some(digits) = shared::ungrouped_decimal_digits(source) else { continue };

				if is_version_component(node, text) {
					continue;
				}

				let rule = "SWIFT-STYLE-NUM-002";

				edits.push(Edit {
					start: node.start_byte(),
					end: node.start_byte() + digits.len(),
					replacement: shared::add_numeric_grouping(digits),
					rule,
				});

				(rule, "Group decimal integer parts longer than three digits with underscores.")
			},
			"function_declaration" => {
				if let Some(body) = node.child_by_field_name("body")
					&& body.end_position().row - body.start_position().row >= FUNCTION_LINE_LIMIT
				{
					shared::check_body_line_count(
						path,
						line,
						count_body_lines(body),
						StyleLanguage::Swift,
						false,
						&mut violations,
					);
				}

				continue;
			},
			_ => continue,
		};

		violations.push(Violation {
			file: path.to_owned(),
			line,
			rule,
			message: message.to_owned(),
			fixable: rule == "SWIFT-STYLE-NUM-002",
		});
	}

	let ignores = IgnoreScopes::from_comments(comments.into_iter());

	ignores.filter_violations(&mut violations);

	if !ignores.is_empty() {
		ignores.filter_edits(&mut edits, &mut violations, &shared::build_line_starts(text));
	}

	Ok((violations, edits))
}

fn is_version_component(node: Node<'_>, text: &str) -> bool {
	iter::successors(node.parent(), |part| part.parent()).any(|part| match part.kind() {
		"directive" | "availability_condition" => true,
		"attribute" => text[part.byte_range()].split_once('(').is_some_and(|(name, _)| {
			matches!(
				name.trim(),
				"@available" | "@backDeployed" | "@_backDeploy" | "@_originallyDefinedIn"
			)
		}),
		_ => false,
	})
}

fn pure_typealias(node: Node<'_>) -> bool {
	let mut children = node.named_children(&mut node.walk()).collect::<Vec<_>>();

	children.retain(|child| !child.is_extra());

	let Some(target) = children.last() else { return false };

	target.kind() == "user_type"
		&& !children.iter().any(|child| child.kind() == "type_parameters")
		&& target
			.named_children(&mut target.walk())
			.all(|child| child.is_extra() || child.kind() == "type_identifier")
}

fn count_body_lines(body: Node<'_>) -> usize {
	let mut count = 0;
	let mut next_row = body.start_position().row;

	for token in nodes(body) {
		if token.child_count() != 0
			|| token.is_extra()
			|| token.is_missing()
			|| token.parent() == Some(body) && matches!(token.kind(), "{" | "}")
		{
			continue;
		}

		let start = token.start_position().row.max(next_row);
		let end = token.end_position();
		let after = end.row + usize::from(end.column != 0);

		count += after.saturating_sub(start);
		next_row = after.max(next_row);
	}

	count
}

fn nodes(root: Node<'_>) -> impl Iterator<Item = Node<'_>> {
	let mut cursor = root.walk();
	let mut done = false;

	iter::from_fn(move || {
		if done {
			return None;
		}

		let current = cursor.node();

		if !cursor.goto_first_child() {
			while !cursor.goto_next_sibling() {
				if !cursor.goto_parent() {
					done = true;

					break;
				}
			}
		}

		Some(current)
	})
}

fn is_swift_test_file(path: &Path) -> bool {
	let text = path.to_string_lossy().replace('\\', "/");
	let file_name = path.file_name().and_then(|name| name.to_str()).unwrap_or_default();

	text.split('/').any(|part| matches!(part, "Tests" | "tests"))
		|| file_name.ends_with("Tests.swift")
		|| file_name.ends_with("Test.swift")
}

#[cfg(test)]
mod tests {
	use std::{collections::BTreeSet, path::Path};

	fn rules_for(path: &Path, text: &str) -> BTreeSet<&'static str> {
		super::collect_violations_from_text(path, text)
			.expect("Parse Swift source.")
			.into_iter()
			.map(|violation| violation.rule)
			.collect()
	}

	#[test]
	fn reports_first_batch_swift_violations() {
		let rules = rules_for(
			Path::new("Sources/App/mod.swift"),
			r#"
import struct Foundation.UUID
typealias UserId = UUID

func load() {
	let id = maybeId!
	let forced = try! make()
	let count = 10000
}
"#,
		);

		assert!(rules.contains("SWIFT-STYLE-FILE-001"));
		assert!(rules.contains("SWIFT-STYLE-IMPORT-004"));
		assert!(rules.contains("SWIFT-STYLE-TYPE-001"));
		assert!(rules.contains("SWIFT-STYLE-RUNTIME-002"));
		assert!(rules.contains("SWIFT-STYLE-RUNTIME-004"));
		assert!(rules.contains("SWIFT-STYLE-NUM-002"));
	}

	#[test]
	fn ignores_force_operators_in_swift_tests_and_strings() {
		let rules = rules_for(
			Path::new("Tests/AppTests.swift"),
			r#"
func testExample() {
	let text = "try! value!"
	let ok = value != other
	let forced = try! make()
}
"#,
		);

		assert!(rules.iter().all(|rule| !rule.contains("RUNTIME")));

		for path in ["Tests/Support.swift", "tests/Support.swift"] {
			assert!(rules_for(Path::new(path), "func make() { let value = missing! }").is_empty());
		}
	}

	#[test]
	fn prefix_negation_is_not_a_force_operator() {
		for line in [
			"guard !changes.isEmpty || frames != nextFrames else { return }",
			"if !enabled { return }",
			"return !ready",
			"while !finished { tick() }",
			"let ready = !failed",
			"let ready = try !check()",
		] {
			assert!(rules_for(Path::new("Sources/App/Logic.swift"), line).is_empty(), "{line}");
		}
	}

	#[test]
	fn postfix_unwraps_and_forced_keywords_remain_reported() {
		for (line, rule) in [
			("let x = value!", "SWIFT-STYLE-RUNTIME-002"),
			("let x = get()!", "SWIFT-STYLE-RUNTIME-002"),
			("let x = items[0]!", "SWIFT-STYLE-RUNTIME-002"),
			("let x = café!", "SWIFT-STYLE-RUNTIME-002"),
			("let x = `default`!", "SWIFT-STYLE-RUNTIME-002"),
			("let x = value as! Kind", "SWIFT-STYLE-RUNTIME-003"),
			("let x = try! get()", "SWIFT-STYLE-RUNTIME-004"),
		] {
			assert_eq!(
				rules_for(Path::new("Sources/App/Logic.swift"), line),
				BTreeSet::from([rule]),
				"{line}"
			);
		}
	}

	#[test]
	fn swift_syntax_separates_literals_declarations_and_expressions() {
		let source = r###"public import struct Foundation.UUID
import Foundation
typealias Plain =
    Foundation.UUID
typealias Generic = List<String>
var reference: Widget!
let text = #"example " unwrap! try! 12345 \#(reference!) "#
let small = 1.12345 + 1e12345 + 0x12345
let large = 0...12345
// vstyle:off SWIFT-STYLE-RUNTIME-003
let cast = value as! Kind
let attempt = try! read()
// vstyle:on SWIFT-STYLE-RUNTIME-003
// vstyle:off SWIFT-STYLE-RUNTIME-001
let hidden = (try! read() as! Kind)!
// vstyle:on SWIFT-STYLE-RUNTIME-001
let visible = (try! read() as! Kind)!
"###;
		let violations = super::collect_violations_from_text(Path::new("Source.swift"), source)
			.expect("Parse Swift.");
		let hits: BTreeSet<_> = violations.into_iter().map(|v| (v.line, v.rule)).collect();

		assert_eq!(
			hits,
			BTreeSet::from([
				(1, "SWIFT-STYLE-IMPORT-004"),
				(3, "SWIFT-STYLE-TYPE-001"),
				(7, "SWIFT-STYLE-RUNTIME-002"),
				(9, "SWIFT-STYLE-NUM-002"),
				(12, "SWIFT-STYLE-RUNTIME-004"),
				(17, "SWIFT-STYLE-RUNTIME-002"),
				(17, "SWIFT-STYLE-RUNTIME-003"),
				(17, "SWIFT-STYLE-RUNTIME-004"),
			])
		);
	}

	#[test]
	fn swift_body_counts_skip_comments_and_protocol_signatures() {
		let code = "work()\n".repeat(120);
		let comments = "\n/* outer /* nested */ comment */\n".repeat(125);
		let source = format!(
			"protocol P {{ func declaration() }}\nstruct S {{\n{comments}}}\nfunc atLimit() {{\n{comments}{code}}}\nfunc outer() {{\nfunc inner() {{\n{code}work()\n}}\n}}\n"
		);
		let found = super::collect_violations_from_text(Path::new("Bodies.swift"), &source)
			.expect("Parse Swift.");
		let long: Vec<_> = found.iter().filter(|v| v.rule == "SWIFT-STYLE-READ-002").collect();

		assert_eq!(long.len(), 2, "{long:?}");
		assert!(long[1].message.contains("121 code lines"));
		assert!(long[0].line < long[1].line);

		let literal =
			format!("func literal() {{\nlet text = \"\"\"\n{}\n\"\"\"\n}}", "\n".repeat(120));

		assert!(rules_for(Path::new("Bodies.swift"), &literal).contains("SWIFT-STYLE-READ-002"));
	}

	#[test]
	fn reports_long_swift_function_body() {
		let body = (0..121).map(|idx| format!("\tlet value{idx} = {idx}\n")).collect::<String>();
		let text = format!("func tooLong() {{\n{body}}}\n");
		let rules = rules_for(Path::new("Sources/App/Long.swift"), &text);

		assert!(rules.contains("SWIFT-STYLE-READ-002"));
	}
}
#[cfg(test)]
mod scoped_exceptions {
	use std::path::Path;

	#[test]
	fn only_standalone_comments_change_the_active_rule() {
		let source = r#"let example = """
// vstyle:off SWIFT-STYLE-NUM-002
"""
let first = 12345
// vstyle:off SWIFT-STYLE-NUM-002
let kept = 12345
// vstyle:on SWIFT-STYLE-NUM-002
let last = 12345
"#;
		let found = super::collect_violations_from_text(Path::new("Example.swift"), source)
			.expect("Parse Swift source.");
		let lines: Vec<_> =
			found.iter().filter(|v| v.rule == "SWIFT-STYLE-NUM-002").map(|v| v.line).collect();

		assert_eq!(lines, [4, 8]);
	}
}
