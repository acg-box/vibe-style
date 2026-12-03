use std::{
	cmp::Reverse,
	collections::{BTreeMap, BTreeSet},
	env, fs,
	path::{Path, PathBuf},
	process::{Command, Stdio},
	sync::OnceLock,
};

use color_eyre::{Result, eyre};
use serde_json::Value;

use crate::style::{
	shared::{self, CargoOptions},
	transaction::EditTransaction,
};

const DEFAULT_MAX_IMPORT_SUGGESTION_ROUNDS: usize = 2;
const MAX_IMPORT_SUGGESTION_ROUNDS_ENV: &str = "VSTYLE_MAX_IMPORT_SUGGESTION_ROUNDS";
const HARD_MAX_IMPORT_SUGGESTION_ROUNDS: usize = 16;

#[derive(Clone, Debug)]
struct ImportSuggestion {
	line: usize,
	imports: Vec<String>,
}

pub(crate) fn apply_semantic_fixes(
	files: &[PathBuf],
	cargo_options: &CargoOptions,
	initial_stdout: Option<String>,
	progress: bool,
	transaction: &mut EditTransaction,
) -> Result<usize> {
	if files.is_empty() {
		return Ok(0);
	}

	let style_files =
		files.iter().map(|path| shared::normalize_path(path)).collect::<BTreeSet<_>>();
	let mut applied_total = 0_usize;
	let mut next_stdout = initial_stdout;

	for _ in 0..max_import_suggestion_rounds() {
		let stdout = match next_stdout.take() {
			Some(stdout) => stdout,
			None => run_semantic_cargo_check(cargo_options, progress)?,
		};
		let suggestions = collect_missing_import_suggestions(&stdout);
		let mut applied_round = 0_usize;

		for (path, imports) in suggestions {
			if !style_files.contains(&path) {
				continue;
			}

			applied_round += apply_missing_import_suggestions(&path, &imports, transaction)?;
		}

		applied_total += applied_round;

		if applied_round == 0 {
			break;
		}
	}

	Ok(applied_total)
}

pub(crate) fn collect_compiler_error_files_with_output(
	files: &[PathBuf],
	cargo_options: &CargoOptions,
	progress: bool,
) -> Result<(String, BTreeSet<PathBuf>)> {
	if files.is_empty() {
		return Ok((String::new(), BTreeSet::new()));
	}

	let stdout = run_semantic_cargo_check(cargo_options, progress)?;
	let compiler_error_files = collect_compiler_error_files_from_output(&stdout);

	Ok((stdout, compiler_error_files))
}

pub(crate) fn semantic_check_succeeded(output: &str) -> Option<bool> {
	output.lines().rev().find_map(|line| {
		let value = serde_json::from_str::<Value>(line).ok()?;

		(value.get("reason").and_then(Value::as_str) == Some("build-finished"))
			.then(|| value.get("success").and_then(Value::as_bool))
			.flatten()
	})
}

pub(crate) fn collect_compiler_error_files(
	files: &[PathBuf],
	cargo_options: &CargoOptions,
	progress: bool,
) -> Result<BTreeSet<PathBuf>> {
	Ok(collect_compiler_error_files_with_output(files, cargo_options, progress)?.1)
}

