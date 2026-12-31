//! One agreement, valuation date, direction and regulatory scope per input.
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
    let mut f = Vec::with_capacity(names.len());
    for (i, line) in lines.enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        fields(line, sep, &mut f)?;
        let err = |s: &str| format!("CRIF line {}: {s}", i + 2);
        if f.len() != names.len() {
            return Err(err("wrong field count"));
        }
        let get = |s: &str| index(s).map_or("", |j| f[j]);
        if !matches!(get("IMModel"), "" | "SIMM") {
            return Err(err("expected SIMM"));
        }
        for name in [
            "PortfolioID",
            "NettingSetNumber",
            "ValuationDate",
            "CounterpartyID",
            "CollectRegulations",
            "PostRegulations",
        ] {
            let v = get(name);
            if !v.is_empty() && scope.insert(name, v).is_some_and(|old| old != v) {
                return Err(err("mixed valuation or agreement scope"));
            }
        }
        let value = match get("AmountUSD") {
            "" if get("AmountCurrency") == "USD" => get("Amount"),
            s => s,
        };
        let usd = value
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
            .ok_or_else(|| err("invalid USD amount"))?;
        if get("AmountCurrency") == "USD"
            && !get("Amount").is_empty()
            && get("Amount").parse::<f64>() != Ok(usd)
        {
            return Err(err("inconsistent USD amounts"));
        }
        if f[r].is_empty() {
            return Err(err("missing RiskType"));
        }
        result.push(Record {
            key: Key {
                trade: get("TradeID"),
                product: f[p],
                risk: f[r],
                qualifier: f[q],
                bucket: f[b],
                label1: f[l],
                label2: f[m],
                group: get("GroupName"),
            },
            usd,
        });
    }
    Ok(result)
}

#[derive(Debug)]
pub struct Difference<'a> {
    pub key: Key<'a>,
    pub left: Option<f64>,
    pub right: Option<f64>,
}
pub fn diff<'a>(left: &[Record<'a>], right: &[Record<'a>]) -> Result<Vec<Difference<'a>>, String> {
    let mut amounts = BTreeMap::<_, [Option<f64>; 2]>::new();
    for (i, rows) in [left, right].iter().enumerate() {
        for row in *rows {
            let v = amounts.entry(row.key).or_default()[i].get_or_insert(0.);
            *v += row.usd;
            if !v.is_finite() {
                return Err("non-finite CRIF sum".into());
            }
        }
    }
    Ok(amounts
        .into_iter()
        .filter_map(|(key, [left, right])| {
            (left != right).then_some(Difference { key, left, right })
        })
        .collect())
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
}
