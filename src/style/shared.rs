use std::{
	collections::{HashMap, HashSet},
	fs,
	path::{Path, PathBuf},
	sync::{Arc, LazyLock, OnceLock},
};

use color_eyre::{Result, eyre};
use ra_ap_syntax::{
	AstNode, Edition, SourceFile, SyntaxKind, TextRange,
	ast::{self, HasAttrs, HasModuleItem, HasName, HasVisibility, IdentPat, MacroDef},
};
use regex::Regex;

use crate::style::{module_tree::ModuleIndex, syntax};

pub(crate) const STYLE_RULE_IDS: &[&str] = &[
	"RUST-STYLE-FILE-001",
	"RUST-STYLE-MOD-001",
	"RUST-STYLE-MOD-003",
	"RUST-STYLE-MOD-004",
	"RUST-STYLE-MOD-005",
	"RUST-STYLE-MOD-008",
	"RUST-STYLE-IMPORT-001",
	"RUST-STYLE-IMPORT-002",
	"RUST-STYLE-IMPORT-004",
	"RUST-STYLE-IMPORT-005",
	"RUST-STYLE-IMPORT-006",
	"RUST-STYLE-IMPORT-007",
	"RUST-STYLE-IMPORT-008",
	"RUST-STYLE-IMPORT-009",
	"RUST-STYLE-IMPORT-010",
	"RUST-STYLE-IMPORT-011",
	"RUST-STYLE-IMPORT-012",
	"RUST-STYLE-IMPORT-013",
	"RUST-STYLE-IMPORT-014",
	"RUST-STYLE-IMPORT-015",
	"RUST-STYLE-IMPL-001",
	"RUST-STYLE-IMPL-004",
	"RUST-STYLE-IMPL-005",
	"RUST-STYLE-GENERICS-001",
	"RUST-STYLE-GENERICS-002",
	"RUST-STYLE-GENERICS-003",
	"RUST-STYLE-TYPE-001",
	"RUST-STYLE-LET-001",
	"RUST-STYLE-LOG-002",
	"RUST-STYLE-RUNTIME-001",
	"RUST-STYLE-RUNTIME-002",
	"RUST-STYLE-NUM-001",
	"RUST-STYLE-NUM-002",
	"RUST-STYLE-READ-002",
	"RUST-STYLE-SPACE-003",
	"RUST-STYLE-SPACE-004",
	"RUST-STYLE-SPACE-005",
	"RUST-STYLE-TEST-001",
	"RUST-STYLE-TEST-002",
	"SWIFT-STYLE-FILE-001",
	"SWIFT-STYLE-IMPORT-004",
	"SWIFT-STYLE-TYPE-001",
	"SWIFT-STYLE-RUNTIME-002",
	"SWIFT-STYLE-RUNTIME-003",
	"SWIFT-STYLE-RUNTIME-004",
	"SWIFT-STYLE-NUM-002",
	"SWIFT-STYLE-READ-002",
];
pub(crate) const FUNCTION_LINE_LIMIT: usize = 120;

pub(crate) static SNAKE_CASE_RE: LazyLock<Regex> = LazyLock::new(|| {
	Regex::new(r"^[a-z][a-z0-9_]*$").expect("Compile snake_case validation regex.")
});

#[derive(Clone, Debug)]
pub(crate) struct Violation {
	pub(crate) file: PathBuf,
	pub(crate) line: usize,
	pub(crate) rule: &'static str,
	pub(crate) message: String,
	pub(crate) fixable: bool,
}
impl Violation {
	pub(crate) fn format(&self) -> String {
		format!(
			"{}:{}:1: [{}] {}{}",
			self.file.display(),
			self.line,
			self.rule,
			self.message,
			if self.fixable { " (fixable)" } else { "" }
		)
	}
}

#[derive(Clone, Debug)]
pub(crate) struct Edit {
	pub(crate) start: usize,
	pub(crate) end: usize,
	pub(crate) replacement: String,
	pub(crate) rule: &'static str,
}

