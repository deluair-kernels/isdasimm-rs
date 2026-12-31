use isdasimm_core::{crif, replay::History, saccr::*, simm::Calibration};
use std::{
    hint::black_box,
    io::{BufWriter, Write},
    time::Instant,
};

// Reconstruct each day independently through the general book APIs.
fn audit(cal: &Calibration, dfs: &[[f64; 30]], results: &[[f64; 4]]) -> Result<(), String> {
    let vertices = [1, 2, 3, 5, 10, 15, 20, 30];
    let labels = vertices.map(|t| format!("{t}y"));
    let mut worst = [0.0_f64; 4];
    for (days, actual) in dfs.windows(2).zip(results) {
        let mut dv = [0.; 8];
        let mut pv = 0.;
        let mut trades = Vec::with_capacity(30);
        for t in 1..=30 {
            let signed = if t <= 5 { 1. } else { -1. };
            let n = signed * days[0][t - 1];
            let mark = signed * days[1][t - 1];
            pv += n - mark;
            trades.push(Trade {
                asset: Asset::Ir,
                key: "USD",
                hedge: Hedge::Normal,
                notional: n,
                maturity: t as f64,
                start: 0.,
                end: t as f64,
                payoff: Payoff::Linear,
            });
            let sensitivity = 100. * mark * t as f64;
            match vertices.binary_search(&t) {
                Ok(i) => dv[i] += sensitivity,
                Err(i) => {
                    let w = (vertices[i] - t) as f64 / (vertices[i] - vertices[i - 1]) as f64;
                    dv[i - 1] += sensitivity * w;
                    dv[i] += sensitivity * (1. - w);
                }
            }
        }
        let risks = std::array::from_fn::<_, 8, _>(|i| crif::Record {
            key: crif::Key {
                trade: "",
                product: "RatesFX",
                risk: "Risk_IRCurve",
                qualifier: "USD",
                bucket: "1",
                label1: &labels[i],
                label2: "OIS",
                group: "",
            },
            usd: dv[i],
        });
        let simm = cal.calculate(&risks, "USD")?.total / 1e6;
        let u = NettingSet {
            value: pv,
            collateral: 0.,
            margin: None,
        };
        let m = NettingSet {
            margin: Some(Margin {
                threshold: 0.,
                mta: 0.,
                nica: 0.,
                estimated_days: 10.,
                remargin_days: 1,
                illiquid: false,
                disputed: false,
                unmargined_collateral: 0.,
            }),
            ..u
        };
        let expected = [
            pv,
            simm,
            calculate(&trades, u)?.ead,
            calculate(&trades, m)?.ead,
        ];
        for i in 0..4 {
            worst[i] = worst[i].max((expected[i] - actual[i]).abs());
            assert!(worst[i] <= 1e-10, "{actual:?} != {expected:?}");
        }
    }
    eprintln!("{worst:?}");
    Ok(())
}

fn audit_vm(df: &[[f64; 30]], out: &[[f64; 4]]) -> Result<(), String> {
    let mut worst = [0.0_f64; 4];
    for (j, series) in out.chunks(df.len() - 1).enumerate() {
        let t = (j + 1) as f64;
        let trade = Trade {
            asset: Asset::Ir,
            key: "USD",
            hedge: Hedge::Normal,
            notional: df[0][j],
            maturity: t,
            start: 0.,
            end: t,
            payoff: Payoff::Linear,
        };
        let mut collateral = 0.;
        for (day, actual) in df[1..].iter().zip(series) {
            let value = trade.notional - day[j];
            let margin = Some(Margin {
                threshold: 0.,
                mta: 0.001,
                nica: 0.,
                estimated_days: 10.,
                remargin_days: 1,
                illiquid: false,
                disputed: false,
                unmargined_collateral: 0.,
            });
            let x = calculate(
                &[trade],
                NettingSet {
                    value,
                    collateral,
                    margin,
                },
            )?;
            for (i, y) in [collateral, x.rc, x.pfe, x.ead].iter().enumerate() {
                worst[i] = worst[i].max((y - actual[i]).abs());
                assert!(worst[i] <= 1e-10);
            }
            if (value - collateral).abs() >= 0.001 {
                collateral = value;
            }
        }
    }
    eprintln!("{worst:?}");
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().collect();
    let c = Calibration::parse(&std::fs::read_to_string(&args[1])?)?;
    let h = History::load(&args[2])?;
    let book = h.prepare(&c);
    let vm = args.len() > 5;
    let paths = h.vm_paths();
    let mut results = vec![
        [0.; 4];
        if vm {
            paths.observations()
        } else {
            book.scenarios()
        }
    ];
    let runs = args[3].parse::<usize>()?;
    let passes = args[4].parse::<usize>()?;
    for r in 0..runs + 2 {
        let start = Instant::now();
        for _ in 0..passes {
            if vm {
                black_box(&paths).run(0.001, 4, black_box(&mut results))?;
            } else {
                black_box(&book).run(black_box(&mut results))?;
            }
            black_box(&results);
        }
        let elapsed = start.elapsed();
        if r >= 2 {
            eprintln!("{}", elapsed.as_nanos());
        }
    }
    if vm {
        audit_vm(h.discounts(), &results)?;
    } else {
        audit(&c, h.discounts(), &results)?;
    }
    let mut out = BufWriter::new(std::io::stdout().lock());
    for x in h
        .discounts()
        .iter()
        .flatten()
        .chain(results.iter().flatten())
    {
        out.write_all(&x.to_le_bytes())?;
    }
    out.flush()?;
    Ok(())
}
