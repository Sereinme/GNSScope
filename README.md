# GNSScope

**English** · [简体中文](README.zh-CN.md) · [Workbench guide (中文)](spikes/rune/README.md) · [Receiver validation](docs/receiver-readiness-audit.md)

GNSScope is a Rust software receiver for **recorded GPS L1 C/A signals**. Use the Rune desktop workbench to follow a satellite from acquisition through tracking and navigation decoding, inspect the position solution at a particular instant, and compare runs made with different receiver settings.

[Download GNSScope](https://github.com/Sereinme/GNSScope/releases/latest) · [Watch the 14-second replay](docs/screenshots/tracking-replay.mp4) · [What's new in v0.5.0](docs/releases/v0.5.0.md)

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/workbench-light.png">
  <img src="docs/screenshots/workbench-overview.png" alt="GNSScope replaying a LabSat 4 recording at 46.999 seconds, with nine locked GPS channels, C/N₀ traces, correlators and prompt IQ">
</picture>

*GPS L1 C/A recorded with a LabSat 4, sampled at 10.230 Msps. At 46.999 s, nine channels have confirmed lock and all nine contribute to the first position fix.* [Dark theme](docs/screenshots/workbench-overview.png) · [Light theme](docs/screenshots/workbench-light.png)

## Run the workbench

Download [the latest Rune release](https://github.com/Sereinme/GNSScope/releases/latest) for macOS, Windows or Linux. From v0.2.0 onward, releases and the root Cargo workspace default to [GNSScope on Rune](spikes/rune/Cargo.toml). Install stable Rust and Git. On macOS, also install Xcode Command Line Tools. Run these commands from the repository root.

```sh
cargo run --release --locked
```

To build and open a local macOS app instead, use the [packaging script](scripts/package-rune-macos.sh). It creates an ad-hoc signed, unnotarized bundle.

```sh
./scripts/package-rune-macos.sh
open 'artifacts/GNSScope Workbench.app'
```

Run `cargo build --release --locked` to produce `target/release/gnsscope` (`gnsscope.exe` on Windows). For a macOS disk image, use `./scripts/package-macos-release.sh`. The [v0.1.0 packages](https://github.com/Sereinme/GNSScope/releases/tag/v0.1.0) still provide the original GPUI interface.

### Try it without an IQ file

An empty library opens a 12-second **SIMULATED** preview. To return to it later, choose **Commands → Show simulated receiver example**. Previewing the example leaves the run history unchanged.

1. Select **G16** in **Overview**. The sky view, C/N₀ history and satellite table share the selection.
2. Under **Run landmarks**, choose **Loss of lock** at **5.2 s**. G16 drops out of the sky view and its C/N₀ trace has a gap. The tracked count falls from eight to seven.
3. Choose **Reacq. succeeded** at **6.4 s**. Switch to **Tracking** to inspect G16 at the same instant.
4. Double-click G16 in the value legend to isolate its trace. Click **A**, then the left edge of the gap at **5.1 s**. Click **B**, then the right edge at **6.4 s**. Double-click the plot to expand it and press Esc to return.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/tracking-ab-light.png">
  <img src="docs/screenshots/tracking-ab.png" alt="Simulated G16 C/N₀ trace with A at 5.1 s, B at 6.4 s and two valid samples in the interval">
</picture>

*Why does Δt read 1.3 s?* The last valid sample was at 5.1 s, just before the loss event at 5.2 s. Lock returned at 6.4 s. The events are 1.2 s apart and the valid readings are 1.3 s apart. Only those two readings contribute to the mean.

Use the four-corner icon in the title bar to enter focus layout. Click it again to restore the sidebars at their previous widths. See [chart and layout controls](spikes/rune/README.md) for more options.

To process a signal through the receiver without a recording, choose **PRN 1 demo**. It generates synthetic single-satellite IQ. **Zero IQ** exercises the receiver with silent input.

### Analyze a recording

Hover over a toolbar icon to see its action and any keyboard shortcut. The analysis tabs keep their names visible.

1. Click the page with a plus sign in **Runs** to create a draft. Use the folder icon in **Configuration** to choose the IQ file, or drop a recording onto the window.
2. Check the interleaved signed `Int8` or little-endian `Int16` format, sample rate, intermediate frequency and analysis duration. A new file draft defaults to 4 Msps, `Int16 LE`, 120 seconds and all GPS PRNs. The workbench reads up to 180 seconds from the start of the file.
3. Review the acquisition grid, tracking loops and navigation policy, then select **Start analysis**. Rune can read a matching LabSat INI file. RINEX navigation fallback is opt-in.
4. Click the download icon in the title bar (**Export CSV**) to save observation snapshots by epoch and satellite. Missing measurements stay blank. `elapsed_ms` is the snapshot time and `pvt_age_ms` is the age of the displayed solution.

You can pause, resume or queue analyses and save receiver settings as JSON presets. Completed runs are immutable. **Copy to draft** lets you change parameters before processing the same file again.

## A recorded example · Why does G16 leave the table?

![LabSat 4 replay showing G16 marked suspect at 59.999 s and back in lock at 60.123 s, followed by a look at raw channels](docs/screenshots/tracking-replay.gif)

At **59.999 s**, the receiver marks G16 as suspect. Its earlier trace stays visible, its current reading disappears and the locked count drops to eight. At **60.123 s**, the next saved snapshot, G16 has regained lock and the count returns to nine.

A channel can report C/N₀ and Doppler during trial tracking. GNSScope checks the lock state at each snapshot before plotting a sample or including it in mean C/N₀. To investigate repeated acquisition attempts, click **Show raw channels** in the upper right of the **Tracking** table. All 32 channels in this recording are available for inspection while the chart continues to show confirmed samples only.

The [full replay (MP4)](docs/screenshots/tracking-replay.mp4) also shows Doppler and PLL lock. The filename is anonymized and times are relative to the start of the recording. The raw IQ file stays local.

## Explore the results

| View | What to inspect |
| --- | --- |
| Overview | Sky view, local east/north/up trajectory, position, velocity and time (PVT), and per-satellite C/N₀ |
| Signal | IQ statistics, amplitude distribution, clipping and spectrum |
| Acquisition | Detected peaks, search thresholds, Doppler and code phase |
| Tracking | Lock state, DLL error, PLL lock, early/prompt/late correlators and prompt IQ |
| Navigation | Bit synchronization, subframe arrivals and ephemeris availability |
| Observations | Per-satellite pseudorange, Doppler, signal strength and geometry |
| Position | Relative displacement, scatter, residuals and satellite exclusions |
| Compare | Raw, Hatch-smoothed and Kalman candidate solutions, plus differences between runs |

For a cross-run comparison, choose **Compare → Pin this run**, then open another run from **History**. GNSScope pairs snapshots only at identical elapsed times from the start of each file. Recordings can start at different GPS times.

Open **Settings** with the gear or `⌘,` on macOS to select English or Simplified Chinese, follow the system appearance or choose a theme, and pick one of five accent colors. You can also hide timeline markers or disable reopening the last successful analysis. The separate **Configuration** panel (`⌘I`) controls receiver parameters.

## Receiver and source layout

The receiver reads the recording in a single bounded pass. FFT-based parallel code phase search (PCPS) feeds DLL and Costas PLL tracking. GPS NAV decoding supplies broadcast ephemerides for pseudorange and Doppler measurements. The receiver computes weighted least-squares positions, Doppler velocity and alternative smoothed solutions. Parallel channel updates merge in PRN order, and PVT epochs advance chronologically.

| Source | Purpose |
| --- | --- |
| [spikes/rune](spikes/rune/) | Rune workbench, run queue, settings, SQLite history, replay and CSV export |
| [gnss-core](crates/gnss-core/) | Shared receiver, signal processing, observables and PVT |
| [gnss-data](crates/gnss-data/) | GPS L1 C/A PRN tables |
| [gnss-gui](crates/gnss-gui/) | Original GPUI desktop application in the root Cargo workspace |

The two interfaces share `gnss-core` and keep separate histories. Rune uses `rune-runs.sqlite3` and GPUI uses `runs.sqlite3`. Set `GNSSCOPE_RUNE_LIBRARY` to a separate SQLite file for isolated experiments. To launch GPUI, run `cargo run -p gnss-gui`.

## Validation

Run the workbench checks from the repository root. The macOS rendering checks require Python 3 and the app bundle built above. They use temporary databases.

```sh
cargo test --release --locked
cargo fmt -p gnsscope --check
cargo clippy --release --locked --all-targets -- -D warnings
python3 -B scripts/check-rune-workbench.py
```

To include the receiver and legacy GPUI application in the checks, select the entire workspace.

```sh
cargo test --workspace
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
```

The [receiver readiness audit](docs/receiver-readiness-audit.md) reports results on static CTTC and LabSat recordings. These files are excluded from Git. Full-file and performance regressions require local data under `data/` and explicit selection of ignored tests in a release build. The simulated preview and UI checks do not establish positioning accuracy.

## Scope and further reading

- GNSScope currently supports recorded GPS L1 C/A only. Live SDR input, real-time guarantees, other constellations and other frequencies remain outside the implemented receiver.
- Static tests do not establish high-dynamics performance. Absolute accuracy needs a surveyed reference or independent receiver. Resolving UTC from a truncated GPS week requires an absolute week reference.
- [Roadmap](docs/roadmap.md) · [Domain glossary](CONTEXT.md) · [Architecture decisions](docs/adr/) · [UI architecture](docs/ui-architecture.md)
- [macOS packaging](docs/macos-packaging.md) · [Release workflow](.github/workflows/release.yml) · [Release downloads](https://github.com/Sereinme/GNSScope/releases) with `SHA256SUMS` for macOS, Windows and Linux
