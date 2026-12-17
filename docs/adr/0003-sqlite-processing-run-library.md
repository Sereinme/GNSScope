# ADR-0003: SQLite processing run library

**Status:** Accepted

GNSScope uses SQLite for transactional writes, a local processing run library,
and schema evolution. The [Rune workbench](../ui-architecture.md) uses
`rune-runs.sqlite3` under the user's local application-data directory. The
library contains source metadata, settings, and derived results. IQ contents
stay in the source file.

Each terminal job inserts a new record. A completed record contains a replayable
JSON snapshot. Failed and cancelled records contain summary information. The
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
