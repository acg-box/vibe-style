#![allow(missing_docs, unused_crate_dependencies)]

#[path = "support/fixture.rs"] mod fixture;

use std::{fs, path::Path, process::Command};

use fixture::Fixture;

fn run(root: &Path, command: &str) -> (bool, String) {
	let output = Command::new(env!("CARGO_BIN_EXE_vstyle"))
		.current_dir(root)
		.args([command, "--language", "rust", "--workspace"])
		.output()
		.expect("Run vstyle.");

	(
		output.status.success(),
		format!(
			"{}{}",
			String::from_utf8_lossy(&output.stdout),
			String::from_utf8_lossy(&output.stderr)
		),
	)
}

#[test]
fn tune_resolves_callbacks_and_respects_scoped_rules_in_one_invocation() {
	let root = Fixture::new("callbacks");

	fs::create_dir(root.join("src")).expect("Create sources.");
	fs::write(
		root.join("Cargo.toml"),
		"[package]\nname = \"callbacks\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
	)
	.expect("Write manifest.");
	fs::write(root.join(".gitignore"), "/target\n").expect("Ignore build output.");

	assert!(
		Command::new("git")
			.args(["init", "-q"])
			.current_dir(&root)
			.status()
			.expect("Initialize fixture.")
			.success()
	);

	fs::write(root.join("src/conversions.rs"), "pub fn widen(n: u8) -> u16 { u16::from(n) }\n")
		.expect("Write conversion.");

	let file = root.join("src/lib.rs");
	let source = r#"mod conversions;

use crate::conversions::widen;

// vstyle:off RUST-STYLE-IMPORT-011
#[derive(Debug, Clone)]
pub struct Keep;
// vstyle:on RUST-STYLE-IMPORT-011
#[derive(Debug, Clone)]
pub struct Change;

pub fn bounded<T: Clone, U: Into<T>>(value: U, _: [u8; b'x' as usize]) -> T where T: Send {
	value.into()
}

pub fn result(value: Result<u8, u8>) -> Result<u8, u16> {
	value.map_err(widen)
}

pub fn local(widen: fn(u8) -> u16, value: u8) -> u16 { widen(value) }

// vstyle:off RUST-STYLE-NUM-002
pub fn keep() -> usize { 12345 }
// vstyle:on RUST-STYLE-NUM-002
pub fn change() -> usize { 12345 }

#[cfg(test)]
mod tests {}
#[cfg(all(test, target_os = "macos"))]
mod mac_tests {}
"#;

	fs::write(&file, source).expect("Write fixture.");

	let (_, findings) = run(&root, "curate");

	assert!(findings.contains("RUST-STYLE-IMPORT-004"), "{findings}");
	assert_eq!(findings.matches("RUST-STYLE-NUM-002").count(), 1, "{findings}");
	assert_eq!(findings.matches("RUST-STYLE-IMPORT-011").count(), 1, "{findings}");
	assert!(!findings.contains("RUST-STYLE-MOD-001"), "{findings}");

	let (ok, first) = run(&root, "tune");

	assert!(ok, "{first}");
	assert!(!first.contains("post-edit error"), "{first}");

	let rewritten = fs::read_to_string(&file).expect("Read tuned source.");

	assert!(rewritten.contains("map_err(crate::conversions::widen)"), "{rewritten}");
	assert!(rewritten.contains("where T: Clone, U: Into<T>, T: Send"), "{rewritten}");
	assert!(rewritten.contains("{ widen(value) }"), "{rewritten}");
	assert!(rewritten.contains("keep() -> usize { 12345 }"), "{rewritten}");
	assert!(rewritten.contains("change() -> usize { 12_345 }"), "{rewritten}");
	assert!(rewritten.contains("#[derive(Debug, Clone)]\npub struct Keep;"), "{rewritten}");
	assert!(rewritten.contains("#[derive(Clone, Debug)]\npub struct Change;"), "{rewritten}");

	let (ok, report) = run(&root, "curate");

	assert!(ok, "{report}");

	let (ok, second) = run(&root, "tune");

	assert!(ok && second.contains("Applied 0 fix(es)"), "{second}");
	assert_eq!(fs::read_to_string(&file).expect("Read second run."), rewritten);
}

