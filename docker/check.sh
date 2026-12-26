#!/usr/bin/env bash
# Usage: check [fmt|deny|lint|test]...   With no arguments, runs all of them.
set -euo pipefail

if [ "$#" -eq 0 ]; then
    set -- fmt deny lint test
fi

for step in "$@"; do
    echo "==> $step"
    case "$step" in
        fmt) cargo fmt --all --check ;;
        deny) cargo deny --locked --all-features check ;;
        lint) cargo clippy --locked --workspace --all-targets -- -D warnings ;;
        test) cargo test --locked --workspace ;;
        *)
            echo "unknown step: $step" >&2
            exit 2
            ;;
    esac
done
