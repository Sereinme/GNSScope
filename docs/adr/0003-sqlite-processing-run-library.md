# ADR-0003: SQLite processing run library

**Status:** Accepted

GNSScope uses SQLite for transactional writes, a local processing run library,
and schema evolution. The [Rune workbench](../ui-architecture.md) uses
`rune-runs.sqlite3` under the user's local application-data directory. The
library contains source metadata, settings, and derived results. IQ contents
stay in the source file.

Each terminal job inserts a new record. A completed record contains a replayable
JSON snapshot. L5 snapshots also require the sidecars below. Failed and cancelled records contain summary information. The
pending queue and interface settings are stored as preferences. Live snapshots
are held in memory until completion, so an active job has no durable checkpoint
to restore after interruption. Reprocessing inserts a new record and preserves
the completed snapshot.

The v0.6 development build adds an optional `acq_grids` field to snapshot
telemetry. Each entry holds one scan's frequency and code-phase coordinates,
linear correlation powers, peak indices, PRN, scan time, and simulation flag.
The workbench writes a length-checked, versioned binary payload as URL-safe
Base64 inside the existing JSON. It omits empty grid lists. Opening an earlier
record keeps its original summary and does not trigger a scan, read the IQ file
for a matrix, or rewrite the record. Reprocess the source in a new run to capture
new diagnostics.

## Segmented L5 replay in 0.8.0

The desktop writes events to `<database>.l5-<id>/` beside the SQLite file and
epoch detail to its `epochs/` subdirectory. Both streams use `records`, `offsets`
and a `complete` seal. After sealing, a transaction inserts the run with its last
epoch and binds the archive ID, both seal tags, source, settings and start time in
`l5_run_archives`. A crash can leave uncommitted files. They provide no resume
point and are not automatically cleaned up. Completed runs remain immutable.

The [reader](../../crates/gnss-core/src/l5/archive.rs) indexes publication time
in absolute file samples, by default every three seconds. A query returns
`(from, through]`. A frame belongs to the publication that exposed it even when
its first symbol falls in an earlier segment. The comparison UI converts its
inclusive elapsed-time interval to these bounds and retains a short final epoch.

V02 checks CRC-64/ECMA on the seal, segment index entries and records. Window
reads validate the touched segments before delivery. The `--verify` option
scans one entire stream, so check both directories separately. CRC detects
accidental corruption and provides no authentication. Older inline L1 C/A and
L2C snapshots stay inline. Reading history neither rewrites their contents nor
reconstructs missing detail. Missing or mismatched L5 files can prevent replay
even when the history row is visible.

V01 archives are read-only. Replay and experiment comparison display a notice,
and the CSV dialog warns of limited integrity checks. The [desktop reader](../../crates/gnsscope/src/l2c/indexed.rs)
checks structure and ownership, compares the last epoch with the SQLite snapshot
and checks shared fields against the event stream. A discrepancy in a shared
field such as `cn0_dbhz` can therefore be detected. A middle epoch's
`q5_coherence` exists only in the epoch stream. An equal-length change to a
valid value can pass both replay and CSV export because V01 has no payload
checksums. Even a successful `--verify` on each stream cannot establish the
original value. Use an independent copy to check it. Reprocessing the original
IQ creates a new run with payload checks and leaves the existing history intact.

Since 0.8.4, each new L5 epoch records the selected `l5_health_policy` and
the L1 and L5 flags from the same MT10 when known. Run settings omit the
strict default. The reader checks the policy against the saved settings,
SQLite tail and each requested epoch. The existing event stream retains the
raw CNAV bits. An older epoch without a policy is strict and retains its
original CSV schema. The reader never infers missing L1 flags. Changing the
policy requires a new run. Non-strict receiver presets with default quality
limits use version 5 so older builds reject unsupported policy choices.

