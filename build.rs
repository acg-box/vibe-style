#![allow(missing_docs)]

use std::error::Error;

use vergen_gitcl::{Cargo, Emitter, Gitcl};

fn main() -> Result<(), Box<dyn Error>> {
	let mut emitter = Emitter::default();

	emitter.fail_on_error().add_instructions(&Cargo::builder().target_triple(true).build())?;

	// A registry source archive has no Git checkout.
	if emitter.add_instructions(&Gitcl::builder().sha(true).build()).is_err() {
		println!("cargo:rustc-env=VERGEN_GIT_SHA=crates.io");
	}

	emitter.emit()?;

	Ok(())
}
