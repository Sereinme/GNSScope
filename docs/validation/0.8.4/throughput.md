# GPS L1 C/A receiver throughput · 接收机实录测速

The [development snapshot](https://github.com/Sereinme/GNSScope/tree/af367485377bd44595548338720c93a8799f4cd8) ran on an Apple M5 Pro with 24 GB RAM, macOS 27.3.1 arm64, Rust 1.100.1, release profile and four workers. The [benchmark](../../../crates/gnss-core/tests/receiver_benchmark.rs) reads each file through EOF after checking its SHA-256. Timing begins after file open, just before receiver initialization, and ends after the final callback. It includes IQ reads, decoding, tracking, PVT and result checks. The OS cache was uncontrolled. Acquisition grids, desktop snapshots, SQLite and display work are excluded.

## Workloads · 测试条件

- **LabSat 4** uses 1,121,845,248 signed Int8 IQ pairs at 10.23 Msps, 1 ms reads, autonomous acquisition, no external ephemeris or position aid, and a 1 s PVT interval. The run performs 116 acquisition scans.
- **CTTC** uses 400,000,000 Int16 LE IQ pairs at 4 Msps, 20 ms reads, G01/G11/G17/G20/G32, a coarse position, the supplied `brdc0940.13n` and a 100 ms PVT interval. It performs one acquisition scan with the [CTTC regression settings](../../../crates/gnss-core/src/receiver/mod.rs) and the benchmark's channel admission criteria.

## Wall time in seconds · 实际耗时（秒）

| Recording | Serial | Parallel acquisition | Parallel tracking | Both | Both, repeat 1 | Both, repeat 2 | Median, both |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| LabSat 4 | 64.537 | 27.305 | 52.219 | 15.292 | 15.706 | 15.898 | 15.706 |
| CTTC | 2.904 | 2.730 | 2.265 | 2.096 | 2.112 | 2.164 | 2.112 |

The first four columns come from one series. Serial time divided by parallel time in that series gives the speedup. Signal duration divided by median parallel wall time gives the real-time factor. All six runs per input matched on ordered event, raw observation, PVT and final state hashes. The first converged fixes were at 47.0 s and 25.1 s of file time, respectively. Results depend on the recording, search schedule, configuration and hardware.

首页的实时倍率用信号时长除以三次双并行运行的耗时中位数。相对串行的加速比仅比较第一轮的串行与双并行耗时。LabSat 4 无外部星历和位置辅助，CTTC 已指定五星、粗略位置和 RINEX 星历。两套测试的搜索次数和采样率不同。每份实录六次运行的事件、原始观测量、定位解和最终状态摘要均一致。时间包含文件读取和接收机处理，不含工作台绘制、保存快照和写库。

## Reproduce · 复现

Use the exact local inputs identified by [the script](../../../scripts/benchmark-receiver.py). Place the RINEX file beside the CTTC IQ. The current benchmark prints a fresh `target/qa/receiver-…/` directory per invocation with `report.json` and logs. The tagged script used `target/rc070/bench/`. Use [`qa.py stream`](../../qa.md#receiver-and-exports) for one equivalence pass. The timing table needs the two extra parallel runs below.

```sh
export GNSSCOPE_CTTC_IQ=/path/to/2013_04_04_GNSS_SIGNAL_at_CTTC_SPAIN.dat
export GNSSCOPE_LABSAT4_IQ='/path/to/File_L1C(A).dat'
cargo fetch --locked
for mode in all both both; do
  python3 -B scripts/benchmark-receiver.py --workload stream --threads 4 --mode "$mode"
done
```
