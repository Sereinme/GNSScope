# L1 C/A correlation profiles · 跟踪相关峰

The following crops show two consecutive stored epochs from G31 on a LabSat 4 recording. Each profile uses one full millisecond of IQ. The second frame adds the optional dashed ideal reference. The PCPS acquisition grid and the tracking history have different time bases and play no part in this calculation.

| Run 2 · G31 | 52.479 s · sample 536860170 | 52.626 s · sample 538363980 |
| --- | --- | --- |
| English | ![Measured profile](en-profile.png) | ![Next epoch with ideal reference](en-next.png) |
| 简体中文 | ![实测峰形](zh-profile.png) | ![下一历元叠加理想峰](zh-next.png) |
| Δ ratio | +0.10569 | +0.25370 |
| Delta (I) | +0.09707 | +0.24755 |
| Ratio (I) | +0.92105 | +1.06215 |

[First profile CSV](correlator-taps.csv) · [Settings and sample coverage](correlator-taps.json) · [Six rows from the SQM export](sqm-two-epochs.csv)

## Reading the values · 复核读数

For each channel, use the original code and carrier replica at the start sample. Integrate the complex correlation at each offset. Negative offset follows Early. Positive offset follows Late. The standard grid spans −1 to +1 chip in 0.10 chip increments. The larger markers use the loop taps at −d, 0 and +d even if d lies between grid samples. The screen divides magnitudes by the maximum across the grid and loop taps. CSV retains the original receiver units. A curve joins saved measurements only. The ideal reference never enters the export or receiver.

| Dimensionless reading | Definition | Example with E = 8, P = 10, L = 4 in magnitude and signed I = (−5, −6, −2) |
| --- | --- | ---: |
| Δ ratio | `(abs(E) − abs(L)) / abs(P)` | +0.4 |
| Delta (I) | `(IE − IL) / IP` | +0.5 |
| Ratio (I) | `(IE + IL) / IP` | +1.16667 |
| E−L % | `100 × (abs(E) − abs(L)) / (abs(E) + abs(L))` | +33.33% |

