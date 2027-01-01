# ADR 0007 · An independent Blood receiver and desktop

Accepted for `rewrite/blood`. The branch starts at `81ad7af`. The [Rust receiver](../../crates/gnss-core/) and [Rune desktop](../../crates/gnsscope/) remain the reference implementation for this comparison. The stable release workflow stays on its existing path.

## Decision

Build a standalone executable from [eight Blood packages](../../blood/workspace.blood). Its [entry point](../../blood/desktop/main.blood) installs the system and task providers. Only desktop operations install window, panel and drop providers. The same receiver, archive reader and figure writers serve batch and interactive use. A receiver run has one input clock and one signal family. Live RF input and joint positioning are outside this design.

```mermaid
flowchart LR
  iq[Recording or simulation] --> receiver
  radio --> navigation
  radio --> receiver
  navigation --> receiver
  receiver -->|Epoch| library
  rune[Closed Rune history] --> history
  history -->|Explicit copy| library
  library -->|Checked epochs| analysis
  analysis --> paper
  library -->|Index and current epoch| desktop
  analysis -->|Preview and channel samples| desktop
  paper --> files[Figures and tables]
  desktop -->|Commands| workers[Bounded worker queues]
  workers -->|Process samples| receiver
  workers -->|Read checked blocks| library
  workers --> history
  workers --> paper
```

The arrows describe data and commands. Package manifests declare the compile-time dependencies and host capabilities. No Rust library or Rune runtime is loaded by the Blood executable. The small [platform adapters](../../blood/desktop/native/) handle AppKit, OLE, X11 and GTK integration. Blood owns window state, layout, charts, input handling and rendering commands.

Three constraints shaped the split. First, a receiver comparison needs independent implementations on the same input. Linking `gnss-core` into the new desktop would have left the signal algorithms and their costs unchanged. The only Rust adapter is a separate [benchmark process](../../scripts/blood_reference.rs). Second, a long run may outlive the selected view. Giving the queue ownership of processing lets a person edit a draft, replay another recording and return to the live cursor. Third, reproducing a result must work after the recording goes offline. A checked epoch is therefore the boundary shared by history import, the desktop, the batch exporter and experiment calculations.

| Package | Responsibility | Key boundary |
| --- | --- | --- |
| [radio](../../blood/radio/) | Spreading codes, waveforms, FFT plans, acquisition, correlators | A `Key` identifies the component and PRN. Lags use the recording's sample clock at the receiver boundary. |
| [navigation](../../blood/navigation/) | Bit and frame decoding, orbital propagation, time systems, corrections and estimation | Computation on values. No input file, database or window handles. |
| [receiver](../../blood/receiver/) | File inspection, IQ conversion, acquisition scheduling, tracking loops, admission and PVT | `Stream.advance` consumes a bounded block and may publish one `Epoch`. |
| [library](../../blood/library/) | Queue transactions, compressed records, index, recovery, deletion and export | A run owns its settings and results. Reprocessing allocates a new ID. |
| [history](../../blood/history/) | Rune snapshots, L5 sidecars and versioned presets | Reads the source. An explicit import creates a new Blood run with source identity. |
| [analysis](../../blood/analysis/) | Time alignment, reference matching, statistics, reports, verification | Compares completed runs using recorded provenance and the requested time origin. |
| [paper](../../blood/paper/) | Diagnostic plots, experiment figures and series export | A single selection drives SVG, vector PDF, PNG, CSV and JSON. |
| [desktop](../../blood/desktop/) | Workbench, CLI, preferences and worker coordination | `Desk` separates the editable draft, active worker and selected replay. |

## Sampling and navigation

[ADR 0001](0001-streaming-pipeline.md) and [ADR 0002](0002-signal-trait-abstraction.md) supply the streaming and signal-identity invariants. [The stream](../../blood/receiver/stream.blood) keeps absolute sample indices. Only `[base, sample)` is live. A retained suffix can serve both a channel whose integration spans the next read and a search awaiting more samples. The next deadline is the earlier of a publication and a required search window. A loss can introduce another search inside the same block. The scheduler drains eligible decisions in time order before publication.

Acquisition shares input transforms for the fractional Doppler offsets. Integer frequency shifts rotate the spectrum. A 128 MiB limit applies to the spectral cache. Overflow rows are regenerated from retained samples, so the limit does not change the search grid. The [double-precision FFT](../../blood/radio/fft.blood) handles native grids with coprime axes and other lengths with mixed radices or Bluestein. Peak decisions use all lags even when the display grid is reduced or disabled.

