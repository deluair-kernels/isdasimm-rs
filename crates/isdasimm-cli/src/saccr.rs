use isdasimm_core::saccr::{
    Asset, Hedge, IrOffsets, Margin, NettingSet, Payoff, Trade, calculate_with_offsets,
};

fn number(s: &str) -> Result<f64, String> {
    s.parse::<f64>().map_err(|_| format!("invalid number {s}"))
}

fn flag(s: &str) -> Result<bool, String> {
    match s {
        "1" => Ok(true),
        "0" => Ok(false),
        _ => Err("expected 0 or 1".into()),
    }
}

fn terms(line: &str) -> Result<NettingSet, String> {
    match line.split_whitespace().collect::<Vec<_>>().as_slice() {
        ["U", v, c] => Ok(NettingSet {
            value: number(v)?,
            collateral: number(c)?,
            margin: None,
        }),
        ["M", v, c, th, mta, nica, days, freq, illiquid, disputed, uc] => Ok(NettingSet {
            value: number(v)?,
            collateral: number(c)?,
            margin: Some(Margin {
                threshold: number(th)?,
                mta: number(mta)?,
                nica: number(nica)?,
                estimated_days: number(days)?,
                remargin_days: freq.parse().map_err(|_| "invalid remargin interval")?,
                illiquid: flag(illiquid)?,
                disputed: flag(disputed)?,
                unmargined_collateral: number(uc)?,
            }),
        }),
        _ => Err("invalid netting set header, expected U or M and its terms".into()),
    }
}

fn trade(line: &str) -> Result<Trade<'_>, String> {
    let fields = line.split_whitespace().collect::<Vec<_>>();
    let &[asset, key, set, n, m, s, e, ref payoff @ ..] = fields.as_slice() else {
        return Err("expected asset key set signedNotional M S E payoff".into());
    };
    let asset = match asset {
        "IR" => Asset::Ir,
        "FX" => Asset::Fx,
        "AAA" => Asset::Aaa,
        "AA" => Asset::Aa,
        "A" => Asset::A,
        "BBB" => Asset::Bbb,
        "BB" => Asset::Bb,
        "B" => Asset::B,
        "CCC" => Asset::Ccc,
        "IG" => Asset::Ig,
        "SG" => Asset::Sg,
        "EQ" => Asset::Equity,
        "INDEX" => Asset::EquityIndex,
        "POWER" => Asset::Electricity,
        "OILGAS" => Asset::OilGas,
        "METALS" => Asset::Metals,
        "AGRI" => Asset::Agricultural,
        "OTHER" => Asset::Other,
        _ => return Err(format!("unknown asset {asset}")),
    };
    let hedge = match set {
        "normal" => Hedge::Normal,
        "vol" => Hedge::Volatility,
        _ => Hedge::Basis(
            set.strip_prefix("basis:")
                .ok_or("expected normal, vol or basis:pair")?,
        ),
    };
    let payoff = match payoff {
        ["linear"] => Payoff::Linear,
        [kind @ ("call" | "put"), price, strike, expiry, shift] => Payoff::Option {
            call: *kind == "call",
            price: number(price)?,
            strike: number(strike)?,
            expiry: number(expiry)?,
            shift: number(shift)?,
        },
        [
            kind @ ("digital-call" | "digital-put"),
            price,
            strike,
            expiry,
            shift,
            payout,
        ] => Payoff::Digital {
            call: *kind == "digital-call",
            price: number(price)?,
            strike: number(strike)?,
            expiry: number(expiry)?,
            shift: number(shift)?,
            payout: number(payout)?,
        },
        ["tranche", a, d] => Payoff::Tranche {
            attachment: number(a)?,
            detachment: number(d)?,
        },
        _ => return Err("invalid payoff type or argument count".into()),
    };
    Ok(Trade {
        asset,
        key,
        hedge,
        notional: number(n)?,
        maturity: number(m)?,
        start: number(s)?,
        end: number(e)?,
        payoff,
    })
}

