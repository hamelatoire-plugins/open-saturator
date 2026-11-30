//! The emphasis tilt around the saturator and the DC blocker after it.

use std::f32::consts::PI;

/// A first-order tilt: `tilt_db / 2` below the pivot, `+tilt_db / 2` above it, unity at the
/// pivot. The analog prototype `(√G·s + 1) / (s + √G)` is bilinear-transformed with the pivot
/// prewarped. The tilt with `-tilt_db` is its exact inverse, so emphasis before the curve and
/// de-emphasis after it cancel wherever the curve is linear (ADR 0005).
#[derive(Debug, Clone, Copy, Default)]
pub struct Tilt {
    b0: f32,
    b1: f32,
    a1: f32,
    x1: f32,
    y1: f32,
}

impl Tilt {
    pub fn new() -> Self {
        Self { b0: 1.0, ..Self::default() }
    }

    /// Points the filter at a new tilt without clearing its state, so it can move every
    /// control block without clicking.
    pub fn set(&mut self, tilt_db: f32, pivot_hz: f32, sample_rate: f32) {
        let root_g = 10f32.powf(tilt_db / 40.0);
        let k = 1.0 / (PI * (pivot_hz / sample_rate).min(0.49)).tan();
        let norm = 1.0 / (k + root_g);
        self.b0 = (root_g * k + 1.0) * norm;
        self.b1 = (1.0 - root_g * k) * norm;
        self.a1 = (root_g - k) * norm;
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.b1 * self.x1 - self.a1 * self.y1;
        self.x1 = x;
        self.y1 = y;
        y
    }

    /// The filter's gain at `hz`, as a linear magnitude.
    pub fn magnitude(&self, hz: f32, sample_rate: f32) -> f32 {
        let w = 2.0 * PI * hz / sample_rate;
        let (c, s) = (w.cos(), w.sin());
        let num = ((self.b0 + self.b1 * c).powi(2) + (self.b1 * s).powi(2)).sqrt();
        let den = ((1.0 + self.a1 * c).powi(2) + (self.a1 * s).powi(2)).sqrt();
        num / den
    }

    pub fn reset(&mut self) {
        self.x1 = 0.0;
        self.y1 = 0.0;
    }
}

/// The corner of the DC blocker.
pub const DC_BLOCKER_HZ: f32 = 10.0;

/// A one-pole, one-zero high-pass at 10 Hz: `y[n] = x[n] - x[n-1] + R·y[n-1]`. It takes out the
/// offset the bias and the tube curve leave behind.
#[derive(Debug, Clone, Copy)]
pub struct DcBlocker {
    r: f32,
    x1: f32,
    y1: f32,
}

impl DcBlocker {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            r: (-2.0 * PI * DC_BLOCKER_HZ / sample_rate).exp(),
            x1: 0.0,
            y1: 0.0,
        }
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let y = x - self.x1 + self.r * self.y1;
        self.x1 = x;
        self.y1 = y;
        y
    }

    pub fn reset(&mut self) {
        self.x1 = 0.0;
        self.y1 = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    fn db(gain: f32) -> f32 {
        20.0 * gain.log10()
    }

    #[test]
    fn tilt_is_half_the_gain_at_each_end_and_unity_at_the_pivot() {
        let mut tilt = Tilt::new();
        tilt.set(12.0, 1000.0, SR);
        assert!(db(tilt.magnitude(1000.0, SR)).abs() < 0.01);
        assert!((db(tilt.magnitude(5.0, SR)) + 6.0).abs() < 0.05);
        // Near Nyquist the bilinear transform squashes the top end onto its asymptote.
        assert!((db(tilt.magnitude(23_900.0, SR)) - 6.0).abs() < 0.05);
    }

    #[test]
    fn emphasis_then_de_emphasis_is_transparent() {
        let mut pre = Tilt::new();
        let mut post = Tilt::new();
        pre.set(15.0, 300.0, SR);
        post.set(-15.0, 300.0, SR);
        let mut worst = 0.0_f32;
        for n in 0..4800 {
            let x = (n as f32 * 0.37).sin() * 0.5 + if n == 100 { 1.0 } else { 0.0 };
            let y = post.process(pre.process(x));
            worst = worst.max((y - x).abs());
        }
        assert!(worst < 1e-4, "{worst}");
    }

    #[test]
    fn dc_blocker_removes_an_offset() {
        let mut dc = DcBlocker::new(SR);
        let mut tail = Vec::new();
        for n in 0..(SR as usize) {
            let x = 0.3 + 0.5 * (2.0 * PI * 440.0 * n as f32 / SR).sin();
            let y = dc.process(x);
            if n >= SR as usize - 4800 {
                tail.push(y);
            }
        }
        let mean = tail.iter().sum::<f32>() / tail.len() as f32;
        assert!(mean.abs() < 1e-3, "offset left: {mean}");
        let peak = tail.iter().fold(0.0_f32, |m, y| m.max(y.abs()));
        assert!((peak - 0.5).abs() < 0.01, "the sine should pass: {peak}");
    }
}
