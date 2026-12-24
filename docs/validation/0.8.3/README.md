# GNSScope 0.8.3 validation

See the [0.8.3 release notes](../../releases/v0.8.3.md), [cross-platform candidate](#cross-platform-candidate), [local checks](#local-candidate) and [comparison with 0.8.2](#local-comparison-with-082). The earlier `0.8.3-dev.1` comparisons retain their own screenshots and timings for [icon feedback](#icon-feedback), [projects in the filter menu](#projects-in-the-filter-menu), [analysis and replay](#analysis-and-replay) and [stable updates](#stable-updates). The [published 0.8.2 packages](../0.8.2/README.md#published-packages) have a separate verification record.

## Cross-platform candidate

The [manual build](https://github.com/Sereinme/GNSScope/actions/runs/51591984942) of [dd2129e](https://github.com/Sereinme/GNSScope/commit/dd2129e2d8cec4c16ff2dfb4d4b4e8e269f4c9a9) passed all **66 [smoke checks](../../../scripts/check-release-smoke.py)** on 24 December 2026. Each package ran 11 cases, including Chinese update settings, recovery from an installation error, annotation persistence after restart and CSV export to a Unicode path. The [workflow](../../../.github/workflows/release.yml) skipped publication.

| Runner | Packages | Smoke checks | Upgrade from 0.8.0 |
|---|---|---:|---|
| [macOS arm64](https://github.com/Sereinme/GNSScope/actions/runs/51591984942/job/159459501659) | Mounted DMG | 11 | Exchanged a disposable app and read 0.8.3 in About after restart. |
| [macOS x86_64](https://github.com/Sereinme/GNSScope/actions/runs/51591984942/job/159459501739) | Mounted DMG | 11 | Repeated the exchange and restart on Intel. |
| [Windows x86_64](https://github.com/Sereinme/GNSScope/actions/runs/51591984942/job/159459501704) | Setup and portable ZIP | 22 | Inno Setup upgraded the installed copy. Its executable matched the portable build. Both installer version fields read 0.8.3. |
| [Linux x86_64](https://github.com/Sereinme/GNSScope/actions/runs/51591984942/job/159459501742) | DEB and tar.gz | 22 | APT upgraded the installed copy. The installed executable matched both archives on Ubuntu 22.04. |

Windows and Linux each passed 12 update tests and reopened the upgraded tracking view twice with the same saved run, G16 at 4.100 s, Chinese labels and the light theme. The runners used offscreen rendering with DirectX 12, Vulkan and Metal. [Display scaling](https://github.com/Sereinme/GNSScope/issues/87), [system dialogs](https://github.com/Sereinme/GNSScope/issues/86) and [input method composition](https://github.com/Sereinme/GNSScope/issues/85) still require device checks.

The arm64 runner also passed 174 receiver tests, 386 desktop tests and three [online update checks](../../../crates/gnsscope/src/updates/tests.rs). GitHub direct and `gh-proxy.com` both downloaded the public **0.8.2** arm64 DMG and verified its SHA-256 and release attestation. Both checksum fallbacks agreed. These checks used the 0.8.3 updater before the 0.8.3 release.

### Downloaded packages

Both macOS disk images passed `hdiutil verify`. Each mounted app passed strict verification of its ad hoc signature and matched the target architecture, application identifier and both 0.8.3 version fields. The apps lack Apple notarization. The Linux archives contained identical x86_64 executables. The DEB required glibc 2.35. The Windows portable ZIP and both Linux packages contained the expected READMEs and Rune licenses. The Windows installer and portable executable had no publisher signatures.

The mounted arm64 app passed the 11 smoke cases again on a Mac with outbound network connections blocked. Across the 11 local and downloaded pairs, all 4,052 element rectangles matched. Five pairs differed only in the start time shown in the sidebar or the export path in the save notification. The other six pairs matched pixel for pixel. The completed snapshot and the 960-row CSV were byte-identical.

The downloaded arm64 executable had UUID `0DEC6E5A-0CFF-3779-B9FF-4994405E907F` and SHA-256 `5dee55c580567604f1438161e0b652606ff607f24477038c3291acc247e4f053`. The [export checker](../../../scripts/check-u4-export.py) initially stopped before launch because it requires an executable inside the project. After copying the whole app under `target/` and matching all seven files against the downloaded bundle, all 12 checks passed on fresh library copies.

| Check on the downloaded arm64 build | Result |
|---|---|
| [Native rendering](../../../scripts/check-rune-workbench.py) | All 485 checks passed at 16 window sizes. Across 247,469 elements, the geometry and focus state matched the local candidate. Of the 485 image pairs, 325 matched pixel for pixel. Differences in the other 160 stayed within start times, the export path and 11 tooltips that displayed start times. |
| [Replay](../../../scripts/check-replay-interaction.py) and [workspace](../../../scripts/check-u3-workspace.py) | All 13 replay and four workspace scenarios passed. The 36 reference captures matched the local candidate pixel for pixel. All 88 [button and tooltip cases](#icon-feedback) matched the reviewed preview. |
| [Upgrade](../../../scripts/check-update-library.py) | Replacing a disposable 0.8.2 app at the same path preserved the completed run, G16 at 4.100 s, Chinese labels and light theme across two launches. V01 and V02 libraries retained their saved runs, queues and six archive files each. Both resumed at epoch 2 and reached epochs 300 and 10 respectively. |
| Experiment comparison | Five CSV exports covering 11,544 rows, their JSON files and the C/N₀ figure in SVG, PDF and PNG matched the local candidate. Recomputing the ten-figure HTML reproduced all 94,567 bytes. The upgraded copy also reproduced both [long synthetic reports](#local-candidate) without changing the source libraries. |
| Signal replay | The L1 C/A export matched all 43,072 rows. L2C yielded 334 fixes in 549 epochs and reproduced the same 4,392 rows after restart without the recording. The L5 check reproduced the local results, including zero fixes on the available recording. |

To isolate the tooltip differences, the downloaded app repeated all 93 run and queue cases using a copy of the local test's saved simulation. With the same start time, every image and the complete Rune element and accessibility trees matched, including the 11 tooltips.

### Candidate checksums

The four downloaded Actions archives matched GitHub's recorded sizes and SHA-256 digests. The six checksums below identify the files inside those archives. **For public downloads, use `SHA256SUMS` from the corresponding tagged release.**

| Candidate file | Bytes | SHA-256 |
|---|---:|---|
| `GNSScope-v0.8.3-macos-arm64.dmg` | 23,058,170 | `6987a595fd7355f6ca209fb83dc927da076448ec77000cfe77138b123412446a` |
| `GNSScope-v0.8.3-macos-x86_64.dmg` | 26,017,300 | `7be406f2fbfbf46c1723164ae935a5cdce7034714d90d8b86c0b3dc378ef6222` |
| `GNSScope-v0.8.3-windows-x86_64-setup.exe` | 14,870,087 | `dad28faa8a3f1d31a85c385efce9cb60d4300de997923e7e298dc94fa62e2911` |
| `GNSScope-v0.8.3-windows-x86_64-portable.zip` | 19,070,967 | `54f7789945390a48605af7288294f4bc73c45319e6f869d883063984205a7699` |
| `GNSScope-v0.8.3-linux-x86_64.deb` | 19,401,208 | `3bf26ac149949d4d63793b355c50bd45808123f4a3989f2624c3586b1852d417` |
| `GNSScope-v0.8.3-linux-x86_64.tar.gz` | 25,367,056 | `efafc4d55db7142b72ca0c0e4dc8ebeb804e28a96a26c14489d685e8e570d106` |

## Local candidate

The macOS arm64 build at [5dbefab](https://github.com/Sereinme/GNSScope/commit/5dbefab494e4723eaa6f7447cad51ff33eb65a8a) changed the desktop version to `0.8.3`. The release executable and the mounted application had UUID `98A5B9C2-AC46-394F-83B7-DA7C7D90FB92`. The mounted executable matched the bundled file byte for byte, SHA-256 `a692fa29cbd5de7caa0ebb5d3da9f2da5808d157fc1c554ee8d7cc3031d55334`. Use the checksums attached to a tagged release to check public downloads.

| Check | Local result |
|---|---|
| Build | Formatting, release workspace Clippy with warnings denied, 620 Rust tests including 386 desktop tests, and 37 Python tests passed. Cargo ignored 46 tests by default. The separate checks below include explicitly selected tests. |
| [Disk image](../../../scripts/package-macos-release.sh) | The image passed verification. Strict signature, architecture and both bundle version fields passed on the app and its mounted copy. The mounted copy passed all 11 [smoke cases](../../../scripts/check-release-smoke.py), including the default update permissions and failure recovery. |
| [Installation](../../../crates/gnsscope/src/updates/install.rs) | An isolated copy of 0.8.0 unpacked, exchanged with the candidate and restarted on 0.8.3. A separate automatic installation test used the signed release evidence for 0.8.1 → 0.8.2 and a renamed temporary app. |
| [Public update check](../../../crates/gnsscope/src/updates/tests.rs) | GitHub initially rate-limited the anonymous request for the attestation after the download finished. Verification stopped with `RateLimit`. After the quota reset, a direct retry verified and unpacked the [public 0.8.2 arm64 DMG](../0.8.2/README.md#published-packages). The proxy check and both checksum fallbacks agreed on the same digest. The online tests did not install the download. |
| [Upgrade](../../../scripts/check-update-library.py) | The 0.8.2 library reopened twice on G16 at 4.100 s with the same run digest, Chinese labels and light theme. V01 and V02 copies resumed at epoch 2 and reached 300 and 10. The five V01 runs, one V02 run, six sidecar files per library and both queues survived. |
| [Desktop](../../../scripts/check-rune-workbench.py) | 485 native checks, [13 replay cases](../../../scripts/check-replay-interaction.py) and [four workspace cases](../../../scripts/check-u3-workspace.py) passed. For 36 scenes the candidate and the icon preview produced identical images at one pixel per point. The [English](../../screenshots/v083/icons/measure-en.png) and [Chinese](../../screenshots/v083/icons/measure-zh.png) captures show two valid readings across the 1.3 s interval. |
| [Export](../../../scripts/check-u4-export.py) | Five CSV files matched 11,544 rows. The ten-figure HTML report covered 327 and 211 epochs. Recomputing it in a second library reproduced all 94,567 bytes, SHA-256 `cd98e7b4c9e255ada2b45e925ce7a52c4ee64e5f79dacc40ff9a736bfc2022de`. |
| [L1 C/A](../../../scripts/check-signal-replay.py) and [L2C](../../../scripts/check-l2c-pvt.py) | L1 C/A exported 43,072 rows. L2C produced 334 fixes in 549 epochs. Restart reproduced all 4,392 rows of the L2C export. |
| [L5](../../../scripts/check-l5-workbench.py) | The reference check covered 2,700 bits. The recording yielded no fixes. Of 1,800 channel rows, 798 awaited MT10 and 1,002 reported unhealthy MT10. All [29 write-failure and 29 integrity checks](../../../scripts/check-l5-write-failures.py) passed. |

The receiver crates were unchanged from 0.8.2. A separate run passed 31 of the 35 opt-in receiver tests. Serial and parallel observations, event, PVT and state hashes matched each other and the 0.8.1 reference for 400,000,000 CTTC and 1,121,845,248 LabSat 4 complex samples. The four other tests require the unavailable [June 2023 recording](https://github.com/Sereinme/GNSScope/issues/11). These checks do not establish [healthy recorded L5 positioning](https://github.com/Sereinme/GNSScope/issues/33) or resolve [dynamic L1 C/A timing](https://github.com/Sereinme/GNSScope/issues/171).

The [six-channel export benchmark](../../../scripts/benchmark-comparison-export.py) used 9,000 and 36,000 synthetic L5 epochs. The streaming CSV and JSON files matched their full exports byte for byte. A separate copy of each library reproduced the 187,410-byte and 216,783-byte HTML reports without changing the database or its six archive files. The 30-minute and two-hour windows cover saved data. [Long raw IQ processing](https://github.com/Sereinme/GNSScope/issues/46) still needs recordings.

### Local comparison with 0.8.2

The [Overview benchmark](../../../scripts/benchmark-overview.py) used the published macOS arm64 0.8.2 application and the [local candidate](#local-candidate), each with a private copy of the same five-run library. The first three scenes ran five alternating pairs. Rapid switching ran once per build. Across the 32 processes, the benchmark used 1568 × 900 pt, 1× and 60 fps. The table gives frame CPU time in milliseconds on this Mac. It does not measure physical input latency or receiver throughput.

| Scene | 0.8.2 median p95 | 0.8.3 median p95 | Highest 0.8.3 p95 | Longest 0.8.3 frame |
|---|---:|---:|---:|---:|
| Static | 4.907 | 4.775 | 4.952 | 18.932 |
| Playback | 9.463 | 7.620 | 7.839 | 19.159 |
| Playback during background analysis | 5.549 | 4.330 | 4.471 | 18.604 |
| Rapid switching while a run finished | 4.777 | 3.363 | 3.363 | 13.284 |

The median p95 ratios for static and playback were 0.973 and 0.805, both below 1.10. The fifth candidate static run, at 3.155 ms p95, is included. Every candidate run with background work stayed below 12 ms p95 and 100 ms maximum. All static runs ended at 109.662 s and playback runs at 3.513 s. Only the final request in each of 11 three-click bursts took effect. Both versions kept run 4 selected after run 6 finished. The original five runs and their snapshots were unchanged. The cause of the [earlier long frames](#workflow-replay-performance) remains open under [#15](https://github.com/Sereinme/GNSScope/issues/15).

To repeat the [benchmark](#overview-and-replay-performance), add `--legacy-baseline` for the 0.8.2 tabbed interface and choose a new output directory.

## One current run

Select a row in **Runs** to resume that analysis. The title bar shows its ID and name. Hover over a shortened name for the full text. The eight page buttons, synchronized split view and timeline operate on the selected run. Experiment comparison still accepts multiple runs. A new draft or a replay leaves the background job and its queue alone.

![Previous and current title bars for the same saved simulation](../../screenshots/v083/header-zh.png)

The baseline at [8323f3e](https://github.com/Sereinme/GNSScope/commit/8323f3e18a2b08d657d8136d518a659ca3324ba6) has the same version number as the preview. Its four full windows matched the 0.8.2 reference images pixel for pixel. Each pair uses separate copies of the same saved simulation at **4.000 s, epoch 41 of 120, run 1**. The display names are examples. The captures preserved the `analysis_runs` and `run_details` rows.

| Language and theme | Previous, 1568 × 900 pt | Preview, 1568 × 900 pt | Smaller comparisons |
|---|---|---|---|
| Chinese, light | [Full window](../../screenshots/v082/inspector-after-zh.png) | [Full window](../../screenshots/v083/workbench-zh.png) | [Header](../../screenshots/v083/header-zh.png) · [540 × 520 pt](../../screenshots/v083/compact-zh.png) |
| Chinese, dark | [Full window](../../screenshots/v082/inspector-after-dark-zh.png) | [Full window](../../screenshots/v083/workbench-dark-zh.png) | |
| English, dark | [Full window](../../screenshots/v082/inspector-after.png) | [Full window](../../screenshots/v083/workbench.png) | [Header](../../screenshots/v083/header.png) · [540 × 520 pt](../../screenshots/v083/compact.png) |
| English, light | [Full window](../../screenshots/v082/inspector-after-light.png) | [Full window](../../screenshots/v083/workbench-light.png) | |

The header strips show the previous layout above the preview. In the small windows the previous layout is on the left. At 1568 × 900 pt the analysis viewport starts at y = 80 pt, up from 112 pt. Moving mean C/N₀ into the history heading and keeping the position readout in PVT removed a second row of repeated values. The satellite table moved from y = 692.25 to 615.5 pt. **Five complete rows** fit above the timeline, up from one. Both sidebars and the timeline kept their original bounds.

At 540 × 520 pt the six summary values occupy two rows. The sky plot ends at y = 379 pt and the timeline starts at 384 pt. [Back and Forward](../../screenshots/v083/compact-history.png) leave the run ID visible. At the narrowest widths, **Commands** and the keyboard shortcuts still provide CSV export and split analysis.

## Commands and new analysis

The second comparison starts at [77316db](https://github.com/Sereinme/GNSScope/commit/77316db8202fa59d4b83f5f9f6fd3ba787d38ded), after the run tabs were removed. Both builds opened separate copies of run 1 at 4.000 s. All four baseline Overview images matched the earlier preview byte for byte. The right end of the Overview title bar now has **four buttons, down from seven**. Experiment comparison, Commands, the right sidebar and Settings stay visible. Split and focus are the first two commands for an L1 C/A replay. Focus layout adds a direct exit button. Observations keeps its download button when space permits. `Cmd+E` and `Cmd+\` still export and split from analysis pages.

| View | Previous preview | Current preview | 540 × 520 pt, previous on the left |
|---|---|---|---|
| Commands in Chinese | [Light](https://github.com/Sereinme/GNSScope/blob/77316db8202fa59d4b83f5f9f6fd3ba787d38ded/docs/screenshots/v083/commands-zh.png) | [Light](../../screenshots/v083/commands-zh.png) · [Dark](../../screenshots/v083/commands-dark-zh.png) | [Compare](../../screenshots/v083/compact-commands-zh.png) |
| Commands in English | [Dark](../../screenshots/v083/commands-before.png) | [Dark](../../screenshots/v083/commands.png) · [Light](../../screenshots/v083/commands-light.png) | [Compare](../../screenshots/v083/compact-commands.png) |
| New analysis in Chinese | [Light](https://github.com/Sereinme/GNSScope/blob/77316db8202fa59d4b83f5f9f6fd3ba787d38ded/docs/screenshots/v083/draft-zh.png) | [Light](../../screenshots/v083/draft-zh.png) · [Dark](../../screenshots/v083/draft-dark-zh.png) · [File selected](../../screenshots/v083/recording-zh.png) | [Compare](../../screenshots/v083/compact-draft-zh.png) |
| New analysis in English | [Dark](../../screenshots/v083/draft-before.png) | [Dark](../../screenshots/v083/draft.png) · [Light](../../screenshots/v083/draft-light.png) · [File selected](../../screenshots/v083/recording.png) | [Compare](../../screenshots/v083/compact-draft.png) |

At 1568 × 900 pt the previous command list occupied the 1068 × 828 pt center pane. The new dialog measures 560 × 440 pt and narrows to 508 pt at minimum width. The search row stays fixed when the results scroll or filter. Opening Commands kept both sidebars, the plots, the satellite table and the timeline in place. Their controls became inert. Clicking over Play dismissed the dialog and left the paused cursor at 4.000 s. Dropping a file while the dialog was open left the replay selected. Esc returned to the current view, including experiment comparison and annotations. A note entered for G16 at 4.100 s survived opening and dismissing Commands, saving and reopening the library.

The empty draft offers file selection, drop instructions, presets and a simulated example when idle. An I-only draft still reports mirror ambiguity. The selected-file screenshots use a **sparse test file** of 1,600,000,000 bytes to exercise the size calculation. At 4 Msps with interleaved Int16, the 120 s setting is capped at 100.000 s and 1525.9 MiB. No signal was processed for these screenshots. With Configuration hidden, Start or Queue appears beside the file chooser. Below 1080 pt, select **Show analysis** from Configuration to see the draft.

The 114 captures for this comparison covered both languages and themes, widths 540, 1079, 1080, 1081 and 1568 pt, keyboard selection, jumps, error states and cancelled runs. The native trees reported no layout warnings or overlap with window controls. Every capture preserved the `analysis_runs` and `run_details` rows. [Keyboard tests](../../../crates/gnsscope/src/workbench/shell/quick/tests.rs) also verify wraparound, filtering, dismissal and shortcuts while the modal is open.

## Run dates

For [#191](https://github.com/Sereinme/GNSScope/issues/191) the same eight runs opened at 4.000 s on [fbfd911](https://github.com/Sereinme/GNSScope/commit/fbfd911f6196087e4408efccfc7e4786eb06549b) and the revised build. The earlier list showed four dates. The revised list shows all eight. Today’s runs show local time. The 40 pt time column and the 28 pt menu target stay in place as focus or the pointer moves. The name shortens in the middle to preserve the run ID.

| Sidebar | Chinese | English |
|---|---|---|
| 238 pt, before and after | [Light](../../screenshots/v083/dates-zh.png) | [Dark](../../screenshots/v083/dates-en.png) |
| 222 pt, favorites with errors and cancellations, idle and hover | [Light](../../screenshots/v083/markers-zh.png) | [Dark](../../screenshots/v083/markers-en.png) |

The 20 macOS arm64 captures covered both languages in both themes, including menu activation and long names. Every capture preserved `analysis_runs` and `run_details`. The [native checks](../../../scripts/check-rune-workbench.py) exercise filters and actions at 540, 1079, 1080, 1081 and 1568 pt. The [replay test](../../../crates/gnsscope/src/replay/tests.rs) checks the timestamp on a favorite during loading, failure and retry.

## Settings

For [#193](https://github.com/Sereinme/GNSScope/issues/193), **General**, **Appearance**, **Updates** and **About** stay visible while the content scrolls. Use Tab to reach the navigation column and Up, Down, Home or End to change pages. Changes apply immediately. **Save again** retries a failed preference write. Escape closes the window. **Restore defaults** also resets the update route and both permissions.

| Native captures | Chinese, light | English, dark |
|---|---|---|
| [Previous preview](https://github.com/Sereinme/GNSScope/commit/79f61cd833ec6bce4dbed8c47c8e14c75fee2f6d) on the left, General on the right, 744 × 488 pt | [Compare](../../screenshots/v083/settings-comparison-zh.png) | [Compare](../../screenshots/v083/settings-comparison.png) |
| Theme, palette and accent | [Appearance](../../screenshots/v083/appearance-zh.png) | [Appearance](../../screenshots/v083/appearance.png) |
| Both switches enabled on the optional connection | [Updates](../../screenshots/v083/updates-zh.png) | [Updates](../../screenshots/v083/updates.png) |
| Version, links and a failed write | [About and retry](../../screenshots/v083/settings-recovery-zh.png) | [About and retry](../../screenshots/v083/settings-recovery.png) |
| Minimum size, 490 × 400 pt | [All four pages](../../screenshots/v083/settings-compact-zh.png) | [All four pages](../../screenshots/v083/settings-compact.png) |
| Other theme, default size, new update defaults | [Chinese, dark](../../screenshots/v083/settings-alternate-zh.png) | [English, light](../../screenshots/v083/settings-alternate.png) |

The 38 captures used separate copies of one saved simulation per language. They covered both themes, both sizes, four earlier windows and two rejected SQLite writes. Core controls fit inside the content viewport, the native title bar stayed clear, and `analysis_runs` and `run_details` were unchanged. The [native runner](../../../scripts/check-rune-workbench.py) also checks main-window appearance and restart. The [preference tests](../../../crates/gnsscope/src/preferences.rs) cover keyboard navigation and recovery after a failed write.

## Stable updates

For [#194](https://github.com/Sereinme/GNSScope/issues/194), open **Settings → Updates**. **GitHub direct** is the default. Choosing **gh-proxy** sends requests for public release metadata, packages and attestations to `gh-proxy.com`. Switching connections discards the current offer and staged package. Check again on the selected connection. Release notes open at the official GitHub tag.

New libraries start with both switches off. The previous **Check at launch** preference still permits only a check. **Download and install automatically** enables checks and authorizes installation of a newer stable version on normal quit. **Later** skips that installation for this session. Turning off checks also disables auto-installation. **Quit and install** checks for running or queued work, playback, pending editors, exports and library errors. A blocked automatic installation never interrupts work. [Back up the run library](../../../README.md#back-up-and-roll-back) before upgrading.

Both routes enforce the package name, platform, size limit of 256 MiB and SHA-256. [Sigstore verification](../../../crates/gnsscope/src/updates/provenance.rs) uses bundled trust roots and checks the GitHub-hosted release workflow, repository, owner, tag, event and signed file name and digest. It needs no local GitHub CLI. A throttled metadata request can use the published `SHA256SUMS`. If the attestation is missing, throttled or invalid, installation stops. Retry later, change the connection or review the official release on GitHub. The [offline tests](../../../crates/gnsscope/src/updates/tests.rs) exercise cancellation, obsolete callbacks, revoked permissions, bad lengths and digests, progress and retry.

| Installation | What happens after a successful check | Evidence |
|---|---|---|
| Writable macOS `.app` | Stage beside the running copy. Check the signature, identifier, executable and new version. Exchange the bundles on quit and launch the new app. A launch error triggers rollback. If readiness is unconfirmed after 30 seconds, keep the previous app in the hidden sibling `.gnsscope-update-…` directory. | Tested on arm64 with a renamed copy. Raw binaries, mounted images under `/Volumes` and translocated apps need a copied bundle. Intel hardware remains untested. |
| Windows x86_64 Setup or Linux x86_64 DEB | Recheck the staged package and open Setup or the system package handler. The OS can require confirmation. | Package selection covered locally. Native installation remains untested. |
| Windows portable ZIP, Linux tar.gz | Download and install manually. Keep the previous copy for recovery. | Package selection covered locally. |

Three explicit online checks covered the checksum fallback and both connections. Each connection downloaded the 21,988,623-byte official `GNSScope-v0.8.2-macos-arm64.dmg`, verified `8d1453ec15078b42409f3dc69887636c4a4a90cfb9937205a0ce4bd98b71d7e6`, verified its release attestation and checked the mounted application. An earlier direct attempt hit a connection timeout and an anonymous API limit. Success depends on the route and available quota.

The [disposable upgrade test](../../../crates/gnsscope/src/updates/install.rs) used the preview's installation code with the official 0.8.1 and 0.8.2 images and an isolated library. Playback, a pending job, **Later** and revocation each prevented the handoff. Calling the close hook twice produced one package. The test exchanged the copies, started the new executable and read `v0.8.2` in About. These tests do not require a public 0.8.3 release.

The local settings package passed strict code signature verification. The release and bundled executables shared UUID `6607DE2C-6A74-3088-8EDE-3740A35F7DF3`. The bundled executable's SHA-256 was `cd758d7d50ee7963929d9661029439bc7921888acba688302fda696db2b17419`. The workspace passed 599 Rust tests including 366 desktop tests, with 46 ignored by default. Formatting, release Clippy with warnings denied and 37 Python tests passed. The desktop keeps its previous JSON number parser separate from Sigstore's feature set to preserve legacy CSV values. The [replay regression](../../../crates/gnsscope/src/replay/tests.rs) checks both those values and exact experiment samples.

The packaged preview passed 455 native rendering checks, release smoke, restart with a library from the published 0.8.2 build, V01 and V02 migration checks, 13 replay scenarios, four workspace scenarios, experiment export, signal replay, L2C and L5 checks with outbound connections blocked. Real L5 positioning still lacks a healthy recording. Only the separate online updater tests contacted the release services.

## Controls and readings

| Area | What to check |
|---|---|
| [Tracking before](../../screenshots/v083/tracking-before-zh.png) · [Tracking after](../../screenshots/v083/tracking-zh.png) · [Split view](../../screenshots/v083/split-zh.png) | At 4.000 s the Inspector showed G16, 36.2 dB-Hz, −380 Hz, PLL 0.948 and DLL 0.030 chip in all three views and both languages. |
| [Draft](../../screenshots/v083/draft-zh.png) · [Queue](../../screenshots/v083/queue.png) | Search starts as one magnifier. A draft clears the previous run ID. Queued jobs stay separate from the selected replay. |
| [Failed run](../../screenshots/v083/failed-zh.png) | The status bar and history agree. Failed and cancelled runs retain distinct text and color. Hiding Configuration moves the copy and retry actions to the main view. Each action appears once. |
| [Commands](../../screenshots/v083/commands-zh.png) · [Settings in Chinese](../../screenshots/v083/settings-zh.png) · [Settings in English](../../screenshots/v083/settings.png) | Commands preserves the underlying navigation. Experiment comparison hides replay controls. L2C CM, L2C and L5 retain the named CSV action in their diagnostics. |

The [shared controls](../../../crates/gnsscope/src/workbench.rs) use neutral selection fills, 6 pt corner radii and keyboard focus rings. The standard icon target is 28 pt. The [component notes](../../ui-architecture.md) explain how GNSScope adapts OpenCode's spacing and interactions to its pinned Rune version. The upstream packages use different Rune revisions. GNSScope continues to draw satellite traces, measurements and status cues locally.

The 55 captures included the eight analysis pages, no fix, empty history, replay, a long queue, event details, export, focus mode, auxiliary views and settings. Rune reported no layout warnings or overlap with the native window controls. The 1079, 1080 and 1081 pt cases advanced to 4.100 s in both languages. The [keyboard and workspace tests](../../../crates/gnsscope/src/workspace/tests/records.rs) also exercised duplicate names, focus restoration, search, menus and independent pause controls.

## Persistence and replay

[View checkpoints](../../../crates/gnsscope/src/workspace/checkpoints.rs) are preferences keyed by run ID. They contain no receiver snapshots. The version 1 root identifies the current view. Older views resume on demand. The old `tabs` preference migrates on save, and an explicitly closed workspace opens the preview. The [workspace check](../../../scripts/check-u3-workspace.py) put the current record in the middle of a legacy strip. Only run 3 loaded on startup. Switching among L1 C/A, L2C CM and L2C restored zero-based cursor indices 1, 2 and 215. All four workspace cases passed and the source database digest was unchanged.

The [replay check](../../../scripts/check-replay-interaction.py) passed 13 scenarios including cancellation, failure and retry, closing during a load, starting another job and deleting one of two runs from the same IQ file. Selecting a just-finished job loads its archive at the same epoch. Selecting the current replay returns to analysis without loading it again. The tests distinguish the visible ID (`current-run-…`) from a loaded history entry (`replay-view-…`).

## Packaged development build

The local macOS arm64 application passed strict code signature verification. The packaged executable and the release build had UUID `A1918C02-44A8-3D5F-9865-01F4DF5551AB`. The executable's SHA-256 was `052e204747cd3222f89b2a6441b4e446b362d6b614622ecf4a65945e99bc640c`. Desktop checks ran on isolated libraries with outbound IP connections blocked.

| Check | Result |
|---|---|
| Build | 592 Rust tests passed, including 359 desktop tests. Cargo ignored 44 by default. Formatting, workspace release Clippy with warnings denied and 37 Python tests passed. |
| [Native rendering](../../../scripts/check-rune-workbench.py) and [upgrade](../../../scripts/check-update-library.py) | 448 native checks and the release smoke checks passed. A private copy opened in the published 0.8.2 app and restarted in the preview. V01 and V02 libraries both resumed at epoch 2 and reached epochs 300 and 10 respectively. |
| [Figure and experiment exports](../../../scripts/check-u4-export.py) | Five exports matched 11,544 CSV rows. The report contained ten figures and 327 and 211 epochs. Recomputing it from another library reproduced all 94,579 bytes. The saved runs and source library digest were unchanged. |
| [Signal replay](../../../scripts/check-signal-replay.py) and [L2C](../../../scripts/check-l2c-pvt.py) | Exporting L1 C/A from Commands produced 43,072 rows with signal keys. The recorded L2C run produced 334 fixes in 549 epochs. After removing access to the IQ file, restart and export reproduced all 4,392 CSV rows byte for byte. |
| [L5](../../../scripts/check-l5-workbench.py) | The independent reference covered 2,700 bits. The recording yielded zero fixes. Of 1,800 channel rows, 798 were waiting for MT10 and 1,002 reported unhealthy MT10. Healthy recorded L5 positioning remains unverified. |
| [Write failures](../../../scripts/check-l5-write-failures.py) | All 29 checks and 29 integrity checks passed. The exercise included permission errors, file size limits and full disks. In each of six desktop cases the previous run reproduced the baseline CSV and a retry created a separate complete run. All 12 test volumes detached without cleanup errors. |

The receiver code is unchanged from 0.8.2. In the [first preview's separate receiver run](https://github.com/Sereinme/GNSScope/blob/77316db8202fa59d4b83f5f9f6fd3ba787d38ded/docs/validation/0.8.3/README.md#packaged-development-build), 31 explicitly selected checks passed. Serial and parallel fingerprints for observations, events, PVT and state matched the prior reference on 400,000,000 CTTC and 1,121,845,248 LabSat 4 complex samples. The June 2023 recording for [#11](https://github.com/Sereinme/GNSScope/issues/11) was unavailable, leaving its four checks unverified. This preview does not establish Windows or Linux behavior, physical display scaling, native input method composition or a public 0.8.3 release.

## Overview and replay performance

The [benchmark](../../../scripts/benchmark-overview.py) compared the [first preview](https://github.com/Sereinme/GNSScope/commit/77316db8202fa59d4b83f5f9f6fd3ba787d38ded) with the packaged command palette build on macOS 27.3.1 arm64. Each process used a private copy of the [five-run fixture](../0.8.1/README.md#overview-and-replay) at 1568 × 900 pt, 1× and 60 fps. The first three scenarios used five alternating pairs. The switch scenario used one pair. The table reports frame CPU time in milliseconds. Input-to-display latency and receiver throughput are outside this measurement.

| Scene | Baseline median p95 | Preview median p95 | Worst preview frame |
|---|---:|---:|---:|
| Static | 6.748 | 6.921 | 34.280 |
| Playback | 14.537 | 14.215 | 34.370 |
| Playback during background analysis | 6.023 | 6.012 | 30.647 |
| Rapid switching across a background commit | 5.179 | 4.945 | 26.933 |

Static and playback ended at 109.662 s and 3.513 s respectively in every pair. Both median ratios (1.026 and 0.978) were below the 1.10 limit. The highest candidate p95 during background playback or switching was 6.072 ms, below the 12 ms limit. Every maximum in those scenarios was below 100 ms. After the two initial selections, only the last request in each of 11 three-click bursts changed the replay. Run 6 finished in the background. Run 4 remained selected and the original library rows were unchanged.

The [first comparison with the tabbed layout](https://github.com/Sereinme/GNSScope/blob/77316db8202fa59d4b83f5f9f6fd3ba787d38ded/docs/validation/0.8.3/README.md#overview-and-replay-performance) records an earlier static threshold miss and the full repeat. The same first-preview executable (`02ace17bd05b…`) measured 8.589 ms for playback then and 14.537 ms as the baseline here, with identical fixture digests. The cause of the variation between sessions remains unresolved. Only the paired checks on this Mac support the pass reported above.

To reproduce with the local fixtures, set `BASELINE` to the executable built at `77316db`, `CANDIDATE` to the current preview executable and choose a fresh output directory.

```sh
python3 -B scripts/benchmark-overview.py \
  --baseline "$BASELINE" --candidate "$CANDIDATE" --out target/overview-083 \
  --scenes static playback background switch
```

## Charts, timeline and Inspector

For [#196](https://github.com/Sereinme/GNSScope/issues/196), the [previous settings build](https://github.com/Sereinme/GNSScope/commit/de93ba05fd0f9fa0128bb878a18ea874414b6085) and the new build opened separate copies of the same saved simulation. The Tracking comparisons show **run 1, G16, 4.000 s, epoch 41 of 120**. The chart kept its position and dimensions in all 20 combinations of window size, language and theme. At 1568 × 900 pt, all eight channel rows now fit above the timeline.

| View | Chinese, light | English, dark |
|---|---|---|
| Tracking at 1568 × 900 pt | [Before](../../screenshots/v083/analysis/before-zh.png) · [After](../../screenshots/v083/analysis/tracking-zh.png) | [Before](../../screenshots/v083/analysis/before-en.png) · [After](../../screenshots/v083/analysis/tracking-en.png) |
| Tracking at 540 × 520 pt | [Pair](../../screenshots/v083/analysis/compact-zh.png) | [Pair](../../screenshots/v083/analysis/compact-en.png) |
| Tracking at 1079, 1080 and 1081 pt, top to bottom | [Three pairs](../../screenshots/v083/analysis/widths-zh.png) | [Three pairs](../../screenshots/v083/analysis/widths-en.png) |
| Signal at 4.000 s | [Spectrum and RMS](../../screenshots/v083/analysis/spectrum-zh.png) | [Spectrum and RMS](../../screenshots/v083/analysis/spectrum-en.png) |
| Tracking through the gap | [Single satellite](../../screenshots/v083/analysis/single-zh.png) · [A/B](../../screenshots/v083/analysis/measure-zh.png) | [Single satellite](../../screenshots/v083/analysis/single-en.png) · [A/B](../../screenshots/v083/analysis/measure-en.png) |
| Inspector following, pinned, at loss and at recovery | [Four states](../../screenshots/v083/analysis/inspector-zh.png) | [Four states](../../screenshots/v083/analysis/inspector-en.png) |
| [Shared Rune controls and source locations](../../ui-architecture.md#shared-rune-controls) | [Examples](../../screenshots/v083/analysis/controls-zh.png) | [Examples](../../screenshots/v083/analysis/controls-en.png) |

In each pair the previous build is on the left. The other two combinations show [Chinese in dark mode](../../screenshots/v083/analysis/tracking-zh-dark.png) and [English in light mode](../../screenshots/v083/analysis/tracking-en-light.png). The new Overview is available in [Chinese light](../../screenshots/v083/analysis/overview-zh-light.png), [Chinese dark](../../screenshots/v083/analysis/overview-zh-dark.png), [English dark](../../screenshots/v083/analysis/overview-en-dark.png) and [English light](../../screenshots/v083/analysis/overview-en-light.png).

| Window in pt | Tracking plot y and height in pt, both builds | Table y in pt | Timeline height in pt | Complete channel rows |
|---|---|---:|---:|---:|
| 1568 × 900 | 216, 220 | 560.13 → 531 | 120 → 102 | 7 → 8 |
| 1079 × 760 | 216, 220 | 560.13 → 531 | 120 → 102 | 1 → 3 |
| 1080 × 760 | 172, 174 | 466.13 → 441 | 120 → 102 | 5 → 7 |
| 1081 × 760 | 172, 174 | 466.13 → 441 | 120 → 102 | 5 → 7 |
| 540 × 520 | 172, 174 | 466.13 → 441 | 108 → 98 | 0 → 0 |

At 1079 pt Analysis occupies the full width. At 1080 and 1081 pt the sidebars return and the narrower plot uses the stacked layout. At minimum size the time ticks and replay controls remain visible. Scroll down to read the table. The measurements use Rune layout coordinates before scrolling. Screenshots were rendered at 2× and reduced to one pixel per point.

### Replay checks for the chart changes

- **Selection and visibility.** Click the PRN to link pages and its short line to toggle that trace. Each target accepts Enter and Space without starting playback. Narrow panes keep the reading and units in the PRN tooltip. [Split view](../../screenshots/v083/analysis/split-zh.png) and Tracking agreed on G16 at 4.000 s with 36.2 dB-Hz, −380 Hz, PLL 0.948 and DLL 0.030 chip. Hiding the trace preserved the selection and values.
- **Measurements.** Double-clicking the short line isolated G16. A at 5.1 s and B at 6.4 s gave Δt = 1.3 s and two valid C/N₀ readings. The replay cursor stayed at 4.000 s. The loss at 5.2 s showed `—` and recovery at 6.4 s showed 39.9 dB-Hz. Keyboard placement at 4.0 and 4.1 s gave two readings and Δt = 0.1 s. The [chart tests](../../../crates/gnsscope/src/workbench/diagnostics/chart/tests.rs) also cover consecutive double-clicks, cancelled drags, invalid limits and returning from expanded view.
- **Scale and tools.** The spectrum stayed 556.2 × 180 pt. Empty A/B rows and inactive reset actions no longer occupy space. The short RMS axis showed −14.5, −15, −16 and −16.5 dBFS, correcting a repeated −16 label. The [axis editor](../../../crates/gnsscope/src/workbench/diagnostics/chart/interaction.rs) preserved untouched limits, including the ranges 0–10⁻⁹ and 35.000002–35.000003. The single-satellite legend showed recovery for G16 and omitted it for G31. Switching PRNs and resetting zoom kept the plot in place.
- **Timeline.** The full example showed one confirmed loss and one recovery. Zooming around 5.2 s left only the loss. The 47 ms window around 4.000 s had no count. [Marker tests](../../../crates/gnsscope/src/workbench/timeline/markers.rs) counted both events even when the display merged every marker into one cluster. The event log, reference time, stepping, jump and annotation controls remain available.
- **Inspector.** The unpinned PRN moved up 44 pt. Pinning G16 kept snapshot 41 and eight confirmed locks while the cursor advanced to snapshot 42. The folded satellite heading still showed the loss. The PVT heading kept the solution type or **No fix**, with details open by default on stacked layouts. [Tests](../../../crates/gnsscope/src/workbench/config_view/inspector/tests.rs) verified that a manual choice survives page changes and pinning. Empty event groups were absent.

### Chart build verification

The [chart build](https://github.com/Sereinme/GNSScope/commit/4ecc14760a7bde8234e056facb95705e8746d278) passed strict local signature verification on macOS arm64. Its packaged executable and the release build shared UUID `36048431-1C5E-320C-80D0-4C65ADC57B5B`. The packaged executable's SHA-256 was `cde436cdf0644166c9b564c8a8e9a45994525775bd723d9480abd05555f21494`. The baseline matched the [settings package](#stable-updates) at `cd758d7d50ee7963929d9661029439bc7921888acba688302fda696db2b17419`.

| Check | Result |
|---|---|
| Build | 606 Rust tests passed, including 372 desktop tests. Cargo ignored 46 by default. Formatting, release Clippy with warnings denied and all 37 Python tests passed. |
| Native rendering | [469 checks](../../../scripts/check-rune-workbench.py) passed. A separate review compared 72 scenes per build and 24 additional interaction scenes on the new build. No Rune layout warnings or collisions with native window controls were reported. The captures preserved the `analysis_runs` and `run_details` rows. |
| Replay and persistence | All [13 replay scenarios](../../../scripts/check-replay-interaction.py) and [four workspace scenarios](../../../scripts/check-u3-workspace.py) passed. Release smoke, restart from the published 0.8.2 app and [V01 and V02 checks](../../../scripts/check-update-library.py) passed on isolated libraries. |
| [Experiments and figures](../../../scripts/check-u4-export.py) | Five exports matched 11,544 CSV rows. Recomputing the ten-figure report from another library reproduced all 94,579 bytes. The source library digest and saved runs were unchanged. |
| Signal replay and L2C | The [L1 C/A export](../../../scripts/check-signal-replay.py) contained 43,072 rows with signal keys. The [L2C recording](../../../scripts/check-l2c-pvt.py) yielded 334 fixes in 549 epochs. After removing access to the IQ file, restart reproduced all 4,392 CSV rows byte for byte. |
| L5 | [Recorded replay](../../../scripts/check-l5-workbench.py) produced zero fixes. Of 1,800 channel rows, 798 awaited MT10 and 1,002 reported unhealthy MT10. All [29 write-failure checks and 29 integrity checks](../../../scripts/check-l5-write-failures.py) passed with no skips. |

This change leaves receiver processing and archive formats unchanged. These local checks do not establish Intel Mac, Windows or Linux behavior, physical display scaling or native input method composition. Healthy recorded L5 positioning and the four checks requiring the missing June 2023 IQ file in [#11](https://github.com/Sereinme/GNSScope/issues/11) remain unverified.

### Chart replay performance

Two full comparisons of the [initial chart build](https://github.com/Sereinme/GNSScope/commit/cc9e3c8725b5eab9b4a9394bf872cef5d74221a8) missed the 1.10 limit. The first missed it for static frames (4.273 → 5.923 ms, ratio 1.386). The repeat missed it for playback (8.594 → 9.578 ms, ratio 1.114). Background playback and switching passed both times. The two comparisons used identical binaries and inputs. The cause of the variation between runs remains uncertain.

The saved replay contained 1,346 epochs and 10,352 event lines. A four-second sample at 1 ms intervals showed repeated lock history scans in the sidebar and timeline. The revised build reuses key events for one completed run and markers for one visible interval. Live processing still reads new evidence. In a separate pair of profiles, samples containing `History::advance` fell from 45 to 2. Both runs ended at epoch 285 with identical text, labels and bounds for all 671 elements. All 96 simulation captures also matched pixel for pixel before and after caching.

The [full benchmark](../../../scripts/benchmark-overview.py) ran again on macOS 27.3.1 arm64 at 1568 × 900 pt, 1× and 60 fps. The baseline, IQ file, two source libraries and five-run fixture matched the previous comparisons by SHA-256. Each process opened its own copy. The first three scenarios used five alternating pairs each. Rapid switching used one pair. The table reports CPU time per frame in milliseconds.

| Scene | Baseline median p95 | Revised median p95 | Highest revised p95 | Worst revised frame |
|---|---:|---:|---:|---:|
| Static | 4.535 | 4.559 | 4.771 | 22.299 |
| Playback | 9.668 | 8.039 | 8.070 | 21.579 |
| Playback during background analysis | 5.980 | 4.380 | 5.346 | 25.404 |
| Rapid switching across a background commit | 4.878 | 3.588 | 3.588 | 17.560 |

All four scenarios passed. Static and playback ended at 109.662 s and 3.513 s respectively in every pair. The ratios of the median p95 values were 1.005 and 0.832, both below 1.10. During background playback and switching, every candidate p95 was below 12 ms and every maximum was below 100 ms. Only the last request in each of 11 three-click bursts took effect. Run 6 finished in the background while run 4 was the final selection. The original five records remained unchanged.

An [independent replay check](../../../scripts/benchmark-replay.py) found 446 failed tracking trials in the recording. The event summaries contained 414 `LOSS` lines and omitted 32 trials across 14 capped epochs. None had prior confirmed lock. All 16 candidate runs correctly omitted the confirmed-loss count and jump. The simulation above exercises a genuine loss and recovery.

The separate [history script](../../../scripts/benchmark-history.py) now reads the cursor epoch from the status strip, which remains visible when the Inspector follows playback. Its startup and playback checks passed on both builds. The script's shorter playback sequence ended at 3.308 s, epoch 261 of 1,346, in both cases.

To reproduce, use the [benchmark command](#overview-and-replay-performance) with `BASELINE` built at `de93ba0`, `CANDIDATE` built at `4ecc147` and a fresh output directory. These measurements cover this Mac and fixture. They do not measure input-to-display latency or receiver throughput.

## Projects in the filter menu

In **Runs**, open the filter button beside the magnifier to select a project, rename it with the pencil or create one. **Add from history** assigns a recording. Use a run's **…** menu to change its individual assignment. An empty library with a working database offers **Manage projects** and focuses **New project** when opened.

![From left to right, the previous sidebar, the new sidebar, the filter menu and a selected project](../../screenshots/v083/workflow/projects-en.png)

The four panels above use the same eight saved runs. Removing **All projects** moved the list and key events up by **31 pt**. At 1568 × 900 pt the first row moved from y = 198 to 167 pt, the eighth from 415 to 384 pt and the key events heading from 461 to 430 pt. The same shift held across all 12 comparisons at 540, 1080 and 1568 pt in both languages and themes. Dates, status markers, favorites and the row menu retain separate space.

| View | Chinese | English |
|---|---|---|
| Runs, menu and active project | [Light](../../screenshots/v083/workflow/projects-zh.png) | [Dark](../../screenshots/v083/workflow/projects-en.png) |
| 540 × 520 pt, previous and current above, menu and selection below | [Light](../../screenshots/v083/workflow/compact-projects-zh.png) | [Dark](../../screenshots/v083/workflow/compact-projects-en.png) |
| Previous full window | [Light](../../screenshots/v083/workflow/before-zh.png) | [Dark](../../screenshots/v083/workflow/before-en.png) |
| Current full window | [Light](../../screenshots/v083/workflow/overview-zh-light.png) · [Dark](../../screenshots/v083/workflow/overview-zh-dark.png) | [Dark](../../screenshots/v083/workflow/overview-en-dark.png) · [Light](../../screenshots/v083/workflow/overview-en-light.png) |

Selecting the project again or clicking **×** beside its name removes just that restriction. Search, status and favorites remain active. A separate **×** clears status and favorites together. The project list scrolls after four rows. [Keyboard tests](../../../crates/gnsscope/src/workspace/tests/records.rs) reached project 16 at 540 × 520 pt and checked focus after saving, cancelling and pressing Esc. [Native tests](../../../scripts/check-rune-workbench.py) covered a long queue, empty library and empty search results. The [restart check](../../../scripts/check-u3-workspace.py) restored project assignments, name, note and favorite without changing completed runs.

## Analysis and replay

The comparison uses [the previous preview](https://github.com/Sereinme/GNSScope/commit/2c629186cf02292182ac7c83a89d3d0270dd1670) and [the new build](https://github.com/Sereinme/GNSScope/commit/33decfaad0719f012d30fc5ff64fda9100ce4d19). Each opened a separate copy of the same library. The full-window pairs below show the previous build on the left and the new build on the right, at **run 1, 4.000 s, epoch 41 of 120**. The simulated example has eight confirmed locks at that instant. Hover over **Simulated** in the title bar for the G16 interruption times. Individual scans retain their source labels.

| Page | What to check |
|---|---|
| [Overview](../../screenshots/v083/workflow/overview-zh-light.png) | The seven live columns list confirmed locks. The sky plot contains the [message before the first lock](../../screenshots/v083/workflow/no-lock-en.png) at 0 s. |
| [Signal](../../screenshots/v083/workflow/iq-zh.png) | Plot controls share the same focus feedback. The level axis keeps its fractional endpoints. |
| [Acquisition](../../screenshots/v083/workflow/acquisition-zh.png) | The scan selector appears when any PRN has two valid saved grids at or before the cursor. Changing PRN keeps the plots in place. The [summary](../../screenshots/v083/workflow/summary-en.png) sizes the log to its own pane. The simulated example shows per-PRN counts and omits the unavailable receiver total. |
| [Tracking](../../screenshots/v083/workflow/tracking-en.png) | The raw view retains channel states, including trial tracking and loss. At 1568 × 900 pt the plot moved up 32 pt and stayed 220 pt high. Its dimensions were unchanged in all 20 comparisons. |
| [Navigation](../../screenshots/v083/workflow/navigation-en.png) | The status column fits **Decoding subframes**. The event table reserves space for time and kind and wraps long details. |
| [Observations](../../screenshots/v083/workflow/observations-zh.png) | Sort using the same arrow controls as Overview and the acquisition log. Missing values sort last. Scroll horizontally for run mean, peak and visibility at narrow widths. |
| [Position](../../screenshots/v083/workflow/position-zh.png) | Pin a fix to reveal **Clear pin**. The residual scale stays aligned when an excluded observation carries a cross. |
| [Compare](../../screenshots/v083/workflow/compare-en.png) | Select the reference candidate and time series using the shared controls. The candidate readings and units are preserved. |

At 540 × 520 pt, all eight acquisition columns and all seven live observation columns fit the sample without horizontal scrolling. **RATIO** and **TIME s** retain the full sorting descriptions. Longer numbers can extend the table horizontally to keep their precision. At 1079 pt the analysis pane fills the window. At 1080 and 1081 pt the sidebars return and the plots move below the log.

| Window width | Previous log / viewport, pt | New log / viewport, pt | Full windows |
|---|---:|---:|---|
| 540 | 572 / 516 | 516 / 516 | [Chinese](../../screenshots/v083/workflow/compact-zh.png) · [English](../../screenshots/v083/workflow/compact-en.png), acquisition above observations |
| 1079 | 1055 / 507.5 | 552 / 552 | [Chinese](../../screenshots/v083/workflow/widths-zh.png) · [English](../../screenshots/v083/workflow/widths-en.png), top row |
| 1080 | 572 / 556 | 556 / 556 | Middle row |
| 1081 | 572 / 557 | 557 / 557 | Bottom row |
| 1568 | 1044 / 502 | 552 / 552 | [English](../../screenshots/v083/workflow/summary-en.png) |

[Keyboard tests](../../../crates/gnsscope/src/workspace/tests.rs) checked sorting, selection, pinning, replay boundaries and focus returning from figure export. Enter and Space activate the focused control. [Acquisition tests](../../../crates/gnsscope/src/workbench/diagnostics/acquisition/tests.rs) checked invalid grids, future scans and focus when reaching either end of the scan list. In the example, selecting G16 gave 36.2 dB-Hz at 4.000 s. The event jumps reached the loss at 5.200 s and recovery at 6.400 s. A/B from 5.1 to 6.4 s measured 1.3 s and included both events. A pinned Inspector stayed at epoch 41 while replay stepped to 4.100 s.

L1 C/A, CM preview, [L2C](../../screenshots/v083/workflow/l2c-en.png) and [L5](../../screenshots/v083/workflow/l5-zh.png) share the five epoch controls. At a boundary, keyboard focus moves to the available direction. In [experiment comparison](../../screenshots/v083/workflow/experiments-en.png), a whole row adds or removes a run. Paging appears above five matches. Removing a selection at the eight-run limit makes other rows available again. L5 comparisons use elapsed recording time. The [figure export panel](../../screenshots/v083/workflow/export-en.png) opens from either the icon or its label. Keyboard focus starts on SVG and Esc returns to the trigger. These four detail images are crops of the packaged recording and export checks at 1×.

### Workflow build verification

The macOS arm64 package passed strict local signature verification. The release executable and the packaged executable shared UUID `407D1BEB-0410-30E5-ADCA-FAA2B900342B`. The packaged executable's SHA-256 was `f2dbd2247e438057b63d08e72c55f9b2741a103e01ec032af12efc8f7ec6a8bd`. The baseline matched the [chart build](#chart-build-verification).

| Check | Result |
|---|---|
| Build | Formatting, release Clippy with warnings denied, 616 Rust tests including 382 desktop tests, and 37 Python tests passed. Cargo ignored 46 tests by default. |
| Native workbench | [481 checks](../../../scripts/check-rune-workbench.py) passed. The separate 2× captures covered 240 matched scenes per build plus 24 new interaction scenes. Rune reported no layout warnings or overlaps with native window controls. The saved run and detail rows were unchanged. The comparison images are reduced to one pixel per point. |
| Displayed data | Across two languages, two themes and five widths, 8,880 text entries matched in the satellite, acquisition, tracking, navigation, residual and candidate tables. The comparison omitted the redundant lock column in Overview and Observations. It included the three run-wide statistics in Observations. |
| State and upgrade | All [13 replay cases](../../../scripts/check-replay-interaction.py), [four workspace cases](../../../scripts/check-u3-workspace.py), [release smoke and upgrade from 0.8.2](../../../scripts/check-release-smoke.py) and [V01 and V02 library checks](../../../scripts/check-update-library.py) passed in isolated libraries. |
| [Exports](../../../scripts/check-u4-export.py) | Five CSV exports matched 11,544 rows. Recomputing the ten-figure HTML report in a second library reproduced all 94,579 bytes. |
| [L1 C/A](../../../scripts/check-signal-replay.py) and [L2C](../../../scripts/check-l2c-pvt.py) | L1 C/A exported 43,072 rows with signal keys. L2C produced 334 fixes in 549 epochs. Restarting without the original recording reproduced all 4,392 L2C rows byte for byte. |
| [L5](../../../scripts/check-l5-workbench.py) | The recorded example yielded zero fixes. Of 1,800 channel rows, 798 were waiting for MT10 and 1,002 reported unhealthy MT10. The independent check covered 2,700 bits. All [29 write-failure and 29 integrity checks](../../../scripts/check-l5-write-failures.py) passed without skips. |

Receiver processing and archive formats are unchanged. Healthy recorded L5 positioning and the four checks that require the June 2023 recording in [#11](https://github.com/Sereinme/GNSScope/issues/11) remain unverified. This run covers macOS arm64. Intel Mac, Windows, Linux, physical display scaling, moving between displays and native input method composition still need device checks. [#199](https://github.com/Sereinme/GNSScope/issues/199) tracks icon refinement and press animations separately.

### Workflow replay performance

The [benchmark](../../../scripts/benchmark-overview.py) used the same five-run fixture, two source libraries, IQ file and interaction scripts as the previous comparison. Each process opened a separate copy at 1568 × 900 pt, 1×, 60 fps. The first three scenes used five alternating pairs each. Rapid switching used one pair. Times are CPU milliseconds per frame on this Mac.

| Scene | Previous median p95 | New median p95 | Highest new p95 | Worst new frame |
|---|---:|---:|---:|---:|
| Static | 7.482 | 7.301 | 7.453 | 29.554 |
| Playback | 10.816 | 11.080 | 11.615 | 299.944 |
| Playback during background analysis | 5.703 | 5.400 | 5.546 | 29.027 |
| Rapid switching across a background commit | 3.411 | 3.337 | 3.337 | 28.668 |

Both median p95 ratios passed the 1.10 limit, with 0.976 for static frames and 1.024 for playback. The two background scenarios stayed below 12 ms p95 and 100 ms maximum. Static and playback ended at 109.662 s and 3.513 s in every pair. The final request in each of 11 three-click bursts took effect. The background job saved run 6 while the foreground kept run 4 selected. The original five records stayed unchanged.

The second playback pair had a **138.120 ms** maximum on the previous build and **299.944 ms** on the new build. Both exceeded 16.67 ms in four of 300 frames after the first. The other four new playback runs peaked at 28.496 ms or less. The logs show no replay error and do not identify the cause of the long frames. Tracking of display and power effects continues in [#15](https://github.com/Sereinme/GNSScope/issues/15).

A separate five-pair playback repeat used the same executables, fixture digests and inputs. Median p95 was 11.210 ms on the previous build and 11.462 ms on the new build, a ratio of **1.022**. The longest frames were 31.252 ms and 28.377 ms respectively. All ten runs ended at 3.513 s, epoch 285 of 1,346. The table retains the original measurements.

To reproduce, use the [benchmark command](#overview-and-replay-performance) with `BASELINE` built at `2c62918`, `CANDIDATE` built at `33decfa` and a fresh output directory. Use `--scenes playback` alone for the separate playback check.

## Icon feedback

The [icon update](https://github.com/Sereinme/GNSScope/commit/fb48983e19b83bf6e68f7ef0b1347cc7b16c6caf) revised 31 of the 58 [GNSScope paths](../../../crates/gnsscope/src/workbench/icons.rs). The examples below are crops of the running application. The first sheet shows one pixel per point, with the [previous build](#workflow-build-verification) above the new build in each theme. The filled side of each dock button follows the open pane. Playback uses solid shapes, a pinned Inspector has a filled pin, and the A and B markers retain their placement dots.

![Before and after in both themes at working size, including sidebars, commands, settings, filters, search, replay, zoom, measurement and pinning](../../screenshots/v083/icons/comparison.png)

The full windows show the saved simulation in [English](../../screenshots/v083/icons/overview-en-dark.png) and [Chinese](../../screenshots/v083/icons/overview-zh-dark.png). At 540 × 520 pt the [English](../../screenshots/v083/icons/compact-en.png) and [Chinese](../../screenshots/v083/icons/compact-zh.png) title bars use 24 × 28 pt targets. The same four buttons measured 28 × 28 pt at 1079, 1080, 1081 and 1568 pt. The replay and measurement buttons stayed 28 × 28 pt.

### Press and release

The sheet uses the original 2× pixels. Each column follows a separate click. On release, the first button changes to Pause, the second pins the current epoch, the third arms marker A and the fourth changes the timeline to 2×. The pointer stays over the control in the last row.

![Hover, press, hold, release and rest for replay, pinning, marker A and timeline zoom in light and dark themes](../../screenshots/v083/icons/motion.png)

The [native check](../../../scripts/check-rune-workbench.py) samples **Next epoch** without settling the animation. The action took effect on release. The center stayed at (360, 788) pt and the neighboring buttons stayed in place.

| Sample | Scale | Visible width | Replay time |
|---|---:|---:|---:|
| Before pressing | 1.0000 | 28.00 pt | 4.000 s |
| 17 ms after pressing | 0.9302 | 26.05 pt | 4.000 s |
| Held for 100 ms | 0.9000 | 25.20 pt | 4.000 s |
| 50 ms after release | 0.9535 | 26.70 pt | 4.100 s |
| 250 ms after release | 1.0000 | 28.00 pt | 4.100 s |

In the [Rune runtime tests](../../../crates/gnsscope/src/workbench/shell.rs), eight clicks 0.5 pt inside the original right edge advanced exactly eight epochs. Dragging off Play before releasing left replay paused. At the first epoch, clicking First or Previous produced no press feedback and left the cursor at zero. Stepping forward restored both controls. With Reduce Motion enabled, Next, Pin and New analysis kept their resting size and switched the highlight on and off without a tween. The [marker test](../../../crates/gnsscope/src/workbench/diagnostics/chart/tests.rs) checked the button center and plot during release, then the button bounds after release.

![The Commands shortcut under the pointer, a keyboard focus ring and Space hint on Play, and inactive controls at the first epoch](../../screenshots/v083/icons/focus.png)

Each language and theme combination contributed 20 intermediate and resting frames, one pointer hint and one keyboard hint, for 88 captures. Tab moved from Previous to Play with the pointer clear of other help targets. The [A/B example](../../screenshots/v083/icons/markers-zh.png) placed markers at 4.000 and 4.100 s. The separate loss and recovery example measured 1.3 s from 5.1 to 6.4 s and counted both events.

### Icon build verification

The macOS arm64 package passed strict local signature verification. Its executable shared UUID `0CC5347C-3FB6-36BC-A31F-355F904965E4` with the release build. Its SHA-256 was `21d1b80802e14d84516d9391d9ffbae1151a34fac97aa63b7a4b2d9a63b2b425`. Desktop checks used isolated libraries with outbound IP connections blocked.

| Check | Result |
|---|---|
| Build | Formatting, release Clippy with warnings denied, 620 Rust tests including 386 desktop tests, and 37 Python tests passed. Cargo ignored 46 tests by default. |
| Layout and content | [485 native checks](../../../scripts/check-rune-workbench.py) passed. In 240 matched full-window scenes and 24 additional pairs, 59,382 text entries including 8,880 table entries matched. The compared element rectangles, keyboard focus and help strings matched. Rune reported no layout warnings or native window control overlaps. Completed run and detail rows were unchanged. |
| Playback and persistence | [13 replay scenarios](../../../scripts/check-replay-interaction.py), [four workspace cases](../../../scripts/check-u3-workspace.py), [release smoke and upgrade from 0.8.2](../../../scripts/check-release-smoke.py) and [both legacy libraries](../../../scripts/check-update-library.py) passed. |
| [Export](../../../scripts/check-u4-export.py) | The five CSV files matched 11,544 rows. Recomputing the ten-figure report in a separate library reproduced all 94,579 bytes. |
| Signal checks | [L1 C/A](../../../scripts/check-signal-replay.py) exported 43,072 rows. [L2C](../../../scripts/check-l2c-pvt.py) produced 334 fixes over 549 epochs and reproduced all 4,392 exported rows after restart. |
| [L5](../../../scripts/check-l5-workbench.py) | The recorded example produced zero fixes. Of 1,800 channel rows, 798 awaited MT10 and 1,002 reported unhealthy MT10. The reference check covered 2,700 bits. All [29 write-failure and 29 integrity checks](../../../scripts/check-l5-write-failures.py) passed. |

This preview did not exercise Intel Mac, Windows or Linux. Physical display scaling, moving between displays and native input method composition still need device checks. The missing June 2023 recording and healthy L5 positioning remain separate coverage gaps under [#11](https://github.com/Sereinme/GNSScope/issues/11) and [#33](https://github.com/Sereinme/GNSScope/issues/33).

### Icon replay performance

The [same benchmark](#overview-and-replay-performance) compared `4c03481` with `fb48983` in a fresh output directory. All 32 processes used the original input scripts and fixture digests. The first three scenes ran five alternating pairs each and the switching scene ran once per build. Times are CPU milliseconds per frame at 1568 × 900 pt, 1× and 60 fps.

| Scene | Previous median p95 | New median p95 | Highest new p95 | Worst new frame |
|---|---:|---:|---:|---:|
| Static | 4.379 | 4.664 | 4.727 | 18.806 |
| Playback | 7.565 | 7.460 | 7.929 | 19.060 |
| Playback during background analysis | 4.236 | 4.286 | 4.484 | 18.951 |
| Rapid switching across a background commit | 3.386 | 3.456 | 3.456 | 17.680 |

The static median p95 rose by 0.285 ms and playback fell by 0.105 ms. Their ratios of 1.065 and 0.986 passed the 1.10 limit. The last static pair was faster than the others on both builds (2.218 and 3.532 ms p95). It remains in the medians. Both background scenes stayed below 12 ms p95 and 100 ms maximum. Each static pair ended at 109.662 s and each playback pair at 3.513 s. All 11 three-click bursts applied their final request. Run 4 stayed selected when the background job saved run 6. These results cover this comparison on one Mac. The earlier [long frames](#workflow-replay-performance) remain unexplained.
