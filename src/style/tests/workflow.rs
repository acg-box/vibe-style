use std::{
	collections::BTreeSet,
	env, fs, process, slice,
	time::{SystemTime, UNIX_EPOCH},
};

use crate::style::{
	shared::{CargoOptions, StyleLanguage},
	types::TypeAliasRenamePlan,
	workspace,
};

#[test]
fn collect_fix_outcomes_stores_lazy_import_fallback_source_text() {
	let nanos = SystemTime::now().duration_since(UNIX_EPOCH).expect("current timestamp").as_nanos();
	let path = env::temp_dir().join(format!("vstyle-lazy-fallback-{}-{}.rs", process::id(), nanos));
	let original = "use std::fmt::Result;\n\nfn parse() -> std::fmt::Result<()> {\n\tOk(())\n}\n";

	fs::write(&path, original).expect("seed temp file");

	let outcomes = super::collect_fix_outcomes(
		slice::from_ref(&path),
		&TypeAliasRenamePlan::default(),
		"test",
		false,
		&Default::default(),
	)
	.expect("collect fix outcomes");
	let outcome = outcomes.first().expect("one outcome");

	assert!(outcome.rewritten_text.is_some());
	assert_eq!(outcome.import_fallback_source_text.as_deref(), Some(original));

	let fallback = super::compute_import_fallback(
		&path,
		outcome.import_fallback_source_text.as_deref().expect("fallback source"),
	)
	.expect("compute fallback");

	assert_eq!(fallback, original);

	let _ = fs::remove_file(&path);
}

#[test]
fn resolve_fix_round_scopes_workspace_splits_to_package_scopes() {
	let cargo_options = CargoOptions { workspace: true, ..CargoOptions::new(StyleLanguage::Rust) };
	let workspace_files =
		workspace::resolve_files(&cargo_options).expect("resolve workspace files");
	let scopes = super::resolve_fix_round_scopes(&cargo_options).expect("resolve fix scopes");
	let scoped_files =
		scopes.iter().flat_map(|(files, _options)| files.iter().cloned()).collect::<BTreeSet<_>>();
	let workspace_files = workspace_files.into_iter().collect::<BTreeSet<_>>();

	assert!(!scopes.is_empty());
	assert!(scopes.iter().all(|(files, options)| !files.is_empty() && !options.workspace));
	assert!(scopes.iter().all(|(_, options)| !options.packages.is_empty()));
	assert_eq!(scoped_files, workspace_files);
}
