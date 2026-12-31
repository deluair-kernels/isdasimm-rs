//! SIMM sections B through L. Amounts and outputs are in USD.
pub use crate::calibration::Calibration;
use crate::{NetSum, crif::Record};
use std::collections::BTreeMap;
pub const PRODUCTS: [&str; 4] = ["RatesFX", "Credit", "Equity", "Commodity"];
pub const RISKS: [&str; 6] = ["IR", "CreditQ", "CreditNonQ", "Equity", "Commodity", "FX"];
const TENORS: [&str; 12] = [
    "2w", "1m", "3m", "6m", "1y", "2y", "3y", "5y", "10y", "15y", "20y", "30y",
];
const DAYS: [f64; 12] = [
    14.,
    365. / 12.,
    365. / 4.,
    365. / 2.,
    365.,
    730.,
    1095.,
    1825.,
    3650.,
    5475.,
    7300.,
    10950.,
];
const Z99: f64 = 2.3263478740408408;
const Z995: f64 = 2.5758293035489004;
#[derive(Debug, Default)]
pub struct Margin {
    /// Product, risk, then delta / vega / curvature / base correlation.
    pub components: [[[f64; 4]; 6]; 4],
    pub products: [f64; 4],
    pub additional: f64,
    pub unmatched_notionals: usize,
    pub total: f64,
    pub buckets: Vec<BucketMargin>,
}
#[derive(Debug)]
pub struct BucketMargin {
    component: (usize, usize, usize),
    index: usize,
    residual: bool,
    pub product: &'static str,
    pub risk: &'static str,
    pub measure: &'static str,
    pub bucket: String,
    pub k: f64,
    pub s: f64,
    pub sum: f64,
    pub absolute: f64,
    pub max_concentration: f64,
}
#[derive(Clone, Copy, Debug, Ord, PartialOrd, Eq, PartialEq)]
enum Kind {
    Curve,
    Inflation,
    Basis,
    Spread,
    Spot,
    Base,
}
use Kind::*;
#[derive(Clone, Copy, Debug, Ord, PartialOrd, Eq, PartialEq)]
struct Factor<'a> {
    name: &'a str,
    kind: Kind,
    vertex: usize,
    label: &'a str,
    group: &'a str,
    fx: usize,
}
#[derive(Clone, Copy, Debug, Ord, PartialOrd, Eq, PartialEq)]
struct Bucket<'a> {
    currency: &'a str,
    index: usize,
    residual: bool,
}
#[derive(Default)]
struct Net {
    amount: NetSum,
    weight: f64,
    threshold: f64,
}
type Portfolio<'a> = BTreeMap<(usize, usize, usize, Bucket<'a>), BTreeMap<Factor<'a>, Net>>;

fn currency(s: &str) -> Result<(), String> {
    if s.len() != 3 || !s.bytes().all(|b| b.is_ascii_uppercase()) {
        return Err(format!("invalid currency {s}"));
    }
    Ok(())
}
fn rates_group(c: &str) -> usize {
    match c {
        "USD" | "EUR" | "GBP" => 1,
        "AUD" | "CAD" | "CHF" | "DKK" | "HKD" | "KRW" | "NOK" | "NZD" | "SEK" | "SGD" | "TWD" => 2,
        "JPY" => 3,
        _ => 0,
    }
}
fn fx_category(c: &str) -> usize {
    match c {
        "USD" | "EUR" | "JPY" | "GBP" | "AUD" | "CHF" | "CAD" => 0,
        "BRL" | "CNY" | "HKD" | "INR" | "KRW" | "MXN" | "NOK" | "NZD" | "RUB" | "SEK" | "SGD"
        | "TRY" | "ZAR" => 1,
        _ => 2,
    }
}
fn product(s: &str) -> Result<usize, String> {
    PRODUCTS
        .iter()
        .position(|&p| p == s)
        .ok_or_else(|| format!("invalid product {s}"))
}
fn number(s: &str, max: usize) -> Result<usize, String> {
    s.parse::<usize>()
        .ok()
        .filter(|i| (1..=max).contains(i))
        .map(|i| i - 1)
        .ok_or_else(|| format!("invalid bucket {s}"))
}

impl Calibration {
    fn high(&self, c: &str) -> usize {
        usize::from(
            matches!(c, "RUB" | "TRY") || c == if self.version == "2.6" { "BRL" } else { "ARS" },
        )
    }

