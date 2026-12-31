#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
shopt -s nullglob dotglob
workflows=(.github/workflows/*.yml .github/workflows/*.yaml)
if (( ${#workflows[@]} )); then
  echo "Hosted workflows are prohibited" >&2
  exit 1
fi
if git ls-files | grep -E '(^|/)(\.prompt\.txt|\.runner\.sh|\.run\.log|\.events\.jsonl|\.last\.md|\.status|.*\.DONE|target/.*|__pycache__/.*|\.github/workflows/.*\.ya?ml)$'; then
  echo "Tracked workflow or runner artifact" >&2
  exit 1
fi
export UV_CACHE_DIR="${UV_CACHE_DIR:-$PWD/target/uv}"
cargo fmt --all --check
cargo clippy --release --all-targets -- -D warnings
cargo test --release
cargo build --release --bin isdasimm
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
for v in 26 27; do
  if [[ -n "${SIMM_PDF_DIR:-}" ]]; then
    pdf="$SIMM_PDF_DIR/simm$v.pdf"
  else
    pdf="$tmp/simm$v.pdf"
    case "$v" in
      26) path=b4ugE/ISDA-SIMM_v2.6_PUBLIC.pdf ;;
      27) path=2IOgE/ISDA_SIMM_v2.7_PUBLIC.pdf ;;
    esac
    curl --fail --silent --show-error --location --max-time 60 "https://www.isda.org/a/$path" -o "$pdf"
  fi
  uv run --no-project python scripts/calibrate.py "$pdf" > "$tmp/$v.cal"
  uv run --no-project python scripts/check_simm.py "${CARGO_TARGET_DIR:-target}/release/isdasimm" "$tmp/$v.cal"
done
uv run --no-project --with numpy --with scipy python benchmarks/check.py
