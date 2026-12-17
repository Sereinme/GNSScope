# GNSScope Roadmap

Updated 2026-12-17

## Release sequence

[v0.6.0](releases/v0.6.0.md) brings synchronized satellite diagnostics, acquisition
surfaces and experiment review to the [v0.5.0](releases/v0.5.0.md) workbench.
The workspace contains the
Rune desktop app `gnsscope` at `crates/gnsscope`, the receiver library `gnss-core`,
and the GPS L1 C/A code tables in `gnss-data`. Run `cargo run --locked` or
`cargo build --release --locked` from the repository root. See the
[workbench architecture](ui-architecture.md) and [receiver audit](receiver-readiness-audit.md).

| Target | What the user should be able to do | Status |
| --- | --- | --- |
| v0.5.0 | Inspect tracking samples with a crosshair, zoom around a point or interval, isolate satellite traces, measure between two snapshots, adjust the vertical scale and expand the plot or focus the workbench. Distinguish the first trial from the first confirmed lock. | Released |
| v0.6.0 | Inspect synchronized single-satellite tracking and navigation, review raw loss evidence, view recorded PCPS grids, and revisit completed runs with split analysis, named workspace presets and annotations. | [0.6.0 release notes](releases/v0.6.0.md) |
| v0.7.0 | Organize runs into projects and tabs. Compare tracks on a map against independent static or dynamic truth and compute deeper statistics across multiple runs. | Planned |
| v0.8.0 | Configure diagnostic charts and add spectrum waterfall and Peak Hold. Export selected data in research formats, publication-sized figures in PNG, SVG or PDF, and experiment reports. | Planned |
| v0.9.0 | Process long captures in segments and extend the receiver to GPS L1C, GPS L2C, GPS L5 and BeiDou B1I. Profile performance on recorded signals. | Planned |
| v1.0.0 | Reproduce real-data results on supported platforms and verify history compatibility, interaction consistency and performance. | Planned |

## Current baseline

- M0–M2 are implemented for recorded GPS L1 C/A IQ files. The bounded single-pass
  receiver covers Int8/Int16 IQ input, PCPS acquisition, deterministic parallel
  tracking, navigation-message decoding, observables, continuous PVT,
  velocity/time output, channel admission, and reacquisition.
- The workbench provides editable receiver drafts, a processing queue,
  cooperative cancellation, completed-run replay, linked diagnostics, and
  observations CSV export.
- The CTTC and LabSat receiver evidence covers incomplete final tracking epochs,
  forced channel loss/recovery, and exact serial/parallel equality for the complete
  CTTC PVT stream. Run the existing dataset-dependent regressions when changing
  receiver behavior. A default test run alone gives only partial coverage.
- Production uses concrete GPS L1 C/A types. The accepted
  [signal trait design](adr/0002-signal-trait-abstraction.md) remains deferred.

## 1. Extend and verify the analysis workbench

Prioritize the analysis work in release order. Keep the editable draft, the active
processing run, and the selected run independent. Preserve completed run snapshots,
receiver-selected PVT outputs, and epoch and PRN linking as diagnostics grow.

- Keep sample times explicit, break traces at missing or unconfirmed samples, count
  only valid samples in interval statistics, and leave unavailable values blank.
- Check the Run landmarks and timeline against saved events. Confirm that trial
  channels may report C/N₀ and raw `LOSS` before lock. Confirm that a loss landmark
  requires prior same-PRN lock evidence, that reacquisition search and redetection
  precede confirmed recovery, and that unreadable or missing data stays explicit.
- Replay a saved run in both languages and themes at the minimum window size, around
  the 1080 pt layout boundary, and in a wide window. Verify compact navigation,
  keyboard access, restored sidebar widths after focus, units, and readable status cues.
- Check draft validation, queue ordering and cancellation, live follow, no-fix and
  failed runs, and reopening a completed snapshot after restart. Check plot hover
  without moving playback, zoom, satellite isolation, and returning to the full
  range. Recompute A/B endpoints and statistics from saved values for runs with gaps,
  empty intervals, reversed selections, and both ends of the capture.
