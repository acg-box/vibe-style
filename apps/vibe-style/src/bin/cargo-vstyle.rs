//! Cargo subcommand for the style checker.
#![allow(unused_crate_dependencies)]

use std::process::ExitCode;

fn main() -> ExitCode {
	vibe_style::run()
}
