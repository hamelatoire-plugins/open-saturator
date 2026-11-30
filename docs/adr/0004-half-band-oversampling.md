---
status: accepted (built)
---

# Oversampling with cascaded linear-phase half-band FIR filters

A curve adds harmonics far above Nyquist, which fold back down as inharmonic aliasing. The saturator can run the curve at 1x, 2x, 4x or 8x the host rate (4x by default). Each factor is a cascade of 2x stages (`src/dsp/oversampling.rs`). Every stage uses one linear-phase half-band FIR filter, a Kaiser-windowed sinc (β = 7.86, about 80 dB down), both to interpolate on the way up and to decimate on the way down:

- **First stage, 79 taps:** its transition band sits on the host's Nyquist frequency, so it has to be steep. It passes to about 0.43 of the host rate and stops from 0.57.
- **Later stages, 23 taps:** the first stage only lets the host's own band through, so the later ones have a wide transition band and can be short.

A half-band filter has every other tap zero and its centre tap exactly ½. The interpolator splits into two polyphase branches, one of which is a pure delay, and the decimator only computes the samples it keeps.

## Latency

The filters are linear-phase, so the delay is exact and known: stage `k` (from 0) delays by its centre tap `c` samples at its own input rate, which is `c / 2^k` host samples. That's 39 at 2x, 44.5 at 4x and 47.25 at 8x. A short delay at the highest rate rounds the total up to whole host samples: **0, 39, 45 and 48 samples** at 1x, 2x, 4x and 8x. The plugin reports this latency to the host, updates it when the factor changes, and delays the dry signal by the same amount, so the dry/wet mix never comb-filters.

## Considered Options

- **IIR (elliptic or polyphase allpass) half-bands:** far cheaper and with almost no latency, but not linear-phase. The wet signal would be phase-shifted near the top of the band against the dry one, so the mix control would comb-filter, and there'd be no exact latency to report.
- **One long filter straight to 8x:** simpler, but much more expensive than the cascade, because every tap runs at the highest rate.
- **Minimum-phase FIR:** lower latency, but the same mix problem as IIR.

## Consequences

- The oversampling factor isn't automatable: switching it restarts the filters and changes the latency, which hosts only pick up between blocks.
- The tests check the stopband, that a linear round trip is exactly the input delayed by the reported latency (and not by one sample more or less), that a half-dry, half-wet mix stays flat, and that the aliasing of a hard-driven 15 kHz sine falls at 2x, further at 4x and 8x. Measured at 48 kHz with 18 dB of drive into Soft: -10.8 dB at 1x, -18.1 at 2x, -45.9 at 4x, -65.6 at 8x.
- Changing the tap counts changes the latency, so update the tests and the README with them.