fn parse(input: &str) -> Result<(NettingSet, Vec<Trade<'_>>), String> {
    let mut lines = input
        .lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty());
    let set = terms(lines.next().ok_or("empty netting set")?.1)?;
    let trades = lines
        .map(|(i, line)| trade(line).map_err(|e| format!("line {}: {e}", i + 1)))
        .collect::<Result<Vec<_>, _>>()?;
    if trades.is_empty() {
        return Err("no trades".into());
    }
    Ok((set, trades))
}

pub fn shared(files: &[String], collateral: &str) -> Result<(), String> {
    let mut sets = Vec::new();
    for file in files {
        let (set, trades) = parse(file)?;
        if set.margin.is_some() || set.collateral != 0. {
            return Err("shared inputs must use U V 0".into());
        }
        sets.push((set.value, trades));
    }
    let x = isdasimm_core::saccr::shared_agreement(
        sets.iter().map(|(v, t)| (*v, t.as_slice())),
        number(collateral)?,
        IrOffsets::Recognise,
    )?;
    for (i, set) in x.sets.iter().enumerate() {
        println!("set_pfe\t{}\t{}", i + 1, set.pfe);
    }
    println!(
        "rc_held\t{}\nrc_posted\t{}\nrc\t{}\npfe\t{}\nead\t{}",
        x.rc_held,
        x.rc_posted,
        x.rc_held + x.rc_posted,
        x.pfe,
        x.ead
    );
    Ok(())
}

pub fn run(input: &str, offsets: IrOffsets) -> Result<(), String> {
    let (set, trades) = parse(input)?;
    let x = calculate_with_offsets(&trades, set, offsets)?;
    let a = x.addons;
    println!(
        "ir\t{}\nfx\t{}\ncredit\t{}\nequity\t{}\ncommodity\t{}\naddon\t{}",
        a.ir,
        a.fx,
        a.credit,
        a.equity,
        a.commodity,
        a.total()
    );
    println!("rc\t{}\nmultiplier\t{}\npfe\t{}", x.rc, x.multiplier, x.pfe);
    if let (Some(days), Some(cap)) = (x.mpor_days, x.unmargined_cap) {
        println!(
            "mpor_days\t{days}\nuncapped_ead\t{}\nunmargined_cap\t{cap}",
            x.uncapped_ead
        );
    }
    println!("ead\t{}", x.ead);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use isdasimm_core::saccr::calculate;
    // BIS CRE99.20–97, effective January 2023. All monetary values in USD thousands.
    const RATES: [&str; 3] = [
        "IR USD normal 10000 10 0 10 linear",
        "IR USD normal -10000 4 0 4 linear",
        "IR EUR normal 5000 11 1 11 put 0.06 0.05 1 0",
    ];
    const CREDIT: [&str; 3] = [
        "AA FirmA normal 10000 3 0 3 linear",
        "BBB FirmB normal -10000 6 0 6 linear",
        "IG CDX.IG normal 10000 5 0 5 linear",
    ];
    const COMMODITIES: [&str; 3] = [
        "OILGAS CrudeOil normal 10000 0.75 0 0 linear",
        "OILGAS CrudeOil normal -20000 2 0 0 linear",
        "METALS Silver normal 10000 5 0 0 linear",
    ];

    #[test]
    fn bis_cre99_five_netting_sets() {
        for (groups, header, addon, ead) in [
            (vec![RATES], "U 60 0", 347., 569.),
            (vec![CREDIT], "U -20 0", 282., 381.),
            (vec![COMMODITIES], "U 20 0", 3841., 5406.),
            (vec![RATES, CREDIT], "U 40 0", 629., 936.),
            (
                vec![RATES, COMMODITIES],
                "M 80 200 0 5 150 10 5 0 0 200",
                1401.,
                1879.,
            ),
        ] {
            let trades = groups
                .into_iter()
                .flatten()
                .map(|s| trade(s).unwrap())
                .collect::<Vec<_>>();
            let x = calculate(&trades, terms(header).unwrap()).unwrap();
            assert_eq!(x.addons.total().round(), addon, "{header}");
            assert_eq!(x.ead.round(), ead, "{header}");
        }
    }
}
