#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
shopt -s nullglob dotglob
workflows=(.github/workflows/*.yml .github/workflows/*.yaml)
if (( ${#workflows[@]} )); then
  echo "Hosted workflows are prohibited" >&2
  exit 1
fi
if git ls-files | grep -E '(^|/)(\.prompt\.txt|\.runner\.sh|\.run\.log|\.events\.jsonl|\.last\.md|\.status|.*\.(DONE|log|dta)|target/.*|__pycache__/.*|\.github/workflows/.*\.ya?ml)$'; then
  echo "Tracked workflow or runner artifact" >&2
  exit 1
fi
python="${PYTHON:-/tmp/sota-venv/bin/python}"
if [[ ! -x "$python" ]]; then python=python3; fi
binary="${CARGO_TARGET_DIR:-target}/release/isdasimm"
cargo fmt --all --check
cargo clippy --locked --release --all-targets -- -D warnings
cargo test --locked --release
cargo build --locked --release --bin isdasimm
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
    curl --retry 2 --fail --silent --show-error --location --max-time 60 "https://www.isda.org/a/$path" -o "$pdf"
  fi
  "$python" scripts/calibrate.py "$pdf" > "$tmp/$v.cal"
  "$python" scripts/check_simm.py "$binary" "$tmp/$v.cal"
done
"$binary" replay "$tmp/27.cal" data/gsw.csv.gz > "$tmp/replay.csv"
"$binary" vm data/gsw.csv.gz 0.001 > "$tmp/vm.csv"
[[ $(wc -l < "$tmp/replay.csv") -eq 10252 ]]
[[ $(wc -l < "$tmp/vm.csv") -eq 307531 ]]
printf 'U 10 0\nFX EURUSD normal 1 1 0 0 linear\n' > "$tmp/one"
printf 'U -3 0\nFX EURUSD normal -1 1 0 0 linear\n' > "$tmp/two"
"$binary" shared -7 "$tmp/one" "$tmp/two" | grep -Fx $'rc\t14'
RESULTS_PATH="$tmp/results.json" "$python" benchmarks/check.py "$tmp/26.cal" "$tmp/27.cal"
"$python" scripts/report.py "$tmp/results.json"
