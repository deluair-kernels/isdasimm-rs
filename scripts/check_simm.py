"""Independent SIMM calculations for the CLI. ISDA Risk Data Standards 1.36 §3."""

import math
import subprocess
import sys
from pathlib import Path
from statistics import NormalDist
from tempfile import TemporaryDirectory

binary, calibration = sys.argv[1:]
version, *rows = Path(calibration).read_text().splitlines()
tables = {k: list(map(float, values)) for k, *values in map(str.split, rows)}
z = NormalDist().inv_cdf
header = "ProductClass,RiskType,Qualifier,Bucket,Label1,Label2,AmountUSD\n"


def check(text, expected, currency="USD"):
    with TemporaryDirectory() as tmp:
        file = Path(tmp) / "risks.csv"
        file.write_text(header + text)
        receipt = subprocess.check_output(
            [binary, "simm", calibration, currency, file], text=True
        )
    actual = float(receipt.splitlines()[-1].split()[1])
    if not math.isclose(actual, expected, rel_tol=2e-14, abs_tol=1e-12):
        raise ValueError(f"expected {expected}, got {actual}\n{receipt}")


def norm(x, y, rho):
    return math.hypot(x + rho * y, math.sqrt(1 - rho * rho) * y)


# §§3.1–3.3, 3.5–3.7 USD sensitivities. Recompute with the selected calibration.
ir = norm(4881 * tables["ir"][7], 6968 * tables["flat"][0], tables["rates_corr"][1])
fx = 92320 * tables["fx"][0]
credit = 4939 * tables["q"][2]


def option(i, name, bucket, spot, vega, days):
    rw = tables[name][bucket - 1]
    raw = vega * rw * math.sqrt(365 / 14) / z(0.99)
    return spot * rw + raw * (
        tables["hvr"][i - 2] * tables["vrw"][i] + z(0.995) ** 2 * 7 / days
    )


equity = option(3, "eq", 11, 84498, 59578, 365)
commodity = option(4, "com", 12, 66124, 23754, 365 / 4)
check(
    """RatesFX,Risk_IRCurve,USD,1,5y,Libor3m,-4881
RatesFX,Risk_Inflation,USD,,,,-6968
RatesFX,Risk_FX,EUR,,,,-92320
RatesFX,Risk_FX,USD,,,,99765
Credit,Risk_CreditQ,ISIN:XS1081333921,3,5y,,4939
Equity,Risk_Equity,FTSE100,11,,,84498
Equity,Risk_EquityVol,FTSE100,11,1y,,59578
Commodity,Risk_Commodity,Precious Metals Gold,12,,,66124
Commodity,Risk_CommodityVol,Precious Metals Gold,12,3m,,23754
""",
    norm(ir, fx, tables["classes"][5]) + credit + equity + commodity,
)

# Unit exposures isolate each method independently of any market observation.
for name, risk, i in [("q", "CreditVol", 1), ("nq", "CreditVolNonQ", 2)]:
    check(
        f"Credit,Risk_{risk},CDX,Residual,5y,,1\n",
        tables["vrw"][i] + z(0.995) ** 2 * 7 / (5 * 365),
    )