    fn add<'a>(
        &self,
        book: &mut Portfolio<'a>,
        row: &Record<'a>,
        calc: &str,
    ) -> Result<(), String> {
        let k = row.key;
        let p = product(k.product)?;
        let (risk, kind, vol) = match k.risk {
            "Risk_IRCurve" => (0, Curve, false),
            "Risk_IRVol" => (0, Curve, true),
            "Risk_Inflation" => (0, Inflation, false),
            "Risk_InflationVol" => (0, Inflation, true),
            "Risk_XCcyBasis" => (0, Basis, false),
            "Risk_CreditQ" => (1, Spread, false),
            "Risk_CreditVol" => (1, Spread, true),
            "Risk_BaseCorr" => (1, Base, false),
            "Risk_CreditNonQ" => (2, Spread, false),
            "Risk_CreditVolNonQ" => (2, Spread, true),
            "Risk_Equity" => (3, Spot, false),
            "Risk_EquityVol" => (3, Spot, true),
            "Risk_Commodity" => (4, Spot, false),
            "Risk_CommodityVol" => (4, Spot, true),
            "Risk_FX" => (5, Spot, false),
            "Risk_FXVol" => (5, Spot, true),
            other => return Err(format!("unsupported risk {other}")),
        };
        let name = k.qualifier;
        if name.is_empty() {
            return Err("missing qualifier".into());
        }
        let t = if vol || matches!(kind, Curve | Spread) {
            let i = TENORS
                .iter()
                .position(|&s| s == k.label1)
                .ok_or("invalid tenor")?;
            if kind == Spread && !(4..=8).contains(&i) {
                return Err("invalid credit vertex".into());
            }
            i
        } else {
            if !k.label1.is_empty() {
                return Err("unexpected tenor".into());
            }
            0
        };
        let mut b = Bucket {
            currency: "",
            index: 0,
            residual: false,
        };
        let mut f = Factor {
            name,
            kind,
            vertex: if matches!(kind, Curve | Spread) { t } else { 0 },
            label: "",
            group: "",
            fx: 0,
        };
        if kind == Spread {
            f.label = k.label2;
            if risk == 2 {
                f.group = if k.group.is_empty() { name } else { k.group };
            }
        } else if kind == Curve && !vol {
            if !(matches!(
                k.label2,
                "OIS" | "Libor1m" | "Libor3m" | "Libor6m" | "Libor12m"
            ) || name == "USD" && matches!(k.label2, "Prime" | "Municipal"))
            {
                return Err(format!("unmapped IR subcurve {}", k.label2));
            }
            f.label = k.label2;
        } else if !k.label2.is_empty() {
            return Err("unexpected Label2".into());
        }
        if kind == Base {
            if !k.bucket.is_empty() {
                return Err("base correlation has no bucket".into());
            }
            let n = book
                .entry((p, risk, 3, b))
                .or_default()
                .entry(f)
                .or_default();
            n.amount.add(row.usd);
            n.weight = self.base[0];
            return Ok(());
        }
        let (rw, dt, vt) = match risk {
            0 => {
                currency(name)?;
                b.currency = name;
                let g = rates_group(name);
                let table = [2, 0, 0, 1][g];
                if !k.bucket.is_empty() && number(k.bucket, 3)? != table {
                    return Err("IR bucket contradicts currency".into());
                }
                let rw = match kind {
                    Inflation => self.flat[0],
                    Basis => self.flat[1],
                    _ => self.ir[12 * table + t],
                };
                (rw, self.ir_d[g], self.ir_v[g])
            }
            1..=4 => {
                let count = [0, 12, 2, 12, 17][risk];
                b.residual = k.bucket.eq_ignore_ascii_case("residual") && risk != 4;
                b.index = if b.residual {
                    count
                } else {
                    number(k.bucket, count)?
                };
                let i = b.index;
                match risk {
                    1 => (
                        self.q[i],
                        self.q_d[match i {
                            0 | 6 => 0,
                            12 => 2,
                            _ => 1,
                        }],
                        self.credit_v[0],
                    ),
                    2 => (self.nq[i], self.nq_d[i], self.credit_v[1]),
                    3 => {
                        let g = [0, 0, 0, 0, 1, 1, 1, 1, 2, 3, 4, 4, 5][i];
                        (self.eq[i], self.eq_d[g], self.eq_v[g])
                    }
                    _ => {
                        let g = [0, 1, 2, 2, 2, 3, 3, 4, 4, 5, 6, 7, 8, 8, 8, 9, 10][i];
                        (self.com[i], self.com_d[g], self.com_v[g])
                    }
                }
            }
            _ => {
                if !k.bucket.is_empty() {
                    return Err("FX has no numbered bucket".into());
                }
                if vol {
                    if !name.is_ascii() || name.len() != 6 {
                        return Err("expected FX pair".into());
                    }
                    let (a, z) = name.split_at(3);
                    currency(a)?;
                    currency(z)?;
                    if a == z {
                        return Err("identical currencies".into());
                    }
                    // FX volatility is quoted for the unordered currency pair.
                    f.name = a.min(z);
                    f.label = a.max(z);
                    let (x, y) = (fx_category(a), fx_category(z));
                    let g = [[0, 1, 2], [1, 3, 4], [2, 4, 5]][x][y];
                    (self.fx[2 * self.high(a) + self.high(z)], 0., self.fx_v[g])
                } else {
                    currency(name)?;
                    if name == calc {
                        return Ok(());
                    }
                    f.fx = self.high(name);
                    (
                        self.fx[2 * f.fx + self.high(calc)],
                        self.fx_d[fx_category(name)],
                        0.,
                    )
                }
            }
        };
        let mut insert = |measure, amount, weight, threshold| {
            let n = book
                .entry((p, risk, measure, b))
                .or_default()
                .entry(f)
                .or_default();
            n.amount.add(amount);
            n.weight = weight;
            n.threshold = threshold * 1e6;
        };
        if vol {
            let raw = if risk >= 3 {
                row.usd * rw * (365.0_f64 / 14.).sqrt() / Z99
            } else {
                row.usd
            };
            let vr = if risk >= 3 {
                raw * self.hvr[risk - 2]
            } else {
                raw
            };
            let vol_index = risk == 3 && b.index == 11;
            insert(1, vr, self.vrw[if vol_index { 6 } else { risk }], vt);
            if !vol_index {
                insert(2, raw * 7. / DAYS[t], 1., 0.);
            }
        } else {
            insert(0, row.usd, rw, dt)
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct Weighted<'a> {
    factor: Factor<'a>,
    w: f64,
    cr: f64,
}
fn corr(x: f64, curvature: bool) -> f64 {
    if curvature { x * x } else { x }
}
fn ratio(x: f64, y: f64) -> f64 {
    x.min(y) / x.max(y)
}
fn norm(q: f64, scale: f64) -> Result<f64, String> {
    if !q.is_finite() || !scale.is_finite() || q < -1e-12 * scale {
        return Err(format!("invalid quadratic form {q}"));
    }
    Ok(q.max(0.).sqrt())
}
fn tail(sum: f64, absolute: f64, k: f64) -> f64 {
    if absolute == 0. {
        return 0.;
    }
    let theta = (sum / absolute).min(0.);
    (sum + ((Z995 * Z995 - 1.) * (1. + theta) - theta) * k).max(0.)
}
// In ascending concentration order each preceding pair contributes w_i CR_i w_j / CR_j.
fn pairs(values: &[Weighted<'_>]) -> f64 {
    let (mut prefix, mut total) = (0., 0.);
    for v in values {
        total += prefix * (v.w / v.cr);
        prefix += v.w * v.cr;
    }
    total
}
fn group<'a>(v: &Weighted<'a>, risk: usize) -> &'a str {
    if risk == 2 {
        v.factor.group
    } else {
        v.factor.name
    }
}
impl Calibration {
    fn within(
        &self,
        r: usize,
        m: usize,
        b: Bucket<'_>,
        v: &mut [Weighted<'_>],
        high: usize,
    ) -> f64 {
        let curve = m == 2;
        let rho = |x| corr(x, curve);
        if r == 0 {
            let mut total = 0.;
            for (i, a) in v.iter().enumerate() {
                for z in &v[..i] {
                    let (x, y) = (a.factor, z.factor);
                    let c = match (x.kind, y.kind) {
                        (Basis, _) | (_, Basis) => self.rates_corr[2],
                        (Inflation, _) | (_, Inflation) => self.rates_corr[1],
                        _ => {
                            self.tenor[x.vertex * 12 + y.vertex]
                                * if x.label == y.label {
                                    1.
                                } else {
                                    self.rates_corr[0]
                                }
                        }
                    };
                    total += rho(c) * a.w * z.w;
                }
            }
            return total;
        }
        v.sort_unstable_by(|a, z| a.cr.total_cmp(&z.cr));
        if m == 3 {
            return pairs(v) * self.base[1];
        }
        match r {
            1 | 2 => {
                let c = if r == 1 {
                    &self.q_corr[..]
                } else {
                    &self.nq_corr[..]
                };
                let j = if b.residual { 2 } else { 0 };
                let same = rho(c[j]);
                let other = rho(c[j + 1]);
                let mut total = other * pairs(v);
                if same != other {
                    v.sort_unstable_by(|a, z| {
                        group(a, r)
                            .cmp(group(z, r))
                            .then_with(|| a.cr.total_cmp(&z.cr))
                    });
                    for sub in v.chunk_by(|a, z| group(a, r) == group(z, r)) {
                        total += (same - other) * pairs(sub);
                    }
                }
                total
            }
            3 => rho(self.eq_corr[b.index]) * pairs(v),
            4 => rho(self.com_corr[b.index]) * pairs(v),
            _ if m != 0 => rho(self.fx_vol[0]) * pairs(v),
            _ => {
                let c = if high == 0 {
                    self.fx_regular
                } else {
                    self.fx_high
                };
                let mut prefix = [0.; 2];
                let mut total = 0.;
                for x in v {
                    let g = x.factor.fx;
                    total += (c[2 * g] * prefix[0] + c[2 * g + 1] * prefix[1]) * (x.w / x.cr);
                    prefix[g] += x.w * x.cr;
                }
                total
            }
        }
    }

    fn across(&self, r: usize, i: usize, j: usize) -> f64 {
        match r {
            0 => self.rates_corr[3],
            1 => self.q_cross[12 * i + j],
            2 => self.nq_corr[4],
            3 => self.eq_cross[12 * i + j],
            4 => self.com_cross[17 * i + j],
            _ => unreachable!(),
        }
    }

    pub fn calculate(&self, rows: &[Record<'_>], calc: &str) -> Result<Margin, String> {
        currency(calc)?;
        let mut book = Portfolio::new();
        let mut out = Margin::default();
        let mut scales = [None; 4];
        let mut rates = BTreeMap::new();
        let mut notionals = BTreeMap::new();
        let mut assignments = BTreeMap::new();
        let mut products = BTreeMap::new();
        for row in rows {
            let k = row.key;
            let a = row.usd;
            if !a.is_finite() {
                return Err("non-finite sensitivity".into());
            }
            if !k.trade.is_empty()
                && k.risk.starts_with("Risk_")
                && products
                    .insert(k.trade, k.product)
                    .is_some_and(|p| p != k.product)
            {
                return Err(format!("multiple products for trade {}", k.trade));
            }
            match k.risk {
                "Param_ProductClassMultiplier" => {
                    if a < 1. || scales[product(k.qualifier)?].replace(a).is_some() {
                        return Err("invalid or duplicate multiplier".into());
                    }
                }
                "Param_AddOnFixedAmount" if a >= 0. => out.additional += a,
                "Param_AddOnNotionalFactor" => {
                    if a < 0.
                        || k.qualifier.is_empty()
                        || rates.insert(k.qualifier, a / 100.).is_some()
                    {
                        return Err("invalid or duplicate factor".into());
                    }
                }
                "Notional" => *notionals.entry(k.qualifier).or_insert(0.) += a.abs(),
                _ => self
                    .add(&mut book, row, calc)
                    .map_err(|e| format!("trade {} {}: {e}", k.trade, k.risk))?,
            }
        }
        for (name, value) in notionals {
            // Risk Data Standards 1.36 section 3: absent factor means zero.
            if let Some(rate) = rates.get(name) {
                out.additional += value * rate;
            } else {
                out.unmatched_notionals += 1;
            }
        }
        let mut weighted = Vec::new();
        for ((p, r, m, b), net) in book {
            fn concentration_key<'a>(f: &Factor<'a>, r: usize) -> (&'a str, &'a str) {
                (f.name, if r == 5 { f.label } else { "" })
            }
            let mut concentrations = BTreeMap::new();
            let mut sum = NetSum::default();
            let mut absolute = 0.;
            let mut diagonal = 0.;
            for (f, n) in &net {
                if (1..=4).contains(&r)
                    && m != 3
                    && assignments
                        .insert((p, r, f.name), (b, f.group))
                        .is_some_and(|prev| prev != (b, f.group))
                {
                    return Err(format!("inconsistent bucket or group for {}", f.name));
                }
                if !n.amount.value().is_finite() {
                    return Err("sensitivity net overflow".into());
                }
                if m < 2 && f.kind != Basis {
                    concentrations
                        .entry(concentration_key(f, r))
                        .or_insert_with(NetSum::default)
                        .add(n.amount.value());
                }
            }
            weighted.clear();
            let mut max_cr = 1.0_f64;
            for (f, n) in net {
                let cr = if m >= 2 || f.kind == Basis {
                    1.
                } else {
                    (concentrations[&concentration_key(&f, r)].value().abs() / n.threshold)
                        .sqrt()
                        .max(1.)
                };
                let w = n.amount.value() * n.weight * cr;
                max_cr = max_cr.max(cr);
                sum.add(w);
                absolute += w.abs();
                diagonal += w * w;
                weighted.push(Weighted { factor: f, w, cr });
            }
            let q = diagonal + 2. * self.within(r, m, b, &mut weighted, self.high(calc));
            let k = norm(q, diagonal)?;
            let sum = sum.value();
            let s = sum.clamp(-k, k);
            let label = if b.residual {
                "Residual".into()
            } else if r == 0 {
                b.currency.into()
            } else if r == 5 || m == 3 {
                "All".into()
            } else {
                (b.index + 1).to_string()
            };
            out.buckets.push(BucketMargin {
                component: (p, r, m),
                index: b.index,
                residual: b.residual,
                product: PRODUCTS[p],
                risk: RISKS[r],
                measure: ["Delta", "Vega", "Curvature", "BaseCorr"][m],
                bucket: label,
                k,
                s,
                sum,
                absolute,
                max_concentration: max_cr,
            });
        }
        for part in out.buckets.chunk_by(|a, b| a.component == b.component) {
            let (p, r, m) = part[0].component;
            let curve = m == 2;
            let (mut diag, mut cross, mut sum, mut absolute, mut residual) = (0., 0., 0., 0., 0.);
            for (i, x) in part.iter().enumerate() {
                if x.residual {
                    residual = if curve {
                        tail(x.sum, x.absolute, x.k)
                    } else {
                        x.k
                    };
                    continue;
                }
                diag += x.k * x.k;
                sum += x.sum;
                absolute += x.absolute;
                for y in &part[..i] {
                    if y.residual {
                        continue;
                    }
                    let gamma = self.across(r, x.index, y.index);
                    let g = if r == 0 && !curve {
                        ratio(x.max_concentration, y.max_concentration)
                    } else {
                        1.
                    };
                    cross += corr(gamma, curve) * g * x.s * y.s;
                }
            }
            let k = norm(diag + 2. * cross, diag)?;
            let mut charge = residual + if curve { tail(sum, absolute, k) } else { k };
            if r == 0 && curve {
                charge /= self.hvr[0].powi(2)
            }
            out.components[p][r][m] = charge;
        }
        for (p, classes) in out.components.iter().enumerate() {
            let im = classes.map(|v| v.iter().sum::<f64>());
            let mut q = 0.;
            for (i, x) in im.iter().enumerate() {
                for (j, y) in im.iter().enumerate() {
                    q += x * self.classes[i * 6 + j] * y;
                }
            }
            out.products[p] = norm(q, q.abs())?;
            out.additional += (scales[p].unwrap_or(1.) - 1.) * out.products[p];
        }
        out.total = out.products.iter().sum::<f64>() + out.additional;
        if !out.total.is_finite() {
            return Err("margin overflow".into());
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn prefix_matches_pairwise_concentration() {
        let factor = Factor {
            name: "EUR",
            kind: Spot,
            vertex: 0,
            label: "",
            group: "",
            fx: 0,
        };
        let v = [1., 1., 2., 3., 5., 8.].map(|cr| Weighted {
            factor,
            w: cr * (cr - 3.),
            cr,
        });
        let mut direct = 0.;
        for (i, a) in v.iter().enumerate() {
            for b in &v[..i] {
                direct += a.w * b.w * ratio(a.cr, b.cr)
            }
        }
        assert!((direct - pairs(&v)).abs() < 1e-12)
    }
    #[test]
    fn curvature_limits() {
        assert_eq!(tail(-1., 1., 1.), 0.);
        assert_eq!(tail(0., 0., 0.), 0.);
        assert_eq!(tail(1., 1., 1.), Z995 * Z995);
    }
    #[test]
    fn reject_unverified_calibration() {
        assert!(Calibration::parse("2.7").is_err())
    }
}
