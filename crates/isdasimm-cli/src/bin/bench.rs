use isdasimm_core::saccr::ir_addon;
use std::hint::black_box;
use std::io::{self, Read, Write};
use std::time::Instant;

fn main() -> io::Result<()> {
    let mut args = std::env::args()
        .skip(1)
        .map(|s| s.parse::<usize>().unwrap());
    const CURRENCIES: usize = 16;
    assert_eq!(args.next().unwrap(), CURRENCIES);
    let runs = args.next().unwrap();
    let loops = args.next().unwrap();
    let scenarios = args.next().unwrap();
    let mut data = Vec::new();
    io::stdin().read_to_end(&mut data)?;
    assert_eq!(data.len(), scenarios * CURRENCIES * 24);
    let rows: Vec<[f64; 3]> = data
        .as_chunks::<24>()
        .0
        .iter()
        .map(|row| {
            std::array::from_fn(|j| f64::from_ne_bytes(row[j * 8..j * 8 + 8].try_into().unwrap()))
        })
        .collect();
    let mut results = vec![0.0; scenarios];
    for run in 0..runs + 2 {
        let start = Instant::now();
        for _ in 0..loops {
            for (out, scenario) in results
                .iter_mut()
                .zip(black_box(&rows).as_chunks::<CURRENCIES>().0)
            {
                *out = ir_addon(scenario);
            }
            black_box(&results);
        }
        if run >= 2 {
            eprintln!("{}", start.elapsed().as_nanos());
        }
    }
    let mut stdout = io::stdout().lock();
    for result in results {
        stdout.write_all(&result.to_ne_bytes())?;
    }
    Ok(())
}
