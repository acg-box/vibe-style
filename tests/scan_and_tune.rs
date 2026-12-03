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

	assert!(after.contains("fn dispatch_increment("), "{after}");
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
