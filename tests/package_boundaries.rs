#![allow(missing_docs, unused_crate_dependencies)]

#[path = "support/fixture.rs"] mod fixture;

use std::{
	fs,
	path::Path,
	process::{Command, Output},
};

use fixture::Fixture;

#[test]
fn selecting_parent_keeps_nested_member_untouched() {
	let root = nested_workspace();
	let parent = "pub fn parent() -> usize { 12345 }\n";
	let child = "pub fn child() -> usize { 56789 }\n";

	fs::write(root.join("src/lib.rs"), parent).expect("Write parent.");
	fs::write(root.join("child/src/lib.rs"), child).expect("Write child.");

	let result = tune(&root, &["-p", "parent"]);

	assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
	assert!(fs::read_to_string(root.join("src/lib.rs")).expect("Read parent.").contains("12_345"));
	assert_eq!(fs::read_to_string(root.join("child/src/lib.rs")).expect("Read child."), child);
}

#[test]
fn keep_alive_import_uses_only_visible_sources_in_its_own_package() {
	let root = nested_workspace();
	let usage = "pub fn value() { external_dep::value(); }\n";

	fs::write(root.join("src/lib.rs"), "use external_dep as _;\n")
		.expect("Write keep-alive import.");
	fs::write(root.join("child/src/lib.rs"), usage).expect("Write nested use.");
	fs::write(root.join(".gitignore"), "/ignored.rs\n/target\n").expect("Ignore generated source.");
	fs::write(root.join("ignored.rs"), usage).expect("Write ignored use.");

	let curate = || {
		Command::new(env!("CARGO_BIN_EXE_vstyle"))
			.current_dir(&root)
			.args(["curate", "--language", "rust", "-p", "parent"])
			.output()
			.expect("Check parent package.")
	};
	let result = curate();

	assert!(!result.status.success());
	assert!(String::from_utf8_lossy(&result.stdout).contains("RUST-STYLE-IMPORT-012"));

	fs::write(root.join("src/visible.rs"), usage).expect("Write visible use.");

	let result = curate();

	assert!(!String::from_utf8_lossy(&result.stdout).contains("RUST-STYLE-IMPORT-012"));
	assert!(String::from_utf8_lossy(&result.stdout).contains("Checked 2 file(s)"));
}

#[test]
fn workspace_tune_preserves_public_library_alias_for_consumers() {
	let root = nested_workspace();
	let parent = "pub type MyError = std::io::Error;\n";
	let child = "use parent::MyError;\n\npub fn consume(_: MyError) {}\n";

	fs::write(root.join("src/lib.rs"), parent).expect("Write provider.");
	fs::write(root.join("child/src/lib.rs"), child).expect("Write consumer.");

	let result = tune(&root, &["--workspace"]);

	assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
	assert!(
		fs::read_to_string(root.join("src/lib.rs"))
			.expect("Read provider.")
			.contains("pub type MyError =")
	);
	assert!(String::from_utf8_lossy(&result.stdout).contains("require manual fixes"));
	assert!(
		Command::new("cargo")
			.current_dir(&root)
			.args(["check", "--workspace", "--all-targets"])
			.output()
			.expect("Compile consumers.")
			.status
			.success()
	);
}

#[test]
fn workspace_validation_checks_members_without_edits_and_preserves_editor_changes() {
	let root = nested_workspace();
	let parent = "pub fn value() -> usize { 12345 }\n";
	let note = root.join("src/note.rs");

	fs::write(root.join("src/lib.rs"), parent).expect("Write provider.");
	fs::write(&note, "// Original note.\n").expect("Write original note.");
	fs::write(root.join("child/src/lib.rs"), "pub fn invalid(_: Missing) {}\n")
		.expect("Write consumer.");
	// A build script stands in for a second writer while the baseline check runs.
	fs::write(
		root.join("child/build.rs"),
		r#"fn main() { std::fs::write("../src/note.rs", "// Saved during validation.\n").unwrap(); }"#,
	)
	.expect("Write fixture build script.");

	let result = tune(&root, &["--workspace"]);

	assert!(!result.status.success());
	assert!(
		String::from_utf8_lossy(&result.stderr).contains("pre-edit semantic validation failed")
	);
	assert_eq!(fs::read_to_string(root.join("src/lib.rs")).expect("Read provider."), parent);
	assert_eq!(
		fs::read_to_string(note).expect("Read editor save."),
		"// Saved during validation.\n"
	);
}

