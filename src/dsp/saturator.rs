//! The whole effect for up to two channels:
//!
//! ```text
//! in ─┬─ emphasis ─ ×drive ─ ↑N ─ curve(x + bias) ─ ↓N ─ de-emphasis ─ DC blocker ─ ×auto gain ─┐
//!     └─ delay (the oversampling latency) ─────────────────────────────────── dry/wet mix ─ ×output
//! ```
//!
//! The plugin smooths the continuous parameters and hands them over every sample in a
//! [`Settings`]. What can't be smoothed as a number is crossfaded here: a new curve fades in
//! over [`CURVE_FADE_MS`], and switching the DC blocker or the auto gain glides.

use super::curves::Curve;
use super::filters::{DcBlocker, Tilt};
use super::oversampling::{Factor, Oversampler};

pub const MAX_CHANNELS: usize = 2;
/// How long a change of curve crossfades.
pub const CURVE_FADE_MS: f32 = 20.0;
/// How long the auto gain and the DC blocker switch glide.
pub const GLIDE_MS: f32 = 30.0;
/// The level the auto gain matches loudness at: a sine at -12 dBFS.
pub const AUTO_GAIN_REFERENCE: f32 = 0.25;
/// The auto gain never boosts or cuts by more than this, in dB.
pub const AUTO_GAIN_LIMIT_DB: f32 = 24.0;

/// The parameters for one sample, already smoothed.
#[derive(Debug, Clone, Copy)]
pub struct Settings {
    /// Linear gain into the curve.
    pub drive: f32,
    /// Offset added before the curve.
    pub bias: f32,
    /// Emphasis tilt in dB: positive pushes the highs into the curve, negative the lows.
    pub tilt_db: f32,
    pub tilt_hz: f32,
    pub dc_block: bool,
    pub auto_gain: bool,
    /// Linear output gain.
    pub output: f32,
    /// 0 is dry, 1 is wet.
    pub mix: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            drive: 1.0,
            bias: 0.0,
            tilt_db: 0.0,
            tilt_hz: 800.0,
            dc_block: true,
            auto_gain: false,
            output: 1.0,
            mix: 1.0,
        }
    }
}

/// The gain that brings a -12 dBFS sine through `curve` back to its own RMS level, with any
/// DC the bias or the curve adds left out, as the DC blocker would.
pub fn auto_gain(curve: Curve, drive: f32, bias: f32) -> f32 {
    const POINTS: usize = 128;
    let mut sum = 0.0;
    let mut sum_sq = 0.0;
    for i in 0..POINTS {
        let phase = std::f32::consts::TAU * (i as f32 + 0.5) / POINTS as f32;
        let y = curve.shape(drive * AUTO_GAIN_REFERENCE * phase.sin() + bias);
        sum += y;
        sum_sq += y * y;
    }
    let mean = sum / POINTS as f32;
    let rms = (sum_sq / POINTS as f32 - mean * mean).max(0.0).sqrt();
    let reference = AUTO_GAIN_REFERENCE * std::f32::consts::FRAC_1_SQRT_2;
    let limit = 10f32.powf(AUTO_GAIN_LIMIT_DB / 20.0);
    if rms <= reference / limit {
        limit
    } else {
        (reference / rms).clamp(1.0 / limit, limit)
    }
}

/// The level of each harmonic, 1 being the fundamental, when a sine of `amplitude` goes
/// through `curve` at `drive` and `bias`. Index 0 is harmonic 1 (the fundamental itself).
/// This is the curve's own sound, without aliasing or the emphasis filters.
pub fn harmonics(curve: Curve, drive: f32, bias: f32, amplitude: f32, out: &mut [f32]) {
    const POINTS: usize = 512;
    let mut cos = [0.0_f32; 32];
    let mut sin = [0.0_f32; 32];
    let count = out.len().min(32);
    for i in 0..POINTS {
        let phase = std::f32::consts::TAU * i as f32 / POINTS as f32;
        let y = curve.shape(drive * amplitude * phase.sin() + bias);
        for h in 0..count {
            let p = phase * (h + 1) as f32;
            cos[h] += y * p.cos();
            sin[h] += y * p.sin();
        }
    }
    for h in 0..count {
        out[h] = 2.0 * (cos[h] * cos[h] + sin[h] * sin[h]).sqrt() / POINTS as f32;
    }
    for value in out.iter_mut().skip(count) {
        *value = 0.0;
    }
}

