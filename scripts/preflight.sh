#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
case "${1:-all}" in
  all|rust-lint) ;;
  *) echo "Usage: $0 [all|rust-lint]" >&2; exit 2 ;;
esac

# Pin Cargo and its subcommands together, including on hosts with system Rust.
toolchain=1.99.0
cargo_path=$(rustup which --toolchain "$toolchain" cargo)
rustup which --toolchain "$toolchain" cargo-clippy >/dev/null
export PATH="${cargo_path%/*}:$PATH"
export CARGO_BUILD_WARNINGS=deny

rust_lint() {
  local scope=(--workspace --all-targets "$@")
  cargo check "${scope[@]}"
  cargo clippy "${scope[@]}" -- \
    -D warnings -D clippy::pedantic \
    -D clippy::unwrap_used -D clippy::expect_used -D clippy::indexing_slicing \
    -D clippy::arithmetic_side_effects -D clippy::unchecked_time_subtraction \
    -D clippy::unreachable -D clippy::unimplemented -D clippy::todo \
    -D clippy::string_slice -D clippy::panic_in_result_fn -D clippy::panic \
    -D clippy::exit -D clippy::as_conversions
  # Nursery suggestions are advisory. A failed invocation still blocks preflight.
  CARGO_BUILD_WARNINGS=warn cargo clippy "${scope[@]}" --no-deps -- -D warnings --force-warn clippy::nursery
}

rust_lint --locked --all-features
rust_lint --locked --all-features --manifest-path rust/Cargo.toml
if [[ -f portable/Cargo.toml ]]; then
  rust_lint --locked --all-features --manifest-path portable/Cargo.toml
fi
