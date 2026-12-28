<p align="center">
  <img src="docs/screenshots/home/gnsscope.png" width="100%" alt="GNSScope">
</p>

<p align="center">
  <strong>An offline GPS and BeiDou software receiver built with Rust + Rune.</strong><br>
  Process recorded IQ, replay each satellite and inspect its contribution to position, velocity and time.<br>
  <strong>109.66 s of GPS data in 15.71 s</strong> · LabSat 4 L1 C/A · Apple M5 Pro · 4 receiver threads
</p>

<p align="center">
  <a href="https://sereinme.github.io/GNSScope/">Website</a> ·
  <a href="https://github.com/Sereinme/GNSScope/releases/latest"><strong>Download</strong></a> ·
  <a href="#receiver-performance">Benchmarks</a> ·
  <a href="docs/screenshots/v080/review.gif">18-second demo</a> ·
  <a href="https://sereinme.github.io/GNSScope/guide/">User guide</a> ·
  <a href="https://sereinme.github.io/GNSScope/changelog/">Changelog</a> ·
  <a href="README.zh-CN.md">简体中文</a>
</p>

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/home/overview-en-light.png">
  <img src="docs/screenshots/home/overview-en-dark.png" width="100%" alt="Built-in simulation at 4 seconds. G16 is selected in the sky view, signal history and inspector. Seven of eight tracked satellites contribute to the fix.">
</picture>

## Why GNSScope?

- **Parallel acquisition and tracking.** The Rust receiver uses Rayon to search multiple PRNs and update active DLL and PLL loops in parallel. It streams large files in a single pass and merges channel results in satellite order for reproducible fixes.
- **Eight views, one timeline.** In an L1 C/A run, move between [Overview, Signal, Acquisition, Tracking, Navigation, Observations, Position and Compare](GUIDE.md#explore-the-results). Inspect spectra, correlation peaks, pseudoranges and residuals side by side. The native Rune app runs on macOS, Windows and Linux and lets you replay earlier runs while the next file processes.
- **Compare up to eight runs.** Keep every configuration and result when you rerun a file. Measure errors against independent truth and export vector figures, raw CSV data and [reproducible offline reports](GUIDE.md#reproduce-an-experiment-report).

| [Acquisition · Code phase and Doppler](GUIDE.md#inspect-an-acquisition-peak) | [Tracking · Loss and recovery](GUIDE.md#review-a-loss-event) |
| --- | --- |
| <picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/home/acquisition-en-light.png"><img src="docs/screenshots/home/acquisition-en-dark.png" alt="Simulated G16 correlation power and two slices through the acquisition peak"></picture> | <picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/home/tracking-en-light.png"><img src="docs/screenshots/home/tracking-en-dark.png" alt="G16 signal strength, Doppler and tracking loop readouts share a gap above the navigation band"></picture> |

## Receiver performance

| GPS L1 C/A input | Wall time | Speed vs. real time |
| --- | ---: | ---: |
| LabSat 4 · 109.66 s at 10.23 Msps, autonomous search | **15.71 s** | **7.0×** |
| CTTC · 100 s at 4 Msps, five preset PRNs, coarse position and RINEX | **2.11 s** | **47.3×** |

Median of three full receiver runs on an Apple M5 Pro with four workers, excluding rendering and database writes. In the paired LabSat 4 test, parallel acquisition and tracking cut wall time from 64.54 s to 15.29 s, a **4.2× speedup**. [Method and reproduction](docs/validation/0.8.4/throughput.md)

## Try it without a recording

[Download GNSScope](https://github.com/Sereinme/GNSScope/releases/latest) and open the built-in simulation. Select **G16**, then click **Confirmed loss** at **5.2 s**. Watch the tracked count drop from eight to seven. Jump to **Lock restored** at **6.4 s** and [inspect the gap in Tracking](GUIDE.md#try-it-without-an-iq-file).

Choose **New analysis** and drop in raw samples or a [LabSat 4 .LS4 recording](GUIDE.md#import-a-labsat-4-recording). GNSScope processes one signal family per run on your computer. [Version 0.8.8](docs/releases/v0.8.8.md) gives all five signals the same configuration layout. For B1I and L1C, you can now select Int16 LE or real IF and tune the receiver.

To see when a fix occurred, open **Overview**. If GPS L1 C/A shows **Need reference week**, choose **PVT → Week source → Recording date**, enter an approximate date and run again. [Read the GPS week and UTC](GUIDE.md#read-the-gps-week-and-utc)

| Signal | Recording | Analysis |
| --- | --- | --- |
| [GPS L1 C/A](GUIDE.md#analyze-an-l1-ca-recording) | Int8 or Int16 LE, I/Q or real IF | Acquisition through positioning and loss-of-lock review |
| [GPS L1C](GUIDE.md#inspect-beidou-b1i-and-gps-l1c) | Int8 or Int16 LE, I/Q or real IF, 4092–40000 kSps | L1CD and L1CP tracking, CNAV-2 and one range per satellite at most |
| [GPS L2C](GUIDE.md#compare-gps-l2c-fixes-with-independent-truth) | Int8 or Int16 LE, I/Q or real IF, 2500–32000 kSps | CM/CL positioning or a separate single-channel CM diagnostic |
| [GPS L5](GUIDE.md#inspect-gps-l5-and-compare-three-bands) | Int8 or Int16 LE, I/Q or real IF, 22000–80000 kSps | Q5 tracking, I5 navigation and health checks before ranging |
| [BeiDou B1I](GUIDE.md#inspect-beidou-b1i-and-gps-l1c) | Int8 or Int16 LE, I/Q or real IF, 4092–40000 kSps | D1 and D2 decoding, BeiDou time and stand-alone positioning |

GPS L1 C/A and L1C share a carrier. Select the waveform explicitly. Enter whole kSps and the signed IF for [L2C and L5 positioning](GUIDE.md#configure-the-l2c-and-l5-receivers). The separate CM diagnostic requires zero-IF Int8 I/Q at 10.23 Msps.

[BeiDou sky recordings](docs/validation/0.8.7/b1i.md) yielded fixes in Shanghai and Finland. [GPS L1C positioning](docs/validation/0.8.7/l1c.md) was verified in simulation. The G28 sky recording confirmed tracking and overlay synchronization only.

L5 defaults to strict health checks. [Two research modes](docs/roadmap.md#gps-l5-validation) produced 167 fixes each on a short sky recording. Sustained positioning on healthy over-the-air L5 remains unverified.

## Build from source

With stable Rust and Git installed, run from the repository root.

```sh
cargo run --release --locked
```

[Installation](GUIDE.md#run-the-workbench) · [Backup and rollback](GUIDE.md#back-up-and-roll-back) · [Release checks](docs/validation/0.8.8/README.md#public-release--正式发布) · [Run QA](docs/qa.md) · [Receiver source](crates/gnss-core/) · [Roadmap](docs/roadmap.md)
