use std::{
	collections::{BTreeMap, BTreeSet, HashSet},
	fs,
	path::{Path, PathBuf},
	sync::{Arc, Mutex, OnceLock},
};

use ra_ap_syntax::{
	AstNode, AstToken, Edition, SourceFile, SyntaxNode,
	ast::{self, HasAttrs, HasName, HasVisibility, Module, Use},
};

use crate::style::{ignore::IgnoreScopes, shared, syntax, workspace};

pub(crate) struct AncestorAliases {
	pub(crate) owner: Vec<String>,
	pub(crate) paths: BTreeMap<String, String>,
}

#[derive(Debug, Default)]
pub(crate) struct ModuleIndex {
	packages: Mutex<BTreeMap<PathBuf, Arc<OnceLock<PackageModules>>>>,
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

	pub(crate) fn ancestor_aliases(&self, path: &Path, text: &str) -> Option<AncestorAliases> {
		self.lookup(path, |package, file| {
			let contexts = package.files.get(file)?;
			let owner = contexts.first()?;

			if contexts.iter().any(|ctx| ctx.root != owner.root || ctx.path != owner.path) {
				return None;
			}

			let bindings = package.targets.get(&owner.root)?;
			let aliases = bindings
				.aliases
				.iter()
				.filter(|(alias, target)| {
					let Some((name, parent)) = alias.split_last() else { return false };

					owner.path.len() > parent.len()
						&& owner.path.starts_with(parent)
						&& text.contains(name)
						&& bindings.modules.contains(*target)
				})
				.map(|(name, target)| {
					(format!("crate::{}", name.join("::")), format!("crate::{}", target.join("::")))
				})
				.collect::<BTreeMap<_, _>>();

			(!aliases.is_empty())
				.then(|| AncestorAliases { owner: owner.path.clone(), paths: aliases })
		})
	}

	pub(crate) fn helper_name_available(&self, path: &Path, name: &str) -> bool {
		self.lookup(path, |package, _| {
			let names = package.helper_names.get_or_init(|| {
				let mut names = HashSet::new();

				for file in package.files.keys() {
					let source = fs::read_to_string(file).ok()?;

					names.extend(
						source
							.split(|c: char| c != '_' && !c.is_alphanumeric())
							.filter(|word| word.contains('_'))
							.map(str::to_owned),
					);
				}

				Some(names)
			});

			names.as_ref().map(|names| !names.contains(name))
		})
		.unwrap_or(false)
	}

	fn contexts(&self, path: &Path) -> Option<BTreeSet<ModuleContext>> {
		self.lookup(path, |package, file| package.files.get(file).cloned())
	}

	fn lookup<T>(
		&self,
		path: &Path,
		lookup: impl FnOnce(&PackageModules, &Path) -> Option<T>,
	) -> Option<T> {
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

		lookup(modules, &target)
	}
}

#[derive(Debug, Default)]
struct PackageModules {
	helper_names: OnceLock<Option<HashSet<String>>>,
	files: BTreeMap<PathBuf, BTreeSet<ModuleContext>>,
	targets: BTreeMap<PathBuf, TargetBindings>,
}

