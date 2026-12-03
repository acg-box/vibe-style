use std::{
	collections::{BTreeMap, BTreeSet},
	fs, mem,
	path::{Path, PathBuf},
	sync::Arc,
	time::{Duration, Instant},
};

use color_eyre::{Result, eyre};
use rayon::iter::{IntoParallelRefIterator, ParallelIterator};

use crate::style::{
	fixes,
	module_tree::ModuleIndex,
	rules, semantic,
	shared::{self, CargoOptions, RunSummary, StyleLanguage, Violation},
	swift,
	transaction::EditTransaction,
	types::{self, RULE_ID},
	workspace,
};

type FixRoundScope = (Vec<PathBuf>, CargoOptions);

const FILE_BATCH_SIZE: usize = 64;
const MAX_FIX_PASSES: usize = 8;
const MAX_STALLED_ROUNDS: usize = 4;

#[derive(Debug)]
struct FileFixOutcome {
	path: PathBuf,
	original_text: Option<String>,
	rewritten_text: Option<String>,
	import_fallback_source_text: Option<String>,
	had_let_mut_reorder_edits: bool,
	had_type_alias_rename_edits: bool,
	applied_count: usize,
}

#[derive(Debug)]
struct ImportFallbackPlan {
	path: PathBuf,
	source_text: String,
}

#[derive(Debug)]
struct FileCheckOutcome {
	path: PathBuf,
	violations: Vec<Violation>,
}

struct Scan {
	summary: RunSummary,
	fixable_files: BTreeSet<PathBuf>,
	alias_files: BTreeSet<PathBuf>,
}

struct SemanticValidationFallbacks<'a> {
	files: &'a [PathBuf],
	semantic_cargo_options: &'a CargoOptions,
	baseline_error_files: &'a BTreeSet<PathBuf>,
	post_error_files: Option<&'a BTreeSet<PathBuf>>,
	verbose: bool,
	progress: bool,
	import_fallbacks: &'a BTreeMap<PathBuf, ImportFallbackPlan>,
	changed_originals: &'a BTreeMap<PathBuf, (PathBuf, String)>,
	let_mut_reorder_files: &'a BTreeSet<PathBuf>,
	type_alias_rename_files: &'a BTreeSet<PathBuf>,
}

#[derive(Debug)]
struct FileFixApplication {
	changed_files: Vec<PathBuf>,
	total_applied: usize,
	import_fallbacks: BTreeMap<PathBuf, ImportFallbackPlan>,
	changed_originals: BTreeMap<PathBuf, (PathBuf, String)>,
	let_mut_reorder_files: BTreeSet<PathBuf>,
	type_alias_rename_files: BTreeSet<PathBuf>,
}

#[derive(Debug, Default)]
struct CollectedFileFixes {
	outcomes: Vec<FileFixOutcome>,
	changed_files: Vec<PathBuf>,
	total_applied: usize,
}

pub(crate) fn run_check(cargo_options: &CargoOptions) -> Result<RunSummary> {
	Ok(scan(cargo_options)?.summary)
}

pub(crate) fn run_fix(
	cargo_options: &CargoOptions,
	verbose: bool,
	progress: bool,
) -> Result<RunSummary> {
	let mut transaction = EditTransaction::default();

	match run_fix_inner(cargo_options, verbose, progress, &mut transaction) {
		Ok(summary) => Ok(summary),
		Err(error) => {
			let restored = transaction
				.rollback()
				.map_err(|rollback| eyre::eyre!("vstyle tune failed: {error:?}. {rollback:?}"))?;

			if restored > 0 {
				eprintln!("vstyle tune: rolled back {restored} file(s) because the run failed.");
			}

			Err(error)
		},
	}
}

