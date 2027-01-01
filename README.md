# GNSScope Blood

[Build and use the workbench](blood/README.md) · [Architecture](docs/adr/0007-blood-workbench.md) · [Receiver tests and benchmarks](docs/blood/validation.md) · [简体中文](README.zh-CN.md)

GNSScope processes recorded GPS and BeiDou samples on your computer. Follow one satellite from its first correlation peak through tracking and message decoding to the measurements used for position, velocity and time.

The `rewrite/blood` branch builds **0.8.9-blood.2** with [Blood 0.0.28](https://github.com/anomalyco/blood/releases/tag/v0.0.28). The receiver, archive, analysis tools and native desktop run in one executable. The [stable Rust and Rune version](https://github.com/Sereinme/GNSScope/tree/main), [downloads](https://github.com/Sereinme/GNSScope/releases/latest) and [stable user guide](GUIDE.md) remain available separately.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/blood/images/overview-en-light.png">
  <img src="docs/blood/images/overview-en-dark.png" width="100%" alt="The eight-satellite simulation at 4.0 seconds. G16 is selected in the signal history, sky plot, table and inspector. Eight ranges qualify and seven enter the solution.">
</picture>

## Try it without a recording

Install the [host prerequisites](blood/README.md#build) and run these commands from the repository root. On Windows use `gnsscope-blood.exe` for the output and launch commands.

```sh
mkdir -p target
cd blood
blood pkg fetch
blood build gnsscope.main --release --opt 3 --frozen --all-errors -o ../target/gnsscope-blood
cd ..
target/gnsscope-blood --ui target/preview.sqlite3
```

An empty library opens a 12-second simulation with **G16** selected at **4.000 s**. Overview shows the position and sky plot alongside the horizontal path. Each row aligns one satellite's C/N₀ history with its measurements at the cursor. G03 has a qualified range, but only the other seven satellites enter the fix.

Open **Acquisition** to inspect G16's **0.998 s** search while the cursor stays at 4.000 s. In **Key events**, select **G16 Confirmed loss** at **5.200 s**, then **Compare satellite…** and G03. The gap in G16 lasts **1.200 s**. Jump to **Lock restored** at **6.400 s** to inspect the new **6.398 s** search. The demo scripts the outage and computes the correlation grid, spectrum and solution candidates. Choose **Save demo run** in the inspector to create a run you can annotate and export.

| [Tracking during the outage](blood/README.md#inspect-a-run) | [Acquisition at recovery](blood/README.md#inspect-a-run) |
| --- | --- |
| <picture><source media="(prefers-color-scheme: light)" srcset="docs/blood/images/loss-en-light.png"><img src="docs/blood/images/loss-en-dark.png" alt="A gap in G16 strength, Doppler and tracking loops beside uninterrupted G03 readings."></picture> | <picture><source media="(prefers-color-scheme: light)" srcset="docs/blood/images/acquisition-en-light.png"><img src="docs/blood/images/acquisition-en-dark.png" alt="G16 correlation heatmap and surface at the detected peak, with code delay and Doppler slices."></picture> |

## Process recorded samples

Choose **New analysis** and select a raw IQ or real IF file, or a supported single-channel LabSat 4 `.LS4` with its matching INI. Check the waveform, rate and signed IF before starting. Each run processes one signal family. Live SDR and joint positioning are outside this version's scope.

| Signal | What to inspect | Evidence on this branch |
| --- | --- | --- |
| GPS L1 C/A | LNAV parity, reference week, optional RINEX, satellite exclusions | 750 fixes on CTTC without external ephemerides and 81 on LabSat 4 |
| GPS L1C | Data and pilot lock, overlay, CNAV-2 and time checks | 18 six-satellite fixes in motion simulation. G28 sky data verifies tracking and overlay only. |
| GPS L2C | CM symbols, CL phase and CNAV | 334 fixes on LabSat 4 S4 and 906 / 934 on the two TEX-CUP inputs |
| GPS L5 | Q5 lock, I5 messages, MT10 health, range eligibility and use | Strict health checks reject all ranges on the short sky recording. The five-minute simulation yields 1,405 fixes. |
| BeiDou B1I | D1 and D2, BCH, BeiDou time and stand-alone PVT | 99 fixes in Shanghai and 184 in Finland |

L5 defaults to `strict`. Both `research` and `l1_reference` are for offline research only. Sustained positioning on healthy L5 sky data with independent truth remains unverified. [See the numerical results, limits and six paired performance measurements.](docs/blood/validation.md)

## Replay and compare

The eight pages share a timeline. Each pane keeps its own satellite, plot settings and zoom. Pin an epoch in the inspector, jump to another event or open a completed run while the queue processes the next recording. Compare two runs at matching file times or build a [reproducible experiment](blood/README.md#compare-and-export) with up to eight runs. Export a vector figure, a 300 dpi PNG, the underlying series or an offline HTML report.

Blood uses `blood-runs.sqlite3` and adjacent `.run-` directories. **Keep the database and its run directories together.** [Import Rune history](blood/README.md#history-and-backup) from a closed library to create a separate Blood copy. Reprocessing always creates another run.
