#!/bin/sh
# Makes a copy of agave-votor 4.5.1 with compare/diff.rs inside, in the folder given. Needs Rust
# 1.99.1 and libclang, and about 5 GB of disk. Then, in <folder>/votor (see README.md):
#   cargo +1.99.1 test --release --lib --features agave-unstable-api,dev-context-only-utils votor_core_diff -- --nocapture
set -eu
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$1"
cd "$1"
[ ! -e votor ] || { echo "$1/votor is already there" >&2; exit 1; }
curl -sSfL -o votor.crate https://static.crates.io/crates/agave-votor/agave-votor-4.5.1.crate
tar xzf votor.crate
mv agave-votor-4.5.1 votor
cd votor
cat >> Cargo.toml <<E2

[dev-dependencies.votor-core]
path = "$here/../core"

[dev-dependencies.solana-net-utils]
version = "=4.5.1"
features = ["agave-unstable-api", "dev-context-only-utils"]

[dev-dependencies.solana-perf]
version = "=4.5.1"
features = ["agave-unstable-api"]

[profile.release]
debug = 0
debug-assertions = true
overflow-checks = true
codegen-units = 16

[profile.release.package."*"]
debug-assertions = false

# As in Agave's own workspace, v4.5.1.
[patch.crates-io]
blstrs = { git = "https://github.com/anza-xyz/blstrs", rev = "a1faffa3420bdaf4102425c43f00cdd815d4f145" }
crossbeam-epoch = { git = "https://github.com/anza-xyz/crossbeam", rev = "5ee1c6ec671d94db14ed9238eb99e59a84555aad" }
librocksdb-sys = { git = "https://github.com/anza-xyz/rust-rocksdb", rev = "4dba80dfe9434e595a971f5b2985ff9ba4fb31e7" }
rocksdb = { git = "https://github.com/anza-xyz/rust-rocksdb", rev = "4dba80dfe9434e595a971f5b2985ff9ba4fb31e7" }
E2
awk -v p="$here/diff.rs" '
/^    struct EventHandlerTestContext \{/ { print "    #[path = \"" p "\"]"; print "    mod votor_core_diff;"; print "" }
{ print }' src/event_handler.rs > eh.tmp
mv eh.tmp src/event_handler.rs
grep -q votor_core_diff src/event_handler.rs
