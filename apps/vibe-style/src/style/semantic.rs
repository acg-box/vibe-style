use std::{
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

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct ImportSuggestion {
	offset: usize,
	insertion: String,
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

		if message.get("level").and_then(Value::as_str) != Some("error") {
			continue;
		}

		let Some(children) = message.get("children").and_then(Value::as_array) else { continue };
		let mut candidates = BTreeSet::new();

		for help in children.iter().filter(|help| help["level"] == "help") {
			let Some(spans) = help["spans"].as_array() else { continue };

			// A multipart suggestion must not be reduced to its import component.
			if let Some(parts) = spans
				.iter()
				.filter(|span| span["suggested_replacement"].is_string())
				.map(import_insertion)
				.collect::<Option<Vec<_>>>()
			{
				candidates.extend(parts);
			}
		}

		if candidates.len() == 1
			&& let Some((path, import)) = candidates.pop_first()
		{
			suggestions.entry(path).or_default().push(import);
		}
	}

	suggestions
}

fn import_insertion(span: &Value) -> Option<(PathBuf, ImportSuggestion)> {
	let start = span["byte_start"].as_u64()?;

	if span["byte_end"].as_u64()? != start {
		return None;
	}

	let replacement = span["suggested_replacement"].as_str()?;
	let valid = !replacement.trim().is_empty()
		&& replacement.lines().map(str::trim).filter(|line| !line.is_empty()).all(|line| {
			line.strip_prefix("use ")
				.and_then(|path| path.strip_suffix(';'))
				.is_some_and(|path| !path.contains(['*', ';']))
		});

	if !valid {
		return None;
	}

	let file = Path::new(span["file_name"].as_str()?);
	let offset = usize::try_from(start).ok()?;

	Some((
		shared::normalize_path(file),
		ImportSuggestion { offset, insertion: replacement.to_owned() },
	))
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

	ordered.sort_unstable();
	ordered.dedup();

	for suggestion in ordered.into_iter().rev() {
		let Some(tail) = text.get(suggestion.offset..) else { continue };

		if tail.starts_with(&suggestion.insertion)
			|| ctx.as_ref().is_some_and(|ctx| {
				let line = shared::line_from_offset(&ctx.line_starts, suggestion.offset);

				ctx.ignores.blocks_import_suggestion(line)
			}) {
			continue;
		}

		text.insert_str(suggestion.offset, &suggestion.insertion);

		applied += 1;
	}

	if applied == 0 {
		return Ok(0);
	}

	transaction.write(path, &original, &text)?;

	Ok(applied)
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
		let output = r#"{"reason":"compiler-message","message":{"level":"error","children":[{"level":"help","spans":[{"file_name":"a.rs","line_start":1,"byte_start":0,"byte_end":0,"suggested_replacement":"use std::collections::HashMap;\n\n"}]}]}}"#;
		let suggestions = semantic::collect_missing_import_suggestions(output);
		let imports = suggestions
			.get(&shared::normalize_path(Path::new("a.rs")))
			.expect("import suggestions");

		assert!(
			imports
				.iter()
				.any(|suggestion| suggestion.insertion.trim() == "use std::collections::HashMap;")
		);
	}

	#[test]
	fn import_recovery_rejects_alternatives_and_partial_replacements() {
		let span = |text: &str, end: usize| serde_json::json!({"file_name":"a.rs","line_start":1,"byte_start":0,"byte_end":end,"suggested_replacement":text});
		let first = span("use crate::first::Entry;\n", 0);
		let second = span("use crate::second::Entry;\n", 0);
		let help = |spans| serde_json::json!({"level":"help", "spans":spans});
		let output = |children| {
			serde_json::json!({"reason":"compiler-message","message":{"level":"error","children":children}}).to_string()
		};

		for children in [
			vec![help(vec![first.clone(), second.clone()])],
			vec![help(vec![first.clone()]), help(vec![second])],
			vec![help(vec![first.clone(), span("changed()", 3)])],
			vec![help(vec![span("use crate::first::Entry;\nchanged()", 0)])],
			vec![help(vec![span("use crate::first::Entry;", 4)])],
		] {
			assert!(semantic::collect_missing_import_suggestions(&output(children)).is_empty());
		}

		assert_eq!(
			semantic::collect_missing_import_suggestions(&output(vec![help(vec![
				first.clone(),
				first
			])]))
			.len(),
			1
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
		let content = "mod child { fn run() { let _ = HashMap::<u8, u8>::new(); } }\n";

		fs::write(&path, content).expect("Write fixture.");

		let suggestions = vec![ImportSuggestion {
			offset: "mod child { ".len(),
			insertion: "use std::collections::HashMap;\n".to_owned(),
		}];
		let mut transaction = crate::style::transaction::EditTransaction::default();
		let applied =
			semantic::apply_missing_import_suggestions(&path, &suggestions, &mut transaction)
				.expect("Apply suggestions.");
		let rewritten = fs::read_to_string(&path).expect("Read rewritten file.");

		assert_eq!(applied, 1);
		assert!(rewritten.starts_with("mod child { use std::collections::HashMap;\nfn run()"));

		let second =
			semantic::apply_missing_import_suggestions(&path, &suggestions, &mut transaction)
				.expect("Re-apply.");

		assert_eq!(second, 0);

		fs::remove_file(&path).expect("Remove fixture.");
	}
}
