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
        [cmd, path] if cmd == "saccr" => saccr::run(&read(path)?)?,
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
            println!("additional\t{}\ntotal\t{}", result.additional, result.total);
        }
        [cmd, left, right] if cmd == "diff" => {
            let (a, b) = (read(left)?, read(right)?);
            let rows = crif::diff(&crif::parse(&a)?, &crif::parse(&b)?)?;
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
                "usage: isdasimm simm CAL CURRENCY CRIF | diff LEFT RIGHT | saccr FILE".into(),
            );
        }
    }
    Ok(())
}