#[derive(Debug, Clone)]
struct Channel {
    emphasis: Tilt,
    de_emphasis: Tilt,
    oversampler: Oversampler,
    dc: DcBlocker,
    /// The dry signal, delayed by the oversampling latency.
    dry: Vec<f32>,
    dry_pos: usize,
}

/// The saturator for one or two channels.
pub struct Saturator {
    sample_rate: f32,
    channels: [Channel; MAX_CHANNELS],
    curve: Curve,
    previous_curve: Curve,
    /// 1 once the current curve has fully faded in.
    fade: f32,
    fade_step: f32,
    glide: f32,
    auto_gain: f32,
    auto_gain_target: f32,
    dc_amount: f32,
    /// What the auto gain was last worked out for.
    auto_gain_key: (Curve, f32, f32, bool),
}

impl Saturator {
    pub fn new(sample_rate: f32, factor: Factor, curve: Curve) -> Self {
        let max_latency = Factor::ALL.iter().map(|&f| Oversampler::latency_for(f)).max().unwrap_or(0);
        let channel = Channel {
            emphasis: Tilt::new(),
            de_emphasis: Tilt::new(),
            oversampler: Oversampler::new(factor),
            dc: DcBlocker::new(sample_rate),
            dry: vec![0.0; max_latency + 1],
            dry_pos: 0,
        };
        let mut this = Self {
            sample_rate,
            channels: [channel.clone(), channel],
            curve,
            previous_curve: curve,
            fade: 1.0,
            fade_step: 1.0 / (CURVE_FADE_MS * 0.001 * sample_rate),
            glide: (-1.0 / (GLIDE_MS * 0.001 * sample_rate)).exp(),
            auto_gain: 1.0,
            auto_gain_target: 1.0,
            dc_amount: 1.0,
            auto_gain_key: (curve, f32::NAN, f32::NAN, false),
        };
        this.update(&Settings::default());
        this.settle();
        this
    }

    pub fn latency(&self) -> usize {
        self.channels[0].oversampler.latency()
    }

    pub fn factor(&self) -> Factor {
        self.channels[0].oversampler.factor()
    }

    /// Switches the oversampling factor. Returns whether it changed, in which case the
    /// latency did too. The filters start from silence, so this clicks: it isn't automatable.
    pub fn set_factor(&mut self, factor: Factor) -> bool {
        if factor == self.factor() {
            return false;
        }
        for channel in &mut self.channels {
            channel.oversampler.set_factor(factor);
            channel.dry.fill(0.0);
        }
        true
    }

    /// Fades over to a new curve.
    pub fn set_curve(&mut self, curve: Curve) {
        if curve == self.curve {
            return;
        }
        // Mid-fade, restart from whichever curve is louder in the mix by now.
        self.previous_curve = if self.fade >= 0.5 { self.curve } else { self.previous_curve };
        self.curve = curve;
        self.fade = 0.0;
    }

    /// Jumps every glide to its target, for when playback starts.
    pub fn settle(&mut self) {
        self.fade = 1.0;
        self.previous_curve = self.curve;
        self.auto_gain = self.auto_gain_target;
    }

