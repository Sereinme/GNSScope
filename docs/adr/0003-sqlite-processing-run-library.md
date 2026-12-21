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
in absolute complex samples, by default every three seconds. A query returns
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

V01 remains readable with structural, ownership and consistency checks but
lacks payload checksums. Without an independent copy, an equal-length change to
a middle record may go undetected. Replay and export never rewrite a completed
record, and history cannot be repaired in place. To create checksum-protected
V02 detail, process the original IQ in a new run.

Close all writers before backup. Copy the SQLite file, any `-wal` and `-shm`
files and every matching `.l5-<id>/` tree together. Keep names intact when
restoring and point `GNSSCOPE_RUNE_LIBRARY` at the copied database. Store IQ
separately. To exercise the index without IQ, use a fresh directory from the
repository root. These commands generate synthetic publications, verify the
stream and read the interval (2900, 3100] ms across a segment boundary.

```sh
cargo run --release --locked -p gnss-core --example l5_replay -- l5events --synthetic 10
cargo run --release --locked -p gnss-core --example l5_replay -- l5events --verify
cargo run --release --locked -p gnss-core --example l5_replay -- l5events 2900 3100
```
