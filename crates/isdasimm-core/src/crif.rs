//! One agreement, valuation date, direction and regulatory scope per input.
use crate::NetSum;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Ord, PartialOrd, Eq, PartialEq, Clone, Copy)]
pub struct Key<'a> {
    pub trade: &'a str,
    pub product: &'a str,
    pub risk: &'a str,
    pub qualifier: &'a str,
    pub bucket: &'a str,
    pub label1: &'a str,
    pub label2: &'a str,
    pub group: &'a str,
}
#[derive(Debug)]
pub struct Record<'a> {
    pub key: Key<'a>,
    pub usd: f64,
}

fn fields<'a>(line: &'a str, sep: char, out: &mut Vec<&'a str>) -> Result<(), String> {
    out.clear();
    let mut quoted = false;
    for raw in line.split(|ch| {
        if ch == '"' {
            quoted = !quoted;
        }
        !quoted && ch == sep
    }) {
        let x = raw.trim();
        let value = x
            .strip_prefix('"')
            .and_then(|s| s.strip_suffix('"'))
            .unwrap_or(x);
        if value.contains(['"', '\t', '\r']) {
            return Err("invalid or embedded CRIF quote or control character".into());
        }
        out.push(value);
    }
    Ok(())
}

pub fn parse(input: &str) -> Result<Vec<Record<'_>>, String> {
    Ok(parse_scoped(input)?.rows)
}

pub struct Portfolio<'a> {
    pub rows: Vec<Record<'a>>,
    pub scope: BTreeMap<&'static str, &'a str>,
}

pub fn parse_scoped(input: &str) -> Result<Portfolio<'_>, String> {
    let mut lines = input.trim_start_matches('\u{feff}').lines();
    let header = lines.next().ok_or("missing CRIF header")?;
    let sep = if header.contains('\t') { '\t' } else { ',' };
    let mut names = Vec::new();
    fields(header, sep, &mut names)?;
    if names.iter().collect::<BTreeSet<_>>().len() != names.len() {
        return Err("duplicate CRIF column".into());
    }
    let index = |s: &str| names.iter().position(|&n| n == s);
    let required = |s: &str| index(s).ok_or_else(|| format!("missing {s}"));
    let (p, r, q, b, l, m) = (
        required("ProductClass")?,
        required("RiskType")?,
        required("Qualifier")?,
        required("Bucket")?,
        required("Label1")?,
        required("Label2")?,
    );
    let mut result = Vec::new();
    let mut scope = BTreeMap::new();
    if index("AmountUSD").is_none()
        && (index("Amount").is_none() || index("AmountCurrency").is_none())
    {
        return Err("missing amount columns".into());
    }
    let [model, trade, group, usd_col, amount, ccy] = [
        "IMModel",
        "TradeID",
        "GroupName",
        "AmountUSD",
        "Amount",
        "AmountCurrency",
    ]
    .map(index);
    let scope_fields = [
        "PortfolioID",
        "NettingSetNumber",
        "ValuationDate",
        "CounterpartyID",
        "CollectRegulations",
        "PostRegulations",
        "AgreementID",
        "Direction",
    ]
    .into_iter()
    .filter_map(|name| Some((name, index(name)?)))
    .collect::<Vec<_>>();
    let mut f = Vec::with_capacity(names.len());
    for (i, line) in lines.enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let err = |s: &str| format!("CRIF line {}: {s}", i + 2);
        fields(line, sep, &mut f).map_err(|e| err(&e))?;
        if f.len() != names.len() {
            return Err(err("wrong field count"));
        }
        let get = |col: Option<usize>| col.map_or("", |j| f[j]);
        if !matches!(get(model), "" | "SIMM") {
            return Err(err("expected SIMM"));
        }
        for &(name, j) in &scope_fields {
            let v = f[j];
            if !v.is_empty() && scope.insert(name, v).is_some_and(|old| old != v) {
                return Err(err("mixed valuation or agreement scope"));
            }
        }
        let scalar = matches!(
            f[r],
            "Param_ProductClassMultiplier" | "Param_AddOnNotionalFactor"
        );
        let value = match get(usd_col) {
            "" if get(ccy) == "USD" || scalar => get(amount),
            s => s,
        };
        let usd = value
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
            .ok_or_else(|| err("invalid USD amount"))?;
        if (get(ccy) == "USD" || scalar)
            && !get(amount).is_empty()
            && get(amount).parse::<f64>() != Ok(usd)
        {
            return Err(err("inconsistent USD amounts"));
        }
        if f[r].is_empty() {
            return Err(err("missing RiskType"));
        }
        result.push(Record {
            key: Key {
                trade: get(trade),
                product: f[p],
                risk: f[r],
                qualifier: f[q],
                bucket: f[b],
                label1: f[l],
                label2: f[m],
                group: get(group),
            },
            usd,
        });
    }
    Ok(Portfolio {
        rows: result,
        scope,
    })
}

