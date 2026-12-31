fn read<const N: usize>(line: Option<&str>, name: &str) -> Result<[f64; N], String> {
    let mut fields = line.unwrap_or_default().split_whitespace();
    if fields.next() != Some(name) {
        return Err(format!("expected {name}"));
    }
    let mut data = [0.; N];
    for x in &mut data {
        *x = fields
            .next()
            .and_then(|v| v.parse().ok())
            .ok_or_else(|| format!("invalid {name}"))?;
    }
    if fields.next().is_some() {
        return Err(format!("extra {name} data"));
    }
    Ok(data)
}

// Pin canonical importer output, including row ordering, to catch layout drift.
fn identify(text: &str) -> Result<&'static str, String> {
    let fingerprint = text.bytes().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ b as u64).wrapping_mul(0x100000001b3)
    });
    match fingerprint {
        0xea0c2353b02e7ddb => Ok("2.6"),
        0x77bc9f1f943bfbbe => Ok("2.7"),
        _ => Err("unrecognized calibration, regenerate with scripts/calibrate.py".into()),
    }
}

macro_rules! calibration {
    ($($name:ident:$size:literal),+) => {
        pub struct Calibration {
            pub(super) version: &'static str,
            $(pub(super) $name: [f64; $size]),+
        }

        impl Calibration {
            pub fn parse(text: &str) -> Result<Self, String> {
                let version = identify(text)?;
                let mut lines = text.lines().skip(1);
                Ok(Self {
                    version,
                    $($name: read(lines.next(), stringify!($name))?),+
                })
            }

            pub fn version(&self) -> &'static str {
                self.version
            }
        }
    }
}

calibration!(
    ir:36, flat:2, tenor:144, rates_corr:4,
    q:13, base:2, q_corr:4, q_cross:144,
    nq:3, nq_corr:5, eq:13, eq_corr:13,
    eq_cross:144, com:17, com_corr:17, com_cross:289,
    fx:4, fx_regular:4, fx_high:4, fx_vol:1,
    hvr:4, vrw:7, ir_d:4, q_d:3,
    nq_d:3, eq_d:6, com_d:11, fx_d:3,
    ir_v:4, credit_v:2, eq_v:6, com_v:11,
    fx_v:6, classes:36
);