#[derive(Clone, Debug)]
pub(crate) struct RunSummary {
	pub(crate) file_count: usize,
	pub(crate) violation_count: usize,
	pub(crate) unfixable_count: usize,
	pub(crate) applied_fix_count: usize,
	pub(crate) output_lines: Vec<String>,
}
impl RunSummary {
	pub(crate) fn fixable_count(&self) -> usize {
		self.violation_count - self.unfixable_count
	}
}

#[derive(Clone, Debug)]
pub(crate) struct CargoOptions {
	pub(crate) language: StyleLanguage,
	pub(crate) workspace: bool,
	pub(crate) packages: Vec<String>,
	pub(crate) features: Vec<String>,
	pub(crate) all_features: bool,
	pub(crate) no_default_features: bool,
}
impl CargoOptions {
	#[cfg(test)]
	pub(crate) fn new(language: StyleLanguage) -> Self {
		Self {
			language,
			workspace: false,
			packages: Vec::new(),
			features: Vec::new(),
			all_features: false,
			no_default_features: false,
		}
	}
}

#[derive(Clone, Debug)]
pub(crate) struct TopItem {
	pub(crate) kind: TopKind,
	pub(crate) name: Option<String>,
	pub(crate) line: usize,
	pub(crate) start_line: usize,
	pub(crate) end_line: usize,
	pub(crate) start_offset: usize,
	pub(crate) end_offset: usize,
	pub(crate) is_pub: bool,
	pub(crate) visibility: String,
	pub(crate) is_async: bool,
	pub(crate) attrs: Vec<String>,
	pub(crate) is_test_only: bool,
	pub(crate) impl_target: Option<String>,
	pub(crate) impl_trait: Option<String>,
	/// Precomputed `use` tree text for top-level `use` items, with all whitespace removed.
	pub(crate) use_path: Option<String>,
	pub(crate) raw: String,
}

#[derive(Debug, Default)]
pub(crate) struct SourceNames {
	pub(crate) functions: HashSet<String>,
	pub(crate) macros: HashSet<String>,
	pub(crate) patterns: HashSet<String>,
	pub(crate) values: HashMap<String, Vec<ast::PathExpr>>,
}
impl SourceNames {
	fn collect(source: &SourceFile) -> Self {
		let mut names = Self::default();

		for node in source.syntax().descendants() {
			let binding = match node.kind() {
				SyntaxKind::FN => ast::Fn::cast(node)
					.and_then(|item| item.name())
					.map(|name| (&mut names.functions, name)),
				SyntaxKind::MACRO_RULES => ast::MacroRules::cast(node)
					.and_then(|item| item.name())
					.map(|name| (&mut names.macros, name)),
				SyntaxKind::MACRO_DEF => MacroDef::cast(node)
					.and_then(|item| item.name())
					.map(|name| (&mut names.macros, name)),
				SyntaxKind::IDENT_PAT => IdentPat::cast(node)
					.and_then(|item| item.name())
					.map(|name| (&mut names.patterns, name)),
				SyntaxKind::PATH_EXPR => {
					if let Some(expr) = ast::PathExpr::cast(node)
						&& let Some(path) = expr.path()
						&& path.qualifier().is_none()
						&& let Some(name) = path.segment().and_then(|seg| seg.name_ref())
					{
						names
							.values
							.entry(syntax::normalize_ident(name.text()).to_owned())
							.or_default()
							.push(expr);
					}

					None
				},
				_ => None,
			};

			if let Some((set, name)) = binding {
				set.insert(syntax::normalize_ident(name.text()).to_owned());
			}
		}

		names
	}
}

#[derive(Debug)]
pub(crate) struct FileContext {
	pub(crate) ignores: crate::style::ignore::IgnoreScopes,
	names: OnceLock<SourceNames>,
	pub(crate) path: PathBuf,
	pub(crate) text: String,
	pub(crate) lines: Vec<String>,
	pub(crate) line_starts: Vec<usize>,
	pub(crate) source_file: SourceFile,
	pub(crate) top_items: Vec<TopItem>,
	pub(crate) modules: Arc<ModuleIndex>,
	pub(crate) declared_module_path: OnceLock<Option<Vec<String>>>,
	pub(crate) external_module_references: OnceLock<Option<HashSet<String>>>,
}
impl FileContext {
	pub(crate) fn names(&self) -> &SourceNames {
		self.names.get_or_init(|| SourceNames::collect(&self.source_file))
	}

