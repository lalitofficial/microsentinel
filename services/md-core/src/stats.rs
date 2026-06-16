//! Small O(1) rolling statistics used by the detectors. A fixed-size window of
//! recent observations with running sum / sum-of-squares so `mean`, `std`, and
//! `zscore` are constant time on the hot path.

use std::collections::VecDeque;

#[derive(Debug, Clone)]
pub struct RollingStats {
    window: usize,
    buf: VecDeque<f64>,
    sum: f64,
    sumsq: f64,
}

impl RollingStats {
    pub fn new(window: usize) -> Self {
        Self {
            window: window.max(1),
            buf: VecDeque::with_capacity(window.max(1)),
            sum: 0.0,
            sumsq: 0.0,
        }
    }

    pub fn push(&mut self, x: f64) {
        self.buf.push_back(x);
        self.sum += x;
        self.sumsq += x * x;
        if self.buf.len() > self.window {
            if let Some(old) = self.buf.pop_front() {
                self.sum -= old;
                self.sumsq -= old * old;
            }
        }
    }

    pub fn len(&self) -> usize {
        self.buf.len()
    }

    pub fn is_empty(&self) -> bool {
        self.buf.is_empty()
    }

    pub fn mean(&self) -> f64 {
        if self.buf.is_empty() {
            0.0
        } else {
            self.sum / self.buf.len() as f64
        }
    }

    pub fn std(&self) -> f64 {
        let n = self.buf.len() as f64;
        if n < 2.0 {
            return 0.0;
        }
        let m = self.mean();
        ((self.sumsq / n) - m * m).max(0.0).sqrt()
    }

    /// Standard score of `x` against the window. Returns 0 if the window has no
    /// dispersion yet (avoids spurious infinities while warming up).
    pub fn zscore(&self, x: f64) -> f64 {
        let s = self.std();
        if s <= f64::EPSILON {
            0.0
        } else {
            (x - self.mean()) / s
        }
    }
}

/// Counts events within a trailing time window — used for message-rate
/// (quote-stuffing) detection. Timestamps must arrive monotonically.
#[derive(Debug, Clone)]
pub struct RateCounter {
    window_ns: i64,
    ts: VecDeque<i64>,
}

impl RateCounter {
    pub fn new(window_ns: i64) -> Self {
        Self {
            window_ns: window_ns.max(1),
            ts: VecDeque::new(),
        }
    }

    /// Record an event at `now_ns` and return the current count in the window.
    pub fn observe(&mut self, now_ns: i64) -> usize {
        self.ts.push_back(now_ns);
        let cutoff = now_ns - self.window_ns;
        while let Some(&front) = self.ts.front() {
            if front < cutoff {
                self.ts.pop_front();
            } else {
                break;
            }
        }
        self.ts.len()
    }

    pub fn count(&self) -> usize {
        self.ts.len()
    }
}

/// First significant digit (1..=9) of a positive number, or `None`.
fn leading_digit(x: f64) -> Option<usize> {
    if x.is_nan() || x <= 0.0 {
        return None;
    }
    let mut m = x;
    while m >= 10.0 {
        m /= 10.0;
    }
    while m < 1.0 {
        m *= 10.0;
    }
    Some(m.floor() as usize)
}

/// Chi-square statistic of leading-digit frequencies against Benford's law
/// `P(d) = log10(1 + 1/d)`. Genuine flow complies (low χ²); fabricated /
/// wash volume often deviates (high χ²). 8 d.o.f.: χ²≈20.1 at p=0.01.
/// Returns `None` until `min_samples` observations exist.
pub fn benford_chi_square(values: &[f64], min_samples: usize) -> Option<f64> {
    let mut counts = [0u64; 10];
    let mut n = 0u64;
    for &v in values {
        if let Some(d) = leading_digit(v) {
            counts[d] += 1;
            n += 1;
        }
    }
    if (n as usize) < min_samples {
        return None;
    }
    let nf = n as f64;
    let mut chi = 0.0;
    for (d, &count) in counts.iter().enumerate().skip(1) {
        let p = (1.0 + 1.0 / d as f64).log10();
        let expected = nf * p;
        let diff = count as f64 - expected;
        chi += diff * diff / expected;
    }
    Some(chi)
}

/// Fraction of values that are "human round" — equal to their 1-significant-
/// figure rounding within 0.5%. Wash/bot volume clusters on round sizes
/// (Cong et al. 2021); genuine flow rarely does to this degree.
pub fn round_fraction(values: &[f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let mut round = 0usize;
    for &v in values {
        if v <= 0.0 {
            continue;
        }
        let e = v.abs().log10().floor();
        let f = 10f64.powf(e);
        let r = (v / f).round() * f;
        if (v - r).abs() <= 0.005 * v {
            round += 1;
        }
    }
    round as f64 / values.len() as f64
}
