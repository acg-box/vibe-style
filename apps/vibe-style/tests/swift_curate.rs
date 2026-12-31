#![allow(missing_docs, unused_crate_dependencies)]

#[path = "support/fixture.rs"] mod fixture;

use std::{fs, path::Path, process::Command};

use fixture::Fixture;

fn create_temp_workspace_root() -> Fixture {
	let root = Fixture::new("swift-curate");

	fs::create_dir_all(root.join("crates/app/src")).expect("Create Rust package src.");
	fs::create_dir_all(root.join("Sources/App")).expect("Create Swift sources.");
	fs::create_dir_all(root.join("Tests")).expect("Create Swift tests.");
	fs::write(
		root.join("Cargo.toml"),
		r#"
[workspace]
members = ["crates/app"]
resolver = "2"
"#,
	)
	.expect("Write workspace manifest.");
	fs::write(
		root.join("crates/app/Cargo.toml"),
		r#"
[package]
name = "vstyle-swift-curate-fixture"
version = "0.1.0"
edition = "2021"
"#,
	)
	.expect("Write package manifest.");
	fs::write(root.join("crates/app/src/lib.rs"), "").expect("Write Rust lib.");
	fs::write(
		root.join(".gitignore"),
		"/target\n/Sources/App/Ignored.swift\n/Sources/App/IgnoredTracked.swift\n/Sources/App/忽略.swift\n",
	)
	.expect("Write gitignore.");

	root
}

fn write_swift_fixture(temp_dir: &Path) {
	let long_body = (0..121).map(|idx| format!("\tlet value{idx} = {idx}\n")).collect::<String>();
	let swift_source = format!(
		"import Foundation\n\
import struct Foundation.UUID\n\
typealias UserId = UUID\n\
\n\
func load() {{\n\
\tlet id = maybeId!\n\
\tlet forced = try! make()\n\
\tlet count = 10000\n\
}}\n\
\n\
func tooLong() {{\n\
{long_body}}}\n"
	);
	let swift_test_source = "\
func testForceAllowed() {
\tlet value = try! make()
\t_ = value
}
";

	fs::write(temp_dir.join("Sources/App/mod.swift"), swift_source).expect("write Swift source");
	fs::write(temp_dir.join("Sources/App/Untracked.swift"), "let value = missing!\n")
		.expect("write untracked Swift source");
	fs::write(temp_dir.join("Sources/App/Ignored.swift"), "let value = ignored!\n")
		.expect("write ignored Swift source");
	fs::write(temp_dir.join("Sources/App/IgnoredTracked.swift"), "let value = trackedIgnored!\n")
		.expect("write tracked ignored Swift source");
	fs::write(temp_dir.join("Sources/App/忽略.swift"), "let value = ignoredUnicode!\n")
		.expect("Write ignored Unicode source.");
	fs::write(temp_dir.join("Tests/AppTests.swift"), swift_test_source)
		.expect("write Swift test source");
}

fn initialize_git_fixture(temp_dir: &Path) {
	let status =
		Command::new("git").current_dir(temp_dir).args(["init"]).output().expect("git init");

	assert!(
		status.status.success(),
		"expected git init to succeed, stderr: {}",
		String::from_utf8_lossy(&status.stderr)
	);

	let status = Command::new("git")
		.current_dir(temp_dir)
		.args([
			"add",
			"-f",
			"Cargo.toml",
			"crates/app/Cargo.toml",
			"crates/app/src/lib.rs",
			"Sources/App/IgnoredTracked.swift",
			"Sources/App/mod.swift",
			"Tests/AppTests.swift",
		])
		.output()
		.expect("git add");

	assert!(
		status.status.success(),
		"expected git add to succeed, stderr: {}",
		String::from_utf8_lossy(&status.stderr)
	);
}

fn assert_curate_requires_explicit_language(temp_dir: &Path) {
	let output = Command::new(env!("CARGO_BIN_EXE_vstyle"))
		.current_dir(temp_dir)
		.args(["curate", "--workspace"])
		.output()
		.expect("run vstyle");

	assert!(!output.status.success(), "curate without an explicit language should fail");

	let stderr = String::from_utf8_lossy(&output.stderr);

	assert!(stderr.contains("--language"), "expected missing language diagnostic:\n{stderr}");
}

fn assert_rust_curate_ignores_swift(temp_dir: &Path) {
	let output = Command::new(env!("CARGO_BIN_EXE_vstyle"))
		.current_dir(temp_dir)
		.args(["curate", "--language", "rust", "--workspace"])
		.output()
		.expect("run vstyle");

	assert!(
		output.status.success(),
		"explicit Rust curate should ignore Swift violations, stderr: {}",
		String::from_utf8_lossy(&output.stderr)
	);

	let stdout = String::from_utf8_lossy(&output.stdout);

	assert!(
		!stdout.contains("Sources/App/mod.swift"),
		"explicit Rust curate should not scan Swift files:\n{stdout}"
	);
}

