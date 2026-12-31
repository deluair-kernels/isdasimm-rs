# isdasimm-rs

Rust library and CLI for SIMM v2.6 and v2.7 sensitivity aggregation, CRIF reconciliation and Basel SA-CCR exposure at default. Both crates have zero third-party Rust dependencies. Option deltas use the system math library.

## Build and run

Use stable Rust with edition 2024 support and a Unix-like host. The calibration importer needs Python and Poppler's `pdftotext`. The full local gate also needs Clang, uv, curl and Git.

```sh
cargo build --release --bin isdasimm
uv run --no-project python scripts/calibrate.py simm27.pdf > v27.cal
target/release/isdasimm simm v27.cal USD portfolio.tsv
target/release/isdasimm diff ours.tsv theirs.tsv
target/release/isdasimm saccr netting-set.txt
```

Supply the original [v2.6 PDF](https://www.isda.org/a/b4ugE/ISDA-SIMM_v2.6_PUBLIC.pdf) (effective 2 December 2023) or [v2.7 PDF](https://www.isda.org/a/2IOgE/ISDA_SIMM_v2.7_PUBLIC.pdf) (effective 7 December 2024). The importer checks the document SHA-256. Rust checks the resulting table fingerprint. A change in PDF edition or Poppler layout can require revalidation. Keep calibrations private. MIT covers the code only. ISDA's terms apply separately to its documents and model.

For library use, depend on the local package at `crates/isdasimm-core`.

```rust
use isdasimm_core::{crif, saccr, simm::Calibration};

fn margin(tables: &str, risks: &str) -> Result<f64, String> {
    let c = Calibration::parse(tables)?;
    let rows = crif::parse(risks)?;
    Ok(c.calculate(&rows, "USD")?.total)
}

fn exposure(trades: &[saccr::Trade<'_>], terms: saccr::NettingSet)
    -> Result<saccr::Exposure, String>
{
    saccr::calculate(trades, terms)
}
```

## SIMM and CRIF

Use one agreement, date, regulatory scope and direction per file. Input is UTF-8 TSV or simple CSV with headers `ProductClass RiskType Qualifier Bucket Label1 Label2 AmountUSD`. A USD `Amount` with `AmountCurrency` can supply a missing USD value. The calculation currency controls FX treatment. All amounts and reports remain in USD. Reconciliation nets duplicate keys by optional TradeID and the risk fields, retaining missing sides separately from zero. Differences are left minus right.

Follow [ISDA Risk Data Standards §2](https://www.isda.org/a/owEDE/risk-data-standards-v1-36-public.pdf) for sensitivity units. Supply mapped subcurves, tenors, buckets and issuer/seniority identifiers. Use Label2 to distinguish credit payment currencies. For CreditNonQ, set the optional `GroupName` column for tranches sharing a group. It defaults to Qualifier. IR and credit vegas already include volatility. Equity, commodity and FX vegas are per volatility point. Embedded quotes and multiline fields are unsupported.

- Net within RatesFX, Credit, Equity and Commodity separately. Apply weights and concentration `max(1, sqrt(abs(net)/threshold))`. IR basis is excluded from concentration.
- Form bucket norms with adjusted correlations and clip each signed sum to ±K. Aggregate across buckets, adding residual risk separately. Curvature weights expiries before netting, squares correlations and applies the 99.5% tail adjustment. IR curvature also divides by HVR².
- Combine delta, vega, curvature and qualifying credit base correlation within each risk class. Each product contributes `sqrt(IMᵀ ψ IM)` across the six classes. The report separates bucket and class results, product margins, section L adjustments and total.

## SA-CCR

The whitespace format represents one bilateral OTC netting set. All monetary fields share a reporting currency and scale. This [BIS CRE99 example](https://www.bis.org/committees/bcbs/basel-framework/standard/cre/99/inforce/2023-01-01/published/2020-03-27) gives EAD 569.47 in USD thousands.

```text
U 60 0
IR USD normal 10000 10 0 10 linear
IR USD normal -10000 4 0 4 linear
IR EUR normal 5000 11 1 11 put 0.06 0.05 1 0
```

Use `U V C` or `M V C threshold MTA NICA estimatedDays remarginDays illiquid disputed unmarginedC`. V is portfolio value, C is haircut-adjusted net collateral held. Supply the cap scenario's collateral separately. The two flags are 0 or 1 for the CRE52 elevated floor and dispute doubling rules. Days are business days, with 250 per year.

Each trade uses `asset key set signedNotional M S E payoff`. M is remaining maturity. S and E delimit the referenced IR or credit period. Use years and zero for unused dates. Supply converted notionals before duration adjustment and consistently oriented keys for currency, FX pair, reference entity, index or commodity type.

- Assets are `IR FX AAA AA A BBB BB B CCC IG SG EQ INDEX POWER OILGAS METALS AGRI OTHER`. IG and SG denote credit indices. INDEX denotes an equity index.
- Sets are `normal`, `vol` or `basis:pair` with a consistent basis identifier.
- Payoffs are `linear`, `call P K T shift`, `put P K T shift`, `digital-call P K T shift payout`, `digital-put P K T shift payout` or `tranche A D`. Use positive notionals for long positions, bought options and purchased tranche protection. P and K are underlying price and strike, T is expiry in years, shift is zero outside IR. Digital notional is the signed size of one replicating collar leg. A and D are attachment and detachment fractions.

[CRE52](https://www.bis.org/committees/bcbs/basel-framework/standard/cre/52/inforce/2023-01-01/published/2020-06-05) effective notionals combine adjusted notional, supervisory delta and maturity factor. Add-ons sum across hedging sets and asset classes. RC is the maximum of zero, V − C and, for margined sets, threshold + MTA − NICA. PFE multiplies aggregate add-on by the collateral multiplier with a 5% floor. EAD is 1.4 × (RC + PFE), capped at the unmargined scenario for margined sets.

Callers handle pricing, trade decomposition, legal netting eligibility, collateral haircuts and jurisdiction-specific rules. The library does not validate current regulatory applicability, implement Schedule IM or certify a portfolio for regulatory submission.

## Local verification and performance

Run `scripts/verify.sh`. It retrieves the two public PDFs into temporary storage unless `SIMM_PDF_DIR` points to a directory containing `simm26.pdf` and `simm27.pdf`. No hosted workflows are used.

[Measured results](benchmarks/results.json) on Apple M5 Max, 11 in-process samples after two warmups, 64 passes per sample. Each pass computes the CRE52 standard IR add-on across 8,192 deterministic scenarios with 16 currencies and three signed maturity buckets each. Timing excludes process startup, input conversion and trade bucketing.

| Implementation | Median µs/pass | Time relative to Rust |
|---|---:|---:|
| Rust release | 81.87 | 1.00× |
| Clang -O3 | 84.33 | 1.03× |
| Python / NumPy | 538.14 | 6.57× |
| Python / SciPy BLAS | 438.20 | 5.35× |

All four output vectors matched bit for bit. The ordered checksum was `0x1.bd115c04fa1dfp+35`. An independent SciPy Cholesky calculation checks the quadratic form within floating-point tolerance. These timings cover only the allocation-free IR kernel. Full portfolio calculations allocate grouping maps and audit output.