fn run_fix_inner(
	cargo_options: &CargoOptions,
	verbose: bool,
	progress: bool,
	transaction: &mut EditTransaction,
) -> Result<RunSummary> {
	let mut checked = scan_with_progress(cargo_options, "initial", progress)?;

	if checked.fixable_files.is_empty() {
		return Ok(checked.summary);
	}
	if cargo_options.language == StyleLanguage::Swift {
		let mut applied = 0;

		for path in checked.fixable_files {
			let before = fs::read_to_string(&path)?;
			let (after, count) = swift::group_numeric_literals(&path, &before)?;

			if count != 0 {
				transaction.write(&path, &before, &after)?;

				applied += count;
			}
		}

		let mut summary = scan_with_progress(cargo_options, "final", progress)?.summary;

		summary.applied_fix_count = applied;

		return Ok(summary);
	}

	let scopes = resolve_fix_round_scopes(cargo_options)?;
	let mut applied = 0;
	let mut fewest_fixable = checked.summary.fixable_count();
	let mut round_limit = MAX_STALLED_ROUNDS;

	for round in 1.. {
		if checked.fixable_files.is_empty() || round > round_limit {
			break;
		}

		let active: Vec<_> = scopes
			.iter()
			.filter(|(files, _)| files.iter().any(|file| checked.fixable_files.contains(file)))
			.collect();

		if progress {
			eprintln!("vstyle tune: round {round}/{round_limit} with {} scope(s).", active.len());
		}

		let count =
			run_fix_round(&active, &checked, cargo_options, verbose, progress, transaction)?;

		if count == 0 {
			break;
		}

		applied += count;
		// Recheck consumers as well as changed files. This scan is also the final report.
		checked = scan_with_progress(cargo_options, "final", progress)?;

		if checked.summary.fixable_count() < fewest_fixable {
			fewest_fixable = checked.summary.fixable_count();
			round_limit = round + MAX_STALLED_ROUNDS;
		}
	}

	checked.summary.applied_fix_count = applied;

	Ok(checked.summary)
}

fn scan_with_progress(options: &CargoOptions, stage: &str, progress: bool) -> Result<Scan> {
	if progress {
		eprintln!("vstyle tune: starting {stage} scan.");
	}

	let started = Instant::now();
	let checked = scan(options)?;

	if progress {
		let summary = &checked.summary;

		eprintln!(
			"vstyle tune: {stage} scan checked {} file(s), found {} violation(s), {} fixable, {} manual ({}).",
			summary.file_count,
			summary.violation_count,
			summary.fixable_count(),
			summary.unfixable_count,
			format_duration(started.elapsed())
		);
	}

	Ok(checked)
}

fn format_duration(duration: Duration) -> String {
	let millis = duration.as_millis();

	if millis < 1_000 {
		return format!("{millis}ms");
	}

	format!("{}.{:03}s", millis / 1_000, millis % 1_000)
}

fn scan(cargo_options: &CargoOptions) -> Result<Scan> {
	let files = workspace::resolve_files(cargo_options)?;
	let outcomes = collect_check_outcomes(&files)?;
	let mut violations: Vec<Violation> = Vec::new();
	let mut fixable_files = BTreeSet::new();
	let mut alias_files = BTreeSet::new();

	for outcome in outcomes {
		if outcome.violations.iter().any(|v| v.fixable) {
			fixable_files.insert(outcome.path.clone());
		}
		if outcome.violations.iter().any(|v| v.fixable && v.rule == RULE_ID) {
			alias_files.insert(outcome.path);
		}

		violations.extend(outcome.violations);
	}

	violations
		.sort_by(|a, b| a.file.cmp(&b.file).then(a.line.cmp(&b.line)).then(a.rule.cmp(b.rule)));

	let unfixable_count = violations.iter().filter(|v| !v.fixable).count();
	let output_lines = violations.into_iter().map(|v| v.format()).collect::<Vec<_>>();
	let violation_count = output_lines.len();
	let summary = RunSummary {
		file_count: files.len(),
		violation_count,
		unfixable_count,
		applied_fix_count: 0,
		output_lines,
	};

	Ok(Scan { summary, fixable_files, alias_files })
}

