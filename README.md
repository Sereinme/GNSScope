<p align="center">
  <img src="docs/screenshots/home/gnsscope.png" width="100%" alt="GNSScope">
</p>

<p align="center">
  <strong>An offline GPS software receiver for macOS, Windows and Linux.</strong><br>
  Turn IQ recordings into position, velocity and time. Replay any fix to see which satellites contributed.
</p>

<p align="center">
  <a href="https://github.com/Sereinme/GNSScope/releases/latest"><strong>Download</strong></a> ·
  <a href="docs/screenshots/v080/review.gif">18-second demo</a> ·
  <a href="GUIDE.md">User guide</a> ·
  <a href="README.zh-CN.md">简体中文</a>
</p>

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/home/overview-en-light.png">
  <img src="docs/screenshots/home/overview-en-dark.png" width="100%" alt="Built-in simulation at 4 seconds. G16 is selected in the sky view, signal history and inspector. Seven of eight tracked satellites contribute to the fix.">
</picture>

## What happened to the fix?

- **Follow one satellite.** Select a PRN and scrub the timeline. Inspect the [acquisition peak](GUIDE.md#inspect-an-acquisition-peak), tracking loops, decoded navigation data and pseudorange at the same point in the recording.
- **Compare receiver settings.** Change a parameter and run the same file again. The original result stays intact. [Compare up to eight runs](GUIDE.md#reproduce-an-experiment-report) or measure errors against an independent reference.
- **Keep the measurements behind the plot.** Export SVG, PDF or PNG alongside CSV samples and JSON settings. Save an offline HTML report and [recompute it](GUIDE.md#reproduce-an-experiment-report) from the run library.

## Try it without a recording

[Download GNSScope](https://github.com/Sereinme/GNSScope/releases/latest) and open the built-in simulation. Select **G16**, then click **Confirmed loss** at **5.2 s**. Watch the tracked count drop from eight to seven. Jump to **Lock restored** at **6.4 s** and [inspect the gap in Tracking](GUIDE.md#try-it-without-an-iq-file).

For your own data, choose **New analysis** and drop in a recording. The Rust receiver processes one signal per run, entirely on your computer.

| Signal | Recording | Analysis |
| --- | --- | --- |
| [GPS L1 C/A](GUIDE.md#analyze-an-l1-ca-recording) | Int8 or Int16 LE, I/Q or real IF | Acquisition through positioning and loss-of-lock review |
| [GPS L2C](GUIDE.md#compare-gps-l2c-fixes-with-independent-truth) | Int8 I/Q, 10.23 Msps, zero IF | Position fixes or CM diagnostics for one satellite |
| [GPS L5](GUIDE.md#inspect-gps-l5-and-compare-three-bands) | Int8 I/Q, 30.69 Msps, zero IF | Q5 tracking, I5 navigation and health checks before ranging |

[L5 fixes have been demonstrated with synthetic IQ](docs/roadmap.md#gps-l5-validation). Sustained positioning on healthy over-the-air L5 recordings still needs validation.

## Build from source

With stable Rust and Git installed, run from the repository root.

```sh
cargo run --release --locked
```

[Installation](GUIDE.md#run-the-workbench) · [Backup and rollback](GUIDE.md#back-up-and-roll-back) · [Validation](GUIDE.md#validation) · [Receiver source](crates/gnss-core/) · [Roadmap](docs/roadmap.md)
