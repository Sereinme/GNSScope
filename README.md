# GNSScope

**English** · [简体中文](README.zh-CN.md) · [Workbench guide (中文)](crates/gnsscope/README.md) · [Receiver validation](docs/receiver-readiness-audit.md)

GNSScope is a Rust software receiver for **recorded GPS signals**. Process L1 C/A, L2C or L5 recordings independently, compare runs and export figures with the data behind them. Use the Rune desktop workbench to follow a satellite from acquisition through tracking and navigation decoding, inspect the position solution at a particular instant, and compare runs made with different receiver settings.

[Download GNSScope 0.8.0](https://github.com/Sereinme/GNSScope/releases/tag/v0.8.0) · [18-second walkthrough](docs/screenshots/v070/review.gif) · [Release notes](docs/releases/v0.8.0.md)

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/v070/light.png">
  <img src="docs/screenshots/v070/overview.png" alt="Simulated GPS sky view, C/N₀ history and channel table">
</picture>

All images on this page use the built-in simulation. [Graphite dark](docs/screenshots/v070/overview.png) · [Light](docs/screenshots/v070/light.png)

## Run the workbench

Download [the latest Rune release](https://github.com/Sereinme/GNSScope/releases/latest) for macOS, Windows or Linux. The workspace builds one desktop application, [GNSScope on Rune](crates/gnsscope/Cargo.toml). To run from source, install stable Rust and Git, plus Xcode Command Line Tools on macOS. From the repository root, run the following command.

```sh
cargo run --release --locked
```

To build and open a local macOS app instead, use the [packaging script](scripts/package-rune-macos.sh). It creates an ad-hoc signed, unnotarized bundle.

```sh
./scripts/package-rune-macos.sh
open 'artifacts/GNSScope Workbench.app'
```

Run `cargo build --release --locked` to produce `target/release/gnsscope` (`gnsscope.exe` on Windows). For a macOS disk image, use `./scripts/package-macos-release.sh`.

On Linux, the DEB installs the launcher and GNSScope icons. For a per-user installation from the `tar.gz`, copy `bin/gnsscope` to `~/.local/bin/` and merge the extracted `share/` tree into `~/.local/share/`. Make sure the desktop session has `~/.local/bin` on its `PATH` so the launcher can find `gnsscope`. Wayland desktops use `io.gnsscope.desktop` to associate the window with its icon.

### Try it without an IQ file

An empty library opens a 12-second **SIMULATED** preview. To return to it later, choose **Commands → Show simulated receiver example**. Previewing the example leaves the run history unchanged.

1. Select **G16** in **Overview**. The sky view, C/N₀ history and satellite table share the selection.
2. Under **Run landmarks**, choose **Loss of lock** at **5.2 s**. G16 drops out of the sky view and its C/N₀ trace has a gap. The tracked count falls from eight to seven.
3. Choose **Reacq. succeeded** at **6.4 s**. Switch to **Tracking** to inspect G16 at the same instant.
4. Double-click G16 in the value legend to isolate its trace. Click **A**, then the left edge of the gap at **5.1 s**. Click **B**, then the right edge at **6.4 s**. Double-click the plot to expand it and press Esc to return.

<picture>
  <img src="docs/screenshots/v070/single.png" alt="Four time-aligned tracking plots for G16">
</picture>

*Why does Δt read 1.3 s?* The last valid sample was at 5.1 s, just before the loss event at 5.2 s. Lock returned at 6.4 s. The events are 1.2 s apart and the valid readings are 1.3 s apart. Only those two readings contribute to the mean.

Use the four-corner icon in the title bar to enter focus layout. Click it again to restore the sidebars at their previous widths. See [chart and layout controls](crates/gnsscope/README.md) for more options.

To process a signal through the receiver without a recording, choose **PRN 1 demo**. It generates synthetic single-satellite IQ. **Zero IQ** exercises the receiver with silent input.

### Analyze an L1 C/A recording

Hover over a toolbar icon to see its action and any keyboard shortcut. The analysis tabs keep their names visible.

1. Click the page with a plus sign in **Runs** to create a draft. Use the folder icon in **Configuration** to choose the recording, or drop it onto the window.
2. Set **Layout** to **I/Q** for interleaved pairs or **I only** for real samples. Choose signed `Int8` or signed little-endian `Int16 LE`. Enter the original sample rate and intermediate frequency (IF). Each I/Q pair or single real value counts as one sample.
3. Enter a positive **Analysis window** in milliseconds. For five minutes, enter `300000`. Processing starts at the beginning and stops at the requested duration or the end of the file, whichever comes first. Defaults are interleaved `Int16 LE`, 4 Msps, 120 seconds and all GPS PRNs.
4. Review the recording check, acquisition grid, tracking loops and navigation policy, then select **Start analysis**. Rune can read a matching LabSat INI file. RINEX navigation fallback is opt-in.
5. Click the download icon in the title bar (**Export CSV**) to save observation snapshots by epoch and satellite. Missing measurements stay blank. `elapsed_ms` is the snapshot time and `pvt_age_ms` is the age of the displayed solution.

GNSScope supports **I only** input for GPS L1 C/A and analysis windows longer than 180 seconds. At nonzero IF, the I channel is sufficient when the sampled signal band and its mirror are separate. Enter the recorded IF in Hz. The workbench warns when the Doppler search overlaps its mirror. At zero IF or at half the sample rate, the Doppler sign is ambiguous with I alone, which can affect tracking and positioning. L2C, L2C CM and L5 still require interleaved `Int8` I/Q. Independent I-only recordings at a real IF have not been verified. The I-only path was checked with real-IF data derived from interleaved IQ.

You can pause, resume or queue analyses and save receiver settings as JSON presets. Completed runs are immutable. **Copy to draft** lets you change parameters before processing the same file again.

### Inspect GPS L5 and compare three bands

The current release is [v0.8.0](docs/releases/v0.8.0.md). [v0.7.0](docs/releases/v0.7.0.md) remains available as the previous release.

1. In **New Run**, select **GPS-L5** and a complete, nonempty file of signed interleaved `Int8` I/Q pairs at 30.69 Msps and zero IF. The receiver searches G01–G32 over the full recording. Leave duration and PRN unrestricted, with no RINEX assistance or initial position.
2. Inspect Q5 pilot lock, I5 symbols, CNAV frames and L5 health. Export CSV to check `sample`, `elapsed_s`, `l5_healthy` and `range_status`. In the 59.96 s recording, six satellites delivered 54 CRC-valid frames. All twelve MT10 messages set bit 54 to 1 (L5 unhealthy), leaving no eligible pseudoranges or fix. Replay shows the no-fix reason: no Q5 tracking, MT10 excluding all tracked signals from ranging, waiting for MT10, a solution failing quality checks, or fewer than four qualified pseudoranges. Healthy synthetic IQ produced fixes. Recorded accuracy on a healthy L5 capture remains unverified. As of 2026-12-21, [GPS.gov](https://www.gps.gov/new-civil-signals) lists L5 as pre-operational with the health bit set unhealthy. [Validation and limits](docs/roadmap.md#gps-l5-validation)
3. Open **Experiment comparison**, select completed L1 C/A, L2C and L5 runs, flag a baseline and choose elapsed time. Apply a common interval and select a PRN such as G28 to compare C/N₀. Each file starts at its own zero. With L5, GPS alignment and cross-run position pairing are disabled. The recordings have no verified common clock or basis for a joint fix.

**Back up before upgrading.** Quit the app and close any other process using the database. Copy the database, any WAL/SHM files and every adjacent `<database>.l5-<id>/` directory including `epochs/` to a separate backup directory. Keep the original file names and companion files from the same backup together. SQLite alone lacks L5 detail. Keep the original IQ separately in its current location.

**Roll back to a previous version.**

1. Quit the new version and confirm that no analysis job is running.
2. Keep the current database and L5 sidecar directories aside. Do not delete them. A previous version may not display new signal types or metadata.
3. Copy the pre-upgrade backup back with its original file names, including any WAL/SHM files and all `.l5-<id>/` directories.
4. Start the previous version with the restored database. To open the restored copy elsewhere, point `GNSSCOPE_RUNE_LIBRARY` at it. Runs completed only in 0.8.0 remain in the kept current library and reappear when you start 0.8.0 again.

Reading or exporting history never rewrites a completed record. Older V01 archives remain readable with structural, ownership and consistency checks, but they lack payload checksums. Without an independent copy, an equal-length change to a middle record may go undetected. Process the original IQ in a new run to create a record with current V02 checks. See [archive compatibility](docs/adr/0003-sqlite-processing-run-library.md).

## Reproduce a figure

In **Signal**, enable Peak Hold and the waterfall. Hover to inspect a bin's frequency, sample time and power. In **Tracking**, select G16 and follow its correlator magnitudes across the loss of lock. Use the export control beside a plot to save SVG, PDF, 300 dpi PNG, interval CSV or a JSON settings report. See [export semantics](docs/ui-architecture.md#research-figures) for units and missing samples.

![Simulated spectrum and discrete FFT waterfall](docs/screenshots/v070/waterfall.png)

## From an event to the tracking loop

![Explore the simulated spectrum, waterfall and tracking history](docs/screenshots/v070/review.gif)

A tracking trial may produce C/N₀ and Doppler readings. The plots and mean use confirmed samples only. Open the raw channel table to inspect trials. The event log preserves raw `LOSS` entries and distinguishes failed trials, confirmed loss and insufficient evidence.

## Inspect an acquisition peak

Open **Acquisition** in the built-in simulation and choose G16. Zoom in on the main peak and move the crosshair to a nearby frequency bin. The code phase and Doppler slices update together. Switch to the 3D surface and drag to inspect the peak and sidelobes from another angle. The example uses simulated power values.

New analyses retain correlation power grids for selected PCPS scans. Earlier runs keep their peak and threshold summaries. Start a new analysis of the original recording to capture grids for those signals. See the [workbench guide in Chinese](crates/gnsscope/README.md#检查捕获矩阵) for details.

![PCPS surface and cross-sections](docs/screenshots/v060/peak.png)

## Review a loss event

Open the event log in the built-in example and filter by `LOSS`. Choose **Investigate loss of lock** on the G16 row at 5.200 s. The last confirmed sample before the event is at 5.100 s. The first confirmed recovery is at 6.400 s. Choose **Compare another satellite** and select G31 to inspect the same interval in both panes. A `REACQ` search alone cannot confirm recovery.

![G16 and G31 at the same instant](docs/screenshots/v060/duo.png)

For a completed run, open **Annotations** on the timeline and click **+** to save a note at the current snapshot. You can attach the active satellite and jump back from the note after restarting. To reuse the pane layout in a different run, press `Cmd+K` on macOS or `Ctrl+K` on Windows and Linux, search for **Workspace presets** and save a named preset. Applying it keeps the current run and time. [Detailed walkthrough in Chinese](crates/gnsscope/README.md#科研复盘)

[Example annotation](docs/screenshots/v060/annotation.png) · [Workspace presets](docs/screenshots/v060/preset.png)

## Explore the results

| View | What to inspect |
| --- | --- |
| Overview | Sky view, local east/north/up trajectory, position, velocity and time (PVT), and per-satellite C/N₀ |
| Signal | Input statistics, amplitude distribution, clipping and spectrum |
| Acquisition | Detected peaks, search thresholds, Doppler and code phase |
| Tracking | Lock state, DLL error, PLL lock, early/prompt/late correlators and prompt IQ |
| Navigation | Bit synchronization, subframe arrivals and ephemeris availability |
| Observations | Per-satellite pseudorange, Doppler, signal strength and geometry |
| Position | Relative displacement, scatter, residuals and satellite exclusions |
| Compare | Raw, Hatch-smoothed and Kalman candidate solutions, plus differences between runs |

To check two runs at a particular instant, choose **Compare → Pin this run**, then open another run from **History**. This view pairs snapshots at identical elapsed times from each file’s start. The GPS times can differ.

Organize recordings into projects in the Runs sidebar. Give each run a short name, add a note or mark it as a favorite. Opening completed runs creates tabs that remember the view and cursor for each run. Use the [experiment comparison](docs/ui-architecture.md#projects-and-experiment-comparison) to compare multiple runs over an interval and inspect changes in receiver settings. For absolute errors, supply independent antenna coordinates or a GPS-timed ECEF trajectory.

Open **Settings** with the gear or `⌘,` on macOS to select English or Simplified Chinese, follow the system appearance or choose a theme, and pick one of five accent colors. You can also hide timeline markers or disable reopening the last successful analysis. The separate **Configuration** panel (`⌘I`) controls receiver parameters.

## Receiver and source layout

The receiver reads the recording in a single bounded pass. FFT-based parallel code phase search (PCPS) feeds DLL and Costas PLL tracking. GPS NAV decoding supplies broadcast ephemerides for pseudorange and Doppler measurements. The receiver computes weighted least-squares positions, Doppler velocity and alternative smoothed solutions. Parallel channel updates merge in PRN order, and PVT epochs advance chronologically.

| Source | Purpose |
| --- | --- |
| [crates/gnsscope](crates/gnsscope/) | Rune workbench, run queue, settings, SQLite history, replay and CSV export |
| [gnss-core](crates/gnss-core/) | Receiver, signal processing, observables and PVT |
| [gnss-data](crates/gnss-data/) | GPS L1 C/A PRN tables |

The workbench saves analysis results and preferences in `rune-runs.sqlite3`. Set `GNSSCOPE_RUNE_LIBRARY` to a separate SQLite file for isolated experiments.

Before upgrading, close the application and back up the entire database directory, including any WAL files and every L5 sidecar directory (`<database>.l5-<id>/` with `epochs/`). Runs shows the snapshot size and combined library size. Old runs retain their original summaries. For V01 L5 archives, replay checks structure, ownership and consistency but not payload checksums. Process the original IQ again to create a new record with V02 checks. To roll back, quit the new version, keep the current library aside, restore the pre-upgrade backup and start the previous version on it. Windows downloads do not have a publisher signature. For Chinese text on Linux, install a CJK font such as Noto Sans CJK.

## Validation

Run the workbench checks from the repository root. The macOS rendering checks require Python 3 and the app bundle built above. They use temporary databases.

```sh
cargo test --release --locked
cargo fmt -p gnsscope --check
cargo clippy --release --locked --all-targets -- -D warnings
python3 -B scripts/check-rune-workbench.py
```

To check the workbench, receiver and PRN tables without external recordings, run the unit tests for all libraries and binaries.

```sh
cargo test --release --workspace --locked --lib --bins
cargo fmt --all --check
cargo clippy --release --workspace --locked --all-targets -- -D warnings
```

Use `cargo test --release --workspace --locked` to include integration tests. The `bit_sync_analysis` and `doppler_verify` suites require `data/2013_04_04_GNSS_SIGNAL_at_CTTC_SPAIN/2013_04_04_GNSS_SIGNAL_at_CTTC_SPAIN.dat`.

The [receiver readiness audit](docs/receiver-readiness-audit.md) reports results on static CTTC and LabSat recordings. These files are excluded from Git. Full-file and performance regressions require local data under `data/` and explicit selection of ignored tests in a release build. The simulated preview and UI checks do not establish positioning accuracy. L5 validation uses healthy synthetic IQ and the 59.962557 s LabSat 4 negative recording. See [GPS L5 validation](docs/roadmap.md#gps-l5-validation) for the checks and their limits.

### Compare GPS L2C fixes with independent truth

The [truth comparison tool](scripts/l2c_accuracy.py) accepts a GPS-L2C export from Rune 0.7.0 or the epoch CSV from the core example. Supply a synchronized antenna trajectory with the header `gps_week,gps_sow,x_m,y_m,z_m`. Use full GPS weeks, seconds of week and WGS84 ECEF coordinates in meters, sorted by strictly increasing time. Run from the repository root with Python 3.12 and NumPy. Choose a new output directory.

```bash
python3 -B scripts/l2c_accuracy.py --truth-only --epochs l2c.csv \
  --truth truth.csv --max-gap-s 1 --out target/l2c-truth-01
```

The tool matches fixes by GPS time and interpolates linearly in ECEF across gaps of at most one second. It never extrapolates. The output `truth.csv` gives the match status and solution minus truth at each epoch. `summary.json` reports ENU, horizontal and 3D errors, with separate coverage fractions for all epochs and for valid fixes. Only the offline comparison reads the truth file.

## Scope and further reading

- For L1 C/A use the default profile. Choose **New Run → GPS-L2C** for standalone GPS L2C positioning. Use a full recording of signed interleaved Int8 I/Q at 10.23 Msps and zero IF. The [L2C receiver](crates/gnss-core/src/l2c.rs) obtains timing, orbit and clock data from CNAV. It needs at least four usable satellites. The separate [GPS L2C CM preview](crates/gnss-core/examples/l2cm_preview.rs) provides single-channel diagnostics only.
- Choose **New Run → GPS-L5** for standalone GPS L5 positioning. Use a complete, nonempty recording of signed interleaved Int8 I/Q at 30.69 Msps and zero IF, with all PRNs and the full duration. The [L5 receiver](crates/gnss-core/src/l5.rs) uses Q5 pilot ranging and I5 CNAV. One satellite produces a qualified pseudorange when MT10 bit 54 is 0 (healthy), a valid ephemeris is available, the Q5 inter-signal correction is applied and tracking quality is sufficient. A position solution needs at least four independent satellites with qualified observations. On the current LabSat 4 L5 recording, all tracked signals are unhealthy, so it produces no fix. Healthy synthetic IQ produces fixes, but accuracy on a healthy real recording remains unverified.
- For L1 C/A, **Layout** accepts interleaved **I/Q** or **I only** with signed Int8 or little-endian Int16 LE. I-only input at zero IF or at half the sample rate has an ambiguous Doppler sign. L2C, L2C CM and L5 require interleaved `Int8` I/Q.
- L1, L2C and L5 run separately. Live SDR input, real-time guarantees and dual-frequency positioning remain out of scope. Comparing recordings across bands by elapsed time does not establish a common clock.
- Static tests do not establish high-dynamics performance. Absolute accuracy needs a surveyed reference or independent receiver. Resolving UTC from a truncated GPS week requires an absolute week reference.
- [Roadmap](docs/roadmap.md) · [Domain glossary](CONTEXT.md) · [Architecture decisions](docs/adr/) · [UI architecture](docs/ui-architecture.md)
- [macOS packaging](docs/macos-packaging.md) · [Release workflow](.github/workflows/release.yml) · [Release downloads](https://github.com/Sereinme/GNSScope/releases) with `SHA256SUMS` for macOS, Windows and Linux