fn resolve_fix_round_scopes(cargo_options: &CargoOptions) -> Result<Vec<FixRoundScope>> {
	let files = workspace::resolve_files(cargo_options)?;

	if cargo_options.packages.len() == 1 && !cargo_options.workspace {
		return Ok(vec![(files, cargo_options.clone())]);
	}

	let Some(files_by_package) = workspace::package_file_map_for_files(&files)? else {
		return Ok(vec![(files, cargo_options.clone())]);
	};
	let mut scopes = Vec::new();

	for (package, scoped_files) in files_by_package {
		let mut scoped_options = cargo_options.clone();

		scoped_options.workspace = false;
		scoped_options.packages = vec![package];

		if scoped_files.is_empty() {
			continue;
		}

		scopes.push((scoped_files, scoped_options));
	}

	if scopes.is_empty() {
		return Ok(vec![(files, cargo_options.clone())]);
	}

	Ok(scopes)
}

fn validate_pre_edit_semantic_baseline(
	files: &[PathBuf],
	cargo_options: &CargoOptions,
	scope_label: &str,
	progress: bool,
) -> Result<BTreeSet<PathBuf>> {
	if progress {
		eprintln!("vstyle tune: [{scope_label}] validating the pre-edit semantic baseline.");
	}

	let (stdout, error_files) =
		semantic::collect_compiler_error_files_with_output(files, cargo_options, progress)?;

	if semantic::semantic_check_succeeded(&stdout) != Some(true) {
		return Err(eyre::eyre!(
			"vstyle tune: [{scope_label}] pre-edit semantic validation failed; no fixes were written."
		));
	}

	Ok(error_files)
}

fn recover_semantic_errors(
	post_check: (String, BTreeSet<PathBuf>),
	file_fixes: &mut FileFixApplication,
	cargo_options: &CargoOptions,
	baseline_error_files: &BTreeSet<PathBuf>,
	verbose: bool,
	progress: bool,
	transaction: &mut EditTransaction,
) -> Result<usize> {
	let scope_label = fix_scope_label(cargo_options);
	let semantic_started = Instant::now();
	let (post_edit_stdout, post_edit_error_files) = post_check;
	let semantic_phase_start_snapshot = collect_file_snapshots(&file_fixes.changed_files);
	let semantic_applied = semantic::apply_semantic_fixes(
		&file_fixes.changed_files,
		cargo_options,
		Some(post_edit_stdout),
		progress,
		transaction,
	)?;

	file_fixes.total_applied += semantic_applied;

	if progress {
		eprintln!(
			"vstyle tune: [{scope_label}] semantic validation found {} post-edit error file(s) and applied {} import fix(es) ({}).",
			post_edit_error_files.len(),
			semantic_applied,
			format_duration(semantic_started.elapsed()),
		);
	}
	if semantic_applied > 0 {
		file_fixes.total_applied += apply_post_semantic_cleanup(
			&file_fixes.changed_files,
			&semantic_phase_start_snapshot,
			&mut file_fixes.import_fallbacks,
			&mut file_fixes.changed_originals,
			&mut file_fixes.let_mut_reorder_files,
			transaction,
		)?;
	}

	handle_semantic_validation_fallbacks(
		SemanticValidationFallbacks {
			files: &file_fixes.changed_files,
			semantic_cargo_options: cargo_options,
			baseline_error_files,
			post_error_files: (semantic_applied == 0).then_some(&post_edit_error_files),
			verbose,
			progress,
			import_fallbacks: &file_fixes.import_fallbacks,
			changed_originals: &file_fixes.changed_originals,
			let_mut_reorder_files: &file_fixes.let_mut_reorder_files,
			type_alias_rename_files: &file_fixes.type_alias_rename_files,
		},
		transaction,
	)?;

	let (final_stdout, _final_error_files) = semantic::collect_compiler_error_files_with_output(
		&file_fixes.changed_files,
		cargo_options,
		progress,
	)?;

	if semantic::semantic_check_succeeded(&final_stdout) != Some(true) {
		if recover_without_binding_rewrites(file_fixes, cargo_options, progress, transaction)? {
			return Ok(0);
		}

		return Err(eyre::eyre!(
			"vstyle tune: [{scope_label}] final semantic validation failed after fixer recovery."
		));
	}

	Ok(semantic_applied)
}

