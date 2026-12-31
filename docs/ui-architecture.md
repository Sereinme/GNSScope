# GNSScope UI Architecture

For `rewrite/blood`, see [ADR 0007](adr/0007-blood-workbench.md) and the [Blood workbench guide](../blood/README.md). The sections below document the Rune reference desktop.

`gnsscope` is the Rune Signal Workbench at [`crates/gnsscope`](../crates/gnsscope/Cargo.toml).
It processes recorded GPS L1 C/A, L1C, L2C, L5 or BeiDou B1I IQ through `gnss-core` and presents
receiver results for live inspection and archived replay. The desktop and storage choices are recorded
in [ADR-0006](adr/0006-rune-signal-workbench.md) and
[ADR-0003](adr/0003-sqlite-processing-run-library.md).

## BeiDou B1I and GPS L1C

The [configuration panel](../crates/gnsscope/src/workbench/config_view.rs) uses the same section order, headings, insets and controls for all five signals. The Signal row offers only the choices allowed by the recording band. A single choice appears as a read-only value with an accessible explanation. Each group also carries its accessible name. A read-only snapshot uses the same field order. Supported input ranges appear in field help and accessible descriptions. The L2C mode and L5 health choices are part of Input.

**New analysis** sets unfinished edits aside in the current window and opens an empty draft. Each saved draft retains its file, validation message and raw editor contents, including invalid text. **Continue draft** restores these together. **Change file** updates the binding only after selection succeeds. **Reset parameters** reads the same recording again. **Clear draft** confirms before discarding just the indicated draft. Only accepted submissions transfer the configuration to a job. The temporary drafts never enter SQLite. See the [0.8.9 recording picker checks](validation/0.8.9/README.md).

In 0.8.8 the component receivers accept signed Int8 or little-endian Int16, interleaved I/Q or real IF. LabSat metadata still constrains the layout, rate and IF. The [receiver](../crates/gnss-core/src/receiver/component.rs) integrates one to four whole primary codes and counts distinct PRNs in a scan. Its 20–3000 ms output interval advances in primary periods (1 ms for B1I and 10 ms for L1C), with a final epoch at the actual sample count. Profiles are optional. The CSV appends `profile_step_chips`, `data_profile` and `pilot_profile` only when enabled. Missing measurements are blank.

The [component view](../crates/gnsscope/src/workbench/component_view.rs) shows
one satellite at a time. The file clock is common to all channels in the run.
Navigation and PVT use BDT for B1I and GPS time for L1C. Gxx and Cxx commands
resolve only inside the displayed constellation and the saved PRN selection.
The receiver decides which component supplied a range. The UI counts distinct
satellites and preserves the distinction between a lock, a decoded message,
a qualified range and actual use in a fix.

The [inline snapshot](../crates/gnsscope/src/components.rs) keeps a row for
each requested satellite even during search and loss. Its latest message is
scoped to the data track's continuous segment. L1CP has an independent segment
and overlay index. A missing observation stays empty in the CSV. Playback,
timeline gestures and exports read the same stored sample indices. See the
[desktop checks](validation/0.8.7/workbench.md) for the reference inputs. A
satellite can broadcast a healthy flag and still fail the timing check, as in
the [external L1C simulation](validation/0.8.7/skydel.md).

## Time of the selected fix

The L1 C/A [PVT runner](../crates/gnss-core/src/pvt/continuous.rs) checks the ephemerides for the current pseudoranges. The LNAV week refers to subframe 1. Its HOW identifies the next subframe in six-second units. A RINEX GPS week refers to Toe and must agree with the calendar date of Toc, allowing adjacent weeks near rollover. The runner relates those epochs to reception before comparing week numbers. It then subtracts the selected solution's clock bias and normalizes across the week boundary. Conflicting weeks suppress absolute time while leaving the ranging and WLS inputs unchanged.

L1 C/A exposes three [week sources](../crates/gnsscope/src/config/week.rs) under PVT. **Recording date** converts a calendar day at UTC midnight to a reference week. **Manual week** accepts the full week directly. Either reference can differ from the recording by up to 511 weeks. A 512-week tie is ambiguous. Version 19 presets retain the chosen date and version 18 retains `gps_week_rollover_reference`.

**Auto** reads `UTC` (RFC 3339) or `UTC_LOCK_TIME` (UTC calendar time) from the unique same-stem INI, at the top level or in `[notes]` or `[recording]`. Ordinary `DATE` and `TIME` fields are ignored. A receiver lock can occur after sample zero. The runner subtracts elapsed sample time from the measured reception time and requires the difference from the timestamp to be less than half a week. Each run stores its own source. Auto presets omit the timestamp and keep the earlier preset format. Selecting a recording or copying a run to a draft refreshes the metadata. The calendar opens at the entered date, the detected date or the current month. Only an explicit selection changes the input.

With navigation fallback off, Auto can use [one adjacent uncompressed RINEX navigation file](../crates/gnss-core/src/nav/source.rs) up to 16 MiB. Its records must match a decoded LNAV issue by satellite, IODE, IODC, Toe, Toc, orbit and clock parameters. The separate catalog never supplies the solver with orbits, clocks or ionosphere parameters. A match records `rinex_week_source` in the snapshot. With navigation fallback on, the runner checks the weeks of the selected ephemerides against LNAV as before.

Without a full week, `gps_week_mod_1024` records a consistent truncated solution week. `week_conflict` distinguishes contradictory evidence. Both are optional in older snapshots. The [shared readout](../crates/gnsscope/src/workbench/fix_time.rs) can display a unanimous raw broadcast week from an older snapshot without assigning a date or changing its contents.

Overview, Position, Navigation and the Inspector follow the same saved solution epoch. L2C and L5 use corrected `gps_time`. L1C and B1I use `system` in their respective time scales. [BDT conversion](../crates/gnss-core/src/pvt/time.rs) adds 1356 weeks and 14 seconds to reach GPS time. For display the workbench rounds to milliseconds on the continuous GPS scale, then applies the leap-second table, including `23:59:60`. The timeline still measures elapsed time from each file's first sample.

## L2C and L5 receiver settings

In **New analysis**, choose **L2C → Mode → Multi-SV** or **L5**. Both accept
signed Int8 and little-endian Int16 in interleaved I/Q or I-only recordings.
Packed `.LS4` requires a matching INI and one signed Int8 I/Q channel.
Use integer kSps and a signed IF in Hz (carrier minus recording center).
The [front end](../crates/gnss-core/src/io/cnav.rs) mixes at the file rate
and converts to a fixed tracking grid. The guard below is the minimum
distance from either Nyquist edge. Real IF also needs this clearance from DC.

| Parameter | L2C | L5 |
| --- | --- | --- |
| File rate, tracking grid and IF guard | 2500–32000 kSps, 10.23 Msps, 1.033 MHz | 22000–80000 kSps, 30.69 Msps, 10.24 MHz |
| Doppler half-width | 1 step to 10000 Hz, default 5000 Hz | 1 step to 10000 Hz, default 5000 Hz |
| Doppler step | 5, 10 or 25 Hz, default 25 | 125, 250 or 500 Hz, default 500 |
| Acquisition integration | 20, 40 or 60 ms, default 40 | 4–20 ms, default 12 |
| Min peak / mean | 15–100, default 15 | 3.4–100, default 3.4 |
| Blind rescan | 160–60000 ms in 160 ms steps, default 11520 ms | 1000–60000 ms in 1000 ms steps, default 5000 ms |
| Reacquisition retry | Same grid as blind rescan, default 320 ms | Same grid as blind rescan, default 1000 ms |
| Code and carrier gain per 20 ms | 0.01–0.35 and 0.1–0.8, defaults 0.09 and 0.52 | Same ranges, defaults 0.32 and 0.32 |
| Early or late offset | 1–4 tracking samples, default 1 | 1–2 tracking samples, default 1 |
| Min power ratio | 6–100×, default 6×. The first symbol needs at least 14×. | 6–100×, default 6× |
| Minimum coherence | Squared half-symbol coherence 0.6–1, default 0.6 | Q5 amplitude fraction 0.3–1, default 0.3 |
| Confirmation and loss | 3–7 consecutive CM symbols, default 3. One failure ends the segment. | Five NH20 periods for confirmation. Loss after 1–3 failed periods, default 3. |
| C/N₀ window, smoothing α and tracking minimum | 1–100 steps, 0.01–1 and 0–60 dB-Hz, defaults 1, 0.06 and 0 | Same ranges, defaults 1, 1 and 0 |
| Measured correlation taps | ±1 or ±1.5 chips in 0.1 or 0.05 chip steps over 20 ms | ±1 or ±2 chips in ⅓ chip steps over 1 ms |
| Min range C/N₀ | 25–60 dB-Hz, default 25 | 25–60 dB-Hz, default 25 |
| Min satellites | 4–32 after exclusions, default 4 | 4–32 after exclusions, default 4 |
| Velocity residual | 0.01–10 m/s, default 10, inclusive | 0.01–10 m/s, default 10, exclusive |

Duration 0 reads the full file. PRN 0 selects G01–G32. A positive duration
limits the input in milliseconds and a positive PRN selects one satellite.
Each scan can nominate 1–32 PRNs in rotation, default 32. With no lock, L5
scans every second and keeps all interference references even in single-PRN
mode. Grid limits apply to coarse acquisition. Refinement and tracking can
follow a carrier beyond them. Acquisition and tracking have independent
parallel switches, both on by default. Carrier aiding defaults on.

