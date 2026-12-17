# ADR-0006 — Rune Signal Workbench

**Status** Accepted

GNSScope builds one desktop binary, `gnsscope`, from `crates/gnsscope`. Rune provides
the application and window lifecycle, layout, input controls, file dialogs, and
canvas drawing. Use the workspace lockfile and keep the workspace patches aligned
with the Rune revision selected by the desktop package.

GNSScope owns the composition of Runs, Analysis, Configuration, and the timeline,
as well as the workbench palette, measurement typography, and domain charts.
Use units, readable text, and status cues beyond color alone. Keep plot navigation
and measurement state in the workbench. `gnss-core` owns acquisition, tracking,
navigation-message decoding, and the receiver's PVT selection.

The application keeps the editable draft, the active receiver job, and the
selected run independent. Completed snapshots are read-only. Reprocessing creates
a new run. The [SQLite decision](0003-sqlite-processing-run-library.md) describes
the archival and restart behavior. The [workbench architecture](../ui-architecture.md)
describes the implemented modules and validation entry points.
