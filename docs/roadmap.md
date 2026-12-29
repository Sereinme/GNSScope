# GNSScope Roadmap

Updated 2026-12-29 · [中文任务、依赖与验收指标](roadmap.zh-CN.md) · [Run QA](qa.md) · [0.8.9 release checks](validation/0.8.9/README.md)

> Since 2026-12-21, [GitHub Issues](https://github.com/Sereinme/GNSScope/issues?q=is%3Aissue%20label%3Aroadmap) tracks work, owners, priorities and completion. The dated notes below preserve the original rationale and acceptance criteria. See [Milestones](https://github.com/Sereinme/GNSScope/milestones) for phase scope.
>
> [0.5.0](https://github.com/Sereinme/GNSScope/milestone/1?closed=1) · [0.6.0](https://github.com/Sereinme/GNSScope/milestone/2?closed=1) · [0.7.x](https://github.com/Sereinme/GNSScope/milestone/3) · [0.8.x](https://github.com/Sereinme/GNSScope/milestone/4) · [0.9.x](https://github.com/Sereinme/GNSScope/milestone/5) · [1.0.0](https://github.com/Sereinme/GNSScope/milestone/6) · [Deferred validation](https://github.com/Sereinme/GNSScope/milestone/7) · [Longer term](https://github.com/Sereinme/GNSScope/milestone/8)
>
> Historical evidence · [M0](https://github.com/Sereinme/GNSScope/milestone/9?closed=1) · [M1](https://github.com/Sereinme/GNSScope/milestone/10?closed=1) · [M2](https://github.com/Sereinme/GNSScope/milestone/11?closed=1)

## Release sequence

[v0.8.9](releases/v0.8.9.md#english) processes one signal family per run.
Choose GPS L1 C/A, L1C, L2C, L5 or BeiDou B1I. L5 defaults to Strict.
The [L1 C/A checks](validation/0.8.7/tracking.md) cover measured correlation
peaks, Δ ratio and C/N₀ continuity through weak tracking. Missing samples
and loss of lock interrupt the trace.

The workspace contains the
Rune desktop app `gnsscope` at `crates/gnsscope`, the receiver library `gnss-core`,
and the GPS L1 C/A code tables in `gnss-data`. Run `cargo run --locked` or
`cargo build --release --locked` from the repository root. See the
[workbench architecture](ui-architecture.md) and [receiver audit](receiver-readiness-audit.md).

| Target | What the user should be able to do | Status |
| --- | --- | --- |
| v0.5.0 | Inspect tracking samples with a crosshair, zoom around a point or interval, isolate satellite traces, measure between two snapshots, adjust the vertical scale and expand the plot or focus the workbench. Distinguish the first trial from the first confirmed lock. | Released |
| v0.6.0 | Inspect synchronized single-satellite tracking and navigation, review raw loss evidence, view recorded PCPS grids, and revisit completed runs with split analysis, named workspace presets and annotations. | [0.6.0 release notes](releases/v0.6.0.md) |
| v0.7.0 | Process L2C independently, organize recordings and tabs, compare up to eight runs with independent truth, and export diagnostic figures with data and settings. | [0.7.0 release notes](releases/v0.7.0.md) |
| v0.8.x | Process GPS L5 independently, inspect why an epoch has no fix, compare three bands by elapsed time, export reproducible reports and check for stable updates. Healthy recorded L5 positioning and common-clock comparison remain open. | [0.8.0](releases/v0.8.0.md) · [0.8.1](releases/v0.8.1.md) · [0.8.2](releases/v0.8.2.md) · [0.8.3](releases/v0.8.3.md) · [0.8.4](releases/v0.8.4.md#english) · [0.8.5](releases/v0.8.5.md#english) · [0.8.6](releases/v0.8.6.md#english) |
| v0.8.7 | Configure L2C and L5 acquisition, tracking and positioning. Process BeiDou B1I and GPS L1C separately from recorded IQ. | [0.8.7 release notes](releases/v0.8.7.md#english) · [Scope #308](https://github.com/Sereinme/GNSScope/issues/308) |
| v0.8.8 | Configure all five signal families in the same layout, read UTC for dated fixes and update installed Windows copies in place. | [0.8.8 release notes](releases/v0.8.8.md#english) · [Configuration and timing](validation/0.8.8/configuration.md) |
| v0.8.9 | Start a new analysis, resume a draft in the same window, switch recordings during file checks and read all columns in a narrow view. | [0.8.9 release notes](releases/v0.8.9.md#english) · [Cross-platform review](validation/0.8.9/review/README.md) |
| v0.9.x | Compute positions directly from RINEX observations and broadcast ephemerides in a dedicated workflow. Validate synchronized inputs, dual-frequency and mixed solutions, observation provenance and bounded processing on long recordings. | [OBS + NAV](https://github.com/Sereinme/GNSScope/issues/283) · [Workbench](https://github.com/Sereinme/GNSScope/issues/284) |
| v1.0.0 | Reproduce real-data results on supported platforms and verify history compatibility, interaction consistency and performance. | Planned |

### 0.8.9 receiver checks

The [release report](validation/0.8.9/README.md) covers all five signal families, four build targets, upgrades, rollback and outstanding data needs. Use the [public checksums](validation/0.8.9/README.md#public-checksums--正式包校验值) for the six downloads.

For GPS L1 C/A, the receiver can resolve the ten-bit week using a matching recording timestamp or broadcast ephemeris. If those are unavailable, enter an approximate recording date or a full reference week. [Recording comparisons](validation/0.8.8/configuration.md#定位历元与-utc) show how conflicting sources affect the UTC display. B1I and L1C now support real IF, Int16 LE and separate acquisition, tracking and positioning settings.

The [L2C and L5 controls](../GUIDE.md#configure-the-l2c-and-l5-receivers) cover file layout, rate, IF, acquisition, tracking, measured correlation taps, positioning, filtering and independent execution switches. Both receivers keep their 20 ms loop clocks and publish every 20–3000 ms. L5 defaults to Strict. [Regression checks](validation/0.8.7/cnav.md) compare recordings, presets, archives, exports and prior releases. [External CNAV assistance](https://github.com/Sereinme/GNSScope/issues/323) and positioning from OBS and NAV alone are separate 0.9.x items.

The [workbench](validation/0.8.7/workbench.md) processes one signal family per run. [B1I](validation/0.8.7/b1i.md) produced 99 fixes in Shanghai with IGSO and GEO satellites and 184 in Finland with IGSO and MEO satellites. Synthetic IQ covers the BDT week rollover. [GPS L1C](validation/0.8.7/l1c.md) has independent CNAV-2 vectors and moving-receiver IQ fixes. The [G28 sky recording](validation/0.8.7/components.md) verifies L1CD and L1CP tracking alongside L1 C/A and pilot overlay synchronization. Its constant data sign precludes a CNAV-2 fix.

The [FGI Skydel simulation](validation/0.8.7/skydel.md) provides a separate L1C check. All 72 CNAV-2 frames agreed with the FGI-GSRx reference. The broadcast prediction time followed transmission, so the receiver withheld all ranges even though every satellite reported healthy L1C.

### GPS L1 C/A spoofing detection and observation isolation

This longer-term work has no target release. The data provider confirmed that a 300 s simulated recording contains spoofed signals. In one run, the receiver lost its fix at 109 s when three more satellites entered the solution. The Raw WLS pseudorange residual RMS was 33.95 km with all eight satellites and 7.19 m with the original five at the same epoch. The comparison shows a conflict between observations. Identifying the affected signals and the onset of spoofing requires independent evidence.

Use the v0.8.4 [paired LabSat 4 inputs](validation/0.8.4/labsat4.md) and [clean dynamic cold starts](validation/0.8.4/l1-dynamic.md) as false-alarm controls. These regressions closed [#172](https://github.com/Sereinme/GNSScope/issues/172) and [#171](https://github.com/Sereinme/GNSScope/issues/171). The mixed simulation still needs independent labels.

1. **Reference data ([#170](https://github.com/Sereinme/GNSScope/issues/170)).** Establish independent labels by signal component and time interval. Include clean motion, late satellite admission, reacquisition and multipath. Leave unverified intervals unlabelled.
2. **Detection and replay ([#173](https://github.com/Sereinme/GNSScope/issues/173)).** Show the timing, pseudorange and Doppler evidence behind each alert, including epochs without a fix. Preserve the selected PVT solution. Measure missed detections, false alarms, alert latency and the fraction of unclassified intervals on held-out scenarios.
3. **Isolation and recovery ([#174](https://github.com/Sereinme/GNSScope/issues/174)).** Evaluate changes to PVT admission separately. Withhold a fix when the receiver cannot distinguish competing groups reliably. Verify false fixes, exclusions of healthy observations and recovery time against independent references.

### GPS L5 validation

[v0.8.0](releases/v0.8.0.md) introduced standalone GPS L5 runs. [v0.8.1](releases/v0.8.1.md) checks the Q5 pilot code and signal strength before confirming lock. The [workbench steps](../GUIDE.md#inspect-gps-l5-and-compare-three-bands) use separate runs. [ADR-0002](adr/0002-signal-trait-abstraction.md) defines component identity and timing.

- **Sky recording, strict default.** The 59.962557 s LabSat 4 recording yielded nine CRC-valid I5 frames each from G03, G10, G25, G26, G28 and G32. All 2,700 G28 bits matched an independent reference. All 12 MT10s reported healthy L1 and unhealthy L5. Of 1,800 channel rows, 798 awaited MT10 and 1,002 were rejected from 26.8 s onward. Diagnostic code times remained available. There were no qualified ranges or fixes.
- **Research-only positioning.** On the same IQ, [Research and L1 reference](validation/0.8.4/l5.md#health-policies--健康检查策略) each yielded 1,002 ranges and 167 consecutive five-satellite position and velocity solutions from 26.8 s. G10 remained below the 5° elevation mask. Both policies preserved the unhealthy L5 flags. This short recording has no independent antenna truth.
- **Deferred validation.** As of 2026-12-25, GPS.gov lists [L5 as pre-operational](https://www.gps.gov/new-civil-signals) and [its CNAV health flag as unhealthy](https://www.gps.gov/civil-navigation-cnav-message). [Issue #33](https://github.com/Sereinme/GNSScope/issues/33) has no assigned release. Resume with 5–15 minutes of L5 sky IQ, overlapping healthy broadcasts and valid ephemerides for at least four satellites, plus independent per-satellite observations, timing and antenna truth. None of the public candidates checked met these requirements.
- **Five-minute synthetic run.** The [per-satellite comparison](validation/0.8.4/l5.md) checks code time, signed Doppler, ranges and PVT use against transmitter predictions. All 1,405 eligible epochs had six-satellite position and velocity fixes. The full recording contains 1,500 epochs including startup.
- **Synthetic IQ.** The six-satellite static (36 s) and moving (90 s) cases first fixed at 19.2 s and solved 85/85 and 115/115 eligible epochs respectively, with zero false fixes. The moving case crossed a GPS week boundary. An MT10 health fault left three qualified ranges from 31.2 s until recovery at 55.2 s. An MT11 CRC fault led to expired ephemerides and no fixes from 61.2 s until recovery at 85.2 s. Position RMS was 0.231 m static and 0.242 m moving. These values apply only to the synthetic cases without added noise or multipath.
- **Comparison.** The LabSat 4 L2C and L5 files have a roughly 165 s gap. Each file starts at its own zero. With L5, elapsed time is the only comparison mode. There is no absolute GPS alignment, cross-run L5 position pairing or joint fix. Independent static truth can evaluate individual fixes. Windows include both endpoints and the final short epoch. G28 has 300 L5 publications overall and 11 from 3 to 5 s. PRN selection filters channel statistics. Missing statistics and differences are `null` in JSON and blank in CSV. A measured zero stays `0`. Without a recorded PVT attempt, fix count and rate are unavailable. Window queries leave L5 full-run fix totals unset.
- **Replay and archives.** [Indexed replay](adr/0003-sqlite-processing-run-library.md) passed full-content, exact-window and split-window checks on 30 min and 2 h of synthetic publications. These checks cover archive I/O only. [0.8.1 comparison exports](validation/0.8.1/README.md#research-exports) scan the selected epochs and limit dense figure geometry by output resolution. V02 archives check CRC-64. V01 replay and comparison show a read-only notice. CSV export warns of limited checks. V01 checks structure, ownership, the SQLite tail and fields shared with events. Without payload checksums, an equal-length change to an intermediate `q5_coherence` value can pass through replay and export undetected. Reprocess the original IQ in a new run for V02 detail. Preserve both libraries when [rolling back](../GUIDE.md#back-up-and-roll-back).
- **Acquisition statistics (#34).** The [2,481 synthetic IQ trials](validation/l5-pfa.md) distinguish PCPS peaks above the nomination threshold from confirmed locks. In the 200 ms noise-only trials, 5/16, 6/16 and 7/16 streams had at least one candidate at uniform noise half-widths of 8, 32 and 64 respectively. Each group had 0/16 false locks (0/48 overall). The upper end of the exact two-sided 95% interval is 20.6% per group. Two blank inputs triggered no searches and are counted separately. Version 0.8.0 briefly locked an absent PRN in 2/451 signal-bearing streams and retained lock through 200 ms in 3/8 incorrect NH10 controls. The [0.8.1 repeat](validation/0.8.1/receiver.md#q5-admission) preserved all PCPS results and produced zero locks in 14,688 absent-PRN searches and eight incorrect NH10 controls.
- **Integration length.** An [independent paired experiment](validation/l5-integration.md) compared 6, 12 and 18 ms using 1 ms coherent blocks. At the production setting of 12 ms, 18/32 noise-only streams produced a candidate and 0/32 produced a false lock. Both studies assess synthetic acquisition only and give no estimate of false PVT fixes. False-alarm rates on real RF and sustained throughput and memory use on long over-the-air recordings remain unverified.
- **L5 reacquisition (#35).** The [receiver](../crates/gnss-core/src/l5.rs) can skip redundant reference searches after strong-signal cancellation. Only the same-frequency G19 reacquisition case improved consistently. On identical synthetic IQ with four threads, `2e0258c` took less time than `7dae48c` in all six pairs. The median paired reduction was 22.43%. Across all 28 cases, elapsed time rose 2.31% when timed in batches and fell 2.39% when paired by case. The LabSat 4 capture had no loss of lock. These tests establish no general throughput or field reacquisition gain.

**Other 0.8.0 checks**

- **L1 C/A performance.** The 0.8.0 development build and v0.6.0 ran on the same machine with four threads. Both desktop builds were warmed once. Five alternating release pairs reported whole-file time reductions of at least 35.13% for the 109.662 s LabSat 4 L1 recording and at least 31.17% for the 100 s CTTC recording. Peak RSS changed by +0.059% and −0.62%. All 24 snapshots were byte-identical.
- GPS L1 C/A **I only** tests used generated samples and real-IF data derived from interleaved IQ. Independent I-only recordings remain unverified. Use the recorded rate and a nonzero IF with separate signal and mirror bands. The Doppler search warning cannot establish the actual bandwidth. At zero IF or `|IF| = sample rate / 2`, the Doppler sign is ambiguous. L1 C/A accepts windows from 1 ms through durations above 180 s and stops at the requested duration or EOF. The 0.8.7 L2C and L5 positioning paths also accept real IF. The CM diagnostic still needs full interleaved `Int8` I/Q.
- The Linux DEB installs the launcher and icons. Wayland associates the window through `io.gnsscope.desktop`. The [installation guide](../GUIDE.md#run-the-workbench) covers the tarball.
- The [U4 export check](../scripts/check-u4-export.py) reads the expected version from `crates/gnsscope/Cargo.toml` or accepts `--expect-version 0.7.0` for a matching historical binary. An invalid, missing or mismatched version in any of the five exports fails the check.

#### Reproduce the L5 results

Run from the repository root with fresh output names. Both IQ files together require about 7.74 GB. The [navigation example](../crates/gnss-core/examples/l5_navigation.rs) writes `File_L5.dat` and `validation/{truth,ranges}.csv` per case. The [archive check](qa.md#replay-and-upgrades) tests current sources on macOS with cached Cargo dependencies, Git, rustfmt, Clippy, `time -l` and `sandbox-exec`. It generates a V01 fixture by default. The [short replay example](adr/0003-sqlite-processing-run-library.md) needs only Cargo and its dependencies.

```sh
python3 -B scripts/qa.py l5-archive
cargo test --locked -p gnss-core --test l5_navigation
cargo run --release --locked -p gnss-core --example l5_navigation -- static target/qa/l5static
cargo run --release --locked -p gnss-core --example l5_navigation -- dynamic target/qa/l5moving
```

For a native desktop session, run the [workbench check](../scripts/check-l5-workbench.py) with Python 3.9+ after generating the static case. It uses an isolated library. `--healthy` checks fixes and replay and skips the recording comparison. The default profile requires the complete LabSat 4 L5 and L2C captures. `--l1-iq` adds the third band. The [research profiles](validation/0.8.4/l5.md#reproduction--复现) use `--policy research` or `--policy l1_reference` on the L5 file alone. Independent G28 checks require `--reference` with `Q5_28.csv` and `I5_cnav.csv`.

```sh
cargo build --release --locked -p gnsscope
python3 -B scripts/qa.py l5-healthy --healthy-iq target/qa/l5static/File_L5.dat --truth target/qa/l5static/validation/truth.csv
```

### Where to start

Use the [Chinese task breakdown](roadmap.zh-CN.md) for dependencies, risks and test cases.
Next, gather independently surveyed L2C recordings, acquire a long L5 capture with healthy broadcasts, complete ephemerides and independent truth, and obtain common-clock recordings for multi-frequency comparison. Verify bounded memory on long recordings. Keep the 0.7.0 project, replay and figure checks in the regression suite.
The targets below are proposals relative to a repeatable v0.6.0 baseline.

| Priority | Task | Dependency and expected result |
| --- | --- | --- |
| P0 | U1 and U2 · Interactive diagnostics | Use B1 to locate slow frames. Target a frame CPU p95 of at most 12 ms with no frame above 100 ms in five scripted runs. Reach synchronized comparison in three actions from a selected event. |
| P0 | PERF1 and PERF2 · Tracking and acquisition | After B1, reduce median time per tracked channel-ms and per L1 C/A scan by 15% each. Bound temporary power storage before full L2C searches. |
| P0 | S1 and S2 · Signal identity | Establish reference data, then adapt L1 C/A without changing receiver outputs or rewriting old snapshots. Carry signal identity and time across processing, storage, replay and export. |
| P0 | S3 · First signal preview | After S1, S2 and PERF2, prove acquisition, continuous tracking and reacquisition on independently confirmed L2C CM. Use L5 Q5 if only L5 can be confirmed. |
| P1 | U3 · Project comparison | Use U2 and the S2 identity convention to compare three or more runs. |
| P0 | PERF3, S4 and S5 · File processing and GPS | Combine measured optimizations to cut median LabSat 4 file time by 20%. Verify L2C and L5 navigation, observables and PVT contributions separately. |
| P1 | U4 and PERF4 · Research and replay | Use stable signal identities for multi-frequency diagnostics and exports. Compare 30-minute and two-hour archives with constant channel and viewport budgets. |
| P0 | S6, S7 and S8 · Additional signals and aligned inputs | Validate L1C and B1I separately. Require timing and bias evidence before dual-frequency or GPS/BeiDou fusion. |
| P1 / P2 | U5 and PERF5 · Follow-up | Trace every observation used by a mixed solution. Evaluate hardware acceleration only after profiling at least two verified signals. |

### Research figures in 0.7.0

[Plot export](ui-architecture.md#research-figures) covers recorded FFT snapshots, peak hold, correlator magnitudes and experiment plots. GPS alignment requires a verified common time interval. Independent recordings can still be inspected by elapsed time.

### Sixth development pass · projects and experiment comparison

The [project workspace](ui-architecture.md#projects-and-experiment-comparison) separates editable metadata from completed records. Opening another run keeps a tab with the previous view and cursor. Compare still pairs two runs at equal elapsed time. Experiment comparison adds interval statistics, setting differences and a local east–north trajectory overlay. It can align samples by elapsed time or GPS time. Evaluating absolute errors requires an independent ECEF reference.

### Fifth development pass · L2C observables and reference checks

The LabSat 4 recording retained the 43.2 s first fix and all 334 consecutive eight-satellite fixes. Pseudorange residual RMS fell from 5.492 m to 1.650 m. The [solver](../crates/gnss-core/src/pvt/solver.rs) screens observations with the previous calibration and applies the [CM variance model](../crates/gnss-core/src/pvt/solver/l2c_weights.rs) to intact, healthy sets with sufficient redundancy. It evaluates diagnostics at the final position and clock. Rune displays the actual standard deviation as `σρ (m)` and exports `sigma_m`. Older records retain their original columns.

On four simulated IQ recordings of the same trajectory, 3D position RMS fell from 4.886–5.313 m to 0.706–1.246 m. Most of the gain came from code tracking. With tracking fixed, the new weights reduced leave-one-satellite-out prediction RMS on recorded IQ from 2.792 m to 2.661 m. A separate set of randomized observation-level tests improved under mixed errors but showed a small increase in aggregate nominal 3D RMS from 8.188 to 8.223 m. Further work should cover more propagation environments and large errors under faults.

The [tracker](../crates/gnss-core/src/l2cm/multi/channel.rs) combines early and late CM and CL correlations after pilot confirmation. It transfers the measured delay from the integration midpoint to the leading edge. `cn0_dbhz` represents CM power averaged over the full symbol. The [timing audit](../scripts/l2c_reference_timing.py) retains the original reference and checks the half-window correction against independent code slopes and Doppler. The [bias audit](../scripts/l2c_bias_audit.py) verifies TGD and ISC from raw MT30 bits. The [pilot audit](../scripts/l2c_pilot_check.py) checks accumulated CL cycles against independent correlations. Counter errors are detectable. An instantaneous integer-cycle rotation of the physical signal remains unobservable.

[TEX-CUP antenna validation](validation/0.8.4/l2c-truth.md) matched all 934 standalone L2C fixes in 1,500 epochs to independent GPS-timed position and velocity. The parked and driving intervals had 3D position RMS of 9.802 m and 6.318 m respectively. The [truth comparison](../scripts/l2c_accuracy.py) reports outages, gaps and coverage for each quantity. The LabSat 4 recording still lacks surveyed truth. [Simulated moving-receiver IQ](../scripts/l2c_synthetic.py) covers two signal power levels separately.

### Fourth development pass · standalone GPS L2C

S4 moves ahead of the project workspace. The [independent signal check](../scripts/s4_reference.py)
recovers eight CRC-validated CNAV messages from each of eight satellites.
Four satellites finish transmitting the first usable set of MT10, MT11 and MT30
by 43.066 s into the recording. All eight do so by 43.077 s. Decoder latency
and the receiver’s observation schedule affect the first position fix.

With L2C IQ alone, the [Rust receiver](../crates/gnss-core/examples/l2c_pvt.rs)
produced its first fix at 43.2 s. From that point to the end of the file,
all 334 epochs used eight distinct satellites. The first 215 epochs had no fix. The [independent comparison](../scripts/s4_reference_compare.py)
checks time, orbit, code and velocity against a separate implementation on the
same IQ. Absolute accuracy still requires an independent surveyed reference.
The [desktop regression](../scripts/check-l2c-pvt.py) checks exports on restart
with the input offline and repeats the procedure with zero IQ.

### Third development pass · U1 and U2

[History replay](ui-architecture.md#opening-a-saved-run) now reads and validates
archived snapshots on a cancellable worker. A newer request supersedes the
previous one. The current view stays available on failure. Startup restores
independent selections and measurements for each pane. The latest validated
in-memory result remains available for immediate replay.

On an Apple M5 Pro, five alternating pairs against the second development build
reduced the median of maximum frame times from 184.301 to 27.514 ms for ordinary
switches and from 183.555 to 26.310 ms for rapid switches. Static P95 fell 3.77%
and playback P95 rose 4.54%. One background run reached 259.620 ms during a run
that included a display wake. Five further consecutive runs with an active display
had a worst P95 of 5.909 ms and a maximum of 32.275 ms. The original outlier
remains unexplained. A scripted macOS window produced Metal presentation times.
The physical input target and other desktop platforms remain open. Reproduce the
checks with the [history benchmark](../scripts/benchmark-history.py) and the
[concurrent review scenarios](../scripts/check-replay-interaction.py).

### First development checks after 0.6.0

- Run the [receiver benchmark](../scripts/benchmark-receiver.py) with the two
  reference recordings. Compare serial, acquisition-only, tracking-only and
  combined execution within one build. Keep receiver time separate from the
  desktop commit and replay measurements.
- The [Rune checks](../scripts/check-rune-workbench.py) accept `--u2-only` for
  the event-to-comparison scenario. The simulated G16 gap and G31 measurements
  share a cursor. A fresh `--output-dir` preserves the evidence.
- The [independent IQ checks](../scripts/s1_replay.sh) found G28 CNAV messages
  in both recordings. The decoded transmit-time intervals are disjoint by about
  165 seconds. Use these recordings separately. Joint positioning needs new
  synchronized inputs. The first pass used only GPS L1 C/A for PVT.
- The [tracking comparison](../scripts/benchmark-tracking-perf1.py) and
  [acquisition comparison](../scripts/perf2.py) use a local frozen copy of
  the first development pass and matching real IQ. Compare time per active
  channel-ms separately from scan time. The 20 ms memory limit covers temporary
  power buffers only.
- The [L2C CM example](../crates/gnss-core/examples/l2cm_preview.rs) reads
  signed interleaved Int8 I/Q at 10.23 Msps and zero IF. Run
  `cargo run --locked --release -p gnss-core --example l2cm_preview -- data/labsat4/File_L2C.dat 28`
  to emit diagnostic epochs. The [recording tests](../crates/gnss-core/tests/l2cm_real.rs)
  check forced outages, trial failures and confirmation times against the independent G28 reference.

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
- [ADR-0002](adr/0002-signal-trait-abstraction.md) defines signal keys and
  timing. Existing L1 C/A records use a compatibility adapter. `GPS-L2CM`
  retains the single-satellite preview. `GPS-L2C` runs the multi-satellite
  [CM and CL tracker](../crates/gnss-core/src/l2cm/multi.rs),
  [CNAV decoder](../crates/gnss-core/src/nav/cnav.rs) and
  [standalone PVT](../crates/gnss-core/src/l2c.rs). The [L5 receiver](../crates/gnss-core/src/l5.rs)
  uses Q5 ranging and I5 CNAV in a separate run. All three positioning paths accept I-only
  real-sample input. Input layout does not change the signal identity. Mixed
  PVT and dual-frequency positioning remain open.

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

Version 0.7.0 keeps exact elapsed-time pairing in Compare and adds
[projects and interval comparisons](ui-architecture.md#projects-and-experiment-comparison).
Independent reference coordinates or a time-aligned trajectory are required for
absolute error estimates. LabSat 4 still needs a surveyed reference.
v0.8.x extends the existing charts and CSV export with configurable plots,
spectrum history, research exports and reproducible reports.

[Version 0.8.3](validation/0.8.3/README.md) replaces run tabs with direct
selection in Runs. Each record retains its own replay position. Split views
share one timeline, and experiment comparison can still span multiple runs.
[Version 0.8.4](validation/0.8.4/README.md) reads single-channel LabSat 4
recordings directly, adds L2C and L5 acquisition controls and corrects L1 C/A
timing. Strict L5 health checks remain the default. The [public release](validation/0.8.4/README.md#public-release--正式发布) passed 66 smoke checks on six packages, four platform upgrades and six build provenance checks.

[Version 0.8.5](validation/0.8.5/README.md) adds four [quality limits](validation/0.8.5/README.md#quality-limits--分信号质量门限) per signal for L2C and L5. With default limits, the L2C recording and all three L5 health policies produced the same epoch CSVs as 0.8.4.

[Version 0.8.6](validation/0.8.6/README.md) samples the [L1 C/A correlation profile](validation/0.8.6/tracking.md) at 21 delays by default. The workbench records the absolute sample index so readers can match the plot to the exported data. Older runs keep their original taps. A new run captures the full profile from the IQ file.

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

GPS L2 here means civil L2C. Keep existing GPS L1 C/A results unchanged.
Independent checks confirmed L2C CM at 10.23 Msps and L5 Q5/I5 at 30.69 Msps
from separate LabSat 4 recordings. The [four-signal input inventory](validation/0.8.7/inputs.md)
records the independent controls, conflicting timestamps and the stages verified for each signal.

### 2.1 Define and prove the signal-processing seam

- [ADR-0002](adr/0002-signal-trait-abstraction.md) covers L1 C/A, L1CD/L1CP, L2C CM,
  L5 I5/Q5 and B1I D1/D2 keys and clocks. Production receivers still use concrete types.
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

## 4. Measure and improve the file pipeline

- **B1.** Run at least five interleaved release-build pairs per dataset on the
  same machine with fixed receiver and capture-grid settings. Compare CTTC 100 s
  and LabSat 4 L1 109.662 s separately. Report wall time to first fix, total
  processing time through the final database commit, peak RSS, and time in each
  stage. Record serial, acquisition-only parallel, tracking-only parallel and
  combined configurations. Report absent fixtures as skipped. The historical
  [PCPS benchmark](../crates/gnss-core/tests/acquisition_benchmark.rs) expects a
  different LabSat recording, so add an explicit LabSat 4 case.
- **PERF1.** Profile [tracking](../crates/gnss-core/src/receiver/mod.rs) and
  Rayon dispatch across active-channel counts. Compare serial and parallel
  thresholds and reuse output buffers. Preserve per-ms health updates, channel
  admission, NCO continuity and ordered PVT output.
- **PERF2.** Retain [shared forward FFTs](../crates/gnss-core/src/acquisition/pcps.rs)
  across PRNs. Tile Doppler bins and separate peak-only from grid retention.
  For four PRNs, 81 bins and 10.23 Msps, a 20 ms full power array alone would
  occupy 505.8 MiB in f64. Target at most 128 MiB for temporary power arrays in
  that stress case. Check tie-breaking, exclusion regions and full-resolution
  peak statistics before rendering reduced plots.
- **PERF3 and PERF4.** Test bounded prefetch, conversion, incremental snapshots
  and segmented history against the measured bottlenecks. Keep CTTC median time
  within 5% and peak RSS on both inputs within 10% of baseline. Require exact
  discrete events and the existing deterministic PVT regressions. Check partial
  final chunks, pause, cancellation, restart and segment boundaries.
- **PERF5.** Keep the portable scalar/FMA path. Consider a hardware-specific
  implementation only if it saves at least 10% end to end including transfers
  and passes the same receiver checks.

## Longer-term capabilities

- Live SDR input, real-time deadlines, and dropped-sample recovery are longer-term
  receiver work after the recorded-signal path and its regression gates mature.
- Carrier-phase positioning, ambiguity resolution, and RTK/PPP workflows.
- Additional GPS, BeiDou, Galileo, GLONASS, or regional signals beyond the signals
  listed in section 2.
- Optional Accelerate, GPU, or Metal acquisition/tracking backends.
- Automatic absolute-week anchoring for raw IQ-only captures without RINEX or a
  configured reference week.
