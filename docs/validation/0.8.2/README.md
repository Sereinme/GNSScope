# GNSScope 0.8.2 validation

The [final local checks](#release-build) cover `0.8.2` on macOS arm64. The earlier development checks below used `0.8.2-dev.1` on macOS 27.3 arm64 with Rust 1.100.1, based on [v0.8.1](https://github.com/Sereinme/GNSScope/tree/v0.8.1). Desktop checks used disposable copies of saved processing runs. The [release workflow](../../../.github/workflows/release.yml) checks the platform packages separately.

## Published packages

The [v0.8.2 release](https://github.com/Sereinme/GNSScope/releases/tag/v0.8.2) points to [07f3a22](https://github.com/Sereinme/GNSScope/commit/07f3a2286e1d3c77fad3e584ce1fe0861c697875). The [release workflow](https://github.com/Sereinme/GNSScope/actions/runs/51351430793) passed 60 smoke checks. All six public packages matched `SHA256SUMS` and passed GitHub artifact attestation verification. The Linux and both macOS executables matched the [candidate build](https://github.com/Sereinme/GNSScope/actions/runs/51347211840). The Windows portable executable differed in 24 bytes of linker timestamps and CodeView metadata.

On macOS arm64, both online checks passed, including the stable permalink and fallback checksum path. An isolated upgrade from 0.8.1 exercised atomic replacement, rollback, retry and restart. The downloaded DMG had SHA-256 `8d1453ec15078b42409f3dc69887636c4a4a90cfb9937205a0ce4bd98b71d7e6`. Its executable passed 434 native checks, 13 replay scenarios, four workspace cases and the V01 and V02 library upgrades. All 21 reference images matched pixel for pixel. Offline recomputation reproduced the 94,567-byte experiment report and the 30-minute and two-hour L5 reports.

## June 2023 LabSat input

For [#12](https://github.com/Sereinme/GNSScope/issues/12), the default test run passed two input checks and reported the four recording-dependent tests as `ignored`. Explicit selection rejected all four with a missing path and again with a 20,460-byte file. The short-read fixture also rejected 255,749 complex samples for a 25 ms request at 10.23 Msps.

The original `Data202306202155(2).dat` was unavailable. The acquisition, tracking, PVT and PCPS benchmark results on that recording remain **unverified** under [#11](https://github.com/Sereinme/GNSScope/issues/11). The [opt-in command](../../../README.md#validation) requires the original 2,670,030,000-byte file. File length and read count alone cannot establish its origin. CTTC and LabSat 4 were available for the separate receiver regression run.

## Offline experiment reports

For [#44](https://github.com/Sereinme/GNSScope/issues/44), use the [recomputation instructions](../../ui-architecture.md#recompute-from-a-second-library). The checks compare regenerated HTML with the complete original file, including its SVG, settings, coverage and source labels. They start with saved runs and do not repeat signal processing.

| Case | Evidence |
|---|---|
| Recorded L1 C/A and L2C | G28, 38–80 s, CM and CL both locked for L2C. The independent Python calculation matched all 17 statistics per run, ten traces per run, units, bounds and segment counts across 327 and 211 epochs. The HTML matched on a second, unmigrated library. |
| Simulated L2C drive | Run 3 matched 55 of 56 fixes against 2,701 GPS-tagged reference points. The 3D RMS was 0.710 m. The separate drive regression matched 56 and 55 fixes for runs 4 and 5 with 0.979 and 0.743 m RMS. These results describe the simulation only. |
| Static reference | All 56 fixes in run 3 matched a fixed ECEF test coordinate. Reproduction required no CSV. The coordinate checks the import and matching logic only. |
| Recorded L5 V01 alongside L1 C/A and L2C | The report included 300 L5 epochs, the short final epoch and the V01 integrity warning. L5 had no baseline position pairing. All five records and six sidecar files were unchanged. |
| Missing settings | A two-run fixture reproduced against a second library with no `settings` column. An eight-run fixture distinguished a missing `enable_kalman` field, a missing settings cell and complete records. Both fixtures used duplicates of one L1 C/A run for compatibility checks. The report flagged the assumed sample rate and listed all defaulted fields. |
| Source declarations | External files started unverified. Recorded and synthetic declarations survived report reproduction with renumbered runs. A desktop restart cleared the declaration. Built-in simulated observations retained their own label. |
| Refusals | Missing or ambiguous records, a changed snapshot, changed HTML, incompatible format or version, an absent or changed trajectory, missing L5 segments and a damaged V02 epoch stream produced no new output. An existing destination stayed intact. |

The L1 C/A and L2C report was 94,579 bytes with SHA-256 `0b628c59600b53c494ab78fb2ff688e084d427368dd0a704c1ca7acb13bc2d55`. Its SQLite source retained its original digest and the saved records matched before and after export. The [U4 check](../../../scripts/check-u4-export.py) also matched 11,544 CSV rows across C/N₀, signed residual, height, horizontal trajectory and residual RMS exports. The HTML uses the full common interval even when a separate plot has narrower axes.

The native report action worked at 540 × 520 and 1568 × 900 in English and Chinese, in both light and dark themes. For a given language, all four V01 exports matched byte for byte. Offline Chromium 161 checks at 375, 540, 966 and 1568 CSS pixels found no external requests, console errors, page overflow or out-of-bounds SVG text in eight reports. Wide tables scroll within their own containers. A4 output ranged from four pages for the sparse L5 fixture to 19 for the eight-run comparison. WebKit printed the drive and both V01 language variants in seven or ten pages. Both engines kept each run's snapshot digest and settings together and included the recomputation command.

### Long L5 windows

The [comparison benchmark](../../../scripts/benchmark-comparison-export.py) generates six synthetic channels at 5 Hz, omits C/N₀ every 257th epoch and injects a 75 dB-Hz peak. Each row is a single fresh release test process. The timer covers HTML export, flush and sync after comparison. Peak RSS covers the whole process. These measurements do not establish long-recording receiver performance or L5 positioning accuracy.

| Duration | Epochs | Missing C/N₀ epochs | Segments | HTML bytes | Export time | Peak RSS |
|---|---:|---:|---:|---:|---:|---:|
| 30 min | 9,000 | 35 | 36 | 187,422 | 193.243 ms | 12.91 MiB |
| 2 h | 36,000 | 140 | 141 | 216,795 | 767.703 ms | 13.20 MiB |

The embedded C/N₀ geometry matched the standalone SVG. Trace coverage matched the figure JSON. Only tracking and C/N₀ had measurements in these fixtures. The remaining eight sections reported unavailable data. Recomputing each report on a separate copy preserved the database and all six sidecar digests. V01 lacks payload checksums, so a matching report cannot verify every archived field. See [ADR-0003](../../adr/0003-sqlite-processing-run-library.md).

## Regression coverage

- The workspace release unit tests passed 336 desktop, 174 receiver and 3 PRN-table tests. Ten opt-in tests were ignored by default. The 28 receiver test targets, including the same 174 unit tests, passed 231 tests with 35 ignored and no silent `SKIP` messages. The separately selected drive and recorded L5 window checks both passed.
- The [native workbench check](../../../scripts/check-rune-workbench.py) passed 301 cases with an event replay library. All 12 [replay scenarios](../../../scripts/check-replay-interaction.py) and the [workspace checks](../../../scripts/check-u3-workspace.py) passed. The Python suite passed 37 tests. Formatting and workspace release Clippy with warnings denied passed.
- The [upgrade check](../../../scripts/check-update-library.py) opened private V01 and V02 copies with the published macOS arm64 0.8.1 desktop and then the development binary. Both restored epoch 2 and reached their last epochs (300 and 10). Preferences, queue entries, immutable records, archive bindings and sidecars survived restart. This checks library compatibility only.

Run from the repository root. The last two commands require macOS and fresh output directories. The U4 command requires the local round-five recording fixture.

```sh
cargo build --release --locked -p gnsscope
cargo test --release --locked --workspace --lib --bins
cargo fmt --all --check
cargo clippy --workspace --release --locked --all-targets -- -D warnings
uv run --no-project --with numpy --with scipy python -B -m unittest discover -s scripts -p 'test_*.py'
python3 -B scripts/check-u4-export.py --binary target/release/gnsscope \
  --library target/rc070/round4/qa/round5-verified/runs.sqlite3 \
  --out target/rc070/round8/comparison-082 --experiment-report
python3 -B scripts/benchmark-comparison-export.py --out target/comparison-082
```

## Runs sidebar and deletion

The macOS arm64 release build of [56ad94d](https://github.com/Sereinme/GNSScope/commit/56ad94d0a08087d2d805aefd3bea0f0f12bb4224) was compared with the development build at [bdf181c](https://github.com/Sereinme/GNSScope/commit/bdf181c65899ec8b4bfb0554f982cdcedea55bb1). All changes to saved runs used disposable libraries.

### Sidebar review

For [#175](https://github.com/Sereinme/GNSScope/issues/175), the first two panels in each strip show the same case before and after the change. The third panel, where present, shows the open menu. The history examples use a saved demo and a failed test row with sample names.

| Case | Native captures |
|---|---|
| History, selected favorite and failed run | [Chinese, light](../../screenshots/v082/runs-history-zh.png) · [English, dark](../../screenshots/v082/runs-history.png) |
| Paused L1 C/A analysis, two queued jobs and empty history | [Before and after](../../screenshots/v082/runs-active.png) |
| Twelve long filenames in a 222 pt sidebar | [Queue and menu](../../screenshots/v082/runs-queue.png) |
| Confirmation with Cancel focused | [Chinese](../../screenshots/v082/runs-delete-zh.png) · [English](../../screenshots/v082/runs-delete.png) |

The [native checks](../../../scripts/check-rune-workbench.py) covered 540 × 520, 1079 × 760, 1080 × 760, 1081 × 760 and 1568 × 900 pt. They checked that background controls were inert, cancelling restored the layout, hovering preserved row geometry, and the last queued job's menu stayed inside the sidebar after scrolling. The [keyboard tests](https://github.com/Sereinme/GNSScope/blob/07f3a2286e1d3c77fad3e584ce1fe0861c697875/crates/gnsscope/src/workspace/tests/run_tabs.rs) covered arrow navigation, initial focus, Escape and focus restoration.

### Deletion and recovery

For [#176](https://github.com/Sereinme/GNSScope/issues/176), the [replay check](../../../scripts/check-replay-interaction.py) processed the same 1,121,845,248 complex samples from a LabSat 4 L1 C/A recording twice. Runs 2 and 3 had separate annotations, notes, favorites and tabs in a shared project. Run 3 was the experiment baseline. With run 2 selected, searching for `#3` and cancelling preserved both rows. Confirming removed only run 3 and its metadata. The comparison switched its baseline to run 2. After restart, run 2 reopened at 109.662 s. Reprocessing created run 4. The saved settings and snapshots matched byte for byte across the three passes, and the original IQ file's SHA-256 was unchanged.

| Additional check | Observed result |
|---|---|
| SQLite and workspace | A rejected transaction, a busy writer and a stale row left the saved run intact. Retrying after releasing the lock preserved the other tab and cursor. A late replay result could not restore a deleted run. Deleting the last run left a draft. |
| Inline L2C snapshot | With the IQ file absent, the surviving run replayed with identical CSV output. |
| L5 V01 and V02 | Moving the archive out of reach kept the row and returned focus to Cancel. Restoring the matching files allowed deletion. Restart left all other rows intact. The source libraries and all six files per source archive retained their digests. |
| Ownership and cleanup | Duplicate ownership, a substituted V02 archive and a symlinked V01 stream directory blocked deletion. An unrelated export survived cleanup. A read-only `epochs/` directory in a V02 copy produced a warning with the remaining path after the database commit. |

The [deletion transaction](../../../crates/gnsscope/src/archive/deletion.rs) runs synchronously. Very large libraries and slow storage were not benchmarked. A filesystem error or interruption after commit can leave files for manual review. See [ADR-0003](../../adr/0003-sqlite-processing-run-library.md#removing-a-processing-run-in-082).

### Regression results

The release workspace suite passed 578 tests, including 521 unit tests. Another 44 tests were ignored by default. The first invocation could not open the relative CTTC path. The successful run used an isolated working directory for `gnss-core` with the existing 1,600,000,000-byte CTTC recording and LabSat 4 inputs. The June 2023 recording for [#11](https://github.com/Sereinme/GNSScope/issues/11) remains unavailable. Formatting, release Clippy with warnings denied, 37 Python tests, 329 native checks, 13 replay scenarios and all four workspace cases passed. These checks used the local desktop executable. Packaged builds and other platforms remain outside this pass.

Run the following from the repository root with the CTTC and LabSat 4 fixtures in their standard locations. The macOS scripts require fresh output directories. The workspace check also needs the four-run round-five fixture.

```sh
cargo build --release --locked -p gnsscope
cargo test --release --locked --workspace --no-fail-fast
python3 -B scripts/check-replay-interaction.py --binary target/release/gnsscope \
  --out target/rc070/round3/dev-interaction/sidebar-082
python3 -B scripts/check-rune-workbench.py --binary target/release/gnsscope \
  --output-dir target/sidebar-082-native \
  --event-replay-library target/rc070/round3/dev-interaction/sidebar-082/runs.sqlite3
python3 -B scripts/check-u3-workspace.py --binary target/release/gnsscope \
  --library target/rc070/round4/qa/round5-verified/runs.sqlite3 \
  --out target/rc070/round6/sidebar-082
```

## Compact run search and navigation

For [#180](https://github.com/Sereinme/GNSScope/issues/180), the native captures compare [198f3c0](https://github.com/Sereinme/GNSScope/commit/198f3c0337d1e50bd4f3013c27f82af4b17692af) with [cb5bfdd](https://github.com/Sereinme/GNSScope/commit/cb5bfddb4142fe8401013d7a1e58f00b95dcbc8a). Each pair used separate copies of the same library. The full windows show a saved simulation at 4.000 s, epoch 41 of 120, and a failed example with a different name. The stored run rows were identical before and after each capture.

| Scene | Before | After | Interaction |
|---|---|---|---|
| Chinese, light, 1568 × 900 pt | [Full window](../../screenshots/v082/workbench-before-zh.png) | [Full window](../../screenshots/v082/workbench-after-zh.png) | [Sidebar, search and filters](../../screenshots/v082/compact-runs-zh.png) |
| English, dark, 1568 × 900 pt | [Full window](../../screenshots/v082/workbench-before.png) | [Full window](../../screenshots/v082/workbench-after.png) | [Sidebar, search and filters](../../screenshots/v082/compact-runs.png) |

In each sidebar strip the panels show the previous layout, the current layout, the query `#1` and the filter menu. The [540 × 520 pt window](../../screenshots/v082/compact-window.png) and [222 pt sidebar with twelve queued jobs](../../screenshots/v082/compact-queue.png) show both layouts and the focused search field. The [empty library](../../screenshots/v082/compact-empty.png) shows both layouts after opening a draft.

In the two full windows, visible focusable controls above the first saved run fell from 14 to 5. The top of that run moved from 309.25 to 148 pt and each row shrank from 67 to 47 pt. The favorite star shares the status line, so marking a favorite leaves the name width unchanged. The central plot area from (250, 158) to (1290, 635) pt matched pixel for pixel in both language pairs at 2× scale.

### Interaction checks

- The [keyboard tests](https://github.com/Sereinme/GNSScope/blob/07f3a2286e1d3c77fad3e584ce1fe0861c697875/crates/gnsscope/src/workspace/tests/run_tabs.rs) opened search from hidden and focused layouts, checked Escape in menus and project editors, and verified that clearing the query preserved active filters. Deleting the last run reset the search and restored focus to a visible control. Pausing replay and pausing the background job changed their respective states independently.
- The [native checks](../../../scripts/check-rune-workbench.py) covered the project and filter menus, favorite placement, hover, no matches and deletion at widths of 540, 1079, 1080, 1081 and 1568 pt. A separate long queue case checked search, scrolling and menu placement. At 540 pt the first timeline drag reached 9.000 s and left a 1 pt gap between the title and the newly visible Back button.
- In the [replay check](../../../scripts/check-replay-interaction.py) a LabSat 4 L1 C/A job progressed from 23.6% to 36.5% while the saved simulation was open in two panes. The job finished with 1,121,845,248 samples and 1,346 epochs. The same-recording deletion check retained the other run across restart. The [workspace check](../../../scripts/check-u3-workspace.py) verified legacy records, projects, tabs and experiment comparison on copies and confirmed the source library digest was unchanged.

The macOS arm64 release executable had SHA-256 `6239f834568064b8d28a06f7dea2a97dfb0a027d3315845f95800b719734cdef`. The workspace passed 583 Rust tests with 44 ignored by default. Formatting, release Clippy with warnings denied, 37 Python tests, 372 native checks, 13 replay scenarios and four workspace cases passed. The [commands above](#regression-results) apply with fresh output directories and the same CTTC and LabSat 4 fixtures. The June 2023 recording for [#11](https://github.com/Sereinme/GNSScope/issues/11), packaged builds, native IME composition and other operating systems remain unverified in this pass.

## Single-line run navigation

For [#182](https://github.com/Sereinme/GNSScope/issues/182), the [two themes](../../screenshots/v082/navigation.png) show the same selected example at 4.000 s, epoch 41 of 120. Each before and after pair compares [19aa832](https://github.com/Sereinme/GNSScope/commit/19aa83246253c9cbad221bf7a654419585432f98) with [cd497d1](https://github.com/Sereinme/GNSScope/commit/cd497d1cc16ebb11febe5d96731c03aad0fbd951). The eight-row test library contains copies of the saved simulation with sample names and dates, plus failed and cancelled examples. Each capture used a separate copy. The `analysis_runs` and `run_details` rows matched their source after capture.

| 1568 × 900 pt at 2× | Before | After | Sidebar interactions |
|---|---|---|---|
| Chinese, light | [Full window](../../screenshots/v082/navigation-before-zh.png) | [Full window](../../screenshots/v082/navigation-after-zh.png) | [Five states](../../screenshots/v082/navigation-runs-zh.png) |
| English, dark | [Full window](../../screenshots/v082/navigation-before.png) | [Full window](../../screenshots/v082/navigation-after.png) | [Five states](../../screenshots/v082/navigation-runs.png) |

The five panels show the previous layout, the new layout, grouping by recording, hover over run 6 with **Key events** collapsed, and a search matching runs 4 and 6. In both full-window pairs, every pixel outside the 238 pt Runs sidebar matched. Giving **New analysis** and the project selector their own rows moved the first record from 148 to 198 pt. Each record shrank from 47 to 28 pt. With the daily headings removed, the eighth record moved from 645 to 415 pt and all six key events fit without scrolling.

The [540 × 520 pt window](../../screenshots/v082/navigation-window.png) shows a two-run library. The [222 pt sidebar](../../screenshots/v082/navigation-queue.png) contains twelve queued filenames. In each strip the last panel shows search with keyboard focus. The [empty library](../../screenshots/v082/navigation-empty.png) keeps **New analysis** and the project selector visible.

### Navigation checks

- [Keyboard tests](https://github.com/Sereinme/GNSScope/blob/07f3a2286e1d3c77fad3e584ce1fe0861c697875/crates/gnsscope/src/workspace/tests/run_tabs.rs) covered repeated custom names, focus on a selected row, opening its menu with Space and adding a favorite without moving the title. Search preserved the queue and event sections' collapsed states. Enter and Space reached the G16 loss at 5.200 s and recovery at 6.400 s without starting playback.
- [Native checks](../../../scripts/check-rune-workbench.py) covered 540, 1079, 1080, 1081 and 1568 pt widths. In a 1080 × 520 pt window, scrolling the long queue kept the four top controls fixed. Selecting a status or project and resetting an empty search each brought the first match into view. The project editor opened with the name field focused and both buttons visible.
- The [replay check](../../../scripts/check-replay-interaction.py) observed the LabSat 4 L1 C/A job advance from 26.9% to 49.3% during review of the saved simulation. The job completed with 1,121,845,248 samples and 1,346 epochs. Queue changes, retry and deletion of one of two runs from the same recording passed. The [workspace check](../../../scripts/check-u3-workspace.py) restored projects, tabs and comparison state and verified the source library digest.

The macOS arm64 release binary had SHA-256 `6ecd94d935d657de9b57d850ce0c694615f70adcc68d57a747cffa266be121ec`. The [regression commands](#regression-results) passed 585 Rust tests, 398 native checks, 13 replay scenarios, four workspace cases and 37 Python tests. Formatting and workspace release Clippy with warnings denied passed. The default Rust suite ignored 44 opt-in tests. This pass used CTTC and LabSat 4 fixtures in an isolated working directory. It did not cover the missing June 2023 recording for [#11](https://github.com/Sereinme/GNSScope/issues/11), packaged builds, OS input methods or other platforms.

## Inspector and Configuration

For [#184](https://github.com/Sereinme/GNSScope/issues/184), native screenshots compare [e86cdde](https://github.com/Sereinme/GNSScope/commit/e86cddee6428f7c0551da29b68f5e317449ebc32) and [a6feabc](https://github.com/Sereinme/GNSScope/commit/a6feabcbc36746048597946abee7bfcf5f3b6765). Each capture used a fresh copy of the eight-run simulation library described above. All four pairs show run 1 at 4.000 s, snapshot 41 of 120. Every pixel outside the 262 pt right sidebar matched at 2× scale. The `analysis_runs` and `run_details` tables matched their source after each capture.

| 1568 × 900 pt | Before | After |
|---|---|---|
| Chinese, light | [Full window](../../screenshots/v082/navigation-after-zh.png) | [Full window](../../screenshots/v082/inspector-after-zh.png) |
| Chinese, dark | [Full window](../../screenshots/v082/inspector-before-dark-zh.png) | [Full window](../../screenshots/v082/inspector-after-dark-zh.png) |
| English, light | [Full window](../../screenshots/v082/inspector-before-light.png) | [Full window](../../screenshots/v082/inspector-after-light.png) |
| English, dark | [Full window](../../screenshots/v082/navigation-after.png) | [Full window](../../screenshots/v082/inspector-after.png) |

The [Chinese](../../screenshots/v082/inspector-panels-zh.png) and [English](../../screenshots/v082/inspector-panels.png) panels show G16 pinned before and after the change, the folded satellite and navigation sections, and the read-only settings. The epoch moved from 215.25 to 136.5 pt below the top of the window. PDOP moved from 764 pt in Chinese and 792.75 pt in English to 709.5 pt, above the 752 pt lower edge of the panel. Satellite status, C/N₀, Doppler, DLL, PLL, coordinates and PDOP matched the original values.

The draft strips in [Chinese](../../screenshots/v082/inspector-draft-zh.png) and [English](../../screenshots/v082/inspector-draft.png) show the old and new L1 C/A forms, scrolled options, L2C and L5. The sample rate field moved from 350.5 to 243 pt. The [540 × 520 pt window](../../screenshots/v082/inspector-compact-zh.png) shows the pinned inspector, saved settings and a fresh draft.

The [keyboard checks](../../../crates/gnsscope/src/workbench/config_view/inspector/tests.rs) covered Enter and Space, loss and missing values, pinning and unpinning, tab selection, draft switches, reset and signal selection. The [native checks](../../../scripts/check-rune-workbench.py) scrolled each of the three views at widths of 540, 1079, 1080, 1081 and 1568 pt, using a 250 pt sidebar when docked. Headers and actions stayed fixed. The four signal labels and the PRN input each fit a single row. A long filename retained its full tooltip. An invalid sample rate disabled Start analysis and kept the explanation in view.

## Release build

The local `0.8.2` arm64 executable at [a6feabc](https://github.com/Sereinme/GNSScope/commit/a6feabcbc36746048597946abee7bfcf5f3b6765) had SHA-256 `77e7b8cff8ff16e704ee351c84d03c76b9893212851a123bf746dd2bd98835a4`. The [regression commands](#regression-results) used the same isolated CTTC and LabSat 4 inputs as the preceding pass, with fresh output directories.

| Check | Result |
|---|---|
| Workspace | 587 Rust tests passed, 44 ignored by default. Formatting, release Clippy with warnings denied and 37 Python tests passed. |
| Desktop | 434 native checks, 13 replay scenarios and four workspace cases passed. The L1 C/A job advanced from 22.0% to 40.9% during replay and processed 1,121,845,248 complex samples. The same-recording deletion and restart case passed. |
| Export | The [U4 check](../../../scripts/check-u4-export.py) matched 11,544 CSV rows. The 0.8.2 HTML contained ten figures for 327 and 211 epochs. Recomputation produced the same 94,567 bytes, SHA-256 `79b99cb0aa8d243a38e453169929fa827c3cc520e6cf306ced16e0307d4a19b3`. |
| Library upgrade | [0.8.1 → 0.8.2](../../../scripts/check-update-library.py) restored epoch 2 in each L5 library and reached epoch 300 for V01 and 10 for V02. Five saved V01 records, one V02 record, both sets of six sidecar files, queue entries and preferences survived. |
| Local macOS package | Both bundle version fields read `0.8.2`. The mounted app passed signature and arm64 checks and matched the bundled executable. Its UUID matched the release build. All ten [smoke cases](../../../scripts/check-release-smoke.py) passed. The two explicitly selected 0.8.0 DMG unpack and installation exchange tests passed, including restart on 0.8.2. |

The [June 2023 LabSat recording](#june-2023-labsat-input) remains unavailable. Native OS input method composition and interactive Windows and Linux desktops were outside the local pass. For official downloads, use the `SHA256SUMS` attached to the [tagged release](https://github.com/Sereinme/GNSScope/releases/tag/v0.8.2).
