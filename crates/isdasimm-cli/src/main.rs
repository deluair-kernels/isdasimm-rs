mod saccr;
use isdasimm_core::{
    crif,
    simm::{Calibration, PRODUCTS, RISKS},
};
use std::{env, fs};
fn read(path: &str) -> Result<String, String> {
    fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))
}
fn main() -> Result<(), String> {
    let args = env::args().skip(1).collect::<Vec<_>>();
    match args.as_slice() {
        [cmd, c, paths @ ..] if cmd == "shared" && paths.len() >= 2 => {
            let files = paths
                .iter()
                .map(|p| read(p))
                .collect::<Result<Vec<_>, _>>()?;
            saccr::shared(&files, c)?;
        }
        [cmd, path] if cmd == "saccr" => {
            saccr::run(&read(path)?, isdasimm_core::saccr::IrOffsets::Recognise)?
        }
        [cmd, path, opt] if cmd == "saccr" && opt == "--no-ir-offsets" => {
            saccr::run(&read(path)?, isdasimm_core::saccr::IrOffsets::None)?
        }
        [cmd, path, mta] if cmd == "vm" => {
            let h = isdasimm_core::replay::History::load(path)?;
            let paths = h.vm_paths();
            let mut out = vec![[0.; 4]; paths.observations()];
            paths.run(mta.parse().map_err(|_| "invalid MTA")?, 4, &mut out)?;
            println!("years,date,collateral_mm,rc_mm,pfe_mm,ead_mm");
            for (t, series) in out.chunks(h.dates.len() - 1).enumerate() {
                for (date, [c, rc, pfe, ead]) in h.dates[1..].iter().zip(series) {
                    println!("{},{date},{c},{rc},{pfe},{ead}", t + 1);
                }
            }
        }
        [cmd, file, path] if cmd == "replay" => {
            let c = Calibration::parse(&read(file)?)?;
            let h = isdasimm_core::replay::History::load(path)?;
            let book = h.prepare(&c);
            let mut out = vec![[0.; 4]; book.scenarios()];
            book.run(&mut out)?;
            eprintln!(
                "SIMM {} complete={} skipped={} scenarios={}",
                c.version(),
                h.dates.len(),
                h.skipped,
                out.len()
            );
            println!("previous,date,value_mm,simm_mm,unmargined_ead_mm,margined_ead_mm");
            for (pair, [v, im, u, m]) in h.dates.windows(2).zip(out) {
                println!("{},{},{v},{im},{u},{m}", pair[0], pair[1]);
            }
        }
        [cmd, file, ccy, path] if cmd == "simm" => {
            let c = Calibration::parse(&read(file)?)?;
            let result = c.calculate(&crif::parse(&read(path)?)?, ccy)?;
            println!(
                "SIMM\t{}\tcalculation_currency\t{ccy}\treporting_currency\tUSD",
                c.version()
            );
            println!("product\trisk\tmeasure\tbucket\tK\tS\tsum\tabsolute\tmax_concentration");
            for b in result.buckets {
                println!(
                    "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                    b.product,
                    b.risk,
                    b.measure,
                    b.bucket,
                    b.k,
                    b.s,
                    b.sum,
                    b.absolute,
                    b.max_concentration
                )
            }
            println!("product\trisk\tdelta\tvega\tcurvature\tbase_corr");
            for (p, name) in PRODUCTS.iter().enumerate() {
                for (r, risk) in RISKS.iter().enumerate() {
                    let [d, v, c, b] = result.components[p][r];
                    if d + v + c + b > 0. {
                        println!("{name}\t{risk}\t{d}\t{v}\t{c}\t{b}")
                    }
                }
                println!("product_margin\t{name}\t{}", result.products[p]);
            }
            println!("unmatched_notional_groups\t{}", result.unmatched_notionals);
            println!("additional\t{}\ntotal\t{}", result.additional, result.total);
        }
        [cmd, left, right, rest @ ..] if cmd == "diff" && rest.len() <= 1 => {
            let (a, b) = (read(left)?, read(right)?);
            let tolerance = rest
                .first()
                .map_or(Ok(0.), |v| v.parse::<f64>())
                .map_err(|_| "invalid tolerance")?;
            let rows = crif::reconcile(&a, &b, tolerance)?;
            println!(
                "TradeID\tProductClass\tRiskType\tQualifier\tBucket\tLabel1\tLabel2\tGroupName\tLeftUSD\tRightUSD\tLeftMinusRightUSD"
            );
            let show = |x: Option<f64>| x.map_or(String::new(), |v| v.to_string());
            for row in rows {
                let k = row.key;
                let delta = row.left.unwrap_or_default() - row.right.unwrap_or_default();
                if !delta.is_finite() {
                    return Err("difference overflow".into());
                }
                println!(
                    "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{delta}",
                    k.trade,
                    k.product,
                    k.risk,
                    k.qualifier,
                    k.bucket,
                    k.label1,
                    k.label2,
                    k.group,
                    show(row.left),
                    show(row.right)
                );
            }
        }
        _ => {
            return Err(
                "usage: isdasimm simm CAL CURRENCY CRIF | diff LEFT RIGHT [TOLERANCE] | saccr FILE [--no-ir-offsets] | replay CAL CURVES | vm CURVES MTA_MM | shared C FILE FILE ...".into(),
            );
        }
    }
    Ok(())
}