fn recover_without_binding_rewrites(
	file_fixes: &mut FileFixApplication,
	cargo_options: &CargoOptions,
	progress: bool,
	transaction: &mut EditTransaction,
) -> Result<bool> {
	let mut applied = 0;

	// A changed binding can break a different file. Restore the complete scope from
	// its pre-edit sources before retaining independent style edits.
	for (path, original) in file_fixes.changed_originals.values() {
		let (text, count, _, _) =
			apply_filtered_fix_passes(path, original, false, false, &Arc::default())?;

		transaction.rewrite(path, &text)?;

		applied += count;
	}

	let (stdout, _) = semantic::collect_compiler_error_files_with_output(
		&file_fixes.changed_files,
		cargo_options,
		progress,
	)?;
	let recovered = semantic::semantic_check_succeeded(&stdout) == Some(true);

	if recovered {
		file_fixes.total_applied = applied;

		eprintln!(
			"Retained {applied} non-binding fixes after restoring failed binding rewrites; remaining violations are still reported."
		);
	}

	Ok(recovered)
}

fn run_fix_round(
	scopes: &[&FixRoundScope],
	checked: &Scan,
	cargo_options: &CargoOptions,
	verbose: bool,
	progress: bool,
	transaction: &mut EditTransaction,
) -> Result<usize> {
	let scope_label = fix_scope_label(cargo_options);
	let mut collected = CollectedFileFixes::default();
	let mut changed_scopes = 0;

	// Name resolution and edit planning stay local to each Cargo package.
	for (files, options) in scopes {
		let plan = collect_file_fixes(files, checked, &fix_scope_label(options), progress)?;

		if !plan.changed_files.is_empty() {
			changed_scopes += 1;

			collected.changed_files.extend(plan.changed_files);

			collected.total_applied += plan.total_applied;

			collected.outcomes.extend(plan.outcomes);
		}
	}

	if changed_scopes == 0 {
		return Ok(0);
	}

	let baseline_error_files = validate_pre_edit_semantic_baseline(
		&collected.changed_files,
		cargo_options,
		&scope_label,
		progress,
	)?;
	let mut file_fixes = apply_collected_file_fixes(collected, transaction)?;

	if progress {
		eprintln!("vstyle tune: [{scope_label}] validating the edited files.");
	}

	let post_check = semantic::collect_compiler_error_files_with_output(
		&file_fixes.changed_files,
		cargo_options,
		progress,
	)?;

	if semantic::semantic_check_succeeded(&post_check.0) != Some(true) {
		if changed_scopes > 1 {
			// Compiler errors may appear in consumers. Bisect the failed batch
			// so recovery cannot discard a valid rewrite from an unrelated package.
			for (path, original) in file_fixes.changed_originals.values() {
				transaction.rewrite(path, original)?;
			}

			let mut result = 0;
			let (left, right) = scopes.split_at(scopes.len() / 2);

			for group in [left, right] {
				result +=
					run_fix_round(group, checked, cargo_options, verbose, progress, transaction)?;
			}

			return Ok(result);
		}

		recover_semantic_errors(
			post_check,
			&mut file_fixes,
			cargo_options,
			&baseline_error_files,
			verbose,
			progress,
			transaction,
		)?;
	}

	let net_changed_files = file_fixes
		.changed_originals
		.values()
		.filter(|(path, before)| transaction.has_changed_since(path, before))
		.map(|(path, _)| path.clone())
		.collect::<Vec<_>>();

	// Count this round as no-op when all edits are eventually rolled back.
	if file_fixes.total_applied > 0 && net_changed_files.is_empty() {
		return Ok(0);
	}
	if progress {
		eprintln!(
			"vstyle tune: [{scope_label}] applied {} fix(es) this round across {} net changed file(s).",
			file_fixes.total_applied,
			net_changed_files.len(),
		);
	}

	Ok(file_fixes.total_applied)
}

