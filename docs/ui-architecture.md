# GNSScope UI Architecture

`gnsscope` is the Rune Signal Workbench at [`crates/gnsscope`](../crates/gnsscope/Cargo.toml).
It processes recorded GPS L1 C/A IQ through `gnss-core` and presents receiver results
for live inspection and archived replay. The desktop and storage choices are recorded
in [ADR-0006](adr/0006-rune-signal-workbench.md) and
[ADR-0003](adr/0003-sqlite-processing-run-library.md).

## Workbench

- **Runs** shows the current job, pending queue, and searchable library. New Analysis
  opens an editable draft. Pick or drop an IQ file, review the imported metadata and
  receiver settings, and start processing. When a job is active, a new request joins
  the queue. Waiting jobs can be reordered or removed.
- **Analysis** shows Overview, Signal, Acquisition, Tracking, Navigation,
  Observations, Position, and Compare for the selected run. The footer and Runs
  dock report active progress while an archived run is open. Compare shows
  Raw, Smoothed, and Kalman candidates when the selected snapshot contains them.
- **Right sidebar** defaults to Inspector when a run is opened for replay. Its
  Configuration tab shows the read-only settings snapshot. A new draft opens
  editable Configuration. Copy to draft seeds editable settings, while Run again
  uses saved settings for a new job. A fresh draft uses broadcast navigation by
  default and offers colocated RINEX discovery and RINEX environment lookup.
- **Timeline** provides a shared snapshot cursor, playback, stepping, zoom, a
  reference time, and event navigation. Manually moving the latest run's cursor
  exits live follow. Follow latest epoch returns to the newest snapshot. Within
  each pane, satellite focus links views that have data for that PRN. Tracking plots support
  hover, zoom, isolation, and A/B interval measurements. Observations export to CSV.
- **Acquisition** puts the heatmap, surface, and two perpendicular slices on the
  same recorded PCPS grid. Each scan has its own PRN, window start time, axes,
  linear power values, and peak indices. The plot pointer operates on recorded
  bins independently of the timeline cursor. The acquisition log still works for
  older snapshots that hold only the detection statistics.
- **Single-satellite tracking** opens from Tracking for an explicitly selected PRN.
  Four plots and a navigation band share the same time range. The workbench reads
  each point from that satellite's snapshot at its original sample time. Hover
  previews all five rows together. Seeking also moves the global replay cursor.
  Unconfirmed channels contribute no measurements or cached navigation details.
- **Settings** opens a separate Rune window for language, appearance, and startup
  preferences. `Palette` defaults to `Graphite` and also offers `ClassicBlue`
  (Classic blue). `Scheme` selects System, Light, or Dark independently of the
  palette. The default scheme is Dark, and the accent is a separate preference.

At widths below 1080 pt, Runs, Analysis, and the right sidebar switch as alternate
surfaces. On wider windows the two sidebars can be resized or hidden. Focus layout
temporarily hides the sidebars and restores their previous state when exited. The
minimum window size is 540 × 520 pt.

Split Analysis (`Cmd+\` on macOS, `Ctrl+\` on Windows/Linux) opens a second view
of the selected run. At 1000 pt or more of analysis width, both panes share the
body equally. At smaller widths the pane switcher keeps both pane states and
shows the active one. The pane heading activates its side, and each close button
keeps the other side. The split command closes the other side when invoked again.
Tabs and Commands act on the active pane. The Inspector follows the same pane,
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
analysis tab, satellite item, or event row opens its context menu. The menu is
anchored in window coordinates and constrained to the window bounds. It offers
opening a tab in either pane, single-satellite tracking, or locating an event
at the shared cursor. Escape or an outside click dismisses it.

## Replay diagnostics

- **Inspector** reads the selected run at the shared cursor and active pane’s PRN. The pin
  stores the snapshot index and optional PRN for inspection while playback or pane
  selection changes. Each missing tracking metric keeps its current readout empty.
  Its last valid value, when present, appears on a separate row with the elapsed
  milliseconds since that sample. Acquisition scan and A/B sections read the
  active plot state and continue to update while the epoch context is pinned.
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
  an explicit missing state for snapshots without saved FFT data.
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

Use the spacing constants in `workbench.rs` for new controls. Align content at
12 pt from the edge, keep related controls 4 pt apart, and use 8 pt between
related rows and 16 pt between groups. Apply the inset once per section. Charts
share the section background, with grid lines and axes marking their data bounds.
Small controls use a 4 pt radius. The satellite picker floats above the plots and
keeps its own rounded boundary. Opening it must leave the data coordinates fixed.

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

The receiver owns the selected PVT solution. Timeline navigation, satellite focus,
plot scales and A/B cursors operate on snapshots and leave receiver outputs and
CSV values intact. The built-in simulated example is labeled separately from
recorded IQ and synthetic receiver inputs.

The library is `rune-runs.sqlite3` in the user's local application-data directory.
The [Chinese guide](../crates/gnsscope/README.md#解算任务库升级与备份) lists the platform paths and offline backup steps.
`GNSSCOPE_RUNE_LIBRARY` selects an explicit database path. The receiver worker
inserts a terminal record when a job completes, fails, or is cancelled. Completed
jobs carry a serialized `Run` snapshot for replay, and failed or cancelled jobs
carry summary information. Live snapshots are held in memory. A process exit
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

With `restore_run` enabled, the `analysis_workspace` preference stores version 1,
the completed run ID, and its last location. Discrete navigation checkpoints the
location, and close or quit captures the final playback cursor. The workbench
reopens paused and clamps the saved epoch to the available snapshots. Older
libraries, invalid preferences and missing records fall back to the latest
completed run or the built-in example. The preference stores neither active job
state nor chart zoom, A/B markers, transient menus, or history stacks. These
writes affect only the preference row in SQLite.

## Verification

Use `cargo test --locked -p gnsscope` for workbench and receiver-adapter tests.
After `cargo build --release --locked`, run `python3 -B scripts/check-rune-workbench.py --binary target/release/gnsscope --output-dir target/workbench-review` to exercise the native interface directly. Choose a new or empty output directory for each run. It retains screenshots, element trees, interaction scripts, and isolated libraries even on failure. See the [macOS workflow](macos-packaging.md) for the packaged application.

Use the [roadmap](roadmap.md) for interaction
and release gates and the [receiver audit](receiver-readiness-audit.md) for the
scope of recorded receiver evidence.

Check empty or older snapshots, interrupted traces, missing loop measurements,
trial-only raw loss, and recovery with and without an observed `Healthy` snapshot.
An isolated replay fixture checks UI and archive behavior. Receiver regressions
require their recorded IQ inputs, and some long cases require explicit selection.
Record missing datasets and skipped checks separately from successful checks.
