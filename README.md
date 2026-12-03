# Open Saturator

A saturation and distortion plugin in the style of a stock DAW saturator, in VST3 and CLAP
formats (plus Audio Unit on macOS), written in Rust with
[nice-plug](https://codeberg.org/RustAudio/nice-plug) and egui.

<img src="docs/screenshots/plugin-saturator.png" alt="The saturator's simple view on the Tube Vocal preset: the preset menu, the lopsided Tube transfer curve, its even and odd harmonics, input and output meters, the curve buttons with drive, output, mix and auto gain, and an orange note that bias and emphasis are set in the advanced view" width="780">

The simple view (the default) has the curve, drive, output, mix and auto gain. ADVANCED adds
the bias, the emphasis and its frequency, the DC filter and the oversampling:

<img src="docs/screenshots/advanced.png" alt="The saturator's advanced view: a third row of controls with bias, emphasis, emphasis frequency and the DC filter, and the oversampling menu in the header" width="780">

- **Six curves:** Soft (`tanh`), Hard clip, Tube (lopsided, with even harmonics), Tape (the
  gentlest knee), Foldback and Sine Fold. Every curve has unity gain for quiet signals, so the
  drive means the same on each, and switching curve crossfades.
- **Drive** from 0 to 36 dB and a **bias** that makes any curve lopsided for even harmonics.
- **Emphasis:** tilt the signal by up to ±18 dB around a pivot from 50 Hz to 10 kHz before
  the curve, and back after it, to saturate mostly the lows or mostly the highs without
  changing the tone of clean material.
- **DC filter** (10 Hz) to take out the offset lopsided curves leave.
- **Auto gain** that keeps the level steady as you turn up the drive, an **output gain** of
  ±24 dB and a **dry/wet mix**, with the dry signal delayed to match so the mix never
  comb-filters.
- **Oversampling** at 1x, 2x, 4x or 8x with linear-phase filters, to keep aliasing down. The
  latency (0, 39, 45 or 48 samples) is reported to the host.
- **Eight factory presets** in the header: Tape Warmth, Tube Vocal, Drum Crunch, Bass Grit,
  Fuzz, Parallel Harmonics, Master Glue and Wavefolder. Picking one sets every control except
  the output and the oversampling, through the host so it can be undone, and the menu shows
  "Custom" once you change a control.
- **User presets**: **Save** the current settings under a name, pick them from the same menu
  under the factory presets, and **Delete** them. Each is a JSON file you can back up or share,
  in `Documents\Hamelatoire\Open Saturator\Presets` on Windows,
  `~/Documents/Hamelatoire/Open Saturator/Presets` on Linux and
  `~/Library/Audio/Presets/Hamelatoire/Open Saturator/Presets` on macOS; **Folder** opens it. The
  menu remembers the preset with the project. See
  [ADR 0014](docs/adr/0014-user-presets.md).
- **Live transfer curve** with the input level marked on it, a **harmonics view** of what the
  curve adds to a sine at the input level, and input and output meters.
- **Simple and advanced views:** the simple view hides bias, emphasis, the DC filter and the
  oversampling, and says so in orange when any of them is set ("Also set in Advanced: Bias");
  click that to show them. Hidden controls keep working and stay automatable, and the view is
  saved with the session ([ADR 0013](docs/adr/0013-simple-and-advanced-views.md)).
- Every control is smoothed. Drag the corner to resize the window. Drag a value field up or
  right to raise it, hold Shift for fine steps, and double-click to reset it.

## How it works

```text
in ─┬─ emphasis ─ ×drive ─ ↑N ─ curve(x + bias) ─ ↓N ─ de-emphasis ─ DC filter ─ ×auto gain ─┐
    └─ delay (the oversampling latency) ──────────────────────────────────────── dry/wet mix ─ ×output
```

`src/dsp/curves.rs` has the curves ([ADR 0003](docs/adr/0003-curve-set.md)).
`src/dsp/oversampling.rs` runs the curve at up to 8x through cascaded half-band FIR filters
whose delay is exact, so the plugin can report it and line up the dry signal
([ADR 0004](docs/adr/0004-half-band-oversampling.md)). `src/dsp/filters.rs` has the emphasis
tilt and its exact inverse ([ADR 0005](docs/adr/0005-emphasis-tilt.md)) and the DC filter.
`src/dsp/saturator.rs` puts them together, with the auto gain and the harmonics the editor shows,
both worked out from the curve itself
([ADR 0006](docs/adr/0006-dc-filter-auto-gain-and-harmonics.md)).

Decisions behind the design, and the alternatives that were turned down, are recorded in
[`docs/adr/`](docs/adr). Check there before changing how something works. An ADR marked
`proposed` isn't built on `main` yet.

## Building

```sh
cargo xtask bundle saturator --release
```

This writes `target/bundled/OpenSaturator.vst3` and `OpenSaturator.clap`. On Windows, copy them to
`C:\Program Files\Common Files\VST3` and `C:\Program Files\Common Files\CLAP`, or use the
installer below.

Every push to `main` and every pull request is built for Windows, Linux and macOS (universal:
Apple Silicon and Intel) by `.github/workflows/build.yml`. The bundles are attached to each run
as artifacts. A pull request that only changes the website or documentation (`site/`, `docs/`,
`.claude/`, `.github/workflows/pages.yml` or any `.md` file) skips the build steps, so its
required checks pass at once.

The macOS build also has `OpenSaturator.component`, an Audio Unit for Logic, GarageBand and
other hosts that only load Audio Units. It's the CLAP wrapped with
[clap-wrapper](https://github.com/free-audio/clap-wrapper), with the CLAP inside it, so it works
on its own. To build it on a Mac, run `./au/build.sh` after
`cargo xtask bundle-universal saturator --release`. CI checks it with Apple's `auval`.

The macOS builds aren't signed, so macOS blocks them at first. After copying them to
`~/Library/Audio/Plug-Ins/VST3`, `~/Library/Audio/Plug-Ins/CLAP` and
`~/Library/Audio/Plug-Ins/Components`, clear the quarantine flag with
`xattr -dr com.apple.quarantine` on each bundle.

There's also a standalone app:

```sh
cargo run --release --bin saturator-standalone -- --input-device ""
```

An empty `--input-device` lists the available inputs. Pass one of the names to run it through
the saturator. If WASAPI complains about the buffer size, pass `--sample-rate` and
`--period-size` to match the interface, such as `--sample-rate 44100 --period-size 1024`.

### Installing on Windows with the wizard

Download `open-saturator-<version>-windows-setup.exe` from the
[latest release](https://github.com/hamelatoire-plugins/open-saturator/releases/latest) and run
it. It asks for administrator rights, then has a checkbox for each format: VST3 goes to
`C:\Program Files\Common Files\VST3` and CLAP to `C:\Program Files\Common Files\CLAP`. Run it
again to update. The installer isn't signed, so SmartScreen may warn about it. Choose
"More info", then "Run anyway".

To build the installer yourself, install [Inno Setup](https://jrsoftware.org/isinfo.php) 6,
bundle the plugin, then run `installer/windows/build.ps1`:

```powershell
cargo xtask bundle saturator --release
./installer/windows/build.ps1
```

It writes the installer to `target/installer/`.

### Installing on macOS with the installer

Download `open-saturator-<version>-macos.pkg` from the
[latest release](https://github.com/hamelatoire-plugins/open-saturator/releases/latest) and open it.
Choose **Customize** to untick formats. The plugin (universal: Apple Silicon and Intel) goes to
`/Library/Audio/Plug-Ins/VST3`, `.../CLAP` and `.../Components` (the Audio Unit),
so the installer asks for an administrator password. Open a newer one to update.

The package isn't signed or notarized yet, so macOS refuses to open it at first:

- **macOS 15 Sequoia and later:** click **Done**, open **System Settings → Privacy & Security**,
  scroll down to the message about the package and click **Open Anyway**, then confirm with your
  password.
- **macOS 14 and earlier:** Control-click (or right-click) the package in Finder, choose
  **Open**, then **Open** again in the dialog.

Plugins installed by the package aren't quarantined, so they load without the `xattr` step the
zip needs. If you copied the plugin to `~/Library/Audio/Plug-Ins` before, delete that copy so
your host doesn't list it twice. macOS has no uninstaller for packages: to remove the plugin,
delete its bundles from the folders above, then forget its receipts:

```sh
pkgutil --pkgs | grep com.hamelatoire.open-saturator
sudo pkgutil --forget com.hamelatoire.open-saturator.vst3   # and .clap, .au
```

To build the package yourself on a Mac, bundle the plugin and the Audio Unit as above, then run
`./installer/macos/build.sh`. It writes the package to `target/installer/`. See
[ADR 0012](docs/adr/0012-macos-installer-with-pkgbuild.md).

### Installing on Linux with the packages

Download the package for your distribution from the
[latest release](https://github.com/hamelatoire-plugins/open-saturator/releases/latest):

```sh
sudo apt install ./open-saturator-<version>-linux-amd64.deb        # Debian and Ubuntu
sudo dnf install ./open-saturator-<version>-linux-x86_64.rpm       # Fedora
sudo pacman -U ./open-saturator-<version>-linux-x86_64.pkg.tar.zst # Arch
```

The packages install the plugin system-wide, to `/usr/lib/vst3/OpenSaturator.vst3` and
`/usr/lib/clap/OpenSaturator.clap`, so every user sees it. They need root, and aren't signed yet.
Remove it with `sudo apt remove open-saturator`, `sudo dnf remove open-saturator` or
`sudo pacman -R open-saturator`. Without root, copy the bundles from the zip into `~/.vst3` and
`~/.clap` instead. If you did that before, delete the copy so your host doesn't list it twice.

To build a package yourself, bundle the plugin, then run `./installer/linux/build.sh`. It writes
the packages it can to `target/installer/`: `.deb` needs `dpkg-deb`, `.rpm` needs `rpmbuild`, and
the Arch package needs `makepkg` run as a normal user. See
[ADR 0015](docs/adr/0015-linux-packages.md).

## Tests

```sh
cargo test --lib
```

The tests check each curve against its formula, that each has unity slope at zero, and that
every curve but Tube is point-symmetric (odd harmonics only) while Tube and any bias add even
harmonics. For the oversampler, they check the half-band filter's shape and stopband, that a
linear round trip at every factor is the input delayed by exactly the reported latency, that a
50 % mix doesn't comb-filter, and that the aliasing of a hard-driven 15 kHz sine at 48 kHz
falls with each factor (at +18 dB into Soft: -10.8 dB at 1x, -18.1 at 2x, -45.9 at 4x and
-65.6 at 8x, relative to the fundamental). They also check that the DC filter removes the bias
offset, that emphasis and de-emphasis cancel, that auto gain holds a -12 dBFS sine within 1 dB
at any drive, and that a change of curve crossfades rather than jumps. For user presets, they
check that a saved preset loads back to the same values, that kept parameters are left alone,
that unknown and missing parameters and bad files are handled, that file names are safe, and
that the selected preset's name is saved with the session.

## Releases

To publish a [release](https://github.com/hamelatoire-plugins/open-saturator/releases), add a
label to the pull request before merging it:

| Label           | Example         |
| --------------- | --------------- |
| `release:patch` | 0.1.4 → 0.1.5   |
| `release:minor` | 0.1.4 → 0.2.0   |
| `release:major` | 0.1.4 → 1.0.0   |

A merge without one of these labels publishes nothing. The release has the VST3 and CLAP
bundles for Windows, Linux and macOS attached, the Audio Unit in the macOS zip, the Windows and macOS
installers and the Linux packages. To publish a specific version, push a tag such as `v0.2.0`. See
[ADR 0008](docs/adr/0008-release-label-on-the-pull-request.md).

After a release, run `/update-website` in Claude Code. The skill in
`.claude/skills/update-website/` compares the site in `site/` with what the release contains,
then opens a pull request for whatever is out of date.

## Licence

GPL-3.0-or-later; see `COPYING`.
