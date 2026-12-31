# isdasimm-rs

Rust library and CLI for SIMM v2.6 and v2.7 sensitivity aggregation, CRIF reconciliation and Basel SA-CCR exposure at default. The calculations use Rust and the system math library. The curve readers use csv, flate2 and serde_json.

## Build and run

Use stable Rust with edition 2024 support and a Unix-like host. The calibration importer needs Python and Poppler's `pdftotext`. The full local gate also needs Clang, curl, Git, NumPy and SciPy. R runs automatically when Rscript is on PATH.

```sh
cargo build --release --bin isdasimm
curl -fsSL https://www.isda.org/a/2IOgE/ISDA_SIMM_v2.7_PUBLIC.pdf -o simm27.pdf
python3 scripts/calibrate.py simm27.pdf > v27.cal
target/release/isdasimm replay v27.cal data/gsw.csv.gz > target/ladder.csv
target/release/isdasimm vm data/gsw.csv.gz 0.001 > target/vm.csv

# With your own CRIF and netting-set files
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

Use one agreement, date, regulatory scope and direction per file. Input is UTF-8 TSV or simple CSV with headers `ProductClass RiskType Qualifier Bucket Label1 Label2 AmountUSD`. A USD `Amount` with `AmountCurrency` can supply a missing USD value. The calculation currency controls FX treatment. All amounts and reports remain in USD. Reconciliation nets duplicate keys by optional TradeID and the risk fields, retaining missing sides separately from zero. Differences are left minus right. An optional final absolute tolerance in reporting units suppresses small differences only when both sides exist. For example, use `diff ours.tsv theirs.tsv 0.01` for one cent on USD rows. This tolerance also applies to numeric parameters. The CLI rejects conflicting nonempty scope metadata, including dates, agreements and direction. Missing metadata cannot establish compatibility.

Each nonempty TradeID must belong to a single product for sensitivity rows. Unmatched notional groups contribute zero and appear in the report count, following the [Risk Data Standards example on page 20](https://www.isda.org/a/owEDE/risk-data-standards-v1-36-public.pdf). Fixed amounts are in USD. A notional factor of 5 means 5% of gross notional. A product multiplier of 1.1 adds 10% of that product’s margin.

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

Use `saccr FILE --no-ir-offsets` to sum absolute IR bucket totals after within-bucket netting (CRE52.57). Use `shared -7 first.txt second.txt` for a single collateral pool across legal netting sets under CRE52.75–76. Here the bank has posted 7 net. Each input must have a `U V 0` header. The calculation keeps positive and negative values separate for RC and sums each set’s unmargined PFE without allocating the common collateral. The CLI prints both RC terms and per-set PFEs.

Callers handle pricing, trade decomposition, legal netting eligibility, collateral haircuts and jurisdiction-specific rules. The library does not validate current regulatory applicability, implement Schedule IM or certify a portfolio for regulatory submission.

## Historical rate stress

[The Fed GSW extract](data/MANIFEST.md) has 17,093 dates and 30 zero yields per date. The replay excludes 6,841 incomplete curves. The first complete curve on 1985-11-25 initializes the book. The next 10,251 observations through 2026-12-18 produce 307,530 tenor-date valuations per pass. Consecutive observations can span holidays or gaps. The yield rows below use these same 10,251 dates.

These are hypothetical constant-maturity stresses. Only the yields are empirical. Dollar amounts below and in the replay CSVs are **USD millions**. The Fed curve is a single-curve proxy for USD OIS. There is no calendar ageing, historical CSA, realized margin or dealer position data.

- **Ladder** uses one zero-coupon swap per annual tenor t from 1 to 30. D = exp(−t × SVENY / 100). The fixed maturity payment is $1 million and the floating notional is yesterday’s D in millions. Pay fixed through year 5, receive fixed thereafter. For sign s = +1 on payers and −1 on receivers, PV is s times yesterday’s D minus s times today’s D. The analytic one-bp sensitivity is s × t × D × 0.0001. Split it linearly across adjacent SIMM vertices. Each historical pass applies one calibration to every date. Both EAD scenarios start with zero collateral, threshold, MTA and NICA. The margined variant uses ten business days of MPOR.
- **VM** follows 30 separate payer agreements, each with its original par notional fixed at the first D. Opening collateral is zero. When the absolute gap between value and collateral reaches the MTA ($1,000 here), a symmetric variation margin transfer resets collateral to that value by the next observation. RC and PFE are measured before settlement. The unmargined cap assumes zero collateral. Each date’s table entry sums 30 individually capped EADs.
- **Input** accepts CSV, gzip CSV and JSON arrays of objects with `Date` (strictly increasing YYYY-MM-DD) and `SVENY01` through `SVENY30`. Blank, NA, N/A, NaN and null yield fields exclude a date. Use JSON null for missing numbers. Malformed values and invalid dates fail. CRIF amounts remain mandatory. No regression is fitted, so rank selection and statistical standard errors do not enter either formula.

<!-- results -->
| Series | Min | Median | Max | Peak date | Last |
|---|---:|---:|---:|---|---:|
| 1y zero yield (%) | 0.055400 | 3.671900 | 9.802028 | 1989-03-21 | 4.710500 |
| 30y zero yield (%) | 1.250300 | 4.960200 | 10.733500 | 1985-12-02 | 5.547400 |
| Ladder PV | -1.079688 | 0.002682 | 0.890812 | 2020-03-06 | 0.007331 |
| SIMM 2.6 | 0.344452 | 0.970303 | 2.170623 | 2020-03-09 | 0.884483 |
| SIMM 2.7 | 0.325385 | 0.918985 | 2.058358 | 2020-03-09 | 0.837375 |
| Unmargined EAD | 0.234541 | 0.735337 | 2.666216 | 2020-03-06 | 0.683107 |
| Daily margined EAD | 0.030718 | 0.223908 | 1.672860 | 2020-03-06 | 0.212117 |
| VM paths, sum of capped EADs | 0.019867 | 0.020156 | 0.287715 | 1987-10-14 | 0.020531 |

### Same-host kernel measurements

| Book | Engine | Median ms | Engine time ÷ Rust | Max absolute error | Checksum | Absolute checksum error |
|---|---|---:|---:|---:|---:|---:|
| 2.6 | Rust | 0.256553 | 1.00× | 0 | 20900.519748882405 | 0 |
| 2.6 | Clang | 0.270980 | 1.06× | 0 | 20900.519748882405 | 0 |
| 2.6 | NumPy | 0.318944 | 1.24× | 8.88e-16 | 20900.519748882405 | 0 |
| 2.6 | R | 1.400000 | 5.46× | 8.88e-16 | 20900.519748882405 | 0 |
| 2.7 | Rust | 0.255539 | 1.00× | 0 | 20357.01309816621 | 0 |
| 2.7 | Clang | 0.263800 | 1.03× | 0 | 20357.01309816621 | 0 |
| 2.7 | NumPy | 0.320714 | 1.26× | 8.88e-16 | 20357.01309816621 | 0 |
| 2.7 | R | 1.400000 | 5.48× | 8.88e-16 | 20357.01309816621 | 0 |
| VM | Rust | 0.728995 | 1.00× | 0 | -67429.7665122925 | 0 |
| VM | Clang | 0.810875 | 1.11× | 0 | -67429.7665122925 | 0 |
| VM | NumPy | 16.045568 | 22.01× | 5.2e-18 | -67429.7665122925 | 0 |
| VM | R | 23.250000 | 31.89× | 5.2e-18 | -67429.7665122925 | 0 |
<!-- /results -->

[Raw samples and environment](benchmarks/results.json) were recorded on an Apple M4. Each number is a median of nine timed runs after two warmups. Ladder runs average 50 passes on one thread. VM runs average eight passes with four native workers in both Rust and C, including worker startup and joins. Python and R use array operations with BLAS limited to one thread. Their VM loops advance one observation at a time across all 30 tenors. Rust uses native CPU code generation, fat LTO and one codegen unit. Clang uses `-O3 -mcpu=native -ffp-contract=off -fno-math-errno`.

All engines start with identical discount factors checked against NumPy. Timing includes valuation, aggregation, output construction and finite checks. It excludes process startup, parsing, discounting, static coefficient setup and serialization. The receipt compares every output to Rust in USD millions and checks the sum of all four output columns with Python’s `math.fsum`. The checksum is a reproducibility check with no financial interpretation. A separate untimed pass reconstructs every observation with the general Rust APIs. The optimized ladder and VM workloads cover IR. They do not measure general CRIF throughput, options, or a commercial product. The 10× Python and R target is workload dependent.

## Local verification

Run `./scripts/verify.sh`. Set `PYTHON` to a scientific Python executable if needed. The script defaults to `/tmp/sota-venv/bin/python` then python3. It downloads the pinned ISDA PDFs into a temporary directory unless `SIMM_PDF_DIR` contains `simm26.pdf` and `simm27.pdf`. It tests both calibrations, runs both replays, remeasures the kernels and checks the saved receipt and tables without changing them. Use `UPDATE_RESULTS=1 ./scripts/verify.sh` to publish a new local receipt and refresh the tables. No hosted workflows are used.
