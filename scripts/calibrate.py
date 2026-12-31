"""Extract a private calibration from a local, original ISDA public PDF."""

import hashlib
import re
import subprocess
import sys
from pathlib import Path

pdf = Path(sys.argv[1])
digest = hashlib.sha256(pdf.read_bytes()).hexdigest()
versions = {
    "57e9d2e9e080e27abc92197923b019e40eb2fe60d9c82ce2a0f8238b7c4bf8e0": "2.6",
    "12513a8876c023ea10d40a5fb5ed10dc886074a6bac9eade6cbdc46fd9b10517": "2.7",
}
if digest not in versions:
    sys.exit("Expected the original v2.6 or v2.7 PDF. Check the source URL.")
version = versions[digest]
lines = [""] + subprocess.check_output(
    ["pdftotext", "-layout", str(pdf), "-"], encoding="utf8"
).split("\n")
tables = [version]


def row(old, new):
    return old if version == "2.6" else new


def numbers(i, n=1):
    tokens = re.findall(r"-?[0-9]+(?:\.[0-9]+)?%?", lines[i].replace(",", ""))
    if len(tokens) < n:
        raise ValueError(f"Missing data on line {i}")
    return [float(t[:-1]) / 100 if t.endswith("%") else float(t) for t in tokens[-n:]]


def emit(name, values):
    tables.append(name + " " + " ".join(map(str, values)))


def column(start, n):
    return [numbers(i)[0] for i in range(start, start + n)]


def matrix(name, start, n, gap=0, after=0):
    data = []
    for i in range(n):
        values = numbers(start + i + (gap if i >= after else 0), n - 1)
        values.insert(i, 1.0)
        data.append(values)
    if data != list(map(list, zip(*data))) or any(abs(x) > 1 for r in data for x in r):
        raise ValueError(f"Invalid correlation matrix {name}")
    emit(name, [x for r in data for x in r])


# One-based Poppler layout lines, in methodology section order.
emit("ir", [x for i in row([774, 779, 784], [773, 777, 782]) for x in numbers(i, 12)])
emit("flat", [numbers(i)[0] for i in row([787, 789], [786, 788])])
matrix("tenor", row(806, 803), 12, row(9, 8), row(1, 2))
emit(
    "rates_corr",
    [numbers(i)[0] for i in row([831, 834, 836, 838], [827, 830, 832, 834])],
)
emit("q", column(row(887, 884), 13))
emit("base", [numbers(row(913, 909))[0], numbers(row(931, 927))[0]])
emit("q_corr", numbers(row(925, 921), 2) + numbers(row(927, 922), 2))
matrix("q_cross", row(937, 935), 12)
emit("nq", column(row(981, 978), 3))
emit(
    "nq_corr",
    numbers(row(999, 995), 2) + numbers(row(1001, 996), 2) + numbers(row(1009, 1005)),
)
emit("eq", column(row(1082, 1080), 13))
emit("eq_corr", column(row(1110, 1111), 13))
matrix("eq_cross", 1139, 12)
emit("com", column(1167, 17))
emit(
    "com_corr",
    column(row(1195, 1200), row(15, 12)) + column(row(1217, 1219), row(2, 5)),
)
matrix("com_cross", row(1228, 1232), 17)
for name, i in zip(
    ["fx", "fx_regular", "fx_high"], row([1273, 1297, 1313], [1278, 1304, 1319])
):
    emit(name, numbers(i, 2) + numbers(i + 1, 2))
emit("fx_vol", numbers(row(1318, 1323)))
emit(
    "hvr",
    [numbers(i)[0] for i in row([791, 1098, 1185, 1277], [790, 1096, 1187, 1283])],
)
emit(
    "vrw",
    [
        numbers(i, 2 if i in (1101, 1099) else 1)[0]
        for i in row(
            [794, 910, 985, 1101, 1187, 1279, 1102],
            [793, 906, 984, 1099, 1190, 1286, 1100],
        )
    ],
)
for name, start, count in [
    ("ir_d", 1345, 4),
    ("q_d", 1362, 3),
    ("nq_d", 1366, 3),
    ("eq_d", 1374, 6),
    ("com_d", 1393, 11),
    ("fx_d", 1409, 3),
    ("ir_v", 1422, 4),
    ("credit_v", 1435, 2),
    ("eq_v", 1450, 6),
    ("com_v", 1461, 11),
    ("fx_v", 1477, 6),
]:
    emit(
        name, column(row(start + 3 if name == "credit_v" else start - 5, start), count)
    )
matrix("classes", row(1494, 1504), 6)
print("\n".join(tables))