fn collect_file_fixes(
	files: &[PathBuf],
	checked: &Scan,
	scope_label: &str,
	progress: bool,
) -> Result<CollectedFileFixes> {
	let collect_started = Instant::now();
	let modules = Arc::default();
	let has_alias = files.iter().any(|file| checked.alias_files.contains(file));
	let type_alias_plan = if has_alias {
		types::TypeAliasRenamePlan::collect(files, &modules)?
	} else {
		types::TypeAliasRenamePlan::default()
	};
	let candidates: Vec<_> = files
		.iter()
		.filter(|file| has_alias || checked.fixable_files.contains(*file))
		.cloned()
		.collect();
	let outcomes_all =
		collect_fix_outcomes(&candidates, &type_alias_plan, scope_label, progress, &modules)?;
	let changed_files = changed_file_paths(&outcomes_all);
	let total_applied = outcomes_all.iter().map(|outcome| outcome.applied_count).sum::<usize>();

	if progress {
		eprintln!(
			"vstyle tune: [{scope_label}] collected {} fix(es) across {} changed file(s) ({}).",
			total_applied,
			changed_files.len(),
			format_duration(collect_started.elapsed()),
		);
	}

	Ok(CollectedFileFixes { outcomes: outcomes_all, changed_files, total_applied })
}

fn apply_collected_file_fixes(
	collected: CollectedFileFixes,
	transaction: &mut EditTransaction,
) -> Result<FileFixApplication> {
	let mut application = FileFixApplication {
		changed_files: collected.changed_files,
		total_applied: collected.total_applied,
		import_fallbacks: BTreeMap::new(),
		changed_originals: BTreeMap::new(),
		let_mut_reorder_files: BTreeSet::new(),
		type_alias_rename_files: BTreeSet::new(),
	};

	for outcome in collected.outcomes {
		apply_file_fix_outcome(outcome, &mut application, transaction)?;
	}

	Ok(application)
}

fn apply_file_fix_outcome(
	outcome: FileFixOutcome,
	application: &mut FileFixApplication,
	transaction: &mut EditTransaction,
) -> Result<()> {
	if let (Some(text), Some(original_text)) = (outcome.rewritten_text, outcome.original_text) {
		transaction.write(&outcome.path, &original_text, &text)?;
		application
			.changed_originals
			.insert(shared::normalize_path(&outcome.path), (outcome.path.clone(), original_text));
	}
	if let Some(source_text) = outcome.import_fallback_source_text {
		let normalized = shared::normalize_path(&outcome.path);

		application
			.import_fallbacks
			.insert(normalized, ImportFallbackPlan { path: outcome.path.clone(), source_text });
	}

	if outcome.had_let_mut_reorder_edits {
		application.let_mut_reorder_files.insert(shared::normalize_path(&outcome.path));
	}
	if outcome.had_type_alias_rename_edits {
		application.type_alias_rename_files.insert(shared::normalize_path(&outcome.path));
	}

	Ok(())
}

fn fix_scope_label(cargo_options: &CargoOptions) -> String {
	if !cargo_options.packages.is_empty() {
		return cargo_options.packages.join(",");
	}

	if cargo_options.workspace {
		return "workspace".to_owned();
	}

	"default".to_owned()
}

