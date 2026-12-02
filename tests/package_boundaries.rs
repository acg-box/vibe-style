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
