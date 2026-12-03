# Open Saturator

A saturation and distortion plugin (VST3 and CLAP, plus an Audio Unit on macOS) in Rust, built with nice-plug and egui. `README.md` covers the features, how to build it and the release process. `docs/adr/` records why things are the way they are: read the ADR before changing what it covers. An ADR marked `proposed` isn't built on `main`.

## Commands

```sh
cargo test --lib                      # curve formulas and symmetry, oversampling latency and aliasing, DC filter, auto gain, presets, user presets
cargo xtask bundle saturator --release    # target/bundled/<name>.vst3 and .clap
cargo run --release --bin saturator-standalone -- --input-device ""
```

Check changes to the editor in a host or the standalone, since the tests only cover the DSP.

## Where things are

- `src/dsp/curves.rs`: the six transfer curves (ADR 0003).
- `src/dsp/oversampling.rs`: the half-band FIR cascade and its exact latency (ADR 0004).
- `src/dsp/filters.rs`: the emphasis tilt (ADR 0005) and the DC blocker.
- `src/dsp/saturator.rs`: the whole signal path, the curve crossfade, the auto gain and the harmonics the editor shows (ADR 0006). It has no dependency on nice-plug, so the tests drive it directly.
- `src/presets.rs`: the factory presets, what they keep and how the editor applies and recognises them (ADR 0011).
- `src/user_presets.rs`: user presets as JSON files, with the menu's Save, Delete and Folder (ADR 0014). It's copied unchanged from Open Lo-fi, so a fix here goes to every plugin; keep plugin-specific code out of it.
- `installer/linux/build.sh`: the Linux packages (.deb, .rpm and Arch) that install the plugins to `/usr/lib/vst3` and `/usr/lib/clap` (ADR 0015).
- `src/lib.rs`: parameters, smoothing, latency reporting and the preset tests. `src/editor.rs`: the transfer curve, harmonics view, meters and controls, with the simple and advanced views (ADR 0013). A new control goes in one view or the other; an advanced-only one also goes in `SaturatorParams::hidden_changes`.

## Rules the code depends on

- **Real-time safe `process`:** allocate every buffer in `activate()` (the oversampler keeps room for every factor). `assert_process_allocs` fails debug builds that allocate in `process`, so test with a debug build after touching that path.
- **Smooth changes:** continuous parameters go through nice-plug's smoothers; the curve, the DC filter and the auto gain are crossfaded or glided in `Saturator`. Don't switch any of them abruptly.
- **Latency matches the filters:** `Oversampler::latency_for` is derived from the tap counts, the plugin reports it, and the dry path is delayed by it. The tests pin the values (0, 39, 45, 48); change them with the filters, never by hand.
- **Saved identities are permanent:** hosts save the parameter `#[id]`s, the `CurveType` and `OversamplingFactor` variant `#[id]`s, the `advanced_view` persist key (ADR 0013), the `user-preset` persist key (ADR 0014), `CLAP_ID`, `VST3_CLASS_ID`, the AU's manufacturer and subtype codes in `au/CMakeLists.txt` (ADR 0010), the installer's `AppId` (ADR 0009) and the macOS package identifiers (ADR 0012). Renaming one breaks every saved session or install, so add new ones beside the old ones.
- **GPL-3.0-or-later:** the project's licence (ADR 0002). A new dependency needs a GPL-compatible licence.

## Pull requests

- `main` only accepts pull requests, and a ruleset requires the checks `Build windows`, `Build linux` and `Build macos-universal` by name. Renaming the build job in `.github/workflows/build.yml` means updating the ruleset.
- A merged pull request publishes a release only when it has a `release:patch`, `release:minor` or `release:major` label (ADR 0008). Leave the label to the user unless they name one.
- Commit with the GitHub noreply address. The repository is public, so personal email addresses, local paths and credentials stay out of commits.
- Stage files by exact path.
- Show visible changes with screenshots in the pull request description. For changes with nothing visible, say so instead.
- After a release, `/update-website` brings `site/` up to date with it.
