---
status: accepted (built)
---

# Low and high emphasis as a tilt before the curve and its inverse after

To saturate mostly the lows or mostly the highs, the signal goes through a first-order tilt filter before the curve and the exact inverse tilt after it (`src/dsp/filters.rs`). The **Emphasis** control (±18 dB) tilts around the **Emphasis Freq** pivot (50 Hz to 10 kHz): +12 dB raises the highs by 6 dB and lowers the lows by 6 dB going into the curve, so the highs distort more, then the de-emphasis puts the balance back. Negative values do the same for the lows. Where the curve is linear, the two filters cancel exactly, so the tone of clean material doesn't change: only where the distortion happens moves.

The tilt's analog prototype is `(√G·s + 1) / (s + √G)`, unity at the pivot, bilinear-transformed with the pivot prewarped. The same formula with `1/G` is its exact inverse, before and after the transform.

## Considered Options

- **A crossover that saturates one band and passes the other clean (multiband):** sharper separation, but it needs phase-matched crossovers and a set of band controls, and the bands sum with phase shifts. Emphasis is the classic tape-machine approach and costs two first-order filters.
- **Separate pre and post EQs:** more flexible, but they'd only cancel when set by hand, so tone and distortion couldn't be changed independently.

## Consequences

- The filters run at the host rate, outside the oversampler, and are recalculated every 16 samples from smoothed parameters, so sweeping them doesn't click.
- A test checks that emphasis followed by de-emphasis returns the input to within 1e-4.
