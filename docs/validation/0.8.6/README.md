# GNSScope v0.8.6 validation · 发行验收

[Bilingual release notes](../../releases/v0.8.6.md) · [Release checklist](../../releases/README.md) · [QA commands](../../qa.md) · [Rollup #289](https://github.com/Sereinme/GNSScope/pull/289) · [Release checks #305](https://github.com/Sereinme/GNSScope/issues/305)

下载后请按[正式包校验值](#public-checksums--正式包校验值)核对文件。候选包与正式包同名，校验清单各自独立。另见[升级与回退](#stable-app-and-recovery--正式版复验与回退)、[实测峰形与 SQM](tracking.md)、[Windows 窗口](#windows-title-bars-and-icons--windows-标题栏与图标)和[验收边界](#limits--验收边界)。

## Public release · 正式发布

[GNSScope v0.8.6](https://github.com/Sereinme/GNSScope/releases/tag/v0.8.6) became the latest stable release at `2026-12-26T18:36:05Z` (北京时间 2026 年 12 月 27 日 02:36:05). GitHub release `498733133` contains six packages and one checksum file. The [tag workflow, attempt 1](https://github.com/Sereinme/GNSScope/actions/runs/51987427100/attempts/1) passed the version check, all four platform jobs and [publication](https://github.com/Sereinme/GNSScope/actions/runs/51987427100/job/160748169321). The six packages passed 66 startup checks in total.

The [annotated tag](https://github.com/Sereinme/GNSScope/tree/v0.8.6) points to [the merge of #289](https://github.com/Sereinme/GNSScope/commit/dea07e2238711761466c0ad51f2a38f284062abc). The only changes since the [last candidate](#candidate-build--候选构建) were two validation documents and three Windows screenshots. The [report at the tag](https://github.com/Sereinme/GNSScope/blob/v0.8.6/docs/validation/0.8.6/README.md) preserves the pre-release results.

| Platform | Packages | Smoke checks | Upgrade from 0.8.0 |
| --- | --- | ---: | --- |
| [macOS arm64](https://github.com/Sereinme/GNSScope/actions/runs/51987427100/job/160737681535) | DMG | 11 | Exchanged an isolated app and verified the version in About. |
| [macOS x86_64](https://github.com/Sereinme/GNSScope/actions/runs/51987427100/job/160737681391) | DMG | 11 | Repeated the app exchange and launch on Intel. |
| [Windows x86_64](https://github.com/Sereinme/GNSScope/actions/runs/51987427100/job/160737681367) | Installer, ZIP | 22 | Upgraded with Inno Setup and checked the saved tracking view after restart. |
| [Linux x86_64](https://github.com/Sereinme/GNSScope/actions/runs/51987427100/job/160737681372) | DEB, tar.gz | 22 | Upgraded with APT on Ubuntu 22.04 and reopened the saved view. |

Windows 安装版与便携版在[正式构建机](https://github.com/Sereinme/GNSScope/actions/runs/51987427100/job/160737681367)上分别检查了十个场景。100%、125%、150%、200% 四档离屏缩放下，标题栏均高 44 pt，窗口按钮的区域与候选版一致。在 100% 缩放下，工作台和设置的四个运行窗口均通过了点击、命中区域及 32 和 128 像素图标检查。便携版、安装版从设置窗口可见到两幅图标核对完成分别用时 6.28 秒、6.38 秒。开始菜单和桌面快捷方式均指向安装目录下的程序及其首个图标。下文的 [Windows 截图](#windows-title-bars-and-icons--windows-标题栏与图标)来自候选构建。

### Public checksums · 正式包校验值

六个正式包共 135,356,507 字节。[SHA256SUMS](https://github.com/Sereinme/GNSScope/releases/download/v0.8.6/SHA256SUMS) 为 615 字节，文件自身的 SHA-256 为 `422d4aa2639d222bbd7e34852bfed4051fb3eba1b9cfccd98a45e975fc6d4d6b`。macOS 13 及以上版本请按芯片选择 DMG，应用使用临时签名，未经 Apple 公证。Windows 安装版与便携版均无发布者签名。Linux 需要 glibc 2.35 或更高版本及 Vulkan。

| File | Bytes | SHA-256 |
| --- | ---: | --- |
| [GNSScope-v0.8.6-macos-arm64.dmg](https://github.com/Sereinme/GNSScope/releases/download/v0.8.6/GNSScope-v0.8.6-macos-arm64.dmg) | 25,171,292 | `c52323b6b5fb846810375578304308632087177489670490711b6d7b33618e34` |
| [GNSScope-v0.8.6-macos-x86_64.dmg](https://github.com/Sereinme/GNSScope/releases/download/v0.8.6/GNSScope-v0.8.6-macos-x86_64.dmg) | 27,176,941 | `254b3536eadb7cdd4ea2d5889f7ff43f428091af9ed735472e42773c4784341d` |
| [GNSScope-v0.8.6-windows-x86_64-setup.exe](https://github.com/Sereinme/GNSScope/releases/download/v0.8.6/GNSScope-v0.8.6-windows-x86_64-setup.exe) | 15,931,322 | `ff02f262c1ceb5e11d9b50ebbd6743bfc26a520fa1c6449d40f2ea85b5132c88` |
| [GNSScope-v0.8.6-windows-x86_64-portable.zip](https://github.com/Sereinme/GNSScope/releases/download/v0.8.6/GNSScope-v0.8.6-windows-x86_64-portable.zip) | 20,199,010 | `9b49f9d57cdef4cc2ddb878e7f4d15e1989d3737d8635810eee79cf18bac81d3` |
| [GNSScope-v0.8.6-linux-x86_64.deb](https://github.com/Sereinme/GNSScope/releases/download/v0.8.6/GNSScope-v0.8.6-linux-x86_64.deb) | 20,401,122 | `4e981f04dc363a205f09dea1401c4844bf436d63ffe1ab69505fc601885c1f60` |
| [GNSScope-v0.8.6-linux-x86_64.tar.gz](https://github.com/Sereinme/GNSScope/releases/download/v0.8.6/GNSScope-v0.8.6-linux-x86_64.tar.gz) | 26,476,820 | `6faecc1ab48c574abfbbee6d1b18833a24ba803e918721d44764170884f6a803` |

We downloaded all six packages and `SHA256SUMS` from GitHub. Each package matched its entry in the four Actions archives byte for byte. All six [provenance checks](https://github.com/Sereinme/GNSScope/attestations) identified the same six files, source commit and tag push to the release workflow on GitHub-hosted runners. Use the [read-only verifier](../../qa.md#release-verification) with `v0.8.6` and commit `dea07e2238711761466c0ad51f2a38f284062abc` to reproduce these checks.

The two Mac executables and the Linux executable matched the final candidate. `GNSScope.exe` had SHA-256 `49db72d318070179181238651a9a43835624b3fc597a37c63e06fd9317457175`. The only 28 differing bytes were in PE timestamps and the debug identifier. The application and installer both embedded all seven icon sizes from 16 to 256 pixels.

[官网更新](https://github.com/Sereinme/GNSScope/actions/runs/51990861782)后，线上八个页面和 51 个静态文件与按正式标签和公开发行信息重建的站点逐字节一致。在[中文](https://sereinme.github.io/GNSScope/zh/#downloads)和[英文](https://sereinme.github.io/GNSScope/#downloads)下载页切换 gh-proxy 和 GitHub 直连，两页的七个链接均随选择变化。展开后显示的六个 SHA-256 与上表一致。通过 gh-proxy 获取的七个文件与 GitHub 原件逐字节相同。

[更新日志](https://sereinme.github.io/GNSScope/zh/changelog/#v0.8.6)保留全部 14 个版本。原有 13 个标签的对象与提交、13 个发行版的标识与正文、91 个资源的标识、大小和摘要均与发布前一致。另行下载的 [0.8.5](https://github.com/Sereinme/GNSScope/releases/tag/v0.8.5) 六包和校验清单与原存档逐字节相同，六包均通过来源验证。

### Stable app and recovery · 正式版复验与回退

在 Apple 芯片 Mac 上，分别用 0.8.4 和 0.8.5 的更新器核对正式发行信息。两版都为六个安装包选对了文件并验证了构建来源。用独立应用副本模拟新版启动失败后，两版都自动恢复原程序。再次升级并重启，工作台仍停在 G16 的 4.100 秒处，“关于”页显示 0.8.6。0.8.5 更新页在中英文、深浅主题和两种窗口尺寸的八个组合中均能完整显示 158 字符的发行摘要。

The 0.8.5 updater downloaded the Apple silicon DMG, verified its digest and provenance and unpacked it through gh-proxy (10.89 s) and through GitHub using the configured macOS HTTPS proxy (11.92 s). Both checksum fallback paths gave the same digest. The 0.8.5 Settings page offered 0.8.6 and started downloading. Cancelling restored the download button. The GitHub route showed the bilingual summary and gh-proxy suppressed the relayed text. Version 0.8.6 reported that it was current on both routes.

**无代理直连。** 本机不经系统代理访问 GitHub 时，0.8.5 更新器第一次下载超时，第二次未取得版本信息。随后两次均下载了完整 DMG 并通过 SHA-256 校验，但匿名请求构建来源证明时遇到限流。更新器在解包前停止。另行重试设置页时，0.8.5 能识别 0.8.6、开始下载并响应取消，0.8.6 显示已是最新版。该网络条件下的完整自动更新仍未验证。遇到同类问题可稍后重试，或在“设置 → 更新”切换至 gh-proxy。后续改进由 [#306](https://github.com/Sereinme/GNSScope/issues/306) 跟踪。

更新线路和启动检查偏好经过 12 种配置、共 48 次隔离启动验证。其中十种配置由 0.8.4 或 0.8.5 实际保存，两种补测旧版界面无法直接写出的字段组合。升级、重新保存和重启后，选项与预期一致。另按[备份与回退步骤](../../../GUIDE.zh-CN.md#备份与回退)独立恢复升级前后的解算任务库。0.8.5 回到第 2 个历元（0.400 秒），0.8.6 回到第 3 个历元（0.600 秒）。两次恢复均保留了对应备份中的记录和 L5 归档。

The Apple silicon executable had SHA-256 `772a08cd30b1a1817785e8453b275b90ba45f9b9dcbd2b1ebf097140baed5f21`. On macOS 27.3.1 it passed 11 smoke checks on a read-only mount with outgoing network traffic blocked. In ten scenes the top 44 pt matched the candidate Mac renders pixel for pixel. The Windows checks above used the same scene sizes and scales.

Of 698 workbench renders, 523 matched the local build pixel for pixel. Differences in the other 175 were confined to timestamps, test paths and their tooltips. The selected regions matched in all 1,824 [animation frames](#sliding-controls--按钮滑动反馈). All 13 replay and four workspace cases passed. The 36 experiment files matched the local build, including the ten-figure report. All 18 receiver CSVs matched the public 0.8.5 app byte for byte.

从 0.8.5 升级 V01 和 V02 两份解算任务库副本后，分别保留 5 条和 1 条已完成记录、2 个和 1 个排队任务，以及每份库的 6 个归档文件。两份库都从第 2 个历元恢复，分别回放至第 300 和第 10 个历元。29 项归档写入故障测试和 29 项完整性检查全部通过。

短时 L5 天空实录在 Strict 下没有定位解，Research 和 L1 reference 各有 167 个解，两者仅用于离线研究。五分钟健康信号仿真中，三种策略各得到 1,405 个解。四次离线重算均逐字节复现了各自的实验报告。另对候选包和正式包分别新建的任务核对开始时间、归档标识、归档校验值及快照摘要，这些字段与各自的库一致，两次处理的事件和历元数据逐字节相同。[健康 L5 天空实录精度](https://github.com/Sereinme/GNSScope/issues/33)仍待独立真值验证。

The tagged source passed formatting, Clippy, 685 Rust workspace tests and 102 Python tests. The Rust total includes 625 library and binary tests. Python skipped none. Of 54 tests ignored by default, 38 receiver and 12 desktop tests passed separately. Four still require the [June 2023 recording](https://github.com/Sereinme/GNSScope/issues/11). The receiver checks covered four CTTC cases, eight streaming runs, a dynamic L1 C/A cold start, all three packed input pairs and the independent S1 replay.

On the full LabSat 4 L1 C/A recording, [serial and parallel processing](../../../crates/gnsscope/src/receiver.rs) produced identical snapshots. With and without profile sampling, 489 of 1,346 epochs had a position. Saving 22,369 profiles increased the snapshot from 49,740,973 to 61,741,283 bytes (+24.1%). Removing the new fields reproduced every byte of the original snapshot. The [direct integration check](tracking.md#receiver-and-replay-checks--接收机与回放) reproduced 732 complex G31 taps within `4.021 × 10⁻¹⁰` receiver units.

正式包处理同一段实录时，G31 暂停后的两帧均停在样本 `30833220`（3.014 秒），21 点复相关值保持不变，Δ ratio 为 `−0.01209`。恢复后推进至样本 `38147670`（3.729 秒），峰形随之变化，Δ ratio 为 `−0.01173`。按绝对样本号从已完成记录中取出 Early、Prompt 和 Late 读数，独立复算的五帧 Δ ratio 均与界面显示的五位小数相符。暂停发生的时刻取决于处理进度。

对实录前三秒分别使用 21、31、41 和 61 点网格。以 61 点网格为基准，其他三种网格在相同延迟处的 1,975,785 个复相关值均与基准一致。关闭峰形采样后，仍可由原有三点幅度计算 Δ ratio，另两项同相指标留空。四种网格和关闭采样这五种设置在同一积分窗给出相同的 Δ ratio。

The G31 and G28 exports contained 8,076 SQM rows. We recomputed all 7,878 reported values from the stored channel measurements. The maximum absolute difference was `1.11 × 10⁻¹⁶`. The other 198 rows had no value because the channel lacked confirmed lock (147) or a measurement (51). The 20 files covering both satellites, both charts and all five formats matched the local exports. Each batch manifest retained the exact JSON of its figure.

另用 30 分钟和 2 小时的合成数据比较流式导出与整份导出。两种方法的 CSV 逐字节一致，分别为 13,308,161 和 53,641,147 字节。两小时用例中，流式导出的进程峰值内存为 11,436,032 字节，耗时 1.81 秒。整份导出为 57,114,624 字节，耗时 0.95 秒。这里只计单份 CSV 的导出，[长时间原始 IQ 处理](https://github.com/Sereinme/GNSScope/issues/46)另行验证。

## Candidate build · 候选构建

This candidate includes the [Windows title bar and icon fixes](https://github.com/Sereinme/GNSScope/pull/302). The [previous candidate](https://github.com/Sereinme/GNSScope/blob/b359abb7d2c5161861d0b4cd70ba1785eb7f7c4c/docs/validation/0.8.6/README.md) introduced the sliding controls and has its own checksums. The [earlier report and checksums](https://github.com/Sereinme/GNSScope/blob/a4c1882de0a11f8dd185b563a6eb996e4855bf6d/docs/validation/0.8.6/README.md) apply to the packages reviewed in [#287](https://github.com/Sereinme/GNSScope/issues/287). [0.8.5](https://github.com/Sereinme/GNSScope/releases/tag/v0.8.5) remained the public release throughout candidate testing.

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

下表仅适用于 `fe9fb13` 的手动构建。六个文件与上一轮同名，合计 135,334,738 字节。候选包的 `SHA256SUMS` 为 615 字节，SHA-256 为 `5d7bc23f041211ef9ba6c754aa926438b8bdc1df75803f6a0ee81a9f68652804`。候选归档保留七天。公开下载请使用[正式包校验值](#public-checksums--正式包校验值)。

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
