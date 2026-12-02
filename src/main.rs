//! Style checker executable.
#![allow(unused_crate_dependencies)]

use std::process::ExitCode;

fn main() -> ExitCode {
	vibe_style::run()
}
