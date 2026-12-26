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

## Receiver and replay checks · 接收机与回放

- A symmetric generated signal and a delayed replica exercise the peak and secondary maximum. The next loop output matches the unmonitored control. A separate calculation uses the original IQ, per-sample trigonometry and direct PRN indexing for 12 windows of 61 complex G31 taps. The maximum absolute error across 732 taps was `4.021 × 10⁻¹⁰` receiver units.
- The LabSat 4 L1 file contains 1,121,845,248 complex Int8 samples at 10.23 Msps. The standard grid yielded 22,369 profiles over 1,346 stored epochs, 489 of which have a position. Serial and parallel snapshots matched byte for byte. Removing the optional profile fields reproduced the complete sampling-off snapshot, including events, original tracking and PVT. JSON grew from 49,740,973 to 61,741,283 bytes (+12,000,310 bytes, 24.1%).
- Each additional profile stores two signed Early/Late `f32` values and 21, 31, 41 or 61 complex `f32` pairs. The 32 MiB budget covers these values per run. It excludes JSON encoding, allocation overhead and previous measurements. Profiles are stored whole in epoch and channel order. Once the budget is exhausted, subsequent tracks carry `profile_limited`. A small-budget regression exercises that exact boundary. The receiver never archives IQ.
- The [Rune check](../../../scripts/check-tracking-profile.py) verified processing, pause, resume, playback, PRN switch, single step, time ruler drag, two panes, 540 × 520 and 1568 × 900, both languages, both themes, the ideal overlay and the inspector. A real processing pause held sample 186472440 across two frames. The replay export comprised 66 correlation rows and 4,038 SQM rows. A pre-feature copy retained the three original taps. The settings and snapshot digests were unchanged in both copies.

### Processing time · 处理时间

Three interleaved pairs on the same Mac took 22.34, 21.55 and 26.62 s with sampling off and 17.63, 20.41 and 27.70 s with the standard grid. Serial processing with the grid took 95.74 s. Other checks ran concurrently. These timings show the observed spread under load and do not establish a speedup or a fixed cost. The snapshot sizes above were identical across repeats.

同一台 Mac 上交错测量三轮，关闭采样用时 21.55–26.62 秒，默认采样用时 17.63–27.70 秒。期间有其他验收任务运行，无法用这组时间推断加速或固定开销。各轮保存的字节数一致。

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