fn apply_post_semantic_cleanup(
	files: &[PathBuf],
	semantic_phase_start_snapshot: &BTreeMap<PathBuf, String>,
	import_fallbacks: &mut BTreeMap<PathBuf, ImportFallbackPlan>,
	changed_originals: &mut BTreeMap<PathBuf, (PathBuf, String)>,
	let_mut_reorder_files: &mut BTreeSet<PathBuf>,
	transaction: &mut EditTransaction,
) -> Result<usize> {
	let mut applied_total = 0_usize;

	for path in files {
		let Some(before_semantic) = semantic_phase_start_snapshot.get(path) else {
			continue;
		};
		let Ok(after_semantic) = fs::read_to_string(path) else {
			continue;
		};

		if after_semantic == *before_semantic {
			continue;
		}

		let normalized = shared::normalize_path(path);

		changed_originals
			.entry(normalized.clone())
			.or_insert_with(|| (path.clone(), before_semantic.clone()));

		let (rewritten, applied, had_import_shortening_edits, had_let_mut_reorder_edits) =
			apply_fix_passes(path, &after_semantic, true)?;

		if rewritten == after_semantic || applied == 0 {
			continue;
		}

		transaction.write(path, &after_semantic, &rewritten)?;

		applied_total += applied;

		if had_import_shortening_edits {
			import_fallbacks.insert(
				normalized.clone(),
				ImportFallbackPlan { path: path.clone(), source_text: after_semantic.clone() },
			);
		}
		if had_let_mut_reorder_edits {
			let_mut_reorder_files.insert(normalized);
		}
	}

	Ok(applied_total)
}

fn collect_file_snapshots(files: &[PathBuf]) -> BTreeMap<PathBuf, String> {
	let mut snapshots = BTreeMap::new();

	for path in files {
		if let Ok(text) = fs::read_to_string(path) {
			snapshots.insert(path.clone(), text);
		}
	}

	snapshots
}

fn handle_semantic_validation_fallbacks(
	ctx: SemanticValidationFallbacks<'_>,
	transaction: &mut EditTransaction,
) -> Result<()> {
	if ctx.import_fallbacks.is_empty() && ctx.changed_originals.is_empty() {
		return Ok(());
	}

	let computed_post_error_files;
	let post_error_files = if let Some(post_error_files) = ctx.post_error_files {
		post_error_files
	} else {
		computed_post_error_files = semantic::collect_compiler_error_files(
			ctx.files,
			ctx.semantic_cargo_options,
			ctx.progress,
		)?;

		&computed_post_error_files
	};
	let new_errors =
		post_error_files.difference(ctx.baseline_error_files).cloned().collect::<Vec<_>>();
	let mut handled = BTreeSet::<PathBuf>::new();

	if !ctx.type_alias_rename_files.is_empty()
		&& new_errors.iter().any(|path| ctx.type_alias_rename_files.contains(path))
	{
		for normalized in ctx.type_alias_rename_files.iter() {
			if let Some((path, original_text)) = ctx.changed_originals.get(normalized) {
				transaction.rewrite(path, original_text)?;
				handled.insert(normalized.clone());

				eprintln!(
					"Skipped RUST-STYLE-TYPE-001 rename in {} due to failed semantic validation.",
					path.display()
				);
			}
		}
	}

	for normalized in post_error_files.difference(ctx.baseline_error_files) {
		if handled.contains(normalized) {
			continue;
		}

		if let Some((path, original_text)) = ctx.changed_originals.get(normalized)
			&& ctx.let_mut_reorder_files.contains(normalized)
		{
			transaction.rewrite(path, original_text)?;
			handled.insert(normalized.clone());

			eprintln!(
				"Skipped RUST-STYLE-LET-001 reorder in {} due to failed semantic validation.",
				path.display()
			);

			continue;
		}
		if let Some(import_fallback) = ctx.import_fallbacks.get(normalized) {
			let fallback =
				compute_import_fallback(&import_fallback.path, &import_fallback.source_text)?;
			let current_text = fs::read_to_string(&import_fallback.path).unwrap_or_default();

			if fallback == current_text {
				continue;
			}

			transaction.rewrite(&import_fallback.path, &fallback)?;
			handled.insert(normalized.clone());

			if ctx.verbose {
				eprintln!(
					"Applied import-shortening fallback in {} due to failed semantic validation.",
					import_fallback.path.display()
				);
			}
		}
	}
	for normalized in post_error_files.difference(ctx.baseline_error_files) {
		if handled.contains(normalized) {
			continue;
		}

		if let Some((path, original_text)) = ctx.changed_originals.get(normalized) {
			transaction.rewrite(path, original_text)?;

			if ctx.verbose {
				eprintln!("Reverted {} due to failed semantic validation.", path.display());
			}
			if ctx.let_mut_reorder_files.contains(normalized) {
				eprintln!(
					"Skipped RUST-STYLE-LET-001 reorder in {} due to failed semantic validation.",
					path.display()
				);
			}
		}
	}

	Ok(())
}

