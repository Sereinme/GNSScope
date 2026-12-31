# GNSScope Blood · Validation and benchmarks

[Build and run](../../blood/README.md) · [中文验收摘要](validation.zh-CN.md) · [中文操作指南](../../blood/README.zh-CN.md) · [Architecture](../adr/0007-blood-workbench.md) · [Reproduce the checks](#reproduce-the-checks)

`0.8.9-blood.1` is an independent offline receiver and workbench on `rewrite/blood`. The [Blood executable sources](https://github.com/Sereinme/GNSScope/tree/8ae53c46d2563d36a75f2b3a334d7c31ee6f983a/blood) and [Rust reference](https://github.com/Sereinme/GNSScope/tree/81ad7afaf6cf73247ee23c690c89b09e4e78da06/crates) build separately. Both process one signal family per run. The existing release remains on `main`.

**Reading the results.** The checks distinguish errors against known truth, differences between receivers and cases where the receiver must withhold a fix. First fix is measured from the start of the recording. Wall time covers process startup through exit. The two alternative L5 health policies are for offline research only. L1C positioning accuracy was measured in simulation.

## Receiver results

The [receiver checks](../../scripts/blood_qa.py) cover **21 configurations** across five families. Each row uses a single reference pass. The totals are 12,320 published epochs, 2,664 frames, 46,620 qualified ranges, 7,327 fixes and 1,237,108 exported symbols. The same recording can appear under several configurations. A published epoch can contain tracking data without a scheduled PVT attempt. A fix means that the receiver selected a solution at that epoch.

| Signal and case | Input | Epochs | Frames | Ranges | Fixes | First fix in file (s) |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| L1 C/A `cttc` | CTTC sky, broadcast ephemerides | 1,000 | 75 | 3,750 | 750 | 25.1 |
| L1 C/A `l1ca-sky` | LabSat 4 sky | 110 | 153 | 728 | 81 | 29.0 |
| L1 C/A `l1ca-motion` | Simulated motion, raw WLS, LS4 | 300 | 240 | 1,315 | 263 | 37.0 |
| L1 C/A `l1ca-filtered` | Same motion, Kalman | 300 | 240 | 1,315 | 263 | 37.0 |
| L1C `l1c-motion` | Eight simulated GPS satellites | 115 | 8 | 108 | 18 | 19.6 |
| L1C `l1c-sky` | LabSat G28 sky | 549 | 0 | 0 | 0 | — |
| L1C `skydel` | External Skydel simulation | 600 | 72 | 0 | 0 | — |
| L2C `s4` | Eight LabSat 4 satellites | 549 | 64 | 2,672 | 334 | 43.2 |
| L2C `texcup0` | TEX-CUP lane 0 | 1,500 | 145 | 5,736 | 906 | 54.2 |
| L2C `texcup1` | TEX-CUP lane 1 | 1,500 | 132 | 5,319 | 934 | 54.2 |
| L2C `l2c-packed` | Static simulation, LS4 | 1,000 | 120 | 5,600 | 700 | 48.2 |
| L5 `l5-strict` | LabSat 4 sky, strict | 300 | 54 | 0 | 0 | — |
| L5 `l5-research` | Same sky, research only | 300 | 54 | 1,002 | 167 | 26.8 |
| L5 `l5-l1_reference` | Same sky, L1 health reference | 300 | 54 | 1,002 | 167 | 26.8 |
| L5 `l5-static` | 36 s strict simulation | 180 | 30 | 510 | 85 | 19.2 |
| L5 `l5-dynamic` | 90 s strict simulation with outages | 450 | 78 | 1,050 | 115 | 19.2 |
| L5 `l5-sustained` | 300 s strict simulation | 1,500 | 294 | 8,430 | 1,405 | 19.2 |
| L5 `l5-packed` | Static simulation, LS4 | 1,000 | 256 | 6,320 | 790 | 24.2 |
| B1I `sjtu` | Shanghai sky | 300 | 502 | 602 | 99 | 40.4 |
| B1I `finland` | Finnish sky | 307 | 53 | 830 | 184 | 24.8 |
| B1I `rollover` | Simulated BeiDou week change | 160 | 40 | 331 | 66 | 19.0 |

### What the comparisons establish

- **GPS L1 C/A.** An independent implementation of IS-GPS-200 Table 20-XIV checked 750 CTTC words, 1,530 LabSat words and 2,400 words per motion configuration. On the [five-satellite motion input](../validation/0.8.4/l1-dynamic.md), maximum 3D errors were 9.487 m with raw WLS and 4.915 m in the filtered configuration. The configurations also differ in acquisition settings. The maximum transmit-time error was 8.091 ns. The [time checks](../../scripts/blood_clock_qa.py) verified automatic dating, a date, a manual week, ambiguous and conflicting input, and stale INI rejection. Explicit, discovered and environment-supplied CTTC RINEX gave the [same 870 fixes](results/clock.jsonl). Broadcast data took over for 750 of them.
- **GPS L1C.** The [moving simulation](../validation/0.8.7/l1c.md) produced 18 six-satellite fixes. Maximum errors were 0.314 m in 3D, 0.0558 m/s in velocity and 1.004 ns in clock time. Both G28 components remained locked for all 549 sky epochs, with overlay phase reported for 543. This file supplied no validated CNAV-2 frame. On [Skydel](../validation/0.8.7/skydel.md), all 72 reference frames matched. Of 7,200 observation rows, 5,602 failed the time consistency check, 1,345 awaited a frame and 253 lacked lock. Neither input produced a spurious range or fix.
- **GPS L2C.** S4 matched 19,200 CNAV bits and 200 ephemeris fields against the independent fractional-code reference. The maximum frame start difference was 0.8052 samples. Across 66 matched epochs and 528 ranges, maximum differences were 14.802 m in pseudorange after matching time origins, 13.720 m in position and 0.1866 m/s in velocity. These are differences between processing methods. On [TEX-CUP](../validation/0.8.4/l2c-truth.md), the checks matched 200,428 CM symbols and 198,198 CL prompts across 196 arcs. Both lanes were compared with the same AsteRx4 trajectory. The 3D position RMS differences were 11.571 m and 8.179 m, and velocity RMS differences were 0.124 and 0.118 m/s. The antenna identification test supports lane 1 for direct accuracy claims.
- **GPS L5.** All 12 MT10 messages on the short sky input reported unhealthy L5 and healthy L1. Each policy matched 2,700 G28 I5 bits. `strict` withheld every range. `research` and `l1_reference` each qualified 1,002 ranges and used 835 in 167 five-satellite fixes. `l1_reference` reads the L1 flag in the same L5 message. Both modes retain the broadcast flags and carry a research-only label. Maximum 3D errors in the 36, 90 and 300 s strict simulations were 0.334, 0.354 and 0.411 m. The [injection tests](../../scripts/blood_l5_qa.py) also checked [11 weak-signal, interference and negative cases](results/l5.jsonl), seven tail lengths and four schedules.
- **BeiDou B1I.** Relative to the Rust outputs on the [Shanghai and Finland recordings](../validation/0.8.7/b1i.md), maximum 3D differences were 0.0535 m and 0.1128 m. These comparisons establish agreement with the prior receiver. The separate rollover simulation produced 58 fixes in BDT week 608 and eight in 609. It corrected eight BCH errors and withheld measurements with unhealthy, unavailable accuracy or inconsistent time flags. Maximum 3D error against the simulated position was 0.993 m.

The [component check](../../scripts/component_reference.py) compared every chip and waveform sample for [32 L1CD, 32 L1CP, 10 B1I D2 and 53 B1I D1 components](results/components.json), including L1CO and NH20 where applicable. It uses a pinned [PocketSDR revision](https://github.com/tomojitakasu/PocketSDR/tree/696404b6712cb8e7e9bb85b6b14e089bbc90e88e). The generated CNAV-2 check tables also matched the pinned source in both languages.

### Determinism and sample boundaries

Each case runs with four workers, then in each of three other configurations. The script hashes every byte of the complete JSONL stream, including soft symbols, measurements, events and solution candidates. The 21 cases disable grid and spectrum capture. Worker order and chunk size must leave each digest unchanged on the tested machine. The [per-case data](results/receiver.jsonl) includes these digests. Its `seconds` field includes JSON output and Python parsing, so use the dedicated benchmarks below for throughput.

| Search | Tracking | Workers | Read block |
| --- | --- | ---: | --- |
| Parallel | Parallel | 4 | Signal default |
| Serial | Serial | 1 | 37 ms |
| Serial | Parallel | 4 | 17 ms |
| Parallel | Serial | 4 | 59 ms |

The three [LS4 and unpacked IQ pairs](../validation/0.8.4/labsat4.md) also produced byte-identical outputs over their full lengths. The 200 s L2C and L5 static pairs had mean 3D errors of 0.6491 and 0.2475 m. For [real IF](../../scripts/blood_cnav_qa.py), G28 at 20.46 Msps L2C and 61.38 Msps L5 produced 24 publications each in all four modes, with 140 ms intervals and a one-sample tail. The tail retained the last measured profile, contributed one new sample and emitted no spectrum or symbol. Across [24 L2C and 23 L5 locked readings](results/real-if.jsonl), maximum edge differences from Rune were 0.349 and 0.6685 samples. A [separate spectrum test](../../scripts/blood_signal_qa.py) checked five sample layouts against NumPy.

## Receiver benchmarks

The [benchmark driver](../../scripts/blood_benchmark.py) runs two processes in turn, the Blood `--summary` command and a [small Rust adapter](../../scripts/blood_reference.rs) linked against unmodified `gnss-core`. Each pair uses identical IQ, sample limits, PRN scope, output interval and four receiver workers. Every process starts fresh. The driver warms up each implementation once per recording, alternates order over three measured pairs, and checks the sample count and stability of the results after every launch. Wall time includes startup, file reads, conversion, acquisition, tracking, navigation and PVT. Both runs omit the desktop and archive. Recording-dependent filesystem caching is part of this warm test.

The host was an Apple M5 Pro with 15 CPU cores and 24 GiB RAM running macOS 27.3.1 on arm64. Blood 0.0.28 used `--release --opt 3 --frozen`. Rust 1.100.1 built the locked release core and optimized adapter. The [trial data](results/benchmarks.jsonl) gives all wall times, CPU times, maximum resident set sizes and binary digests. Each RSS number is the median of the per-process peaks from `wait4`, in decimal MB. The speed ratio is median Rust time divided by median Blood time. Values above 1 favor Blood.

| Workload | File (s) | Rust (s) | Blood (s) | Speed ratio | Rust RSS (MB) | Blood RSS (MB) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| CTTC L1 C/A with RINEX | 100.000 | 2.020 | 1.717 | 1.177× | 9.98 | 14.29 |
| LabSat L1 C/A | 109.662 | 15.103 | 9.322 | 1.620× | 25.64 | 26.51 |
| LabSat L2C, full PRN bank | 109.662 | 7.005 | 7.274 | 0.963× | 40.22 | 44.43 |
| LabSat L5 strict, full PRN bank | 59.963 | 8.727 | 9.082 | 0.961× | 88.70 | 97.88 |
| L1C motion | 23.000 | 7.431 | 2.821 | 2.634× | 145.31 | 47.37 |
| Shanghai B1I | 59.992 | 8.917 | 3.130 | 2.849× | 14.88 | 14.81 |

Blood finished four of the six workloads sooner. Its largest memory reduction was on L1C motion, where peak RSS fell by 67.4%. On the full L2C and L5 searches, Blood took 3.8% and 4.1% longer and used 10.5% and 10.3% more peak memory. The L2C and L5 correctness cases above restrict the PRN list to known satellites. The timings here include searches for undetected satellites. Three pairs describe this host and these files, with normal system activity and a warm filesystem cache.

### First fix and coverage

| Workload | Rust fixes | Blood fixes | Rust first fix (s) | Blood first fix (s) |
| --- | ---: | ---: | ---: | ---: |
| CTTC L1 C/A with RINEX | 750 | 870 | 25.1 | 13.1 |
| LabSat L1 C/A | 63 | 81 | 47.0 | 29.0 |
| LabSat L2C, full PRN bank | 334 | 334 | 43.2 | 43.2 |
| LabSat L5 strict, full PRN bank | 0 | 0 | — | — |
| L1C motion | 18 | 18 | 19.6 | 19.6 |
| Shanghai B1I | 99 | 99 | 40.4 | 40.4 |

Recording time and computation time answer different questions. The CTTC benchmark enables RINEX on both sides. Blood decoded five valid subframe 1 messages by 13.0431 s and used the five RINEX orbits at 13.1 s. Rust first reported two timed satellites at 19.1 s and five at 25.1 s. On LabSat, Blood had subframes 1–3 for all nine satellites by 28.523 s. Rust had four complete orbits at 29 s, when its solution failed to converge. It reached nine at 47 s. The Rust callback only fires for emitted PVT results. Its callback count cannot be equated with every Blood publication.

The implementations use different synchronization, FFT and estimation paths. Blood uses double-precision acquisition, including on L2C and L5 where the reference uses single precision. This changes some peak-to-mean ratios. The timings compare these two complete receivers on the listed inputs. They cannot isolate a compiler or language effect. In the raw summaries `simulated` identifies a built-in example. The L1C motion test uses an externally generated IQ file, so the receiver reports `simulated: false` even though the underlying trajectory is synthetic.

## History, reports and desktop

| Check | Observed result |
| --- | --- |
| [Queue and archive](../../scripts/blood_library_qa.py) | Verified promotion, cancellation, interruption, ID retirement, readback without IQ, checksums and failed writes. The CTTC run used 9,442,047 bytes of compressed epoch records. Exports contained 5,000 observation rows, 1,000 solution rows, 75 frames, 91 events, 24,495 symbols and five acquisition rows. |
| [Rune import](../../scripts/blood_history_qa.py) | 381 checks across generated cases and seven closed libraries. The [16 existing runs](results/history.jsonl) contained 11,723 epochs and 1,244 fixes. Source digests were unchanged. Bad seals, missing segments, mismatched snapshots, live journals and invalid index fields failed without publishing a completed copy. |
| [Presets](../../scripts/blood_preset_qa.py) | Rune versions 1–19, 27 round trips with the reference application and 52 malformed inputs. The generated-only test uses 22 round trips. |
| [Experiments](../../scripts/blood_experiment_qa.py) | Eight-run comparison, 17 statistics and ten plots. Static and moving truth, time windows, escaped Unicode names, source corruption and trajectory changes were checked. Two earlier HTML reports reproduced byte for byte. |
| [Figures](../../scripts/blood_figure_qa.py) | 93 commands covering 35 diagnostic plots, ten experiment plots and SVG, PDF, PNG, CSV and JSON. Series, matrix coordinates, signed arms, gaps and non-overwrite behavior were checked against decoded records. |
| [Workbench](../../scripts/blood_desktop_qa.py) | 64 distinct rendering cases with both languages and themes. Tests covered 540 × 520 and 1568 × 900 layouts, settings at 490, 669 and 670 px, linked cursors, pinning, delayed replies, loading cancellation and deletion. |
| [macOS windows](../../scripts/blood_window_qa.py) | An instrumented copy of the Blood workspace exercised three AppKit sessions at 1180 × 706 points with 2× backing scale. The checks cover composition events, hover, private file drag data, resizing, appearance, settings, closing during a read and restart. |
| [Packaged macOS app](../../scripts/blood_bundle_qa.py) | LaunchServices opened the signed app three times against a temporary library. A second writer was rejected. The empty preview left no job. The queued demo produced 120 epochs and 100 fixes. A separate launch recovered index 51 at 5.2 s, with an unchanged job and byte-identical archive files. |

The [demo checks](../../scripts/blood_examples_qa.py) followed the G16 lock, loss and restoration at 5.1, 5.2 and 6.4 s. The offline preview, signed application and CLI agree on the event indices. The demo scripts the outage. The reference-signal and zero-input controls check acquisition, frequency sign and false locks separately. The [recording checks](../../scripts/blood_recording_qa.py) exercised 25 cases, including incompatible physical layouts and ambiguous sidecars.

The signed macOS executable reproduced all [14 guide images](images/) byte for byte on this host. For the 12 demo views the library contained `demo`, `reference` and `zero`, in that order. With G16 selected, the render arguments were `overview 1568 858` at index 39, `loss-split 1568 1000` at 51 and `grid-split 1568 900` at 63. The two policy comparisons used `compare 1568 1000` at index 158 of the L5 research run with the strict run as baseline. Adding an extra run changes the visible sidebar.

### Long replay

The [long archive check](../../scripts/blood_long_qa.py) imports two independent six-channel synthetic Rune V02 archives, verifies each epoch, recomputes aggregate statistics, and checks the original files after use. A missing C/N₀ occurs at each 257th epoch. Zero Doppler and confirmed lock must survive every gap. A 75 dB-Hz peak at epoch 1,999 must remain visible. The importer requires a checksummed intermediate record with explicit JSON `null` and the corresponding event `NaN` before it accepts that historical encoding.

| Simulated duration | Epochs | Valid C/N₀ | Missing C/N₀ | Mean (dB-Hz) | Peak (dB-Hz) |
| --- | ---: | ---: | ---: | ---: | ---: |
| 30 min | 9,000 | 53,790 | 210 | 37.29906 | 75.0 |
| 2 h | 36,000 | 215,160 | 840 | 37.29615 | 75.0 |

The [interaction probe](../../blood/desktop/probe.blood) warms each view with six pointer movements, then measures workbench updates. A missed budget means more than 16.67 ms per update. These are latency measurements inside the application. Physical display refresh rate, compositor scheduling and input-to-photon latency require separate measurements. On [CTTC](results/desktop.json), the 95th percentiles across 150 updates per view were 3.193 ms for Overview, 3.060 ms for Tracking, 1.944 ms for Acquisition and 2.133 ms for Signal. All 600 updates stayed within budget. Eight additional local replay selections exercised 992 updates without a miss.

On the two-hour replay, three interleaved rounds of 60 updates per page compared [Blood before the plot cache changes](https://github.com/Sereinme/GNSScope/commit/a572293607584f99a30e5568deb211427543c1b5) with the final Blood build. The [measurements and image digests](results/long.jsonl) include each round. The table shows the median of the three medians and the largest round P95. Seven renders of G28 covering both a missing reading and the peak were byte-identical between builds. Preferences were unchanged. These timings cover pointer movement after opening the run.

| Page | Earlier median (ms) | Final median (ms) | Earlier max P95 (ms) | Final max P95 (ms) | Earlier over budget | Final over budget |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Overview | 16.629 | 4.677 | 17.276 | 5.188 | 82 / 180 | 0 / 180 |
| Tracking | 17.149 | 4.429 | 18.554 | 5.188 | 113 / 180 | 0 / 180 |

### Platform coverage and limits

The [three-host CI run](https://github.com/Sereinme/GNSScope/actions/runs/53022159572) passed on macOS 15, Ubuntu 24.04 and Windows Server 2025. Each host passed 143 native tests with zero skips, 293 generated history checks and the generated workbench cases. The macOS job used the packaged app. Linux checked GTK 3 open, save and cancel, clipboard and Xdnd on a private Xvfb display. Windows used WARP and checked OLE registration and paired file paths, product identity and embedded icons. Software-rendered CI updates exceeded 16.67 ms on Linux and Windows. Those jobs establish functionality only.

- The application has a local ad hoc macOS signature. The branch has no notarized release or production installer. The stable release and its updater are separate.
- Native Wayland window drops are unavailable in the pinned Blood window layer. Use the file chooser or paste paths. Physical Windows and Linux display scaling, live file-manager drags and interactive input-method behavior still need device checks. The AppKit automation uses synthetic events.
- The [June 2023 LabSat file](https://github.com/Sereinme/GNSScope/issues/11), a sustained [healthy L5 sky recording with independent truth](https://github.com/Sereinme/GNSScope/issues/33) and a complete L1C sky positioning reference were unavailable. No accuracy claim for those cases follows from the simulations or research policies.
- The [reference QA](../qa.md) passed `source desktop`, `rust-workspace receiver l1-dynamic ls4 l2c-core s4 s1`, `profile`, `l5-archive`, `l5-faults` and upgrades of separate V01 and V02 library copies. The Rust workspace had 806 passes and 61 default ignores. The overlapping library and binary subset had 727 passes and 14 ignores. Python reported 125 passes without skips. Rune had 12 smoke and 868 native render checks. These figures describe separate suites and should not be summed.

## Reproduce the checks

Build from the [locked workspace](../../blood/README.md#build) first. Run from the repository root with Python 3.11 or newer, assertions enabled and a fresh output directory. On Windows set `PYTHONUTF8=1` and use `target/gnsscope-blood.exe`. Keep original IQ, reference files, completed libraries and journals untouched. The QA scripts use temporary directories under `target/qa`.

### Public checks

The [CI workflow](../../.github/workflows/blood.yml) runs these checks without private recordings. Desktop rendering requires the host graphics libraries.

```sh
export BLOOD_THREADS=4
g=target/gnsscope-blood
python3 -B scripts/blood_examples_qa.py --binary "$g"
python3 -B scripts/blood_recording_qa.py --binary "$g"
python3 -B scripts/blood_library_qa.py --binary "$g"
python3 -B scripts/blood_history_qa.py --binary "$g"
python3 -B scripts/blood_preset_qa.py --binary "$g"
python3 -B scripts/blood_experiment_qa.py --binary "$g"
python3 -B scripts/blood_desktop_qa.py --binary "$g" --frames 12
```

With NumPy and Pillow installed, also run the generated spectrum, L5 and publication checks. On Linux the separate `bash scripts/blood_panels_linux.sh` check needs the Xvfb tools in CI.

```sh
python3 -B scripts/blood_signal_qa.py --binary "$g"
python3 -B scripts/blood_l5_qa.py --binary "$g" --determinism
python3 -B scripts/blood_figure_qa.py --binary "$g"
```

In an interactive macOS session, check the native events and the signed application separately. The packaging command replaces the previous Blood preview in `artifacts/`. The `--launch` test creates a temporary sibling of the normal data directory under Application Support. A custom library under Documents can require macOS file consent before the first window appears. Without `--launch`, the last command checks the signature, resources, localized usage descriptions and version without opening a window.

```sh
python3 -B scripts/blood_window_qa.py --binary "$g" --repeats 3
scripts/package-blood-macos.sh --skip-build
python3 -B scripts/blood_bundle_qa.py --launch
```

### Recordings and independent references

Install NumPy and SciPy. Set `GNSSCOPE_BLOOD_DATA` if the [recording and reference tree](../qa.md#fixtures) lives outside `data/`. The exact case definitions and required companion files are in [`CASES` and `inputs()`](../../scripts/blood_qa.py). A plan lists missing files and dependencies without processing IQ. `ready` indicates that prerequisites are present. To check one case replace `all` with a name from the table above.

```sh
python3 -B scripts/blood_qa.py --binary "$g" --plan all
python3 -B scripts/blood_qa.py --binary "$g" --determinism all
python3 -B scripts/blood_clock_qa.py --binary "$g"
python3 -B scripts/blood_cnav_qa.py --binary "$g"
python3 -B scripts/blood_library_qa.py --binary "$g" --recording cttc
python3 -B scripts/blood_experiment_qa.py --binary "$g" --recording l1c-motion
python3 -B scripts/blood_experiment_qa.py --binary "$g" --recording l5-research
python3 -B scripts/blood_desktop_qa.py --binary "$g" --recording cttc --frames 150
```

For the real IF comparison, pass `--reference` and the Rune `cnav-tuning` output directory to `blood_cnav_qa.py`. Without it the script converts the LabSat recordings locally and checks the four Blood modes. For the pinned code comparison, set `S1_REFERENCE` to `python/sdr_code.py` from the PocketSDR revision above and `GNSSCOPE_CNAV2_LDPC` to its `src/sdr_ldpc.c`. Both checks validate the source digests.

```sh
mkdir -p target/qa
out=$(mktemp -d target/qa/blood-check.XXXXXXXX)
python3 -B scripts/component_reference.py --blood "$g" --out "$out/components"
python3 -B scripts/gen_cnav2_ldpc.py "$GNSSCOPE_CNAV2_LDPC" --blood --check
```

For the Rust comparison, install the stable Rust toolchain and run `cargo fetch --locked` once. Run the benchmark with the other jobs stopped. It builds the release reference offline. To trace LNAV arrivals for diagnosis, run a separate single round with `GNSSCOPE_BENCH_TRACE=1` and the case names `cttc l1ca-sky`. Leave tracing disabled for timing.

```sh
python3 -B scripts/blood_benchmark.py --binary "$g" --threads 4 --rounds 3 --warmup 1
```

### Existing libraries

Use closed QA copies. Set `rune` to the Rune executable, `history` to a checkpointed Rune database, and `long` to the directory containing `1800/library.sqlite3` and `7200/library.sqlite3` from the Rune [long export test](../qa.md#replay-and-upgrades). Repeat `--rune` for additional source databases. A suffix such as `:1,2` selects specific completed IDs. The optional `--before` argument to `blood_long_qa.py` accepts an earlier Blood executable for interleaved timing and byte-identical screenshot checks.

```sh
python3 -B scripts/blood_preset_qa.py --binary "$g" --rune "$rune"
python3 -B scripts/blood_history_qa.py --binary "$g" --plan --rune "$history"
python3 -B scripts/blood_history_qa.py --binary "$g" --rune "$history"
python3 -B scripts/blood_long_qa.py --binary "$g" --rune "$long" --plan
python3 -B scripts/blood_long_qa.py --binary "$g" --rune "$long" --rounds 3 --frames 60
```

### Local build identities

| File | SHA-256 |
| --- | --- |
| Blood CLI used for the receiver, archive and performance checks | `4037afe677dd3f1b473e0720b682c0c10cb626542a913dfad1e81e19bb7088e3` |
| Locally signed application executable | `6ed91633917ba5182fcc662117f2ebf32c1313a71b640c1e7132a41f609f6d53` |
| Rust benchmark adapter built from this branch | `5fe17dd07ffe90f1330360d26e108a3ed0e1b2d706120a020ea781d818b7e39c` |
| Blood replay reference before the plot caches and asynchronous index load | `963335a7c231df046e3022f6322dce77e2c89146fa87b70e976f18fa439d05b3` |
