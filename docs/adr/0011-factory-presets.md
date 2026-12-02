---
status: accepted (built)
---

# Factory presets set every sound parameter through the host

The header has a preset menu with eight factory presets: Tape Warmth, Tube Vocal, Drum Crunch, Bass Grit, Fuzz, Parallel Harmonics, Master Glue and Wavefolder. They live in `src/presets.rs` as lists of parameter values by ID, in plain units.

**A preset sets every parameter except the kept ones.** A parameter a preset doesn't list goes back to its default, so a preset always lands on the same sound whatever was set before. The kept parameters are the output level and the oversampling: they're about the session (gain staging, CPU and latency), not the sound, so they stay where the user put them. The mix isn't kept, because the parallel presets are defined by it.

**Presets go through the host.** Picking one sets each parameter with a begin, set and end gesture through the `GuiContext`, the same path as dragging a control. The host records it, so it can be undone and automated, and the plugin's state has nothing preset-specific to save.

**The menu shows "Custom" once a control moves.** The editor shows a preset's name for as long as every non-kept parameter matches it, and "Custom" otherwise. Nothing remembers which factory preset was picked, so reloading a session shows the right name, and changing the output or the oversampling doesn't drop it.

To fit the menu, the oversampling choice in the header became a dropdown, and the window's minimum width went from 780 to 880 so the curve buttons never sit under it.

## Considered Options

- **Presets as host programs or saved preset files:** each format does it differently (VST3 program lists, CLAP preset discovery, AU factory presets), and none of them reach every host. One menu in the editor works the same everywhere.
- **Presets that only set the parameters they list:** shorter lists, but the result depends on what was set before, so the same preset sounds different each time.
- **Remembering the last preset picked:** would need persisted state and would keep showing a name after the sound has changed.

## Consequences

- Tests check that every preset runs without NaNs, names real parameters with values inside their ranges and unique preset names, and is recognised after it's applied until a non-kept parameter moves.
- A new parameter's default is what every preset gets, unless a preset lists it.
- User presets (ADR 0014) sit in the same menu, under the factory presets. Loading one goes through the same kept-parameter rule and the same host gestures, and only the selected user preset's name is saved with the session.
