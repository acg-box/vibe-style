#![allow(missing_docs)]

use std::error::Error;

use vergen_gitcl::{Cargo, Emitter, Gitcl};

fn main() -> Result<(), Box<dyn Error>> {
	let mut emitter = Emitter::default();

	emitter.add_instructions(&Cargo::builder().target_triple(true).build())?;
	// Cargo packages carry the commit ID in .cargo_vcs_info.json.
	emitter
		.default_on_error()
		.add_instructions(&Gitcl::builder().sha(true).vcs_info_fallback(true).build())?;
	emitter.emit()?;

	Ok(())
}
