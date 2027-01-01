# GNSScope Blood · Build and use the workbench

[简体中文](README.zh-CN.md) · [Overview](../README.md) · [Architecture](../docs/adr/0007-blood-workbench.md) · [Tests and benchmarks](../docs/blood/validation.md)

This guide covers `rewrite/blood` and `GNSScope 0.8.9-blood.2`. The receiver, queue, replay, plots and native window share one executable. Rust and Rune are needed only for the [reference implementation](https://github.com/Sereinme/GNSScope/tree/main) and comparisons against it.

## Build

Install Git and [Blood 0.0.28](https://github.com/anomalyco/blood/releases/tag/v0.0.28) for your platform. Keep the standard library and notices with the compiler, and add its executable to `PATH`. The [CI workflow](../.github/workflows/blood.yml) contains the exact installers, checksums and Linux packages.

| Host | Setup |
| --- | --- |
| Apple silicon | Install Xcode command line tools. The tested app targets macOS 15 or later. The packaging script also needs Python 3 and the Swift toolchain. |
| Linux x86-64 | Use Clang 19, XCB and RandR, Wayland, xkbcommon, FreeType, HarfBuzz, Fontconfig, Vulkan and [wgpu-native v29.0.1.1](https://github.com/gfx-rs/wgpu-native/releases/tag/v29.0.1.1). Install its WebGPU headers and shared library. GTK 3 supplies the file dialogs. Install a CJK font for Chinese text. |
| Windows x64 | Use the pinned PowerShell installer, Clang, MSVC build tools and the Windows SDK. Use Git Bash for the shell examples and add `.exe` to the output path and executable name. CI enables `BLOOD_UI_FORCE_WARP=1` for software rendering. |

From the repository root on this branch, fetch dependencies once and build the locked [workspace](workspace.blood). The [lockfile](package.lock) selects the upstream Windows fix for `ui.desktop` at `e6c42dd`. Keep it when building on other platforms too.

```sh
mkdir -p target
cd blood
blood --version
blood pkg fetch
blood check --frozen --all-errors
blood test --release --engine native --all-errors --frozen
blood build gnsscope.main --release --opt 3 --frozen --all-errors -o ../target/gnsscope-blood
cd ..
target/gnsscope-blood --version
target/gnsscope-blood --ui target/preview.sqlite3
```

On macOS, run `scripts/package-blood-macos.sh --skip-build` after building. Open `artifacts/GNSScope Blood.app` in Finder. The script signs this local build ad hoc with bundle ID `org.gnsscope.blood`. It replaces only the previous Blood bundle at that path. Set `BLOOD_TOOLCHAIN_DIR` to the directory containing the compiler notices if your `blood` command is a wrapper.

macOS may ask for permission when you first open recordings and companion files in Documents, Desktop, Downloads or on external drives. The default library lives in Application Support. If you put a custom library in a protected folder, a permission prompt can appear before the main window opens.

## Inspect a run

An empty library shows a simulated sky with eight satellites. In an existing library, open **Commands** and choose **Show simulated receiver example**. The preview stays in memory. **Save demo run** in the inspector runs the same scenario through the queue and creates a permanent record.

1. **Overview** opens with **G16** selected at 4.000 s. All eight satellites have lock and qualified ranges. Seven enter the fix. G03 has no residual or recorded direction, so it appears in the table only. The horizontal path uses the same scale east and north.
2. Open **Acquisition**. G16's latest search at the cursor started at 0.998 s. The arrows browse earlier and later searches for this satellite up to the cursor. **All SVs** returns to the full search history. Neither action moves the replay cursor.
3. Under **Key events**, open **G16 Confirmed loss**. The last confirmed reading is at 5.100 s. At 5.200 s all four tracking traces break. Choose **Compare satellite…** and G03 to follow both channels on the same clock. In a narrow window, select a pane by its title.
4. Jump to **Lock restored** at 6.400 s. Return to **Acquisition** for G16. The 6.398 s search found a peak at −750 Hz and lag 3,178 samples with a peak-to-mean ratio of 137.4. A detected peak and a confirmed lock are separate events.
5. In **Navigation**, check messages and ephemerides. In **Observations**, check range status. **Position** shows the selected solution, its history and signed residuals. **Compare** shows the paths and coverage of the raw WLS, Hatch and Kalman candidates. Viewing a candidate leaves the archived selection unchanged.

The outage is scripted. The example computes the acquisition grid, spectrum, correlators and solution candidates. Use **Built-in examples** for a single reference signal or a zero-input control. Examples reject external assistance.

### Read the satellite table

New runs start in **Rows**, except for CM diagnostics. Hover over a trace to preview the time, satellite and C/N₀. The table stays at the replay cursor until you click. Select a column heading to sort or use the arrows above the table to reveal other columns. Press **G** to enlarge the history and set A/B markers. **Overlay** puts traces on a single plot. **Bars** compares the current level with the run mean and peak. Each pane restores its saved mode, including the overlay used by older runs.

A dash marks a missing reading. A weak C/N₀ carries an asterisk. Between scheduled fixes, **Last fix** gives the age of the last solution. The quality strip reports only measurements and solutions at the current epoch. Pin the inspector to retain one epoch and satellite while moving the shared cursor.

### Keyboard and measurements

Use Command on macOS or Ctrl on Windows and Linux for **Mod**. The shortcuts below apply in the analysis area. In a control group, use Tab to enter, arrow keys to move and Enter or Space to choose.

| Keys | Action |
| --- | --- |
| Mod + K | Search commands or enter `G16 C/N0`, `5.2 s`, `confirmed`, `restored` or a run ID such as `#1`. A satellite query locates the nearest matching confirmed reading. |
| Mod + N / O / F / comma | New draft, open recording, find a run or open Settings. |
| Mod + 1 through 8 | Overview, Signal, Acquisition, Tracking, Navigation, Observations, Position and Compare. |
| Mod + `\` / I / B | Toggle split view, inspector or run list. Each pane keeps its own satellite, zoom and plot settings. |
| Space / ← / → / Home / End | Play or pause, step through epochs and jump to either end. On Signal, arrows select FFT bins. In the event log they select events. |
| Shift + ← / → and Mod + `[` / `]` | Step through events or navigate back and forward. Esc cancels a pending replay load. |
| A / B, `=` / `-` / `0`, X / Y / G | Set measurement points, zoom or fit, box zoom, edit the vertical axis or expand a chart where supported. |
| D / E / I / Q / R in Tracking | Delay profile, early/prompt/late, prompt I/Q, signal quality metrics or raw channel readings. |
| W / P / R in Signal | Toggle waterfall or peak hold, or reset the held peak. |

Measurements use file time or FFT bins. A gap or a change of lock segment breaks the trace. Across different components or lock segments the time difference remains meaningful, but the value delta is withheld. Raw mode is local to one pane. It cannot confirm lock or qualify a range.

## Process a recording

Choose **New analysis**, open a file and check the detected settings. You can drop files on macOS, Windows or X11. On native Wayland use the file picker or paste paths with Mod + Shift + V. The workbench checks the recording in the background. An editing draft, the active job and the selected replay can refer to three different files.

Enter the sampling rate in **Hz**, divisible by 1,000, and the signed intermediate frequency in Hz. Choose interleaved signed I/Q (`iq8`, `iq16`) or signed real IF (`real8`, `real16`). The 16-bit formats are little-endian. Keep real IF clear of DC and Nyquist to separate its mirror. A native `.LS4` requires a supported single-channel Int8 I/Q recording and a unique matching INI alongside it. Select L1 C/A or L1C explicitly on the shared L1 carrier.

| Signal | Rate in Msps | Default output interval | Important choice |
| --- | ---: | ---: | --- |
| `L1CA` | 1.023–80 | 1,000 ms | In Position, set a recording date or full GPS reference week if automatic time is unavailable. |
| `L1C` | 4.092–40 | 200 ms | Tracking L1CD and L1CP can produce at most one range per satellite. |
| `L2C` | 2.5–32 | 200 ms | Use CM/CL for positioning. The `--preview` diagnostic needs one PRN, zero IF and 10.23 Msps Int8 I/Q. |
| `L2C --preview` | 10.23 | 20 ms | `GPS-L2CM` reports one satellite's search and tracking. The recording can be unpacked or in the supported `.LS4` format. |
| `L5` | 22–80 | 200 ms | Keep `strict` for normal use. `research` and `l1_reference` are for offline research only. |
| `B1I` | 4.092–40 | 200 ms | Select BeiDou PRNs C01–C63. D1 and D2 have separate decoding paths. |

For positioning, leave **PRNs** blank or omit `--prns` to search the full constellation. To select satellites, use a comma-separated list such as `G03,16,G28` or `C01,C06`. The prefix is optional and case-insensitive. GPS accepts G01–G32 and BeiDou accepts C01–C63. A duplicate, an out-of-range number or a prefix from the other constellation stops the request before it reaches the queue.

To inspect CM tracking, select **L2C**, enable **CM diagnostic only** and enter a single PRN. The CLI equivalent is `target/gnsscope-blood --run cm.sqlite3 L2C recording.dat --preview --prns G28`. Open **Navigation** for the prompt and event times, Doppler and phase error. This mode omits CL, CNAV, ranging and position. Turn the switch off to run `GPS-L2C` positioning.

An event's `event_sample` gives the code origin, or the start of the scan for a search. `decision_sample_exclusive` identifies the first sample outside the required input. A peak starts a trial. A later confirmed lock establishes recovery. The last short publication may show the same integration twice. Count unique prompt origins when comparing with a tracking reference.

For GPS L1 C/A, `--date YYYY-MM-DD` or `--week N` expands the broadcast week. Automatic dating can use a UTC stamp in the recording metadata or one adjacent RINEX file with matching broadcast data. A conflicting week can leave position and seconds of week available without resolved UTC.

Supplying ephemerides is a separate choice. `--nav FILE` selects an uncompressed RINEX navigation file. New desktop drafts enable fallback to nearby navigation files by default. On the CLI, enable this fallback with `--discover-nav` or read `GNSSCOPE_RINEX_NAV` with `--env-nav`. Use `--resolve-ms` to allow integer-millisecond range corrections of up to ±2 ms.

For a quick recording check, the following command matches the 100 s CTTC case when the [test recording](../docs/qa.md#fixtures) is present. It sets an approximate position and a week, with no external ephemerides.

```sh
cttc=2013_04_04_GNSS_SIGNAL_at_CTTC_SPAIN
target/gnsscope-blood --summary L1CA "data/$cttc/$cttc.dat" \
  --rate 4000000 --layout iq16 --if 0 --prns 1,11,17,20,32 \
  --position 41.2747,1.9875,60 --week 1734 --interval-ms 100 --budget 5 --no-grid
```

Use `--scan` for acquisition, `--receive` for text updates, `--jsonl` for full epochs or `--summary` for counters. These commands leave the run library untouched. `--profile` retains measured delay profiles. On receiver input, `--no-grid` omits acquisition images and spectrum data, and `--raw` disables Hatch and Kalman. For an archived run, replace `--summary` with `--run DATABASE` and omit `--no-grid` to keep those diagnostics.

## Compare and export

On **Compare**, pin the reference run, select another run and step between matched file times. The reference freezes the publications available at pin time. The two files can have different sample rates and GPS start times. Only equal elapsed times pair. Expand the settings difference to see what changed.

![The same L5 recording at 31.8 s. Both runs lock six satellites. Strict admits no ranges. Research admits six and uses five.](../docs/blood/images/compare-en-light.png)

The example shows why the health policy matters. The two runs have the same mean C/N₀ and the same six locks. MT10 marks L5 unhealthy. The strict run has no eligible ranges. The research run uses five satellites while preserving their original flags.

Close the workbench before using the same library from the terminal. From the repository root, create a fresh library and reproduce the demo. Keep the shell variables for the next block. Epoch indices in the CLI start at zero. `--replay` takes an absolute **sample number** instead.

```sh
g=target/gnsscope-blood
out=$(mktemp -d target/blood-demo.XXXXXXXX)
db="$out/demo.sqlite3"
"$g" --run "$db" --example demo
"$g" --verify "$db" 1
"$g" --replay "$db" 1 20800000
"$g" --incidents "$db" 1 --evidence > "$out/incidents.jsonl"
"$g" --export "$db" 1 solutions "$out/solutions.csv"
"$g" --plot "$db" 1 cn0 "$out/g16.svg" --prn G16
"$g" --plot "$db" 1 acquisition "$out/peak.json" --prn G16 --epoch 63
"$g" --render "$db" "$out/loss.png" 1 loss-split 1568 1000 en dark G16 --epoch 51
```

The run contains 120 epochs and 100 fixes. The window numbers epochs from 1. The archive and CLI use indices from 0. The G16 loss at sample 20,800,000 appears as **Epoch #52** and has index 51 and event slot 0. Its adjacent confirmed readings have indices 50 and 63. For `--render`, use `overview` for the saved mode or select `overview-rows`, `overview-overlay` or `overview-bars` explicitly.

Use `--export` for observations, solutions, frames, events, symbols, acquisition or the full `jsonl` stream. `--plot` and `--figure` select SVG, vector PDF, 300 dpi PNG, CSV or JSON by extension. Use a new destination on a filesystem that supports hard links. `--help` lists the available plot and metric names.

Choose **Experiment comparison** to study two to eight completed runs, or one with independent truth. To check reproducibility, run the same demo a second time and compare both archives.

The optional `--prn` filter applies to channel metrics. A prefix must match every selected run. In a mixed GPS and BeiDou comparison, a bare `4` selects G04 in GPS runs and C04 in BeiDou runs. These are different satellites. Omit the filter for all channels.

```sh
"$g" --run "$db" --example demo
"$g" --compare "$db" 1,2 "$out/study.html"
"$g" --figure "$db" 1,2 "$out/strength.pdf" --metric Cn0
"$g" --recompute-report "$db" "$out/study.html" "$out/checked.html"
cmp "$out/study.html" "$out/checked.html"
```

File time is the default. `--gps` selects GPS time. For a fixed position use `--ecef X,Y,Z` in metres or `--truth` with a CSV headed `x_m,y_m,z_m` and one row. A moving reference uses `gps_week,gps_sow,x_m,y_m,z_m` in strictly increasing time order. The reader accepts up to 128 MiB and interpolates gaps of at most two seconds. If any run uses L5, use file time and static truth only. Cross-run height and position differences are unavailable for L5.

The HTML is readable offline. Recalculation needs the archived runs and, for a moving reference, the original CSV as the last argument. It checks the record and reference digests and requires byte-identical HTML. Reports from `0.8.9-blood.1` retain their original version when recomputed. Reports contain recording names, settings and coordinates. Review them before sharing.

## History and backup

Imported Rune CM histories open on **Navigation** because Rune saved Doppler and phase without C/N₀. Later visits restore the saved view. The default **Overview** graph, A/B readings and figure export use Doppler for these records. With G28 selected, enter `G28 coherence` in the command palette to inspect a confirmed lock. For native Blood CM runs, use `G28 squared coherence`. The `lock` column stores the displayed quantity for each source. Figure presets keep the style but clear the axis limits when switching between the two quantities.

Rune retained up to 32,768 prompts and 4,096 events. The page flags incomplete history. A finished search with no candidate remains a completed task with an empty observation table and no selectable epoch. The original event names are available in the events CSV under `detail`.

**Keep the closed database with every adjacent `<database>.run-<id>/` folder.** Each folder contains `records` and `index`. Keep original IQ, INI, navigation and truth files separately for reprocessing. On macOS the default is `~/Library/Application Support/GNSScope/blood-runs.sqlite3`. On other platforms the app uses `GNSScope/blood-runs.sqlite3` in the system state directory. Set `GNSSCOPE_BLOOD_LIBRARY` to a full database path or pass `--ui DB` for an isolated library.

- `--queue DB INPUT` enqueues work. `--batch DB` drains the queue. `--run DB INPUT` does both, including any earlier queued work. A settings error stops the command before it opens the library. Recording availability is checked again when the worker starts. A missing file leaves a failed run that you can inspect.
- `--jobs DB` opens the queue and lists IDs. Like the workbench, it marks jobs left active by a previous process as interrupted. Verification, replay, screenshots, exports and comparisons open an existing library for inspection and leave job states unchanged. Reprocessing begins at the start of the recording with a new ID.
- **Runs and projects** lets you group a recording, override a single run, mark favorites, filter and add notes. **Presets and layouts** separates receiver settings from the view. Loading a layout on a different recording clears file-specific markers and axis limits.
- For a Rune library, close Rune cleanly and retain its `.l5-<id>` folders. From Commands, choose **Import Rune history**. The source is read-only. Verify the selected run before making an independent Blood copy. Legacy V01 L5 data lacks payload checksums. V02 and V03 include CRC checks. Missing fields stay unavailable. Never discard a pending SQLite WAL to force an import.

For example, after setting `rune` to a closed Rune database and `id` to a completed run from `--rune-list`, use these commands with the separate Blood library above.

```sh
"$g" --rune-list "$rune"
"$g" --rune-verify "$rune" "$id"
"$g" --rune-import "$rune" "$id" "$db"
"$g" --jobs "$db"
```

`--save-preset` writes a portable Blood preset. `--save-rune-preset` writes compatible Rune settings when representable. Use `--load-preset PRESET.json FILE` in place of the signal and file.

For a job tied to one input, `--preset` prints the full configuration, including its path. Keep the emitted field names when editing values. `--config` rejects unknown or missing settings and accepts fields in any order. This example checks a generated signal without touching the queue.

```sh
"$g" --preset --example reference --prns G04 > "$out/reference.json"
"$g" --summary --config "$out/reference.json"
```

See the [command parser](desktop/commands.blood), [input limits](receiver/config.blood) and [validation record](../docs/blood/validation.md) for details.