#[test]
fn tune_extracts_an_independent_dispatch_arm_and_preserves_behavior() {
	let root = Fixture::new("extract-arm");

	fs::create_dir(root.join("src")).expect("Create source directory.");
	fs::write(
		root.join("Cargo.toml"),
		"[package]\nname='dispatch'\nversion='0.1.0'\nedition='2024'\n",
	)
	.expect("Write manifest.");

	let cases =
		(0..105).map(|i| format!("            \"id{i}\" => Some({i}),\n")).collect::<String>();
	let steps = "                self.0 += 1;\n".repeat(20);
	let source = format!(
		"pub struct Counter(pub usize);\nimpl Counter {{\n    pub fn dispatch(&mut self, name: &str) -> Option<usize> {{\n        match name {{\n{cases}            \"increment\" => {{\n                if self.0 == 0 {{ return None; }}\n{steps}                Some(self.0)\n            }}\n            _ => None,\n        }}\n    }}\n}}\n#[test] fn retains_results() {{assert_eq!(Counter(0).dispatch(\"increment\"),None);assert_eq!(Counter(1).dispatch(\"increment\"),Some(21));assert_eq!(Counter(0).dispatch(\"id17\"),Some(17));}}\n"
	);
	let prefix = "    std::hint::black_box(1);\n".repeat(97);
	let step = "        std::hint::black_box(2);\n".repeat(32);
	let source = format!(
		"{source}\npub enum Choice {{ Run, Skip }}\npub fn choose(choice: Choice) -> u8 {{\n{prefix}    match choice {{\n        Choice::Run => {{\n{step}            9\n        }}\n        Choice::Skip => 0,\n    }}\n}}\npub fn compute(enabled: bool) -> Option<u8> {{\n{prefix}    if enabled {{\n{step}        Some(Some(7)?)\n    }} else {{ None }}\n}}\n#[test] fn checks_branches() {{assert_eq!(choose(Choice::Run),9);assert_eq!(choose(Choice::Skip),0);assert_eq!(compute(true),Some(7));assert_eq!(compute(false),None);}}\n"
	);
	let many = "            std::hint::black_box(3);\n".repeat(60);
	let source = format!(
		"{source}\npub fn multiple(key: &str) -> u8 {{\n    match key {{\n        \"a\" => {{\n{many}            1\n        }}\n        \"b\" => {{\n{many}            2\n        }}\n        \"c\" => {{\n{many}            3\n        }}\n        _ => 0,\n    }}\n}}\n#[test] fn checks_multiple() {{assert_eq!([multiple(\"a\"),multiple(\"b\"),multiple(\"c\")],[1,2,3]);}}\n"
	);

	fs::write(root.join("src/lib.rs"), source).expect("Write source.");

	assert!(
		Command::new("git")
			.current_dir(&root)
			.arg("init")
			.arg("--quiet")
			.status()
			.expect("Initialize repository.")
			.success()
	);

	let (ok, output) = run(&root, "tune");

	assert!(ok && !output.contains("[RUST-STYLE-READ-002]"), "{output}");

	let after = fs::read_to_string(root.join("src/lib.rs")).expect("Read rewritten source.");

	for helper in [
		"fn dispatch_increment(",
		"fn compute_enabled(",
		"fn choose_run(",
		"fn multiple_a(",
		"fn multiple_b(",
	] {
		assert!(after.contains(helper), "{after}");
	}

	assert!(
		Command::new("cargo")
			.current_dir(&root)
			.args(["test", "--quiet"])
			.status()
			.expect("Run fixture.")
			.success()
	);

	let (ok, output) = run(&root, "tune");

	assert!(ok && output.contains("Applied 0 fix(es)"), "{output}");
}