	pub(crate) fn with_text(&self, text: String) -> Result<Option<Self>> {
		let mut context = read_file_context_from_text(&self.path, text)?;

		if let Some(ctx) = &mut context {
			ctx.modules = Arc::clone(&self.modules);
		}

		Ok(context)
	}
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum StyleLanguage {
	Rust,
	Swift,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) enum TopKind {
	Mod,
	Use,
	MacroRules,
	Type,
	Const,
	Static,
	Trait,
	Enum,
	Struct,
	Impl,
	Fn,
	Other,
}

pub(crate) fn is_literal_text_kind(kind: SyntaxKind) -> bool {
	matches!(
		kind,
		SyntaxKind::STRING
			| SyntaxKind::BYTE_STRING
			| SyntaxKind::C_STRING
			| SyntaxKind::CHAR
			| SyntaxKind::BYTE
	)
}

pub(crate) fn check_flat_module_file(
	path: &Path,
	language: StyleLanguage,
	violations: &mut Vec<Violation>,
) {
	let (filename, rule) = match language {
		StyleLanguage::Rust => ("mod.rs", "RUST-STYLE-FILE-001"),
		StyleLanguage::Swift => ("mod.swift", "SWIFT-STYLE-FILE-001"),
	};

	if path.file_name().is_some_and(|name| name == filename) {
		violations.push(Violation {
			file: path.to_owned(),
			line: 1,
			rule,
			fixable: false,
			message: format!("Do not use {filename}. Use flat module files instead."),
		});
	}
}

pub(crate) fn check_body_line_count(
	path: &Path,
	line: usize,
	count: usize,
	language: StyleLanguage,
	fixable: bool,
	violations: &mut Vec<Violation>,
) {
	if count > FUNCTION_LINE_LIMIT {
		let rule = match language {
			StyleLanguage::Rust => "RUST-STYLE-READ-002",
			StyleLanguage::Swift => "SWIFT-STYLE-READ-002",
		};

		violations.push(Violation { file: path.to_owned(), line, rule, fixable,
            message: format!("Function body has {count} code lines; keep functions at or under {FUNCTION_LINE_LIMIT} code lines.") });
	}
}

pub(crate) fn add_numeric_grouping(number: &str) -> String {
	let mut rev = String::new();

	for (idx, ch) in number.chars().rev().enumerate() {
		if idx > 0 && idx % 3 == 0 {
			rev.push('_');
		}

		rev.push(ch);
	}

	rev.chars().rev().collect()
}

pub(crate) fn ungrouped_decimal_digits(number: &str) -> Option<&str> {
	if number.starts_with('0') {
		return None;
	}

	let end = number.find(|c: char| !c.is_ascii_digit() && c != '_').unwrap_or(number.len());
	let digits = &number[..end];

	(digits.len() > 3 && digits.bytes().all(|ch| ch.is_ascii_digit())).then_some(digits)
}

pub(crate) fn push_violation(
	violations: &mut Vec<Violation>,
	ctx: &FileContext,
	line: usize,
	rule: &'static str,
	message: &str,
	fixable: bool,
) {
	violations.push(Violation {
		file: ctx.path.clone(),
		line,
		rule,
		message: message.to_owned(),
		fixable,
	});
}

pub(crate) fn read_file_context(path: &Path) -> Result<Option<FileContext>> {
	let text = fs::read_to_string(path)
		.map_err(|err| eyre::eyre!("Cannot read {}: {err}.", path.display()))?;

	read_file_context_from_text(path, text)
}

pub(crate) fn read_file_context_from_text(
	path: &Path,
	text: String,
) -> Result<Option<FileContext>> {
	if text.is_empty() {
		return Ok(None);
	}

	let lines = text.lines().map(ToOwned::to_owned).collect::<Vec<_>>();
	let line_starts = build_line_starts(&text);
	let parse = SourceFile::parse(&text, Edition::CURRENT);
	let source_file = parse.tree();
	let top_items = collect_top_items(&source_file, &line_starts);

	Ok(Some(FileContext {
		ignores: crate::style::ignore::IgnoreScopes::rust(&source_file, &text, &line_starts),
		names: OnceLock::new(),
		path: path.to_path_buf(),
		text,
		lines,
		line_starts,
		source_file,
		top_items,
		modules: Arc::default(),
		declared_module_path: OnceLock::new(),
		external_module_references: OnceLock::new(),
	}))
}

pub(crate) fn line_from_offset(line_starts: &[usize], offset: usize) -> usize {
	match line_starts.binary_search(&offset) {
		Ok(pos) => pos + 1,
		Err(pos) => pos,
	}
}

pub(crate) fn offset_from_line(line_starts: &[usize], line_one_based: usize) -> Option<usize> {
	if line_one_based == 0 {
		return None;
	}

	line_starts.get(line_one_based - 1).copied()
}

pub(crate) fn text_range_to_lines(line_starts: &[usize], range: TextRange) -> (usize, usize) {
	let start = usize::from(range.start());
	let end_exclusive = usize::from(range.end());
	let start_line = line_from_offset(line_starts, start);
	let end_line = if end_exclusive == 0 {
		1
	} else {
		line_from_offset(line_starts, end_exclusive.saturating_sub(1))
	};

	(start_line, end_line)
}

pub(crate) fn item_text_range(
	ctx: &FileContext,
	start: usize,
	end: usize,
) -> Option<(usize, usize)> {
	ctx.text.get(start..end)?;

	let start_line = line_from_offset(&ctx.line_starts, start);
	let end_line = line_from_offset(&ctx.line_starts, end.saturating_sub(1));
	let line_start = offset_from_line(&ctx.line_starts, start_line)?;
	let line_end = offset_from_line(&ctx.line_starts, end_line + 1).unwrap_or(ctx.text.len());
	let prefix = ctx.text.get(line_start..start)?;
	let suffix = ctx.text.get(end..line_end)?;

	if prefix.trim().is_empty() && suffix.trim().is_empty() {
		Some((line_start, line_end))
	} else {
		Some((start, end))
	}
}

/// Reorder whole items while preserving attributes, comments and the original separators.
pub(crate) fn reorder_items(
	ctx: &FileContext,
	items: &[TopItem],
	order: &[&TopItem],
	rule: &'static str,
) -> Option<Edit> {
	if items.iter().any(|item| {
		matches!(item.kind, TopKind::MacroRules | TopKind::Other)
			|| item.attrs.iter().any(|attr| attr.contains("macro_use"))
	}) {
		return None;
	}

	let start = items.first()?.start_offset;
	let end = items.last()?.end_offset;
	let mut replacement = String::with_capacity(end - start);

	for (i, item) in order.iter().enumerate() {
		if i > 0 {
			let gap = ctx.text.get(items[i - 1].end_offset..items[i].start_offset)?;

			if !gap.trim().is_empty() {
				return None;
			}

			replacement.push_str(gap);
		}

		replacement.push_str(&item.raw);
	}

	let edit = Edit { start, end, replacement, rule };

	(!ctx.ignores.blocks_edit(&edit, &ctx.line_starts)).then_some(edit)
}

pub(crate) fn extract_impl_target_name(ty_text: &str) -> Option<String> {
	let ty_text = ty_text.trim();

	if ty_text.is_empty() {
		return None;
	}

	let text = ty_text
		.split(['<', '{', ' '])
		.next()
		.unwrap_or(ty_text)
		.rsplit("::")
		.next()
		.unwrap_or(ty_text)
		.trim();

	if text.is_empty() { None } else { Some(text.to_string()) }
}

pub(crate) fn normalize_path(path: &Path) -> PathBuf {
	match fs::canonicalize(path) {
		Ok(canonical) => canonical,
		Err(_) => path.to_path_buf(),
	}
}

pub(crate) fn classify_top_kind(item: &ra_ap_syntax::ast::Item) -> TopKind {
	match item {
		ast::Item::Module(_) => TopKind::Mod,
		ast::Item::Use(_) => TopKind::Use,
		ast::Item::MacroRules(_) => TopKind::MacroRules,
		ast::Item::MacroCall(_) => TopKind::MacroRules,
		ast::Item::TypeAlias(_) => TopKind::Type,
		ast::Item::Const(_) => TopKind::Const,
		ast::Item::Static(_) => TopKind::Static,
		ast::Item::Trait(_) => TopKind::Trait,
		ast::Item::Enum(_) => TopKind::Enum,
		ast::Item::Struct(_) => TopKind::Struct,
		ast::Item::Impl(_) => TopKind::Impl,
		ast::Item::Fn(_) => TopKind::Fn,
		_ => TopKind::Other,
	}
}

pub(crate) fn item_visibility_key(item: &ra_ap_syntax::ast::Item) -> String {
	item_visibility_text(item)
		.map(|text| text.chars().filter(|ch| !ch.is_whitespace()).collect::<String>())
		.unwrap_or_default()
}

pub(crate) fn build_line_starts(text: &str) -> Vec<usize> {
	let mut starts = vec![0_usize];

	for (idx, ch) in text.char_indices() {
		if ch == '\n' {
			starts.push(idx + 1);
		}
	}

	starts
}

fn collect_top_items(source_file: &SourceFile, line_starts: &[usize]) -> Vec<TopItem> {
	let mut items = Vec::new();

	for item in source_file.items() {
		let kind = classify_top_kind(&item);
		let name = item_name(&item);
		let is_pub = item_visibility_is_pub(&item);
		let visibility = item_visibility_key(&item);
		let is_async = matches!(&item, ast::Item::Fn(func) if func.async_token().is_some());
		let attrs = item.attrs().map(|attr| attr.syntax().text().to_string()).collect::<Vec<_>>();
		let impl_target = if let ast::Item::Impl(impl_item) = &item {
			impl_item
				.self_ty()
				.and_then(|ty| extract_impl_target_name(&ty.syntax().text().to_string()))
		} else {
			None
		};
		let impl_trait = if let ast::Item::Impl(impl_item) = &item {
			impl_item.trait_().map(|ty| ty.syntax().text().to_string())
		} else {
			None
		};
		let use_path = if let ast::Item::Use(use_item) = &item {
			use_item.use_tree().map(|tree| tree.syntax().text().to_string())
		} else {
			None
		};
		let raw = item.syntax().text().to_string();
		let text_range = item.syntax().text_range();
		let (start_line, end_line) = text_range_to_lines(line_starts, text_range);

		items.push(TopItem {
			kind,
			name,
			line: start_line,
			start_line,
			end_line,
			start_offset: usize::from(text_range.start()),
			end_offset: usize::from(text_range.end()),
			is_pub,
			visibility,
			is_async,
			is_test_only: kind == TopKind::Mod && syntax::is_test_only(item.attrs()),
			attrs,
			impl_target,
			impl_trait,
			use_path,
			raw,
		});
	}

	items
}

fn item_name(item: &ra_ap_syntax::ast::Item) -> Option<String> {
	match item {
		ast::Item::Module(node) => node.name().map(|name| name.text().to_string()),
		ast::Item::TypeAlias(node) => node.name().map(|name| name.text().to_string()),
		ast::Item::Const(node) => node.name().map(|name| name.text().to_string()),
		ast::Item::Static(node) => node.name().map(|name| name.text().to_string()),
		ast::Item::Trait(node) => node.name().map(|name| name.text().to_string()),
		ast::Item::Enum(node) => node.name().map(|name| name.text().to_string()),
		ast::Item::Struct(node) => node.name().map(|name| name.text().to_string()),
		ast::Item::Fn(node) => node.name().map(|name| name.text().to_string()),
		_ => None,
	}
}

fn item_visibility_is_pub(item: &ra_ap_syntax::ast::Item) -> bool {
	item_visibility_text(item).is_some()
}

fn item_visibility_text(item: &ra_ap_syntax::ast::Item) -> Option<String> {
	match item {
		ast::Item::Module(node) =>
			node.visibility().map(|visibility| visibility.syntax().text().to_string()),
		ast::Item::Use(node) =>
			node.visibility().map(|visibility| visibility.syntax().text().to_string()),
		ast::Item::TypeAlias(node) =>
			node.visibility().map(|visibility| visibility.syntax().text().to_string()),
		ast::Item::Const(node) =>
			node.visibility().map(|visibility| visibility.syntax().text().to_string()),
		ast::Item::Static(node) =>
			node.visibility().map(|visibility| visibility.syntax().text().to_string()),
		ast::Item::Trait(node) =>
			node.visibility().map(|visibility| visibility.syntax().text().to_string()),
		ast::Item::Enum(node) =>
			node.visibility().map(|visibility| visibility.syntax().text().to_string()),
		ast::Item::Struct(node) =>
			node.visibility().map(|visibility| visibility.syntax().text().to_string()),
		ast::Item::Fn(node) =>
			node.visibility().map(|visibility| visibility.syntax().text().to_string()),
		ast::Item::Impl(node) =>
			node.visibility().map(|visibility| visibility.syntax().text().to_string()),
		_ => None,
	}
}

#[cfg(test)]
mod tests {
	use std::{
		collections::{HashMap, HashSet},
		path::Path,
	};

