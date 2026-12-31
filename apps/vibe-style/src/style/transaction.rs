use std::{
	collections::BTreeMap,
	fs::{self, OpenOptions},
	io::Write as _,
	path::{Path, PathBuf},
	process,
	sync::atomic::{AtomicU64, Ordering},
};

use color_eyre::{
	Result,
	eyre::{self, Report},
};

use crate::style::shared;

static NEXT_TEMP_FILE: AtomicU64 = AtomicU64::new(0);

#[derive(Default)]
pub(crate) struct EditTransaction {
	files: BTreeMap<PathBuf, WrittenFile>,
}
impl EditTransaction {
	pub(crate) fn has_changed_since(&self, path: &Path, before: &str) -> bool {
		let key = shared::normalize_path(path);

		self.files.get(&key).is_some_and(|file| file.last_write != before)
	}

	pub(crate) fn write(&mut self, path: &Path, before: &str, after: &str) -> Result<()> {
		let path = path.canonicalize()?;

		if self.files.get(&path).is_some_and(|file| file.last_write != before) {
			return Err(edit_conflict(&path));
		}

		replace_if_current(&path, before, after)?;

		self.files
			.entry(path)
			.or_insert_with(|| WrittenFile {
				original: before.to_owned(),
				last_write: String::new(),
			})
			.last_write = after.to_owned();

		Ok(())
	}

	pub(crate) fn rewrite(&mut self, path: &Path, after: &str) -> Result<()> {
		let path = path.canonicalize()?;
		let file = self
			.files
			.get_mut(&path)
			.ok_or_else(|| eyre::eyre!("Cannot rewrite an unowned file: {}.", path.display()))?;

		replace_if_current(&path, &file.last_write, after)?;

		after.clone_into(&mut file.last_write);

		Ok(())
	}

	pub(crate) fn rollback(self) -> Result<usize> {
		let mut restored = 0;
		let mut errors = Vec::new();

		for (path, file) in self.files {
			if file.last_write == file.original {
				continue;
			}

			match replace_if_current(&path, &file.last_write, &file.original) {
				Ok(()) => restored += 1,
				Err(error) => errors.push(format!("{}: {error}", path.display())),
			}
		}

		if !errors.is_empty() {
			return Err(eyre::eyre!("Rollback could not restore {}.", errors.join(", ")));
		}

		Ok(restored)
	}
}

struct WrittenFile {
	original: String,
	last_write: String,
}

fn edit_conflict(path: &Path) -> Report {
	eyre::eyre!("Source changed outside tune. Preserved {}.", path.display())
}

fn replace_if_current(path: &Path, expected: &str, replacement: &str) -> Result<()> {
	let permissions = OpenOptions::new().write(true).open(path)?.metadata()?.permissions();
	let id = NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed);
	let temp = path.with_file_name(format!(".vstyle-{}-{id}.tmp", process::id()));
	let mut output = OpenOptions::new().write(true).create_new(true).open(&temp)?;
	let result = (|| -> Result<()> {
		output.set_permissions(permissions)?;
		output.write_all(replacement.as_bytes())?;

		drop(output);

		if fs::read(path)? != expected.as_bytes() {
			return Err(edit_conflict(path));
		}

		fs::rename(&temp, path)?;

		Ok(())
	})();

	if result.is_err() {
		let _ = fs::remove_file(temp);
	}

	result
}

#[cfg(test)]
mod tests {
	use std::{env, fs, process};

	use crate::style::transaction::EditTransaction;

	#[test]
	fn rollback_preserves_conflicting_edits_and_restores_other_owned_files() {
		let root = env::temp_dir().join(format!("vstyle-transaction-{}", process::id()));
		let conflicted = root.join("a.rs");
		let owned = root.join("b.rs");

		fs::create_dir(&root).expect("Create fixture.");
		fs::write(&conflicted, "original").expect("Write first source.");
		fs::write(&owned, "original").expect("Write second source.");

		let mut transaction = EditTransaction::default();

		transaction.write(&conflicted, "original", "first").expect("Write first edit.");
		transaction.write(&owned, "original", "first").expect("Write second edit.");
		transaction.rewrite(&owned, "second").expect("Apply another round.");

		fs::write(&conflicted, "editor").expect("Save external edit.");

		assert!(transaction.rewrite(&conflicted, "fallback").is_err());
		assert!(transaction.rollback().is_err());
		assert_eq!(fs::read_to_string(&conflicted).expect("Read editor save."), "editor");
		assert_eq!(fs::read_to_string(&owned).expect("Read restored file."), "original");

		fs::remove_dir_all(root).expect("Remove fixture.");
	}
}