fn max_import_suggestion_rounds() -> usize {
	static VALUE: OnceLock<usize> = OnceLock::new();

	*VALUE.get_or_init(|| {
		let Ok(raw) = env::var(MAX_IMPORT_SUGGESTION_ROUNDS_ENV) else {
			return DEFAULT_MAX_IMPORT_SUGGESTION_ROUNDS;
		};
		let trimmed = raw.trim();
		let parsed = match trimmed.parse::<usize>() {
			Ok(value) => value,
			Err(err) => {
				eprintln!(
					"Invalid {MAX_IMPORT_SUGGESTION_ROUNDS_ENV} value '{trimmed}': {err}. Using default {DEFAULT_MAX_IMPORT_SUGGESTION_ROUNDS}."
				);

				return DEFAULT_MAX_IMPORT_SUGGESTION_ROUNDS;
			},
		};

		if parsed == 0 {
			eprintln!(
				"{MAX_IMPORT_SUGGESTION_ROUNDS_ENV}=0 is not valid. Using default {DEFAULT_MAX_IMPORT_SUGGESTION_ROUNDS}."
			);

			return DEFAULT_MAX_IMPORT_SUGGESTION_ROUNDS;
		}
		if parsed > HARD_MAX_IMPORT_SUGGESTION_ROUNDS {
			eprintln!(
				"{MAX_IMPORT_SUGGESTION_ROUNDS_ENV}={parsed} exceeds the hard cap {HARD_MAX_IMPORT_SUGGESTION_ROUNDS}. Using {HARD_MAX_IMPORT_SUGGESTION_ROUNDS}."
			);

			return HARD_MAX_IMPORT_SUGGESTION_ROUNDS;
		}

		parsed
	})
}

fn run_semantic_cargo_check(cargo_options: &CargoOptions, progress: bool) -> Result<String> {
	let args = semantic_check_args(cargo_options);
	let mut cmd = Command::new("cargo");

	for arg in args {
		cmd.arg(arg);
	}

	if progress {
		// Keep cargo's own progress/status messages visible in interactive tune sessions.
		cmd.stderr(Stdio::inherit());
	}

	let output =
		cmd.output().map_err(|err| eyre::eyre!("Failed to run semantic cargo check: {err}."))?;
	let stdout = String::from_utf8(output.stdout)
		.map_err(|err| eyre::eyre!("Failed to parse cargo check output: {err}."))?;

	if semantic_check_succeeded(&stdout).is_none() {
		return Err(eyre::eyre!(
			"Semantic cargo check exited with status {} without a `build-finished` result.",
			output.status
		));
	}

	Ok(stdout)
}

fn semantic_check_args(cargo_options: &CargoOptions) -> Vec<String> {
	let mut args = Vec::new();

	args.push("check".to_owned());
	args.push("--all-targets".to_owned());
	args.push("--message-format=json".to_owned());

	if cargo_options.workspace {
		args.push("--workspace".to_owned());
	}

	for package in &cargo_options.packages {
		args.push("-p".to_owned());
		args.push(package.clone());
	}

	if !cargo_options.features.is_empty() {
		args.push("--features".to_owned());
		args.push(cargo_options.features.join(","));
	}
	if cargo_options.all_features {
		args.push("--all-features".to_owned());
	}
	if cargo_options.no_default_features {
		args.push("--no-default-features".to_owned());
	}

	args
}

fn collect_missing_import_suggestions(output: &str) -> BTreeMap<PathBuf, Vec<ImportSuggestion>> {
	let mut suggestions: BTreeMap<PathBuf, Vec<ImportSuggestion>> = BTreeMap::new();

	for line in output.lines() {
		let Ok(value) = serde_json::from_str::<Value>(line) else {
			continue;
		};

		if value.get("reason").and_then(Value::as_str) != Some("compiler-message") {
			continue;
		}

		let Some(message) = value.get("message") else {
			continue;
		};
		let Some(children) = message.get("children").and_then(Value::as_array) else {
			continue;
		};

		for child in children {
			if child.get("level").and_then(Value::as_str) != Some("help") {
				continue;
			}

			let Some(spans) = child.get("spans").and_then(Value::as_array) else {
				continue;
			};
			let Some(best) = select_best_import_from_help_spans(spans) else {
				continue;
			};

			suggestions.entry(best.0).or_default().push(best.1);
		}
	}

	suggestions
}

