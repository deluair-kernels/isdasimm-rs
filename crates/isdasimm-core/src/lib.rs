mod calibration;
pub mod crif;
pub mod replay;
pub mod saccr;
pub mod simm;

/// Neumaier summation for signed offsets that can dwarf the net exposure.
#[derive(Default, Clone, Copy, Debug)]
struct NetSum {
    sum: f64,
    correction: f64,
}
impl NetSum {
    fn add(&mut self, x: f64) {
        let t = self.sum + x;
        self.correction += if self.sum.abs() >= x.abs() {
            (self.sum - t) + x
        } else {
            (x - t) + self.sum
        };
        self.sum = t;
    }
    fn value(self) -> f64 {
        self.sum + self.correction
    }
}