#[test]
fn tune_resolves_private_module_aliases_across_files_in_the_owning_target() {
	let root = Fixture::new("module-alias");

	fs::create_dir_all(root.join("src/owner")).expect("Create source directory.");
	fs::write(
		root.join("Cargo.toml"),
		"[package]\nname='alias_paths'\nversion='0.1.0'\nedition='2024'\n",
	)
	.expect("Write manifest.");
	fs::write(root.join("src/lib.rs"), "mod original { pub struct First; pub struct Second; pub const VALUE: u8 = 17; }\npub mod owner;\n").expect("Write library.");
	fs::write(root.join("src/owner.rs"), "use crate::original as short;\npub mod child;\n")
		.expect("Write owner.");
	fs::write(root.join("src/owner/child.rs"), "use super::short::{self, First, Second};\npub fn value(_: First, _: Second) -> u8 { short::VALUE + super::short::VALUE }\n#[test] fn check_value() { assert_eq!(value(First,Second), 34); }\n").expect("Write child.");
	fs::write(root.join("src/main.rs"), "mod owner { pub mod short {pub const VALUE: u8 = 91;} }\nfn main() { assert_eq!(crate::owner::short::VALUE, 91); }\n").expect("Write binary.");

	assert!(
		Command::new("git")
			.current_dir(&root)
			.args(["init", "-q"])
			.status()
			.expect("Initialize repository.")
			.success()
	);

	let (_, before) = run(&root, "curate");

	assert!(before.contains("Use the original module path"), "{before}");

	let (ok, report) = run(&root, "tune");

	assert!(ok && !report.contains("[RUST-STYLE-IMPORT-014]"), "{report}");

	let owner = fs::read_to_string(root.join("src/owner.rs")).expect("Read owner.");
	let child = fs::read_to_string(root.join("src/owner/child.rs")).expect("Read child.");
	let binary = fs::read_to_string(root.join("src/main.rs")).expect("Read binary.");

	assert!(!owner.contains(" as short"), "{owner}");
	assert!(!child.contains("short::") && child.contains("crate::original"), "{child}");
	assert!(binary.contains("crate::owner::short::VALUE"), "{binary}");
	assert!(
		Command::new("cargo")
			.current_dir(&root)
			.args(["test", "--quiet"])
			.status()
			.expect("Test targets.")
			.success()
	);

	let (ok, report) = run(&root, "tune");

	assert!(ok && report.contains("Applied 0 fix(es)"), "{report}");
}

#[test]
fn curate_keeps_conditional_public_ignored_and_shared_target_aliases() {
	let root = Fixture::new("ambiguous-alias");

	fs::create_dir_all(root.join("src")).expect("Create source directory.");
	fs::write(
		root.join("Cargo.toml"),
		"[package]\nname='ambiguous_paths'\nversion='0.1.0'\nedition='2024'\n",
	)
	.expect("Write manifest.");
	fs::write(root.join("src/lib.rs"), "pub mod real { pub const A: u8 = 1; }\n#[cfg(unix)] use crate::real as configured;\npub use crate::real as exported;\n// vstyle:off RUST-STYLE-IMPORT-014\nuse crate::real as kept;\n// vstyle:on RUST-STYLE-IMPORT-014\nuse crate::real as shared_name;\nmod child;\nmod shared;\n").expect("Write library.");
	fs::write(root.join("src/child.rs"), "#[cfg(unix)] fn first() -> u8 { crate::configured::A }\nfn second() -> u8 { crate::exported::A + crate::kept::A }\n// vstyle:off RUST-STYLE-IMPORT-014\nfn third() -> u8 {crate::shared_name::A}\n").expect("Write child.");
	fs::write(root.join("src/main.rs"), "mod alternate {pub const A: u8 = 2;}\nuse crate::alternate as shared_name;\n#[cfg_attr(unix, path = \"shared.rs\")] mod alternate_child;\nfn main() {}\n").expect("Write binary.");
	fs::write(root.join("src/alternate_child.rs"), "").expect("Write default child.");
	fs::write(root.join("src/shared.rs"), "fn value() -> u8 { crate::shared_name::A }\n")
		.expect("Write shared source.");

	assert!(
		Command::new("git")
			.current_dir(&root)
			.args(["init", "-q"])
			.status()
			.expect("Initialize repository.")
			.success()
	);

	let (_, report) = run(&root, "curate");

	assert!(report.contains("Import alias `shared_name`"), "{report}");
	assert!(!report.contains("Use the original module path"), "{report}");
}