#[derive(Debug)]
pub struct Difference<'a> {
    pub key: Key<'a>,
    pub left: Option<f64>,
    pub right: Option<f64>,
}
pub fn diff<'a>(left: &[Record<'a>], right: &[Record<'a>]) -> Result<Vec<Difference<'a>>, String> {
    diff_with_tolerance(left, right, 0.)
}

/// Reject conflicting metadata before comparing two independent input files.
pub fn reconcile<'a>(
    left: &'a str,
    right: &'a str,
    tolerance: f64,
) -> Result<Vec<Difference<'a>>, String> {
    let a = parse_scoped(left)?;
    let b = parse_scoped(right)?;
    for (key, value) in a.scope {
        if b.scope.get(key).is_some_and(|v| *v != value) {
            return Err(format!("different CRIF scope: {key}"));
        }
    }
    diff_with_tolerance(&a.rows, &b.rows, tolerance)
}

/// Absolute tolerance applies only to keys present on both sides.
pub fn diff_with_tolerance<'a>(
    left: &[Record<'a>],
    right: &[Record<'a>],
    tolerance: f64,
) -> Result<Vec<Difference<'a>>, String> {
    if !tolerance.is_finite() || tolerance < 0. {
        return Err("invalid tolerance".into());
    }
    let mut amounts = BTreeMap::<_, [Option<NetSum>; 2]>::new();
    for (i, rows) in [left, right].iter().enumerate() {
        for row in *rows {
            amounts.entry(row.key).or_default()[i]
                .get_or_insert_default()
                .add(row.usd);
        }
    }
    let mut differences = vec![];
    for (key, sums) in amounts {
        let [left, right] = sums.map(|s| s.map(NetSum::value));
        let delta = left.unwrap_or_default() - right.unwrap_or_default();
        if !delta.is_finite() {
            return Err("non-finite CRIF sum or difference".into());
        }
        if left.is_none() || right.is_none() || delta.abs() > tolerance {
            differences.push(Difference { key, left, right });
        }
    }
    Ok(differences)
}

#[cfg(test)]
mod tests {
    use super::*;
    const HEADER: &str = "ProductClass,RiskType,Qualifier,Bucket,Label1,Label2,AmountUSD\n";
    #[test]
    fn reconcile_duplicates_and_missing_zero() {
        let a = format!(
            "{HEADER}RatesFX,Risk_FX,EUR,,,,-92320\nRatesFX,Risk_FX,EUR,,,,-138481\nRatesFX,Risk_FX,USD,,,,0"
        );
        let b = format!("{HEADER}RatesFX,Risk_FX,EUR,,,,-230801");
        let d = diff(&parse(&a).unwrap(), &parse(&b).unwrap()).unwrap();
        assert_eq!(d.len(), 1);
        assert_eq!((d[0].left, d[0].right), (Some(0.), None));
    }
    #[test]
    fn invalid_rows() {
        for row in [
            "RatesFX,Risk_FX,EUR,,,,NaN",
            "RatesFX,Risk_FX,USD,,,",
            "RatesFX,Risk_FX,USD,,,,1,2",
        ] {
            assert!(parse(&format!("{HEADER}{row}")).is_err())
        }
    }

    #[test]
    fn scope_tolerance_and_offsets() {
        let a = format!(
            "{HEADER}RatesFX,Risk_FX,EUR,,,,1e20\nRatesFX,Risk_FX,EUR,,,,1\nRatesFX,Risk_FX,EUR,,,,-1e20"
        );
        let b = format!("{HEADER}RatesFX,Risk_FX,EUR,,,,1.001");
        assert_eq!(reconcile(&a, &b, 0.).unwrap()[0].left, Some(1.));
        assert!(reconcile(&a, &b, 0.01).unwrap().is_empty());
        assert_eq!(reconcile(&a, HEADER, 5.).unwrap().len(), 1);
        let dated = format!("ValuationDate,{HEADER}20260101,RatesFX,Risk_FX,EUR,,,,1");
        assert!(reconcile(&dated, &dated.replace("20260101", "20260102"), 0.).is_err());
        assert!(reconcile(&a, &a, f64::NAN).is_err());
    }
}
