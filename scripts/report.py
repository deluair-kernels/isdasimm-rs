"""Check the tracked receipt and regenerate only the delimited README tables."""

import json
import os
import statistics
import sys
from pathlib import Path

receipt = Path("benchmarks/results.json")
readme = Path("README.md")
fresh = json.loads(Path(sys.argv[1]).read_text())
update = os.getenv("UPDATE_RESULTS") == "1"
stored = fresh if update else json.loads(receipt.read_text())
for key in ("data_sha256", "csv_sha256", "source_sha256"):
    if fresh[key] != stored[key]:
        sys.exit(f"{key} changed. Run UPDATE_RESULTS=1 ./scripts/verify.sh to refresh.")

if [b["version"] for b in stored["books"]] != ["2.6", "2.7", "VM"]:
    sys.exit("incomplete receipt")
for book, rerun in zip(stored["books"], fresh["books"], strict=True):
    for key in ("version", "calibration_sha256", "scenarios", "trades"):
        if book[key] != rerun[key]:
            sys.exit(f"{key} mismatch")
    if (
        abs(book["timings"]["Rust"]["checksum"] - rerun["timings"]["Rust"]["checksum"])
        > 1e-10
    ):
        sys.exit("historical checksum mismatch")
    for engine in book["timings"].values():
        if (
            len(engine["samples_ms"]) != stored["runs"]
            or statistics.median(engine["samples_ms"]) != engine["median_ms"]
            or engine["median_ms"] / book["timings"]["Rust"]["median_ms"]
            != engine["rust_speedup"]
            or max(engine["max_abs_diff"], engine["checksum_abs_diff"]) > 1e-10
        ):
            sys.exit("invalid receipt")

a, b, vm = stored["books"]
lines = [
    "| Series | Min | Median | Max | Peak date | Last |",
    "|---|---:|---:|---:|---|---:|",
]
for label, book, field in [
    ("1y zero yield (%)", b, "SVENY01_pct"),
    ("30y zero yield (%)", b, "SVENY30_pct"),
    ("Ladder PV", b, "value"),
    ("SIMM 2.6", a, "simm"),
    ("SIMM 2.7", b, "simm"),
    ("Unmargined EAD", b, "unmargined_ead"),
    ("Daily margined EAD", b, "margined_ead"),
    ("VM paths, sum of capped EADs", vm, "ead"),
]:
    x = book["summary"][field]
    lines.append(
        f"| {label} | {x['min']:.6f} | {x['median']:.6f} | {x['max']:.6f} | {x['max_date']} | {x['last']:.6f} |"
    )
lines += [
    "",
    "### Same-host kernel measurements",
    "",
    "| Book | Engine | Median ms | Engine time ÷ Rust | Max absolute error | Checksum | Absolute checksum error |",
    "|---|---|---:|---:|---:|---:|---:|",
]
for book in stored["books"]:
    for name, x in book["timings"].items():
        lines.append(
            f"| {book['version']} | {name} | {x['median_ms']:.6f} | {x['rust_speedup']:.2f}× | {x['max_abs_diff']:.3g} | {x['checksum']} | {x['checksum_abs_diff']:.3g} |"
        )
start, end = "<!-- results -->", "<!-- /results -->"
before, rest = readme.read_text().split(start)
_, after = rest.split(end)
doc = before + start + "\n" + "\n".join(lines) + "\n" + end + after
if update:
    receipt.write_text(json.dumps(stored, indent=2, allow_nan=False) + "\n")
    readme.write_text(doc)
elif doc != readme.read_text():
    sys.exit("README tables disagree with results.json")
print("Historical checksums and README tables verified")
