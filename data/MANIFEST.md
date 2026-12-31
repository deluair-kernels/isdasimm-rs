# Nominal Treasury curves

The [Federal Reserve Board Gürkaynak, Sack and Wright nominal yield curve](https://www.federalreserve.gov/data/nominal-yield-curve.htm) is a staff research series subject to revision. [Source CSV](https://www.federalreserve.gov/data/yield-curve-tables/feds200628.csv) as staged in `/tmp/sota-data/feds200628.csv.gz`, through 2026-12-18. This identifies the snapshot by observation cutoff and digest. No retrieval timestamp was supplied.

| Object | Data rows | Columns | SHA-256 |
|---|---:|---:|---|
| Staged gzip (nine preamble lines before header) | 17,093 | 100 | `7bef895bfc687ab9ac9c801cc6548c934a184d08b7abc4a662ec8e9199eaa0e5` |
| [gsw.csv.gz](gsw.csv.gz) | 17,093 | 31 | `cef455b845479bfc234d89ed2e5cc25f597b2e82bbe0f345a3aaab0755e64357` |
| Decompressed CSV | 17,093 | 31 | `46288fdd176333d0019fa4525e19dd4447fc883589b75d0d85c3d87b8c280b01` |

Run `/tmp/sota-venv/bin/python scripts/extract.py` from the repository root to reproduce. Compressed bytes may depend on Python and zlib. The projection preserves all dates from 1961-06-14, the original text of SVENY01 through SVENY30 (annual continuously compounded zero yields in percent), and NA cells. Dates with any missing yield stay in the file but are excluded from the 30-tenor replay. Curves are estimates, not transactions. No bank positions or margin calls are present.
