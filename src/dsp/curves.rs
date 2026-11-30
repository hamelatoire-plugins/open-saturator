//! The transfer curves (ADR 0003). Every curve passes through the origin with a slope of 1, so
//! quiet signals come out unchanged at 0 dB of drive and the drive knob means the same thing
//! for each of them.

/// Which shape the saturator bends the signal with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Curve {
    /// `tanh(x)`: the classic smooth saturation, odd harmonics only.
    Soft,
    /// `x` clamped to ±1: a hard digital clip, odd harmonics that fall off slowly.
    Hard,
    /// `tanh(x)` above zero and `2·tanh(x/2)` below: the negative half bends later and softer,
    /// so the curve is lopsided and adds even harmonics, like a single-ended triode stage.
    Tube,
    /// `x / √(1 + x²)`: the gentlest knee, which starts compressing early and never quite
    /// flattens, like tape driven hard.
    Tape,
    /// `x` folded back at ±1 (a triangle wave of `x`): loud peaks fold over instead of
    /// flattening, for a bright, synthetic distortion.
    Foldback,
    /// `sin(x)`: a smooth wavefolder.
    SineFold,
}

/// How much later the tube curve's negative half bends.
pub const TUBE_NEGATIVE_SCALE: f32 = 2.0;

impl Curve {
    pub const ALL: [Curve; 6] = [
        Curve::Soft,
        Curve::Hard,
        Curve::Tube,
        Curve::Tape,
        Curve::Foldback,
        Curve::SineFold,
    ];

    /// The curve at `x`.
    #[inline]
    pub fn shape(self, x: f32) -> f32 {
        match self {
            Curve::Soft => x.tanh(),
            Curve::Hard => x.clamp(-1.0, 1.0),
            Curve::Tube => {
                if x >= 0.0 {
                    x.tanh()
                } else {
                    TUBE_NEGATIVE_SCALE * (x / TUBE_NEGATIVE_SCALE).tanh()
                }
            }
            Curve::Tape => x / (1.0 + x * x).sqrt(),
            Curve::Foldback => 1.0 - ((x + 1.0).rem_euclid(4.0) - 2.0).abs(),
            Curve::SineFold => x.sin(),
        }
    }

    /// Whether `shape(-x) == -shape(x)`, so the curve adds only odd harmonics.
    pub fn is_odd(self) -> bool {
        !matches!(self, Curve::Tube)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn points() -> impl Iterator<Item = f32> {
        (-2000..=2000).map(|i| i as f32 * 0.005)
    }

    #[test]
    fn each_curve_matches_its_formula() {
        for x in points() {
            let xd = x as f64;
            let expected = [
                (Curve::Soft, xd.tanh()),
                (Curve::Hard, xd.clamp(-1.0, 1.0)),
                (Curve::Tube, if xd >= 0.0 { xd.tanh() } else { 2.0 * (xd / 2.0).tanh() }),
                (Curve::Tape, xd / (1.0 + xd * xd).sqrt()),
                (Curve::SineFold, xd.sin()),
            ];
            for (curve, want) in expected {
                let got = curve.shape(x) as f64;
                assert!((got - want).abs() < 1e-5, "{curve:?}({x}) = {got}, want {want}");
            }
        }
    }

    #[test]
    fn foldback_reflects_at_plus_and_minus_one() {
        // The identity inside ±1, then folding back down with slope -1, and up again past ±3.
        let cases = [
            (0.0, 0.0),
            (0.5, 0.5),
            (1.0, 1.0),
            (1.5, 0.5),
            (2.0, 0.0),
            (3.0, -1.0),
            (3.5, -0.5),
            (5.0, 1.0),
            (-0.5, -0.5),
            (-1.5, -0.5),
            (-3.0, 1.0),
        ];
        for (x, want) in cases {
            let got = Curve::Foldback.shape(x);
            assert!((got - want).abs() < 1e-6, "fold({x}) = {got}, want {want}");
        }
        for x in points() {
            assert!(Curve::Foldback.shape(x).abs() <= 1.0 + 1e-6);
        }
    }

    #[test]
    fn every_curve_has_unity_slope_at_the_origin() {
        let h = 1e-3;
        for curve in Curve::ALL {
            assert_eq!(curve.shape(0.0), 0.0, "{curve:?}");
            let slope = (curve.shape(h) - curve.shape(-h)) / (2.0 * h);
            assert!((slope - 1.0).abs() < 1e-3, "{curve:?} slope {slope}");
        }
    }

    #[test]
    fn odd_curves_are_point_symmetric_and_tube_is_not() {
        for curve in Curve::ALL {
            let worst = points()
                .map(|x| (curve.shape(-x) + curve.shape(x)).abs())
                .fold(0.0_f32, f32::max);
            if curve.is_odd() {
                assert!(worst < 1e-6, "{curve:?} isn't odd: {worst}");
            } else {
                assert!(worst > 0.1, "{curve:?} should be lopsided: {worst}");
            }
        }
        // The tube's halves are each saturating but reach different heights.
        assert!(Curve::Tube.shape(10.0) <= 1.0);
        assert!(Curve::Tube.shape(-10.0) < -1.9);
    }

    #[test]
    fn saturating_curves_are_monotonic_and_bounded() {
        for curve in [Curve::Soft, Curve::Hard, Curve::Tube, Curve::Tape] {
            let mut last = f32::NEG_INFINITY;
            for x in points() {
                let y = curve.shape(x);
                assert!(y >= last, "{curve:?} falls at {x}");
                assert!(y.abs() <= TUBE_NEGATIVE_SCALE);
                last = y;
            }
        }
    }
}