Δ ratio is the amplitude convention used in GNSScope. Positive values indicate stronger Early. The signed metrics preserve the Prompt I sign. All three SQM series require a confirmed lock at the same epoch, including in raw mode. Each absolute denominator must exceed `1e−6 × max(1, abs(P), abs(E), abs(L))`. An absent or invalid input leaves a gap. DLL error remains a separate quantity in chips. These diagnostics alone cannot establish multipath or spoofing. For context see [IEEE Access](https://doi.org/10.1109/ACCESS.2018.2875948) and [Sensors](https://doi.org/10.3390/s17071579).

实测曲线使用跟踪积分窗起点的码相位、载波相位及其步进。保存的是同一积分窗内逐点计算的复相关值。图上早支路在左，晚支路在右。Δ ratio 为正表示早支路更强。同相指标保留符号。原始通道可显示试跟踪期间的相关点，SQM 仍须确认锁定。旧记录只要有有效的三点幅度就能计算 Δ ratio。同相分量缺失时另两项留空。失锁期间断线，恢复后从新有效历元继续。

To reproduce the first Δ ratio, take the `y` values from the first three data rows of the [CSV](correlator-taps.csv). The loop stores Early and Late magnitudes as `f32`. The other `Magnitude` rows come from the stored grid I/Q pairs. Rounding the components separately can change the last digits, even at the same delay.

复算第一帧时取 CSV 前三行数据中的环路幅度。`(27700.09375 − 21998.74609375) / 53941.99143795522 = 0.10569405215244536`。网格的 `Magnitude` 行由已保存的 I/Q 重新求模，两种保存方式的舍入顺序不同。复算两项同相指标时，用 JSON 中的 `early_late_i` 和 CSV 中的 `prompt_i`。

## Receiver and replay checks · 接收机与回放

- A symmetric generated signal and a delayed replica exercise the peak and secondary maximum. The next loop output matches the unmonitored control. A separate calculation uses the original IQ, per-sample trigonometry and direct PRN indexing for 12 windows of 61 complex G31 taps. The maximum absolute error across 732 taps was `4.021 × 10⁻¹⁰` receiver units.
- The LabSat 4 L1 file contains 1,121,845,248 complex Int8 samples at 10.23 Msps. The standard grid yielded 22,369 profiles over 1,346 stored epochs, 489 of which have a position. Serial and parallel snapshots matched byte for byte. Removing the optional profile fields reproduced the complete sampling-off snapshot, including events, original tracking and PVT. JSON grew from 49,740,973 to 61,741,283 bytes (+12,000,310 bytes, 24.1%).
- On the first 3 s of that file, we saved and reloaded the receiver preset for each grid before processing. Each of the 21, 31, 41 and 61 point grids produced 21,245 profiles over 899 epochs. All 446,145 complex taps at shared offsets matched exactly. Every center tap matched Prompt. With sampling off, the preset and decoded snapshot matched 0.8.5.
- Each additional profile stores two signed Early/Late `f32` values and 21, 31, 41 or 61 complex `f32` pairs. The 32 MiB budget covers these values per run. It excludes JSON encoding, allocation overhead and previous measurements. Profiles are stored whole in epoch and channel order. Once the budget is exhausted, subsequent tracks carry `profile_limited`. A small-budget regression exercises that exact boundary. The receiver never archives IQ.
- The [Rune check](../../../scripts/check-tracking-profile.py) verified processing, pause, resume, playback, PRN switch, single step, time ruler drag, two panes, 540 × 520 and 1568 × 900, both languages, both themes, the ideal overlay and the inspector. During live processing the local build held sample `76694310` across two paused frames and advanced to `143209770` after resuming. The replay export comprised 66 correlation rows and 4,038 SQM rows. A pre-feature copy retained the three original taps. The settings and snapshot digests were unchanged in both copies.
- At 2.081 s, G31 lacked a confirmed lock. The normal view disabled tap export. Raw channels exposed the measured taps with all three SQM values set to `null` in JSON. Stepping to 2.085 s restored a confirmed lock and Δ ratio `+0.09031`. The first and final stored epochs had no G31 taps and displayed a separate missing-sample message.
- We tested single steps at window widths of 999–1,001, 1,079–1,081 and 1,499–1,501 pixels. When G31 and G28 appeared side by side, both panes showed the same absolute sample. Narrow analysis areas displayed the pane switcher. Switching on the ideal reference left all five exported files for each of the profile and SQM charts byte-identical.

### Packaged app · 候选包复验

The [arm64 candidate](https://github.com/Sereinme/GNSScope/actions/runs/51967028522/job/160673130903) processed the full recording in a copy of a 0.8.5 library. With sampling off, the saved settings and snapshot matched the original bytes. With 21 points, removing the 22,369 new `profile` fields recovered the same snapshot. After restart the two original records and both new runs remained intact.

| G31 during processing | Elapsed time | Absolute sample | Δ ratio |
| --- | ---: | ---: | ---: |
| Running | 2.037 s | 20838510 | −0.06869 |
| Running | 2.634 s | 26945820 | −0.05505 |
| Paused, two frames | 3.089 s | 31600470 | +0.13010 |
| Resumed | 3.834 s | 39221820 | −0.13550 |

表中各帧取自候选包处理文件时的界面。按绝对样本号回查已完成记录，检查器和 SQM 读数均与对应历元一致。暂停位置取决于处理进度。对前三秒实录另做五次回放，选中 G31 在 2.999 秒的同一积分窗，每次导出五种格式。

| Grid | Coverage (chip) | Step (chip) | CSV rows | Δ ratio | Delta (I) | Ratio (I) |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Off | E / P / L | — | 3 | −0.13858 | — | — |
| 21 | ±1.0 | 0.10 | 66 | −0.13858 | −0.14235 | +1.12821 |
| 31 | ±1.5 | 0.10 | 96 | −0.13858 | −0.14235 | +1.12821 |
| 41 | ±1.0 | 0.05 | 126 | −0.13858 | −0.14235 | +1.12821 |
| 61 | ±1.5 | 0.05 | 186 | −0.13858 | −0.14235 | +1.12821 |

Each CSV contains the three loop taps and one row per grid point for each of magnitude, I and Q. Across 21,245 profiles per grid, all 1,975,785 complex values in the 21, 31 and 41 point grids matched the 61 point grid at their respective offsets. This count includes the 446,145 standard-grid values above.

### Independent SQM check · 独立复算

For each satellite, the three series cover the same 1,346 epochs. We matched the CSV to the snapshot by absolute sample and PRN, restored the stored `f32` components and evaluated the three formulas above in double precision. The largest absolute difference across all 7,878 valid values was `1.11 × 10⁻¹⁶` (rounded). The remaining 198 values were blank.

| Satellite | Valid epochs | Unconfirmed lock | No observation | SQM rows |
| --- | ---: | ---: | ---: | ---: |
| G31 | 1,309 | 28 | 9 | 4,038 |
| G28 | 1,317 | 21 | 8 | 4,038 |

对同一段实录的 G31 和 G28，按卫星和绝对样本号核对三项 SQM 指标。两星合计 8,076 行，失锁或尚未确认锁定的 147 行和未采样的 51 行都留空。[批量清单修复](https://github.com/Sereinme/GNSScope/pull/295)后，单图 JSON 原文完整保留在清单中。G31 在 52.479 秒的 Ratio (I) 为 `0.9210541985440631`，两处的末位一致。

### Processing time · 处理时间

The measurements below predate the [control changes](https://github.com/Sereinme/GNSScope/pull/298). The receiver code stayed unchanged. On the same Mac and recording, median parallel processing time rose from 15.696 s to 16.891 s with the default 21 point grid (+7.6%). We alternated the order of the two runs in each pair. The standard grid took 68.551 s in serial mode. Every repeat produced the same snapshot for its grid.

| Parallel processing | Pair 1 (s) | Pair 2 (s) | Pair 3 (s) | Median (s) |
| --- | ---: | ---: | ---: | ---: |
| Off | 15.284 | 15.862 | 15.696 | 15.696 |
| 21 points | 16.547 | 17.878 | 16.891 | 16.891 |

An earlier series overlapped other checks. Paired times were 22.34, 21.55 and 26.62 s with sampling off and 17.63, 20.41 and 27.70 s with the standard grid. The serial run took 95.74 s. We excluded these runs from the medians above.

表中数据取自控件调整前的独立测时。同一台 Mac 上按相反顺序交替测量，三轮并行处理的中位耗时从 15.696 秒增至 16.891 秒，约增加 7.6%。该结果仅适用于本机和这段实录。调整控件后再次验证了串并行快照一致性。与其他验收任务同时进行的测试均未计入中位数。

## Reproduce · 复现

Use a fresh output directory for each run. See [QA fixtures](../../qa.md#fixtures) for the recordings. Timing depends on machine load and the stored epoch count.

```sh
export GNSSCOPE_LABSAT4_IQ="$PWD/data/labsat4/File_L1C(A).dat"
cargo test --release --locked -p gnss-core --lib profile_ -- --include-ignored --nocapture
GNSSCOPE_PROFILE_TIMINGS=1 cargo test --release --locked -p gnsscope profile_ -- --include-ignored --nocapture --test-threads=1
cargo build --release --locked -p gnsscope
python3 -B scripts/qa.py replay --out target/qa/profile-replay
python3 -B scripts/check-tracking-profile.py --binary target/release/gnsscope --library target/qa/profile-replay/replay/history.sqlite3 --out target/qa/profile-measured --live
```
