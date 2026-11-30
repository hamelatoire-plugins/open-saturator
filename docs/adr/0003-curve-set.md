---
status: accepted (built)
---

# Six fixed transfer curves, all with unity slope at zero

A stock DAW saturator offers a handful of named shapes rather than a freely drawn curve. Open Saturator has six, each a closed formula in `src/dsp/curves.rs`:

| Curve | Formula | Character |
| --- | --- | --- |
| Soft | `tanh(x)` | smooth, odd harmonics falling off fast |
| Hard | `clamp(x, -1, 1)` | digital clip, odd harmonics falling off slowly |
| Tube | `tanh(x)` for `x ≥ 0`, `2·tanh(x/2)` below | lopsided: even and odd harmonics |
| Tape | `x / √(1 + x²)` | the gentlest knee: compresses early, never quite flat |
| Foldback | `x` reflected at ±1 (a triangle wave of `x`) | peaks fold over: bright, synthetic |
| Sine Fold | `sin(x)` | smooth wavefolding |

Every curve passes through zero with a slope of exactly 1. Quiet signals pass unchanged at 0 dB of drive, the drive control means the same on every curve, and switching curve doesn't change the level of quiet material. A separate **bias** control adds an offset before the curve, which makes any curve lopsided and adds even harmonics. The DC filter takes out the offset it leaves ([ADR 0006](0006-dc-filter-auto-gain-and-harmonics.md)).

Changing curve crossfades between the old and the new curve over 20 ms at the oversampled rate, since a jump between two shapes clicks.

## Considered Options

- **A drawable curve, or a "shape" control morphing between curves:** more flexible, but harder to read and to describe, and most people reach for a few familiar shapes. A "Custom" curve can be added beside these later.
- **Tape with hysteresis (a Jiles–Atherton model):** more realistic, but stateful, far more expensive at 8x oversampling, and its sound depends on frequency in ways the transfer-curve view couldn't show. The static curve keeps the display honest.
- **Tube as `tanh` with a fixed built-in offset:** gives even harmonics, but also a DC offset and a curve that doesn't pass through zero. Two halves with different knees keep `f(0) = 0` and unity slope.

## Consequences

- The tests check each curve against its formula, its slope at zero, and that every curve except Tube is exactly point-symmetric (odd harmonics only).
- Hosts save the curve's enum `#[id]`s (`soft`, `hard`, `tube`, `tape`, `fold`, `sine`): never rename them, and add new curves at the end.
- Foldback and Sine Fold make the most high harmonics, so they need oversampling most ([ADR 0004](0004-half-band-oversampling.md)).
