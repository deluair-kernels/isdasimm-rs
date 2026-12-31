"""Run in-process historical USD ladder kernels and validate every output."""

import gzip
import hashlib
import json
import math
import os
import platform
import shutil
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

for variable in (
    "OPENBLAS_NUM_THREADS",
    "VECLIB_MAXIMUM_THREADS",
    "OMP_NUM_THREADS",
    "MKL_NUM_THREADS",
):
    os.environ[variable] = "1"

import numpy as np
import scipy
from scipy.interpolate import interp1d

HERE = Path(__file__).resolve().parent
os.chdir(HERE.parent)
DATA = Path("data/gsw.csv.gz")
RUNS, PASSES = 9, 50
FLAGS = ["-O3", "-mcpu=native", "-ffp-contract=off", "-fno-math-errno"]
TARGET = Path(os.environ.get("CARGO_TARGET_DIR", "target")) / "release"
NAMES = ["value", "simm", "unmargined_ead", "margined_ead"]


def sha(data):
    return hashlib.sha256(data).hexdigest()


def python_run(df, rw, rho, threshold, paths, passes):
    prev, today = np.ascontiguousarray(df.T[:, :-1]), np.ascontiguousarray(df.T[:, 1:])
    t = np.arange(1, 31)
    sign = np.where(t <= 5, 1.0, -1.0)
    duration = sign * -np.expm1(-0.05 * t) / 0.05
    mapping = interp1d([1, 2, 3, 5, 10, 15, 20, 30], np.eye(8))(t) * (sign * t * 1e-4)

    def ead(v, a):
        mult = 0.05 + 0.95 * np.exp(np.minimum(v, 0.0) / a / 1.9)
        return 1.4 * (np.maximum(v, 0.0) + mult * a)

    def kernel():
        v = sign @ (prev - today)
        sens = mapping @ today
        weighted = sens * rw[:, None]
        q = np.sum((rho @ weighted) * weighted, axis=0)
        im = np.sqrt(q * np.maximum(1.0, np.abs(sens.sum(axis=0)) / threshold))
        b = duration[:5] @ prev[:5]
        c = duration[5:] @ prev[5:]
        a = 0.005 * np.sqrt(b * b + c * c + 1.4 * b * c)
        u = ead(v, a)
        result = np.column_stack((v, im, u, np.minimum(u, ead(v, 0.3 * a))))
        if not np.isfinite(result).all():
            raise ArithmeticError("invalid exposure")
        return result

    if paths:
        a = df[0] * 0.005 * np.abs(duration)

        def kernel():
            v = df[0] - df[1:]
            collateral = np.zeros_like(v)
            for i in range(1, len(v)):
                c = collateral[i - 1]
                mark = v[i - 1]
                collateral[i] = np.where(np.abs(mark - c) >= 0.001, mark, c)
            net = v - collateral
            rc = np.maximum(net, 0.001)
            pfe = 0.3 * a * (0.05 + 0.95 * np.exp(np.minimum(net, 0) / (0.3 * a) / 1.9))
            capped = np.minimum(1.4 * (rc + pfe), ead(v, a))
            result = np.stack([collateral.T, rc.T, pfe.T, capped.T], axis=-1).reshape(
                -1, 4
            )
            if not np.isfinite(result).all():
                raise ArithmeticError("invalid VM")
            return result

    times = []
    for i in range(RUNS + 2):
        start = time.perf_counter_ns()
        for _ in range(passes):
            out = kernel()
        elapsed = time.perf_counter_ns() - start
        if i >= 2:
            times.append(elapsed)
    return times, out


def line(*args):
    return subprocess.check_output(args, text=True).splitlines()[0]


