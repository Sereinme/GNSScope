# GNSScope UI Architecture

`gnsscope` is the Rune Signal Workbench at [`spikes/rune`](../spikes/rune/Cargo.toml).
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
- **Configuration** edits a draft and displays a read-only settings snapshot for
  queued, active, and archived jobs. Copy to draft seeds editable settings, while
  Run again uses the selected run's saved settings for a new job. A fresh draft
  defaults to broadcast navigation from the recording. Colocated RINEX discovery
  and RINEX environment lookup can be enabled in the draft.
- **Timeline** provides a shared snapshot cursor, playback, stepping, zoom, a
  reference time, and event navigation. Manually moving the latest run's cursor
  exits live follow. Follow latest epoch returns to the newest snapshot. Selected
  satellite identity links views that have data for that PRN. Tracking plots support
  hover, zoom, isolation, and A/B interval measurements. Observations export to CSV.
- **Settings** opens a separate Rune window for interface preferences, including
  language, theme, accent, and startup behavior.

At widths below 1080 pt, Runs, Analysis, and Configuration switch as alternate
surfaces. On wider windows the two sidebars can be resized or hidden. Focus layout
temporarily hides the sidebars and restores their previous state when exited. The
minimum window size is 540 × 520 pt.

## State and data flow

| Source file or module | Responsibility |
| --- | --- |
| [`main.rs`](../spikes/rune/src/main.rs) | Rune entry point and shared state. Resolves the next-run draft, active or latest run, selected history or queue entry, and snapshot cursor. |
| [`config.rs`](../spikes/rune/src/config.rs) | Draft validation, source metadata and receiver settings, and translation to a `gnss-core` configuration. |
| [`jobs.rs`](../spikes/rune/src/jobs.rs), [`receiver.rs`](../spikes/rune/src/receiver.rs), [`telemetry.rs`](../spikes/rune/src/telemetry.rs) | Run one job at a time on a background receiver thread. Feed samples to `StreamingPvtRunner`, collect display snapshots and receiver events, and deliver throttled live updates to Rune. |
| [`workbench.rs`](../spikes/rune/src/workbench.rs), [`workbench/`](../spikes/rune/src/workbench) | Compose the shell, run and configuration panels, timeline, and diagnostic views. Rune drawing renders domain plots and interaction overlays. |
| [`archive.rs`](../spikes/rune/src/archive.rs), [`preferences.rs`](../spikes/rune/src/preferences.rs), [`layout.rs`](../spikes/rune/src/layout.rs) | Store run summaries, completed snapshots, pending jobs, and interface preferences in SQLite. |

The receiver owns the selected PVT solution. Timeline navigation, satellite focus,
plot scales and A/B cursors operate on snapshots and leave receiver outputs and
CSV values intact. The built-in simulated example is labeled separately from
recorded IQ and synthetic receiver inputs.

The library is `rune-runs.sqlite3` in the user's local application-data directory.
`GNSSCOPE_RUNE_LIBRARY` selects an explicit database path. The receiver worker
inserts a terminal record when a job completes, fails, or is cancelled. Completed
jobs carry a serialized `Run` snapshot for replay, and failed or cancelled jobs
carry summary information. Live snapshots are held in memory. A process exit
before the terminal write leaves no replayable checkpoint for that active job.
Pending queue entries are stored separately as a preference. The library stores
source metadata and derived results, while the original IQ stays in its source file.

## Verification

Use `cargo test --locked -p gnsscope` for workbench and receiver-adapter tests.
The [macOS workflow](macos-packaging.md) documents the Rune rendering smoke check,
which uses disposable libraries. Use the [roadmap](roadmap.md) for interaction
and release gates and the [receiver audit](receiver-readiness-audit.md) for the
scope of recorded receiver evidence.