fn extract_use_statements_from_replacement(replacement: &str) -> Vec<String> {
	let mut out = replacement
		.lines()
		.map(str::trim)
		.filter(|line| line.starts_with("use ") && line.ends_with(';'))
		.filter(|line| !line.contains('*'))
		.map(ToOwned::to_owned)
		.collect::<Vec<_>>();

	out.sort();
	out.dedup();

	out
}

fn select_best_import_from_help_spans(spans: &[Value]) -> Option<(PathBuf, ImportSuggestion)> {
	let mut candidates = Vec::new();

	for span in spans {
		let Some(replacement) = span.get("suggested_replacement").and_then(Value::as_str) else {
			continue;
		};
		let Some(file_name) = span.get("file_name").and_then(Value::as_str) else {
			continue;
		};
		let Some(line) = span.get("line_start").and_then(Value::as_u64).map(|value| value as usize)
		else {
			continue;
		};
		let imports = extract_use_statements_from_replacement(replacement);

		if imports.is_empty() {
			continue;
		}

		candidates.push((
			shared::normalize_path(Path::new(file_name)),
			ImportSuggestion { line, imports: imports.clone() },
			import_candidate_rank(&imports[0]),
		));
	}

	candidates
		.into_iter()
		.min_by(|left, right| left.2.cmp(&right.2))
		.map(|(path, suggestion, _)| (path, suggestion))
}

fn import_candidate_rank(import_stmt: &str) -> (usize, usize, usize) {
	let path = import_stmt.trim_start_matches("use ").trim_end_matches(';').trim();
	let root = path.split("::").next().unwrap_or_default();
	let root_penalty = match root {
		"crate" | "self" | "super" => 2,
		"std" | "core" | "alloc" => 0,
		_ => 1,
	};
	let segments = path.split("::").count();

	(root_penalty, segments, path.len())
}

fn apply_missing_import_suggestions(
	path: &Path,
	suggestions: &[ImportSuggestion],
	transaction: &mut EditTransaction,
) -> Result<usize> {
	if suggestions.is_empty() {
		return Ok(0);
	}

	let original = fs::read_to_string(path)?;
	let mut text = original.clone();
	let mut applied = 0_usize;
	let ctx = if original.contains("// vstyle:") {
		shared::read_file_context_from_text(path, original.clone())?
	} else {
		None
	};
	let mut ordered = suggestions.to_vec();

	ordered.sort_by_key(|suggestion| Reverse(suggestion.line));

	for suggestion in ordered {
		if ctx.as_ref().is_some_and(|ctx| ctx.ignores.blocks_import_suggestion(suggestion.line)) {
			continue;
		}

		let line_start = line_start_offset(&text, suggestion.line).unwrap_or(0);
		let indent = indentation_of_line_at(&text, line_start);
		let mut block = String::new();
		let mut inserted_any = false;

		for import in suggestion.imports {
			if has_use_near_line(&text, suggestion.line, &import) {
				continue;
			}

			block.push_str(&indent);
			block.push_str(&import);
			block.push('\n');

			inserted_any = true;
		}

		if !inserted_any {
			continue;
		}

		text.insert_str(line_start, &block);

		applied += 1;
	}

	if applied == 0 {
		return Ok(0);
	}

	transaction.write(path, &original, &text)?;

	Ok(applied)
}

fn line_start_offset(text: &str, line: usize) -> Option<usize> {
	if line <= 1 {
		return Some(0);
	}

	let mut current_line = 1_usize;
	let mut offset = 0_usize;

	for segment in text.split_inclusive('\n') {
		current_line += 1;
		offset += segment.len();

		if current_line == line {
			return Some(offset);
		}
	}

	None
}

fn indentation_of_line_at(text: &str, line_start: usize) -> String {
	text.get(line_start..)
		.and_then(|tail| tail.lines().next())
		.unwrap_or_default()
		.chars()
		.take_while(|ch| ch.is_whitespace())
		.collect()
}

