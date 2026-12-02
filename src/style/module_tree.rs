use std::{
	collections::{BTreeMap, BTreeSet, HashSet},
	fs,
	path::{Path, PathBuf},
	sync::{Arc, Mutex, OnceLock},
};

use ra_ap_syntax::{
	AstNode, AstToken, Edition, SourceFile, SyntaxNode,
	ast::{self, HasAttrs, HasName, Module},
};

use crate::style::workspace;

type FileModules = BTreeMap<PathBuf, BTreeSet<ModuleContext>>;

#[derive(Debug, Default)]
pub(crate) struct ModuleIndex {
	packages: Mutex<BTreeMap<PathBuf, Arc<OnceLock<FileModules>>>>,
}
impl ModuleIndex {
	pub(crate) fn is_test_only(&self, path: &Path) -> bool {
		self.contexts(path).is_some_and(|contexts| {
			!contexts.is_empty() && contexts.iter().all(|context| context.test_only)
		})
	}

	pub(crate) fn is_library_source(&self, path: &Path) -> bool {
		self.contexts(path).is_some_and(|contexts| contexts.iter().any(|context| context.library))
	}

	pub(crate) fn declared_module_path(&self, path: &Path) -> Option<Vec<String>> {
		let owners = self
			.contexts(path)
			.unwrap_or_default()
			.into_iter()
			.map(|context| context.path)
			.collect::<BTreeSet<_>>();

		match owners.len() {
			0 => Some(file_module_path_segments(path)),
			1 => owners.into_iter().next(),
			_ => None,
		}
	}

	fn contexts(&self, path: &Path) -> Option<BTreeSet<ModuleContext>> {
		let target = path.canonicalize().ok()?;
		let dir = find_crate_dir(&target)?;
		let package = self
			.packages
			.lock()
			.expect("Lock the package module index.")
			.entry(dir.clone())
			.or_default()
			.clone();
		let modules = package.get_or_init(|| collect_package_modules(&dir));

		modules.get(&target).cloned()
	}
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct ModuleContext {
	path: Vec<String>,
	test_only: bool,
	library: bool,
}

pub(crate) fn find_crate_dir(path: &Path) -> Option<PathBuf> {
	let mut dir = path.parent()?.to_path_buf();

	loop {
		if dir.join("Cargo.toml").is_file() {
			return Some(dir);
		}
		if !dir.pop() {
			break;
		}
	}

	None
}

pub(crate) fn declared_child_file(
	module: &Module,
	path_directory: &Path,
	directory: &Path,
	name: &str,
) -> PathBuf {
	let explicit = module.attrs().find_map(|attr| {
		if attr.path()?.syntax().text() != "path" {
			return None;
		}

		let token = attr
			.syntax()
			.descendants_with_tokens()
			.filter_map(|part| part.into_token())
			.find_map(ast::String::cast)?;

		token.value().ok().map(|value| path_directory.join(value.as_ref()))
	});

	explicit.unwrap_or_else(|| {
		let flat = directory.join(format!("{name}.rs"));

		if flat.is_file() { flat } else { directory.join(name).join("mod.rs") }
	})
}

fn collect_package_modules(crate_dir: &Path) -> FileModules {
	let roots = workspace::package_target_roots(crate_dir).ok().flatten().unwrap_or_else(|| {
		vec![(crate_dir.join("src/lib.rs"), true), (crate_dir.join("src/main.rs"), false)]
	});
	let mut modules = BTreeMap::new();
	let mut stack = HashSet::new();

	for (root, library) in roots.into_iter().collect::<BTreeSet<_>>() {
		let context = ModuleContext { path: Vec::new(), test_only: false, library };

		collect_declared_module_paths(&root, &context, &mut stack, &mut modules);
	}

	modules
}

fn collect_declared_module_paths(
	file: &Path,
	context: &ModuleContext,
	stack: &mut HashSet<PathBuf>,
	modules: &mut FileModules,
) {
	let Ok(file) = file.canonicalize() else {
		return;
	};

	if !stack.insert(file.clone()) {
		return;
	}

	modules.entry(file.clone()).or_default().insert(context.clone());

	if let Ok(text) = fs::read_to_string(&file) {
		let parsed = SourceFile::parse(&text, Edition::CURRENT);
		let parent = file.parent().unwrap_or(&file);
		let directory = if matches!(
			file.file_name().and_then(|name| name.to_str()),
			Some("lib.rs" | "main.rs" | "mod.rs")
		) {
			parent.to_path_buf()
		} else {
			parent.join(file.file_stem().unwrap_or_default())
		};

		collect_module_declarations(
			parsed.tree().syntax(),
			parent,
			&directory,
			context,
			stack,
			modules,
		);
	}

	stack.remove(&file);
}

fn collect_module_declarations(
	syntax: &SyntaxNode,
	path_directory: &Path,
	directory: &Path,
	owner: &ModuleContext,
	stack: &mut HashSet<PathBuf>,
	modules: &mut FileModules,
) {
	for module in syntax.children().filter_map(Module::cast) {
		let Some(name) = module.name().map(|name| name.text().to_string()) else {
			continue;
		};
		let test_only = owner.test_only
			|| module.attrs().any(|attr| {
				attr.syntax().text().to_string().split_whitespace().collect::<String>()
					== "#[cfg(test)]"
			});
		let mut module_path = owner.path.clone();

		module_path.push(name.clone());

		let context = ModuleContext { path: module_path, test_only, library: owner.library };

		if let Some(items) = module.item_list() {
			let nested = directory.join(&name);

			collect_module_declarations(items.syntax(), &nested, &nested, &context, stack, modules);

			continue;
		}

		let file = declared_child_file(&module, path_directory, directory, &name);

		collect_declared_module_paths(&file, &context, stack, modules);
	}
}

fn file_module_path_segments(path: &Path) -> Vec<String> {
	let Some(crate_dir) = find_crate_dir(path) else {
		return Vec::new();
	};
	let src_dir = crate_dir.join("src");
	let Ok(relative) = path.strip_prefix(src_dir) else {
		return Vec::new();
	};
	let mut components = relative
		.iter()
		.map(|component| component.to_string_lossy().to_string())
		.collect::<Vec<_>>();
	let Some(file_name) = components.pop() else {
		return Vec::new();
	};

	match file_name.as_str() {
		"lib.rs" | "main.rs" => Vec::new(),
		"mod.rs" => components,
		_ => {
			let stem = file_name.strip_suffix(".rs").unwrap_or(file_name.as_str());

			components.push(stem.to_owned());

			components
		},
	}
}