Two high-rate inputs use different representations within that bounded window. At zero IF, [L2C](../../blood/receiver/l2c.blood) with a dwell of at least 40 ms can form both CM and CL slots by subtracting cumulative sums. The reader decodes signed pairs directly into double-precision sums, rebases the retained overlap at each read and recovers individual samples for the last millisecond of IQ diagnostics. Shorter dwells, CM preview and measured profiles retain the original samples.

[L5](../../blood/receiver/l5_search.blood) stores each signed integer pair exactly in two binary32 values and widens them before arithmetic. In a receiver run, Q5 acquisition shares the same input spectra across 32 PRNs. A selection limits the diagnostic grids and tracking candidates. Unselected satellites still contribute to the interference check, including when a single weak satellite needs reacquisition.

Each satellite owns its carrier, code, lock segment and decoder state. Workers process satellites independently. The two L1C components stay together so pilot guidance can apply only to the same satellite. The coordinator merges rows by PRN and orders events, frames and symbols by sample time for positioning. The PVT filter advances serially. A partial final interval can carry a previous tracking reading. Its IQ statistics use only the new samples, and `pvt_due` distinguishes a tracking snapshot from a failed solution attempt.

The single-channel `GPS-L2CM` diagnostic uses the same CM loop as `GPS-L2C` with CL and navigation disabled. Its default 20 ms publication interval matches the nominal code period. The [channel](../../blood/receiver/channel.blood) preserves decision order. Its refined code origin can precede the acquisition peak. A failed trial leaves the next segment number available until a lock is confirmed. The publication clock, prompt origin and exclusive end of the input used for a decision remain independently observable.

| Input | Tracking and navigation | Admission rule |
| --- | --- | --- |
| GPS L1 C/A | DLL/PLL, bit synchronization, LNAV word parity, optional RINEX | Check time, health, ephemeris and individual measurement quality. Optional integer-millisecond corrections keep the original transmit time. |
| GPS L1C | L1CD/L1CP, overlay alignment, CNAV-2, LDPC and CRC | Check satellite ID, time and inter-signal bias. At most one range per PRN. |
| GPS L2C | Alternating CM/CL slots, pilot phase search, CNAV | Confirm the CL segment over consecutive windows. CM preview supplies tracking diagnostics only. |
| GPS L5 | Q5/I5, NH20/NH10 checks, CNAV and independent weak-signal confirmation | Keep MT10 health bits, selected policy, qualification and use separate. Default to `strict`. Both other policies mark the run for offline research. |
| BeiDou B1I | D1/D2, BCH correction, broadcast orbit and BeiDou time | Check message type, clock consistency, health and accuracy before a stand-alone solution. |

The solver counts distinct satellites and distinguishes available ranges from the residuals of satellites actually used. It supports weighted least squares with Givens rotations, satellite exclusion, Hatch smoothing and Kalman estimates. A held historical fix retains its age. It contributes no additional solution to a comparison.

L1 C/A has two independent uses for [RINEX navigation](../../blood/receiver/assistance.blood). An automatic date can come from one matching issue near the recording. A separate fallback catalog can supply ephemerides until broadcast ones become available. The position path cannot consult date-only orbits for measurement formation. The archive records the provenance of both choices. This lets the time regression change the week source while comparing all non-time fields byte for byte.

## Persistence and recovery

The [library design](0003-sqlite-processing-run-library.md) keeps the run as the unit of history. Blood has its own `blood-runs.sqlite3` file, schema and write lock. The controller commits queue changes and preferences to SQLite. A receiver worker owns the recording and two files under `<database>.run-<id>/`. It appends an independently compressed epoch to `records`, writes offsets, sizes, CRC32 and display fields to `index`, then sends the new marks to the controller. Startup under the exclusive lock changes stale `Running` and `Importing` entries to `Interrupted`. An interrupted import cannot serve as a complete replay.

The [CLI](../../blood/desktop/commands.blood) checks the receiver settings before opening a queue, including a full job loaded from JSON. Portable presets and job files must preserve the field set emitted by the corresponding writer. This input check leaves the decoder for historical database rows and index headers unchanged. The [library](../../blood/library/schema.blood) distinguishes queue management from inspection. Both hold the same lock to prevent removal during a read. Verification, replay, screenshots, figures, comparisons and exports check the existing schema through a read-only connection and skip startup recovery. `--jobs` opens the queue as a controller and performs recovery.

