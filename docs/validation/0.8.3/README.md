# GNSScope 0.8.3 development preview

This review covers [#186](https://github.com/Sereinme/GNSScope/issues/186) and [#189](https://github.com/Sereinme/GNSScope/issues/189) on macOS arm64. The development build is `0.8.3-dev.1`. The [published 0.8.2 packages](../0.8.2/README.md#published-packages) have their own verification record.

## One current run

Select a row in **Runs** to resume that analysis. The title bar shows its ID and name. Hover over a shortened name for the full text. The eight page buttons, synchronized split view and timeline operate on the selected run. Experiment comparison still accepts multiple runs. A new draft or a replay leaves the background job and its queue alone.

![Previous and current title bars for the same saved simulation](../../screenshots/v083/header-zh.png)

The baseline at [8323f3e](https://github.com/Sereinme/GNSScope/commit/8323f3e18a2b08d657d8136d518a659ca3324ba6) has the same version number as the preview. Its four full windows matched the 0.8.2 reference images pixel for pixel. Each pair uses separate copies of the same saved simulation at **4.000 s, epoch 41 of 120, run 1**. The display names are examples. The captures preserved the `analysis_runs` and `run_details` rows.

| Language and theme | Previous, 1568 × 900 pt | Preview, 1568 × 900 pt | Smaller comparisons |
|---|---|---|---|
| Chinese, light | [Full window](../../screenshots/v082/inspector-after-zh.png) | [Full window](../../screenshots/v083/workbench-zh.png) | [Header](../../screenshots/v083/header-zh.png) · [540 × 520 pt](../../screenshots/v083/compact-zh.png) |
| Chinese, dark | [Full window](../../screenshots/v082/inspector-after-dark-zh.png) | [Full window](../../screenshots/v083/workbench-dark-zh.png) | |
| English, dark | [Full window](../../screenshots/v082/inspector-after.png) | [Full window](../../screenshots/v083/workbench.png) | [Header](../../screenshots/v083/header.png) · [540 × 520 pt](../../screenshots/v083/compact.png) |
| English, light | [Full window](../../screenshots/v082/inspector-after-light.png) | [Full window](../../screenshots/v083/workbench-light.png) | |

The header strips show the previous layout above the preview. In the small windows the previous layout is on the left. At 1568 × 900 pt the analysis viewport starts at y = 80 pt, up from 112 pt. Moving mean C/N₀ into the history heading and keeping the position readout in PVT removed a second row of repeated values. The satellite table moved from y = 692.25 to 615.5 pt. **Five complete rows** fit above the timeline, up from one. Both sidebars and the timeline kept their original bounds.

At 540 × 520 pt the six summary values occupy two rows. The sky plot ends at y = 379 pt and the timeline starts at 384 pt. [Back and Forward](../../screenshots/v083/compact-history.png) leave the run ID visible. At the narrowest widths, **Commands** and the keyboard shortcuts still provide CSV export and split analysis.

## Commands and new analysis

The second comparison starts at [77316db](https://github.com/Sereinme/GNSScope/commit/77316db8202fa59d4b83f5f9f6fd3ba787d38ded), after the run tabs were removed. Both builds opened separate copies of run 1 at 4.000 s. All four baseline Overview images matched the earlier preview byte for byte. The right end of the Overview title bar now has **four buttons, down from seven**. Experiment comparison, Commands, the right sidebar and Settings stay visible. Split and focus are the first two commands for an L1 C/A replay. Focus layout adds a direct exit button. Observations keeps its download button when space permits. `Cmd+E` and `Cmd+\` still export and split from analysis pages.

| View | Previous preview | Current preview | 540 × 520 pt, previous on the left |
|---|---|---|---|
| Commands in Chinese | [Light](https://github.com/Sereinme/GNSScope/blob/77316db8202fa59d4b83f5f9f6fd3ba787d38ded/docs/screenshots/v083/commands-zh.png) | [Light](../../screenshots/v083/commands-zh.png) · [Dark](../../screenshots/v083/commands-dark-zh.png) | [Compare](../../screenshots/v083/compact-commands-zh.png) |
| Commands in English | [Dark](../../screenshots/v083/commands-before.png) | [Dark](../../screenshots/v083/commands.png) · [Light](../../screenshots/v083/commands-light.png) | [Compare](../../screenshots/v083/compact-commands.png) |
| New analysis in Chinese | [Light](https://github.com/Sereinme/GNSScope/blob/77316db8202fa59d4b83f5f9f6fd3ba787d38ded/docs/screenshots/v083/draft-zh.png) | [Light](../../screenshots/v083/draft-zh.png) · [Dark](../../screenshots/v083/draft-dark-zh.png) · [File selected](../../screenshots/v083/recording-zh.png) | [Compare](../../screenshots/v083/compact-draft-zh.png) |
| New analysis in English | [Dark](../../screenshots/v083/draft-before.png) | [Dark](../../screenshots/v083/draft.png) · [Light](../../screenshots/v083/draft-light.png) · [File selected](../../screenshots/v083/recording.png) | [Compare](../../screenshots/v083/compact-draft.png) |

At 1568 × 900 pt the previous command list occupied the 1068 × 828 pt center pane. The new dialog measures 560 × 440 pt and narrows to 508 pt at minimum width. The search row stays fixed when the results scroll or filter. Opening Commands kept both sidebars, the plots, the satellite table and the timeline in place. Their controls became inert. Clicking over Play dismissed the dialog and left the paused cursor at 4.000 s. Dropping a file while the dialog was open left the replay selected. Esc returned to the current view, including experiment comparison and annotations. A note entered for G16 at 4.100 s survived opening and dismissing Commands, saving and reopening the library.

The empty draft offers file selection, drop instructions, presets and a simulated example when idle. An I-only draft still reports mirror ambiguity. The selected-file screenshots use a **sparse test file** of 1,600,000,000 bytes to exercise the size calculation. At 4 Msps with interleaved Int16, the 120 s setting is capped at 100.000 s and 1525.9 MiB. No signal was processed for these screenshots. With Configuration hidden, Start or Queue appears beside the file chooser. Below 1080 pt, select **Show analysis** from Configuration to see the draft.

The 114 captures for this comparison covered both languages and themes, widths 540, 1079, 1080, 1081 and 1568 pt, keyboard selection, jumps, error states and cancelled runs. The native trees reported no layout warnings or overlap with window controls. Every capture preserved the `analysis_runs` and `run_details` rows. [Keyboard tests](../../../crates/gnsscope/src/workbench/shell/quick/tests.rs) also verify wraparound, filtering, dismissal and shortcuts while the modal is open.

## Run dates

For [#191](https://github.com/Sereinme/GNSScope/issues/191) the same eight runs opened at 4.000 s on [fbfd911](https://github.com/Sereinme/GNSScope/commit/fbfd911f6196087e4408efccfc7e4786eb06549b) and the revised build. The earlier list showed four dates. The revised list shows all eight. Today’s runs show local time. The 40 pt time column and the 28 pt menu target stay in place as focus or the pointer moves. The name shortens in the middle to preserve the run ID.

| Sidebar | Chinese | English |
|---|---|---|
| 238 pt, before and after | [Light](../../screenshots/v083/dates-zh.png) | [Dark](../../screenshots/v083/dates-en.png) |
| 222 pt, favorites with errors and cancellations, idle and hover | [Light](../../screenshots/v083/markers-zh.png) | [Dark](../../screenshots/v083/markers-en.png) |

The 20 macOS arm64 captures covered both languages in both themes, including menu activation and long names. Every capture preserved `analysis_runs` and `run_details`. The [native checks](../../../scripts/check-rune-workbench.py) exercise filters and actions at 540, 1079, 1080, 1081 and 1568 pt. The [replay test](../../../crates/gnsscope/src/replay/tests.rs) checks the timestamp on a favorite during loading, failure and retry.

## Controls and readings

| Area | What to check |
|---|---|
| [Tracking before](../../screenshots/v083/tracking-before-zh.png) · [Tracking after](../../screenshots/v083/tracking-zh.png) · [Split view](../../screenshots/v083/split-zh.png) | At 4.000 s the Inspector showed G16, 36.2 dB-Hz, −380 Hz, PLL 0.948 and DLL 0.030 chip in all three views and both languages. |
| [Draft](../../screenshots/v083/draft-zh.png) · [Queue](../../screenshots/v083/queue.png) | Search starts as one magnifier. A draft clears the previous run ID. Queued jobs stay separate from the selected replay. |
| [Failed run](../../screenshots/v083/failed-zh.png) | The status bar and history agree. Failed and cancelled runs retain distinct text and color. Hiding Configuration moves the copy and retry actions to the main view. Each action appears once. |
| [Commands](../../screenshots/v083/commands-zh.png) · [Settings in Chinese](../../screenshots/v083/settings-zh.png) · [Settings in English](../../screenshots/v083/settings.png) | Commands preserves the underlying navigation. Experiment comparison hides replay controls. L2C CM, L2C and L5 retain the named CSV action in their diagnostics. |

The [shared controls](../../../crates/gnsscope/src/workbench.rs) use neutral selection fills, 6 pt corner radii and keyboard focus rings. The standard icon target is 28 pt. The [component notes](../../ui-architecture.md) explain how GNSScope adapts OpenCode's spacing and interactions to its pinned Rune version. The upstream packages use different Rune revisions. GNSScope continues to draw satellite traces, measurements and status cues locally.

The 55 captures included the eight analysis pages, no fix, empty history, replay, a long queue, event details, export, focus mode, auxiliary views and settings. Rune reported no layout warnings or overlap with the native window controls. The 1079, 1080 and 1081 pt cases advanced to 4.100 s in both languages. The [keyboard and workspace tests](../../../crates/gnsscope/src/workspace/tests/records.rs) also exercised duplicate names, focus restoration, search, menus and independent pause controls.

## Persistence and replay

[View checkpoints](../../../crates/gnsscope/src/workspace/checkpoints.rs) are preferences keyed by run ID. They contain no receiver snapshots. The version 1 root identifies the current view. Older views resume on demand. The old `tabs` preference migrates on save, and an explicitly closed workspace opens the preview. The [workspace check](../../../scripts/check-u3-workspace.py) put the current record in the middle of a legacy strip. Only run 3 loaded on startup. Switching among L1 C/A, L2C CM and L2C restored zero-based cursor indices 1, 2 and 215. All four workspace cases passed and the source database digest was unchanged.

The [replay check](../../../scripts/check-replay-interaction.py) passed 13 scenarios including cancellation, failure and retry, closing during a load, starting another job and deleting one of two runs from the same IQ file. Selecting a just-finished job loads its archive at the same epoch. Selecting the current replay returns to analysis without loading it again. The tests distinguish the visible ID (`current-run-…`) from a loaded history entry (`replay-view-…`).

## Packaged development build

The local macOS arm64 application passed strict code signature verification. The packaged executable and the release build had UUID `A1918C02-44A8-3D5F-9865-01F4DF5551AB`. The executable's SHA-256 was `052e204747cd3222f89b2a6441b4e446b362d6b614622ecf4a65945e99bc640c`. Desktop checks ran on isolated libraries with outbound IP connections blocked.

| Check | Result |
|---|---|
| Build | 592 Rust tests passed, including 359 desktop tests. Cargo ignored 44 by default. Formatting, workspace release Clippy with warnings denied and 37 Python tests passed. |
| [Native rendering](../../../scripts/check-rune-workbench.py) and [upgrade](../../../scripts/check-update-library.py) | 448 native checks and the release smoke checks passed. A private copy opened in the published 0.8.2 app and restarted in the preview. V01 and V02 libraries both resumed at epoch 2 and reached epochs 300 and 10 respectively. |
| [Figure and experiment exports](../../../scripts/check-u4-export.py) | Five exports matched 11,544 CSV rows. The report contained ten figures and 327 and 211 epochs. Recomputing it from another library reproduced all 94,579 bytes. The saved runs and source library digest were unchanged. |
| [Signal replay](../../../scripts/check-signal-replay.py) and [L2C](../../../scripts/check-l2c-pvt.py) | Exporting L1 C/A from Commands produced 43,072 rows with signal keys. The recorded L2C run produced 334 fixes in 549 epochs. After removing access to the IQ file, restart and export reproduced all 4,392 CSV rows byte for byte. |
| [L5](../../../scripts/check-l5-workbench.py) | The independent reference covered 2,700 bits. The recording yielded zero fixes. Of 1,800 channel rows, 798 were waiting for MT10 and 1,002 reported unhealthy MT10. Healthy recorded L5 positioning remains unverified. |
| [Write failures](../../../scripts/check-l5-write-failures.py) | All 29 checks and 29 integrity checks passed. The exercise included permission errors, file size limits and full disks. In each of six desktop cases the previous run reproduced the baseline CSV and a retry created a separate complete run. All 12 test volumes detached without cleanup errors. |

The receiver code is unchanged from 0.8.2. In the [first preview's separate receiver run](https://github.com/Sereinme/GNSScope/blob/77316db8202fa59d4b83f5f9f6fd3ba787d38ded/docs/validation/0.8.3/README.md#packaged-development-build), 31 explicitly selected checks passed. Serial and parallel fingerprints for observations, events, PVT and state matched the prior reference on 400,000,000 CTTC and 1,121,845,248 LabSat 4 complex samples. The June 2023 recording for [#11](https://github.com/Sereinme/GNSScope/issues/11) was unavailable, leaving its four checks unverified. This preview does not establish Windows or Linux behavior, physical display scaling, native input method composition or a public 0.8.3 release.

## Overview and replay performance

The [benchmark](../../../scripts/benchmark-overview.py) compared the [first preview](https://github.com/Sereinme/GNSScope/commit/77316db8202fa59d4b83f5f9f6fd3ba787d38ded) with the packaged command palette build on macOS 27.3.1 arm64. Each process used a private copy of the [five-run fixture](../0.8.1/README.md#overview-and-replay) at 1568 × 900 pt, 1× and 60 fps. The first three scenarios used five alternating pairs. The switch scenario used one pair. The table reports frame CPU time in milliseconds. Input-to-display latency and receiver throughput are outside this measurement.

| Scene | Baseline median p95 | Preview median p95 | Worst preview frame |
|---|---:|---:|---:|
| Static | 6.748 | 6.921 | 34.280 |
| Playback | 14.537 | 14.215 | 34.370 |
| Playback during background analysis | 6.023 | 6.012 | 30.647 |
| Rapid switching across a background commit | 5.179 | 4.945 | 26.933 |

Static and playback ended at 109.662 s and 3.513 s respectively in every pair. Both median ratios (1.026 and 0.978) were below the 1.10 limit. The highest candidate p95 during background playback or switching was 6.072 ms, below the 12 ms limit. Every maximum in those scenarios was below 100 ms. After the two initial selections, only the last request in each of 11 three-click bursts changed the replay. Run 6 finished in the background. Run 4 remained selected and the original library rows were unchanged.

The [first comparison with the tabbed layout](https://github.com/Sereinme/GNSScope/blob/77316db8202fa59d4b83f5f9f6fd3ba787d38ded/docs/validation/0.8.3/README.md#overview-and-replay-performance) records an earlier static threshold miss and the full repeat. The same first-preview executable (`02ace17bd05b…`) measured 8.589 ms for playback then and 14.537 ms as the baseline here, with identical fixture digests. The cause of the variation between sessions remains unresolved. Only the paired checks on this Mac support the pass reported above.

To reproduce with the local fixtures, set `BASELINE` to the executable built at `77316db`, `CANDIDATE` to the current preview executable and choose a fresh output directory.

```sh
python3 -B scripts/benchmark-overview.py \
  --baseline "$BASELINE" --candidate "$CANDIDATE" --out target/overview-083 \
  --scenes static playback background switch
```