#[test]
fn workspace_tune_validates_edits_in_two_packages_together() {
	let root = nested_workspace();
	let source = "pub fn number() -> u32 { 12345 }\n";
	let paths = [root.join("src/lib.rs"), root.join("child/src/lib.rs")];

	for path in &paths {
		fs::write(path, source).expect("Write numeric fixture.");
	}

	let result = tune(&root, &["--workspace"]);
	let stderr = String::from_utf8_lossy(&result.stderr);

	assert!(result.status.success(), "{stderr}");
	assert_eq!(stderr.matches("validating the pre-edit semantic baseline").count(), 1);
	assert_eq!(stderr.matches("validating the edited files").count(), 1);

	for path in &paths {
		assert!(fs::read_to_string(path).expect("Read tuned file.").contains("12_345"));
	}
}

#[test]
fn workspace_recovery_preserves_valid_binding_edits_in_another_package() {
	let root = nested_workspace();
	let source = "pub fn make_error() {\n    let value = 12345;\n    let _error = std::io::Error::other(value.to_string());\n}\n";

	fs::write(root.join("src/lib.rs"), source).expect("Write parent source.");
	fs::write(root.join("child/src/lib.rs"), source).expect("Write child source.");
	fs::write(
		root.join("child/build.rs"),
		r#"fn main() {
		println!("cargo:rerun-if-changed=src/lib.rs");
		let text = std::fs::read_to_string("src/lib.rs").expect("Read fixture.");
		assert!(!text.contains("use "), "reject import in this member");
	}"#,
	)
	.expect("Write build script.");

	let result = tune(&root, &["--workspace"]);

	assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));

	let parent = fs::read_to_string(root.join("src/lib.rs")).expect("Read parent.");
	let child = fs::read_to_string(root.join("child/src/lib.rs")).expect("Read child.");

	assert!(parent.contains("use ") && !parent.contains("std::io::Error::other"), "{parent}");
	assert!(child.contains("std::io::Error::other"), "{child}");
	assert!(parent.contains("12_345") && child.contains("12_345"));
}

#[test]
fn both_entry_points_report_the_same_rules() {
	let direct =
		Command::new(env!("CARGO_BIN_EXE_vstyle")).arg("coverage").output().expect("Run vstyle.");
	let plugin = Command::new(env!("CARGO_BIN_EXE_cargo-vstyle"))
		.args(["vstyle", "coverage"])
		.output()
		.expect("Run Cargo subcommand.");

	assert!(direct.status.success() && plugin.status.success());
	assert_eq!(direct.stdout, plugin.stdout);
	assert!(String::from_utf8_lossy(&plugin.stdout).contains("RUST-STYLE-TYPE-001"));
}

fn nested_workspace() -> Fixture {
	let root = Fixture::new("nested-workspace");

	fs::create_dir_all(root.join("src")).expect("Create parent sources.");
	fs::create_dir_all(root.join("child/src")).expect("Create child sources.");
	fs::write(root.join(".gitignore"), "/target\n").expect("Write ignore rules.");
	fs::write(
		root.join("Cargo.toml"),
		"[package]\nname='parent'\nversion='0.1.0'\nedition='2021'\n[workspace]\nmembers=['child']\n",
	)
	.expect("Write parent manifest.");
	fs::write(
		root.join("child/Cargo.toml"),
		"[package]\nname='child'\nversion='0.1.0'\nedition='2021'\n[dependencies]\nparent={path='..'}\n",
	)
	.expect("Write child manifest.");

	assert!(
		Command::new("git")
			.current_dir(&root)
			.args(["init", "--quiet"])
			.status()
			.expect("Initialize repository.")
			.success()
	);

	root
}

fn tune(root: &Path, selection: &[&str]) -> Output {
	Command::new(env!("CARGO_BIN_EXE_vstyle"))
		.current_dir(root)
		.args(["tune", "--language", "rust"])
		.args(selection)
		.output()
		.expect("Run tune.")
}