The [receiver worker](../../blood/library/worker.blood) flushes both files and verifies the complete index against the run summary before reporting success. The controller joins the final batch to the live timeline. It checks the previous count, byte offsets, sample order and final sample before updating the event and satellite histories. The window can keep its current cursor and pinned selection throughout completion. A reader joining a live run checks the checksum and byte length of exactly the announced prefix, even if the writer has already appended more epochs.

The index header binds a run ID, start time and configuration. `Store.replay` validates the index and enables random access. `--verify` also checks every compressed record against its mark. A V1 index and missing optional V2 columns are rebuilt in memory with the original fields checked. An explicit invalid value cannot opt into a compatibility path. The replay retains an index proportional to the number of publications. Sequential export verifies one epoch at a time. Neither path retains the input recording in memory.

Rune sources must be closed and checkpointed. The importer checks L5 event and epoch streams, ownership, length and final snapshot. V01 predates payload checksums. V02 and V03 include CRC-64/ECMA checks. Rune's six-channel fixture encodes a missing C/N₀ with a JSON `null` and an event `NaN`. Only a checksummed intermediate epoch with that explicit pair permits this exception. Lock state and a measured zero Doppler survive the gap. A missing field, a contradictory value or a mismatch at the final snapshot fails verification. Other unavailable quantities remain absent. In particular, a magnitude cannot recover a signed in-phase sample. Imported records identify their origin in subsequent exports.

The [CM importer](../../blood/history/cm.blood) reconciles lifetime counters with independently retained tails of 32,768 prompts and 4,096 events. It preserves the original peak and accepts a first prompt within Rune's three-sample refinement radius. Rune's `Reacquired` records a candidate. A later `Locked` event and a matching locked snapshot confirm recovery. An event older than all retained prompts cannot use a newer reading as evidence. A completed search with no candidate can carry an explicit `empty_cm` history marker, a bound header and an empty record file. Every measurement count must be zero. The result can be inspected, exported and deleted but supplies no time cursor or experiment data. Other completed archives require at least one epoch.

Projects, labels, favorites and annotations live in preferences. A project can cover a recording, with an explicit override per run. Removing the last run for a recording clears its project link. Deletion checks archive ownership, updates durable references and retires the ID. Monotonic IDs prevent an old analysis, report or drawing cache from naming a different run after deletion.

## Interaction and reproducibility

The [workbench model](../../blood/desktop/model.blood) preserves the linked views described in [ADR 0006](0006-rune-signal-workbench.md). Both panes share the selected epoch. Each pane has its own page, satellite, channel visibility, table sorting and horizontal position, acquisition selection and spectrum controls. Hover can preview another time without seeking. Chart coordinates use recorded sample times. Missing measurements and tracking segment changes break paths. The sky plot uses one geometry calculation for marker placement, label avoidance and pointer hits.

The [overview](../../blood/desktop/overview.blood) reports qualification and actual use at the cursor. A previous solution carries its age and supplies no current quality statistics. New multi-channel runs show one C/N₀ trace per table row. An absent `levels` field in a saved pane continues to select the overlay. CM imports keep the measurements available in the source. The interface numbers epochs from one. Checkpoints, CLI options and the archive retain zero-based indices.

The [search index](../../blood/desktop/scan_history.blood) covers acquisition batches through the shared cursor. A selected PRN filters that prefix in reverse order. The first lookup reads each necessary batch and retains its PRN bitmap, since a search can exist without a saved matrix. Each pane keeps its displayed batch, and its saved offset still counts all batches. Drawing navigation buttons consults only the index. An unread batch stays eligible until checked. Figures and grid readings use the displayed search time, while the replay cursor remains at the selected epoch. A combined change of time, page and satellite adds a single history entry. Repeating the current selection preserves forward history.

The [empty-library preview](../../blood/desktop/preview.blood) holds 120 simulated publications in memory. It uses the same sample clock and inspection paths as a saved run. Its reserved negative ID cannot be queued, annotated, exported or added to an experiment. Saving the example starts a fresh, identifiable simulation through the receiver queue. Closing the preview leaves no replay checkpoint or run directory.

The [settings window](../../blood/desktop/preferences.blood) shares preferences with the main window. It exposes general, replay and build information, including a system appearance option. Only explicit actions open the branch guide or change log. A [keyboard group](../../blood/desktop/keyboard.blood) has a single Tab stop. Arrow keys move focus, and Enter or Space commits the selection. The [calendar](../../blood/desktop/calendar.blood) and text field use the same Gregorian date conversion and Sunday GPS week boundary. Changing the recording invalidates automatic file time.

