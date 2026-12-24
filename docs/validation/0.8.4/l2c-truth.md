# Standalone GPS L2C on TEX-CUP · L2C 天线实测

[#36](https://github.com/Sereinme/GNSScope/issues/36) · [UT Austin TEX-CUP](https://rnl-data.ae.utexas.edu/texcup/) · [File descriptions](https://rnl-data.ae.utexas.edu/texcup/readme.txt) · [Dataset paper](https://arxiv.org/abs/2005.00709) · [Preparation](../../../scripts/l2c_texcup.py) · [Evaluation](../../../scripts/l2c_accuracy.py)

The receiver produced **934 fixes in 1,500 epochs** from a five-minute RadioLynx recording in Austin on 9 May 2019. Every position and velocity matched the independent Septentrio AsteRx4 antenna reference. This gives **62.27% coverage of the recording** and **100% coverage of fixes** for both quantities. The receiver read only the converted IQ file. The reference logs were used after processing.

停车段采用同一天线早先静止时的 210 个 RTK 固定解均值。起步后逐秒读取独立接收机的 RTK 坐标和速度，再按每个定位解的 GPS 时间插值。下表单列切换参考的 1 秒。行驶段包含再次停车，误差只统计有解历元。结果仅适用于这段实录，不能将另一份 LabSat 4 实录的伪距残差解释为位置误差。

| Interval · 区间 | Fixes | Horizontal RMS (m) | 3D RMS (m) | 3D P95 (m) | Max 3D (m) | Velocity 3D RMS (m/s) | Velocity P95 (m/s) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Parked · 停车 | 605 | 4.151 | 9.802 | 13.264 | 16.685 | 0.0395 | 0.0720 |
| Transition · 起步过渡 | 5 | 4.165 | 5.117 | 6.203 | 6.412 | 0.0667 | 0.0893 |
| Drive · 行驶 | 324 | 3.180 | 6.318 | 11.151 | 13.286 | 0.1933 | 0.3231 |
| All · 全部 | 934 | 3.842 | 8.730 | 12.957 | 16.685 | 0.1183 | 0.2502 |

## Availability · 可用率与缺口

| Elapsed time in excerpt (s) | Epochs | Receiver output |
| --- | ---: | --- |
| 0.2–54.0 | 270 | 90 tracking, 180 decoding CNAV |
| 54.2–198.8 | 724 | First fix at 54.2 s, then continuous fixes |
| 199.0–258.0 | 296 | Three measurements per epoch, no fix for 59.2 s |
| 258.2–300.0 | 210 | Continuous four-satellite fixes through EOF |

G01, G07, G17 and G30 contributed to every fix. G08 contributed to 695. All 934 fix times fell between consecutive 1 Hz reference points in GPS week 2052. None fell outside the reference or crossed a gap longer than 1 s. The comparison leaves all 566 unsolved epochs blank. No GPS timestamps were assigned to them. A `full` match in the report describes reference coverage of the available fixes.

## Antenna and timing · 天线与时标

- The [packing example](https://rnl-data.ae.utexas.edu/texcup/2019May09-rover/radiolynx/bitpacking.pdf) matches the prefix of the **May 12** rover file. On **May 9**, byte offsets 0 and 1 of each four-byte group both tracked the same seven L2C satellites in the opening three seconds. Offsets 2 and 3 tracked none. The converter uses disk offsets and verifies the May 9 excerpt digest.
- To identify the matching antenna, compare CL phase increments with AsteRx4 RINEX L2P phase increments on the same carrier frequency. Use the receiver's GPS timestamps to interpolate within continuous arcs. Difference across one second and then across satellite pairs to remove initial ambiguities and common clock terms. Exclude loss-of-lock flags, changes of arc and gaps. This test uses no position errors. For 1,430 common parked pairs the RMS values were 0.0155 and 0.0171 cycles. For 446 common drive pairs they were **0.3773 and 0.0391 cycles**. Offset **1** agrees with the AsteRx4 during turns. The pair counts include shared satellites.
- Both antenna position and velocity come from the AsteRx4. `asterx4_rtk.log` reports antenna coordinates. Require quality 4 and all three reported standard deviations below 0.05 m. Add geoid separation to mean-sea-level height. The mean ECEF position over UTC 18:02:30–18:05:59 is **(−741204.312, −5462377.181, 3197934.070) m**. The largest displacement from it during the later parked reference interval was 0.0371 m or less.
- UTC 18:02:00 corresponds to GPS week 2052, SOW 410538 after adding 18 s. The parked reference uses zero velocity from UTC 18:07:00 through 18:09:55. From 18:09:56 through 18:12:32 use each RTK position and the corresponding GPS-tagged PVTGeodetic velocity from `asterx4.sbf`. Rotate north, east and up into ECEF. Peak reference speed was 16.00 m/s. The published SBF ends eight bytes short of an unrelated block of type 4017. All 157 required velocity blocks were complete.
- The publisher describes `ground_truth.log` as an IMU trajectory. Use it only to check the time convention and axes. Its maximum separation from the RTK coordinates in the checked intervals was 0.101 m or less. The median velocity difference was 0.0567 m/s at zero shift, about 0.717 m/s at ±1 s and above 4.45 m/s at ±18 s. No lever arm or fitted time offset was applied. Reference interpolation, antenna phase effects and receiver errors all contribute to the reported differences.

## Reproduction · 复现

Use Python 3.12 with NumPy and SciPy. In a new directory `target/texcup`, save `asterx4_rtk.log`, `asterx4.sbf` and `SEPT1290.19O` from the [AsteRx4 folder](https://rnl-data.ae.utexas.edu/texcup/2019May09-rover/asterx4/) and `ground_truth.log` from [ATLANS](https://rnl-data.ae.utexas.edu/texcup/2019May09-rover/atlans/). Save bytes **3,400,000,000 through 6,399,999,999 inclusive** from [RadioLynx](https://rnl-data.ae.utexas.edu/texcup/2019May09-rover/radiolynx/radiolynx.bin) as `radio.bin`. The full 50,007,840,768-byte file is also accepted. Keep inputs and generated IQ outside Git. The excerpt plus two converted files require about 15.3 GB.

```sh
cargo build --release --locked -p gnss-core --example l2c_pvt --example l2c_tracking
python3 -B -m unittest discover -s scripts -p 'test_l2c*.py'
base=target/texcup
export RAYON_NUM_THREADS=4
for lane in 0 1; do
  dir="$base/rx$lane"
  mkdir "$dir" || exit 1
  python3 -B scripts/l2c_texcup.py convert "$base/radio.bin" "$dir/l2c.dat" --lane "$lane" || exit 1
  target/release/examples/l2c_pvt "$dir/l2c.dat" "$dir/observations.csv" > "$dir/epochs.csv" || exit 1
  target/release/examples/l2c_tracking "$dir/l2c.dat" --cl-carrier "$dir/carrier.csv" > "$dir/symbols.csv" || exit 1
done
python3 -B scripts/l2c_texcup.py identify "$base/SEPT1290.19O" "$base/rx0" "$base/rx1"
python3 -B scripts/l2c_texcup.py reference "$base" "$base/ref"
python3 -B scripts/l2c_accuracy.py --truth-only --epochs "$base/rx1/epochs.csv" \
  --truth "$base/ref/truth.csv" --max-gap-s 1 --out "$base/result"
python3 -B scripts/l2c_texcup.py intervals "$base/result/truth.csv"
```

The converter mixes the 10 MHz real samples by −151/600 cycles per sample, applies a Kaiser-windowed low-pass FIR and resamples by 1023/1000. It preserves oscillator phase and polyphase alignment across chunks. Each output contains 3,069,000,000 signed Int8 I/Q pairs at zero IF.

| File | SHA-256 on macOS arm64, NumPy 2.5.5, SciPy 1.18.1 |
| --- | --- |
| Raw 300 s excerpt | `49118510765e0de77d8a22bd0464e7157cf7f59caf11b952ac9e38014b1cf0b1` |
| Offset 0 IQ | `36c51b39baf827eaeacc173912abd8a5a5f45120317d20ebd3ab24d7bd2fea08` |
| Offset 1 IQ | `994287ece6d1f7e10824ac0ae443055765cd5e670bb05ffecd5c381e7387331c` |
| Offset 1 core epochs | `b3c1e2bbb988c4ba7f8985c933d68c219dbdcc762edec41850ff66dcc90e4426` |
| Offset 1 core observations | `70c07857a49e353e50a8dec451283547c0b0cd8eba7447768eac674e017da9d8` |

The single-thread and four-thread Release runs produced identical epoch and observation files. The isolated workbench exported 10,500 satellite rows. Position, velocity, GPS time, pseudorange and use flags agreed with the core output. On 557 unlocked rows, unavailable Doppler appears as `NaN` in the example and a blank in the workbench. The two evaluations produced byte-identical `truth.csv` files.

The two moving [synthetic controls](../../../scripts/l2c_synthetic.py) matched 55/56 and 56/56 fixes. Their position and velocity RMS values were 0.710 m and 0.0570 m/s at normal power, 0.979 m and 0.0603 m/s at lower power. The last normal-power fix fell about 1.1 ns beyond truth and was excluded. The paired LabSat test used an artificial table to exercise unequal coverage only. It yielded 334 common positions and 264 common velocities with zero same-version deltas. The original LabSat recording still has no measured antenna reference.
