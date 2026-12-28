# GNSScope user guide

**New analysis → Choose recording → Configuration → Start analysis**. Each run processes one signal family. Completed results are read-only. Use **Copy to draft** to change settings and run again. Check your version in **Settings → About**.

[Installation](#install) · [Simulation](#demo) · [L1 C/A](#l1) · [B1I / L1C](#components) · [L2C / L5](#cnav) · [Full tutorials](../GUIDE.md)

## Recordings and drafts {#drafts}

In 0.8.9, [New analysis](../GUIDE.md#start-or-continue-a-draft) (`⌘N` / `Ctrl+N`) opens a blank draft. Drop a recording onto the window or choose **Continue draft** to resume editing. Use the arrow to cycle through multiple drafts. Drafts stay in the current window. Save a preset to keep the settings across restarts.

**Change file…** (`⌘O` / `Ctrl+O`) opens the file picker. Cancelling keeps your edits. **Reset parameters** keeps the file and reads its metadata again. **Clear draft** asks for confirmation and keeps the recording, presets, runs and queue intact.

If the band in the matching INI allows only one signal, **Signal** displays its name. If there are several choices, select the recorded waveform. Check the acquisition results to see which satellites the receiver found.

## Analysis views {#views}

The [eight views](../GUIDE.md#explore-the-results) share one replay epoch in L1 C/A runs and the simulation. L2C, single-channel CM and L5 have [dedicated views](#l2c).

### Overview {#overview}

Check whether the receiver has a fix. The sky plot shows azimuth and elevation. C/N₀ history shows signal strength by satellite. **Tracked** counts confirmed locks. **Used** counts satellites contributing to the position, velocity and time (PVT) solution. Select a PRN to follow it across plots.

Rows and Overlay plot C/N₀ at the recorded times. The Bars view shows the value at the cursor. An amber asterisk marks a valid reading during weak tracking across all three modes, the sky readout and the Overview table. Missing samples, loss and reacquisition break the line.

### Signal {#iq}

Check input quality. RMS and peak show amplitude, clipping indicates saturation, and DC offset, I/Q gain imbalance and quadrature error reveal front-end issues. The spectrum shows power per FFT bin in dBFS. The noise floor is the median bin. DC spur measures the center bin above that floor.

Press `W` for a waterfall of 16, 32, 64 or 128 frames. `P` holds each bin’s peak. `R` restarts accumulation at the cursor. Blank rows indicate missing frames.

### Acquisition {#acquisition}

Select a PRN and a saved PCPS scan. Locate the main peak on the heat map or surface. Code phase (chips) and Doppler (Hz) initialize tracking. Slices show the peak along each axis, relative to maximum power in linear units or dB. The peak/mean threshold controls detection. Older runs may retain only the peak. [Inspect a peak](../GUIDE.md#inspect-an-acquisition-peak)

### Tracking {#tracking}

Find a loss of lock. C/N₀ (dB-Hz) measures signal strength, PLL lock indicates carrier coherence and DLL error (chips) measures code misalignment. Inspect Early, Prompt, Late and Prompt I/Q for changes in peak shape and phase. The single-satellite view aligns loop measurements with navigation state.

Select a PRN to see the **Tracking correlation peak** in either tracking view. Each dot on the solid curve comes from the same 1 ms integration. The horizontal axis gives the delay from Prompt in chips. Magnitudes are divided by the largest displayed sample. Amber diamonds mark Early (E) and Late (L). A teal dot marks Prompt (P). Turn on **Ideal** to compare the measured shape with the dashed reference and check Δ ratio below the plot. If only three taps were saved, reprocess the recording to capture the full profile.

**Signal quality** plots dimensionless `Δ ratio = (|E| − |L|) / |P|`. A positive value means Early is stronger. `Delta (I)` and `Ratio (I)` divide the difference and sum of signed Early and Late I by Prompt I. Missing inputs, unconfirmed lock and near-zero denominators leave gaps. `E−L %` uses the sum of the two magnitudes as its denominator. DLL error is in chips. [Check a measured profile](../GUIDE.md#inspect-a-tracking-profile)

**Show locked channels only** leaves gaps during loss. **Show raw channels** includes trials. `LOSS` can follow a failed trial. `REACQ` marks a search. Check subsequent samples for confirmed recovery. [Watch the replay](../GUIDE.md#from-an-event-to-the-tracking-loop) · [Review a loss](../GUIDE.md#review-a-loss-event)

### Navigation {#navigation}

When a locked channel has no range, inspect bit sync, soft symbols, subframe IDs, GPS time of week (TOW) and satellite health. AGE measures time since the last subframe. IODE identifies the ephemeris issue and TOE is its reference time. Broadcast ephemeris needs subframes 1–3, each lasting 6 s.

### Observations {#observations}

Read pseudorange (m), Doppler (Hz), C/N₀, azimuth and elevation by epoch and PRN. Clock bias affects pseudorange. Radial motion and clock drift affect Doppler. Check `used` for inclusion in the fix. Blanks and dashes indicate missing measurements.

### Position {#position}

Read latitude, longitude, height, Earth-centered Earth-fixed (ECEF) coordinates, local east/north/up (ENU) motion, velocity, clock bias and drift. Offsets use the run median by default. Alternatives are the first fix, a pinned fix or a linear trend. Higher DOP indicates greater error amplification by satellite geometry. Range residuals and their RMS measure fit. Absolute accuracy requires independent truth.

Version 0.8.8 displays **UTC** for the clock-corrected fix in all five signal families. For L1 C/A, **Overview → PVT solution** shows the GPS week, seconds of week and UTC together. LNAV broadcasts 10 bits of the week, repeating every 1024 weeks. If **Need reference week** appears, choose **Recording date** under [PVT → Week source](#pvt-settings) and run again. An approximate date within 511 weeks is enough. For **Week conflict**, check the INI, reference and navigation file. BeiDou B1I retains its BDT readings. UTC shows `—` when there is no fix. [Read the GPS week and UTC](../GUIDE.md#read-the-gps-week-and-utc)

### Compare {#compare}

Compare raw weighted least squares (WLS), Hatch-smoothed WLS and Kalman candidates. Offsets use the selected solution by default or a candidate of your choice. **Set as reference** and open a second L1 C/A run to pair snapshots at the same elapsed file time. Use [Experiment comparison](#experiments) for more runs or independent truth.

## Runs and replay {#runs}

**Runs** searches names, dates and `#ID`. Filter by project, status or favorite. Reorder queued work or pause, resume or cancel the active job. Replay continues independently. Deleting a run removes its annotations and archive. The original IQ and exports stay on disk.

**Keyboard** · In 0.8.9, `Tab` and `Shift+Tab` enter a group at its selected tab or option. Browse with the arrow keys, `Home` or `End`. Press `Enter` or `Space` to confirm. For example, press `→` on **Tracking**, then `Enter` to open **Navigation** at the same epoch. In the Settings sidebar, `↑` and `↓` switch sections immediately.

**Timeline** · Drag to seek. When the timeline has focus, the arrow keys step through epochs. Select an event or annotation to jump there. Pin Inspector to hold a reading. Split panes share time and select satellites independently. Use `Cmd+K` or `Ctrl+K` to search Commands for `G16 PLL` or `6.4 s`.

**Charts** support wheel zoom, box zoom and automatic or manual vertical limits. Click a legend swatch to toggle a trace or double-click to isolate it. A/B cursors report elapsed time, change in value and statistics over valid samples.

### Simulation {#demo}

Open the simulated receiver from Commands for a 12 s, eight-satellite preview outside run history. G16 loses lock at 5.2 s and returns at 6.4 s. Its last valid reading was at 5.1 s, so the A/B interval is 1.3 s. **PRN 1 demo** generates synthetic IQ. **Zero IQ** tests silent input. [Follow G16](../GUIDE.md#try-it-without-an-iq-file)

## L1 C/A settings {#l1}

The tables show the defaults for a **new L1 C/A draft**. Recording metadata, JSON presets or copied settings can supply other values. **Reset parameters** restores defaults and reads the file metadata again. [Analyze a recording](../GUIDE.md#analyze-an-l1-ca-recording)

### Input {#input}

| Parameter | Default | Purpose and limits |
| --- | --- | --- |
| Layout | I/Q | Count each interleaved `I,Q` pair as one sample. I only counts each real value. Check separation from the spectral mirror. |
| Encoding | Int16 LE | Signed `Int8` uses one byte per component. Signed little-endian `Int16 LE` uses two. |
| Sample rate | 4000 kSps | Integer, 1023–24000 kSps. Sets the time and frequency scales. Use the recorded rate for I only too. |
| IF offset | 0 Hz | Residual carrier frequency, up to half the sample rate in either direction. With I only, Doppler sign is ambiguous at zero IF or Nyquist. |
| Analysis window | 120000 ms | Positive integer. Read from the start until this duration or end of file, whichever comes first. |
| Initial position | None | Coarse latitude, longitude (degrees) and height (m) from supported metadata or a preset, used for cold start. |

[Native LabSat 4 recordings](../GUIDE.md#import-a-labsat-4-recording) require single-channel signed 8-bit I/Q and exactly one matching INI beside the `.LS4` file. Read exported `.dat` files as ordinary interleaved I/Q.

### Acquisition settings {#acq-settings}

| Parameter | Default | Purpose and limits |
| --- | --- | --- |
| PRN | 0 | 0 searches G01–G32. Select 1–32 to inspect one satellite. A single satellite cannot yield a fix. |
| Integration | 10 ms | 1–40 ms. Noncoherently sum 1 ms correlations. Longer windows can improve weak-signal detection at higher cost. |
| Peak / mean | 3× | 1–100×. Raising the detection threshold reduces false alarms and may miss weak satellites. |
| Doppler range ± | 10000 Hz | 1–100000 Hz. Increase this search half-width if peaks approach the edge. |
| Doppler step | 250 Hz | 1 Hz to the half-width. Half-width divided by step must be ≤ 100. Smaller steps give a finer grid, up to 201 bins. |
| Cold scan | 10000 ms | 1–600000 ms. Shorter intervals search more often for satellites still awaiting acquisition. |
| Reacquisition | 1000 ms | 1–600000 ms. Sets the interval between searches after loss of lock. |
| PRNs per scan | 4 | 1–32. Larger batches cover the PRN list faster and increase work per scan. |

### Tracking settings {#loop-settings}

| Parameter | Default | Purpose and limits |
| --- | --- | --- |
| DLL bandwidth | 4 Hz | 0.05–100 Hz. A wider code loop follows changing delays faster and admits more noise. |
| PLL bandwidth | 50 Hz | 0.05–100 Hz. A wider carrier loop follows faster phase changes at the cost of greater phase jitter. |
| Early / late | 0.5 chip | 0.05–1 chip. Offset of each tap from Prompt. Sets where the DLL samples the correlation peak. |
| Correlation profile | ±1 chip, 0.10 chip step | Choose ±1 or ±1.5 chips and 0.10 or 0.05 chip spacing. Off keeps the three loop taps. The 32 MiB limit applies to added numeric samples per run. |
| C/N0 samples | 20 | 2–1000 Prompt samples for C/N₀ and lock estimation. The window is capped at 20 once bit boundaries are known. |
| C/N0 alpha | 0.1 | 0–1. Weight of the latest estimate in exponential smoothing. Larger values respond faster. 1 uses the new estimate directly. |
| Min PLL lock | 0.65 | 0–1. Higher values require greater carrier phase coherence. |
| Min C/N0 | 25 dB-Hz | 0–80 dB-Hz. Samples below this level fail the channel health check. |
| Probation | 3 ms | 1–1000 ms. Consecutive passing samples required to confirm tracking. Longer periods delay admission. |
| Carrier aiding | On | Use carrier Doppler to estimate code rate changes and help the DLL follow motion. |

### PVT, RINEX and processing {#pvt-settings}

| Parameter | Default | Purpose and limits |
| --- | --- | --- |
| PVT interval | 1000 ms | 1–60000 ms. Sets the time between solution attempts. A fix still requires enough valid ranges. |
| Week source | Auto | In 0.8.8, check `UTC` or `UTC_LOCK_TIME` in the matching INI and matching broadcast issues in a companion RINEX navigation file. The week check works independently of navigation fallback. |
| Recording date | — | Pick an approximate date or type `YYYY-MM-DD`. For a recording from 2026, try `2026-07-01` to preview week `2425`. |
| Manual week | — | Enter a full GPS week (0–65535). Keep the reference date or week within 511 weeks of the recording. |
| Hatch smoothing | On | Smooth code ranges with carrier changes to produce a smoothed WLS candidate. |
| Kalman filter | On | Estimate motion and clock state across epochs for a filtered candidate. |
| Integer ms resolution | On | Resolve whole-millisecond ambiguities in pseudoranges to correct code-period offsets. |
| RAIM exclusion | Off | Use redundant measurements to attempt outlier exclusion. This may reduce the satellite count. |
| Average Doppler | On | Average Doppler over the PVT interval to reduce velocity noise. |
| Adjacent RINEX | Off | Search the recording directory for uncompressed `.nav`, `.rnx` or `.YYn` files as fallback navigation data. |
| Environment path | Off | Try the navigation file in `GNSSCOPE_RINEX_NAV` before searching beside the recording. |
| Parallel acquisition | On | Search PRNs on multiple threads, increasing CPU use during acquisition. |
| Parallel tracking | On | Update active channels concurrently, merge by PRN and solve PVT in epoch order. |

An L1 C/A cold start without a reliable position prior requires **five satellites**. Four can suffice with a prior or during continuous positioning. Losing all ranges reinstates the cold-start check.

## BeiDou B1I and GPS L1C {#components}

Select **B1I** or **L1C** explicitly. GPS L1C and L1 C/A share the 1575.42 MHz carrier. A filename alone cannot distinguish them. Open a supported single-channel LabSat 4 recording with its matching INI or choose raw samples. In 0.8.8, raw samples can be interleaved I/Q or real **I only**, with signed `Int8` or `Int16 LE` encoding. Keep the real IF at least 2.046 MHz plus the Doppler half-width away from DC and Nyquist. [Process a recording and inspect each satellite](../GUIDE.md#inspect-beidou-b1i-and-gps-l1c)

| Parameter | Default | Purpose and limits |
| --- | --- | --- |
| B1I / L1C sample rate | 6250 / 10230 kSps | Whole kSps from 4092 to 40000. Enter the signed IF in Hz and keep the search inside the sampled band. |
| B1I / L1C PRNs | 0 | Use 0 for all satellites, one number or a comma-separated list of distinct numbers. BeiDou accepts 1–63 and GPS accepts 1–32. |
| B1I / L1C duration | 0 ms | Use 0 for the whole file or specify a duration from the start. The last epoch may be shorter than the PVT interval. |
| B1I / L1C integration | 2 / 20 ms | In 0.8.8 choose 1–4 complete primary codes of 1 / 10 ms each. |
| B1I / L1C PVT interval | 200 ms | In 0.8.8 choose 20–3000 ms in steps of 1 / 10 ms. |

In 0.8.8 the five signals share the L1 C/A configuration layout. Set loop gains and lock thresholds under **Tracking**. **Processing options** has independent switches for parallel acquisition and tracking. New B1I and L1C presets use version 17. Version 12 presets retain the original defaults.

Enter `C06`, `G28` or `10.4 s` in **Commands**. B1I decodes D1 or D2 in BeiDou time. GPS L1CD provides CNAV-2. A synchronized L1CP pilot can supply the range when its bias is known. Each satellite contributes at most one range. Check **Latest message**, **Broadcast health** and the reason beside the satellite name. A healthy message can still fail a timing check. In the exported CSV, `range_status` describes eligibility and `used` records participation in the fix.

## L2C and L5 {#cnav}

The defaults process the full file as interleaved signed `Int8` I/Q at zero IF, search G01–G32, track in 20 ms steps and publish every 200 ms. Both modes use the broadcast CNAV messages without RINEX or a position prior. Select I/Q or real **I only**, `Int8` or `Int16 LE`, the original sample rate and signed IF. For real input, keep the signal and its image separate. Set PRN to 0 for all satellites or 1–32 for one channel. [Configuration example](../GUIDE.md#configure-the-l2c-and-l5-receivers)

### L2C and CM diagnostic {#l2c}

In 0.8.8, use **Input → Mode** to select **Multi-SV** positioning (default) or **CM diagnostic**.

**L2C** positioning accepts 2500–32000 kSps and tracks at 10.23 Msps. CM carries one symbol per 20 ms. CL repeats every 1.5 s. Each CNAV message lasts 12 s. Check CM/CL lock, CRC, ephemeris, pseudorange and inclusion in the fix. [Check L2C against truth](../GUIDE.md#compare-gps-l2c-fixes-with-independent-truth)

**CM diagnostic** requires at least 40 ms of interleaved `Int8` I/Q at 10.23 Msps and zero IF. Choose one PRN from 1–32, initially 28. Inspect code delay, Doppler, Prompt power ratio, coherence and phase residual. Three consecutive valid epochs confirm lock. CM alone provides no CL, CNAV, ranges or PVT. Replay and diagnostics CSV cover only retained recent details.

### L5 health policy {#l5}

In 0.8.8, open the **L5 health policy** dropdown under **Input**. Use the arrow keys to move, `Enter` to confirm or `Esc` to cancel. Completed runs retain their original policy.

**L5** accepts 22000–80000 kSps and tracks at 30.69 Msps. Check Q5 pilot lock and NH20 phase, then I5 symbols, CRC-valid CNAV messages (6 s each) and qualified ranges. Each reacquisition requires fresh MT10 data. A zero health bit indicates healthy status.

- **Strict** `strict` (default) requires healthy L5 in MT10 bit 54.
- **Research** `research` permits L5 marked unhealthy.
- **L1 reference** `l1_reference` requires healthy L1 in bit 52 of the same MT10. It needs only the L5 file.

The latter two policies are **for offline research only**. Sustained positioning on healthy L5 sky recordings remains unverified. In epochs CSV, `l5_healthy` and `l1_healthy` preserve broadcast status. `l5_health_policy` records the policy, `range_status=available` indicates a qualified range and `used` indicates actual use. [Diagnose a missing fix](../GUIDE.md#inspect-gps-l5-and-compare-three-bands)

### Acquisition and quality limits {#limits}

The draft retains separate settings for each signal. Paired values are **L2C / L5**. Ranges and intervals must be whole multiples of the corresponding step.

| Parameter | Default | Purpose and limits |
| --- | --- | --- |
| Doppler range ± (L2C / L5) | ±5000 Hz | Use a positive multiple of the selected step up to 10000 Hz. Widen for larger frequency offsets. |
| CNAV Doppler step | 25 / 500 Hz | L2C accepts 5, 10 or 25 Hz. L5 accepts 125, 250 or 500 Hz. |
| CNAV integration | 40 / 12 ms | Sum powers over complete periods. CM accepts 20, 40 or 60 ms. Q5 accepts 4–20 ms. |
| CNAV PRNs per scan | 32 | Rotate through 1–32 candidates per scan. L5 checks interference references separately. |
| Min peak / mean | 15 / 3.4× | From the signal default to 100×. Raise to send fewer weak peaks to confirmation. |
| Blind rescan | 11520 / 5000 ms | Minimum and step 160 / 1000 ms, maximum 60000 ms. With no lock, L5 schedules a blind scan every second. |
| CNAV reacquisition | 320 / 1000 ms | The first retry follows loss of lock at the next opportunity. Subsequent retries use this interval and the same steps as blind scans. |
| Min power ratio | 6× | 6–100×. Prompt power divided by input energy over 20 ms. The first L2C symbol still requires at least 14×. |
| Min range C/N₀ | 25 dB-Hz | 25–60 dB-Hz. Below this limit, tracking and navigation continue but the range is withheld. |
| Min satellites | 4 | 4–32 distinct satellites after exclusions. Two components from one satellite count once. |
| Velocity residual | 10 m/s | 0.01–10 m/s. Bound the absolute range-rate residual per satellite. A failure withholds velocity and clock drift while preserving position and time. |

### Tracking and positioning {#cnav-tracking}

| Parameter | Default | Purpose and limits |
| --- | --- | --- |
| Code gain | 0.09 / 0.32 | 0.01–0.35. Controls code correction and range weight. Carrier aiding starts on. |
| Carrier gain | 0.52 / 0.32 | 0.1–0.8. Corrects phase on L2C and frequency on L5. Both loop gains are dimensionless. |
| Tap radius | 1 sample | Distance from Prompt to either tap at the tracking rate. L2C accepts 1–4 samples and L5 accepts 1–2. |
| CNAV lock threshold | 0.6 / 0.3 | CM checks squared coherence across its half-windows (0.6–1). Q5 checks coherence (0.3–1). |
| CNAV confirmation | 3 CM / 5 NH20 | L2C requires 3–7 consecutive good symbols and loses lock on one failure. L5 confirms over five NH20 periods and drops after 1–3 failures, initially 3. |
| CNAV C/N₀ | 1 sample, α 0.06 / 1 | Average 1–100 linear estimates before smoothing. Set α to 0.01–1 and the tracking minimum to 0–60 dB-Hz, initially 0. |
| CNAV correlation profile | Off | Measure CM at ±1 or ±1.5 chips, or Q5 at ±1 or ±2 chips. Enable before processing. |
| CNAV PVT interval | 200 ms | 20–3000 ms in 20 ms steps. Optional mean Doppler starts off. File sample numbers keep the input rate. |
| CNAV Hatch and Kalman | Off | Both require a valid raw solution. RAIM exclusion starts on. |
| CNAV parallel processing | On | Control acquisition and tracking separately. Positioning proceeds in epoch order. |

## Experiment comparison and export {#experiments}

| Parameter | Value | Purpose |
| --- | --- | --- |
| Baseline | 2–8 runs | Flag a reference. `Δ #5` means the current value minus the value in run #5. One run suffices with independent truth. |
| Time basis | Elapsed or GPS seconds | Elapsed starts at each file’s first sample. GPS seconds equal `week × 604800 + TOW`, with 1 ms tolerance for baseline matching. Including L5 fixes the time basis at **Elapsed · s**. You can edit the interval. Cross-run L5 position pairing and joint fixes are unavailable. |
| Start and end | Seconds | Both endpoints count. Use 0 ≤ start < end. Full overlap restores the largest common interval. |
| Signal, component, PRN | Saved channels | Filter channel metrics. CM/CL applies to L2C only. Filtering preserves the original position solution. |
| Independent truth | ECEF or CSV | Enter static WGS84 X, Y, Z in meters. L1 C/A and L2C also accept GPS-timed trajectories, with interpolation across gaps ≤ 2 s and no extrapolation. |
| File origin | Unknown | A declaration of recorded or synthetic data applies to the current HTML report only. |
| Axis limits and size | Auto limits | Enter both bounds per axis. Time (s) and frequency (Hz) also filter CSV. Choose SVG, PDF or 300 dpi PNG. |
| Figure preset | Color, regular lines, grid | Save one preset per library. Apply size and style across figures. Axis limits require a matching chart and time basis. |
| Batch | New JSON manifest | Save the current plot in all five formats or up to ten comparison plots as SVG. Existing files are skipped. [Check a batch](../GUIDE.md#reuse-a-figure-preset-and-export-a-batch) |

`Cmd+E` or `Ctrl+E` exports L1 C/A observations to CSV. `elapsed_ms` measures time since file start. `pvt_age_ms` measures the age of the displayed fix. Plot exports include interval CSV and settings JSON. [Check the figure data](../GUIDE.md#reproduce-a-figure) · [Recompute a report](../GUIDE.md#reproduce-an-experiment-report)

## Installation and settings {#install}

Choose a [download](https://github.com/Sereinme/GNSScope/releases/latest) and verify its SHA-256. The macOS 13+ DMGs lack Apple notarization. Both Windows x64 packages are unsigned. Linux x86_64 requires glibc 2.35+ and Vulkan. [Installation steps](../GUIDE.md#run-the-workbench)

After backing up your library, open **Settings → Updates** in the installed Windows version of 0.8.7. Once verification finishes, choose **Quit and install**. Setup installs 0.8.8 in the same folder and reopens the workbench. Windows may ask for permission.

| Setting | Default | Purpose |
| --- | --- | --- |
| General · Language | English | Switch between English and Simplified Chinese immediately. |
| Reopen last run | On | Restore the last completed run viewed, replay position and split-pane selections, with playback paused. |
| Timeline markers | On | Show acquisition, tracking and positioning events. |
| Launch animation | On | Play once at startup. Click or press Esc to skip. |
| Appearance · Theme | Dark | Select Dark, Light or System. |
| Color palette | Graphite | Switch between Graphite and Classic blue. |
| Accent color | Teal | Choose the color of selections and highlighted controls. |
| Updates · Check at launch | Off | Check when the app opens. Supported installations download, verify and schedule updates for normal quit. Choose Later to defer. |
| Connection | GitHub direct | The app also offers gh-proxy. The website defaults to gh-proxy with a direct option. Update portable builds manually. |
| About | Read-only | View or copy the version, system and architecture, or open the author profile and repository. |

Before upgrading, close all writers. Back up `rune-runs.sqlite3`, any `-wal` and `-shm` files and adjacent `<database>.l5-<id>/` directories together. Save IQ and INI files separately. For rollback, point `GNSSCOPE_RUNE_LIBRARY` to the database file in a copy of the pre-upgrade backup. [Check for updates](../GUIDE.md#check-for-updates) · [Backup and rollback](../GUIDE.md#back-up-and-roll-back)

[Source layout](../GUIDE.md#receiver-and-source-layout) · [Validation](../GUIDE.md#validation) · [Scope](../GUIDE.md#scope-and-further-reading)
