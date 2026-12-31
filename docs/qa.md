# GNSScope QA · 验证与复现

在 `rewrite/blood` 分支，使用 [Blood 验收摘要](blood/validation.zh-CN.md)和[复验命令](blood/validation.md#reproduce-the-checks)检查独立接收机和桌面。下文的 `scripts/qa.py` 面向保留的 Rust 与 Rune 对照实现。

[Choose checks](#choose-checks) · [Fixtures](#fixtures) · [Replay and upgrades](#replay-and-upgrades) · [Release verification](#release-verification) · [Device checks](#device-checks)

从仓库根目录运行 [`scripts/qa.py`](../scripts/qa.py)。先用 `--plan` 检查输入，去掉该选项才会执行。每次运行都会打印独立目录，保留日志和 `summary.json`。`ready` 仅表示预检通过。缺少实录、依赖或实机环境时，请单独列出未完成项。见 [0.8.9 三平台整窗与五种信号复验](validation/0.8.9/review/README.md)和 [L1 C/A 录制日期与周号对照](validation/0.8.8/configuration.md#定位历元与-utc)。

## Choose checks

Use the repository root and its lockfile. The launcher uses Python 3.9+ and the standard library. The full Python suite needs Python 3.11+ with NumPy and SciPy. Use a virtual environment or `uv run --no-project --with numpy --with scipy python -B scripts/qa.py source`. Keep Python assertions enabled. Use `cargo fetch --locked` before the first offline benchmark.

```sh
python3 -B scripts/qa.py --list
python3 -B scripts/qa.py --plan source
python3 -B scripts/qa.py source
cargo build --release --locked -p gnsscope
python3 -B scripts/qa.py desktop
```

`source` is the default. You can combine groups and individual checks in one invocation. Repeated checks run once. Comparisons and desktop checks that need fresh core results run after their producers. Run `l2c-full` without naming its component checks or supplying saved CSVs. Use `--fail-fast` to stop at the first unavailable or failed check. By default independent checks continue.

| Select | What runs | Inputs and scope |
| --- | --- | --- |
| `source` | `fmt`, `rust`, `clippy`, `python` | Workspace formatting, release library and binary tests, Clippy for all targets with warnings denied, Python unit tests. No recording required. |
| `rust-workspace` | Cargo release tests including integration tests and doctests | CTTC IQ, matching `.nmea` and `brdc0940.13n`. Checks captured output for `SKIP`. Cargo still excludes ignored tests. |
| `desktop` | `smoke`, `native` | Release executable and Rune rendering support. Exercises startup, settings, scripted drop, history, Unicode export and layout. Optional `--event-replay-library` adds recorded LOSS checks. |
| `draft` | New analysis, change file, clear, resume and signal availability | macOS, LabSat 4 L1, L2C and L5 recordings and matching INIs. Checks keyboard, scripted dialogs, drag and drop, preset conflicts and accessibility across five window sizes, two languages and two themes. Optional `--previous PATH` reproduces the same layouts with the 0.8.8 executable. |
| `windows-frame` | Windows workbench and Settings | On Windows run `python -B scripts/qa.py windows-frame --binary PATH` on the installed and extracted executables separately. Checks the seven embedded sizes, renders both title bars at 100–200% scale, opens both windows and compares their `WM_GETICON` bitmaps to the ICO. Uses Windows PowerShell and UI Automation to read four live controls. Sends hit tests and window button messages to this process only. Physical drag and cross-display behavior remain device checks. |
| `history` | `replay`, `signals`, `workspace`, `exports` | macOS, LabSat 4 L1 C/A and L2C IQ with matching INI files, plus the frozen baselines below. Covers background work, queue, record changes, restart and export recomputation. |
| `l1-clock` | Compare five complete L1 C/A runs using automatic, date and manual week inputs | macOS, the same LabSat 4 L1 C/A IQ and INI as `replay`. Checks truncated and conflicting weeks, UTC at every fix, unchanged position and clock bias, portable Auto presets, versions 18 and 19, read-only settings and bilingual replay. [Evidence](validation/0.8.8/configuration.md#定位历元与-utc) |
| `profile` | Overview C/N₀, L1 C/A correlation profile, SQM and weak tracking | Use `--profile-library PATH` with `replay/history.sqlite3` from a completed `replay` check. Run once per legacy or measured library. The check uses a disposable copy. For a new library, the [nine-satellite recording check](validation/0.8.7/tracking.md) also supports `--every-epoch` for native replay and `--live` for IQ processing with pause and resume. |
| `receiver` | `cttc`, `stream` | CTTC full 100 s streaming and forced recovery, then CTTC and LabSat 4 L1 in four modes on macOS or Linux. Compare ordered observations, events, PVT and final state. |
| `labsat-2023` | Four opt-in acquisition, tracking, PVT and benchmark tests | Original June 2023 Int8 recording, 2,670,030,000 bytes. [#11](https://github.com/Sereinme/GNSScope/issues/11) tracks the missing input. |
| `l1-dynamic`, `ls4` | Explicit release regressions for cold starts and packed input | [Five-satellite motion and reference ranges](validation/0.8.4/l1-dynamic.md) and [three paired recordings](validation/0.8.4/labsat4.md). Run either check independently. |
| `s1` | Independent L2C CM and L5 Q5 acquisition, tracking and G28 navigation | Bash, `shasum`, NumPy, SciPy, pinned PocketSDR reference and both LabSat 4 IQ files. Compares eight complete CSV files. |
| `component-codes` | Full B1I, L1CD and L1CP code and waveform comparison, including NH20 and L1CO | Cargo with cached dependencies, NumPy and the pinned S1 `pocket.py` (or `S1_REFERENCE`). Runs offline. Compares 63 BeiDou and 64 GPS component keys before any IQ processing. |
| `component-iq` | Independent noisy B1I D1/D2 and L1CD/L1CP IQ, missing samples, reacquisition and BOC peak recovery | NumPy, pinned `pocket.py` and the release `component_iq` example. Generates its own signed Int8 samples, including co-channel and C/A-only controls. |
| `l1c-sky` | LabSat G28 replay, independent acquisition, L1CO correlation and co-channel C/A time check | Same dependencies plus the original LabSat L1 IQ and INI. The L1CD sign is constant. The C/A time is used only to check the recording. [Scope and reproduction](validation/0.8.7/components.md). |
| `l1c-motion` | Eight moving-receiver L1C signals, CNAV-2, individual component biases, ranges and PVT | Python 3.11+, NumPy, SciPy, `l1c_pvt`, pinned `pocket.py`, `GNSSCOPE_CNAV2_LDPC` and the S4 frame files with manifest. [Reproduction](validation/0.8.7/l1c.md). |
| `l1c-no-nav` | Full LabSat G28 negative control for false frames, ranges and fixes | `l1c_pvt`, original LabSat L1 IQ and INI. Compares serial and parallel CSVs including the short tail. |
| `l1c-skydel` | GPS L1C reception on external Skydel IQ, 72 CNAV-2 frames and rejection of inconsistent broadcast timing | Python 3.11+, NumPy, SciPy, `l1c_pvt` and the three [FGI-GSRx files](validation/0.8.7/skydel.md). Compares both components over 119 s and checks all 120 s for false ranges or fixes. |
| `l1c-skydel-ui` | Twelve-satellite Rune replay, partial frame availability, health, timing conflict and offline CSV | macOS, Pillow and the original Skydel IQ. Select `l1c-skydel` in the same run or use `--component-results DIR` with the parent directory of the completed check. |
| `b1i-sjtu`, `b1i-fgi` | BeiDou B1I sky data, D1/D2 and stand-alone PVT in Shanghai, two seconds of tracking in Finland | NumPy, SciPy, `b1i_pvt`, original IF and SJTU XML. Put the files in `data/b1i` or set `GNSSCOPE_B1I_DIR`. [Inputs and limits](validation/0.8.7/b1i.md). |
| `b1i-fgi-full` | Finnish D1 sky recording, MEO and IGSO fixes, C07 loss and reacquisition, C13 health and independent open-loop C11 demodulation | NumPy, SciPy, `b1i_pvt`, pinned `pocket.py` and the [full 1,595,736,064-byte recording](validation/0.8.7/b1i.md#芬兰实录). Both FGI cases accept `GNSSCOPE_FGI_B1I`. The short case reads only 52,000,000 bytes. |
| `b1i-fgi-ui` | Rune row comparison, BDT, MEO ranges, reacquisition and health after restart with the IQ offline | macOS and Pillow. Include `b1i-fgi-full` or supply `--component-results DIR` pointing to its parent output directory. No LabSat recording is needed. |
| `b1i-rollover` | Synthetic D1 IQ with BCH errors, unhealthy and inconsistent satellites, MEO and IGSO ranges and PVT over a BDT week boundary | NumPy, `b1i_pvt`, pinned `pocket.py` and [BKG 2017/240 BDS NAV](validation/0.8.7/b1i.md). Only the independent transmitter reads the NAV file. |
| `component-ui` | Rune B1I and L1C runs, keyboard navigation, offline replay, queue, presets and row-by-row CSV comparison. Also checks lock rejection, measured profiles, a 140 ms clock with a short final epoch, and filtered positions against the same raw ranges. | macOS, Pillow, LabSat L1 IQ and INI. Supply `--component-results DIR` containing successful `l1c-motion`, `l1c-no-nav`, `b1i-sjtu` and `b1i-rollover` outputs, or select all four checks in the same invocation. [Original acceptance](validation/0.8.7/workbench.md). |
| `l2c-full` | `l2c`, `l2c-ui`, `l2c-core`, `l2c-export` | macOS desktop, matching `l2c_pvt`, L2C recording and legacy fixtures. Checks restart with IQ offline and runs negative controls against fresh CSVs. |
| `cnav-quality` | One change per run, preset reload and exact CSV rerun | macOS, 0.8.5 or later and both complete LabSat 4 recordings. L2C uses the default policy. L5 explicitly uses Research to exercise ranging on this unhealthy recording. |
| `cnav-tuning` | G28 over 627 ms, then converted real IF, 140 ms publications, measured taps, one-sample tail, preset, restart, comparison and serial rerun | macOS, 0.8.7 or later and the two LabSat 4 recordings. Also run `cargo test --release --locked -p gnss-core --test cnav_config -- --include-ignored` for outages, tracking, input clocks and independent execution modes. |
| `cnav-filters` | Raw, Hatch and Kalman solutions, actual admission, residuals, strict health, reset at interruptions and matching offline export | macOS, both LabSat 4 files, plus `--healthy-iq FILE --truth CSV` from the [dynamic L5 fault simulation](validation/0.8.7/cnav.md). The static case has no recovery interval. |
| `s4` | Independent L2C CNAV, range, position and velocity comparison | NumPy, SciPy and the eight-satellite reference. Combine with `l2c-core` or `l2c-full` for fresh CSVs. Standalone use requires `--epochs` and `--obs`. |
| `l5` | `l5-strict`, `l5-research`, `l5-l1-reference` | macOS and the short L5 sky recording. The strict profile also exercises L2C comparison. `--reference DIR` adds the independent G28 checks. |
| `l5-healthy` | Strict synthetic input, replay and optional truth checks | macOS, `--healthy-iq FILE`, optional `--truth CSV`. Include truth for error estimates. |
| `l5-archive`, `long-exports` | Separate 30 min and 2 h synthetic archive and export tests | macOS, Cargo, `/usr/bin/time -l`. Archives need Git, rustfmt, Clippy, cached dependencies and `sandbox-exec`. Long exports compare full and streaming CSV and JSON and inspect figures and HTML. |
| `l5-faults` | Archive, seal, database, replay and export failures | macOS, `hdiutil`, an unprivileged user, the desktop, `l5_replay` and adjacent `l5_navigation`. Uses private disk images. Inspect any `cleanup.json` after interruption. |
| `upgrade` | Launch the previous and current apps against a copied L5 library | `--previous EXE --upgrade-library DB`, closed with a selected L5 run and all sidecars. Run separately on V01 and V02. |

The launcher looks for the desktop and examples under `target/release/` or `$CARGO_TARGET_DIR/release/`. Use `--binary`, `--l2c-core` and `--l5-replay` for other paths. For a macOS bundle select the executable inside `Contents/MacOS/`. Smoke, upgrade and comparison exports expect the version in [the desktop manifest](../crates/gnsscope/Cargo.toml). Pass `--expect-version 0.8.4` to test a known 0.8.4 build from another checkout. Use the version without `v`.

### Results

The default output is `target/qa/run-…/`. Optional `--out target/qa/NAME` must name a new descendant without symlinks or `..`. Retain failed attempts and choose a new name on retry. Existing standalone scripts keep their legacy command lines. Some also accept CI temporary directories. `--plan` checks paths, required arguments, platform and selected tools. Runtime checks verify data, versions and output contents.

| Exit | Meaning |
| ---: | --- |
| 0 | All selected checks `passed`, or all prerequisites `ready` in plan mode. |
| 1 | At least one `failed`, including invalid fixtures, incomplete evidence or a failed child process. |
| 2 | Invalid command, `missing` prerequisites or `not_run` checks with no other failure. A failed dependency blocks its consumers. |

Each `summary.json` records the status of every selection. For checks that ran, it includes the command, duration and log. The `counts` field reports Rust passes and ignored tests, Python passes and skips, render counts or comparison coverage where available. `rust-workspace` includes the `rust` tests, so keep those totals separate. The launcher hashes supplied executables before and after processing. Review child summaries for optional coverage.

Each run uses an isolated `GNSSCOPE_RUNE_LIBRARY`. Logs and exports can contain local paths, recording names and coordinates. Publish only the relevant, reviewed evidence. Keep `target/qa/` out of Git and save any evidence you need before `cargo clean`.

## Fixtures

Inputs are private and excluded from Git. `GNSSCOPE_QA_FIXTURES` can point to a separate root mirroring `data/` and `target/`. It defaults to the repository root. The launcher writes results to the checkout even when inputs are elsewhere. Use absolute paths for explicit environment overrides.

| Input | Location relative to the fixture root or override |
| --- | --- |
| CTTC | `data/2013_04_04_GNSS_SIGNAL_at_CTTC_SPAIN/` with the same-stem `.dat` and `.nmea`, plus `brdc0940.13n`. The launcher also recognizes `target/rc060/verified/data/` as a fallback. `GNSSCOPE_CTTC_IQ` takes priority. |
| LabSat 4 | `data/labsat4/File_L1C(A).dat`, `File_L1C(A).ini`, `File_L2C.dat`, `File_L2C.ini` and `File_L5.dat`. Keep the original L1 INI for `replay` so the desktop selects Int8 at 10.23 Msps. `GNSSCOPE_LABSAT4_IQ` overrides L1 for `stream`, which reads IQ directly. |
| June 2023 | `data/202306202155/Data202306202155(2).dat` or `GNSSCOPE_LABSAT_2023_IQ`. LabSat 4 has a different format and duration. |
| Dynamic L1 and packed pairs | Set `GNSSCOPE_L1_DYNAMIC="$PWD/data/l1ca/motion"` for `circle.csv`, `five.csv` and `five.dat`. The legacy default is `target/l1-truth/`. Packed tests use the `five.LS4` pair there or `GNSSCOPE_LS4_L1`, plus `data/gps_sim/` or `GNSSCOPE_LS4_DIR`. Preserve each matching INI. |
| `signals` and `l2c` | `target/rc060/v05/seed.sqlite3`, `target/rc060/pass6/l1.sqlite3`, `target/rc070/final/replay/export-candidate/observations.csv` and `target/rc070/signals/CM_28.csv`. L2C also needs `target/rc070/round3/dev-interaction/final/signal/v06/runs.sqlite3`. |
| `workspace` and `exports` | `target/rc070/round4/qa/round5-verified/runs.sqlite3` or `--library PATH`. The pre-project fixture has L1, CM, L2C and zero-input runs. Its [SHA-256](../scripts/qa_common.py) must match even after relocation. |
| Independent references | `target/rc070/signals/pocket.py` for `s1`. [The resolver](../scripts/s1_reference.py) checks the pinned hash. The direct [S1 replay](../scripts/s1_replay.sh) accepts `--reference PATH` or explicit `--fetch-reference`. Use its `Q5_28.csv` and `I5_cnav.csv` for `l5 --reference`. |
| S4 reference | `target/rc070/round4/reference/` or `--s4-reference DIR`. Keep `availability.json`, the `Gxx_frames.csv` and `Gxx_track.csv` pairs for G03, G10, G25, G26, G28, G29, G31 and G32, and the original `manifest.sha256` when available. |
| FGI Skydel L1C simulation | Put `skydelL1band_290923.iq`, `skydelL1band_290923_results.mat` and `param_skydelL1band_290923.txt` in `data/l1c/` or set `GNSSCOPE_FGI_L1C` to their directory. The [comparison](../scripts/l1c_skydel.py) verifies sizes and SHA-256 before parsing the MAT file. The receiver reads only the IQ. |

`s1` compares exact bytes using a baseline from Python 3.12.16, NumPy 2.5.5 and SciPy 1.18.1. Investigate version or floating-point differences before replacing a baseline. The recordings have a 164.68 s gap. Matching PRNs do not establish a shared clock. The [four-signal inventory](validation/0.8.7/inputs.md) separates capture metadata from broadcast time and lists positive and negative controls for each signal.

### Receiver and exports

```sh
cargo build --release --locked -p gnss-core --example l2c_pvt --example l5_navigation --example l5_replay
cargo build --release --locked -p gnss-core --example component_iq --example l1c_pvt --example b1i_pvt
python3 -B scripts/qa.py component-codes component-iq l1c-sky
python3 -B scripts/qa.py --plan l1c-skydel l1c-skydel-ui
python3 -B scripts/qa.py l1c-skydel l1c-skydel-ui
python3 -B scripts/qa.py --plan rust-workspace receiver l1-dynamic ls4 l2c-full s4 l5
python3 -B scripts/qa.py rust-workspace receiver
python3 -B scripts/qa.py l1-dynamic ls4
python3 -B scripts/qa.py l2c-full s4 --out target/qa/l2c-01
python3 -B scripts/qa.py cnav-quality cnav-tuning
python3 -B scripts/qa.py l5 --reference target/rc070/signals
```

For the same LabSat 4 L2C recording, `l2c-full` compares `l2c/recording-restart/l2c.csv` with `epochs.csv` and `obs.csv` generated in the same run directory. To inspect saved evidence use `l2c-ui --l2c-library DB` or `l2c-export --desktop CSV --epochs CSV --obs CSV`. The [independent S4 solution](../scripts/s4_reference_compare.py) checks the same IQ against a separate implementation. Use the [TEX-CUP procedure](validation/0.8.4/l2c-truth.md) to measure position and velocity against an independent antenna reference.

```sh
python3 -B scripts/qa.py s4 --epochs target/qa/l2c-01/epochs.csv --obs target/qa/l2c-01/obs.csv
cargo run --release --locked -p gnss-core --example l5_navigation -- static target/qa/static-01
python3 -B scripts/qa.py l5-healthy --healthy-iq target/qa/static-01/File_L5.dat \
  --truth target/qa/static-01/validation/truth.csv
```

The 36 s static case needs about 2.21 GB. The [L5 reproduction guide](validation/0.8.4/l5.md#reproduction--复现) covers longer dynamic, fault and mixed-health cases. Check broadcast L5 and L1 flags, policy, qualified ranges and `used` separately. Only strict requires L5 bit 54 to be zero. Research allows either value. L1 reference checks bit 52 of the same MT10 and reads only L5 IQ. All modes require a current MT10 and valid measurement timing, ephemerides and tracking. The two opt-in modes are for offline research only.

**[#33](https://github.com/Sereinme/GNSScope/issues/33) 已延期，暂未指定版本。** 需要约 5–15 分钟的 L5 天空实录，至少四颗卫星同时具备健康广播与完整有效星历，并有独立逐星观测、时间和天线真值。短实录研究模式与健康仿真分别验证策略和接收机行为，不能据此给出健康天空实录的精度结论。

## Replay and upgrades

Use checkpointed fixture copies after closing all writers. The checkers reject nonempty WAL or rollback journals. Never discard them to pass preflight. Keep a complete [backup](../GUIDE.md#back-up-and-roll-back), including any remaining SQLite companions and both L5 streams. On a disposable copy, close SQLite cleanly before using it as a seed. For each release test, preserve the old and new sets in separate directories.

```sh
python3 -B scripts/qa.py history --library "$FOUR_RUN_DB"
python3 -B scripts/qa.py upgrade --previous "$OLD_EXE" --binary "$NEW_EXE" --upgrade-library "$V01_DB"
python3 -B scripts/qa.py upgrade --previous "$OLD_EXE" --binary "$NEW_EXE" --upgrade-library "$V02_DB"
python3 -B scripts/qa.py l5-archive long-exports l5-faults
```

The variables above stand for actual executable and fixture paths. Check the selected run, replay cursor, preferences, queued jobs and sidecar bytes after restart. `l5-archive` snapshots current sources and generates a V01 fixture by default. To exercise a matching legacy archive set `L5_ARCHIVE_V01` to the directory containing `complete` and `epochs/complete`. A positional name passed directly to `l5_archive_check.py` selects the historical round-two baseline. [ADR-0003](adr/0003-sqlite-processing-run-library.md) explains V01 integrity limits, V02 verification and the V03 file clock. `cnav-tuning` exercises V03 across a three-second boundary.

## Release verification

For downloads from GitHub or the website, use `SHA256SUMS` from the same [public release](https://github.com/Sereinme/GNSScope/releases/latest). The [0.8.9 public packages](validation/0.8.9/README.md#public-checksums--正式包校验值) and the [candidate build](validation/0.8.9/README.md#候选构建与校验值) use the same filenames and have separate checksum tables.

Run the [release checklist](releases/README.md) against the actual tag. A current `gh` with `attestation verify` and read access to GitHub is required. The following example uses the reviewed 0.8.9 commit and works after a newer version becomes Latest.

```sh
python3 -B scripts/verify_release.py --tag v0.8.9 --commit baf4c3e31ecdf626aaa0987c448a3ae8f22145e2
```

With a trusted local tag you can omit `--commit`. Omit `--tag` to use the stable desktop manifest version. Add `--require-latest` at publication. The [verifier](../scripts/verify_release.py) checks the public title, stable status, tag commit, precise asset set, sizes, GitHub digests and `SHA256SUMS`. For each package it requires verified provenance for the same six subjects, source, tag push, release workflow and GitHub-hosted runner. It rechecks the tag and asset identities after download. It never installs or runs the downloads. `target/qa/release-…/` retains metadata, downloads, proof JSON and a summary. A partial transfer stays in a separate `.part` file.

Compare the [published evidence](validation/0.8.9/README.md#public-release--正式发布) with the Actions archives and verify the platform signatures and version fields separately. Run installer, simulated failure and rollback checks on disposable installations. The [project skill](../.opencode/skills/gnsscope-rune-qa/SKILL.md) summarizes the review steps.

## Device checks

Record the OS, architecture, package hash, device or display, locale, exact steps and observed result. Keep these manual results separate from offscreen rendering and scripted dialog responses.

### System accessibility

Rune can export `--tree` even when the system adapters are absent. Verify the packaged application with an accessibility client and an isolated `GNSSCOPE_RUNE_LIBRARY`. The first query enables the adapter. Read the window again after the next frame.

- In macOS Accessibility Inspector, inspect the main window and the separate Settings window. Find the eight page tabs, press New analysis, choose GPS-L2C, then open and cancel the recording picker. Check that the mode choices remain and Start analysis stays disabled without a file. Switch the language in Settings and check the names in both windows.
- On Windows, [the UI Automation probe](../scripts/windows-accessibility.ps1) runs on the second launch of each package in `windows-frame`. It looks up the Settings and Commands buttons and the General and Appearance tabs by `AutomationId`. The report records their localized names under `accessibility`. The first launch checks the title bars without querying UI Automation.
- For [#390](https://github.com/Sereinme/GNSScope/issues/390), `check-release-smoke.py` checks the PE32+ stack reserve of the installed and portable Windows executables from 0.8.9 onward. The MSVC build reserves 8 MiB for the main stack and leaves the initial commit at the linker default. The separate 0.8.0 upgrade check restores the saved tracking view twice and compares the run digest, G16, cursor, theme and language. Keep the process exit code and stderr if either launch fails.
- For [#363](https://github.com/Sereinme/GNSScope/issues/363), compare `actions-nonclient.jsonl` and `actions-captured.jsonl`. After a synchronous hit test, `queued` means Windows accepted one press and one release. Only `complete` confirms the expected window state. Maximize and restore require two consecutive matching samples within 35 seconds. On a timeout, keep the event trace and corresponding `window-*.log`. On a physical desktop, click each button once in the workbench and Settings, record the DPI and client area, and report the manual result separately.
- On Linux, inspect the same controls through AT-SPI in a desktop session with accessibility enabled. Record screen reader interaction separately from programmatic queries.

### Manual platform checks

- [#85 · 中文输入法](https://github.com/Sereinme/GNSScope/issues/85) — Compose Chinese text in search and annotations, select and cancel candidates, then save and reopen. Check focus and shortcut handling during composition.
- [#86 · 系统对话框与拖放](https://github.com/Sereinme/GNSScope/issues/86) — Use the system picker, cancel and retry, drop a real file and export to a path with spaces and Chinese characters. Check that cancellation leaves the draft and library intact.
- [#87 · 实体显示器缩放](https://github.com/Sereinme/GNSScope/issues/87) — Move the workbench and settings between displays with different scales. Check text, pointer targets, title-bar buttons, plots, resizing and restored geometry.