    /// Works out what changes at control rate: the emphasis filters and the auto gain.
    pub fn update(&mut self, settings: &Settings) {
        for channel in &mut self.channels {
            channel.emphasis.set(settings.tilt_db, settings.tilt_hz, self.sample_rate);
            channel.de_emphasis.set(-settings.tilt_db, settings.tilt_hz, self.sample_rate);
        }
        let key = (self.curve, settings.drive, settings.bias, settings.auto_gain);
        if key != self.auto_gain_key {
            self.auto_gain_key = key;
            self.auto_gain_target = if settings.auto_gain {
                auto_gain(self.curve, settings.drive, settings.bias)
            } else {
                1.0
            };
        }
    }

    pub fn reset(&mut self) {
        for channel in &mut self.channels {
            channel.emphasis.reset();
            channel.de_emphasis.reset();
            channel.oversampler.reset();
            channel.dc.reset();
            channel.dry.fill(0.0);
        }
        self.settle();
    }

    /// Processes one sample frame in place: one value per channel.
    #[inline]
    pub fn process(&mut self, frame: &mut [f32], settings: &Settings) {
        self.fade = (self.fade + self.fade_step).min(1.0);
        self.auto_gain = self.auto_gain_target + (self.auto_gain - self.auto_gain_target) * self.glide;
        let dc_target = if settings.dc_block { 1.0 } else { 0.0 };
        self.dc_amount = dc_target + (self.dc_amount - dc_target) * self.glide;
        if (self.dc_amount - dc_target).abs() < 1e-6 {
            self.dc_amount = dc_target;
        }

        let (curve, previous, fade) = (self.curve, self.previous_curve, self.fade);
        let latency = self.latency();
        let wet_gain = self.auto_gain;
        let dc_amount = self.dc_amount;
        let drive = settings.drive;
        let bias = settings.bias;
        for (channel, sample) in self.channels.iter_mut().zip(frame.iter_mut()) {
            let x = *sample;
            let driven = channel.emphasis.process(x) * drive;
            let shaped = channel.oversampler.process(driven, |v| {
                let v = v + bias;
                if fade >= 1.0 {
                    curve.shape(v)
                } else {
                    fade * curve.shape(v) + (1.0 - fade) * previous.shape(v)
                }
            });
            let toned = channel.de_emphasis.process(shaped);
            let blocked = channel.dc.process(toned);
            let wet = (toned + dc_amount * (blocked - toned)) * wet_gain;

            let len = channel.dry.len();
            channel.dry[channel.dry_pos] = x;
            let dry = channel.dry[(channel.dry_pos + len - latency) % len];
            channel.dry_pos = (channel.dry_pos + 1) % len;

            *sample = (dry + settings.mix * (wet - dry)) * settings.output;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;

    const SR: f32 = 48_000.0;

    fn run(sat: &mut Saturator, settings: &Settings, input: &[f32]) -> Vec<f32> {
        input
            .iter()
            .map(|&x| {
                let mut frame = [x];
                sat.process(&mut frame, settings);
                frame[0]
            })
            .collect()
    }

    fn sine(freq: f32, amplitude: f32, len: usize) -> Vec<f32> {
        (0..len).map(|n| amplitude * (TAU * freq * n as f32 / SR).sin()).collect()
    }

    /// The power at one DFT bin of `x`, as a fraction of a full-scale sine's.
    fn bin_power(x: &[f32], bin: usize) -> f64 {
        let n = x.len() as f64;
        let (mut re, mut im) = (0.0, 0.0);
        for (i, &v) in x.iter().enumerate() {
            let p = std::f64::consts::TAU * (bin * i) as f64 / n;
            re += v as f64 * p.cos();
            im -= v as f64 * p.sin();
        }
        let amplitude = 2.0 * (re * re + im * im).sqrt() / n;
        amplitude * amplitude / 2.0
    }

    /// Power in everything except DC and `fundamental`, relative to the fundamental, in dB.
    fn aliasing_db(x: &[f32], fundamental: usize) -> f64 {
        let n = x.len() as f64;
        let mean = x.iter().map(|&v| v as f64).sum::<f64>() / n;
        let total = x.iter().map(|&v| (v as f64 - mean).powi(2)).sum::<f64>() / n;
        let wanted = bin_power(x, fundamental);
        10.0 * ((total - wanted).max(1e-30) / wanted).log10()
    }

    #[test]
    fn oversampling_reduces_aliasing_of_a_high_sine() {
        // 15 kHz at 48 kHz: every harmonic is above Nyquist, so whatever else lands in the
        // band is aliasing. 4096 samples hold exactly 1280 cycles, so the bins are exact.
        const N: usize = 4096;
        const BIN: usize = 1280;
        let freq = BIN as f32 * SR / N as f32;
        for curve in [Curve::Soft, Curve::Hard, Curve::Tape] {
            let settings = Settings { drive: 10f32.powf(18.0 / 20.0), ..Settings::default() };
            let mut results = Vec::new();
            for factor in Factor::ALL {
                let mut sat = Saturator::new(SR, factor, curve);
                let input = sine(freq, 0.5, 3 * N);
                let output = run(&mut sat, &settings, &input);
                results.push(aliasing_db(&output[2 * N..], BIN));
            }
            let [x1, x2, x4, x8] = results[..] else { unreachable!() };
            println!("{curve:?}: 1x {x1:.1} dB, 2x {x2:.1}, 4x {x4:.1}, 8x {x8:.1}");
            assert!(x1 > -40.0, "{curve:?}: 1x should alias audibly ({x1:.1} dB)");
            // 2x helps least: harmonics 5 and up of 15 kHz still fold back from above 48 kHz.
            assert!(x2 < x1 - 5.0, "{curve:?}: 2x {x2:.1} vs 1x {x1:.1}");
            assert!(x4 < x2 - 10.0, "{curve:?}: 4x {x4:.1} vs 2x {x2:.1}");
            assert!(x8 < x4 + 1.0, "{curve:?}: 8x {x8:.1} vs 4x {x4:.1}");
            assert!(x8 < x1 - 35.0, "{curve:?}: 8x {x8:.1} vs 1x {x1:.1}");
        }
    }

    #[test]
    fn at_low_level_the_output_is_the_input_delayed_by_the_latency() {
        for factor in Factor::ALL {
            let mut sat = Saturator::new(SR, factor, Curve::Soft);
            let latency = sat.latency();
            assert_eq!(latency, Oversampler::latency_for(factor));
            let input = sine(1000.0, 0.001, 4800);
            // Without the DC filter, whose phase shift would blur the comparison.
            let settings = Settings { dc_block: false, ..Settings::default() };
            let output = run(&mut sat, &settings, &input);
            let worst = (1000..input.len())
                .map(|n| (output[n] - input[n - latency]).abs())
                .fold(0.0_f32, f32::max);
            assert!(worst < 1e-5, "{factor:?}: {worst}");
        }
    }

    #[test]
    fn half_dry_half_wet_doesnt_comb_filter() {
        // With the dry signal delayed to match, a linear wet path plus the dry is the same
        // signal, at any frequency.
        for factor in Factor::ALL {
            let settings = Settings { mix: 0.5, ..Settings::default() };
            for freq in [100.0, 5_000.0, 12_000.0] {
                let mut sat = Saturator::new(SR, factor, Curve::Soft);
                let input = sine(freq, 0.001, 9600);
                let output = run(&mut sat, &settings, &input);
                let peak = output[4800..].iter().fold(0.0_f32, |m, v| m.max(v.abs()));
                assert!((peak / 0.001 - 1.0).abs() < 0.01, "{factor:?} at {freq} Hz: {peak}");
            }
        }
    }

    #[test]
    fn the_dc_blocker_removes_the_bias_offset() {
        let mean_of = |dc_block: bool| {
            let settings = Settings { bias: 0.5, dc_block, ..Settings::default() };
            let mut sat = Saturator::new(SR, Factor::X2, Curve::Soft);
            let input = sine(440.0, 0.5, SR as usize);
            let output = run(&mut sat, &settings, &input);
            let tail = &output[output.len() - 4800..];
            tail.iter().sum::<f32>() / tail.len() as f32
        };
        let with_offset = mean_of(false);
        assert!(with_offset > 0.3, "the bias should leave an offset: {with_offset}");
        let blocked = mean_of(true);
        assert!(blocked.abs() < 1e-3, "offset left: {blocked}");
    }

    #[test]
    fn tube_and_bias_add_even_harmonics_and_odd_curves_dont() {
        let mut levels = [0.0; 8];
        for curve in Curve::ALL {
            harmonics(curve, 2.0, 0.0, 1.0, &mut levels);
            let second = 20.0 * (levels[1] / levels[0]).log10();
            let third = 20.0 * (levels[2] / levels[0]).log10();
            if curve.is_odd() {
                assert!(second < -100.0, "{curve:?} 2nd harmonic {second:.1} dB");
            } else {
                assert!(second > -40.0, "{curve:?} 2nd harmonic {second:.1} dB");
            }
            assert!(third > -60.0, "{curve:?} 3rd harmonic {third:.1} dB");
        }
        harmonics(Curve::Soft, 2.0, 0.3, 1.0, &mut levels);
        assert!(20.0 * (levels[1] / levels[0]).log10() > -40.0, "bias makes the curve lopsided");
    }

    #[test]
    fn harmonics_of_a_linear_curve_are_just_the_fundamental() {
        let mut levels = [0.0; 4];
        harmonics(Curve::Hard, 1.0, 0.0, 0.5, &mut levels);
        assert!((levels[0] - 0.5).abs() < 1e-4);
        assert!(levels[1..].iter().all(|&l| l < 1e-5));
    }

    #[test]
    fn auto_gain_keeps_the_level_close_at_any_drive() {
        for curve in Curve::ALL {
            for drive_db in [0.0, 12.0, 24.0, 36.0] {
                let settings = Settings {
                    drive: 10f32.powf(drive_db / 20.0),
                    auto_gain: true,
                    ..Settings::default()
                };
                let mut sat = Saturator::new(SR, Factor::X2, curve);
                sat.update(&settings);
                sat.settle();
                let input = sine(200.0, AUTO_GAIN_REFERENCE, 24_000);
                let output = run(&mut sat, &settings, &input);
                let rms = |x: &[f32]| (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt();
                let db = 20.0 * (rms(&output[12_000..]) / rms(&input[12_000..])).log10();
                assert!(db.abs() < 1.0, "{curve:?} at +{drive_db} dB drive: {db:.2} dB");
            }
        }
    }

    #[test]
    fn changing_curve_crossfades_instead_of_jumping() {
        let settings = Settings { drive: 8.0, ..Settings::default() };
        let mut sat = Saturator::new(SR, Factor::X1, Curve::Soft);
        let input = sine(100.0, 0.5, 4800);
        let mut biggest_step = 0.0_f32;
        let mut last = 0.0;
        for (n, &x) in input.iter().enumerate() {
            if n == 1000 {
                sat.set_curve(Curve::Foldback);
            }
            let mut frame = [x];
            sat.process(&mut frame, &settings);
            if n > 10 {
                biggest_step = biggest_step.max((frame[0] - last).abs());
            }
            last = frame[0];
        }
        // Foldback at this drive moves fast by itself, so compare with its own steepest step.
        let mut alone = Saturator::new(SR, Factor::X1, Curve::Foldback);
        let own = run(&mut alone, &settings, &input);
        let own_step = own.windows(2).skip(10).map(|w| (w[1] - w[0]).abs()).fold(0.0_f32, f32::max);
        assert!(biggest_step <= own_step * 1.01, "{biggest_step} vs {own_step}");
    }
}
