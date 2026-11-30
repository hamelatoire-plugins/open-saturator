---
status: accepted (built)
---

# Rust and nice-plug for the plugin

The saturator ships as VST3 and CLAP plugins for Windows, macOS and Linux. We chose Rust with [nice-plug](https://codeberg.org/RustAudio/nice-plug), the RustAudio community's maintained fork of nih-plug, and an egui editor: the same stack as the rest of the family (Open Guitar Tuner, Open Spectrum Analyzer and the others), so they share their build, release and installer setup. nice-plug builds both formats and a standalone app from one crate. egui redraws every frame, which suits a live transfer curve and meters.

The editor is an `EguiEditor` driven by a `NiceEguiApp`, with its `EguiEditorState` on the plugin. egui is a direct dependency, kept on the version nice-plug-egui uses (0.37).

## Considered Options

- **JUCE (C++):** the industry standard, with AU and AAX, but C++ and a heavy framework, and it would split this plugin from the rest of the family.
- **nih-plug:** what the family started on, but it's no longer developed much.

## Consequences

- No native AU or AAX. The Audio Unit is the CLAP wrapped by clap-wrapper ([ADR 0010](0010-audio-unit-through-clap-wrapper.md)).
- nice-plug isn't on crates.io, so it's pinned to a git commit on Codeberg in `Cargo.toml`, the same commit as the other plugins.
