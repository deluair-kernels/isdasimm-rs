//! Basel CRE52, effective 1 January 2023. One bilateral OTC netting set
//! under one agreement. Times are years unless explicitly in business days.
use crate::NetSum;
use std::collections::BTreeMap;

const DAYS: f64 = 250.0;
const MIN_TERM: f64 = 10.0 / DAYS;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asset {
    Ir,
    Fx,
    Aaa,
    Aa,
    A,
    Bbb,
    Bb,
    B,
    Ccc,
    Ig,
    Sg,
    Equity,
    EquityIndex,
    Electricity,
    OilGas,
    Metals,
    Agricultural,
    Other,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Group {
    Ir,
    Fx,
    Credit,
    Equity,
    Energy,
    Metals,
    Agriculture,
    Other,
}

impl Asset {
    // CRE52.72 Table 2, group, supervisory factor, correlation, option volatility.
    fn params(self) -> (Group, f64, f64, f64) {
        use Asset::*;
        match self {
            Ir => (Group::Ir, 0.005, 0., 0.5),
            Fx => (Group::Fx, 0.04, 0., 0.15),
            Aaa | Aa => (Group::Credit, 0.0038, 0.5, 1.),
            A => (Group::Credit, 0.0042, 0.5, 1.),
            Bbb => (Group::Credit, 0.0054, 0.5, 1.),
            Bb => (Group::Credit, 0.0106, 0.5, 1.),
            B => (Group::Credit, 0.016, 0.5, 1.),
            Ccc => (Group::Credit, 0.06, 0.5, 1.),
            Ig => (Group::Credit, 0.0038, 0.8, 0.8),
            Sg => (Group::Credit, 0.0106, 0.8, 0.8),
            Equity => (Group::Equity, 0.32, 0.5, 1.2),
            EquityIndex => (Group::Equity, 0.2, 0.8, 0.75),
            Electricity => (Group::Energy, 0.4, 0.4, 1.5),
            OilGas => (Group::Energy, 0.18, 0.4, 0.7),
            Metals => (Group::Metals, 0.18, 0.4, 0.7),
            Agricultural => (Group::Agriculture, 0.18, 0.4, 0.7),
            Other => (Group::Other, 0.18, 0.4, 0.7),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Hedge<'a> {
    Normal,
    Volatility,
    Basis(&'a str),
}
impl Hedge<'_> {
    fn scale(self) -> f64 {
        match self {
            Self::Normal => 1.,
            Self::Volatility => 5.,
            Self::Basis(_) => 0.5,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Payoff {
    Linear,
    Option {
        call: bool,
        price: f64,
        strike: f64,
        expiry: f64,
        shift: f64,
    },
    /// CRE52.42(3). Supply the signed reporting-currency notional of one
    /// replicating collar leg in Trade, and the absolute cash payout here.
    Digital {
        call: bool,
        price: f64,
        strike: f64,
        expiry: f64,
        shift: f64,
        payout: f64,
    },
    Tranche {
        attachment: f64,
        detachment: f64,
    },
}

#[cfg_attr(unix, link(name = "m"))]
unsafe extern "C" {
    fn erfc(x: f64) -> f64;
}

impl Payoff {
    /// Long position. The sign for short positions is carried by Trade::notional.
    pub fn delta(self, asset: Asset) -> Result<f64, String> {
        match self {
            Self::Linear => Ok(1.),
            Self::Option {
                call,
                price,
                strike,
                expiry,
                shift,
            } => {
                let p = price + shift;
                let k = strike + shift;
                if ![p, k, expiry].iter().all(|&x| x.is_finite() && x > 0.)
                    || shift < 0.
                    || (shift != 0. && asset != Asset::Ir)
                {
                    return Err("invalid option inputs or non-IR shift".into());
                }
                let st = asset.params().3 * expiry.sqrt();
                let sign = if call { 1. } else { -1. };
                let log_ratio = if (p - k).abs() < 0.5 * k {
                    ((p - k) / k).ln_1p()
                } else {
                    p.ln() - k.ln()
                };
                let d = sign * (log_ratio / st + 0.5 * st);
                // SAFETY: C99 erfc takes a double by value and is defined for all real inputs.
                Ok(0.5 * sign * unsafe { erfc(-d * std::f64::consts::FRAC_1_SQRT_2) })
            }
            Self::Digital {
                call,
                price,
                strike,
                expiry,
                shift,
                payout,
            } => {
                if !payout.is_finite() || payout <= 0. || strike == 0. {
                    return Err("invalid digital payout or strike".into());
                }
                let leg = |k| {
                    Self::Option {
                        call,
                        price,
                        strike: k,
                        expiry,
                        shift,
                    }
                    .delta(asset)
                };
                let width = 0.05 * strike.abs();
                let diff = leg(strike - width)? - leg(strike + width)?;
                Ok(if call { diff } else { -diff })
            }
            Self::Tranche {
                attachment: a,
                detachment: d,
            } if asset.params().0 == Group::Credit && 0. <= a && a < d && d <= 1. => {
                Ok(15. / ((1. + 14. * a) * (1. + 14. * d)))
            }
            Self::Tranche { .. } => Err("expected credit tranche with 0 <= A < D <= 1".into()),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Trade<'a> {
    pub asset: Asset,
    /// Currency, consistently oriented FX pair, reference entity/index or commodity type.
    pub key: &'a str,
    pub hedge: Hedge<'a>,
    /// Reporting currency before duration adjustment. Positive for long,
    /// purchased options and purchased tranche protection.
    pub notional: f64,
    pub maturity: f64,
    pub start: f64,
    pub end: f64,
    pub payoff: Payoff,
}

#[derive(Clone, Copy, Debug)]
pub struct Margin {
    pub threshold: f64,
    pub mta: f64,
    pub nica: f64,
    pub estimated_days: f64,
    pub remargin_days: u32,
    pub illiquid: bool,
    /// Whether the doubling rule in CRE52.51(3) applies.
    pub disputed: bool,
    /// Net collateral after haircuts under the unmargined scenario.
    pub unmargined_collateral: f64,
}
#[derive(Clone, Copy, Debug)]
pub struct NettingSet {
    pub value: f64,
    pub collateral: f64,
    pub margin: Option<Margin>,
}

impl Margin {
    pub fn mpor(self, count: usize) -> Result<f64, String> {
        if ![self.estimated_days, self.threshold, self.mta]
            .iter()
            .all(|x| x.is_finite() && *x >= 0.)
            || self.remargin_days == 0
            || !self.nica.is_finite()
            || !self.unmargined_collateral.is_finite()
        {
            return Err("invalid margin terms".into());
        }
        let mut floor = 9. + f64::from(self.remargin_days);
        if count > 5000 || self.illiquid {
            floor = floor.max(20.)
        }
        if self.disputed {
            floor *= 2.
        }
        Ok(self.estimated_days.max(floor))
    }
}

/// CRE52.57. One row per standard IR hedging set in <1, 1–5, >5 year order.
#[inline]
pub fn ir_addon(buckets: &[[f64; 3]]) -> f64 {
    let charge = |[a, b, c]: [f64; 3]| {
        0.005 * (a * a + b * b + c * c + 1.4 * a * b + 1.4 * b * c + 0.6 * a * c).sqrt()
    };
    buckets.iter().copied().map(charge).sum()
}

#[derive(Default, Clone, Copy, Debug)]
pub struct Addons {
    pub ir: f64,
    pub fx: f64,
    pub credit: f64,
    pub equity: f64,
    pub commodity: f64,
}
impl Addons {
    pub fn total(self) -> f64 {
        self.ir + self.fx + self.credit + self.equity + self.commodity
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Exposure {
    pub addons: Addons,
    pub rc: f64,
    pub multiplier: f64,
    pub pfe: f64,
    pub mpor_days: Option<f64>,
    pub uncapped_ead: f64,
    pub unmargined_cap: Option<f64>,
    pub ead: f64,
}

/// CRE52.57 step 5 permits declining cross-maturity offsets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IrOffsets {
    Recognise,
    None,
}

fn aggregate<const N: usize>(
    trades: &[Trade],
    mpor: Option<f64>,
    offsets: IrOffsets,
) -> Result<[Addons; N], String> {
    // Accumulate current and cap scenarios together, sharing deltas and duration.
    let margined_mf = mpor.map(|days| 1.5 * (days / DAYS).sqrt());
    let mut rows = BTreeMap::new();
    let mut shifts = BTreeMap::new();
    for t in trades {
        if ![t.maturity, t.start, t.end]
            .iter()
            .all(|x| x.is_finite() && *x >= 0.)
            || !t.notional.is_finite()
            || t.key.trim().is_empty()
            || matches!(t.hedge,Hedge::Basis(s) if s.trim().is_empty())
        {
            return Err(format!("invalid trade for {}", t.key));
        }
        if let Payoff::Option { shift, .. } | Payoff::Digital { shift, .. } = t.payoff
            && t.asset == Asset::Ir
            && shifts.insert(t.key, shift).is_some_and(|s| s != shift)
        {
            return Err(format!("inconsistent IR shift for {}", t.key));
        }
        let group = t.asset.params().0;
        let duration = if matches!(group, Group::Ir | Group::Credit) {
            if t.end <= t.start {
                return Err(format!("expected E > S for {}", t.key));
            }
            ((-0.05 * t.start).exp() * (-0.05 * (t.end - t.start)).exp_m1() / (-0.05)).max(MIN_TERM)
        } else {
            1.
        };
        let unmargined = t.maturity.clamp(MIN_TERM, 1.).sqrt();
        let base = t.notional * duration * t.payoff.delta(t.asset)?;
        if !base.is_finite() {
            return Err(format!("adjusted notional overflow for {}", t.key));
        }
        let limit = match t.payoff {
            Payoff::Digital { payout, .. } => payout / (t.asset.params().1 * t.hedge.scale()),
            _ => f64::INFINITY,
        };
        let (asset, buckets) = rows
            .entry((group, t.hedge, t.key))
            .or_insert((t.asset, [[NetSum::default(); 3]; N]));
        if *asset != t.asset {
            return Err(format!("conflicting classifications for {}", t.key));
        }
        let i = if group != Group::Ir || t.end < 1. {
            0
        } else if t.end <= 5. {
            1
        } else {
            2
        };
        for (b, mf) in buckets
            .iter_mut()
            .zip([margined_mf.unwrap_or(unmargined), unmargined])
        {
            b[i].add((base * mf).clamp(-limit, limit));
        }
    }
    let mut out = [Addons::default(); N];
    let mut it = rows.into_iter().peekable();
    while let Some(&((group, hedge, _), _)) = it.peek() {
        let mut systematic = [0.; N];
        let mut residual = [0.; N];
        while let Some((_, (asset, buckets))) =
            it.next_if(|((g, h, _), _)| (*g, *h) == (group, hedge))
        {
            let (_, sf, rho, _) = asset.params();
            for (j, bucket) in buckets.iter().enumerate() {
                let d = &bucket.map(NetSum::value);
                match group {
                    Group::Ir => {
                        out[j].ir += hedge.scale()
                            * match offsets {
                                IrOffsets::Recognise => ir_addon(std::slice::from_ref(d)),
                                IrOffsets::None => 0.005 * d.iter().map(|x| x.abs()).sum::<f64>(),
                            }
                    }
                    Group::Fx => out[j].fx += hedge.scale() * sf * d[0].abs(),
                    _ => {
                        let x = d[0] * sf;
                        systematic[j] += rho * x;
                        residual[j] += (1. - rho * rho) * x * x;
                    }
                }
            }
        }
        for (j, a) in out.iter_mut().enumerate() {
            let addon = hedge.scale() * (systematic[j] * systematic[j] + residual[j]).sqrt();
            match group {
                Group::Ir | Group::Fx => {}
                Group::Credit => a.credit += addon,
                Group::Equity => a.equity += addon,
                _ => a.commodity += addon,
            }
        }
    }
    if !out.iter().all(|a| a.total().is_finite()) {
        return Err("add-on overflow".into());
    }
    Ok(out)
}

#[inline]
pub(crate) fn multiplier(net: f64, sum: f64) -> f64 {
    if net >= 0. {
        1.
    } else if sum == 0. {
        0.05
    } else {
        0.05 + 0.95 * ((net / sum) / 1.9).exp()
    }
}
#[inline]
pub(crate) fn zero_collateral_ead(net: f64, sum: f64) -> f64 {
    1.4 * (net.max(0.) + multiplier(net, sum) * sum)
}

fn exposure(
    addons: Addons,
    net: f64,
    floor: f64,
    mpor_days: Option<f64>,
) -> Result<Exposure, String> {
    if !net.is_finite() {
        return Err("invalid net value".into());
    }
    let sum = addons.total();
    let rc = net.max(0.).max(floor);
    let multiplier = multiplier(net, sum);
    let pfe = multiplier * sum;
    let uncapped_ead = 1.4 * (rc + pfe);
    if !uncapped_ead.is_finite() {
        return Err("exposure overflow".into());
    }
    Ok(Exposure {
        addons,
        rc,
        multiplier,
        pfe,
        mpor_days,
        uncapped_ead,
        unmargined_cap: None,
        ead: uncapped_ead,
    })
}

pub fn calculate(trades: &[Trade], set: NettingSet) -> Result<Exposure, String> {
    calculate_with_offsets(trades, set, IrOffsets::Recognise)
}
pub fn calculate_with_offsets(
    trades: &[Trade],
    set: NettingSet,
    offsets: IrOffsets,
) -> Result<Exposure, String> {
    let Some(m) = set.margin else {
        let [unmargined] = aggregate(trades, None, offsets)?;
        return exposure(unmargined, set.value - set.collateral, 0., None);
    };
    let mpor_days = Some(m.mpor(trades.len())?);
    let [current, unmargined] = aggregate(trades, mpor_days, offsets)?;
    let floor = m.threshold + m.mta - m.nica;
    if !floor.is_finite() {
        return Err("collateral floor overflow".into());
    }
    let mut result = exposure(current, set.value - set.collateral, floor, mpor_days)?;
    let cap = exposure(unmargined, set.value - m.unmargined_collateral, 0., None)?.ead;
    result.unmargined_cap = Some(cap);
    result.ead = result.ead.min(cap);
    Ok(result)
}

/// CRE52.75-76: one collateral pool covering distinct legal netting sets.
#[derive(Debug)]
pub struct SharedExposure {
    pub rc_held: f64,
    pub rc_posted: f64,
    pub pfe: f64,
    pub ead: f64,
    /// Unmargined calculation for each set, in input order, without allocation
    /// of the common pool. Only its PFE contributes to the agreement PFE.
    pub sets: Vec<Exposure>,
}
pub fn shared_agreement<'a>(
    sets: impl IntoIterator<Item = (f64, &'a [Trade<'a>])>,
    collateral: f64,
    offsets: IrOffsets,
) -> Result<SharedExposure, String> {
    if !collateral.is_finite() {
        return Err("invalid common collateral".into());
    }
    let mut details = vec![];
    let (mut positive, mut negative, mut pfe) =
        (NetSum::default(), NetSum::default(), NetSum::default());
    for (value, trades) in sets {
        if trades.is_empty() {
            return Err("empty netting set".into());
        }
        let x = calculate_with_offsets(
            trades,
            NettingSet {
                value,
                collateral: 0.,
                margin: None,
            },
            offsets,
        )?;
        positive.add(value.max(0.));
        negative.add(value.min(0.));
        pfe.add(x.pfe);
        details.push(x);
    }
    if details.is_empty() || !positive.value().is_finite() || !negative.value().is_finite() {
        return Err("empty agreement or aggregate value overflow".into());
    }
    let rc_held = (positive.value() - collateral.max(0.)).max(0.);
    let rc_posted = (negative.value() - collateral.min(0.)).max(0.);
    let pfe = pfe.value();
    let ead = 1.4 * (rc_held + rc_posted + pfe);
    if !ead.is_finite() {
        return Err("agreement exposure overflow".into());
    }
    Ok(SharedExposure {
        rc_held,
        rc_posted,
        pfe,
        ead,
        sets: details,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const UNIT: Trade<'static> = Trade {
        asset: Asset::Fx,
        key: "EURUSD",
        hedge: Hedge::Normal,
        notional: 1.,
        maturity: 1.,
        start: 0.,
        end: 0.,
        payoff: Payoff::Linear,
    };
    const UNMARGINED: NettingSet = NettingSet {
        value: 0.,
        collateral: 0.,
        margin: None,
    };
    const DAILY: Margin = Margin {
        threshold: 0.,
        mta: 0.,
        nica: 0.,
        estimated_days: 10.,
        remargin_days: 1,
        illiquid: false,
        disputed: false,
        unmargined_collateral: 0.,
    };

    #[test]
    fn hedge_offsets_and_separation() {
        for asset in [
            Asset::Fx,
            Asset::Equity,
            Asset::EquityIndex,
            Asset::Electricity,
        ] {
            let long = Trade { asset, ..UNIT };
            let short = Trade {
                notional: -1.,
                ..long
            };
            let base = calculate(&[long], UNMARGINED).unwrap().pfe;
            assert_eq!(calculate(&[long, short], UNMARGINED).unwrap().ead, 0.);
            for (hedge, scale) in [(Hedge::Volatility, 5.), (Hedge::Basis("x/y"), 0.5)] {
                let result = calculate(&[long, Trade { hedge, ..short }], UNMARGINED).unwrap();
                assert!((result.pfe - (1. + scale) * base).abs() < 1e-14);
            }
        }
    }

    #[test]
    fn maturity_floor_and_unmargined_cap() {
        assert_eq!(DAILY.mpor(5000).unwrap(), 10.);
        assert_eq!(DAILY.mpor(5001).unwrap(), 20.);
        assert_eq!(
            Margin {
                disputed: true,
                illiquid: true,
                ..DAILY
            }
            .mpor(1)
            .unwrap(),
            40.
        );
        let t = Trade {
            maturity: MIN_TERM / 2.,
            ..UNIT
        };
        let x = calculate(
            &[t],
            NettingSet {
                margin: Some(DAILY),
                ..UNMARGINED
            },
        )
        .unwrap();
        assert_eq!(x.unmargined_cap, Some(x.ead));
        assert!((x.ead - 1.4 * MIN_TERM.sqrt() * 0.04).abs() < 1e-14);
        assert!((x.uncapped_ead / x.ead - 1.5).abs() < 1e-14);
    }

    #[test]
    fn option_parity_and_full_tranche() {
        let delta = |call| {
            Payoff::Option {
                call,
                price: -0.01,
                strike: 0.,
                shift: 0.02,
                expiry: 1.,
            }
            .delta(Asset::Ir)
            .unwrap()
        };
        assert!((delta(true) - delta(false) - 1.).abs() < 1e-14);
        assert_eq!(
            Payoff::Tranche {
                attachment: 0.,
                detachment: 1.
            }
            .delta(Asset::Ig)
            .unwrap(),
            1.
        );
        assert!(
            Payoff::Tranche {
                attachment: 1.,
                detachment: 0.
            }
            .delta(Asset::Ig)
            .is_err()
        );
    }

    #[test]
    fn digital_collar_and_margin_floor() {
        let leg = |call| Trade {
            payoff: Payoff::Digital {
                call,
                price: 1.,
                strike: 1.,
                expiry: MIN_TERM,
                shift: 0.,
                payout: 0.001,
            },
            ..UNIT
        };
        assert_eq!(calculate(&[leg(true)], UNMARGINED).unwrap().pfe, 0.001);
        assert_eq!(
            calculate(&[leg(true), leg(false)], UNMARGINED).unwrap().pfe,
            0.
        );
        let m = Margin {
            threshold: 2.,
            mta: 1.,
            nica: 1.,
            ..DAILY
        };
        let x = calculate(
            &[UNIT],
            NettingSet {
                margin: Some(m),
                ..UNMARGINED
            },
        )
        .unwrap();
        assert_eq!(x.rc, 2.);
        assert!(x.ead < x.uncapped_ead);
    }

    #[test]
    fn reject_inconsistent_and_nonfinite() {
        let t = Trade {
            asset: Asset::Equity,
            ..UNIT
        };
        assert!(
            calculate(
                &[
                    t,
                    Trade {
                        asset: Asset::EquityIndex,
                        ..t
                    }
                ],
                UNMARGINED
            )
            .is_err()
        );
        assert!(
            calculate(
                &[Trade {
                    notional: f64::NAN,
                    ..UNIT
                }],
                UNMARGINED
            )
            .is_err()
        );
    }

    #[test]
    fn offsets_and_cancellation() {
        let a = Trade {
            asset: Asset::Ir,
            key: "USD",
            end: 1.,
            ..UNIT
        };
        let b = Trade {
            end: 5.,
            notional: -1.,
            ..a
        };
        let c = Trade { end: 5.000001, ..a };
        let book = [a, b, c];
        let without = calculate_with_offsets(&book, UNMARGINED, IrOffsets::None)
            .unwrap()
            .addons
            .ir;
        let standard = calculate(&book, UNMARGINED).unwrap().addons.ir;
        let dur = |t: f64| 20. * (1. - (-0.05 * t).exp());
        assert!((without - 0.005 * ((dur(1.) - dur(5.)).abs() + dur(c.end))).abs() < 1e-14);
        assert!(without > standard);
        let trades = [1e20, 1., -1e20].map(|notional| Trade { notional, ..UNIT });
        assert_eq!(calculate(&trades, UNMARGINED).unwrap().addons.fx, 0.04);
    }

    #[test]
    fn shared_collateral_does_not_net_trades_across_agreements() {
        let long = [UNIT];
        let short = [Trade {
            notional: -1.,
            ..UNIT
        }];
        let sets = [(10., long.as_slice()), (-3., short.as_slice())];
        let held = shared_agreement(sets, 6., IrOffsets::Recognise).unwrap();
        let posted = shared_agreement(sets, -7., IrOffsets::Recognise).unwrap();
        assert_eq!((held.rc_held, held.rc_posted), (4., 0.));
        assert_eq!((posted.rc_held, posted.rc_posted), (10., 4.));
        assert_eq!(held.pfe, posted.pfe);
        assert!(held.pfe > 0.04 && held.pfe < 0.08);
    }
}