fn assert_swift_curate_reports_expected_violations(temp_dir: &Path) {
	let output = Command::new(env!("CARGO_BIN_EXE_vstyle"))
		.current_dir(temp_dir)
		.args(["curate", "--language", "swift", "--workspace"])
		.output()
		.expect("run vstyle");

	assert!(!output.status.success(), "curate should fail when Swift violations are reported");

	let stdout = String::from_utf8_lossy(&output.stdout);

	for rule in [
		"SWIFT-STYLE-FILE-001",
		"SWIFT-STYLE-IMPORT-004",
		"SWIFT-STYLE-TYPE-001",
		"SWIFT-STYLE-RUNTIME-002",
		"SWIFT-STYLE-RUNTIME-004",
		"SWIFT-STYLE-NUM-002",
		"SWIFT-STYLE-READ-002",
	] {
		assert!(stdout.contains(rule), "expected {rule} in vstyle output:\n{stdout}");
	}

	assert!(
		!stdout.contains("Tests/AppTests.swift:2:1: [SWIFT-STYLE-RUNTIME-004]"),
		"Swift test files should not report force operators:\n{stdout}"
	);
	assert!(
		stdout.contains("Untracked.swift"),
		"non-ignored Swift files should be scanned regardless of tracking state"
	);
	assert!(!stdout.contains("Ignored.swift"), "git-ignored Swift files should not be scanned");
	assert!(!stdout.contains("忽略.swift"), "Ignored Unicode paths must not be scanned:\n{stdout}");
	assert!(
		!stdout.contains("IgnoredTracked.swift"),
		"git-ignored Swift files should not be scanned even when tracked"
	);
}

#[test]
fn curate_reports_swift_workspace_violations_from_non_ignored_files() {
	let temp_dir = create_temp_workspace_root();

	write_swift_fixture(&temp_dir);
	initialize_git_fixture(&temp_dir);
	assert_curate_requires_explicit_language(&temp_dir);
	assert_rust_curate_ignores_swift(&temp_dir);
	assert_swift_curate_reports_expected_violations(&temp_dir);
}

#[test]
fn swiftpm_package_runs_without_cargo_or_git() {
	let root = Fixture::new("swiftpm");
	let source = root.join("Sources/App");

	fs::create_dir_all(&source).expect("Create Swift sources.");
	fs::create_dir_all(root.join(".build")).expect("Create build directory.");
	fs::write(root.join("Package.swift"), "// swift-tools-version: 6.0\nimport PackageDescription\nlet package = Package(name: \"App\", targets: [.target(name: \"App\")])\n").expect("Write package manifest.");
	fs::write(source.join("Count.swift"), "let count = 12345\n").expect("Write Swift source.");
	fs::write(root.join(".gitignore"), "Ignored.swift\n").expect("Write ignore rule.");
	fs::write(source.join("Ignored.swift"), "let count = 12345\n").expect("Write ignored source.");
	fs::write(root.join(".build/Generated.swift"), "let count = 12345\n")
		.expect("Write generated source.");

	for (dir, selector) in [(root.as_ref(), Some("--workspace")), (source.as_path(), None)] {
		let result = Command::new(env!("CARGO_BIN_EXE_vstyle"))
			.current_dir(dir)
			.args(["curate", "--language", "swift"])
			.args(selector)
			.output()
			.expect("Check SwiftPM package.");
		let stdout = String::from_utf8_lossy(&result.stdout);

		assert_eq!(result.status.code(), Some(1), "{stdout}");
		assert!(stdout.contains("Count.swift:1:1: [SWIFT-STYLE-NUM-002]"), "{stdout}");
		assert_eq!(stdout.matches("SWIFT-STYLE-NUM-002").count(), 1);
		assert!(stdout.contains("Checked 2 file(s)"), "{stdout}");
	}
}

#[test]
fn swift_tune_groups_only_numeric_tokens_in_one_run() {
	let root = Fixture::new("swift-tune");

	fs::write(root.join("Package.swift"), "import PackageDescription\n")
		.expect("Write Swift manifest.");

	let input = r##"let original = #"value 12345 \#(12345)"#
// vstyle:off SWIFT-STYLE-NUM-002
let kept = 12345
// vstyle:on SWIFT-STYLE-NUM-002
let range = 12345...67890
let decimal = 12345.67890
let exponent = 1e12345
let hex = 0x12345
#if swift(>=5.12345)
@available(iOS 12345, *)
func supported() { if #available(iOS 12345, *) {} }
#endif
let check = value!
"##;
	let file = root.join("Values.swift");

	fs::write(&file, input).expect("Write Swift source.");

	for expected in [4, 0] {
		let run = Command::new(env!("CARGO_BIN_EXE_vstyle"))
			.current_dir(&root)
			.args(["tune", "--language", "swift", "--workspace", "--strict"])
			.output()
			.expect("Tune Swift.");
		let stdout = String::from_utf8_lossy(&run.stdout);

		assert_eq!(run.status.code(), Some(1), "{stdout}");
		assert!(stdout.contains(&format!("Applied {expected} fix(es)")), "{stdout}");
		assert!(stdout.contains("SWIFT-STYLE-RUNTIME-002"), "{stdout}");
		assert!(!stdout.contains("SWIFT-STYLE-NUM-002"), "{stdout}");

		let output = fs::read_to_string(&file).expect("Read rewritten Swift.");

		assert_eq!(
			output,
			input
				.replace(r"\#(12345)", r"\#(12_345)")
				.replace("12345...67890", "12_345...67_890")
				.replace("12345.67890", "12_345.67890")
		);
	}
}