def run(cal, tmp, paths=False):
    passes = 8 if paths else PASSES
    names = ["collateral", "rc", "pfe", "ead"] if paths else NAMES
    version, *rows = cal.read_text().splitlines()
    tables = {k: np.array(v, float) for k, *v in map(str.split, rows)}
    rw = tables["ir"][4:12]
    rho = tables["tenor"].reshape(12, 12)[4:, 4:]
    threshold = tables["ir_d"][1]
    curves = np.genfromtxt(DATA, delimiter=",", dtype=str, skip_header=1)
    yields = np.where(curves[:, 1:] == "NA", "nan", curves[:, 1:]).astype(float)
    keep = np.isfinite(yields).all(axis=1)
    dates = curves[keep, 0]
    n = len(dates) - 1
    args = [str(RUNS), str(passes)]
    if paths:
        args.append("vm")
    count = n * 30 if paths else n
    proc = subprocess.run(
        [TARGET / "bench", cal, DATA, *args], capture_output=True, check=True
    )
    *times, audit = proc.stderr.splitlines()
    blob = np.frombuffer(proc.stdout, "<f8")
    df = blob[: 30 * (n + 1)].reshape(-1, 30)
    np.testing.assert_allclose(
        df, np.exp(-yields[keep] * np.arange(1, 31) / 100), rtol=1e-15, atol=0
    )
    rust = blob[30 * (n + 1) :].reshape(count, 4)
    results = {"Rust": (list(map(int, times)), rust)}
    payload = b"".join(a.tobytes() for a in (rw, rho, threshold, df))
    c = tmp / "reference"
    subprocess.run(
        ["clang", *FLAGS, HERE / "reference.c", "-lm", "-pthread", "-o", c], check=True
    )
    ref = subprocess.run(
        [c, str(n), *args], input=payload, capture_output=True, check=True
    )
    results["Clang"] = (
        list(map(int, ref.stderr.splitlines())),
        np.frombuffer(ref.stdout, float).reshape(count, 4),
    )
    results["NumPy"] = python_run(df, rw, rho, threshold, paths, passes)
    if shutil.which("Rscript"):
        inp, out = tmp / "input", tmp / "output"
        inp.write_bytes(payload)
        times = subprocess.check_output(
            [
                "Rscript",
                "--vanilla",
                HERE / "reference.R",
                str(n),
                *args[:2],
                inp,
                out,
                *args[2:],
            ]
        )
        results["R"] = (
            list(map(int, times.splitlines())),
            np.fromfile(out).reshape(count, 4),
        )

    report = {}
    for name, (times, out) in results.items():
        if len(times) != RUNS or min(times) <= 0 or not np.isfinite(out).all():
            raise ValueError(name)
        samples = [t / passes / 1e6 for t in times]
        checksum = math.fsum(out.flat)
        error = abs(checksum - math.fsum(rust.flat))
        diffs = np.max(np.abs(out - rust), axis=0)
        if max(error, *diffs) > 1e-10:
            raise ArithmeticError((name, error, diffs))
        median = statistics.median(samples)
        report[name] = dict(
            samples_ms=samples,
            median_ms=median,
            rust_speedup=median / report["Rust"]["median_ms"] if report else 1.0,
            checksum=checksum,
            checksum_hex=checksum.hex(),
            checksum_abs_diff=error,
            max_abs_diff=float(max(diffs)),
            max_abs_by_field=dict(zip(names, diffs)),
            sha256_f64_le=sha(out.astype("<f8").tobytes()),
        )
    print(
        "VM" if paths else version,
        [
            (name, stats["median_ms"], stats["rust_speedup"])
            for name, stats in report.items()
        ],
    )
    stats = {}
    metrics = rust.reshape(30, n, 4).sum(axis=0) if paths else rust
    for key, values in zip(
        ["SVENY01_pct", "SVENY30_pct", *names],
        [yields[keep, 0][1:], yields[keep, -1][1:], *metrics.T],
    ):
        stats[key] = dict(
            min=float(values.min()),
            median=float(np.median(values)),
            max=float(values.max()),
            max_date=dates[1:][values.argmax()],
            last=float(values[-1]),
        )
    return dict(
        version="VM" if paths else version,
        calibration_sha256=None if paths else sha(cal.read_bytes()),
        passes=passes,
        native_threads=4 if paths else 1,
        complete=int(keep.sum()),
        skipped=int((~keep).sum()),
        scenarios=n,
        trades=n * 30,
        first_curve=dates[0],
        first_scenario=dates[1],
        last_scenario=dates[-1],
        summary=stats,
        general_engine_max_abs=dict(zip(names, json.loads(audit))),
        timings=report,
    )


def main():
    raw = DATA.read_bytes()
    for data in [raw, gzip.decompress(raw)]:
        if sha(data) not in Path("data/MANIFEST.md").read_text():
            raise ValueError("data digest not in manifest")
    os.environ["RUSTFLAGS"] = "-C target-cpu=native"
    subprocess.run(
        ["cargo", "build", "--locked", "--release", "--bin", "bench"], check=True
    )
    darwin = platform.system() == "Darwin"
    record = dict(
        kernel="30 USD zero-coupon swaps, PV, SIMM IR delta and both CRE52 EADs from discounts",
        vm_kernel="30 separate payer netting sets, MTA 0.001, previous collateral, RC, PFE, capped EAD",
        tolerance=1e-10,
        source_sha256={
            str(p): sha(p.read_bytes())
            for p in sorted(
                [
                    *Path("crates").rglob("*.rs"),
                    HERE.relative_to(Path.cwd()) / "check.py",
                    Path("benchmarks/reference.c"),
                    Path("benchmarks/reference.R"),
                    Path("Cargo.toml"),
                    Path("Cargo.lock"),
                ]
            )
        },
        units="ms per historical pass, USD millions, checksum math.fsum over all four columns",
        warmups=2,
        runs=RUNS,
        blas_threads=1,
        host=dict(
            platform=platform.platform(),
            logical_cpus=os.cpu_count(),
            cpu=line("sysctl", "-n", "machdep.cpu.brand_string")
            if darwin
            else platform.processor(),
            memory_bytes=int(line("sysctl", "-n", "hw.memsize")) if darwin else None,
        ),
        versions=dict(
            rustc=line("rustc", "-V"),
            rustflags=os.environ["RUSTFLAGS"],
            clang=line("clang", "--version"),
            clang_flags=FLAGS,
            python=platform.python_version(),
            numpy=np.__version__,
            scipy=scipy.__version__,
            R=line("Rscript", "--version") if shutil.which("Rscript") else None,
        ),
        data_sha256=sha(raw),
        csv_sha256=sha(gzip.decompress(raw)),
    )
    with tempfile.TemporaryDirectory() as tmp:
        record["books"] = [run(Path(p), Path(tmp)) for p in sys.argv[1:]]
        if record["books"]:
            record["books"].append(run(Path(sys.argv[1]), Path(tmp), True))
    if not record["books"]:
        raise SystemExit("pass calibration paths")
    target = Path(os.getenv("RESULTS_PATH", HERE / "results.json"))
    target.write_text(json.dumps(record, indent=2, allow_nan=False) + "\n")


if __name__ == "__main__":
    main()