fn has_use_near_line(text: &str, line: usize, import: &str) -> bool {
	let target = import.trim();
	let start = line.saturating_sub(3);
	let end = line + 3;

	for (idx, candidate) in text.lines().enumerate() {
		let line_no = idx + 1;

		if line_no < start || line_no > end {
			continue;
		}
		if candidate.trim() == target {
			return true;
		}
	}

	false
}

fn collect_compiler_error_files_from_output(output: &str) -> BTreeSet<PathBuf> {
	let mut result = BTreeSet::new();

	for line in output.lines() {
		let Ok(value) = serde_json::from_str::<Value>(line) else {
			continue;
		};

		if value.get("reason").and_then(Value::as_str) != Some("compiler-message") {
			continue;
		}

		let Some(message) = value.get("message") else {
			continue;
		};

		if message.get("level").and_then(Value::as_str) != Some("error") {
			continue;
		}

		let Some(spans) = message.get("spans").and_then(Value::as_array) else {
			continue;
		};
		let Some(primary) = spans
			.iter()
			.find(|span| span.get("is_primary").and_then(Value::as_bool).unwrap_or(false))
		else {
			continue;
		};
		let Some(file_name) = primary.get("file_name").and_then(Value::as_str) else {
			continue;
		};

		result.insert(shared::normalize_path(Path::new(file_name)));
	}

	result
}

#[cfg(test)]
mod tests {
	use std::{
		env,
		path::Path,
		process,
		time::{SystemTime, UNIX_EPOCH},
	};

	use crate::style::{
		semantic::{self, ImportSuggestion, fs},
		shared,
	};

	#[test]
	fn extracts_use_suggestions_from_rustc_help_replacement() {
		let output = r#"{"reason":"compiler-message","message":{"children":[{"level":"help","spans":[{"file_name":"a.rs","line_start":1,"suggested_replacement":"use std::collections::HashMap;\n\n"}]}]}}"#;
		let suggestions = semantic::collect_missing_import_suggestions(output);
		let imports = suggestions
			.get(&shared::normalize_path(Path::new("a.rs")))
			.expect("import suggestions");

		assert!(
			imports
				.iter()
				.flat_map(|suggestion| suggestion.imports.iter())
				.any(|import| import == "use std::collections::HashMap;")
		);
	}

	#[test]
	fn reads_semantic_build_finished_status() {
		let succeeded = r#"{"reason":"build-finished","success":true}"#;
		let failed = r#"{"reason":"build-finished","success":false}"#;

		assert_eq!(semantic::semantic_check_succeeded(succeeded), Some(true));
		assert_eq!(semantic::semantic_check_succeeded(failed), Some(false));
		assert_eq!(semantic::semantic_check_succeeded("not json"), None);
	}

	#[test]
	fn applies_missing_import_suggestions_once() {
		let now = SystemTime::now().duration_since(UNIX_EPOCH).expect("Read timestamp.").as_nanos();
		let path =
			env::temp_dir().join(format!("vstyle-semantic-imports-{}-{now}.rs", process::id()));
		let content = "fn run() {\n\tlet _ = HashMap::<u8, u8>::new();\n}\n";

		fs::write(&path, content).expect("Write fixture.");

		let suggestions = vec![ImportSuggestion {
			line: 1,
			imports: vec!["use std::collections::HashMap;".to_owned()],
		}];
		let mut transaction = crate::style::transaction::EditTransaction::default();
		let applied =
			semantic::apply_missing_import_suggestions(&path, &suggestions, &mut transaction)
				.expect("Apply suggestions.");
		let rewritten = fs::read_to_string(&path).expect("Read rewritten file.");

		assert_eq!(applied, 1);
		assert!(rewritten.contains("use std::collections::HashMap;"));

		let second =
			semantic::apply_missing_import_suggestions(&path, &suggestions, &mut transaction)
				.expect("Re-apply.");

		assert_eq!(second, 0);

		fs::remove_file(&path).expect("Remove fixture.");
	}
}