- Before publishing, run formatting, workspace tests, strict Clippy, the Rune smoke
  checks and packaging checks for supported platforms. For receiver changes, compare
  identical recordings and settings, including absolute sample indices, discrete
  events, PVT outputs, and replay compatibility. Use local, ignored IQ recordings,
  and publish only selected media with private paths and location details removed.

### Recorded v0.6.0 development evidence

A local LabSat 4 GPS L1 C/A replay retained 36 PCPS grids for 32 PRNs. Removing
the optional grid field reproduced the previous snapshot JSON byte for byte
across 1,346 epochs. Direct time-domain correlations at the peak, neighbors and
outlying bins of G31 and G28 matched the stored linear powers at all 18 checked
points, with a maximum relative error below 5.6e-8. Both recorded grids have
81 Doppler rows and 2,064 retained code-phase columns. MATLAB R2025b reconstructed
the same peaks from the exported CSV files at 298.0 chips / +1,000 Hz and
243.6 chips / −500 Hz, respectively. A simulated G16 export was checked separately.
The earlier peak-only record remained readable without reprocessing.

For 0.6.0, a library created by the published 0.5.0 arm64 binary retained its
run and interface preferences on upgrade. The 109.662 s LabSat 4 replay produced
1,346 snapshots and 43,072 observation rows. All 414 recorded LOSS events in
that run followed tracking trials, with no confirmed lock interruption. The
CTTC regression used the 100 s IQ file, its NMEA reference and the GPS broadcast
ephemerides for 2013-094. Serial and parallel results agreed. The 31 s forced
reacquisition test restored all three channels. The separate 130.5 s 2023
LabSat capture was unavailable. Tests that return early without it give no
coverage of that recording. Offscreen input checks do not exercise platform
IME candidate windows or physical display scaling.

### Workbench follow-up

Everything in the planned rows remains outside the 0.6.0 delivery. Keep the
version order above. v0.7.0 extends the current two-run, exact elapsed-time
comparison to project and multi-run workflows. Distinguish relative scatter from
accuracy against independent truth, including a time-aligned dynamic reference.
v0.8.0 extends the existing charts and CSV export with configurable plots,
spectrum history, research exports and reproducible reports.

Free docking and multiple analysis windows are later workbench architecture work.
Evaluate a `gnss-app` application-layer boundary as the workflow and window model
grow. Record its responsibilities before introducing a crate or changing the
workspace build. Keep the existing desktop binary and receiver libraries as the
0.6.0 workspace.

### Recorded v0.5.0 validation

The English and Chinese measurement figures use the built-in simulation. The two
valid G16 samples are 1.3 s apart. The loss and reacquisition events are 1.2 s apart.
On the local LabSat 4 GPS L1 C/A recording, the v0.4.0 tag build and the local
v0.5.0 build produced byte-identical settings and 1,346 snapshots. Replay checks
covered the first lock, an unconfirmed sample between two valid G16 readings,
empty intervals, and reversed cursors. The older CTTC and LabSat captures were
unavailable for that comparison. [Release notes](releases/v0.5.0.md)

## 2. Add multi-system and multi-frequency signal processing

This is the next receiver priority after the workbench architecture is stable. The
target set includes GPS L1C, GPS L2C, GPS L5, and BeiDou B1I while retaining GPS
L1 C/A without regression.

### 2.1 Define and prove the signal-processing seam

- Revisit [ADR-0002](adr/0002-signal-trait-abstraction.md) before implementation.
  Use GPS L1 C/A as the compatibility adapter and one new signal as a second real
  adapter to prove the interface. Select it based on available IQ data, reference
  implementations, and independently checkable navigation content.
- Model constellation, signal, space vehicle, RF frequency, code/data/pilot components,
  modulation, primary and secondary codes, symbol cadence, navigation-message family,
  and time system explicitly.
- Keep signal-specific acquisition, tracking, synchronization, and navigation decoding
  behind a small interface consumed by channel scheduling and the streaming runner.
- Preserve absolute sample indices, per-channel NCO continuity, bounded memory, serial
  PVT epoch advancement, and deterministic merge order. Expand channel identity to a
  stable constellation/signal/space-vehicle identity.

### 2.2 Generalize shared receiver data and persistence