#[derive(Debug, Default)]
struct TargetBindings {
	modules: BTreeSet<Vec<String>>,
	aliases: BTreeMap<Vec<String>, Vec<String>>,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct ModuleContext {
	root: PathBuf,
	unconditional: bool,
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

fn collect_package_modules(crate_dir: &Path) -> PackageModules {
	let roots = workspace::package_target_roots(crate_dir).ok().flatten().unwrap_or_else(|| {
		vec![(crate_dir.join("src/lib.rs"), true), (crate_dir.join("src/main.rs"), false)]
	});
	let mut modules = PackageModules::default();
	let mut stack = HashSet::new();

	for (root, library) in roots.into_iter().collect::<BTreeSet<_>>() {
		let context = ModuleContext {
			root: root.clone(),
			unconditional: true,
			path: Vec::new(),
			test_only: false,
			library,
		};

		collect_declared_module_paths(&root, &context, &mut stack, &mut modules);
	}

	modules
}

fn collect_declared_module_paths(
	file: &Path,
	context: &ModuleContext,
	stack: &mut HashSet<PathBuf>,
	modules: &mut PackageModules,
) {
	let Ok(file) = file.canonicalize() else {
		return;
	};

	if !stack.insert(file.clone()) {
		return;
	}

	modules.files.entry(file.clone()).or_default().insert(context.clone());

	if let Ok(text) = fs::read_to_string(&file) {
		let parsed = SourceFile::parse(&text, Edition::CURRENT);

		if context.unconditional && text.contains("as") && parsed.errors().is_empty() {
			collect_private_aliases(context, &parsed.tree(), &text, modules);
		}

		let parent = file.parent().unwrap_or(&file);
		let directory = if context.path.is_empty()
			|| matches!(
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

fn collect_private_aliases(
	context: &ModuleContext,
	file: &SourceFile,
	text: &str,
	modules: &mut PackageModules,
) {
	let lines = shared::build_line_starts(text);
	let ignores = IgnoreScopes::rust(file, text, &lines);
	let bindings = modules.targets.entry(context.root.clone()).or_default();

	for item in file.syntax().children().filter_map(Use::cast) {
		if item.visibility().is_some() || item.attrs().next().is_some() {
			continue;
		}

		let (start, end) = shared::text_range_to_lines(&lines, item.syntax().text_range());

		if ignores.intersects("RUST-STYLE-IMPORT-014", start, end) {
			continue;
		}

		for binding in syntax::use_bindings(&item).into_iter().flatten() {
			let Some(name) = binding.alias.filter(|s| s != "_") else { continue };
			let Some((head, tail)) = binding.path.split_first() else { continue };

			if head == "crate" && !tail.is_empty() {
				let mut alias = context.path.clone();

				alias.push(name);
				bindings.aliases.insert(alias, tail.to_vec());
			}
		}
	}
}

fn collect_module_declarations(
	syntax: &SyntaxNode,
	path_directory: &Path,
	directory: &Path,
	owner: &ModuleContext,
	stack: &mut HashSet<PathBuf>,
	modules: &mut PackageModules,
) {
	for module in syntax.children().filter_map(Module::cast) {
		let Some(name) = module.name().map(|name| name.text().to_string()) else {
			continue;
		};
		let test_only = owner.test_only || syntax::is_test_only(module.attrs());
		let mut module_path = owner.path.clone();

		module_path.push(name.clone());

		let unconditional = owner.unconditional
			&& module.attrs().all(|attr| attr.path().is_some_and(|p| p.syntax().text() == "path"));

		if unconditional {
			modules
				.targets
				.entry(owner.root.clone())
				.or_default()
				.modules
				.insert(module_path.clone());
		}

		let context = ModuleContext {
			root: owner.root.clone(),
			unconditional,
			path: module_path,
			test_only,
			library: owner.library,
		};

		if let Some(items) = module.item_list() {
			let nested = directory.join(&name);

			collect_module_declarations(items.syntax(), &nested, &nested, &context, stack, modules);

			continue;
		}

		let file = declared_child_file(&module, path_directory, directory, &name);

		collect_declared_module_paths(&file, &context, stack, modules);

		// A conditional path can make another target share this source file.
		for attr in module
			.attrs()
			.filter(|attr| attr.path().is_some_and(|p| p.syntax().text() == "cfg_attr"))
		{
			let tokens = attr
				.syntax()
				.descendants_with_tokens()
				.filter_map(|part| part.into_token())
				.filter(|token| !token.kind().is_trivia())
				.collect::<Vec<_>>();

			for group in tokens.windows(3) {
				if group[0].text() == "path"
					&& group[1].text() == "="
					&& let Some(path) = ast::String::cast(group[2].clone())
						.and_then(|lit| lit.value().ok().map(|v| v.into_owned()))
				{
					collect_declared_module_paths(
						&path_directory.join(path),
						&context,
						stack,
						modules,
					);
				}
			}
		}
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