fn collect_fix_outcomes(
	files: &[PathBuf],
	type_alias_plan: &types::TypeAliasRenamePlan,
	scope_label: &str,
	progress: bool,
	modules: &Arc<ModuleIndex>,
) -> Result<Vec<FileFixOutcome>> {
	let batch_count = files.len().div_ceil(FILE_BATCH_SIZE);
	let mut outcomes_all = Vec::<FileFixOutcome>::new();
	let mut processed = 0_usize;

	for (batch_idx, batch) in files.chunks(FILE_BATCH_SIZE).enumerate() {
		let batch_started = Instant::now();
		let outcomes = batch
			.par_iter()
			.map(|file| -> Result<FileFixOutcome> {
				let original_text = fs::read_to_string(file)
					.map_err(|err| eyre::eyre!("Cannot read {}: {err}.", file.display()))?;
				let (base_text, type_alias_applied, had_type_alias_rename_edits) =
					type_alias_plan.apply(file, &original_text)?;
				let (text, pass_applied, had_import_shortening_edits, had_let_mut_reorder_edits) =
					apply_filtered_fix_passes(file, &base_text, true, true, modules)?;
				let did_change = text != original_text;
				let applied_count = if did_change { type_alias_applied + pass_applied } else { 0 };
				let import_fallback_source_text =
					(had_import_shortening_edits && did_change).then_some(base_text);

				Ok(FileFixOutcome {
					path: file.clone(),
					original_text: if did_change { Some(original_text) } else { None },
					rewritten_text: if did_change { Some(text) } else { None },
					import_fallback_source_text,
					had_let_mut_reorder_edits,
					had_type_alias_rename_edits,
					applied_count,
				})
			})
			.collect::<Vec<_>>();
		let mut batch_applied = 0_usize;
		let mut batch_changed = 0_usize;

		for outcome in outcomes {
			let outcome = outcome?;

			batch_applied += outcome.applied_count;

			if outcome.rewritten_text.is_some() {
				batch_changed += 1;
			}

			outcomes_all.push(outcome);
		}

		processed += batch.len();

		if progress && batch_count > 1 {
			eprintln!(
				"vstyle tune: [{scope_label}] fix scan batch {}/{} checked {}/{} file(s), changed {}, found {} fix(es) ({}).",
				batch_idx + 1,
				batch_count,
				processed,
				files.len(),
				batch_changed,
				batch_applied,
				format_duration(batch_started.elapsed()),
			);
		}
	}

	Ok(outcomes_all)
}

fn changed_file_paths(outcomes: &[FileFixOutcome]) -> Vec<PathBuf> {
	outcomes
		.iter()
		.filter(|outcome| outcome.rewritten_text.is_some())
		.map(|outcome| outcome.path.clone())
		.collect::<Vec<_>>()
}

fn apply_fix_passes(
	path: &Path,
	initial_text: &str,
	with_import_shortening: bool,
) -> Result<(String, usize, bool, bool)> {
	apply_filtered_fix_passes(path, initial_text, with_import_shortening, true, &Arc::default())
}

