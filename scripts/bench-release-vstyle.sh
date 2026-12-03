#!/usr/bin/env bash

set -euo pipefail

source "$(dirname "${BASH_SOURCE[0]}")/benchmark-common.bash"
benchmark_init vstyle-bench scripts/bench-release-vstyle.sh "$@"

fixture_root="$(mktemp -d "${TMPDIR:-/tmp}/vstyle-release-bench.XXXXXX")"
trap 'rm -rf "$fixture_root"' EXIT

benchmark_build

printf 'Preparing source snapshot at %s...\n' "$fixture_root"
git -C "$repo_root" archive "$commit" | tar -x -C "$fixture_root"
git -C "$fixture_root" init --quiet

write_scaling_fixture() {
	local root="$1" kind="$2" i
	mkdir -p "$root/src"
	git -C "$root" init --quiet
	cat > "$root/Cargo.toml" <<'EOF'
[package]
name = "vstyle-scaling"
version = "0.1.0"
edition = "2021"

[workspace]
EOF
	: > "$root/src/lib.rs"
	for ((i = 0; i < 256; i++)); do
		if [[ "$kind" == modules ]]; then
			printf 'mod leaf_%s;\n' "$i" >> "$root/src/lib.rs"
			printf 'pub fn value(x: Option<u32>) -> u32 { x.expect("Provide a valid value.") }\n' > "$root/src/leaf_$i.rs"
		else
			mkdir -p "$root/docs/chapter_$i"
			printf 'Guide\n' > "$root/docs/chapter_$i/guide.md"
		fi
	done
}

write_import_fixture() {
	local root="$1" count="$2" i
	mkdir -p "$root/src"
	git -C "$root" init --quiet
	printf '/target\n' > "$root/.gitignore"
	cat > "$root/Cargo.toml" <<'EOF'
[package]
name = "import-benchmark"
version = "0.1.0"
edition = "2021"

[workspace]
EOF
	{
		printf 'pub mod child;\npub mod items;\n\nuse crate::items::{\n'
		for ((i = 0; i < count; i++)); do
			printf '    Item%03d,\n' "$i"
		done
		printf '};\n'
		for ((i = 0; i < count; i++)); do
			printf 'pub fn accept_%03d(_: Item%03d) {}\n' "$i" "$i"
		done
	} > "$root/src/lib.rs"
	{
		printf 'use crate::{\n'
		for ((i = 0; i < count; i++)); do
			printf '    Item%03d,\n' "$i"
			printf 'pub struct Item%03d;\n' "$i" >> "$root/src/items.rs"
		done
		printf '};\n'
		for ((i = 0; i < count; i++)); do
			printf 'pub fn child_%03d(_: Item%03d) {}\n' "$i" "$i"
		done
	} > "$root/src/child.rs"
}

write_call_fixture() {
	local root="$1" i
	mkdir -p "$root/src"
	git -C "$root" init --quiet
	printf '[package]\nname = "repeated-calls"\nversion = "0.1.0"\nedition = "2021"\n' > "$root/Cargo.toml"
	{
		# Keep this a successful scan while exercising the qualified-call planner.
		printf '// vstyle:off RUST-STYLE-IMPORT-004\n'
		for ((i = 0; i < 500; i++)); do
			if ((i % 50 == 0)); then printf 'pub fn batch_%d() {\n' "$i"; fi
			printf '	std::hint::black_box(1);\n'
			if ((i % 50 == 49)); then printf '}\n'; fi
		done
	} > "$root/src/lib.rs"
}

summary_file="${log_dir}/summary.txt"
{
	benchmark_header
	printf 'FIXTURE_ROOT=%s\n' "$fixture_root"
	benchmark_measure "$fixture_root" curate "$binary_path" curate --language rust --workspace
	benchmark_measure "$fixture_root" tune "$binary_path" tune --language rust --workspace --verbose
	for kind in modules directories; do
		scaling_root="${fixture_root}/scaling-${kind}"
		write_scaling_fixture "$scaling_root" "$kind"
		benchmark_measure "$scaling_root" "${kind}_256" "$binary_path" curate --language rust --workspace
	done
	call_root="${fixture_root}/repeated-calls"
	write_call_fixture "$call_root"
	benchmark_measure "$call_root" calls_500 "$binary_path" curate --language rust --workspace
	for count in 32 128; do
		import_root="${fixture_root}/imports-${count}"
		write_import_fixture "$import_root" "$count"
		benchmark_measure "$import_root" "imports_${count}" "$binary_path" curate --language rust --workspace
	done
} | tee "$summary_file"

printf 'Benchmark summary saved to %s\n' "$summary_file"
