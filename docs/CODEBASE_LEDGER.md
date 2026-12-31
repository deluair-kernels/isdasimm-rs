# Codebase ledger

## 2026-12-30 · Verified locally

| Module | Contract |
|---|---|
| `crates/isdasimm-core/src/crif.rs` | Borrowed CRIF fields, finite USD values, single scope per input. Trade-level reconciliation distinguishes absent and zero. |
| `scripts/calibrate.py`, `calibration.rs` | Original ISDA PDFs pinned by SHA-256. Poppler 26.12.0 layout checked with symmetric matrices and a version-specific FNV-1a output fingerprint for drift detection. |
| `simm.rs` | Product-separated netting. Thresholds converted from USD millions. Concentration-sorted prefix sums for non-IR pairs, direct IR correlations, separate residual tails and section L adjustments. |
| `saccr.rs` | CRE52 bilateral OTC. Current and cap scenarios share adjusted notionals. Signed offsets stay within hedging sets. The IR kernel preserves scalar summation order. |
| `crates/isdasimm-cli/src` | File adapters, tab-separated audit reports and the in-process benchmark driver. |

`scripts/verify.sh` exited 0. Release tests passed (10 library, 1 CLI). The five [BIS CRE99](https://www.bis.org/committees/bcbs/basel-framework/standard/cre/99/inforce/2023-01-01/published/2020-03-27) cases matched published rounded EADs of 569, 381, 5,406, 936 and 1,879 in USD thousands. Formatting and Clippy passed. No hosted workflow or tracked runner files.

`scripts/check_simm.py` checked both original calibrations against independently calculated totals from [ISDA risk examples](https://www.isda.org/a/owEDE/risk-data-standards-v1-36-public.pdf) and unit exposures. Checks include all six classes, index curvature exclusion, IR basis, FX groups, residuals, base correlation and additional margin. They reuse the extracted tables. Independent validation against licensed ISDA benchmark portfolios remains outstanding.

[Benchmark receipt](../benchmarks/results.json) records compiler versions, samples and vector digests. Rust, C, NumPy and SciPy BLAS matched exactly across 8,192 standard IR scenarios. The independent Cholesky norm passed relative tolerance 2e-15.