From 0.8.5, a run that tightens a [CNAV quality limit](../ui-architecture.md#l2c-and-l5-receiver-settings)
stores all four limits together under `cnav_quality` in its settings. Absence
means the historical defaults. No existing row or L5 stream needs rewriting.
Presets with custom limits use version 6 for L2C and strict L5, or version 7
for either research policy. The reader rejects missing limits and inconsistent
policy choices, including version 7 presets without an explicit research policy.

Close all writers before upgrading and again before rolling back. Each time,
copy the database, any `-wal` and `-shm` files and every `<database>.l5-<id>/`
tree, including `epochs/`, to a separate directory. Preserve names and keep IQ
separately. Restore each set into its own empty working directory. Point
`GNSSCOPE_RUNE_LIBRARY` at the restored pre-upgrade database for the old app
and at the saved 0.8.0 library's working copy for newer runs. Preserve both
histories. See the [rollback steps](../../GUIDE.md#back-up-and-roll-back).

To exercise the index without IQ, use a fresh directory from the
repository root. These commands generate synthetic publications, verify the
stream and read the interval (2900, 3100] ms across a segment boundary.

```sh
cargo run --release --locked -p gnss-core --example l5_replay -- l5events --synthetic 10
cargo run --release --locked -p gnss-core --example l5_replay -- l5events --verify
cargo run --release --locked -p gnss-core --example l5_replay -- l5events 2900 3100
```

## CNAV clocks and saved settings in 0.8.7

The L5 writer keeps V02 at 30.69 Msps with 200 ms publications. Any other
file rate or publication interval uses V03, including a different rate with
the same sample step. The `GNSL5V03` seal has 64 bytes. The first 40 follow
the V02 layout. Little-endian u64 fields at offsets 40, 48 and 56 hold the
sample step, file rate in Hz and CRC-64/ECMA over the preceding 56 bytes.
Record and index formats stay unchanged. The reader checks both streams
against the snapshot clock and seal tags. All regular publications land on
integer steps from sample zero. Only the last interval may be shorter.
Segments cover `(3k, 3k + 3]` seconds even when a step crosses a boundary.

The inline L2C snapshot and L5 tail omit default `rate_hz` and `output_ms`.
Enabled filters or measured taps carry an epoch marker even before a lock
or fix. Replay never synthesizes candidates or taps. `cnav_tuning` and
`cnav_admission` distinguish the active options from earlier L1 fields that
the CNAV receivers ignored. [Preset versions](../ui-architecture.md#l2c-and-l5-receiver-settings)
protect older readers. B1I and L1C store their own inline component snapshots.
For rollback, open a separate copy of the pre-upgrade library in the old app.

## B1I and L1C settings in 0.8.8

Version 17 presets and new B1I and L1C runs store `component_tuning` alongside
the common receiver settings. Version 12 presets and earlier component runs
lack this marker. When opening them, the reader applies the saved retry interval
to cold scans and restores the receiver defaults for previously unused fields.
It resolves a copy for display or reprocessing and leaves the stored row intact.

The inline snapshot uses the original file's sample clock. Each complete epoch
spans `sample_rate_hz / 1000 × pvt_output_rate_ms` samples. The final epoch can
be shorter. An optional `profile` on a locked component contains the normalized
correlation magnitudes measured for that component. The reader checks the tap
count against the saved grid and leaves absent measurements empty. Export adds
the profile columns only for runs that enabled sampling.

## L1 C/A week sources in 0.8.8

`gps_week_rollover_reference` keeps its version 18 meaning for a manually
entered week. The optional `recording_time` in a run stores a chosen date,
the UTC or UTC lock time found in the recording's INI, or an INI conflict.
When both fields are absent the run has no explicit rollover reference.
Only the chosen date travels with a version 19 preset. Auto presets keep
the earlier format and resolve metadata for the selected file.

The saved position carries the full or truncated week, any conflict flag
and the clock-corrected time. A matching RINEX file used solely to identify
the week is recorded separately from navigation fallback in `NavGlobal`.
Replay uses the saved values even if the original files have moved. Copying
to a draft binds the current INI again and leaves the completed run unchanged.

## Removing a processing run in 0.8.2

The user can explicitly delete one terminal processing run. The [deletion
transaction](../../crates/gnsscope/src/archive/deletion.rs) checks the selected
identity, removes that run's annotations, details, project override, L5 binding
and snapshot, and records the highest deleted ID in `run_id_floor`. Future
inserts allocate above both this value and the highest remaining row ID. This
also works for existing `INTEGER PRIMARY KEY` libraries without rebuilding the
snapshot table. An old workspace or comparison cannot silently select a new
run with the deleted ID. Projects and recording-level assignments survive.

For a completed L5 run, the reader must establish unique ownership and check
both streams' metadata and final epoch before the transaction can commit.
Missing files, ambiguous ownership or a failed check leave the record in place.
After commit the application removes only the six known stream files and empty
directories. It refuses symlinks and preserves unrelated files in those
directories. A failed file removal reports the path. An interruption after
commit can leave unreferenced files. SQLite may reuse free pages inside the
database, so the file size may stay the same.