An [event index](../../blood/desktop/event_index.blood) consumes the original event list in order, followed by the channel snapshot for that publication. The pair `(epoch, slot)` identifies an event even when two losses share a sample and PRN. L1CD and L1CP maintain independent lock histories. A Rune `REACQ` label can describe a search or a detected peak. Only a subsequent healthy snapshot can establish the next lock. A second loss ends the search for evidence on the previous interval. The event list, timeline and `--incidents` use the same index. Timeline markers are binned separately from the sampled lock count so a short outage stays visible in a long replay.

The [window controller](../../blood/desktop/window.blood) runs four workers for receiving, exporting, reading replay data and inspecting recordings. All channels have bounded capacity. Each submitted recording check carries a request number so that switching drafts invalidates stale results even if the path is unchanged. On exit, the controller signals cancellation, closes the channels and joins the workers before releasing the library lock or removing a pending import.

An [index request](../../blood/desktop/open_replay.blood) carries a sequence number, the selected run and its saved location. The replay worker verifies the index, builds the event and signal histories and restores the cursor and inspector before transferring ownership to the window. The controller buffers any later notifications for that run and joins them once. A replacement request cancels the old read. A reply must match both the sequence and run ID, even after switching A → B → A. Automatic recovery can try another complete run. An explicit selection reports a failure in place and offers a retry. Closing mid-read never saves the temporary empty cursor.

The [replay worker](../../blood/desktop/spectra.blood) gives a new index priority and otherwise alternates between spectrum history and [channel history](../../blood/desktop/channel_history.blood) with at most one request in flight. A history request carries the run ID and only the record offsets and verification fields it needs. The spectrum cache covers up to 128 publications in batches of 16. Each tracking pane requests blocks of 32 publications for one component, starting at the cursor. The block distinguishes a pending read from a verified gap. A live run appends the missing suffix. A reply for an old run, component or offset cannot overwrite the current samples. The UI can inspect a completed run while another runs.

The window caches [trace geometry](../../blood/desktop/traces.blood) for at most ten plots and 131,072 triangles between draws. The key includes the run, visible interval, sample rate, chart type, dimensions, selection, visibility, scale and appearance. A separate [timeline cache](../../blood/desktop/timeline.blood) keeps time buckets with extrema, missing samples and event counts. A new publication extending the visible interval invalidates the corresponding entry. Cursor values, annotations, hover and measurements use the underlying marks on every draw. This trades bounded memory for faster interaction on long recordings.

Both the desktop and publication code derive early, prompt and late magnitudes, complex prompt samples and signal quality metrics from the [same channel readings](../../blood/analysis/arm_history.blood). Viewing an unconfirmed channel requires an explicit action in that pane. It never grants measurement eligibility. SQM needs confirmed lock, and signed terms require signed samples. L2C stores the delay profile on CM even when a user inspects CL history. L5 exposes Q5 correlators and labels the 1 ms delay profile separately from the 20 ms arms.

Saved layouts carry their source run. Loading one for a different recording discards sample selections, measurements, per-plot axis limits and raw channel state. A checkpoint checks each saved epoch and FFT bin in its own domain and resolves event and matrix indices against the actual archive. Experiment and figure jobs take a snapshot of their selection. Publication writes and syncs a sibling temporary file, then links it to a new destination. A collision or a filesystem without hard-link support fails the export without replacing the existing file.

A [pinned run](../../blood/desktop/run_pin.blood) captures the published sample times, settings and eight instantaneous quantities. Appending new data cannot move that baseline. Elapsed times must match exactly across sampling rates. Gaps stay unpaired. An experiment keeps file-relative and GPS time separate. L5 comparisons require elapsed time and permit only static truth. They disable cross-run position pairing. Recalculation resolves run identity, verifies digests of compressed records and reference points, and compares the regenerated HTML byte for byte. Keep the underlying library and any external trajectory alongside the report.

## Consequences

The two executables can be built and tested independently, at the cost of maintaining two implementations during the evaluation. Blood packages and the compiler are locked. Updating the compiler, window layer or a numerical kernel calls for the [branch checks](../blood/validation.md) before comparing results. The CLI benchmark separates receiver work from archive and UI cost. Different search, decoding and estimation decisions can change time to first fix even with identical input bytes and worker counts.
