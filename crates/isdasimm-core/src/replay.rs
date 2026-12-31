//! Constant-maturity historical stress of a USD zero-coupon swap ladder.
//! Kernels operate in USD millions. See README for economic assumptions.
use crate::{saccr, simm::Calibration};
use std::{fs::File, io::Read, path::Path};

const YEARS: [usize; 8] = [1, 2, 3, 5, 10, 15, 20, 30];
const WIDTH: usize = 64;
type Block = [[f64; WIDTH + 1]; 30];

pub struct History {
    pub dates: Vec<String>,
    pub skipped: usize,
    discounts: Vec<[f64; 30]>,
}

fn valid_date(s: &str) -> bool {
    if s.len() != 10
        || !s.bytes().enumerate().all(|(i, c)| {
            if i == 4 || i == 7 {
                c == b'-'
            } else {
                c.is_ascii_digit()
            }
        })
    {
        return false;
    }
    let y = s[..4].parse::<u32>().unwrap();
    let m = s[5..7].parse::<usize>().unwrap();
    let d = s[8..].parse::<usize>().unwrap();
    let leap = y.is_multiple_of(4) && (!y.is_multiple_of(100) || y.is_multiple_of(400));
    let days = [
        0,
        31,
        28 + usize::from(leap),
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    y > 0 && d > 0 && m <= 12 && d <= days[m]
}

impl History {
    /// CSV (including gzip), or JSON array of objects with identical column names.
    pub fn load(path: impl AsRef<Path>) -> Result<Self, String> {
        let path = path.as_ref();
        let file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let name = path.to_string_lossy();
        if name.ends_with(".json") {
            Self::json(file)
        } else if name.ends_with(".gz") {
            Self::csv(flate2::read::MultiGzDecoder::new(file))
        } else {
            Self::csv(file)
        }
    }

    pub fn json(input: impl Read) -> Result<Self, String> {
        let objects: Vec<serde_json::Value> =
            serde_json::from_reader(input).map_err(|e| e.to_string())?;
        let names = columns();
        let mut history = Self::empty();
        let mut prev = String::new();
        for row in objects {
            let date = row["Date"].as_str().ok_or("missing or invalid Date")?;
            history.push(date, &mut prev, |i| match row.get(&names[i + 1]) {
                Some(serde_json::Value::Null) => Ok(None),
                Some(serde_json::Value::Number(n)) => n.as_f64().map(Some).ok_or(()),
                Some(serde_json::Value::String(s)) => rate(s.trim()),
                _ => Err(()),
            })?;
        }
        history.finish()
    }

    fn empty() -> Self {
        Self {
            dates: vec![],
            skipped: 0,
            discounts: vec![],
        }
    }
    fn push(
        &mut self,
        date: &str,
        prev: &mut String,
        value: impl Fn(usize) -> Result<Option<f64>, ()>,
    ) -> Result<(), String> {
        if !valid_date(date) || date <= prev.as_str() {
            return Err(format!("invalid or unordered date {date}"));
        }
        prev.clear();
        prev.push_str(date);
        let mut df = [0.; 30];
        let mut missing = false;
        for (i, d) in df.iter_mut().enumerate() {
            let err = || format!("{date} invalid SVENY{:02}", i + 1);
            let Some(yield_pct) = value(i).map_err(|_| err())? else {
                missing = true;
                continue;
            };
            *d = (-yield_pct * (i + 1) as f64 / 100.).exp();
            if !d.is_normal() || *d <= 0. || *d > f64::MAX / 1000. {
                return Err(err());
            }
        }
        if missing {
            self.skipped += 1;
        } else {
            self.dates.push(date.into());
            self.discounts.push(df);
        }
        Ok(())
    }
    fn finish(self) -> Result<Self, String> {
        if self.dates.len() < 2 {
            return Err("need two complete dates".into());
        }
        Ok(self)
    }

    pub fn csv(input: impl Read) -> Result<Self, String> {
        let mut reader = csv::ReaderBuilder::new()
            .trim(csv::Trim::All)
            .from_reader(input);
        let h = reader.headers().map_err(|e| e.to_string())?;
        let mut ids = [0; 31];
        for (id, name) in ids.iter_mut().zip(columns()) {
            let mut matches = h.iter().enumerate().filter(|(_, s)| s == &name);
            *id = matches.next().ok_or_else(|| format!("missing {name}"))?.0;
            if matches.next().is_some() {
                return Err(format!("duplicate {name}"));
            }
        }
        let mut history = Self::empty();
        let mut prev = String::new();
        let mut row = csv::StringRecord::new();
        while reader.read_record(&mut row).map_err(|e| e.to_string())? {
            history.push(&row[ids[0]], &mut prev, |i| rate(&row[ids[i + 1]]))?;
        }
        history.finish()
    }

    pub fn prepare(&self, cal: &Calibration) -> Ladder {
        let blocks = (0..self.discounts.len() - 1)
            .step_by(WIDTH)
            .map(|start| {
                // One overlapping observation carries yesterday's par notionals.
                std::array::from_fn(|j| {
                    std::array::from_fn(|i| {
                        self.discounts[(start + i).min(self.discounts.len() - 1)][j]
                    })
                })
            })
            .collect();
        Ladder {
            blocks,
            count: self.discounts.len() - 1,
            params: Parameters::new(cal),
        }
    }
    pub fn discounts(&self) -> &[[f64; 30]] {
        &self.discounts
    }
}
fn rate(s: &str) -> Result<Option<f64>, ()> {
    if s.is_empty()
        || ["NA", "NaN", "null", "N/A"]
            .iter()
            .any(|v| s.eq_ignore_ascii_case(v))
    {
        Ok(None)
    } else {
        s.parse().map(Some).map_err(|_| ())
    }
}

fn columns() -> Vec<String> {
    std::iter::once("Date".into())
        .chain((1..=30).map(|i| format!("SVENY{i:02}")))
        .collect()
}

struct Parameters {
    rw: [f64; 8],
    rho: [[f64; 8]; 8],
    threshold: f64,
    duration: [f64; 30],
    split: [(usize, f64); 30],
}
impl Parameters {
    fn new(c: &Calibration) -> Self {
        Self {
            rw: std::array::from_fn(|i| c.ir[i + 4]),
            rho: std::array::from_fn(|i| std::array::from_fn(|j| c.tenor[(i + 4) * 12 + j + 4])),
            threshold: c.ir_d[1],
            duration: std::array::from_fn(|j| -(-0.05 * (j + 1) as f64).exp_m1() / 0.05),
            split: std::array::from_fn(|j| {
                let lo = YEARS.partition_point(|&t| t <= j).saturating_sub(1);
                (
                    lo,
                    (j + 1 - YEARS[lo]) as f64 / (YEARS[lo + 1] - YEARS[lo]) as f64,
                )
            }),
        }
    }
}

pub struct Ladder {
    blocks: Vec<Block>,
    count: usize,
    params: Parameters,
}

// Branchless per-lane validation so the compiler can vectorise the scan.
fn all_finite(rows: &[[f64; 4]]) -> bool {
    rows.as_flattened()
        .iter()
        .fold(true, |ok, x| ok & x.is_finite())
}

impl Ladder {
    pub fn scenarios(&self) -> usize {
        self.count
    }
    /// Value, SIMM delta, unmargined EAD, daily margined EAD in USD millions.
    pub fn run(&self, out: &mut [[f64; 4]]) -> Result<(), String> {
        if out.len() != self.count {
            return Err("wrong result length".into());
        }
        for (block, results) in self.blocks.iter().zip(out.chunks_mut(WIDTH)) {
            self.params.evaluate(block, results);
        }
        if !all_finite(out) {
            return Err("nonfinite replay result".into());
        }
        Ok(())
    }
}
impl Parameters {
    fn evaluate(&self, df: &Block, out: &mut [[f64; 4]]) {
        let mut value = [0.; WIDTH];
        let mut amounts = [[0.; WIDTH]; 8];
        let mut buckets = [[0.; WIDTH]; 2];
        for (j, discount) in df.iter().enumerate() {
            let (lo, w) = self.split[j];
            let sign = if j < 5 { 1. } else { -1. };
            let duration = self.duration[j] * sign;
            let dv = sign * (j + 1) as f64 * 1e-4;
            let (left, right) = amounts.split_at_mut(lo + 1);
            let l = &mut left[lo];
            let h = &mut right[0];
            let b = &mut buckets[usize::from(j >= 5)];
            for i in 0..WIDTH {
                let today = discount[i + 1];
                value[i] += sign * (discount[i] - today);
                b[i] += duration * discount[i];
                l[i] += dv * (1. - w) * today;
                h[i] += dv * w * today;
            }
        }
        let mut net = [0.; WIDTH];
        let mut q = [0.; WIDTH];
        for j in 0..8 {
            for i in 0..WIDTH {
                net[i] += amounts[j][i];
                amounts[j][i] *= self.rw[j];
            }
            let mut cross = [0.; WIDTH];
            for (k, prior) in amounts[..j].iter().enumerate() {
                for i in 0..WIDTH {
                    cross[i] += self.rho[j][k] * prior[i];
                }
            }
            for i in 0..WIDTH {
                let x = amounts[j][i];
                q[i] += x * (x + 2. * cross[i]);
            }
        }
        for (i, row) in out.iter_mut().enumerate() {
            let im = (q[i] * (net[i].abs() / self.threshold).max(1.)).sqrt();
            let v = value[i];
            let a = saccr::ir_addon(&[[0., buckets[0][i], buckets[1][i]]]);
            let u = saccr::zero_collateral_ead(v, a);
            let m = saccr::zero_collateral_ead(v, a * 0.3);
            *row = [v, im, u, m.min(u)];
        }
    }
}

/// One independent VM agreement per tenor. The first curve fixes the par
/// notional, resetting maturity (no roll-down) on each historical scenario.
pub struct VmPaths {
    marks: Vec<Vec<f64>>,
    addons: [f64; 30],
}
impl History {
    pub fn vm_paths(&self) -> VmPaths {
        let marks = (0..30)
            .map(|t| self.discounts.iter().map(|row| row[t]).collect())
            .collect();
        let addons = std::array::from_fn(|t| {
            self.discounts[0][t] * 0.005 * (-0.05 * (t + 1) as f64).exp_m1() / (-0.05)
        });
        VmPaths { marks, addons }
    }
}
impl VmPaths {
    pub fn observations(&self) -> usize {
        30 * (self.marks[0].len() - 1)
    }
    /// Tenor-major output. For each day return opening collateral, RC, PFE,
    /// and capped EAD. Transfers settle by the next observation.
    pub fn run(&self, mta: f64, workers: usize, out: &mut [[f64; 4]]) -> Result<(), String> {
        if workers == 0 || !mta.is_finite() || mta < 0. || out.len() != self.observations() {
            return Err("invalid VM replay arguments".into());
        }
        let days = self.marks[0].len() - 1;
        let chunk = 30usize.div_ceil(workers);
        let apply = |start: usize, rows: &mut [[f64; 4]]| {
            for (j, path) in rows.chunks_exact_mut(days).enumerate() {
                let t = start + j;
                let df = &self.marks[t];
                let mut c = 0.;
                let addon = self.addons[t];
                let current = 0.3 * addon;
                for (&price, x) in df[1..].iter().zip(path) {
                    let v = df[0] - price;
                    let net = v - c;
                    let rc = net.max(mta);
                    let pfe = current * saccr::multiplier(net, current);
                    let cap = saccr::zero_collateral_ead(v, addon);
                    *x = [c, rc, pfe, (1.4 * (rc + pfe)).min(cap)];
                    if net.abs() >= mta {
                        c = v;
                    }
                }
            }
        };
        if workers == 1 {
            apply(0, out);
        } else {
            std::thread::scope(|scope| {
                let (first, rest) = out.split_at_mut(chunk * days);
                for (j, part) in rest.chunks_mut(chunk * days).enumerate() {
                    let f = &apply;
                    scope.spawn(move || f((j + 1) * chunk, part));
                }
                apply(0, first);
            });
        }
        if !all_finite(out) {
            return Err("nonfinite VM replay".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_and_dates() {
        let row = |date: &str, v: &str| format!("{date}{}\n", format!(",{v}").repeat(30));
        let mut s = columns().join(",") + "\n";
        for (d, v) in [
            ("2024-02-27", "-1"),
            ("2024-02-28", "NaN"),
            ("2024-02-29", "1"),
        ] {
            s += &row(d, v);
        }
        let a = History::csv(s.as_bytes()).unwrap();
        assert_eq!(a.skipped, 1);
        assert!(a.discounts[0][0] > 1.);
        for bad in [
            row("2024-02-29", "1"),
            row("2024-02-30", "2"),
            row("2024-03-01", "inf"),
        ] {
            assert!(History::csv((s.clone() + &bad).as_bytes()).is_err());
        }
    }

    #[test]
    fn json_and_vm_settlement() {
        let mut dates = vec![];
        for (day, r) in [Some(0.), None, Some(0.5), Some(-1.), Some(1.)]
            .into_iter()
            .enumerate()
        {
            let mut row = serde_json::json!({"Date":format!("2026-01-0{}",day+1)});
            for name in columns().iter().skip(1) {
                row[name] = serde_json::json!(r);
            }
            dates.push(row);
        }
        let h = History::json(serde_json::to_vec(&dates).unwrap().as_slice()).unwrap();
        assert_eq!(h.skipped, 1);
        let paths = h.vm_paths();
        let mut serial = vec![[0.; 4]; paths.observations()];
        let mut parallel = serial.clone();
        paths.run(0.01, 1, &mut serial).unwrap();
        paths.run(0.01, 4, &mut parallel).unwrap();
        assert_eq!(serial, parallel);
        assert_eq!(serial[1][0], 0.);
        assert_eq!(serial[2][0], 1. - 0.01_f64.exp());
        assert!(paths.run(-1., 1, &mut serial).is_err());
    }
}