check(
    "Credit,Risk_BaseCorr,CDX IG,,,,1\nCredit,Risk_BaseCorr,iTraxx Main,,,,-1",
    tables["base"][0] * math.sqrt(2 - 2 * tables["base"][1]),
)
check(
    "RatesFX,Risk_IRVol,USD,,2w,,1",
    tables["vrw"][0] + 0.5 * (z(0.995) / tables["hvr"][0]) ** 2,
)
check(
    "RatesFX,Risk_FXVol,EURUSD,,2w,,1",
    fx
    / 92320
    * math.sqrt(365 / 14)
    / z(0.99)
    * (tables["vrw"][5] * tables["hvr"][3] + 0.5 * z(0.995) ** 2),
)
check(
    "Equity,Risk_EquityVol,VIX,12,1y,,1",
    tables["eq"][11]
    * math.sqrt(365 / 14)
    / z(0.99)
    * tables["hvr"][1]
    * tables["vrw"][6],
)
threshold = tables["ir_d"][1] * 1e6
check(
    f"RatesFX,Risk_Inflation,EUR,,,,{4 * threshold}\nRatesFX,Risk_XCcyBasis,EUR,,,,1",
    norm(8 * threshold * tables["flat"][0], tables["flat"][1], tables["rates_corr"][2]),
)
high = "BRL" if version == "2.6" else "ARS"
check(f"RatesFX,Risk_FX,{high},,,,1", tables["fx"][2])
check("RatesFX,Risk_FX,USD,,,,1", tables["fx"][1], high)
check(
    "Credit,Risk_CreditNonQ,ABX,1,5y,,1\nCredit,Risk_CreditNonQ,CMBX,2,1y,,-1",
    norm(tables["nq"][0], -tables["nq"][1], tables["nq_corr"][4]),
)
check("RatesFX,Risk_FXVol,EURUSD,,1y,,1\nRatesFX,Risk_FXVol,USDEUR,,1y,,-1", 0)
check(
    "Credit,Risk_CreditQ,CDX,Residual,5y,,1\nCredit,Risk_CreditQ,ISIN:XS1081333921,3,5y,,1",
    tables["q"][-1] + tables["q"][2],
)
check(
    "RatesFX,Risk_Inflation,USD,,,,1\nRatesFX,Risk_Inflation,JPY,,,,-1",
    tables["flat"][0] * math.sqrt(2 - 2 * tables["rates_corr"][3]),
)
check(
    "RatesFX,Risk_FX,EUR,,,,1\n,Param_ProductClassMultiplier,RatesFX,,,,2\n,Param_AddOnNotionalFactor,FX,,,,5\nRatesFX,Notional,FX,,,,-1",
    2 * tables["fx"][0] + 0.05,
)
check(
    "Commodity,Risk_Commodity,Silver,12,,,1\nCommodity,Risk_Commodity,Gold,12,,,-1",
    tables["com"][11] * math.sqrt(2 - 2 * tables["com_corr"][11]),
)

# Curvature weights must be applied before expiry netting. Vega cancels here.
check(
    "Equity,Risk_EquityVol,X,5,2w,,1\nEquity,Risk_EquityVol,X,5,1y,,-1",
    tables["eq"][4] * math.sqrt(365 / 14) / z(0.99) * (0.5 - 7 / 365) * z(0.995) ** 2,
)
# A trade in another product must not offset this FX exposure.
check("RatesFX,Risk_FX,EUR,,,,1\nEquity,Risk_FX,EUR,,,,-1", 2 * tables["fx"][0])
check(
    "RatesFX,Risk_FX,EUR,,,,1e20\nRatesFX,Risk_FX,EUR,,,,1\nRatesFX,Risk_FX,EUR,,,,-1e20",
    tables["fx"][0],
)
check("RatesFX,Notional,Other,,,,100000000\n,Param_AddOnFixedAmount,,,,,456", 456)
# Credit concentration is shared across payment currencies and vertices.
t = tables["q_d"][1] * 1e6
check(
    f"Credit,Risk_CreditQ,A,3,1y,USD,{5 * t}\nCredit,Risk_CreditQ,A,3,5y,EUR,{-t}",
    norm(10 * t, -2 * t, tables["q_corr"][0]) * tables["q"][2],
)
# Two non-unit concentration factors adjust the cross term by their ratio.
t = tables["eq_d"][1] * 1e6
check(
    f"Equity,Risk_Equity,A,5,,,{4 * t}\nEquity,Risk_Equity,B,5,,,{-9 * t}",
    norm(8 * t, -27 * t, tables["eq_corr"][4] * 2 / 3) * tables["eq"][4],
)
# Cross-bucket IR ratio and same-tenor subcurve offsets.
t = tables["ir_d"][1] * 1e6
check(
    f"RatesFX,Risk_IRCurve,USD,1,1y,OIS,{4 * t}\nRatesFX,Risk_IRCurve,EUR,1,1y,OIS,{-t}",
    norm(8 * t, -t, tables["rates_corr"][3] / 2) * tables["ir"][4],
)
check(
    "RatesFX,Risk_IRCurve,USD,1,1y,OIS,1\nRatesFX,Risk_IRCurve,USD,1,1y,Libor3m,-1",
    norm(1, -1, tables["rates_corr"][0]) * tables["ir"][4],
)
print(f"SIMM {version} CLI parity passed")
