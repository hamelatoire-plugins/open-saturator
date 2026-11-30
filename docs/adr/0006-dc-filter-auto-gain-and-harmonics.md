---
status: accepted (built)
---

# The DC filter, auto gain and harmonics view all work from the curve itself

**DC filter.** A lopsided curve (Tube, or any curve with bias) leaves a DC offset. A one-pole, one-zero high-pass at 10 Hz after the curve takes it out. It's on by default. Switching it glides over 30 ms between the filtered and unfiltered signal, so it doesn't click.

**Auto gain.** Turning up the drive makes a saturator louder, which makes more drive sound better than it is. With Auto Gain on (the default), the wet signal is scaled so that a -12 dBFS sine comes out at its own RMS level. The curve is evaluated over one cycle of that sine at the current drive and bias, with the DC taken out, and the gain is the ratio of the RMS levels, kept within ±24 dB. It's worked out at control rate whenever the curve, drive or bias moves, and glides over 30 ms. Real material at other levels comes out close to, not exactly at, its input level.

**Harmonics view.** The editor shows the harmonics that a sine at the current input level (or -6 dBFS when nothing plays) gets from the curve, from a 512-point DFT of one cycle through it. It's computed from the curve on the editor thread, not measured from the audio: it shows what the curve adds, without aliasing, the emphasis filters or the material's own spectrum, and costs nothing on the audio thread.

## Considered Options

- **Auto gain that measures the actual output's loudness:** follows any material, but it's a slow compressor in disguise and pumps. The reference-sine gain only moves when the drive, bias or curve does.
- **An FFT analyzer of the output for the harmonics view:** shows the real sound, but on music the added harmonics drown in the material's own spectrum. The curve's harmonics show what each curve and the bias do.

## Consequences

- Tests check that the DC filter removes the bias offset, that auto gain keeps a -12 dBFS sine within 1 dB at any drive on every curve, and that only Tube and biased curves add even harmonics.