fn apply_filtered_fix_passes(
	path: &Path,
	initial_text: &str,
	with_import_shortening: bool,
	with_binding_rewrites: bool,
	modules: &Arc<ModuleIndex>,
) -> Result<(String, usize, bool, bool)> {
	let mut text = initial_text.to_owned();
	let mut pass = 0_usize;
	let mut applied_count = 0_usize;
	let mut had_import_shortening_edits = false;
	let mut had_let_mut_reorder_edits = false;

	while pass < MAX_FIX_PASSES {
		pass += 1;

		let Some(mut ctx) = shared::read_file_context_from_text(path, mem::take(&mut text))? else {
			break;
		};

		ctx.modules = Arc::clone(modules);

		let (_violations, mut edits) = rules::collect_filtered_violations(
			&ctx,
			true,
			with_import_shortening,
			with_binding_rewrites,
		);
		let mut current_text = ctx.text;

		if !with_binding_rewrites {
			edits.retain(|edit| {
				!edit.rule.starts_with("RUST-STYLE-IMPORT-")
					&& !matches!(edit.rule, "RUST-STYLE-LET-001" | "RUST-STYLE-READ-002")
			});
		}
		if with_import_shortening {
			if edits.iter().any(|edit| is_import_shortening_rule(edit.rule)) {
				had_import_shortening_edits = true;
			}
		} else {
			edits.retain(|edit| !is_import_shortening_rule(edit.rule));
		}
		if edits.iter().any(|edit| edit.rule == "RUST-STYLE-LET-001") {
			had_let_mut_reorder_edits = true;
		}
		if edits.is_empty() {
			text = current_text;

			break;
		}

		let applied = fixes::apply_edits(&mut current_text, edits)?;

		if applied == 0 {
			text = current_text;

			break;
		}

		applied_count += applied;
		text = current_text;
	}

	Ok((text, applied_count, had_import_shortening_edits, had_let_mut_reorder_edits))
}

fn compute_import_fallback(path: &Path, source_text: &str) -> Result<String> {
	let (fallback, _applied_count, _had_import_shortening_edits, _had_let_mut_reorder_edits) =
		apply_fix_passes(path, source_text, false)?;

	Ok(fallback)
}

fn collect_check_outcomes(files: &[PathBuf]) -> Result<Vec<FileCheckOutcome>> {
	let modules = Arc::default();

	files
		.par_iter()
		.map(|file| -> Result<FileCheckOutcome> {
			let violations = if workspace::is_swift_file(file) {
				swift::collect_violations_from_file(file)?
			} else if let Some(mut ctx) = shared::read_file_context(file)? {
				ctx.modules = Arc::clone(&modules);

				let (found, _edits) = rules::collect_violations(&ctx, false);

				found
			} else {
				Vec::new()
			};

			Ok(FileCheckOutcome { path: file.clone(), violations })
		})
		.collect()
}

fn is_import_shortening_rule(rule: &str) -> bool {
	matches!(rule, "RUST-STYLE-IMPORT-008" | "RUST-STYLE-IMPORT-009")
}

#[cfg(test)]
fn violation_signature(violation: &Violation) -> (usize, &'static str, &str, bool) {
	(violation.line, violation.rule, violation.message.as_str(), violation.fixable)
}

#[cfg(test)]
#[path = "tests/aliases.rs"]
mod aliases_tests;
#[cfg(test)]
#[path = "tests/derives.rs"]
mod derives_tests;
#[cfg(test)]
#[path = "tests/groups.rs"]
mod groups_tests;
#[cfg(test)]
#[path = "tests/interactions.rs"]
mod interactions_tests;
#[cfg(test)]
#[path = "tests/layout.rs"]
mod layout_tests;
#[cfg(test)]
#[path = "tests/qualification.rs"]
mod qualification_tests;
#[cfg(test)]
#[path = "tests/rules.rs"]
mod rules_tests;
#[cfg(test)]
#[path = "tests/scopes.rs"]
mod scopes_tests;
#[cfg(test)]
#[path = "tests/shortening.rs"]
mod shortening_tests;
#[cfg(test)]
#[path = "tests/spacing.rs"]
mod spacing_tests;
#[cfg(test)]
#[path = "tests/workflow.rs"]
mod workflow_tests;
