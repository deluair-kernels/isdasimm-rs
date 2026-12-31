"""Benchmark the CRE52 ordinary interest-rate add-on after trade bucketing."""

import hashlib
import json
import os
import platform
import statistics
import subprocess
import tempfile
import time
from pathlib import Path

import numpy as np
import scipy
from scipy.linalg import cholesky
from scipy.linalg.blas import daxpy

HERE = Path(__file__).resolve().parent
SCENARIOS, CURRENCIES, RUNS, PASSES = 8192, 16, 11, 64
FLAGS = ["-O3", "-ffp-contract=off"]


def lattice():
    # Signed integer grid, including exact zeros and opposite exposures.
    i = np.arange(SCENARIOS * CURRENCIES, dtype=np.int64)
    rows = np.stack(
        [
            (i * k % m - m // 2) * 100_000
            for k, m in ((17, 2001), (113, 1999), (673, 1997))
        ],
        axis=1,
    )
    rows[::257] = 0
    rows[1::257, 1] = -rows[1::257, 0]
    return rows.astype(np.float64).reshape(SCENARIOS, CURRENCIES, 3)


def numpy_kernel(rows):
    a, b, c = np.moveaxis(rows, -1, 0)
    terms = 0.005 * np.sqrt(
        a * a + b * b + c * c + 1.4 * a * b + 1.4 * b * c + 0.6 * a * c
    )
    # Preserve the left-to-right order of the two scalar implementations.
    return np.cumsum(terms, axis=1)[:, -1]


def scipy_kernel(rows):
    a, b, c = (x.ravel() for x in np.moveaxis(rows, -1, 0))
    q = a * a
    for term in (b * b, c * c, 1.4 * a * b, 1.4 * b * c, 0.6 * a * c):
        q = daxpy(term, q)
    charges = 0.005 * np.sqrt(q.reshape(rows.shape[:2]))
    return np.cumsum(charges, axis=1)[:, -1]


def python_run(rows, kernel):
    samples = []
    for run in range(RUNS + 2):
        start = time.perf_counter_ns()
        for _ in range(PASSES):
            out = kernel(rows)
        elapsed = time.perf_counter_ns() - start
        if run >= 2:
            samples.append(elapsed / PASSES)
    return samples, out


def native(executable, rows):
    proc = subprocess.run(
        [str(executable), *map(str, (CURRENCIES, RUNS, PASSES, SCENARIOS))],
        input=rows.tobytes(),
        capture_output=True,
        check=True,
    )
    times = [int(line) / PASSES for line in proc.stderr.splitlines()]
    return times, np.frombuffer(proc.stdout, dtype=np.float64)


def first_line(*args):
    return subprocess.check_output(args, text=True).splitlines()[0]


def main():
    os.chdir(HERE.parent)
    target = Path(os.environ.get("CARGO_TARGET_DIR", "target"))
    subprocess.run(["cargo", "build", "--release", "--bin", "bench"], check=True)
    rows = lattice()
    with tempfile.TemporaryDirectory() as tmp:
        c_bin = Path(tmp) / "reference"
        subprocess.run(
            ["clang", *FLAGS, HERE / "reference.c", "-lm", "-o", c_bin], check=True
        )
        results = {
            "rust": native(target / "release" / "bench", rows),
            "clang": native(c_bin, rows),
            "numpy": python_run(rows, numpy_kernel),
            "scipy_blas": python_run(rows, scipy_kernel),
        }

    # Independent norm representation of the prescribed quadratic form.
    lower = cholesky([[1, 0.7, 0.3], [0.7, 1, 0.7], [0.3, 0.7, 1]], lower=True)
    expected = 0.005 * np.linalg.norm(rows @ lower, axis=-1).sum(axis=1)
    report = {}
    for name, (samples, out) in results.items():
        if len(samples) != RUNS or min(samples) <= 0 or not np.isfinite(out).all():
            raise ValueError(f"invalid benchmark output from {name}")
        np.testing.assert_array_equal(
            out.view(np.uint64), results["numpy"][1].view(np.uint64)
        )
        np.testing.assert_allclose(out, expected, rtol=2e-15, atol=0)
        report[name] = {
            "median_ns": statistics.median(samples),
            "samples_ns": samples,
            "checksum_hex": float(np.cumsum(out)[-1]).hex(),
            "sha256_f64_le": hashlib.sha256(out.astype("<f8").tobytes()).hexdigest(),
        }

    cpu = (
        first_line("sysctl", "-n", "machdep.cpu.brand_string")
        if platform.system() == "Darwin"
        else platform.processor() or platform.machine()
    )
    record = {
        "kernel": "CRE52 standard IR add-on from signed maturity-bucket totals",
        "scenarios": SCENARIOS,
        "currencies_per_scenario": CURRENCIES,
        "warmup_runs": 2,
        "measured_runs": RUNS,
        "passes_per_run": PASSES,
        "unit": "nanoseconds per pass over all scenarios",
        "host": {"platform": platform.platform(), "cpu": cpu},
        "versions": {
            "rustc": first_line("rustc", "--version"),
            "clang": first_line("clang", "--version"),
            "clang_flags": FLAGS,
            "python": platform.python_version(),
            "numpy": np.__version__,
            "scipy": scipy.__version__,
        },
        "timings": report,
        "rust_speedup": {
            k: report[k]["median_ns"] / report["rust"]["median_ns"]
            for k in ("clang", "numpy", "scipy_blas")
        },
    }
    (HERE / "results.json").write_text(
        json.dumps(record, indent=2, allow_nan=False) + "\n"
    )
    print("IR add-on parity passed. Rust speedups", record["rust_speedup"])


if __name__ == "__main__":
    main()
