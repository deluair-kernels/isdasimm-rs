"""Lossless column projection of the staged Fed file, preserving NA and precision."""

import csv
import gzip
import sys
from pathlib import Path

source = Path(sys.argv[1] if len(sys.argv) > 1 else "/tmp/sota-data/feds200628.csv.gz")
columns = ["Date", *(f"SVENY{i:02}" for i in range(1, 31))]
with gzip.open(source, "rt", newline="") as f:
    for line in f:
        if line.startswith("Date,"):
            break
    indices = [line.strip().split(",").index(c) for c in columns]
    rows = [",".join(columns)]
    for row in csv.reader(f):
        rows.append(",".join(row[i] for i in indices))
payload = ("\n".join(rows) + "\n").encode("ascii")
Path("data/gsw.csv.gz").write_bytes(gzip.compress(payload, compresslevel=9, mtime=0))
