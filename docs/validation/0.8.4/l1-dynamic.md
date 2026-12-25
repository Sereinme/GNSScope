# GPS L1 C/A dynamic cold start · 动态冷启动对时

[#171](https://github.com/Sereinme/GNSScope/issues/171) · macOS arm64 · Release · [Regression](../../../crates/gnss-core/tests/l1_dynamic_time.rs) · [Fixture generator](../../../scripts/l1_dynamic_fixture.py)

The clean five-satellite recording produced no accepted fix on the original receiver at either of the first two starting samples below. With the corrected bit clock, both starts produced 251 consecutive fixes from second 49 to second 299. Every accepted solution used five satellites. All four Raw WLS runs and their four filtered counterparts needed **zero integer-millisecond corrections**. These results describe a controlled simulation.

## Measurement and decision rules · 核对方法

Each LNAV bit spans 20 C/A code periods. The receiver counts from the detected transition, discards the incomplete bit at synchronization and follows the unwrapped code phase across integrations. A bit can span 19, 20 or 21 receiver steps. A decoded HOW identifies the boundary at the end of its subframe. The time attached to the end of the current integration already includes fractional code phase. The NCO fallback adds the phase to whole codes only.

After a brief loss the receiver reuses the tracked Doppler only when the last time-tagged bit edge is at most one second old and the frequency is in the new acquisition bin. A recent bit edge can bridge up to six seconds with at most 0.1 ms phase disagreement. Beyond that the channel waits for a new HOW. A PVT epoch with no ranges clears the last accepted position and filter state.

Without a position prior or a continuing fix, four independent ranges determine four unknowns with no redundant constraint. The receiver checks the satellites retained by WLS after filtering and exclusions. It reports `Need 5 sats` for a four-satellite start and `No valid start` for an inconsistent start with five or more satellites. Aided and continuing four-satellite solutions remain subject to the usual checks. The stationary Doppler retry still requires at least six independent satellites. The altitude, post-fit residual and velocity limits are unchanged.

## Results · 验证结果

The table reports maxima over every decoded HOW, every raw range and every accepted Raw WLS fix with both filters off. Offset is in complex samples. File time starts at the chosen offset. Absolute reference time includes the offset. The two unshifted runs matched on ordered event and observation digests.

| Offset | Read size and execution | HOWs | Ranges | Fixes | First fix | HOW error | Transmit time error | 3D position | 3D velocity | Corrected GPS time error |
| ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 0 | 1 ms serial | 233 | 1,393 | 251/299 | 49 s | 101.223 ns | 25.553 ns | 8.6663 m | 0.3845 m/s | 30.443 ns |
| 0 | 37 ms parallel | 233 | 1,393 | 251/299 | 49 s | 101.223 ns | 25.553 ns | 8.6663 m | 0.3845 m/s | 30.443 ns |
| 2,537 | 13 ms parallel | 237 | 1,417 | 251/299 | 49 s | 102.969 ns | 22.934 ns | 14.2471 m | 0.3830 m/s | 39.872 ns |
| 37,829,961 | 17 ms parallel, forced loss | 109 | 629 | 91/150 | 41 s | 101.223 ns | 19.791 ns | 6.9757 m | 0.3842 m/s | 26.426 ns |

The regression checks the end sample of each integration, common receive time across channels and a 150 ns tolerance on HOW edges rounded to the nearest 200 ns sample. Raw transmit times must agree within 100 ns. **Zero accepted fixes** exceeded the test bounds of 25 m, 0.6 m/s and 100 ns. These bounds check this fixture only. The original start crossed four code phase wraps. Bit synchronization occurred at five distinct times between 5.456 and 7.535 s. The 2,537-sample shift caused six four-satellite candidates at 43–48 s, all rejected.

The loss test drives all five channels to `Lost` immediately after second 60, leaving the IQ unchanged. All five were detected again in the first scan. Fixes cover 41–60 s, 63–65 s and 83–150 s. After the short bridge expired, the receiver waited for fresh time tags. It rejected four-satellite restarts at 77–82 s. The final interval contains 68 consecutive fixes.

无先验的两个完整起点在首解后均连续得到 251 个五星解。偏移 2,537 个样点时，第 43–48 秒的四星候选均提示“冷启动需五星”。强制五星失锁后，第 63–65 秒短暂恢复定位，旧时标到期后暂停，待新电文齐备才从第 83 秒持续出解。全程没有通过放宽质量门限、指定接收机搜索的卫星或输入轨迹来获得定位。

### Workbench filters · 工作台默认滤波

[#235](https://github.com/Sereinme/GNSScope/issues/235) arose when the packaged workbench opened `five.LS4` with carrier smoothing and Kalman enabled. At [f9abc57](https://github.com/Sereinme/GNSScope/commit/f9abc5763c45b1624d3ca86be2a5c7d08581c786), the selected time first exceeded the 100 ns limit at 51 s. The pseudoranges shared a receive time derived from the latest transmit time plus 75 ms. Its offset changes as the satellite moves or another satellite becomes the reference. The Doppler measurements do not include that change.

The streaming receiver now advances both filters by elapsed IQ samples. It measures the common time shift from the first accepted epoch, accounting for GPS week rollover. Hatch removes the shift in metres before integrating Doppler. Kalman removes it in seconds before predicting clock bias. Both restore the current reference for comparison with Raw WLS. A Doppler mean already covers the preceding PVT interval, so Hatch integrates it once. With instantaneous Doppler it uses the trapezoidal rule. A new tracking arc clears the affected satellite's smoother. A complete outage also clears the clock origin.

| Offset | Execution | Selected Kalman fixes | Max 3D position error | Max 3D velocity error | Max corrected GPS time error |
| ---: | --- | ---: | ---: | ---: | ---: |
| 0 | 1 ms serial | 251 | 7.9298 m | 0.3866 m/s | 19.209 ns |
| 0 | 37 ms parallel | 251 | 7.9298 m | 0.3866 m/s | 19.209 ns |
| 2,537 | 13 ms parallel | 251 | 7.7067 m | 0.3853 m/s | 19.965 ns |
| 37,829,961 | 17 ms parallel, forced loss | 91 | 9.6835 m | 0.3863 m/s | 22.061 ns |

工作台直接导入 299.9 秒的 `five.LS4`，沿用下文的捕获与跟踪参数，保持载波平滑、Kalman 和历元多普勒平均开启。按积分结束样点匹配真值，只统计 `age_ms = 0` 的新解。重启回放后，251 个五星解的原始 WLS 候选与修复前逐历元一致。最终选中解的校正 GPST 误差 RMS 从 590.701 ns 降至 18.583 ns，最大值从 1,493.958 ns 降至 19.209 ns。三维位置误差 RMS 从 5.394 m 降至 5.361 m，速率误差 RMS 约为 0.020 m/s。表中的三维速度误差由核心测试按 ECEF 速度向量计算。

## Independent reference · 独立参考

The [pinned GPS-SDR-SIM source](https://github.com/osqzss/gps-sdr-sim/tree/28ca29a6719475195e3aabd5930c4ed02d67190f) generates interleaved Int8 IQ at 5 Msps, zero IF, GPS week 2190 starting at SOW 518400. The transmitter emits G05, G13, G18, G23 and G24. The generator logs each satellite's start and end pseudoranges for each 100 ms interval, before code generation. It writes 1,499,500,000 complex samples (299.9 s). The test consumes complete one-second intervals. The [packed input check](labsat4.md) reads the entire file.

For absolute sample `s`, `t = s / 5000000`. The test linearly interpolates the logged range and compares `518400 + t − range / 299792458` to the satellite transmit time. It interpolates `circle.csv` in ECEF at the same time and uses centered differences on the 10 Hz trajectory for velocity. The simulator alone reads the RINEX navigation file. The reference evaluator alone reads the ranges and trajectory.

The receiver searches G01–G32 in one batch with 10 ms noncoherent accumulation, ±10 kHz in 250 Hz steps, a peak-to-mean threshold of 15 to suppress cross-correlation peaks and a 300 s cold scan interval. DLL and PLL bandwidths are 4 and 50 Hz. Carrier aiding and integer-ms correction are enabled. PVT runs at 1 Hz with zero RAIM exclusions, no initial position and no external ephemeris. Parallel runs use four workers.

```sh
git clone https://github.com/osqzss/gps-sdr-sim.git target/gps-sdr-sim
git -C target/gps-sdr-sim checkout --detach 28ca29a6719475195e3aabd5930c4ed02d67190f
python3 -B scripts/l1_dynamic_fixture.py target/gps-sdr-sim target/l1-truth --packed
GNSSCOPE_L1_DYNAMIC="$PWD/target/l1-truth" cargo test --release --locked -p gnss-core --test l1_dynamic_time -- --ignored --nocapture
```

The generator verifies all source inputs. Use a fresh output directory with 6 GB available for the optional packed copy. The [QA launcher](../../qa.md#receiver-and-exports) runs the same regression with `python3 -B scripts/qa.py l1-dynamic`. It picks up `target/l1-truth/` by default or reads `GNSSCOPE_L1_DYNAMIC`. SHA-256 values from the local reproduction follow.

| File | SHA-256 |
| --- | --- |
| `five.dat` | `970b3236b0c17e0c4634e700e894fed016b01c940acd09fe9b439c696dda71f8` |
| `five.csv` | `ff132713f9c38a39190e0367bee4f6e024a86eaa39700850ce8f5482adf91321` |
| `five.LS4` | `064e84f3ed7801563245e0932a97ccc2b231d31611f4c263297dd3e27f6ec998` |

## Recording checks · 实录与混合信号

The [CTTC and LabSat 4 workloads](throughput.md) retained their first fixes at 25.1 s and 47 s. CTTC produced 750 fixes in 810 PVT outputs with 3,869 raw observations. LabSat 4 produced 63 in 99 with 827 raw observations. For each input, parallel acquisition, parallel tracking and both together matched serial execution on ordered events, observations, PVT and final state. CTTC passed the 100 s replay and forced-loss checks. After loss of three channels at epoch 79, positioning resumed at epoch 105. The receiver also passed all three native `.LS4` comparisons.

The [benchmark](../../../crates/gnss-core/tests/receiver_benchmark.rs) uses Raw WLS on CTTC and enables both filters on LabSat 4. Relative to the build before #235, all four CTTC digests matched. LabSat 4 retained the same raw observations and final channel state. Its PVT digest changed with the filtered solutions, as did the event digest that includes those solutions. The recordings check continuity and reproducibility. The timing errors above use the independent simulation reference.

The original 300 s simulation with partial spoofing was run separately, with all PRNs eligible and the default acquisition scheduler. It produced 282 candidate epochs, comprising 167 `ColdStartRejected`, 60 `NeedFifthSatellite` and 55 `NonConverged`. No solution was selected. Without a labeled per-satellite scenario and trajectory this observation establishes neither accuracy nor spoofing detection performance. See [#170](https://github.com/Sereinme/GNSScope/issues/170) and [#173](https://github.com/Sereinme/GNSScope/issues/173).