The publication interval is 20–3000 ms in 20 ms steps, default 200 ms.
Each receiver preserves the last partial interval. A timestamp counts I/Q
pairs or real samples from the start of this file. The same mapping drives
progress, replay, selection, export and comparison. Neither receiver applies
L1 C/A integer-millisecond recovery. External CNAV assistance requires
[additional navigation fields](https://github.com/Sereinme/GNSScope/issues/323).

The [quality limits](../crates/gnss-core/src/receiver/cnav_quality.rs) apply to
the selected signal. Both trackers divide prompt power by input energy over
20 ms. The C/N₀ limit applies when forming pseudoranges. The receiver checks
the distinct satellite count before and after solving. A velocity failure
withholds velocity and clock drift while preserving position and time. The
last row describes how each receiver treats equality at the configured limit.

RAIM exclusion defaults on. Residual checks still apply with exclusion off.
Mean Doppler, measured taps, Hatch smoothing and Kalman filtering default off.
[Filtering](../crates/gnss-core/src/pvt/cnav.rs) requires an accepted raw fit.
An outage clears the filters. The smoothed fit must retain the same satellite
set and pass residual checks. With Kalman selected, the input WLS fit supplies
geometry and residuals. Optional CSV columns preserve raw and Hatch candidates,
the selection and the measured peak-normalized taps. See the [checks](validation/0.8.7/cnav.md).

New runs and queued jobs store the chosen settings. **Copy to draft** restores
them and **Run again** creates a separate record. Missing `cnav_quality`,
`cnav_tuning` or `cnav_admission` groups select the corresponding historical
defaults. The reader ignores formerly unused L1 fields and leaves existing
rows and sidecars untouched.

[Presets](../crates/gnsscope/src/workbench/draft.rs) retain versions 3–7 for
legacy search, packed input, L5 policies and quality limits. Custom acquisition
or loop options use 8–11. Extended input, tracking, PVT and execution options
use 13–16. In each four-version group, add 1 for either research-only policy
and 2 for custom quality limits. Version 12 stores the original B1I and L1C settings. Version 17 adds `component_tuning` and the extended receiver controls. Without that marker, the reader restores the original component defaults and applies the saved retry interval to cold scans too. This keeps unused L1 C/A values in historical records from affecting replay or reruns. The reader checks the version against the saved fields and policy.

## Standalone GPS L2C

The signal selector offers **L1 C/A**, **L1C**, **L2C**, **L5** and **B1I**. L2C carries navigation
data on CM (civil moderate) and a pilot on CL (civil long). Selecting L2C or
opening a recognized L2C recording defaults to **Multi-SV** positioning.
Choose **L2C → Mode → CM diagnostic** and a single PRN (1–32) for acquisition and
tracking without ranging or positioning. Copying or rerunning a saved
`GPS-L2CM` record retains its mode and PRN.

The default input is 10.23 Msps zero-IF signed interleaved Int8 I/Q. The
[desktop adapter](../crates/gnsscope/src/l2c.rs) rejects external navigation
and position priors. The [receiver](../crates/gnss-core/src/l2c/receiver.rs)
emits a common observation at each publication. The processing watermark may be ahead of the
observation and must not be used to compute the GPS time of the position.

The [L2C view](../crates/gnsscope/src/workbench/l2c_view.rs) shows CM and CL
lock separately. Each PRN counts once. A channel can track before it has enough
CNAV data to form a pseudorange. Only the receiver selects the satellites for
a fix. The snapshot and CSV preserve missing measurements, clock and velocity
fields. Use the GPS time of a fix for comparisons across receivers. The receiver
clock offset depends on the choice of the recording's local time origin.
For new GPS-L2C records the satellite table shows `σρ (m)` next to the code residual. The value is the solver's modeled pseudorange standard deviation for that PRN, in meters. The least-squares weight is `1/σρ²`. A residual is the difference after fitting. The two columns have different meanings even though both use meters. Unused or unavailable diagnostics stay blank. `cn0_dbhz` reports the CM component averaged over the entire 20 ms symbol.

New snapshots carry a `sigma_column` flag so a new run with zero fixes still exports the trailing `sigma_m` column. A snapshot without the flag retains its original column set. Opening a prior recording never recomputes a weight from today's settings. The [export check](../scripts/check-l2c-export.py) compares each sample and satellite against the corresponding core result. Pass `--require-sigma` for the new format. `GPS-L2CM` keeps its single-satellite preview and original export format.

## Standalone GPS L5

The [L5 health policy dropdown](../crates/gnsscope/src/workbench/config_view/policy.rs) and the L2C mode selector share the regular label weight and right edge of the layout and encoding controls. Opening the menu focuses the current policy. Escape restores focus without changing it. Completed runs show the saved value as a read-only row.

Click **New analysis → Choose recording…**, select **L5** in **Configuration** and click **Start analysis**. The default input is signed interleaved `Int8` I/Q at 30.69 Msps and zero IF. The receiver uses Q5 pilot tracking and I5 CNAV without RINEX or an initial position.

The [health policy](validation/0.8.4/l5.md#health-policies--健康检查策略) applies to the current MT10 for each satellite. **Strict** is the default and requires L5 bit 54 to be zero. **Research** accepts either value. **L1 reference** requires bit 52 to be zero in that same MT10. It needs no L1 file. The latter two modes are for offline research only. Every mode checks tracking, time, orbit and clock data and applies the Q5 inter-signal correction. At least four distinct satellites must supply qualified observations before the receiver can attempt a fix.

New [epoch CSVs](../crates/gnsscope/src/l2c.rs) retain `l5_healthy` and append `l1_healthy`, `l5_health_policy` and `research_only`. `range_status` explains whether a range was available. The receiver can exclude an available range from the fix, so check `used` separately. Older archives keep the original columns and replay under Strict. A rerun copies the saved policy and creates a separate record.

The [L5 timeline](../crates/gnsscope/src/workbench/l2c_view/l5.rs) previews the nearest publication time on hover and commits the selection on release. With focus, left or up moves back one epoch, right or down moves forward, and `Home` and `End` select the first and last epochs. Click **Export epochs CSV** to inspect `sample` (file samples consumed) and `elapsed_s = sample / rate_hz` (time from this file's start).

At a no-fix epoch, inspect Q5 locks, I5 CRC-valid frames, MT10 health, the policy and qualified ranges. In the [LabSat 4 sky recording](roadmap.md#gps-l5-validation), all 54 frames passed CRC and all 12 MT10 messages marked L5 unhealthy. Strict produced no fixes. Each research policy gave 167 consecutive five-satellite fixes. [#33](https://github.com/Sereinme/GNSScope/issues/33) remains deferred pending healthy sky IQ and independent truth.

## Workbench

The skippable launch animation holds the dial for 450 ms, draws the orbit and
pauses on the completed mark before docking it in the title bar. It takes about
2.8 seconds at normal frame rates. Restoring a saved run continues behind it.
Click or press Escape to skip the animation without cancelling the restore.
The startup preference and the system Reduce Motion setting both bypass it.

- **Runs** shows the current job, pending queue, and searchable library. **New analysis**
  opens an editable draft. The [draft](../crates/gnsscope/src/workbench/draft.rs)
  offers file selection, drag and drop, receiver presets and a simulated preview
  when idle. Input warnings can appear before a file is selected. After selection,
  the recording check uses the file length and sample format to show the available
  duration, analysis window and expected input. Start processing from Configuration
  or from the draft when the sidebar is hidden. When a job is active, a new request joins
  the queue. Open **…** on a waiting job to move it up, move it down or remove
  it from the queue. When the next job starts, any open queue menu closes.
- **Analysis** shows Overview, Signal, Acquisition, Tracking, Navigation,
  Observations, Position, and Compare for the selected run. The footer and Runs
  dock report active progress while an archived run is open. Compare shows
  Raw, Smoothed, and Kalman candidates when the selected snapshot contains them.
  In the built-in example, the **Simulated** badge in the title bar explains the
  G16 interruption on hover. Individual scans retain their source labels.
  Overview and Observations list confirmed locks. Tracking shows channel states,
  including trials and losses. Position offers **Clear pin** after a fix is pinned.
- **Right sidebar** offers Inspector and Configuration for L1 C/A replay.
  The source, state, saved run ID and available actions stay above the scroll area.
  Configuration shows the saved settings for each signal. Copy to draft seeds
  editable settings. Run again submits the saved settings as a new job. A fresh
  L1 C/A draft uses broadcast navigation by default and offers colocated RINEX
  discovery and RINEX environment lookup.
- **Timeline** provides a shared snapshot cursor, playback, stepping, zoom, a
  reference time, and event navigation. Manually moving the latest run's cursor
  exits live follow. Follow latest epoch returns to the newest snapshot. Within
  each pane, satellite focus links views that have data for that PRN. Tracking plots support
  hover, zoom, isolation, and A/B interval measurements. Observations export to CSV.
- **Acquisition** puts the heatmap, surface, and two perpendicular slices on the
  same recorded PCPS grid. Each scan has its own PRN, window start time, axes,
  linear power values, and peak indices. The plot pointer operates on recorded
  bins independently of the timeline cursor. The acquisition log still works for
  older snapshots that hold only the detection statistics. Paging appears when
  any PRN has two valid matrices at or before the cursor. Keeping that decision
  independent of the selected PRN holds the plots still while switching satellites.
  The log uses its own column widths. The plots move below it when space runs out.
- **Single-satellite tracking** opens from Tracking for an explicitly selected PRN.
  Four plots and a navigation band share the same time range. The workbench reads
  each point from that satellite's snapshot at its original sample time. Hover
  previews all five rows together. Seeking also moves the global replay cursor.
  A weak channel in an uninterrupted, previously confirmed track may still show
  its own C/N₀ and measured profile. The other lanes and cached navigation details
  stay empty until lock is confirmed. Trial, lost and reacquiring channels leave gaps.
- **Settings** opens a separate 744 × 488 pt Rune window, minimum 490 × 400 pt.
  General, Appearance, Updates and About stay in the navigation column while
  the active pane scrolls. Up, Down, Home and End move between sections. Changes
  save immediately. A failed save keeps the selection and offers **Save again**.
  `Palette` defaults to `Graphite` and also offers `ClassicBlue`
  (Classic blue). `Scheme` selects System, Light, or Dark independently of the
  palette. The default scheme is Dark, and the accent is a separate preference.
  **About** pairs the application icon and name with a local illustration of a GPS
  satellite above Earth. The sky follows the light or dark scheme. The purpose,
  version, platform, architecture and author are available offline. The copy
  button beside the version copies the build details. The author's GitHub avatar
  ships with the app. The [GitHub mark](../licenses/octicons-MIT.txt) identifies the repository.
  The author row opens [Wenhao Li's GitHub profile](https://github.com/Sereinme),
  and the repository row opens [Sereinme/GNSScope](https://github.com/Sereinme/GNSScope).
  Each link shows its destination on hover or keyboard focus. Click it or press
  Enter or Space to request the browser. **Update settings** stays in the app.
  **Updates** owns the connection, consent, progress and recovery controls.

At widths below 1080 pt, Runs, Analysis, and the right sidebar switch as alternate
surfaces. On wider windows the two sidebars can be resized or hidden. Focus layout
temporarily hides the sidebars and restores their previous state when exited. The
minimum window size is 540 × 520 pt.

Select a run in **Runs** to replace the current analysis. The title bar shows
one ID and name, even with Runs hidden. Long names truncate in the middle and
show in full on hover. A draft, a queued job and a live run show their own
source or action. Back and Forward appear together after the first navigation
within a run. Compact windows show **Show analysis** to return from a sidebar
or Experiment comparison. The title bar offers **Export CSV** on Observations
when at least 560 pt remain after native window controls. **Export observations
as CSV** is available from Commands or `Cmd+E` (`Ctrl+E` on Windows and Linux)
across L1 C/A analysis pages. CM, L2C and L5 keep their named CSV buttons
beside the diagnostics.

The [command palette](../crates/gnsscope/src/workbench/shell/palette.rs) opens
with `Cmd+K` or `Ctrl+K`. It keeps the existing view mounted under a Rune modal.
Only the results scroll. Up and Down select an action, Enter runs it, and a
query edit resets the selection and scroll offset. Esc and outside clicks
dismiss the palette without acting on the view below. **Split analysis** and
**Enter focus layout** appear first for L1 C/A runs with snapshots. The title
bar adds a direct exit button while focus layout is active.

The eight tabs select analysis pages within the current run. Open the event list
from the timeline, where **A** marks the reference time. The timeline controls
replay of the selected run. Pause and Cancel in Runs control the background job.
For a queued job, **Copy to draft** appears in Configuration when visible and
in the analysis area when Configuration is hidden.

Split Analysis (`Cmd+\` on macOS, `Ctrl+\` on Windows/Linux) opens a second view
of the selected run. At 1000 pt or more of analysis width, both panes share the
body equally. At smaller widths the pane switcher keeps both pane states and
shows the active one. The pane heading activates its side, and each close button
keeps the other side. The split command closes the other side when invoked again.
Page buttons and Commands act on the active pane. The Inspector follows the same pane,
including its snapshot pin and chart measurements. Both panes borrow the same
run and use the same timeline. Each pane owns its page, satellite focus,
single-satellite tracking mode, chart interactions, and layout measurements.

Back and Forward (`Cmd+[` and `Cmd+]`, or `Ctrl+[` and `Ctrl+]`) traverse up to 64
locations within the selected run. Locations capture the epoch, pane views and
focus, active side, and event log visibility. A compound command or event jump
adds one entry. Scrubbing contributes the completed seek and playback leaves
the stacks alone. A new location after Back clears Forward. Changing the
selected run clears both stacks. History shortcuts yield to focused editors.

Secondary click, macOS Control-click, the Menu key, or `Shift+F10` on a focused
analysis page button, satellite item, or event row opens its context menu. The menu is
anchored in window coordinates and constrained to the window bounds. It offers
opening a page in either pane, single-satellite tracking, or locating an event
at the shared cursor. Escape or an outside click dismisses it.

## Projects and experiment comparison

In 0.7.0, a project groups recordings and their processing runs. A file recording is identified by the stored path and sample format. This keeps identical filenames in different directories separate. Renaming a run changes its display name. The source path, settings and receiver output stay in `analysis_runs`. Project and recording membership, individual run overrides, names, notes and favorites live in separate tables. Assigning a whole recording regroups its runs, including previously assigned exceptions.

[Version 0.8.3](validation/0.8.3/README.md) replaces the run tab strip with
direct selection. Choosing the current replay returns from auxiliary views
without seeking. Choosing a just-finished job enters history, including a
fresh check of the segmented L5 archive. While a read is pending the previous
analysis remains usable. Cancelling or failing the read leaves it selected.
Only the last pending request can replace the view.

[Checkpoints](../crates/gnsscope/src/workspace/checkpoints.rs) store view state
by run ID. A checkpoint contains no receiver samples or snapshot payload.
The current view remains at the version 1 root of `analysis_workspace`.
Earlier views appear under `checkpoints` in order of use, most recent last.
The reader accepts a single legacy session, an explicitly closed workspace
and the previous `tabs` array. The root identifies the old active run, so
the strip's `active_index` is unnecessary. Startup loads one valid run,
trying older views only if the preferred one cannot be read. L2C and L5
resume at the saved cursor. L1 C/A also restores its panes and measurements.

In 0.8.3, **New analysis**, filters and search stay at the top of
**Runs** as you scroll. Click the magnifier or press `Cmd+F` on macOS or
`Ctrl+F` on Windows and Linux. Search replaces the heading and focuses the input.
Results appear above the queue. Search accepts a run name, project, note, file path,
date or `#ID`. Escape or the close button clears the query and returns focus to
the magnifier. The selected project, status and favorites filters stay in effect.
An open menu or project editor handles Escape first.

**Recent** lists the newest runs first. Within each list, repeated names include
their run IDs. Searching by `#ID` also shows the ID. The right edge shows a
short local time for today or a date for older runs. Favorites, failures,
cancellations and replay indicators appear beside it. Hover or focus a run to see its
full timestamp, source, ID, status and snapshot size. Hover over the section
heading for library file usage. An empty library offers **Manage projects** when
the database is available. Search and run filters appear with the first record.

Open [**Filters, grouping and projects**](screenshots/v083/workflow/projects-en.png)
beside the magnifier to create a project, rename it with the pencil, or select
one. The project list scrolls after four rows. The same menu offers status,
**Favorites only** and **Group by recording**. Choosing a project or filter brings
matches into view even below a long queue. Select the project again or click **×**
beside its name to remove only that restriction. The other summary clears status
and favorites together. Saving or dismissing the project editor restores menu focus.
When the search has no matches, **Show all runs** also clears the query and
project selection. **Queue**, **Recent** and **Key events** collapse independently.
Search temporarily hides **Key events**. Select an event to jump to its epoch
and focus the associated satellite when available.

Hover over a row or move keyboard focus to it to reveal **…** to the right of
the timestamp. Tab reaches the menu button. Use it to toggle the favorite star, edit
the name, notes or project, or choose **Delete analysis…**. Opening the menu
keeps the current replay selected. Use the arrow keys to move between available
commands. The confirmation shows the name, ID and start time, with **Cancel**
focused. Escape returns to the row. Confirming permanently deletes this run's
results and annotations, drops its checkpoint and removes it from comparisons.
The original IQ file, other runs and previous exports remain available.
If the library is busy, wait for the write to finish and select **Retry deletion**.
For a missing L5 archive, restore the matching files and retry. See
[ADR-0003](adr/0003-sqlite-processing-run-library.md#removing-a-processing-run-in-082).

Choose **Experiment comparison** in Commands or the toolbar to open **Run comparison**. The [comparison worker](../crates/gnsscope/src/workbench/comparison/experiments.rs) reduces completed L1 C/A, GPS-L2C and GPS-L5 snapshots off the UI thread. `experiments.v1` stores run IDs, baseline, time mode, window and PRN. Reference coordinates and paths are session-local. The panel compares two to eight runs, or one run against independent truth. Use elapsed time to study repeated processing of a recording. GPS alignment requires overlapping, verified timestamps and a selection without L5. Relative positions describe differences between solutions. To measure errors, supply independent WGS84 ECEF coordinates in meters. A static CSV has one `x_m,y_m,z_m` row. A moving reference uses `gps_week,gps_sow,x_m,y_m,z_m` in strictly increasing GPS time. ENU uses the reference position as the origin and reports solution minus reference. Matching stops at gaps and at the ends of the supplied trajectory. Reference data is used only for analysis.

In `0.8.0`, the [L5 comparison reader](../crates/gnsscope/src/workbench/comparison/experiments/indexed.rs) keeps an archive locator and streams the selected interval. Statistics use the original epochs, including the short final publication. Plot reduction affects display only. A detected inconsistency in the window fails the comparison. Selecting L5 leaves **Elapsed · s** as the only time mode. Offsets start independently in each file. Identical PRNs and offsets do not establish a shared clock. Absolute GPS alignment, cross-run L5 position pairing and joint fixes are unavailable. Independent static truth can still evaluate valid fixes. A missing measurement, count or difference stays `null` in JSON and blank in CSV. A measured zero is preserved.

### Experiment reports

**Export experiment report · HTML** saves the entire common interval. The [report writer](../crates/gnsscope/src/workbench/comparison/experiments/export/publication.rs) captures the comparison, selected records, reference and interface language at export time. It uses the background figure worker, supports cancellation and publishes the file only after writing succeeds. Window size, theme and individual figure crops have no effect on the HTML.

The report carries two inert JSON blocks. `gnsscope-recipe` identifies the `GNSScope.experiment.v1` format, exporter version, language, run keys, baseline, requested interval, clock, PRN, L2C lock filter and reference. `gnsscope-results` gives the actual overlap, GPS week and seconds of week when available, origin, settings, statistics and coverage. Older snapshots may lack the version of the original receiver. Each run's `snapshot_sha256` covers the exact SQLite snapshot text and excludes the original IQ and L5 sidecar files.

The settings are the values used to interpret each saved run. For older records, GNSScope supplies defaults for missing fields. A warning identifies affected runs, and `defaulted_settings` lists the missing keys in the results. If the sample rate was missing, elapsed times depend on the assumed rate. Current L1 C/A records omit the signal tag by design.

The writer visits each selected L5 window once for all ten plots after the comparison completes. Each plot uses the same bounded reduction as a 2400 × 1500 SVG. Counts precede this reduction. A caption gives observed, missing and unsampled epochs and the number of continuous segments in the original trace. An empty trace has no fabricated points. The standalone CSV retains individual observations.

**File origin** defaults to **Unknown** for external input. `source_kind` distinguishes simulated observations, built-in synthetic IQ and unverified files. `declared_origin` records an optional user declaration of `recorded` or `synthetic`. Removing the run from the comparison or restarting clears the declaration. It never changes the saved run. The report omits parent directories and the reference CSV path. It retains input filenames, start times, settings and potentially sensitive coordinates.

#### Recompute from a second library

1. Stop writers and copy the SQLite file, any matching `-wal` and `-shm` files, and all adjacent `<database>.l5-<id>/` trees with their original names. Set `GNSSCOPE_RUNE_LIBRARY` to the copied SQLite file. Use the same GNSScope build that exported the report.
2. Run `gnsscope --recompute-report INPUT.html OUTPUT.html [TRAJECTORY.csv]` with an unused `.html` destination. Supply the CSV only for a moving reference. Its parsed GPS week, seconds of week and WGS84 ECEF coordinates must match the recorded point count and SHA-256, including points outside the interval. Static coordinates are embedded.
3. The command reads completed runs without migrating the library or processing IQ again. It prefers the original run ID when the start time, sample count and filename match. A unique metadata match allows a changed ID. Missing or ambiguous records fail. The reader checks snapshot digests and applies normal L5 validation to the selected window. SQLite may create temporary WAL support files beside a copy.
4. A new file appears only if the entire regenerated HTML matches the input byte for byte. Changes to the rendering code or arithmetic can prevent a match even between development builds with the same version string. A match confirms reproducibility against the supplied library. It cannot authenticate a user declaration, prove the independence of a reference or establish the integrity of every V01 payload.

The [U4 check](../scripts/check-u4-export.py) accepts `--experiment-report` to compare each run's 17 statistics and all ten traces against independent calculations and to reproduce the HTML from an unmigrated copy of the supplied library. `python3 -B scripts/qa.py exports` includes this check. For L5, review the policy and research warning alongside the original broadcast flags in the epoch export. See the [report checks](validation/0.8.2/README.md#offline-experiment-reports).

## Research figures

The library stores one explicit `paper.preset.v1` preference outside completed runs. It holds the image size, grayscale flag, stroke weight, grid visibility and axis bounds. Restoring checks dimensions and finite increasing bounds. Applying to a different plot or comparison time basis keeps the destination axes. The HTML report has a separate fixed style.

The [batch writer](../crates/gnsscope/src/workbench/paper/batch.rs) freezes the selection before the save dialog. Each available experiment metric can reopen the immutable interval with the same streaming reader as a single export. A batch covers one chart in five formats or all available comparison plots in SVG. Only time plots share an X crop. Other plots calculate their own Y limits. The trajectory keeps equal scaling in meters. `GNSScope.batch.v1` embeds each figure report and lists each file as `saved`, `conflict`, `failed` or `cancelled`. A new manifest name is required. Temporary files are committed individually without replacing existing destinations. Cancelling still writes the manifest and preserves earlier output. See the [worked example](../GUIDE.md#reuse-a-figure-preset-and-export-a-batch).

The Signal page keeps a bounded window ending at the replay cursor. Each FFT row uses sample index divided by sampling rate. Per-bin maxima retain the winning sample. The correlator page uses the stored Early and Late magnitudes and the Euclidean norm of the two Prompt components. Missing snapshots and unconfirmed locks are separate states.

For a stored L1 C/A epoch, the receiver retains the start-of-window code phase, carrier phasor and NCO increments just long enough to integrate the requested delays against the same IQ. Each channel reads the last full millisecond at the matching absolute sample. Rayon returns results in PRN request order. The monitoring pass leaves the tracking loops untouched. The snapshot holds shared `f32` complex samples and the signed Early and Late I values. The 32 MiB per-run budget counts both arrays and omits partial profiles. JSON encoding, structure overhead and existing measurements are separate. Older settings deserialize with sampling off. The [validation example](validation/0.8.6/tracking.md) defines the three SQM traces and lock filter.

[Research exports](../crates/gnsscope/src/workbench/paper.rs) use the selected interval before display decimation. CSV and the JSON report retain Hz, seconds, the run identity, signal, component, lock filter and time basis where applicable. The experiment worker parses archived L1 decimal measurements directly to preserve their last bit. The default L1 replay CSV retains 0.6 rounding. SVG and PDF contain vector geometry. PNG uses the same scene at 300 dpi. The export worker writes a complete file before replacing the destination. Test the interaction on a copy of the pre-project archive with [the U4 check](../scripts/check-u4-export.py). The check compares the `version` recorded in each of the five exports with the expected package version. By default the expected version comes from the tested build's `crates/gnsscope/Cargo.toml`. `--expect-version` selects a historical version such as 0.7.0. An invalid, missing or mismatched version fails the report with `version-invalid`, `version-missing` or `version-mismatch` entries.

The [comparison exporter](../crates/gnsscope/src/workbench/comparison/experiments/export.rs)
reopens each indexed L5 window and checks the publication count. CSV keeps the
original trace and input rows. JSON accumulates status counts, PRNs, breaks and
time bounds while scanning each epoch. The common-window statistics precede
axis cropping. SVG, PDF and PNG share a reduced scene. Each bucket retains the
first and last points and both axes' extrema in sample order. A segment number
prevents a line across missing measurements. Coordinate limits clip the EN
trajectory without excluding rows from its data exports. Cancellation during
the scan or before publication leaves any existing file intact. See the
[memory and equivalence checks](validation/0.8.1/README.md#research-exports).

### L5 archive verification and historical records

Replay and export preserve completed runs, including older inline L1 C/A and L2C snapshots. V02 and V03 check CRC-64 on seals, index entries and records. V03 also records the file rate and sample step when either differs from the original 30.69 Msps and 200 ms clock. Both streams must match the saved snapshot. Window reads validate the segments they read.

For a saved L5 V01 run, replay and the comparison summary show a **Read-only** notice. The CSV dialog says **Limited integrity checks**. The reader checks structure and ownership, compares the last epoch to SQLite and checks fields shared with events. V01 has no payload checksums. An equal-length edit to an otherwise valid intermediate `q5_coherence` value can appear undetected in replay and CSV. See [ADR-0003](adr/0003-sqlite-processing-run-library.md). To create V02 detail, process the original IQ in a new run.

### Input layouts and analysis windows

For GPS L1 C/A, the draft accepts interleaved **I/Q** or **I only** real samples in signed `Int8` or `Int16 LE`. It mixes each real sample as `(I, 0)` at the original rate. Enter integer kSps (1023–24000) and a signed IF in Hz within the Nyquist interval. I-only input needs a nonzero IF and separate sampled signal and mirror bands to resolve the Doppler sign. At zero IF or `|IF| = sample rate / 2` the sign is ambiguous. Near either boundary, [Recording check](../crates/gnsscope/src/workbench/draft.rs) warns when the Doppler search overlaps its mirror. The actual front-end bandwidth must be checked independently. Tests used generated samples and real-IF samples derived from interleaved IQ. Independently acquired I-only recordings remain unverified.

L1 C/A accepts analysis windows of at least 1 ms, including durations above 180 s. All five receivers stop at the requested duration or EOF. B1I, L1C, L2C positioning and L5 also accept zero for the full recording. The CM diagnostic reads the full recording of interleaved `Int8` I/Q. Saved receiver presets record the layout. Older presets use interleaved I/Q.

For [single-channel LabSat 4](validation/0.8.4/labsat4.md), keep one matching INI beside the `.LS4` file. The reader validates the recording and reverses each eight-byte word during streaming. The queue, draft and saved run distinguish packed input from a `.dat` export. Replay reads the archived result. Reprocessing needs the original recording and its metadata.

## Replay diagnostics

- **Inspector** reads the selected run at the shared cursor and active pane’s PRN. The pin
  stores the snapshot index and optional PRN for inspection while playback or pane
  selection changes. The status strip reports the cursor epoch. Pinning adds the
  snapshot number and confirmed lock count to the Inspector so the two epochs can
  be compared. Compact windows keep the lock count in the Inspector. Each missing
  tracking metric keeps its current readout empty.
  Its last valid value, when present, appears on a separate row with the elapsed
  milliseconds since that sample. Acquisition scan and A/B sections read the
  active plot state and continue to update while the epoch context is pinned.
  Each section folds independently. The PRN and channel status remain in the
  Satellite heading so a loss stays visible when its measurements are hidden.
  The PVT heading always shows the selected solution or **No fix**. Details
  initially fold only on the unpinned, two-column Overview with no split or
  auxiliary view. An explicit fold choice overrides that default across pages.
  The events section appears when the epoch has matching entries.
- **Tracking** combines satellite selection and trace visibility in one row.
  In the [G16 example](screenshots/v083/analysis/measure-en.png), the PRN label
  links pages and the line to its left toggles the trace. An open circle marks
  a hidden trace. Double-click the line to isolate G16 and again to restore all.
  Focus either control and press Enter or Space for its single-click action.
  The single-satellite legend covers the states and recoveries observed for that
  PRN over the whole run, keeping the key stable as the time window changes.
  Both layouts show the same measured delay grid and loop taps at the shared
  cursor. A narrow pane stacks the peak below the historical plot. A missing
  grid leaves only the discrete loop taps. SQM requires confirmed lock even
  when a weak channel has a measured profile or raw diagnostics are open.
- **Observations** counts confirmed-lock satellites with finite C/N₀, Doppler,
  or pseudorange per metric. Pane PRN selection replaces the count plots with
  that satellite's history in the timeline window. A positive PVT age leaves a
  gap in pseudorange history. Legacy snapshots without age metadata retain their
  recorded values. A click picks the nearest visible snapshot by sample index,
  preferring the earlier one in a tie. Missing values stay blank. A plot with no
  valid observations in view ignores clicks and leaves playback unchanged.
- **Position** places current-epoch pseudorange residuals below the position
  statistics. In wide layouts they share the screen with the cursor fix and scatter
  plot. In stacked layouts they precede the scatter plot. **Compare** pairs runs
  by exact elapsed time and offers previous/next matched snapshot actions that
  move the shared replay cursor.
- **Event log** groups stored entries by snapshot and optional PRN. A group shows
  event-type counts and can expand to reveal its original messages in stored order.
  Original order displays one row per matching event. Type and satellite filters
  apply to the stored entries before grouping and can be combined. The satellite
  filter can also select receiver-wide events.
- **Spectrum** uses the current snapshot's stored FFT bins. Hover, zoom and A/B
  endpoints operate in frequency, with a separate cursor from replay. Signal keeps
  an explicit missing state for snapshots without saved FFT data. The initial view
  offers zoom in and A/B placement. Zoom out and reset appear after zooming.
  The first placed marker reveals the readings and clear action. Peak reset
  is available while peak hold is on.
- **Commands** retains text search and accepts diagnostic jumps. An elapsed time
  seeks within the selected run. A GPS PRN with an optional tracking metric jumps to
  the nearest eligible tracking snapshot. `PDOP` opens Position, and `loss` or
  `失锁` opens the event log filtered to loss of lock at the next recorded event.

## Layout and interaction

### Research replay

- **Loss review** opens single-satellite tracking at the saved snapshot index and
  PRN of a raw `LOSS`. The anchor follows the pane through navigation history and
  compact layout switches. `loss.rs` presents the preceding snapshot, searches for
  earlier confirmed lock since the previous same-PRN `LOSS`, and looks for the
  first same-PRN `Healthy` snapshot from the anchor up to the next same-PRN `LOSS`
  or the end of the run. Unobserved recovery remains unknown. Time differences use
  sample indices and sample rate. A comparison satellite must have confirmed lock
  and finite loop data in the review window. Both panes share the replay cursor
  and initial time window, with their own vertical scales.
- **Run landmarks** distinguish a trial from confirmed lock. The raw `LOSS`
  event reports a transition to `Lost` and may include a failed trial. A loss
  landmark requires earlier lock evidence for that PRN, from a saved `Healthy`
  snapshot or an ordered `TRK … locked/recovered` event. `REACQ … searching` or
  `Reacquiring` marks the search after confirmed lock. A redetection still needs
  lock evidence to count as success. A direct `Suspect`-to-`Healthy` transition
  without an intervening loss or reacquisition does not count as reacquisition.
  With markers enabled and enough space, the [timeline](../crates/gnsscope/src/workbench/timeline/markers.rs)
  counts confirmed losses and restorations inside the visible interval. Prior
  history informs classification. Counting precedes pixel clustering. A zero
  count takes no space. Hover and the event log retain the other event types.
- **Annotations** are stored per completed run in `run_annotations` and anchored
  by snapshot index, sample index and optional PRN. Loading checks the anchor.
  Timeline markers and list jumps use the saved snapshot. Edits and confirmed
  deletion affect that run's annotation rows.
- **Workspace presets** store named, versioned layouts in `workspace_presets`.
  Applying a preset restores pane views, PRNs, active side and docking layout
  while preserving the current run, cursor and playback state. Presets are
  separate from the `analysis_workspace` startup preference and run annotations.
- **Storage errors** leave unreadable annotation or preset rows out of the list
  with a status message. Failed writes preserve edited text. Explicit actions
  access SQLite and replay reads annotations from memory.

The Runs sidebar spans the full body height. The right sidebar ends above the timeline.
Each sidebar draws a 1 pt divider inside a 6 pt resize target. The header, analysis
views, timeline, and status strip meet at shared edges. Keep these areas square
and preserve their identities when a sidebar slides or reverses direction.

The analysis dock paints one continuous surface across its full width. Keep the
square corners and column order of 0.8.4. The [shadcn/ui Item](https://ui.shadcn.com/docs/components/radix/item)
and [Separator](https://ui.shadcn.com/docs/components/radix/separator) inform how
the workbench identifies each section. `section_title` pairs a 16 pt icon with
an accessible heading. `heading` adds a quieter reading, unit or time reference.
Acquisition pairs the matching scan's peak/mean ratio with the run threshold.
Overview places the ENU origin beside the PVT heading so the satellite table
has more room. Lock counts and channel status remain readable as text.

Use `analysis_section` with a 12 pt content inset and an 8 pt gap. `section_pair`
and `section_stack` place a single 1 pt rule between neighbors, including when
two columns collapse into a stack. The dock supplies the background. Plots may
use the field color to mark their data bounds. Keep 4 pt between related actions
and 16 pt between tool groups. The satellite picker floats over the plot with its
own rounded boundary. Opening it must leave the data coordinates fixed.

The [shared choices](../crates/gnsscope/src/workbench/controls.rs) use 24 pt
targets with a 6 pt radius. `segment_bar` adds a 2 pt inset on each edge, bringing
the group to the same 28 pt height as the adjacent tools. Exclusive choices,
the eight analysis tabs and the Inspector and Configuration tabs share a neutral
track and a raised selection with a
1 pt outline and a soft shadow. In light mode the selection uses the panel
surface. In dark mode it is lighter than the track. The active page icon picks
up the accent. Label weight stays constant so a page change leaves each hit
target in place. Narrow English layouts omit the page icons before reducing
the text size. In the right dock, the tabs share one keyboard focus group and
the snapshot pin remains a separate button. `choice_frame` marks the selected
satellite with the accent outline. A line with a filled dot indicates a visible
trace and a hollow dot indicates a hidden trace. In Tracking the frame itself is passive. Its
two adjacent buttons toggle the trace and select the PRN respectively. Both
retain their positions when the selection changes.

Tab and Shift+Tab enter a group at its current selection. Arrow keys, Home and
End move focus within the group. Enter and Space confirm a choice. For example,
focusing Navigation leaves the Tracking page, PRN and replay time intact until
confirmation. The Settings sidebar still switches sections immediately on Up
and Down. In compact split mode, only the two pane tabs share a focus group.
Clear satellite and Close pane keep their own Tab stops.

Rune sends a press on keyboard focus changes for tabs and radio buttons.
`confirm_choice` handles pointer and accessibility presses and leaves keyboard
activation to `activation_keys`. `activate_choice` binds that behavior to the
workbench state. Keep independent actions on `activate_button` and text input
on `TextEdit`. See the [keyboard and comparison checks](validation/0.8.9/focus/README.md).

The desktop enables Rune's `accessibility` feature. Keep the macOS, Windows
and AT-SPI patches in the root manifest at the same revision as Rune. A
`--tree` dump exercises Rune's internal semantics. [System checks](qa.md#system-accessibility)
also exercise the platform adapters used by assistive technology.

### Shared Rune controls

The [English, dark](screenshots/v083/analysis/controls-en.png) and
[Chinese, light](screenshots/v083/analysis/controls-zh.png) sheets combine crops
from the running workbench. The top strip shows Tracking with G16 under the
pointer. The middle shows Runs, Commands, the Y-axis editor and Configuration.
The bottom shows the deletion prompt with Cancel focused and the empty draft.

![Real controls in the dark theme, including a PRN tooltip, filters, search without results, a command dialog, numeric fields, switches and a confirmation](screenshots/v083/analysis/controls-en.png)

GNSScope uses Rune's layout, `TextEdit`, help, modal, focus and canvas APIs
directly at [revision `75cb4df`](../crates/gnsscope/Cargo.toml). This includes
[Rune #3133](https://github.com/anomalyco/rune/pull/3133). On Wayland the CPU
renderer requests the next redraw while a transition is still active. The
compositor's frame callback controls when the redraw can run. Without the
request, the window could show a partially drawn page until the next input
even after AT-SPI reported the new controls. Keep the workspace patches at
the same revision when updating Rune.

Settings starts hidden on the desktop. When a headless run targets `--window
settings`, Rune hosts that window alone. Start it visible so that a scripted
`wait_s` can find its controls. The package smoke test waits for the Chinese
language option before changing the theme.

The reviewed
[OpenCode desktop workspace](https://github.com/anomalyco/opencode/blob/a258b4aceb3fbf8db1320445545d0a7ebd911a4b/packages/desktop/Cargo.toml)
uses `d2a0133`. Its [opencode-ui](https://github.com/anomalyco/opencode/blob/a258b4aceb3fbf8db1320445545d0a7ebd911a4b/packages/desktop/crates/opencode-ui/Cargo.toml)
also imports the workspace's `opencode-kit` and `opencode-i18n`. The separate
[anomaly-rune-ui workspace](https://github.com/anomalyco/anomaly-rune-ui/blob/fbc6a41185356f64129715625be288e5670123b6/Cargo.toml)
uses `080b627`. Elements from different Rune revisions have distinct Rust types.
The [workbench helpers](../crates/gnsscope/src/workbench.rs) adapt the spacing,
selection, typography and keyboard conventions to the existing dependency.

| Control | Example in the workbench | What the caller owns |
|---|---|---|
| Buttons and help | [Icons](../crates/gnsscope/src/workbench/icons.rs) and text actions use [ButtonStyle](../crates/gnsscope/src/workbench/controls.rs). `help_look(t)` enables pointer and focus help after 350 ms. | Supply the translated action, enabled state and shortcut. Disabled icons leave the focus order. A border indicates a marker awaiting placement and a dot indicates one already placed. |
| Tabs and filters | [Page tabs](../crates/gnsscope/src/workbench/shell.rs) use `segment_target` and `sliding` inside a `tablist`. [Chart modes](../crates/gnsscope/src/workbench/diagnostics/widgets.rs), receiver options and preferences use `text_segment` for exclusive choices. | Supply a group label and role, stable keys and the current selection. `segment_bar` groups focus and `sliding` identifies the selected item. Use `activate_choice` or `confirm_choice` for activation. |
| Table sorting | [Satellite observations](../crates/gnsscope/src/workbench/observations/sats.rs) and the [acquisition log](../crates/gnsscope/src/workbench/diagnostics/acquisition.rs) share `sort_header`. Its 24 pt row places the arrow on the inner side of the label to keep numeric columns aligned. | Supply direction and action. Compact headings keep their full names in help. Sorting leaves the replay time and satellite selection alone. |
| Replay | [Epoch controls](../crates/gnsscope/src/workbench/timeline.rs) serve L1 C/A, CM preview, L2C and L5. | Keep the signal-specific keys. Disable steps at either end and return keyboard focus to the available direction. |
| Experiments and export | [Time basis](../crates/gnsscope/src/workbench/comparison/experiments/ui.rs) shows a read-only elapsed time label when the selection includes L5. Otherwise it offers elapsed and GPS time. [Figure export](../crates/gnsscope/src/workbench/paper/panel.rs) uses `icons::labeled_button`. | Keep interval edits available in either mode. In [run statistics](../crates/gnsscope/src/workbench/comparison/experiments/ui/summary.rs), share the height of the run descriptions before laying out the aligned tables. Opening figure options focuses SVG and Escape restores the trigger. |
| Text editors | [Commands](../crates/gnsscope/src/workbench/shell/palette.rs), [run search](../crates/gnsscope/src/workbench/archive_view/controls.rs), [project names](../crates/gnsscope/src/workbench/archive_view/organizer.rs) and [annotations](../crates/gnsscope/src/workbench/research_view.rs) use `input_field`. Fields share the button outline and focus ring but sit flush with the panel. | Bind the appropriate `TextEdit`, editing callback, line policy, validation and submit action. Search restores focus to the magnifier on Escape. |
| Numeric input | `value_input(t, edit)` adds a 28 pt single-line monospace field for [Y limits](../crates/gnsscope/src/workbench/diagnostics/chart/controls.rs), [time jumps](../crates/gnsscope/src/workbench/timeline.rs), [receiver settings](../crates/gnsscope/src/workbench/config_view.rs), [experiments](../crates/gnsscope/src/workbench/comparison/experiments/ui.rs) and [figure ranges](../crates/gnsscope/src/workbench/paper/panel.rs). | Supply width, units, parsing and range checks. The Y editor retains the original floating-point value of an untouched bound. |
| Menus and dialogs | [Run actions and confirmation](../crates/gnsscope/src/workbench/archive_view/menu.rs), [context menus](../crates/gnsscope/src/workbench/context_menu.rs), [acquisition picker](../crates/gnsscope/src/workbench/diagnostics/acquisition/explorer/picker.rs), [loss comparison](../crates/gnsscope/src/workbench/loss_view.rs), Commands and event filters use `popup(t)`. | Set the anchor, `menu`, `dialog` or `alertdialog` role, modal behavior, dismissal and focus return. The popup supplies an 8 pt radius, border, fill and shadow. |
| Switches | Configuration and [Settings](../crates/gnsscope/src/workbench/preferences_view.rs) use `switch_indicator(t, enabled)` inside the labeled `switch` row. | Bind the checked state and action on the whole row. Draft changes and saved preferences have different owners. |
| Empty states | [Runs](../crates/gnsscope/src/workbench/archive_view.rs), Commands, event results, [Overview](../crates/gnsscope/src/workbench/observations.rs) and [single-satellite tracking](../crates/gnsscope/src/workbench/diagnostics/chart/single.rs) use `empty_message(t, message)`. | Explain what is missing and add a remedy when available. An empty search offers **Show all runs**. A missing measurement stays `—`. |

The [type styles](../crates/gnsscope/src/typography.rs) use 14 pt at weight 610
for titles, 13 pt at 400 for interface text and 11.5 pt at 400 for detail.
Tables use 12 pt tabular digits at weight 450. `READING` keeps that size at
weight 600 in the PVT and Inspector columns. `reading` tones down the unit
within a single text element so the full value remains available to assistive
technology. The peak ratio and selected tracking value use 14 pt at weight 630.
`AXIS_LABEL` is 10.5 pt at weight 500.
The palette is at most 560 pt wide and maintains 16 pt side margins in a 540 pt
window. Its 48 pt search row stays above 32 pt action rows.

### Icon buttons

GNSScope maintains its [SVG paths](../crates/gnsscope/src/workbench/icons.rs) in one place.
Rune parses each path on first use and draws it with the control's foreground.
Most outlines use a round 1.65-unit stroke on a 20-unit grid. Play, Pause, Stop,
More and Theme use solid shapes. A filled side of the window marks an open dock.
The pin fills when Inspector holds an epoch. Marker borders indicate which tool
is armed and corner dots identify placed markers.

`ButtonStyle::tool(false)` uses `Secondary` for standalone actions. The Settings
gear, search, replay steps and export formats have a neutral fill, a 1 pt outline
and a soft shadow at rest. Hover strengthens the outline. Keyboard focus adds
a 1.5 pt ring. Disabled tools keep the outline and lose the shadow. The gear
opens a separate window and returns to its idle appearance after release.

`ButtonStyle::segment(false)` uses `Plain` inside a shared track. Both `tool(true)`
and `segment(true)` use `Selected` with a stronger shadow and an accent icon.
`Primary` fills Play and the main workflow action with the accent. `Danger`
marks deletion confirmations. The A/B tools use a colored rim when armed and
a corner dot after placement.

Navigation, menus, switches and table rows share pointer and focus feedback.
Only selected navigation entries and menu choices receive a raised background.
Table rows keep their alternating fills, selection tint and column alignment
during a press. A run and its actions menu share one hover region. Both
Configuration and Settings use the same outlined switch and shadowed thumb.

The usual 16 pt symbol sits in a 28 × 28 pt target. Compact title and replay
bars keep at least 2 pt between controls and reduce icon target width to 24 pt.
Play retains its 28 pt diameter. `grouped_icon` uses a 28 × 24 pt
target inside `segment_bar` for acquisition zoom, chart tools and spectrum
history. Each tool keeps its own action. Box zoom and the axis editor can be
active together, as can waterfall and peak hold.

The shared button uses Rune's `press_scale` and `press_motion` to shrink icons
to 90% and labeled controls to 98.5% over 65 ms. Both return to full size over
135 ms with ease-out in each direction.
Rune keeps the original hit area and layout throughout. A release can change
the selected tool or replay state immediately. The next press can start during
the return animation.

Analysis pages and menus fade in at their final coordinates with a 140 ms
critically damped spring. Each page uses its existing scroll key, so replay
steps keep the page in place. Menus anchor to a fixed parent while the pressed
button returns to its normal size. Dismissal is immediate. Reduce Motion shows
the final surface on the first frame.

`Theme::for_window` reads the system and runtime motion preferences in both
windows. Reduce Motion keeps the press highlight and skips scaling and the
highlight fade. Disabled controls are inert and leave the focus order. An
enabled control shows an accent ring on keyboard focus. Pointer help opens
after 350 ms. Move the pointer clear of other help targets to see the focused
control's shortcut. See the [native frame checks](validation/0.8.3/README.md#icon-feedback).

### Measurement plots

The [tracking legend](../crates/gnsscope/src/workbench/diagnostics/chart/controls.rs)
uses `prn_button` for selection and `trace_button` for visibility. The former
also serves Navigation and the single-satellite view. The latter handles the
other time-series legends. Each tracking entry reserves a 24 pt trace target
beside a 78 pt label with a reading or a 32 pt label with the PRN alone. Both
are 24 pt high. The pane width determines the layout before the first click.
The tooltip retains the value and unit in both layouts.

Time plots and the FFT spectrum share [major grid lines and tick placement](../crates/gnsscope/src/workbench/diagnostics/chart/axis.rs).
Small ticks connect the labels to the axes. The zero line has more contrast
than the grid. Tracking and C/N₀ history draw a ring at the selected satellite's
cursor sample. Missing samples leave a gap, including at the cursor. The
compact Tracking view reserves room for the time labels under the Y editor.
The timeline ruler uses the same label style. Vertical endpoints use
`Span::bound_text` so a coarse tick step preserves a fractional limit. The
[interaction state](../crates/gnsscope/src/workbench/diagnostics/chart/interaction.rs)
keeps zoom, A/B indices and visibility local to each plot. Time measurements
use original snapshot times and finite values in the inclusive interval. FFT
markers use saved bins. Workbench drawing code owns satellite colors, gaps,
event classification, acquisition grids and sky geometry. These controls leave
the receiver's stored measurements and selected PVT solution unchanged.

At 769 pt of analysis width and above, Overview shows the position readout
beside C/N₀ history. Both use the 183 pt body height of the PVT readings.
The history heading shows the mean at the cursor when space allows and keeps
the unit in compact layouts. Rows and bars fit nine and eight satellites per
page respectively. The overlay shows all curves and reserves at most two rows
for its legend. Losing lock leaves the next satellite in place. Wheel input
and the paging arrows scroll just the overflowing rows or legend, keeping
the axis, PVT readings and satellite table stationary. Changing the mode or
selecting a satellite on the sky plot or in the table reveals its entry in
that pane. The sky plot reserves space for the selected satellite's readings.

On the Position page the GPS and UTC values each have a 176 pt minimum width.
GPS readings longer than 23 characters use 200 pt to fit the 10-bit week marker.
The values move to separate lines when necessary.
In a single column, six summary values sit in two aligned rows above the sky
plot. Short viewports fit the labels beside the values when the example guide
or a second pane reduces the available height.

The [Runs sidebar](../crates/gnsscope/src/workbench/archive_view.rs) follows
OpenCode's [section spacing](https://github.com/anomalyco/opencode/blob/a258b4aceb3fbf8db1320445545d0a7ebd911a4b/packages/desktop/apps/desktop/src/shell/view/sidebar/section_head.rs).
Navigation rows use a 28 pt height, 6 pt corner radius, 8 pt inset and 3 pt gap.
Sections are 18 pt apart in a dock and 8 pt apart below 1080 pt. Names use
13 pt regular text with a 16 pt line height in both states. Selection changes
the foreground and neutral background while the text stays in place. Headings
and timestamps use 12 pt text. The fixed header and the list have separate
layout bounds so scrolling the list leaves the controls in place. See the
[current project menu](validation/0.8.3/README.md#projects-in-the-filter-menu)
and [earlier navigation comparison](validation/0.8.2/README.md#single-line-run-navigation).

Both sidebars share [navigation rows, headings and selection colors](../crates/gnsscope/src/workbench/sidebar.rs).
The [right sidebar](../crates/gnsscope/src/workbench/config_view.rs) keeps the tabs
and pin in a fixed header. Inspector, the settings snapshot and the editable draft
have distinct scroll keys. The draft keeps validation and Start analysis or Add
to queue below the scroll area. L1 C/A examples sit just above the action.
The signal selector uses short labels with full names in tooltips and accessible
labels. The draft uses the same switches as Settings. See the [before and after
captures](validation/0.8.2/README.md#inspector-and-configuration).

`typography.rs` selects native font families with embedded Inter as a fallback.
CJK glyphs depend on the system font registry. Rune supplies text editing and
platform IME integration. Synthetic text input in a fixture exercises editing
and persistence. Native composition, candidate selection and glyph fallback
require separate checks on the target platform.

## State and data flow

| Source file or module | Responsibility |
| --- | --- |
| [`main.rs`](../crates/gnsscope/src/main.rs) | Rune entry point and shared state. Resolves the next-run draft, active or latest run, selected history or queue entry, and snapshot cursor. |
| [`config.rs`](../crates/gnsscope/src/config.rs) | Draft validation, source metadata and receiver settings, and translation to a `gnss-core` configuration. |
| [`jobs.rs`](../crates/gnsscope/src/jobs.rs), [`receiver.rs`](../crates/gnsscope/src/receiver.rs), [`telemetry.rs`](../crates/gnsscope/src/telemetry.rs) | Run one job at a time on a background receiver thread. Feed samples to `StreamingPvtRunner`, collect display snapshots and receiver events, and deliver throttled live updates to Rune. |
| [`workbench.rs`](../crates/gnsscope/src/workbench.rs), [`workbench/`](../crates/gnsscope/src/workbench) | Compose the shell, run and configuration panels, timeline, and diagnostic views. Rune drawing renders domain plots and interaction overlays. |
| [`workspace.rs`](../crates/gnsscope/src/workspace.rs) | Pane state, navigation history, and the versioned workspace preference. |
| [`loss.rs`](../crates/gnsscope/src/loss.rs), [`research.rs`](../crates/gnsscope/src/research.rs), [`archive/research.rs`](../crates/gnsscope/src/archive/research.rs) | 失锁快照证据、标注与预设交互、独立行持久化。 |
| [`config_view/inspector.rs`](../crates/gnsscope/src/workbench/config_view/inspector.rs), [`diagnostics/inspector.rs`](../crates/gnsscope/src/workbench/diagnostics/inspector.rs) | Render right-sidebar tabs and diagnose the live or pinned snapshot context. Plot-specific readouts use acquisition and chart state. |
| [`observations/observation_history.rs`](../crates/gnsscope/src/workbench/observations/observation_history.rs), [`timeline/event_log.rs`](../crates/gnsscope/src/workbench/timeline/event_log.rs) | Derive observation availability and history plots, and group and filter saved events. |
| [`archive.rs`](../crates/gnsscope/src/archive.rs), [`preferences.rs`](../crates/gnsscope/src/preferences.rs), [`layout.rs`](../crates/gnsscope/src/layout.rs) | Store run summaries, completed snapshots, pending jobs, and interface preferences in SQLite. |
| [`updates.rs`](../crates/gnsscope/src/updates.rs), [`install.rs`](../crates/gnsscope/src/updates/install.rs), [`software.rs`](../crates/gnsscope/src/workbench/preferences_view/software.rs) | Check official stable releases, show progress, verify a package, then handle an authorized installation after Rune exits. |

The receiver owns the selected PVT solution. Timeline navigation, satellite focus,
plot scales and A/B cursors operate on snapshots and leave receiver outputs and
CSV values intact. The built-in simulated example is labeled separately from
recorded IQ and synthetic receiver inputs.

The library is `rune-runs.sqlite3` in the user's local application-data directory.
The [Chinese guide](../crates/gnsscope/README.md#解算任务库升级与备份) lists the platform paths and offline backup steps.
`GNSSCOPE_RUNE_LIBRARY` selects an explicit database path. The receiver worker
inserts a terminal record when a job completes, fails, or is cancelled. Completed
jobs carry a serialized `Run` snapshot for replay, and failed or cancelled jobs
carry summary information. For L5, the snapshot holds the last epoch and references
[segmented event and epoch files](adr/0003-sqlite-processing-run-library.md) written during processing.
For [backup and rollback](../GUIDE.md#back-up-and-roll-back), close all writers and save the database, any `-wal` and `-shm` files and every `<database>.l5-<id>/` tree together. Preserve the pre-upgrade and post-upgrade sets separately. Use a copy of the newer set to review records created after the upgrade. A process exit
before the terminal write leaves no replayable checkpoint for that active job.
Pending queue entries are stored separately as a preference. The library stores
source metadata and derived results, while the original IQ stays in its source file.

The archive enables SQLite WAL mode and uses a transaction to extend older Rune
schemas in place. Opening the library creates the annotation and preset tables
and the annotation index as needed, and adds a missing `settings` column. Stored
completed snapshots remain intact. Matrix data is an optional, versioned payload
within snapshot JSON. A missing, invalid or unmatched matrix leaves the stored
scan summary readable. See [ADR-0003](adr/0003-sqlite-processing-run-library.md).

Real and synthetic IQ runs retain up to 39 PCPS matrices. The budget covers one
first retained detection per GPS PRN, up to three miss grids, and up to four
additional detections from reacquisition searches, once per PRN in that category.
Each matrix holds up to 170,000 `f32` values across both axes and the power array.
When thinning the code-phase axis, retain all Doppler rows and the original bins
within two chips of the peak. A scan that cannot meet the budget keeps its summary.
These are per-run diagnostic limits. SQLite storage also includes other snapshots,
annotations, preferences and WAL overhead.

### Updates and exit

`interface.auto_update` controls the launch check and defaults to false. Manual
and enabled launch checks download a supported stable update, verify it and
schedule it for a safe quit. Old `auto_install` values are ignored. Switching
off launch checks stops only an update started at launch. Switching routes or
a failed settings write cancels the download and invalidates late callbacks.
The retained settings window receives worker callbacks even while hidden.
Headless runs skip automatic requests. Browser downloads appear only for
unsupported packages or recovery after an error.

`update_route` defaults to `GitHub`. Selecting `GhProxy` relays public requests
through `gh-proxy.com`. The [updater](../crates/gnsscope/src/updates.rs) derives
asset paths from the validated stable tag and platform. On API throttling it can
read the public `SHA256SUMS` file. Both routes require the same SHA-256 and
[local Sigstore checks](../crates/gnsscope/src/updates/provenance.rs) before
staging. The signed subject must bind this file name to this digest. Attestation
errors leave the installed copy untouched. Release notes always open on GitHub.

Both windows share one staged package. **Later** clears its install-on-quit flag.
Before installing, the workbench checks the active job and queue, comparison and
export workers, pending save dialogs, editors, playback, replay loading and library
errors. It checkpoints the current workspace. A failed check blocks an explicit
restart or skips installation on normal quit. The close and quit hooks take the
package at most once.
`rune::orderly_exit()` lets `try_run()` return before the installer takes over.
On Windows the installed app rechecks the package and passes its own directory
and `/GNSSCOPEUPDATE=1` to [Inno Setup](../packaging/windows/GNSScope.iss).
Setup waits up to ten seconds for write access to the old executable. It leaves
other sessions running and never requests a system restart. Only a successful
in-app update opens the new workbench automatically. Ordinary silent installs
leave it closed, and manual installs retain the launch checkbox.

Through 0.8.7 the updater passed no arguments. To recognize this first upgrade,
Setup checks the exact package name and temporary directory pattern, the registered
per-user version and the existing installation files. It then advances through
Setup with the previous options. The client still verifies the download and its
provenance before launch.
The [Windows release check](../scripts/check-windows-update.ps1) exercises both
forms of the handoff and checks the running executable and saved workspace.

An installer launch failure triggers a restart with a recovery notice and
**Official download** in Updates. See the [platform checks](validation/0.8.3/README.md#stable-updates)
and the [0.8.9 upgrade and recovery checks](validation/0.8.9/README.md#stable-app-and-recovery--正式版复验与回退).

### Opening a saved run

[`replay.rs`](../crates/gnsscope/src/replay.rs) can reuse the latest complete,
validated in-memory run. For other snapshots one background thread opens a
separate SQLite connection, reads the row, decodes the snapshot and checks signal
identity and matrix limits. The archive index and small preferences still load at
startup. Loading a saved run leaves the current analysis interactive. The history
row indicates progress. The status strip keeps Cancel or Retry reachable even
when the list is hidden or filtered. Escape dismisses editors and overlays first.

The worker keeps a single pending request and a single ready result. Every new
request has its own cancellation token, including a retry for the same record.
Only a matching token can change the visible run or report a failure. A pending
read yields between decoding steps. One SQLite query or one large object can
still finish after cancellation. Choosing **New analysis**, returning to the live run or
closing the window invalidates pending work. Receiver pause, cancellation and
queue transitions have their own state. A failed manual switch keeps the prior
view available for inspection and retry.

Each Overview pane caches the times, C/N₀ histories, ENU points and telemetry
availability of one completed run. Moving the cursor reuses those values.
The [Runs sidebar](../crates/gnsscope/src/workbench/archive_view/landmarks.rs)
also reuses the first occurrence of each key event for that run. The
[timeline](../crates/gnsscope/src/workbench/timeline/markers.rs) keeps one
interval of classified events and their counts. Changing the run, interval,
lock filter or language rebuilds the markers. Changing the plot width regroups
them on screen. Turning off event markers clears this cached interval. Neither
cache is saved in the workspace.

An active job has no completed run ID, so its preview is recomputed. L1 C/A
queues at most one progress callback and includes any intervening epochs in
the next delivery. On completion the receiver thread drops the old preview
after the UI swaps in the final snapshot. Time-ordered filled traces use two
triangles per interval to avoid triangulating a long polygon on every frame.

With `restore_run` enabled, the version 1 `analysis_workspace` preference stores
the completed run ID, layout, active pane, independent selections, event context
and shared time. Its optional measurement fields include the time reference,
per-pane chart and spectrum markers, pinned inspection, position reference and
acquisition selection. [`measurements.rs`](../crates/gnsscope/src/workbench/diagnostics/measurements.rs)
checks saved coordinates against available samples and grids. Missing fields
use defaults. Chart zoom, hover, transient menus, active jobs and navigation
stacks stay local to the session. Annotations keep their separate table.

Discrete navigation checkpoints the preference. If the receiver holds the SQLite
write lock, a run change keeps the latest checkpoint in memory. Completion or
session close retries the deferred write. Closing saves the current
completed workspace without replacing it with a pending selection. Startup
restores a paused view, clamps the cursor and tries other completed records if
the requested one is unavailable. Only the original ID receives the saved
measurements. Once all startup candidates fail, the built-in example is available
with a retry action. Completed rows and CSV values stay immutable.

## Verification

Use `cargo test --locked -p gnsscope` for workbench and receiver-adapter tests.
After `cargo build --release --locked`, run `python3 -B scripts/qa.py desktop`.
Add `--binary PATH` for a [packaged executable](macos-packaging.md). Each run
retains screenshots, element trees, scripts, private libraries and logs in a
fresh directory under `target/qa/`. The [QA guide](qa.md) lists the fixtures,
platform requirements and manual checks.

- `history` checks a [background job beside two panes](../scripts/check-replay-interaction.py),
  [L1 and CM replay](../scripts/check-signal-replay.py), [workspace changes](../scripts/check-u3-workspace.py)
  and exports. The last two use checkpointed copies of a frozen four-run library
  and compare the original rows after interaction. Use separate receiver runs
  to evaluate parameter changes.
- `l2c-full` processes an [isolated L2C copy](../scripts/check-l2c-pvt.py) without a
  navigation file. It checks playback with IQ offline, zero input, first-fix navigation,
  scrolling and cancellation. It compares the resulting CSV with fresh `l2c_pvt`
  output from the matching build, including sigma and negative controls.
- `l5`, `l5-healthy`, `l5-archive`, `l5-faults` and `upgrade` separate sky data,
  synthetic truth, long archives, failure handling and V01/V02 restarts.

[`benchmark-history.py`](../scripts/benchmark-history.py) accepts `--candidate`
and a new `--out` below `target/qa/`. It needs the frozen
second-round executable, two seed libraries and the LabSat 4 L1 file. It runs
one warmup and five alternating pairs across six scenarios. Use
[`replay-flamegraph.py`](../scripts/replay-flamegraph.py) to convert macOS
`sample` reports to per-thread SVGs. Sampling and timed runs are separate.

`GNSSCOPE_DESKTOP_TIMING=1` logs request, query, decode, validation, application
and first view construction. Frame CPU and view construction don't establish
input-to-display latency. [`presentation.rs`](../crates/gnsscope/src/presentation.rs)
correlates drawn frames with platform presentation times when
`GNSSCOPE_PRESENTATION_TIMING=1`. This mode excludes scripts. The separate
`script` value with `--window-script` on macOS measures the interval from a
history action handler to a presented loading indicator. Keep missing timestamps
and superseded requests out of the latency distribution and report their count.

[`benchmark-overview.py`](../scripts/benchmark-overview.py) compares two release
builds using private copies of a five-run library. Use `--legacy-baseline` for
a baseline with the old run tab strip. The benchmark checks the displayed
cursor, runs five alternating pairs per steady scenario, then exercises rapid
history requests across a receiver commit. Stack sampling and native-window
presentation are separate runs. See the [0.8.1 results](validation/0.8.1/README.md#overview-and-replay).

Use the [roadmap](roadmap.md) for interaction
and release gates and the [receiver audit](receiver-readiness-audit.md) for the
scope of recorded receiver evidence.

Check empty or older snapshots, interrupted traces, missing loop measurements,
trial-only raw loss, and recovery with and without an observed `Healthy` snapshot.
An isolated replay fixture checks UI and archive behavior. Receiver regressions
require their recorded IQ inputs, and some long cases require explicit selection.
Record missing datasets and skipped checks separately from successful checks.
