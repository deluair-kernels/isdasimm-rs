# Codebase ledger

## 2026-12-30

| Component | Behavior and validation |
|---|---|
| [Curve reader and replay](../crates/isdasimm-core/src/replay.rs) | Reads the [Fed projection](../data/MANIFEST.md), CSV and JSON. Checks date order, missing observations and discount range. The ladder processes 64 dates at a time, overlapping one curve between blocks. Separate VM paths use scoped threads across tenors. Unit tests compare serial and parallel transfers. |
| [Calibration](../scripts/calibrate.py) and [tables](../crates/isdasimm-core/src/calibration.rs) | Pin both ISDA PDFs by SHA-256, check matrix symmetry, then fingerprint Poppler output for drift. The PDFs and extracted calibration files stay local. |
| [CRIF](../crates/isdasimm-core/src/crif.rs) | Resolves optional columns once per file. Reconciliation checks common nonempty scope identifiers and uses compensated duplicate sums. Missing sides stay visible even with a tolerance. Input uses borrowed UTF-8 fields with simple quoting. |
| [SIMM](../crates/isdasimm-core/src/simm.rs) | Four separate product classes, six risk classes, adjusted correlations, residual tails, curvature, base correlation and additional IM. Signed factor and concentration nets use compensated sums. Rejects multiple product assignments per TradeID. Reports unmatched notional groups. |
| [SA-CCR](../crates/isdasimm-core/src/saccr.rs) | One-pass current and cap trade aggregation with compensated bucket offsets. Supports both CRE52.57 IR offset choices and [CRE52.75–76](https://www.bis.org/committees/bcbs/basel-framework/standard/cre/52/inforce/2023-01-01/published/2020-06-05) shared collateral across separate legal sets. Checks posted and held cases. |
| [CLI](../crates/isdasimm-cli/src) | Includes the five [CRE99](https://www.bis.org/committees/bcbs/basel-framework/standard/cre/99/inforce/2023-01-01/published/2020-03-27) example checks, with rounded EADs of 569, 381, 5,406, 936 and 1,879 in USD thousands. The benchmark driver independently reconstructs general-engine inputs for every date. |

## Evidence and boundaries

- [Local gate](../scripts/verify.sh) checks tracked artifacts, formatting, Clippy, release tests, both calibration imports, historical CSV row counts, shared collateral, numerical parity and the recorded tables. The repository has no hosted workflow.
- [SIMM parity cases](../scripts/check_simm.py) reuse the imported tables and independently evaluate expected totals. They cover all six classes, expiry netting, concentration ratios, payment currencies, subcurves, product separation, FX volatility groups, residuals and section L. They do not constitute licensed ISDA benchmark validation.
- [Benchmark driver](../benchmarks/check.py) checks the discount inputs independently, records per-column differences, output digests, versions and nine samples per engine in [results.json](../benchmarks/results.json). [Report generator](../scripts/report.py) checks the source and data digests, recomputed checksums and README tables. No time threshold is enforced across different hardware.
- The previous benchmark used a deterministic 8,192-scenario grid and measured only a final quadratic form. The new stress uses 307,530 rate observations per workload. The positions and collateral terms are scenario assumptions. No certified dealer book, CRIF feed or commercial benchmark was available.
- General portfolio maps allocate for grouping and audit output. The dense ladder avoids allocations per block. The VM run creates workers per pass. The general calculator requires callers to decompose trades, assign risk factors, supply legal scopes and choose the appropriate collateral treatment. Multiple margin agreements inside one legal set, portfolio pricing, and jurisdiction-specific overrides remain outside these adapters.
