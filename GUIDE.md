# GNSScope tutorials

[Home](README.md) · [简体中文](GUIDE.zh-CN.md) · [Views and parameters](https://sereinme.github.io/GNSScope/guide/) · [Install](#run-the-workbench) · [First recording](#analyze-an-l1-ca-recording) · [Backup](#back-up-and-roll-back) · [Validation](#validation)

GNSScope is an offline Rust software receiver for recorded signals. Each run processes one GPS signal family (L1 C/A, L1C, L2C or L5) or BeiDou B1I. [B1I and L1C](#inspect-beidou-b1i-and-gps-l1c) require 0.8.7 or later.

Start with the [built-in simulation](#try-it-without-an-iq-file), then try [acquisition](#inspect-an-acquisition-peak), [loss of lock](#review-a-loss-event) or [an offline experiment report](#reproduce-an-experiment-report).

| [GPS L5 · Position fix](#inspect-gps-l5-and-compare-three-bands) | [GPS L5 · Too few observations](#inspect-gps-l5-and-compare-three-bands) |
| --- | --- |
| ![Six healthy synthetic L5 signals with a fix at 19.200 s](docs/screenshots/v080/l5-timeline.png) | ![Injected MT10 fault with six Q5 locks and only three qualified ranges](docs/screenshots/v080/l5-no-fix.png) |
| Healthy synthetic IQ. The first fix stays selected at 19.200 s while the pointer previews 30.000 s. | At 45.000 s during an injected health fault, all six pilots remain locked, but only three satellites qualify for ranging. |
| **[L1 C/A · I-only IF check](#analyze-an-l1-ca-recording)** | **[Three-band comparison](#inspect-gps-l5-and-compare-three-bands)** |
| ![I-only draft showing a nonzero IF and a check for mirror overlap](docs/screenshots/v080/i-only.png) | ![Three independent runs compared by elapsed file time](docs/screenshots/v080/comparison.png) |
| Example settings with no file loaded. At 4 Msps and 1.25 MHz IF, the Doppler search is clear of its mirror. | The three bands run independently, each timed from its own recording start. There is no verified shared clock or combined multi-band fix. |

The L5 screenshots use synthetic IQ with strict health checks. [Sky recording and validation limits](docs/roadmap.md#gps-l5-validation) · [Screenshots and data sources](docs/screenshots/v080/MANIFEST.md)

## Run the workbench

[Back up your library](#back-up-and-roll-back) before upgrading. In 0.8.3 and later, open **[Settings → Updates](#check-for-updates)**. In 0.8.1 and 0.8.2, open **Settings → About → Check for updates** and use GitHub CLI for verification. For 0.8.0 and earlier, portable builds or a manual installation, download an [official package](https://github.com/Sereinme/GNSScope/releases/latest).

- **macOS** — Both the Apple silicon and Intel DMGs require macOS 13.0 or later. The apps have ad hoc signatures and lack Apple notarization. [Installation steps](docs/macos-packaging.md#install-and-open)
- **Linux x86_64** — The DEB and `tar.gz` require glibc 2.35 or later (`libc6 >= 2.35` on Debian and Ubuntu) and a working Vulkan driver. CI checked the unpacked packages on Ubuntu 22.04.
- **Windows x64** — The installer and portable ZIP have no publisher signature.

For a manual download, use the checksum list from the same release as the package. For 0.8.8, see [SHA256SUMS](https://github.com/Sereinme/GNSScope/releases/download/v0.8.8/SHA256SUMS). The [verification command](docs/qa.md#release-verification) checks all six downloads without installing them.

The workspace builds one desktop application, [GNSScope on Rune](crates/gnsscope/Cargo.toml). To run from source, install stable Rust and Git, plus Xcode Command Line Tools on macOS. From the repository root, run the following command.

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

### Check for updates

In 0.8.3 and later, open **Settings → Updates**. **GitHub direct** is the default. If GitHub is hard to reach, choose **gh-proxy** and check again. This sends requests for public release metadata, packages and attestations through `gh-proxy.com`. Recording paths, IQ and run history stay local. **Settings → About** shows the running version, OS and architecture offline. Published 0.8.1 and 0.8.2 builds keep [their original update controls](docs/validation/0.8.1/README.md#updates) in About.

Choose **Check for updates**. Starting in 0.8.5, GNSScope downloads a newer stable installer on either connection, verifies its SHA-256 and official build provenance, then schedules installation on a safe quit. Choose **Quit and install** to do it now, **Later** to skip this quit, or cancel during download. The only switch, **Check at launch**, starts the same process at launch. It defaults to off and has no effect on manual checks. The selected connection and launch preference carry over from [0.8.3 and 0.8.4](docs/validation/0.8.3/README.md#stable-updates), which had a separate automatic installation switch.

[Back up your library](#back-up-and-roll-back) first. Pause playback and finish queued work, edits and exports. On quit, GNSScope checks for pending work and confirms that the library was saved.

- **Windows installer** builds updating to 0.8.8 or later need just one click on **Quit and install**. Setup updates the existing folder and opens the new version automatically, without a wizard. A scheduled update also runs on normal quit. If the executable is in use, close other GNSScope windows and retry. Opening the installer manually still gives you the setup options. Windows may display a security prompt.
- On **macOS**, a writable app updates and restarts automatically. **Linux DEB** opens the system installer, which may request confirmation. Portable ZIP and tar.gz packages require manual installation. See [update checks and recovery](docs/validation/0.8.3/README.md#stable-updates).

### Try it without an IQ file

An empty library opens a 12-second **SIMULATED** preview. To return to it later, choose **Commands → Show simulated receiver example**. Previewing the example leaves the run history unchanged.

1. Select **G16** in **Overview**. The sky view, C/N₀ history and satellite table share the selection.
2. Under **Key events**, choose **Confirmed loss** at **5.2 s**. G16 drops out of the sky view and its C/N₀ trace has a gap. The tracked count falls from eight to seven.
3. Choose **Lock restored** at **6.4 s**. In [Tracking](docs/screenshots/v083/analysis/tracking-en.png), click the **G16** label if it is not already selected. Choose **Open single-satellite tracking** to inspect the [four synchronized traces and navigation band](docs/screenshots/v083/analysis/single-en.png).
4. Return to multi-satellite tracking. In the preview, click the **short line to the left of G16** to hide or show the trace. Double-click it to isolate G16. Double-click it again to restore all traces.
5. To [measure the gap](docs/screenshots/v083/analysis/measure-en.png), click **A** and then the last point before the gap at **5.1 s**. Click **B** and then the first point after it at **6.4 s**. Double-click the plot to expand it and press Esc to return.

In [Inspector](docs/screenshots/v083/analysis/inspector-en.png), pin G16 at 4.000 s and jump to the loss. The pinned snapshot stays at 41 of 120 while the plots and status bar follow the cursor. Unpin to inspect the gap. When space permits, the timeline shows confirmed losses and recoveries in the visible interval. Hover over a marker for details or open the event log.

*Why does Δt read 1.3 s?* The last valid sample was at 5.1 s, just before the loss event at 5.2 s. Lock returned at 6.4 s. The events are 1.2 s apart and the valid readings are 1.3 s apart. Only those two readings contribute to the mean.

Open **Commands** (`⌘K` on macOS, `Ctrl+K` on Windows and Linux). Try `G16 PLL` or `6.4 s`. Use ↑ and ↓ to select a result and Enter to run it. Press Esc or click outside to return to your view. Choose **Enter focus layout** to hide both sidebars. The four-corner button then restores their previous widths. For two views of the same run, choose **Split analysis**.

In **Tracking**, **Navigation**, **Observations** and **Compare**, arrows appear beside the table title when some columns are out of view. Choose **Next columns** to see the last column and **Previous columns** to return. You can also scroll horizontally or press `Tab` to focus an available arrow and activate it with Enter or Space. Only that table moves. Your satellite selection, replay position and the plot in the other pane stay in place.

To process a signal through the receiver without a recording, choose **PRN 1 demo**. It generates synthetic single-satellite IQ. **Zero IQ** exercises the receiver with silent input.

### Start or continue a draft

In 0.8.9, **New analysis** (`⌘N` / `Ctrl+N`) always opens the [recording picker](docs/screenshots/v089/draft.png) with no file selected. Click **Choose recording…** or drop the recording onto the window. You can drop a `.dat` or `.LS4` file together with the matching INI from the same folder.

- To pick up where you left off, find the filename on the picker and select **Continue draft**. Use the arrow by the draft count to cycle through other drafts. Unsubmitted edits stay in this window until you close it. Use **Save preset…** to keep the settings across restarts. Starting or queuing the analysis submits the current draft.
- To switch recordings, use **Change file…** beside the filename or press `⌘O` / `Ctrl+O`. Cancelling keeps your edits. If settings conflict, check the encoding, sample rate and IF or use **Reset parameters** to keep the file and read its metadata again.
- While **Checking recording…** is visible, you can change the file, clear the draft or start a new draft. GNSScope checks the file again before starting or queuing the analysis. Switching drafts during that check cancels the submission. If the button is disabled, look beside it for the reason. The message moves to the main pane when you hide Configuration.
- If you moved the recording, use **Change file…** to locate it. While the file is missing, GNSScope keeps the draft and disables starting and queuing. You can still replay saved snapshots.
- To discard one draft, select **Clear draft** and confirm. Press `Esc` to cancel. The recording, presets, active job, queue and history stay intact.

The **Signal** row in [Configuration](docs/screenshots/v089/recording.png) shows a name such as `GPS-L2C` when the band in the matching INI allows just one signal. Check the acquisition results to see which satellites the receiver found. If several signals are available, choose the waveform you recorded. Each run processes one signal family. For L2C, use **Input → Mode** to choose **Multi-SV** or **CM diagnostic**.

### Analyze an L1 C/A recording

Hover over a toolbar icon to see its action and any keyboard shortcut. The analysis tabs keep their names visible.

Use `Tab` or `Shift+Tab` to reach the selected tab or option in a group. Use the arrow keys to browse, or `Home` and `End` to reach the first and last options. Press `Enter` or `Space` to confirm. For example, with **Tracking** focused, press `→` to focus **Navigation** and `Enter` to open it at the same epoch. In the Settings sidebar, `↑` and `↓` switch sections immediately.

1. In **Runs**, click [New analysis](#start-or-continue-a-draft). Choose a recording or drop it onto the window. Check that **L1 C/A** is selected in **Configuration**. **Recording check** shows the available duration and expected input for the selected file.
2. Set **Layout** to **I/Q** for interleaved pairs or **I only** for real samples. Choose signed `Int8` or signed little-endian `Int16 LE`. Enter the recorded **Sample rate** in whole kSps (1023–24000) and **IF offset** in Hz. Each I/Q pair or single real value counts as one sample. Keep the original sample rate for either layout.
3. Enter a positive **Analysis window** in milliseconds. For five minutes, enter `300000`. Processing starts at the beginning and stops at the requested duration or the end of the file, whichever comes first. Defaults are interleaved `Int16 LE`, 4 Msps, 120 seconds and all GPS PRNs.
4. Review the recording check, acquisition grid, tracking loops and navigation policy, then select **Start analysis**. Rune can read a matching LabSat INI file. RINEX navigation fallback is opt-in.
5. Choose **Commands → Export observations as CSV** or press `⌘E` on macOS or `Ctrl+E` on Windows and Linux. On **Observations** the title bar also shows a download button when space permits. Each row identifies an epoch and satellite. Missing measurements stay blank. `elapsed_ms` is the snapshot time and `pvt_age_ms` is the age of the displayed solution.

Use **I only** at a nonzero intermediate frequency (IF) with the sampled signal band clear of its mirror. **Recording check** warns when the Doppler search overlaps its mirror near zero or half the sample rate. Check the actual bandwidth against the recorder settings. At zero IF or `|IF| = sample rate / 2`, the Doppler sign is ambiguous. The tests used generated samples and real-IF data derived from interleaved IQ. An independent I-only capture remains unverified. [L2C and L5 input limits](#configure-the-l2c-and-l5-receivers) depend on the band.

You can pause, resume or queue analyses and save receiver settings as JSON presets. Use **Copy to draft** to change settings for a new run. Search by name, date or `#ID` with `Cmd+F` or `Ctrl+F`. To permanently remove one run and its annotations, choose **… → Delete analysis…** and confirm. The original IQ, other runs and exported files stay on disk.

In the L2C multi-satellite, L5, B1I and L1C views, **Pause** beside the progress percentage pauses processing. Step back to inspect an earlier epoch, then choose **Follow latest epoch** to return to the newest result. Processing stays paused until you choose **Resume**. On a completed run, the play and pause buttons control replay. **Export epochs CSV** uses the selected run even if another job is running.

If a cold start shows **Need 5 sats**, four satellites survived the position checks and there is no usable position prior. Wait for another satellite or rerun with a reliable approximate position. A continuing fix can still use four satellites. After a complete loss of ranges, the receiver checks the start conditions again. [Dynamic timing tests](docs/validation/0.8.4/l1-dynamic.md)

### Read the GPS week and UTC

In 0.8.8, all five signal families can show **UTC** to the millisecond for the selected fix. The receiver removes its clock bias before conversion. BeiDou B1I also shows BeiDou time (BDT). For L1 C/A, open **Overview → PVT solution** and look below GPS week and seconds of week (SOW). Several replay snapshots may share a fix. **Fix age** gives the time between that fix and the cursor.

L1 C/A broadcasts only the low 10 bits of the GPS week in LNAV. They repeat every 1024 weeks. The receiver can solve for position and SOW while the calendar date remains ambiguous.

Choose **Configuration → L1 C/A → PVT → Week source**. For a completed run, choose **Copy to draft** and start a new analysis after changing the setting.

| Mode | When to use it |
| --- | --- |
| **Auto** (default) | Select a recording to preview the reference week from `UTC` or `UTC_LOCK_TIME` in its INI. The receiver can also check a companion RINEX navigation file after decoding LNAV. |
| **Recording date** | Pick an approximate date on the calendar or type `YYYY-MM-DD`, starting at `1980-01-06`. The reference week appears below. If you only know the year, choose July 1 of that year. |
| **Manual week** | Enter the full GPS week (0–65535) when you know it, for example from a simulation. |

An approximate date or manual week within 511 weeks of the recording is enough. In the [recording comparison](docs/validation/0.8.8/configuration.md#定位历元与-utc), choosing `2026-07-01` gives reference week `2425`. The receiver combines it with broadcast week `387` to resolve week `2435`. The signal still determines the exact time of the fix.

Auto reads explicit UTC fields in a single INI beside the recording with the same base name, such as `UTC=2026-09-07T08:12:00Z` or `UTC_LOCK_TIME=2026-09-07 08:12:48`. It ignores plain `DATE` and `TIME`, the computer clock, file modification time and other signals.

Even with navigation fallback off, Auto can check a single adjacent uncompressed RINEX 2 or 3 navigation file (up to 16 MiB) against decoded broadcast ephemerides. Matching records supply only the week. Auto presets look up the time again for each file. Recording date and Manual week presets keep your input.

If you see `387 (10-bit)` and **Need reference week**, choose an approximate recording date. Keep Auto if the date is unknown. An incorrect reference can shift the date by 1024 weeks. For **Week conflict**, check the INI, date, reference week and navigation file. The position and SOW remain available. A dash indicates a missing reading.

### Import a LabSat 4 recording

Keep `drive.LS4` and `drive.ini` together. Choose the `.LS4` file in **New analysis**. Check the signal, **LS4 · Int8 I/Q**, sample rate and IF offset before starting. L2C opens in multi-satellite positioning mode by default. Select the CM diagnostic for a single satellite. The L2C and L5 rates and IF limits below also apply to unpacked samples.

GNSScope streams four complex samples per 8-byte word directly from the recording. It leaves both files intact. An exported `.dat` already contains interleaved I/Q. Open it directly. Only single-channel, signed 8-bit LS4 is supported. A missing or ambiguous INI, inconsistent layout, incomplete word or length that disagrees with the declared duration blocks processing. Restore the matching pair and reset the recording settings. [Supported fields and full-file checks](docs/validation/0.8.4/labsat4.md)

### Inspect BeiDou B1I and GPS L1C

1. In **New analysis**, select **B1I** or **L1C**. GPS L1 C/A and L1C share a carrier. Choose the waveform explicitly even when the file is named `File_L1C(A).dat`. Both accept signed Int8 interleaved I/Q or a supported single-channel `.LS4` with its INI. Starting with 0.8.8, raw recordings also support signed Int16 LE and **I only** at either bit depth.
2. Enter the recording rate in whole kSps (4092–40000) and the signed IF in Hz. LabSat settings must match the INI. The full Doppler search must fit inside the sampled band. For real IF, leave at least 2.046 MHz plus the Doppler half-width between the carrier and both DC and Nyquist. Set the window to 0 for the whole file. For **PRN**, enter 0, one number or a comma-separated list of distinct numbers. Use 1–63 for BeiDou and 1–32 for GPS.
3. Select a satellite or open **Commands** and enter `C06`, `G28` or a file time such as `10.4 s`. B1I uses BDT and displays D1 or D2. L1C uses GPS time. L1CD supplies CNAV-2. The receiver can use L1CP after L1CO synchronization and signal bias checks. Each satellite contributes at most one range.
4. **Export epochs CSV** writes one row per selected satellite at each PVT interval (default 200 ms), including a short final epoch. `frames` counts confirmed messages on the current data segment. `range_status` records eligibility and `used` records actual participation. Missing measurements stay empty. `receiver_sow` includes receiver clock bias. `system_sow` requires a fix. The satellite transmit time uses the scale in `time_scale`.

In 0.8.8, the five signals share the L1 C/A configuration layout. Hover over an input or focus it with the keyboard to see the supported values. The signal selector preserves unfinished edits, layout and encoding separately. B1I and L1C use version 17 presets. Version 12 presets and completed 0.8.7 runs retain their original receiver defaults.

| Setting | B1I | L1C |
| --- | --- | --- |
| Acquisition integration | 1–4 ms, default 2 | 10, 20, 30 or 40 ms, default 20 |
| Doppler step | 125, 250 or 500 Hz, default 500 | 10, 25 or 50 Hz, default 50 |
| Cold scan and reacquisition | At least integration + 1 ms | At least integration + 10 ms |
| PRNs per scan | 1–63 | 1–32, data and pilot together |
| Early/late spacing per side | 0.05–0.5 chip, default 0.25 | 0.05–0.2 chip, default 0.10 |
| PVT interval | 20–3000 ms in 1 ms steps | 20–3000 ms in 10 ms steps |

Acquisition sums the power of complete primary codes. Tracking uses code and carrier gains, with spacing rounded to at least one input sample per side. Confirmation needs 4–20 consecutive good periods. Set the loss threshold to 1–3 missed periods. A gap with no signal energy ends the lock immediately. **Correlation profile** adds measured, peak-normalized magnitudes to the satellite view and CSV. The default is off. Carrier aiding, Hatch smoothing, RAIM exclusion and Doppler averaging start enabled. Kalman filtering starts disabled and requires a qualified position and velocity. Acquisition and tracking can run in parallel independently. These modes use broadcast navigation only.

Completed runs retain their selection and cursor with the IQ offline. **Copy to draft** lets you change the settings. A rerun reads the recording and creates a separate record. The [workbench checks](docs/validation/0.8.7/workbench.md) cover B1I sky fixes, a week boundary, simulated L1C navigation and a sky recording with L1CO lock but no verified CNAV-2.

### Configure the L2C and L5 receivers

Choose **L2C** or **L5** in **Configuration**. Set **Analysis window** to 0 for the whole recording or enter a duration in milliseconds from the start of the file. Set **PRN** to 0 for all satellites or 1–32 to inspect one channel. A single satellite cannot supply a position. In 0.8.8, use **L2C → Input → Mode** to switch between **Multi-SV** positioning and **CM diagnostic**. The following defaults apply to the CNAV receivers.

Starting in 0.8.7 both positioning modes accept interleaved **I/Q** or **I only** with signed `Int8` or little-endian `Int16 LE`. Without an INI, choose the recorded layout and encoding, enter the original rate in whole kSps and set the signed IF in Hz to the carrier frequency minus the recording center frequency. The default is zero-IF interleaved `Int8`. Each I/Q pair or real value counts as one file sample.

| Input and acquisition | L2C | L5 |
| --- | --- | --- |
| File sample rate, with the tracking rate as default | 2500–32000 kSps, default 10230 | 22000–80000 kSps, default 30690 |
| Minimum IF distance from Nyquist, also from DC for real samples | 1.033 MHz | 10.24 MHz |
| PRNs per scan | 1–32 in rotation, default 32 | 1–32 in rotation, default 32. Interference references are checked separately. |

An L5 recording at 61380 kSps with a real IF of −15345000 Hz can use **I only**. Check the actual bandwidth and spectrum orientation first. The separate **CM diagnostic** requires at least 40 ms of interleaved `Int8` at 10.23 Msps and zero IF.

| Signal | Doppler range (step) | Min peak / mean | Blind rescan (step) |
| --- | ---: | ---: | ---: |
| L2C | ±5,000 Hz (25 Hz) | 15× | 11,520 ms (160 ms) |
| L5 | ±5,000 Hz (500 Hz) | 3.4× | 5,000 ms (1,000 ms) |

Widen the range if the peak is near its edge. Choose a multiple of the Doppler step, up to 10,000 Hz. Raising the threshold can exclude weak satellites. L5 uses a one-second blind scan when no satellite is locked. In single-channel mode, it still checks other PRNs for interference. A lost channel retries at the next scheduling opportunity. The reacquisition interval controls later searches after a miss. Blind and retry intervals must be multiples of 160 ms for L2C or 1,000 ms for L5, up to 60,000 ms.

| Setting | L2C default | L5 default | Allowed values |
| --- | ---: | ---: | --- |
| Integration | 40 ms | 12 ms | Sum powers from complete CM periods (20, 40 or 60 ms total) or Q5 periods (4–20 ms total). |
| Doppler step | 25 Hz | 500 Hz | L2C 5, 10 or 25 Hz. L5 125, 250 or 500 Hz. |
| Reacquisition | 320 ms | 1,000 ms | One or more scheduling steps, as above. |
| Code gain | 0.09 | 0.32 | 0.01–0.35. Adjusts the fraction of the code error applied to the next step and affects range weighting. |
| Carrier gain | 0.52 | 0.32 | 0.1–0.8. L2C corrects phase and L5 corrects frequency. |
| Tap radius | 1 sample | 1 sample | 1–4 samples for L2C or 1–2 for L5, from prompt to either tap. |
| C/N₀ alpha | 0.06 | 1 | 0.01–1. Weight of the new linear estimate. Set 1 to disable smoothing. |

L2C uses CM and the 1.5 s CL pilot. L5 tracks Q5 with NH20 and decodes I5 with NH10. Both apply dimensionless gains every 20 ms. L1 C/A uses bandwidths in Hz at 1 ms intervals. Tap radius counts samples at the internal tracking rate. Use **Copy to draft** to change one value at a time. [Receiver limits](crates/gnss-core/src/receiver/cnav_config.rs)

| Setting in L1 C/A | L2C positioning | L5 positioning |
| --- | --- | --- |
| Lock, confirmation and loss | Squared coherence between CM half-windows 0.6–1, default 0.6. Require 3–7 consecutive good symbols, default 3. A bad symbol ends the arc. | Q5 coherence 0.3–1, default 0.3. Confirm over five NH20 periods. Lose lock after 1–3 consecutive failures, default 3. |
| C/N₀ samples and tracking minimum | 1–100 samples, default 1. Average linear power every 20 ms before smoothing with α. Tracking minimum 0–60 dB-Hz, default 0. | Same as L2C. Ranging has a separate minimum. |
| Carrier aiding | On by default. Doppler advances the code phase. | Same as L2C. Carrier tracking continues with aiding off. |
| Correlation profile | Off by default. Measure a CM symbol at ±1 or ±1.5 chips in 0.1 or 0.05 chip steps. | Off by default. Measure a 1 ms Q5 primary period at ±1 or ±2 chips. Three tracking samples per chip give a fixed ⅓ chip step. |
| PVT interval and mean Doppler | 20–3000 ms in 20 ms steps, default 200 ms. Optional averaging uses valid updates in this interval. Default off. | Same as L2C. New acquisitions appear only after the confirmation window. |
| Hatch, Kalman and RAIM | Smoothing and filtering default off. RAIM exclusion defaults on. Residual and satellite count checks remain active with exclusion off. | Same as L2C, subject to the selected MT10 policy. |
| Parallel acquisition and tracking | Independent switches, both on by default. | Same as L2C. |

Both receivers use CNAV timing and symbol counts from the current tracking arc to identify code periods. They skip L1 C/A integer-millisecond recovery. The current GPS RINEX 2/3 catalog lacks the full signal biases, health flags and orbit rates. Both receivers ignore adjacent navigation files, environment paths and position priors. [External navigation assistance #323](https://github.com/Sereinme/GNSScope/issues/323) tracks this separately. Positioning from OBS and navigation files alone and its interface are planned for 0.9.x.

The receiver retains a short final epoch. Divide `sample` by the file sample rate for elapsed seconds. Enabling profiles adds `profile_step_chips` and peak-normalized `profile_magnitude` in increasing delay order to the CSV. With either filter enabled, `raw_*` and `hatch_*` retain accepted candidates and `selected_pvt` identifies the output. When Kalman is selected, satellite geometry and residuals describe its WLS input. The filters leave gaps where the raw fit failed. [Verification](docs/validation/0.8.7/cnav.md)

Use **Tracking** and **PVT** (**Ranging and PVT** in versions 0.8.5–0.8.7) to tighten four limits. The draft keeps the two signals' edits separate. Older runs retain their original defaults on replay and rerun.

| Setting | Default | Range | Effect |
| --- | ---: | ---: | --- |
| Min power ratio | 6× | 6–100× | Compares prompt power to input energy over 20 ms. Higher values can drop weak signals. The first L2C symbol still requires at least 14×. |
| Min range C/N₀ | 25 dB-Hz | 25–60 dB-Hz | A weaker signal can still supply tracking and navigation data. Its pseudorange is withheld. |
| Min satellites | 4 | 4–32 | Counts distinct satellites after outlier exclusions. Two components on one satellite count once. |
| Velocity residual | 10 m/s | 0.01–10 m/s | Checks each absolute range-rate residual. A failed check leaves velocity and clock drift blank and preserves position and time. |

To see how weak satellites affect a fix, raise only **Min range C/N₀**. Compare `cn0_dbhz`, `pseudorange_m` and `used` in the two CSVs to see which satellites stayed locked, supplied a range and contributed to the fix.

### Inspect GPS L5 and compare three bands

Select **L5 → Input → L5 health policy** in **Configuration**. In the 0.8.8 dropdown, use the arrow keys to move, `Enter` to confirm or `Esc` to cancel. All three settings wait for a valid MT10 from each satellite after acquisition or reacquisition. A zero health bit means healthy.

| Policy | Health requirement |
| --- | --- |
| **Strict** (default) | L5 must be healthy (bit 54). Use this for the examples below. |
| **Research** | Accept either L5 flag once MT10 is decoded. |
| **L1 reference** | L1 must be healthy (bit 52 of the same MT10). Only the L5 file is used. |

**Research and L1 reference are for offline research only.** Both may use signals marked unhealthy. Do not rely on them for safety-critical decisions. All modes retain the same checks on timing, orbit, clock, Q5 corrections, tracking and solution quality. **New analysis** starts with Strict. **Copy to draft**, reruns and presets retain the chosen policy. For settings supported by 0.8.6, non-strict presets with default quality limits still use version 5. Custom limits use version 6 for L2C and strict L5, or version 7 for either research policy. Runs without a policy replay as Strict and keep their original CSV columns.

To reproduce the two L5 views above, run the [navigation example](crates/gnss-core/examples/l5_navigation.rs) from the repository root with fresh directory names. The 36 s static case writes about 2.21 GB of healthy synthetic IQ. The optional 90 s moving case adds about 5.52 GB and includes deliberate MT10 health and CRC faults.

```sh
cargo run --release --locked -p gnss-core --example l5_navigation -- static l5static
cargo run --release --locked -p gnss-core --example l5_navigation -- dynamic l5moving
```

1. Click **New analysis → Choose recording…** and open `l5static/File_L5.dat`. In **Configuration**, check that the signal is **L5**, keep the example's signed interleaved `Int8` I/Q at 30.69 Msps, zero IF and Strict, then click **Start analysis**. The receiver searches G01–G32 over the whole file without RINEX assistance or an initial position.
2. Select the first **Position fix** at 19.2 s in the static example. Hover over the timeline to preview file time. Click or release a drag to select the nearest epoch. With the timeline focused, use the arrow keys to step or `Home` and `End` to jump to the first and last epochs.
3. Repeat with `l5moving/File_L5.dat`. At 45 s, **Too few observations** appears despite six Q5 locks and 42 CRC-valid I5 frames. MT10 excludes G01–G03. Only three qualified ranges remain. Step to 55.2 s to see positioning resume.
4. Click **Export epochs CSV** and filter by `prn` and `sample`. `l5_healthy` and `l1_healthy` show the broadcast flags. `l5_health_policy` and `research_only` identify the run. In `range_status`, `awaiting_mt10` means health is unknown. `unhealthy_mt10` and `unhealthy_l1_mt10` identify the rejecting flag. `available` means a qualified pseudorange exists. Check `used` to see whether it contributed to the fix.
5. Choose **Experiment comparison** to open **Run comparison**. Select completed L1 C/A, L2C and L5 runs. Under **Baseline & alignment**, flag a baseline. With L5 selected, **Elapsed · s** is read-only. Enter the start and end offsets in seconds and click **Apply common interval**. Select a shared PRN to compare C/N₀. The `Δ` column shows the run value minus the indicated baseline. L5 does not support absolute GPS alignment or cross-run position pairing. Equal offsets do not establish a shared clock or support a joint fix.

**Check the I/Q convention.** GNSScope reads `I + jQ`. At zero IF, positive Doppler means counterclockwise rotation of the complex carrier. If a known reference has the opposite sign, check the recorder's I/Q order and spectrum setting. Correct a confirmed inversion on a separate copy and start a new analysis. The receiver does not detect inversion automatically. See the [paired L5 tests and recovery steps](docs/validation/0.8.1/receiver.md#recording-orientation).

**What the tests show**

The 59.96 s LabSat 4 recording yielded 54 CRC-valid frames from six satellites. All 12 MT10s reported healthy L1 and unhealthy L5. Strict produced no ranges or fixes. Research and L1 reference each produced 167 consecutive five-satellite fixes from 26.8 s. The recording lacks independent position truth. A [five-minute synthetic drive](docs/validation/0.8.4/l5.md) produced 1,405 six-satellite fixes in Strict from 19.2 s. [Validation and signal status](docs/roadmap.md#gps-l5-validation)

### Back up and roll back

1. **Before upgrading**, finish active jobs, quit GNSScope and close all other writers to the library. Copy the database, any `-wal` and `-shm` files and every adjacent `<database>.l5-<id>/` directory including `epochs/` into one separate backup directory. Preserve all names. Back up the original IQ separately.
2. **Before rolling back**, stop all writers again. Save the complete upgraded library in a second directory, including its own `-wal` and `-shm` files if present and all `<database>.l5-<id>/` trees. Keep the two backups separate and intact.
3. Restore the pre-upgrade set into an empty directory. Set `GNSSCOPE_RUNE_LIBRARY` to the restored SQLite **file** and launch the version that created that backup, for example [0.8.3](https://github.com/Sereinme/GNSScope/releases/tag/v0.8.3). Avoid opening the newer library with the older app.
4. To recover runs created after the upgrade, restore the **second backup** into another empty directory. Point `GNSSCOPE_RUNE_LIBRARY` at that copy's database and launch the newer version. Keep both histories. The two libraries do not merge automatically.

Check the selected run and cursor, then seek to the last L5 epoch after restarting. Keep the original IQ and matching `.LS4` INI together for reprocessing. Version 5 L5 research presets require 0.8.4 or later. Version 6 and 7 presets with custom quality limits require 0.8.5 or later. Keep a copy of the older presets for rollback. [Upgrade and rollback checks](docs/validation/0.8.8/README.md#预设升级与回退)

0.8.7 uses preset versions 8–11 for acquisition and loop tuning, and 13–16 for expanded input, tracking, PVT and execution options. Settings that older versions can reproduce keep the corresponding earlier format. L5 still writes V02 at 30.69 Msps and 200 ms. A change to either value selects V03. Preserve both libraries and all sidecars before rollback.

**L5 V01** replay and comparison show a read-only notice. The CSV dialog warns of limited integrity checks. V01 checks structure, ownership, the last epoch against SQLite and fields shared with events. It has no payload checksums. An equal-length change to a middle epoch's `q5_coherence` can pass through replay and CSV export undetected. Reprocess the original IQ as a new run for payload checks. Replay and export preserve completed records. [Archive compatibility](docs/adr/0003-sqlite-processing-run-library.md)

## Reproduce a figure

In the built-in simulation, open **Signal**. Press `W` for the [waterfall](docs/screenshots/v080/waterfall.png) and `P` for **Peak hold**. Hover to inspect a bin's frequency, sample time and power. In **Tracking**, select G16 and follow its correlator magnitudes across the loss of lock. Use the export control beside a plot to save SVG, PDF, 300 dpi PNG, interval CSV or a JSON settings report. See [export semantics](docs/ui-architecture.md#research-figures) for units and missing samples.

### Inspect a tracking profile

1. Start a new GPS L1 C/A file analysis. Under **Tracking**, keep **Correlation profile** at ±1 chip and 0.10 chip spacing for 21 complex samples per stored channel and epoch. Choose ±1.5 chips to see farther out, or 0.05 chip spacing for a finer grid. The widest fine grid stores 61 samples. The loop spacing is independent.
2. Select a locked PRN in **Tracking**. Both the multi-satellite and single-satellite views show the **Tracking correlation peak**. Scroll down in a narrow pane. The heading shows the satellite and time. The exact timestamp and start sample appear below the readings. The solid teal line plots measured magnitudes from one 1 ms window against code delay in chips, scaled to the largest visible magnitude. Amber diamonds mark Early (E) and Late (L). A larger teal dot marks Prompt (P). Turn on **Ideal** to compare the peak location, slopes and any secondary peaks against a dashed triangle.
3. A positive **Δ ratio** means Early is stronger. A negative value means Late is stronger. Hover over the value for the formula. For `|E| = 8`, `|P| = 10`, `|L| = 4`, Δ ratio is `(8 − 4) / 10 = +0.4`. The table shows `(8 − 4) / (8 + 4) = +33.3%`. With signed `IE = −5`, `IP = −6` and `IL = −2`, **Delta (I)** is `+0.5` and **Ratio (I)** is `7/6`. All three SQM traces require confirmed lock. These values describe the correlation shape and cannot identify a cause on their own.
4. Use **Export saved correlation taps** for delay, magnitude and signed I/Q. Export **Signal quality** separately for the time series. The [worked example](docs/validation/0.8.6/tracking.md) pairs two frames with an export. Old runs, sampling turned off and the 32 MiB per-run numeric limit leave only the original taps. A valid amplitude Δ ratio remains available. Reprocess the original IQ to obtain additional taps in a new run.

### Reuse a figure preset and export a batch

1. Open the export control beside a C/N₀ plot in **Run comparison**. Set X to 40–70 s and Y to 20–55 dB-Hz. Choose a size, toggle **Grayscale**, **Bold lines** or **Grid**, then select **Save preset**. Saving replaces the one figure preset in this library. **Reset** clears the current edits and leaves the saved preset available.
2. Restart and choose **Apply preset** on another C/N₀ plot with the same time basis. A matching plot restores both ranges. On another metric or time basis only size and style apply. Check the time origin before comparing two recordings.
3. Choose **All 5 formats** and give the JSON manifest a new name, such as `trial.json`. The same folder receives `trial-cn0.svg`, `.pdf`, `.png`, `.csv` and `.json`. The numbered **plots · SVG** button exports every available comparison plot, up to ten. Other time plots share the chosen time range and use automatic Y limits. The trajectory keeps its own axes in meters. Starting from the trajectory leaves the time plots on the full comparison interval.
4. Open the manifest to check each file, its status, the units, settings and first and last samples per series. A conflict leaves the existing file untouched. Cancelling keeps completed files and lists unfinished items as cancelled. Use a fresh manifest name to retry. A single-file export follows the normal save dialog.

**Run comparison** reduces dense figures to the output resolution. The JSON report counts every selected epoch and CSV retains individual measurements. See the [long-recording checks](docs/validation/0.8.1/README.md#research-exports).

### Reproduce an experiment report

In **Run comparison**, select two to eight completed runs, or one run with independent truth. Choose the time basis, interval and channel filters. For external files, set **File origin** to **Recorded** or **Synthetic** only if known. Select **Export experiment report · HTML**. The file opens offline and includes the settings, statistics, plots and missing-data counts. Without independent truth, position differences are relative to the baseline.

To check the report in another workspace, use the same build and a [copy of the run library](docs/ui-architecture.md#experiment-reports) including any L5 sidecars. From a source build on macOS or Linux, use a new output name.

```sh
GNSSCOPE_RUNE_LIBRARY=/path/to/copy/rune-runs.sqlite3 \
  target/release/gnsscope --recompute-report report.html verified.html
```

For a moving reference, append the original trajectory CSV after `verified.html`. Static coordinates are embedded. The command recomputes from saved runs and writes only a byte-for-byte match. Check warnings about missing settings in older runs, especially the sample rate used for elapsed time. The HTML includes filenames and may disclose positions. Review it before sharing. See the [0.8.2 checks and limits](docs/validation/0.8.2/README.md).

## From an event to the tracking loop

<details>
<summary>Watch the 18-second built-in simulation</summary>

![Follow G16 through loss and recovery, inspect the waterfall and return to Overview](docs/screenshots/v080/review.gif)

</details>

In **Overview → C/N₀ history**, Rows and Overlay plot samples at their recorded times. Solid dots mark the readings at the cursor. During processing the time axis ends at the latest saved epoch while progress follows the input sample count. Completed runs show the full duration. The Bars view shows each satellite’s current value alongside its mean and peak.

After a GPS L1 C/A channel confirms lock, **Weak tracking** can still yield C/N₀ and a measured peak. An amber asterisk flags a current weak reading in all three modes, the selected satellite’s sky readout and the Overview table. Other observation fields in that row stay blank. Sky positions, lock counts, the mean across satellites, the Observations table and SQM still require confirmed lock. Open the raw channel table to inspect trials. A missing sample, loss, reacquisition or new trial breaks the trace. The event log distinguishes failed trials, confirmed loss and insufficient evidence for raw `LOSS` entries.

During bit synchronization, the same tracker retains its smoothed C/N₀ until the first complete aligned window, then starts a fresh estimate. New runs end on the last full 1 ms integration. The sample count and progress include any shorter tail. Older runs retain their original gaps. Reprocessing the IQ creates a new run. [LabSat 4 nine-satellite check](docs/validation/0.8.7/tracking.md)

## Inspect an acquisition peak

Open **Acquisition** in the built-in simulation and choose G16. Zoom in on the main peak and move the crosshair to a nearby frequency bin. The code phase and Doppler slices update together. Switch to the 3D surface and drag to inspect the peak and sidelobes from another angle. The example uses simulated power values.

New analyses retain correlation power grids for selected PCPS scans. Earlier runs keep their peak and threshold summaries. Start a new analysis of the original recording to capture grids for those signals. See the [workbench guide in Chinese](crates/gnsscope/README.md#检查捕获矩阵) for details.

## Review a loss event

Open the event log in the built-in example and filter by `LOSS`. Choose **Investigate loss of lock** on the G16 row at 5.200 s. The last confirmed sample before the event is at 5.100 s. The first confirmed recovery is at 6.400 s. Choose **Compare another satellite** and select G31 to inspect the same interval in both panes. A `REACQ` search alone cannot confirm recovery.

For a completed run, open **Annotations** on the timeline and click **+** to save a note at the current snapshot. You can attach the active satellite and jump back from the note after restarting. To reuse the pane layout in a different run, press `Cmd+K` on macOS or `Ctrl+K` on Windows and Linux, search for **Workspace presets** and save a named preset. Applying it keeps the current run and time. [Detailed walkthrough in Chinese](crates/gnsscope/README.md#科研复盘)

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

To check two L1 C/A runs at a particular instant, choose **Compare → Pin this run**, then select another run in **Runs** and open **Compare**. This view pairs snapshots at identical elapsed times from each file’s start. The GPS times can differ.

Open **Runs → Filters, grouping and projects** to create, rename or select a project. An empty library offers **Manage projects**. Select **Add from history** to assign a recording. Use **…** on a run to edit its name, notes, project or favorite status. Click **×** beside the project name to search across all projects with the other filters intact.

Switching runs keeps each replay position. To inspect two satellites in the same L1 C/A run, choose **Commands → Split analysis** (`⌘+\` or `Ctrl+\`). Both panes follow the same timeline. A background job keeps running while you review an earlier result.

Use [experiment comparison](docs/ui-architecture.md#projects-and-experiment-comparison) to compare multiple runs over an interval and inspect changes in receiver settings. For absolute errors, supply independent static antenna coordinates. L1 C/A and L2C fixes with verified GPS times can also be checked against a GPS-timed ECEF trajectory.

Open **Settings** with the gear or `⌘,` on macOS to select English or Simplified Chinese, follow the system appearance or choose a theme, and pick one of five accent colors. You can also hide timeline markers or disable reopening the last successful analysis. The separate **Configuration** panel (`⌘I`) controls receiver parameters.

## Receiver and source layout

The receiver reads the recording in a single bounded pass. FFT-based parallel code phase search (PCPS) feeds DLL and Costas PLL tracking. GPS NAV decoding supplies broadcast ephemerides for pseudorange and Doppler measurements. The receiver computes weighted least-squares positions, Doppler velocity and alternative smoothed solutions. Parallel channel updates merge in PRN order, and PVT epochs advance chronologically.

| Source | Purpose |
| --- | --- |
| [crates/gnsscope](crates/gnsscope/) | Rune workbench, run queue, settings, SQLite history, replay and CSV export |
| [gnss-core](crates/gnss-core/) | Receiver, signal processing, observables and PVT |
| [gnss-data](crates/gnss-data/) | GPS L1 C/A PRN tables |

The workbench saves analysis results and preferences in `rune-runs.sqlite3`. Set `GNSSCOPE_RUNE_LIBRARY` to a separate SQLite file for isolated experiments.

**Runs** shows the snapshot and library sizes. L5 detail lives beside the database. Follow the [backup and rollback steps](#back-up-and-roll-back) to preserve it. Windows downloads do not have a publisher signature. For Chinese text on Linux, install a CJK font such as Noto Sans CJK.

## Validation

Run the [QA launcher](docs/qa.md) from the repository root. With Python 3.9+ and a local desktop build, the following checks exercise startup, settings, rendering, history and export with isolated databases. The built-in example requires no IQ file.

```sh
cargo build --release --locked
python3 -B scripts/qa.py --list
python3 -B scripts/qa.py --plan desktop
python3 -B scripts/qa.py desktop
```

`--plan` checks prerequisites only. The run prints a fresh `target/qa/` directory containing `summary.json`, logs and render evidence. For a packaged build, add `--binary` with the actual executable path. Use `python3 -B scripts/qa.py source` for formatting, Clippy, Rust library and binary tests and the Python suite. It needs Python 3.11+ with NumPy and SciPy. For Rust alone use the following commands.

```sh
cargo test --release --workspace --locked --lib --bins
cargo fmt --all --check
cargo clippy --release --workspace --locked --all-targets -- -D warnings
```

`python3 -B scripts/qa.py rust-workspace` includes integration tests. Place the CTTC recording at `data/2013_04_04_GNSS_SIGNAL_at_CTTC_SPAIN/2013_04_04_GNSS_SIGNAL_at_CTTC_SPAIN.dat` or set `GNSSCOPE_CTTC_IQ` to its absolute path. Keep the matching `.nmea` and `brdc0940.13n` beside it. Add `receiver` for full streaming recovery and four serial and parallel modes on CTTC and LabSat 4.

Select `l1-dynamic` for moving cold starts or `ls4` for sample-by-sample comparisons on all three bands. Use `l2c-core s4` for an independent L2C comparison without the desktop. For `history`, keep the original L1 C/A and L2C INI files beside their matching IQ in the [fixture directory](docs/qa.md#fixtures).

The four June 2023 LabSat checks are opt-in. The default test summary lists them as `ignored` even when the file is present. Set `GNSSCOPE_LABSAT_2023_IQ` to the absolute path of the original 2,670,030,000-byte Int8 IQ recording or place it at `data/202306202155/Data202306202155(2).dat`. Run all four with

```sh
python3 -B scripts/qa.py labsat-2023
```

The launcher reports a missing recording separately from a failed length check or short read. Acquisition and the PCPS benchmark each read 102,300 complex samples, streaming tracking reads 255,750 and the default 90 s PVT run reads 920,700,000. LabSat 4 uses separate recordings.

The [receiver readiness audit](docs/receiver-readiness-audit.md) reports earlier results on static CTTC and LabSat recordings. These files are excluded from Git. Full-file and performance regressions require the corresponding local recordings. Select the relevant QA groups to run opt-in tests in a release build. The simulated preview and UI checks do not establish positioning accuracy. [GPS L5 validation](docs/roadmap.md#gps-l5-validation) covers synthetic IQ and all three health policies on the LabSat 4 recording.

### Compare GPS L2C fixes with independent truth

The [truth comparison tool](scripts/l2c_accuracy.py) accepts a GPS-L2C workbench export or the epoch CSV from the core example. Supply a synchronized antenna trajectory with the header `gps_week,gps_sow,x_m,y_m,z_m`. Use full GPS weeks, seconds of week and WGS84 ECEF coordinates in meters, sorted by strictly increasing time. To evaluate velocity, append `vx_mps,vy_mps,vz_mps` in ECEF m/s. Leave all three cells empty when velocity is unavailable. Run from the repository root with Python 3.12 and NumPy. Choose a new output directory.

```bash
python3 -B scripts/l2c_accuracy.py --truth-only --epochs l2c.csv \
  --truth truth.csv --max-gap-s 1 --out target/l2c-truth-01
```

The tool matches fixes by GPS time and interpolates linearly in ECEF across gaps of at most one second. It never extrapolates. The output `truth.csv` gives match status and solution minus truth at each epoch. `summary.json` lists missing intervals, ENU, horizontal and 3D errors, and separate coverage for position and velocity. Only the offline comparison reads the truth file.

In the [five-minute TEX-CUP drive](docs/validation/0.8.4/l2c-truth.md), all 934 fixes matched the antenna reference. That covers 62.27% of the 1,500 epochs. The receiver needed 54.2 s for its first fix and later spent 59.2 s with only three measurements.

## Scope and further reading

- The 0.8.7 [BeiDou B1I](docs/validation/0.8.7/b1i.md) and [GPS L1C](docs/validation/0.8.7/l1c.md) receiver checks used signed Int8 I/Q. Check broadcast health and range eligibility separately. A decoded message can still have inconsistent timing. The G28 sky recording verified L1C tracking and overlay synchronization. The L1C position tests use simulated signals.
- For L1 C/A use the default profile. Choose **L2C** in **Configuration** for standalone GPS L2C positioning. The [L2C receiver](crates/gnss-core/src/l2c.rs) obtains timing, orbit and clock data from CNAV. It needs at least four usable satellites. The separate [GPS L2C CM preview](crates/gnss-core/examples/l2cm_preview.rs) provides single-channel diagnostics only.
- The [L5 receiver](crates/gnss-core/src/l5.rs) uses Q5 pilot ranging and I5 CNAV. Each satellite must pass the selected health policy, ephemeris, clock, Q5 inter-signal correction and tracking checks. A fix requires qualified ranges from at least four distinct satellites. [Try the synthetic examples](#inspect-gps-l5-and-compare-three-bands).
- For L1 C/A, L2C positioning and L5, **Layout** accepts interleaved **I/Q** or **I only** with signed Int8 or little-endian Int16 LE. Version 0.8.8 adds the same options for B1I and L1C. Check IF and mirror separation for I-only recordings.
- Each run processes one family. The comparison workspace accepts GPS L1 C/A, L2C and L5 runs. Live SDR input, real-time guarantees and joint positioning remain out of scope. Comparing recordings by elapsed time does not establish a common clock.
- Static tests do not establish high-dynamics performance. Absolute accuracy needs a surveyed reference or independent receiver. Resolving UTC from a truncated GPS week requires an absolute week reference.
- [Roadmap](docs/roadmap.md) · [Release history](https://github.com/Sereinme/GNSScope/releases) · [Domain glossary](CONTEXT.md) · [Architecture decisions](docs/adr/) · [UI architecture](docs/ui-architecture.md)
- [macOS packaging](docs/macos-packaging.md) · [Release workflow](.github/workflows/release.yml) · [Release downloads](https://github.com/Sereinme/GNSScope/releases) with `SHA256SUMS` for macOS, Windows and Linux
