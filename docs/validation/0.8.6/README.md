# GNSScope 0.8.6 · Candidate validation / 候选验收

[Bilingual release notes](../../releases/v0.8.6.md) · [Release checklist](../../releases/README.md) · [QA commands](../../qa.md) · [Rollup #289](https://github.com/Sereinme/GNSScope/pull/289)

This build includes the [Windows title bar and icon fixes](https://github.com/Sereinme/GNSScope/pull/302). The [previous candidate](https://github.com/Sereinme/GNSScope/blob/b359abb7d2c5161861d0b4cd70ba1785eb7f7c4c/docs/validation/0.8.6/README.md) introduced the sliding controls and has its own checksums. The [earlier report and checksums](https://github.com/Sereinme/GNSScope/blob/a4c1882de0a11f8dd185b563a6eb996e4855bf6d/docs/validation/0.8.6/README.md) apply to the packages reviewed in [#287](https://github.com/Sereinme/GNSScope/issues/287). The release notes link to the future stable tag. [0.8.5](https://github.com/Sereinme/GNSScope/releases/tag/v0.8.5) remained the public release throughout testing.

## Candidate build · 候选构建

On 2026-12-26 the [manual workflow, attempt 1](https://github.com/Sereinme/GNSScope/actions/runs/51967028522/attempts/1) built [fe9fb13](https://github.com/Sereinme/GNSScope/commit/fe9fb1396e1666ceaca319e113467606d7535bb1) from `dev/0.8.6`. The version check and all four platform jobs passed. The workflow skipped publication. Each package passed the same 11 headless smoke checks, for 66 in total. The installed upgrade checks used 0.8.0 as their starting point.

四个平台的六个候选包均通过校验，合计完成 66 项启动检查和四条从 0.8.0 升级的路径。macOS 两个版本均通过临时签名校验，未经 Apple 公证。Windows 包无发布者签名。Linux 需要 glibc 2.35 或更高版本及 Vulkan。

| Platform job | Packages | Smoke checks | Upgrade and restart |
| --- | --- | ---: | --- |
| [macOS arm64](https://github.com/Sereinme/GNSScope/actions/runs/51967028522/job/160673130903) | DMG | 11 | Replaced an isolated app and checked the version in About. |
| [macOS x86_64](https://github.com/Sereinme/GNSScope/actions/runs/51967028522/job/160673130899) | DMG | 11 | Repeated the exchange and About check on Intel. |
| [Windows x86_64](https://github.com/Sereinme/GNSScope/actions/runs/51967028522/job/160673130949) | Installer, ZIP | 22 | Installed with Inno Setup and verified the saved view after two launches. |
| [Linux x86_64](https://github.com/Sereinme/GNSScope/actions/runs/51967028522/job/160673130886) | DEB, tar.gz | 22 | Upgraded with APT on Ubuntu 22.04 and verified the saved view after two launches. |

We matched the digests of the four package archives and a separate Windows evidence archive to GitHub and compared the six extracted files byte for byte with the local candidate copies. Both macOS 13+ apps passed strict ad hoc signature checks. They lack Apple notarization. The Windows installer and portable ZIP carried the same unsigned x64 executable. Both Linux packages carried the same x86_64 executable and require glibc 2.35 or later and Vulkan.

### Candidate checksums · 候选包校验值

下表仅适用于 `fe9fb13` 的手动构建。六个文件与上一轮同名，合计 135,334,738 字节。候选包的 `SHA256SUMS` 为 615 字节，SHA-256 为 `5d7bc23f041211ef9ba6c754aa926438b8bdc1df75803f6a0ee81a9f68652804`。工作流归档保留七天。本轮未创建 `v0.8.6` 标签、公开发行或正式构建来源证明。正式发布后须另行核验公开下载及其校验清单。

| File | Bytes | SHA-256 |
| --- | ---: | --- |
| `GNSScope-v0.8.6-macos-arm64.dmg` | 25,150,817 | `1080e359422df6b78d539c848314e64f6e8052e5d2fc5bcf8326abd31c8d0545` |
| `GNSScope-v0.8.6-macos-x86_64.dmg` | 27,176,936 | `4d3dd9d4ba60b90571ef1f45e1925f86a1616ced8833f95c2621366a389dbb36` |
| `GNSScope-v0.8.6-windows-x86_64-setup.exe` | 15,930,309 | `5f4cb26625bd124810ebfa2a8c7390831a3213dcde8a72557e1a4e582b294e69` |
| `GNSScope-v0.8.6-windows-x86_64-portable.zip` | 20,199,012 | `bda54944354915c371296657c1856b19cbbb3a1f89848338af97914d5f1cbf6e` |
| `GNSScope-v0.8.6-linux-x86_64.deb` | 20,400,834 | `7c797a6aab8a41b8c950f0a935307953fb6c4a6e19f46d45c8127c233fff8ba7` |
| `GNSScope-v0.8.6-linux-x86_64.tar.gz` | 26,476,830 | `c1862df0d33ee66889ad7ca75cde044267383ac503a2c14dd47ac9b3c1df896b` |

These hashes cover the manual build only. The [public verification procedure](../../qa.md#release-verification) requires the tagged build and its attestations. We compared all 13 existing tags, 13 releases and 91 assets with their pre-build metadata. All were unchanged.

## Windows title bars and icons · Windows 标题栏与图标

The [Windows job](https://github.com/Sereinme/GNSScope/actions/runs/51967028522/job/160673130949) ran the installed and extracted executables on Windows Server 2022. The [test](../../../scripts/check-windows-frame.py) used a separate library for each. Both copies of `GNSScope.exe` had SHA-256 `9ca4a4fd486edbbce894e0bf9c82b0c1a913bedc12cc97ae6976a863911be0a0`. The separate `windows-frame` archive had SHA-256 `900595e449400caa0ac90f0470fca85be876b649827daab9dd09bf051b6da7cf`.

| Check | Observed result |
| --- | --- |
| [Title bar](https://github.com/Sereinme/GNSScope/issues/300) | The workbench and Settings each use one 44 pt bar. At 540 × 520 and 125% scale the name and recording occupy two lines to the left of the window buttons. The title bar pixels matched across both packages in all ten scenes. |
| Themes and language | The 20 offscreen renders covered English and Simplified Chinese, dark and light themes, and 100%, 125%, 150% and 200% scale. All 60 caption buttons had matching accessible names, bounds and click actions. |
| Live windows | At 100% display scale, all four windows reported a draggable area, a resizable upper edge and distinct controls. Minimize, maximize, restore and close worked. Posting a click to the gear opened Settings in both builds. |
| [Icons](https://github.com/Sereinme/GNSScope/issues/301) | Both executables and the installer contained the seven ICO images from 16 to 256 px. The 32 px and 128 px bitmaps returned by `WM_GETICON` for each window matched both the Windows reference and an independent decode of the original PNG pixels. The Start menu and optional desktop shortcuts pointed to the installed executable and its first icon. |

We replayed the same ten input sequences in the Apple silicon app at the same sizes and scales. The title bars matched in height, background and control labels. At the minimum workbench width, Windows puts the recording on a second line in the theme's secondary text color to leave room for its three buttons on the right.

In the [previous Windows job](https://github.com/Sereinme/GNSScope/actions/runs/51963891187/job/160663200159), the first icon query timed out after Settings appeared. The [updated test](https://github.com/Sereinme/GNSScope/pull/303) allows up to 35 seconds for an icon query during startup. Hit tests and caption actions still time out after five seconds. Only the test and its regression case changed between the two builds. In this run, the time from detecting a visible Settings window to verifying both icons was 6.17 s for the portable app and 6.01 s for the installed app. These intervals describe the hosted runner.

下图取自 Windows 安装版的离屏渲染。第一行是浅色主题的中文跟踪页。下方分别是 125% 缩放下的窄窗回放和设置。工作台与设置均沿用 macOS 的 44 pt 标题栏，最小化、最大化或还原、关闭保留在右侧。

![Windows tracking title bar in Simplified Chinese](windows-tracking.png)

| Workbench · 540 × 520 | Settings · 490 × 400 |
| --- | --- |
| ![Replay and focus controls at minimum width](windows-focus.png) | ![Settings in light mode](windows-settings.png) |

在 Windows 上分别对安装版和解压后的便携版执行 `python -B scripts/qa.py windows-frame --binary PATH`。检查会打开工作台和设置，读取供窗口、任务栏和 Alt+Tab 使用的图标，核对命中区域并操作窗口按钮。截图用于核对布局。实际拖动、跨屏缩放、贴靠浮层与旧版固定快捷方式的缓存仍需在实体桌面上观察。

## Apple silicon app · 候选应用复验

The [packaged macOS arm64 executable](https://github.com/Sereinme/GNSScope/actions/runs/51967028522/job/160673130903) had UUID `51DACA90-4FD2-3301-837E-1AC63AA27737` and SHA-256 `772a08cd30b1a1817785e8453b275b90ba45f9b9dcbd2b1ebf097140baed5f21`. It passed 11 smoke checks on a read-only DMG with outbound IP blocked. The following checks used isolated copies of this app and the processing run libraries.

| Check | Result |
| --- | --- |
| [Sliding controls](#sliding-controls--按钮滑动反馈) | The selected control regions in all 1,824 frames matched the local build pixel for pixel. During rapid reversals, the indicator moved toward the latest target and the accessibility tree reported the new selection on release. |
| [Tracking](tracking.md#packaged-app--候选包复验) | G31 advanced during processing, held the same sample across two paused frames and resumed at a later sample. With sampling off, the full LabSat 4 snapshot matched 0.8.5 byte for byte. All four grids reproduced the same values at common offsets. |
| [Batch precision](https://github.com/Sereinme/GNSScope/issues/294) | The earlier [build](https://github.com/Sereinme/GNSScope/actions/runs/51922854758) was superseded. In the new build all 20 files for G31 and G28 matched the local build. Each batch manifest preserved the exact figure JSON, including Ratio (I) `0.9210541985440631`. |
| Workbench | Of 698 native renders, 523 matched the local build pixel for pixel. The only differences in the other 175 fell within the bounds of timestamps, test paths and their tooltips. All 13 replay and four workspace cases passed. |
| Data and reports | All 18 receiver CSVs matched 0.8.5. The 36 experiment files matched the local 0.8.6 build, including the ten-figure HTML report. Four offline report recomputations across the two builds reproduced the originals. |
| [Packed input](../0.8.4/labsat4.md) | The L1 C/A, L2C and L5 simulations produced 251, 700 and 790 fixes respectively. The 200 s L5 reference covered 789 of the 790 fixes. The packed and unpacked L5 epoch CSVs matched. |
| [TEX-CUP L2C](../0.8.4/l2c-truth.md) | The independent antenna reference covered all 934 solved epochs out of 1,500. The remaining 566 epochs had no position solution. The 3D position and velocity RMS errors were 8.730 m and 0.1183 m/s. |
| [L5 simulations](../0.8.4/l5.md) | The five-minute moving simulation produced 1,405 fixes and 8,430 used ranges under each policy. First fix was at 19.2 s. When simulated health flags disagreed, Strict used G02–G06, Research used G01–G06 and L1 reference used G01 and G04–G06. The CSVs matched 0.8.5 for each policy. |
| Storage | Both V01 and V02 upgrades passed, as did 29 fault scenarios and 29 integrity checks. Five L5 cases reproduced the original events, epochs and decoded frames. The custom L2C and L5 presets retained the original bytes in both directions. |

候选包的处理结果与 0.8.5 正式版逐项对照。关闭采样时，整段 L1 C/A 实录的配置和快照逐字节一致。启用默认网格后，新增字段以外的全部数据仍一致。测试副本中原有两条记录，两次重新处理各生成一条新记录，重启后四条记录均完好。旧记录的 Δ ratio 仍可由三点幅度计算，缺少同相分量的两项读数留空。

For an exact comparison, run the [L5 audit](../../../scripts/l5_accuracy.py) for all three policies with the same Python version. On the same 1,405 velocity vectors, `math.dist` gave a maximum error of `0.11944106561799918` m/s in Python 3.9.6 and `0.11944106561799919` m/s in 3.12.16. Both selected sample `5910894000`. The full rerun with 3.9.6 reproduced the Strict reference exactly.

五分钟 L5 动态仿真中，三种策略的 1,405 个速度向量逐项相同。两版 Python 对同一组数据求三维速度误差时，最大值相差约 `1.39 × 10⁻¹⁷` m/s。统一使用生成基准的 Python 3.9.6 复验，全部统计量一致。

## Updates and recovery · 更新与回退

Using the actual six files and a local release description, an isolated build of the 0.8.5 updater selected the correct package, size, URL, install mode and SHA-256 for every platform. The full 158-character bilingual summary fit in all eight settings previews across English and Simplified Chinese, both themes and 490 × 400 and 548 × 608 windows. A separate offline website preview checked both languages, all eight pages, the version history, seven download links and six checksums. The preview stayed local.

在 Apple 芯片 Mac 上，使用 0.8.5 正式版的独立副本测试升级。交换应用后模拟启动失败，更新器自动恢复了原版，程序逐字节一致并通过签名校验。再次升级至候选版并重启，跟踪页仍选中 G16，回放位置为 4.100 秒，“关于”页显示 0.8.6。整个过程使用本地安装包，禁止对外联网。

The [arm64 workflow](https://github.com/Sereinme/GNSScope/actions/runs/51967028522/job/160673130903) downloaded the public [0.8.5 arm64 DMG](../0.8.5/README.md#public-checksums--正式包校验值) from GitHub and through gh-proxy, verified the digest and provenance, and unpacked it in a temporary directory. Both checksum fallbacks passed. The local Mac downloaded the same file directly from GitHub, verified its digest and provenance and unpacked it in 805.26 s. The same checks passed through the configured macOS HTTPS proxy and through gh-proxy.

在隔离的设置页中，0.8.5 和候选版分别通过 GitHub 直连、经系统 HTTPS 代理访问 GitHub 和 gh-proxy 检查更新，六次都显示当前没有更新的正式版。本机直连 GitHub 完成了 0.8.5 安装包下载、摘要及来源验证和解包，耗时 805.26 秒。系统 HTTPS 代理、gh-proxy 和 GitHub 托管构建机也都通过了这些检查。

两套 L5 解算任务库分别从[升级前、升级后的独立备份](../../../GUIDE.zh-CN.md#备份与回退)恢复，旧版回到第 2 个历元（0.400 秒），候选版回到第 3 个历元（0.600 秒）。重启后记录内容及两套归档均与各自备份一致。

## Local checks · 本机构建

The [candidate source](https://github.com/Sereinme/GNSScope/commit/fe9fb1396e1666ceaca319e113467606d7535bb1) includes [bounded PCPS and snapshot changes](https://github.com/Sereinme/GNSScope/pull/290), [tracking and acquisition](https://github.com/Sereinme/GNSScope/pull/291), [figure export](https://github.com/Sereinme/GNSScope/pull/292), [exact JSON in batch manifests](https://github.com/Sereinme/GNSScope/pull/295), [sliding controls](https://github.com/Sereinme/GNSScope/pull/298) and [Windows integration](https://github.com/Sereinme/GNSScope/pull/302). The local release executable on macOS 27.3.1 arm64 had SHA-256 `15be4a1f487028f817dbbd0e25ac153f84f63add18927720af9fd17ba9b8e105` before packaging.

| Check | Result |
| --- | --- |
| Source | Formatting and Clippy passed. The workspace passed 685 tests including 625 library and binary tests. Python passed 102 tests with 0 skipped. Both language editions built and all three site tests passed. |
| Opt-in checks | Cargo ignored 54 tests by default. Separate runs with the same Rust sources passed 38 receiver and 12 desktop tests. Four require the June 2023 recording. |
| Workbench | 11 smoke renders and 698 native renders passed, including recorded loss events. The 18 viewport sizes covered 394,171 elements and 199,712 accessibility nodes without layout warnings. All 13 replay and four workspace scenarios passed, as did signal replay, profile and export checks on disposable copies. |
| L1 C/A | [Measured G31 profiles](tracking.md) matched independent direct integration across 732 complex samples. Serial and parallel snapshots matched. Removing new fields reproduced the original output. Dynamic cold start, all three packed input pairs, four CTTC checks and eight stream runs passed. |
| Acquisition | A single 821 × 20,460 grid exceeded the 128 MiB power-cell budget. Peak, circular exclusion, grid coordinates and random row access matched the reference. In three isolated runs of the [grid regression](../../../crates/gnsscope/src/receiver/acq_grids.rs), peak process RSS ranged from 31,604,736 to 33,062,912 bytes. |
| L2C | Desktop and receiver agreed on 549 epochs and 4,392 rows. Checks covered 48 exact fields and 33 negative cases. The separate reference matched 64 frames, 2,672 ranges and 334 fixes. The L2C and L5 quality checks and independent S1 replay passed. All eight L2C interaction cases, cancellation and restart passed on both 0.8.5 and 0.8.6. |
| L5 | On the short LabSat 4 sky recording, Strict yielded zero fixes. Research and L1 reference each yielded 167. Both are offline research policies. On healthy simulated signals, Strict yielded 85 static fixes and 115 dynamic fixes. Maximum differences from simulated truth were 0.345 m, 0.096 m/s and 0.486 ns or less for the static case, and 0.354 m, 0.086 m/s and 0.525 ns or less for the dynamic case. |
| Storage | The 30 minute and 2 hour synthetic archive checks passed. All 29 fault scenarios and 29 integrity checks passed with fixed copies of the executables. No fault case was skipped. |
| Compatibility | The V01 and V02 copies retained 5 and 1 completed runs, 2 and 1 queued jobs, and six sidecar files each. On both versions, replay resumed at epoch 2 and reached epoch 300 or 10 respectively. Preset versions 3 and 5 loaded in 0.8.6. Versions 6 and 7 round-tripped between 0.8.5 and 0.8.6 byte for byte. |

实录中，G31 在 2.081 秒未确认锁定，原始通道可查看相关点，三项 SQM 均留空。单步至 2.085 秒，Δ ratio 恢复为 +0.09031。相邻历元的峰形变化及两颗卫星的逐行复算见[相关峰验收](tracking.md)。全段实录默认保存 22,369 条峰形，快照体积增加 24.1%。在本机三轮交错测试中，并行处理耗时中位数增加约 7.6%。

## Sliding controls · 按钮滑动反馈

[Issue #297](https://github.com/Sereinme/GNSScope/issues/297) covers the selection background and switch thumb. The [implementation](https://github.com/Sereinme/GNSScope/pull/298) keeps the label and hit target in place. The background travels for 180 ms and the switch thumb for 150 ms. The selected value changes on activation. Reduce Motion moves both to their destination immediately.

在 1568 × 900 的英文深色窗口中，从 Overview 切换到 Tracking。松开鼠标 50 ms 后，加入滑动动画前的候选包中，两处背景仍在原位，不透明度分别为 59% 和 41%。新包只有一块不透明的选中背景，左边缘从 252.00 点滑到 463.70 点，最终停在 535.91 点。下图两列的 12 个截图片段均与新包对应帧逐像素一致。

![Six native frames showing the Chinese analysis tabs and the English acquisition view selector](sliding-controls.png)

左列为 540 × 520 窗口的“总览 → 跟踪”，右列为 1568 × 900 窗口的“2D → Scan summary”。从上到下依次为松开前一帧、松开当帧，以及约 17、50、83、183 ms 后的画面。左侧背景的横坐标从 14.00 点移至 190.77 点，右侧背景的宽度从 32.38 点变为 100.07 点。

We rendered 20 consecutive frames at 60 Hz and 2× scale in each of 64 cases. Both languages and both themes covered forward and reverse tab changes, acquisition modes, settings navigation, language and switches at two sizes. The wide workbench also covered the inspector, signal selection, C/N₀ views and tracking metrics. All 1,280 frames showed one visible indicator in the tested group. The checks compared its pixels with its presented bounds, checked visible text in 4,960 label regions and verified the selection in the accessibility tree on the release frame. Entering About kept the sidebar mounted.

快速连点另以 120 Hz 采样。在两种语言、两种主题和两种窗口尺寸下，每隔约 67 ms 依次切换到“对比”“总览”“观测量”和“信号”，最后重复点击已选中的“信号”页。共检查 8 组、544 帧。每次改向后的前八帧，选中背景与最新目标的距离逐帧缩短。每帧只有一个可见的选中背景，无障碍树同步报告当前页签。这里的 60 Hz 和 120 Hz 是离屏渲染的采样频率，未测量实体显示器的帧率。

The [control tests](../../../crates/gnsscope/src/workbench/controls/tests.rs) exercise interrupted slides, repeated clicks, replay steps, keyboard focus, both kinds of switches and Reduce Motion. The [split view test](../../../crates/gnsscope/src/workspace/tests.rs) changes the tracking metric in one pane while checking the other, then switches panes at minimum width. To reproduce the desktop checks, run `cargo build --release --locked -p gnsscope` and `python3 -B scripts/qa.py source desktop`. The additional pixel sweep used the same native renderer with `--frames 20 --fps 60 --start 1.45 --scale 2` and pointer release at 1.5 s. The rapid reversal check sampled 68 frames at 120 Hz. The first four releases were eight frames apart. A repeat click followed 30 frames later. These are offscreen sampling rates.

## Research figures · 科研图表

The [native export check](../../../scripts/check-u4-export.py) restored a G28 preset after restart. It used 40–70 s on X, 20–55 dB-Hz on Y, grayscale, bold lines and no grid. The five-format export included 770 CSV rows. A separate batch produced ten SVG files. The C/N₀ SVGs matched byte for byte. The trajectory retained meter axes. A second batch preserved an existing height plot, recorded one conflict and wrote nine files. A pre-existing manifest stopped the batch. Unit tests covered write failures and cancellation. Recomputing the ten-figure HTML report reproduced every byte.

| Saved preset | Exported PNG |
| --- | --- |
| ![Research export controls](figure-preset.png) | ![G28 C/N₀ on separate elapsed recording clocks](g28-cn0.png) |

The 2 hour synthetic comparison produced identical 53,641,147-byte CSVs. Peak process RSS was 11,108,352 bytes for streaming and 52,363,264 bytes for the full document. These figures describe the single-file export benchmark. Batch output writes one file at a time.

重启后恢复 G28 图表预设，核对了 770 行数据、五种单图格式及十张对照图。两次导出的 C/N₀ 矢量图完全一致。两段录制按各自文件起点计时，不能据此推断共钟。既有文件、冲突清单、磁盘写满和中途取消均有单独检查。

## Limits · 验收边界

The [June 2023 recording](https://github.com/Sereinme/GNSScope/issues/11) is missing. Four opt-in tests require this input. The [healthy L5 sky validation](https://github.com/Sereinme/GNSScope/issues/33) still needs an independent reference. [Chinese IME](https://github.com/Sereinme/GNSScope/issues/85), [native dialogs and drag and drop](https://github.com/Sereinme/GNSScope/issues/86) and [physical display scaling](https://github.com/Sereinme/GNSScope/issues/87) require separate device checks.

本轮保留 0.8.5 和历史发行资源。缺少 2023 年 6 月的 LabSat 实录，涉及四项按需测试。健康 L5 静态、动态仿真与短实录研究模式的结果不能代替健康天空长实录的精度验证。中文输入法、系统对话框与拖放、跨屏缩放仍需实机验证。