	use crate::style::shared::STYLE_RULE_IDS;

	#[test]
	fn import_paths_ignore_use_examples_in_documentation() {
		let text = "/// Do not use wrong::Example; here.\nuse std::path::Path;\n";
		let ctx = super::read_file_context_from_text(Path::new("documented.rs"), text.to_owned())
			.expect("Parse source.")
			.expect("Source context.");

		assert_eq!(ctx.top_items[0].use_path.as_deref(), Some("std::path::Path"));
	}

	#[test]
	fn style_rule_ids_are_unique() {
		let mut seen = HashSet::new();

		for rule in STYLE_RULE_IDS {
			assert!(seen.insert(rule), "Duplicate style rule id: {rule}.");
		}
	}

	#[test]
	fn style_rule_ids_are_contiguous_per_prefix_and_sorted() {
		let mut prefix_max = HashMap::<String, usize>::new();
		let mut finished_prefixes = HashSet::<String>::new();
		let mut current_prefix = String::new();

		for rule in STYLE_RULE_IDS {
			let (language, without_head) =
				if let Some(without_head) = rule.strip_prefix("RUST-STYLE-") {
					("RUST", without_head)
				} else if let Some(without_head) = rule.strip_prefix("SWIFT-STYLE-") {
					("SWIFT", without_head)
				} else {
					panic!("Rule IDs must start with `RUST-STYLE-` or `SWIFT-STYLE-`.");
				};
			let (prefix, serial) = without_head
				.rsplit_once('-')
				.expect("Rule IDs must end with a three-digit serial.");
			let serial = serial.parse::<usize>().expect("Rule serial must be numeric.");
			let prefix = format!("{language}-{prefix}");

			if prefix != current_prefix {
				if !current_prefix.is_empty() {
					finished_prefixes.insert(current_prefix.clone());
				}

				assert!(
					!finished_prefixes.contains(&prefix),
					"Rule prefix `{prefix}` must be in a single contiguous run.",
				);

				current_prefix = prefix.clone();
			}

			let max = prefix_max.entry(prefix.clone()).or_insert(0);

			assert!(
				serial > *max,
				"Rule IDs for prefix `{prefix}` must be strictly increasing (found {serial:03} after {max:03}).",
			);

			*max = serial;
		}
	}
}