- Carry signal identity through acquisition results, tracking outputs, channel health,
  navigation records, observables, PVT diagnostics, UI events, SQLite persistence, and
  historical replay.
- Make tracking cadence and coherent/non-coherent integration signal-defined.
- Extend navigation storage for GPS CNAV/CNAV-2 and BeiDou D1/D2 records, health,
  clock models, and time-system conversion.
- Extend observables and PVT inputs for multiple frequencies and constellations,
  including explicit inter-system clock terms and signal biases where required.
- Migrate existing Rune databases and processing-run snapshots while preserving
  stored GPS L1 C/A history.

### 2.3 Implement signal adapters

Use IS-GPS-200, IS-GPS-705, IS-GPS-800, and BDS-SIS-ICD-B1I as normative sources.
Use reference receiver code for comparative evidence.

- GPS L1 C/A compatibility adapter over the proven production path.
- GPS L1C data/pilot structure, ranging codes, overlay codes, acquisition,
  tracking, and CNAV-2 decoding.
- GPS L2C CM/CL handling and CNAV decoding.
- GPS L5 I5/Q5 components, secondary-code synchronization, and CNAV decoding.
- BeiDou B1I constellation-specific PRNs, D1/D2 navigation messages, BDT time,
  ephemeris/clock records, and observables.

### 2.4 Expose signal selection and diagnostics in the app

- Add constellation/signal selection to the next-run draft and persist it in the run
  snapshot.
- Label channels, plots, events, navigation records, and PVT contributors with stable
  constellation and signal identities.
- Present signal-specific settings only when behaviorally active.
- Allow mixed-signal and mixed-constellation diagnostics with read-only completed runs.

### 2.5 Verify each signal by receiver stage

Track the highest independently verified stage for every signal:

1. Code and waveform structure.
2. Acquisition.
3. Tracking and symbol/secondary-code synchronization.
4. Navigation-message decoding with parity/CRC and time checks.
5. Observables.
6. Contribution to a PVT solution.
7. Serial/parallel and chunk-boundary regression on recorded or independently generated
   IQ.

Acceptance requires preserved GPS L1 C/A real-data results, documented datasets
and stage-specific evidence for each new signal, and demonstrated acquisition,
tracking, navigation decoding, observables, and PVT contribution for complete
support. Mixed processing must preserve deterministic ordering and bounded
streaming, and every contributing signal and constellation must be identifiable
in the workbench and persisted history.

## 3. Deferred accuracy and scenario coverage

Keep existing quality gates and resume this campaign once the workbench and
signal-processing interfaces are stable.

- Dynamic/high-rate PVT, rapid Doppler changes, shortened output epochs, and velocity
  recovery.
- A satellite that is absent at startup, becomes detectable later, decodes fresh
  navigation data, and joins PVT without restarting the run.
- Independent position/velocity/time truth comparisons across additional front ends and
  datasets.
- Long captures across ephemeris changes, GPS/BeiDou time boundaries, week rollovers,
  and leap-second conversion boundaries.
- Broader real-data coverage of repeated loss and reacquisition.

Set per-dataset convergence, accuracy, continuity, and runtime acceptance criteria.
Identify the affected acquisition, tracking, navigation, observables, or PVT stage
for each failure.

## 4. Deferred performance optimization

- Keep the existing CTTC, LabSat, acquisition, and tracking benchmarks as regression
  budgets.
- Measure runtime and peak memory when UI or signal changes materially affect them.
- Preserve the portable scalar/FMA implementation unless a measured alternative
  improves production-shaped workloads without changing receiver results.
- Re-profile once at least two signal adapters share the receiver interface, then
  target measured multi-signal bottlenecks.

## Longer-term capabilities

- Live SDR input, real-time deadlines, and dropped-sample recovery are longer-term
  receiver work after the recorded-signal path and its regression gates mature.
- Carrier-phase positioning, ambiguity resolution, and RTK/PPP workflows.
- Additional GPS, BeiDou, Galileo, GLONASS, or regional signals beyond the Priority 2
  target set.
- Optional Accelerate, GPU, or Metal acquisition/tracking backends.
- Automatic absolute-week anchoring for raw IQ-only captures without RINEX or a
  configured reference week.
