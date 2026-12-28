# GNSScope v0.8.9 validation · 发行验收

[Release notes · 双语发行说明](../../releases/v0.8.9.md) · [汇总 PR #367](https://github.com/Sereinme/GNSScope/pull/367) · [候选验收 #399](https://github.com/Sereinme/GNSScope/issues/399) · [正式发布 #400](https://github.com/Sereinme/GNSScope/issues/400)

从[官网](https://sereinme.github.io/GNSScope/zh/#downloads)或 [GitHub](https://github.com/Sereinme/GNSScope/releases/tag/v0.8.9) 下载后，请核对[正式包校验值](#public-checksums--正式包校验值)。升级前请先[备份完整任务库](../../../GUIDE.zh-CN.md#备份与回退)。另见[正式版复验与回退](#stable-app-and-recovery--正式版复验与回退)、[未覆盖项](#未覆盖项)和[三平台整窗走查](review/README.md)。

## Public release · 正式发布

[GNSScope v0.8.9](https://github.com/Sereinme/GNSScope/releases/tag/v0.8.9) became the latest stable release at `2026-12-28T16:06:54Z` (北京时间 2026 年 12 月 29 日 00:06:54). GitHub release `501122199` contains six packages and `SHA256SUMS`. The [first attempt](https://github.com/Sereinme/GNSScope/actions/runs/52328124262/attempts/1) passed the version check, built all four targets and [published the release](https://github.com/Sereinme/GNSScope/actions/runs/52328124262/job/161856191464).

The [annotated tag](https://github.com/Sereinme/GNSScope/tree/v0.8.9) `bbe35ca24885fd07bff5efa19ab8fa1b5fd023e7` points to the [merge of #367](https://github.com/Sereinme/GNSScope/commit/baf4c3e31ecdf626aaa0987c448a3ae8f22145e2), `baf4c3e31ecdf626aaa0987c448a3ae8f22145e2`. Its tree matches `31a8fbc`. The [13 files changed since the candidate](https://github.com/Sereinme/GNSScope/compare/97e6dc0ede5e59fb7e767d176a8fb9a43dfe1186...v0.8.9) contain documentation and website copy. The receiver, workbench, lockfile, packaging scripts and release workflow stayed unchanged.

六包各通过 12 项启动检查，共 72 项。四个构建目标均从 0.8.0 升级并重启，核对历史记录和关于页版本。

- [Apple 芯片 Mac](https://github.com/Sereinme/GNSScope/actions/runs/52328124262/job/161840041501) 和 [Intel Mac](https://github.com/Sereinme/GNSScope/actions/runs/52328124262/job/161840041546) 均首次创建 DMG 成功。只读挂载后核对签名、架构、最低系统版本和许可证。两种架构的应用替换与重启均通过。
- [Windows](https://github.com/Sereinme/GNSScope/actions/runs/52328124262/job/161840041506) 安装版与便携版主程序一致，主线程栈预留 8 MiB，初始提交 4 KiB。另在 0.8.7 的安装目录分别执行旧版和当前更新命令，两次均只启动一个工作台，恢复记录后正常退出。
- [Linux](https://github.com/Sereinme/GNSScope/actions/runs/52328124262/job/161840041426) DEB 安装升级成功。DEB 与 tar.gz 中的 x86_64 程序、桌面入口、图标、指南和许可证一致。

Windows 两种包的工作台和设置窗口共通过 40 次窗口操作与 32 次命中检查。96 DPI 下，便携版的两次设置窗口还原分别用时 250、204 ms，安装版两次均为 203 ms。四次都恢复了原来的位置和 744 × 488 客户区。20 个离屏场景的尺寸、缩放和标题栏边界与候选记录相同。逐像素对照使用[候选包的截图](#候选构建与校验值)。[早期还原超时](https://github.com/Sereinme/GNSScope/issues/363)在本次自动化复验中未出现，人工单击仍待验证。

在 macOS arm64 上逐一核对标签中的 897 个文件后，重新运行 `source rust-workspace receiver l1-dynamic ls4`。格式、Clippy、806 项 Rust 工作区测试、125 项 Python 测试，以及 CTTC 5 项、L1 动态仿真 1 项、LabSat 4 配对 3 项均通过。八组串并行运行的 176 个字段与[候选构建](#源码和接收机)一致。Python 无跳过。Rust 默认忽略的 61 项中，57 项在候选源码上另行验证通过，4 项[缺少录制](#未覆盖项)。

发布前后分别核对 `data/` 原始清单列出的 401 份文件，共 110,529,036,237 字节，摘要全部相符。另在 `data/qa/` 下核对 246 个历史测试输入路径和本轮 72 个输入路径，包括模拟录制离线的链接。318 个路径对应 223 个不同的文件，历史路径与归档内容一致。

## Public checksums · 正式包校验值

Use the [verification command](../../qa.md#release-verification) to check the downloads and their GitHub build attestations. The [candidate packages](#候选构建与校验值) have the same filenames and a separate set of checksums.

六个正式包共 141,380,054 字节。macOS 13 及以上版本请按芯片选择 DMG，应用使用临时签名，未经 Apple 公证。Windows 包无发布者签名。Linux 需要 glibc 2.35 或更高版本及 Vulkan。

| 正式下载 | 字节数 | SHA-256 |
| --- | ---: | --- |
| [GNSScope-v0.8.9-macos-arm64.dmg](https://github.com/Sereinme/GNSScope/releases/download/v0.8.9/GNSScope-v0.8.9-macos-arm64.dmg) | 26,005,438 | `5a2894515950e1c716329d5cd8f59c9cec3cc5188eb042eb4d4d042e2589949d` |
| [GNSScope-v0.8.9-macos-x86_64.dmg](https://github.com/Sereinme/GNSScope/releases/download/v0.8.9/GNSScope-v0.8.9-macos-x86_64.dmg) | 28,083,154 | `98d8a828dd4f1b1853e1911b29f854895e9e659f65232aba3e2e63f13bc3b0d6` |
| [GNSScope-v0.8.9-windows-x86_64-setup.exe](https://github.com/Sereinme/GNSScope/releases/download/v0.8.9/GNSScope-v0.8.9-windows-x86_64-setup.exe) | 16,571,272 | `a35cf20d46b0022967ed0836c8a5ae02f17c51eba4ec674f9ad22e24c0e0d29d` |
| [GNSScope-v0.8.9-windows-x86_64-portable.zip](https://github.com/Sereinme/GNSScope/releases/download/v0.8.9/GNSScope-v0.8.9-windows-x86_64-portable.zip) | 21,058,191 | `0df2c4b0ae18f49110f8792ac582e9df410b13912d521ec16a258afadef1545b` |
| [GNSScope-v0.8.9-linux-x86_64.deb](https://github.com/Sereinme/GNSScope/releases/download/v0.8.9/GNSScope-v0.8.9-linux-x86_64.deb) | 21,588,418 | `2eb4d3e324ab17eeec0ad5ca0b199b1eaad6de56ed3ac9bce74563d1d115fe2f` |
| [GNSScope-v0.8.9-linux-x86_64.tar.gz](https://github.com/Sereinme/GNSScope/releases/download/v0.8.9/GNSScope-v0.8.9-linux-x86_64.tar.gz) | 28,073,581 | `a7edac80b6bc48bbff548a14afa954c450c812104cbac5907a72eb9018de8e59` |
| [SHA256SUMS](https://github.com/Sereinme/GNSScope/releases/download/v0.8.9/SHA256SUMS) | 615 | `d868c8b819e195e9a2636a308a0362249e6d795d014ac554e3421c857bc28eac` |

All six downloads matched `SHA256SUMS` and the corresponding files in the four Actions archives byte for byte. The [signed build attestation](https://github.com/Sereinme/GNSScope/attestations) covers all six packages. Each verification identified the same tag push, source commit, GitHub-hosted runner and release workflow attempt. The annotated Git tag itself is unsigned.

Both macOS executables and the Linux executable matched the final candidate byte for byte. The Windows executable differed in 24 bytes confined to PE timestamps and the debug identifier. The bilingual READMEs and guides bundled for Windows and Linux matched the tagged files after line-ending normalization.

### 官网与历史版本

[官网部署](https://github.com/Sereinme/GNSScope/actions/runs/52333055801)完成后，用正式标签和 17 份发行记录重建站点。线上中英文八页及 51 个静态文件均与构建结果逐字节相同。GitHub 公开正文与[标签中的双语发行说明](https://github.com/Sereinme/GNSScope/blob/v0.8.9/docs/releases/v0.8.9.md)一致。43 处链接涉及 27 个不同目标，均已核对。正文引用的 10 个 PR 的合并提交都在[相对 0.8.8 新增的 45 个提交](https://github.com/Sereinme/GNSScope/compare/v0.8.8...v0.8.9)中。

从线上取回页面后，在 Chromium 和 WebKit 中检查 160 组布局，覆盖 320 至 1,440 像素宽度，包括 32 组禁用脚本的页面。首页可切换八张工作台截图，放大后可按 Esc 关闭。两种语言的手册各有 82 行参数。搜索周号来源、指定录制日期和手动参考周，12 次均跳转至对应行。切换语言后，[在线手册](https://sereinme.github.io/GNSScope/zh/guide/#pvt-settings)保留定位章节，[更新日志](https://sereinme.github.io/GNSScope/zh/changelog/#v0.8.9)保留版本号。Chromium 的 20 个 axe 检查状态均未报告违规。

在[中文](https://sereinme.github.io/GNSScope/zh/#downloads)和[英文](https://sereinme.github.io/GNSScope/#downloads)下载区切换 GitHub 与 gh-proxy，七个链接均随之切换，页面上的六个摘要与上表一致。使用 macOS 的 HTTPS 代理设置，分别从两条线路下载全部七个文件，均与 GitHub API 返回的文件逐字节相同。

发布前后的 16 个旧标签及对应提交、16 份发行记录和 112 份下载资源保持不变。重新下载 16 份旧校验清单，核对 96 个安装包的摘要。另从 [0.8.5 发行页](https://github.com/Sereinme/GNSScope/releases/tag/v0.8.5)重新取得七份文件，与发布前逐字节一致，六个包的构建来源均验证通过。

## Stable app and recovery · 正式版复验与回退

在 macOS 27.3.1 arm64 上，分别从候选包、标签工作流归档和公开下载的 DMG 只读挂载点断网启动应用。每次均通过 12 项检查，导出的 CSV 一致。三份应用内的九个文件分别逐字节相同。复制应用后，各组复验都使用独立任务库。主程序的 SHA-256 为 `a4a89392863f9ea94f66060f31175eab90e678336db520dab20b88f70b40aebc`。

九批共 28 项检查通过，包括 886 个原生渲染场景、45 次草稿启动、142 份草稿控件树、13 个回放场景和 29 项 L5 写入故障。对比本地构建与候选包，再对比候选包与正式包。每轮均核对 467,960 个界面元素和 240,771 个辅助功能节点。589 个画面逐像素相同，另 297 个画面的差异仅出现在已核实的记录时间、临时路径或对应提示内。三平台缩放结果见[整窗复验](review/README.md)。

### 参数与归档

在五种信号各自的配置页修改 112 个输入框、反转 38 个开关并选用宽相关峰网格。每种信号处理 421 ms 的零值 I/Q，合计 31,009,176 个样本。重启并从记录复制配置后，参数均与提交值一致。五份设置与候选包逐字节相同。L5 的两次运行各自生成归档标识和校验值，均与对应的 SQLite 记录匹配。事件和历元两份 `records` 文件逐字节一致。零值输入只检查参数传递、处理时钟和历史恢复。

另以实录和仿真复验[五种信号](review/README.md#接收机与回放)。112 份基线 CSV 和 22 份调参 CSV 均与本地构建逐字节相同。

- **GPS L1 C/A** 在无日期、手动参考周、指定日期、自动读取 INI 和时间冲突五种情形下，各得到 1,346 份快照和 63 个定位历元。
- **GPS L1C 和北斗 B1I** 分开处理。L1C 动态仿真得到 18 次定位。Skydel 的 600 个历元解出 72 帧，未产生定位解。B1I 上海、芬兰实录分别定位 99 和 184 次。
- **GPS L2C** 的 549 个历元共导出 4,392 行，逐行核对 48 个字段，另通过 33 个反例。S4 独立复算匹配 64 帧、2,672 条伪距和 334 个定位结果。
- **GPS L5** 的天空实录在默认严格策略下没有定位解。研究和 L1 参考策略各得到 167 个定位历元，仅供离线研究。短时健康仿真在严格策略下得到动态 115 次、静态 85 次定位。

### 整段录制与仿真

候选和正式程序分别处理下表中的文件。对照 [0.8.8](../0.8.8/README.md#stable-app-and-recovery--正式版复验与回退)，L1 C/A 的采样位置、定位结果和候选解一致。L2C 与 L5 的历元 CSV 逐字节相同，L5 的帧、事件和历元归档数据也分别相同。

| 输入 | 定位次数 | 对照结果 |
| --- | ---: | --- |
| L1 C/A 动态仿真，LabSat 4 | 251 | 共 1,222 份快照，其中 1,018 份带定位结果，截断周为 142。从 49 s 到 299 s 每秒得到一个新解。 |
| L2C 静态仿真，200 s | 700 | 1,000 个历元，7,601 行。直接读取 `.LS4` 与读取解包数据的导出一致。 |
| TEX-CUP L2C 实录，300 s | 934 | 1,500 个历元中 566 个无解。934 个定位历元的坐标和速度都能按 GPS 时间匹配参考轨迹。原文件离线重启后，再次导出的 10,481 行与首次导出一致。 |
| L5 静态仿真，200 s，严格策略 | 790 | 24.2 s 首次定位。真值截至 199.99 s，末次定位在 200 s，前 789 个匹配历元的三维位置误差 RMS 为 0.260 m。 |
| L5 动态仿真，300 s，严格策略 | 1,405 | 19.2 s 首次定位。全部定位历元均有真值，三维位置误差 RMS 为 0.245 m。 |

对 TEX-CUP 的 333 行参考轨迹按 GPS 周和周内秒线性插值，间隔不超过 1 s，不做外推。934 个匹配历元的三维位置误差 RMS 为 8.730 m。复验使用[实录轨迹对照](../../../scripts/l2c_accuracy.py)和 [L5 仿真对照](../../../scripts/l5_accuracy.py)，并从导出的地心地固坐标独立复算。两个 L5 数值只适用于对应的仿真输入。[健康 L5 天空实录精度](https://github.com/Sereinme/GNSScope/issues/33)仍待验证。

### 0.8.8 更新器

用 0.8.8 源码的隔离测试程序读取正式发行数据，逐一核对六个包的文件名、大小、摘要和来源证明。中英文、深浅主题和 490 × 400、548 × 608 两种设置窗口共八组，均完整显示 173 字符的双语摘要。用 macOS arm64 正式包替换隔离副本，模拟新版无法启动，验证更新器自动恢复 0.8.8。正常更新并重启后，关于页显示 0.8.9，原有 G16 选择和 `T + 4.100 s` 回放位置保持不变。

在线复验时，旧版更新器经 GitHub 和 gh-proxy 分别下载并验证 arm64 DMG，两条线路从 `SHA256SUMS` 回退读取的摘要也都与正式包一致。GitHub 请求使用系统 HTTPS 代理，gh-proxy 的完整 DMG 下载单独直连该服务。用正式应用副本打开**设置 → 更新**，0.8.8 在两条线路上都能发现 0.8.9，取消下载后可以重试或稍后更新。GitHub 线路显示双语摘要，gh-proxy 线路显示中转提示。0.8.9 在两条线路上都报告没有更高的正式版。

### 模板与任务库回退

在 0.8.8 与 0.8.9 之间双向加载并另存 11 份模板，覆盖格式版本 1、6、7、8、13、17、18、19。22 份副本与输入逐字节相同。两版均拒绝了测试用的版本 20 模板，未改写原文件或新增运行记录。

从 0.8.8 启动两个旧库的独立副本，再用 0.8.9 升级和重启。V01、V02 分别恢复至第 2 / 300 和第 2 / 10 个历元，均可跳到末历元。与候选包相比，记录、队列、归档绑定、回放位置和每个库的六个 L5 配套文件均一致。[V01 完整性检查的限制](../../adr/0003-sqlite-processing-run-library.md#segmented-l5-replay-in-080)仍然适用。

将 0.8.8 的任务库与 L5 配套文件一起备份。升级后另存完整副本，移走测试用的 IQ 文件，再将两套备份分别恢复到空目录。0.8.8 重开原记录时停在 0.400 s。0.8.9 分别恢复到 0.400 s、0.600 s 和 3.22000002 s，最后一条 V03 记录的 24 个历元重新导出后与原 CSV 逐字节相同。两套备份的摘要均未改变。回退时请让旧版打开升级前的备份副本，详见[操作步骤](../../../crates/gnsscope/README.md#升级与回退步骤)。

## 候选构建与校验值

[手动构建](https://github.com/Sereinme/GNSScope/actions/runs/52320428620)取自 `dev/0.8.9` 的 [`97e6dc0`](https://github.com/Sereinme/GNSScope/commit/97e6dc0ede5e59fb7e767d176a8fb9a43dfe1186)。下表用于复查候选归档。正式包使用相同文件名，下载后请以[正式发行页](https://github.com/Sereinme/GNSScope/releases/tag/v0.8.9)的 `SHA256SUMS` 为准。

| 候选文件 | 字节 | SHA-256 |
| --- | ---: | --- |
| `GNSScope-v0.8.9-macos-arm64.dmg` | 25,980,404 | `872adc92fb3b810ff0f6a3e28301fbcf2b37669f8bac58605f127bc88ba4d8a8` |
| `GNSScope-v0.8.9-macos-x86_64.dmg` | 28,082,435 | `ceb00869eafc3ee8013bb4f5594a2bbf24cc1fbb9a906023ea8b852627a94cfa` |
| `GNSScope-v0.8.9-windows-x86_64-setup.exe` | 16,567,623 | `c154870cf37b1ab32ab3985a67111ef0b8917a297d7a6ae5ad69d2c37bb16995` |
| `GNSScope-v0.8.9-windows-x86_64-portable.zip` | 21,058,229 | `b93c4bcca11dc6f06b227e1e838a970022692a3292a20fecfcccc7fd8493d0ac` |
| `GNSScope-v0.8.9-linux-x86_64.deb` | 21,574,560 | `adca33f7abca3bb4f50251c9ce4f3c95f65a57ea1257678a558c19a879616742` |
| `GNSScope-v0.8.9-linux-x86_64.tar.gz` | 28,073,881 | `2bccd5699403bccee723406b15d2fb05007a500c2db8b76dc809de59eb79d3e6` |

[首轮](https://github.com/Sereinme/GNSScope/actions/runs/52320428620/attempts/1)完成版本检查、四平台打包和从 0.8.0 升级重启，跳过发布。六包各通过 12 项启动检查，包括从带同名 INI 的录制进入 L1 选择行。逐一核对 Actions 归档摘要和解包后的文件。

- [Apple 芯片](https://github.com/Sereinme/GNSScope/actions/runs/52320428620/job/161813623408)和 [Intel](https://github.com/Sereinme/GNSScope/actions/runs/52320428620/job/161813623331) 两份 DMG 均首次创建成功。只读挂载后核对镜像、架构、临时签名、最低系统 macOS 13、版本与许可证。两份应用均未经 Apple 公证。
- [Windows 安装版与便携版](https://github.com/Sereinme/GNSScope/actions/runs/52320428620/job/161813623315)的程序一致，主线程栈预留 8 MiB，初始提交 4 KiB。两包均无发布者签名。在 0.8.7 安装目录分别按旧版和当前更新命令安装，两次各打开一个工作台，恢复记录后正常退出。真实窗口自动化通过 40 个操作和 32 次命中检查。四档离屏缩放下，10 对整窗截图逐像素一致，60 个窗口按钮的名称、位置和操作可用，图标最低对比度为 9.18∶1。
- [Linux DEB 与 tar.gz](https://github.com/Sereinme/GNSScope/actions/runs/52320428620/job/161813623305)的 x86_64 程序、桌面入口、图标与文档一致。DEB 声明 `libc6 >= 2.35`。

### 源码和接收机

在 macOS arm64 上运行[项目检查](../../qa.md#choose-checks)。格式、Clippy、806 项 Rust 工作区测试和 125 项 Python 测试通过，Python 跳过 0 项。Rust 默认忽略 61 项，另行验证通过 57 项，[四项缺少原始录制](#未覆盖项)。官网的 3 项单元测试通过。

CTTC 实录 5 项、L1 动态仿真 1 项和 LabSat 4 原生配对 3 项通过。CTTC 和 LabSat 4 各跑串行、捕获并行、跟踪并行和两者并行四种模式。CTTC 每次得到 750 个定位历元，首次定位在 25.1 s。LabSat 4 每次得到 63 个，首次在 47 s。八组运行的 176 个字段与[开发基线](review/README.md)相同，涵盖有序事件、观测、定位和最终状态摘要。六通道合成任务分别运行 1,800 s 和 7,200 s，每种时长的八项长记录导出检查均通过。

### 候选应用与任务库

从 [Apple 芯片 Mac 的候选 DMG](https://github.com/Sereinme/GNSScope/actions/runs/52320428620/job/161813623408) 提取应用，主程序 SHA-256 为 `a4a89392863f9ea94f66060f31175eab90e678336db520dab20b88f70b40aebc`。直接从只读挂载点断网启动，12 项检查通过。复制后使用独立任务库，通过 886 项原生渲染、45 次草稿启动、142 份控件树和 13 个回放场景。两条在线更新线路均正确报告没有更高的稳定版本。

- **修改参数。** 在五个独立任务中用[参数脚本](https://github.com/Sereinme/GNSScope/blob/d6444718d6e5d9c51b2d218ba210e187072d409c/scripts/check-visual-settings.py)改写 112 个默认输入框、反转 38 个开关，并选用宽相关峰网格。全零 Int8 I/Q 仅用于检查参数传递、采样数和重启后从已完成任务复制出的草稿。各任务处理 421 ms。L1 C/A 的 421 份快照连续，其他四种信号均可回放到 140、280、420、421 ms。
- **五种信号。** 九批共 28 项检查通过，112 份 CSV 与本地构建逐字节一致。L1 C/A 的五种周号情形各有 1,346 份快照和 63 个定位历元。L5 天空实录严格策略无定位解，研究和 L1 参考策略各 167 个定位历元。健康 L5 仿真分别得到动态 115 个和静态 85 个定位历元。另测 B1I 实录、L1C 仿真、滤波与质量门限及 29 项 L5 写入故障，条件见[接收机与回放](review/README.md#接收机与回放)。
- **实录对照。** L2C 的 549 个历元共导出 4,392 行，逐行核对 48 个字段，另有 33 项反例通过。S4 独立检查匹配 64 帧、2,672 条伪距，复算 334 次定位。L2C、L5 参数对照另经 34 次启动，22 份 CSV 与本地构建逐字节一致。
- **升级与回退。** 使用 0.8.8 正式应用和 V01、V02 旧库的独立副本，检查记录、队列、绑定、游标和事件与历元两套归档。重启后分别恢复到历元 2 / 300 和 2 / 10。另从升级前备份恢复 0.8.8，再从升级后备份恢复候选应用。在 IQ 离线时重开三条记录，分别回到 0.400 s、0.600 s 和 3.22000002 s。V03 的 24 个历元重新导出后与首次结果相同。两份备份的文件摘要未变。

### 旧版更新器和官网预览

用候选包的真实大小、摘要和拟发布正文生成本地更新信息。0.8.8 更新器识别全部六包。中英文各用深浅主题及 490 × 400、548 × 608 两种窗口，八组均完整显示 173 字符的三行摘要。对隔离的 macOS arm64 应用模拟新版启动失败，验证自动恢复 0.8.8。正常安装后再次启动，关于页显示 0.8.9，原有 G16 与 `T + 4.100 s` 保持不变。

在本地分别用原有 16 份发行记录和加入候选信息的 17 份记录构建官网。两次均核对中英文八页、六个包的摘要、GitHub 和 gh-proxy 两条线路的七个链接。Chromium 和 WebKit 每轮共检查 160 组布局，包含禁用脚本的页面。两种语言均可检索周号来源、录制日期和手动参考周，再切到另一语言的同一节。每轮 Chromium 的 20 个 axe 检查状态均未报告违规。

## 未覆盖项

| 条件 | 仍需验证的内容 |
| --- | --- |
| [#11](https://github.com/Sereinme/GNSScope/issues/11) | 缺少 2023 年 6 月 20 日的 LabSat 录制。四项历史捕获、跟踪、定位和性能测试未运行。 |
| [#33](https://github.com/Sereinme/GNSScope/issues/33) · [#331](https://github.com/Sereinme/GNSScope/issues/331) | 缺少有独立真值的健康 L5 天空实录，以及可同时核对 CNAV-2 和定位真值的 L1C 天空实录。健康 L5 与 L1C 的仿真定位结果只适用于相应场景。 |
| [#85](https://github.com/Sereinme/GNSScope/issues/85) · [#86](https://github.com/Sereinme/GNSScope/issues/86) | 仍需用真实中文输入法和候选窗、系统文件对话框、拖放及读屏软件进行人工复核。 |
| [#87](https://github.com/Sereinme/GNSScope/issues/87) · [#363](https://github.com/Sereinme/GNSScope/issues/363) | 仍需实体跨屏缩放、Wayland 硬件 GPU 和 Windows 人工单击检查。早期 Windows 还原超时的具体原因尚未确定。 |

## 开发验证索引

[选择录制和管理草稿](#选择录制和管理草稿) · [等待录制检查](#等待录制检查) · [录制文件移走后](#录制文件移走后) · [信号选择](#信号选择) · [专用视图与卫星表](receivers/README.md) · [键盘、回放与实验对照](focus/README.md) · [官网导航与触控](pages/README.md) · [Wayland 重绘与 Windows 启动](platforms/README.md)

## 整窗走查

**[第二轮逐页复验](review/README.md)** 记录了三平台四档缩放下的表格翻列、卫星标识、双语对比和配置校验。可直接查看[五种信号的最窄配置](review/docks-zh.webp)、[跟踪表修复前](review/tracking-before.webp)、[修复后](review/tracking.webp)和[末列读数](review/tracking-end.webp)。

按[首次走查](https://github.com/Sereinme/GNSScope/issues/281#issuecomment-8138248918)中的影响顺序，从选择录制到复核导出逐项验收。各节保留同尺寸的中英文对照图和复验入口。

| 操作 | 走查结果 | 验收记录 |
| --- | --- | --- |
| 新建分析、选择文件 | 原文件一直留在编辑区，唯一信号仍像可切换的整行选项。新建从空白页开始，文件操作放在文件名旁，单项显示为只读值。 | [草稿](#选择录制和管理草稿) · [信号](#信号选择) |
| 暂停、跟随、查看单星 | 专用视图的入口和表头不一致，窄窗曾重复显示跟随按钮。各视图共用任务操作，回放单独控制。状态用文字标明，单位随列或数值显示。 | [四种专用视图](receivers/README.md) |
| 整理运行、定位到同一历元 | 方向键可能误动游标。现在可在页签和分组选项中浏览后确认。另测长文件名提示、运行菜单、弹窗焦点、图表范围和 A/B 游标。 | [八页、侧栏和设置](focus/README.md#页签与回放) |
| 对照与导出 | L5 时间基准只有一项，多运行表格会随说明文字错行。现在固定基准附原因，按指标对齐表头和读数，导出后独立复算。 | [实验对照](focus/README.md#实验对照) |
| 查阅手册、选择下载 | 手机菜单触控区偏小，键盘和切换语言时容易丢失当前位置。补齐焦点、锚点和 44 × 44 CSS 像素触控区。 | [双语官网](pages/README.md) |

## 选择录制和管理草稿

[#366](https://github.com/Sereinme/GNSScope/issues/366) · [使用说明](../../../GUIDE.zh-CN.md#新建分析和继续草稿) · [Recording picker](../../../GUIDE.md#start-or-continue-a-draft)

在 macOS arm64 上用同一组 LabSat 4 录制和同名 INI，对照 0.8.8 正式应用和 0.8.9 本地优化构建。两边分别使用空任务库，窗口均为 1568 × 900。

| 操作 | 0.8.8 | 0.8.9 开发版 |
| --- | --- | --- |
| 打开 L2C 后再次点新建分析 | [仍绑定原文件](before-draft-zh.png) | [空白页，可继续或清空](../../screenshots/v089/draft-zh.png) |
| 中文浅色，选择 L2C | [换文件入口在右上角](before-recording-zh.png) | [文件名旁有更换和清空按钮](../../screenshots/v089/recording-zh.png) |
| English, dark, L2C | [Folder icon and single option](before-recording.png) | [Change file, clear draft and read-only signal](../../screenshots/v089/recording.png) |

左栏、命令面板和快捷键均进入空白页。新建会暂存本窗口内尚未提交的编辑，包括未选文件时在其他信号编辑器中输入的无效文本。入队和启动会提交该草稿。继续或清空时只处理所示的一份。清空确认默认聚焦取消，按 Esc 返回原按钮。取消换文件会保留文件名、参数、模式和焦点。重置参数会重读原文件的元数据。更换录制后，手填值或模板与 INI 冲突时禁止开始分析。

## 等待录制检查

在 macOS 27.3.1 arm64 上，从 `903987f` 的 L2C CM 历史记录（G28，5482 / 5482）复制草稿时，工作台曾停止响应。两次独立采样各有 158 / 158 个主线程样本停在查找配对 INI 的 `read_dir` 内。系统为何没有返回仍未确定，见 [#382](https://github.com/Sereinme/GNSScope/issues/382)。修复后用同一任务库的副本再次复制，确认配对 INI、GPS-L2C、10.230 Msps 和 CM 单星诊断。打开系统选择器后取消，前后 125 个系统辅助功能元素一致。

下表使用同一份 `File_L2C.dat`。左列在独立测试构建中用命名管道暂停后台读取，右列使用正常签名开发包。两列分别启动并截取同尺寸窗口。读取期间保留文件名、更换和清空操作，隐藏模板、配置和底栏的信号与采样率。配置栏和工作区均禁止提交。

| 场景 | 等待读取 | 检查完成 |
| --- | --- | --- |
| 中文浅色，540 × 520 | [更换和清空](inspection/zh-light-540-waiting.webp) | [L2C 配置](inspection/zh-light-540-ready.webp) |
| 中文浅色，1568 × 900 | [检查提示](inspection/zh-light-1568-waiting.webp) | [配对 INI 和采样率](inspection/zh-light-1568-ready.webp) |
| 英文深色，540 × 520 | [Change file and clear draft](inspection/en-dark-540-waiting.webp) | [L2C configuration](inspection/en-dark-540-ready.webp) |
| 英文深色，1568 × 900 | [Checking recording](inspection/en-dark-1568-waiting.webp) | [Paired INI and sample rate](inspection/en-dark-1568-ready.webp) |

- 中文实机窗口中连续重置，四个 `gnsscope-recording` 线程各有 167 / 167 个样本停在管道读取，主线程仍处理窗口事件。第五次请求显示重试提示。释放旧请求后，重置恢复正确的信号和采样率。再次阻塞并确认清空，迟到结果未改变空白页的 224 个系统元素。
- 英文窗口在等待时新建并继续草稿，更换文件后取消，前后 83 个系统元素一致。提交复查时切换草稿再切回，放行旧提交后仍为原来的 125 个元素，没有启动或入队。两个窗口都在读取尚未放行时正常关闭。两份隔离库及正常包的库各有四条记录，逐行摘要未变，队列为空，SQLite 完整性检查通过。
- 正常开发包与 `903987f` 对照，45 张草稿截图逐字节相同，142 份控件树中的 42,826 个元素目标位置和焦点一致。新增文件操作分组稳定窄窗焦点。125%、150%、200% 下另测 132 张截图和 732 份控件树，截图相同，无布局告警。物理显示器移动与真实拖放分别由 [#87](https://github.com/Sereinme/GNSScope/issues/87) 和 [#86](https://github.com/Sereinme/GNSScope/issues/86) 跟踪。

用 `cargo test --release --locked -p gnsscope recording::tests` 复验并发上限、迟到结果、提交复查、文件恢复和成对拖入 `.LS4` 与 INI。七项测试连续运行 40 轮通过。测试中的模拟结果在读取线程释放名额后交付，避免测试自身抢占下一次请求的名额。正常包不包含命名管道入口。

## 录制文件移走后

在 [#378](https://github.com/Sereinme/GNSScope/issues/378) 的复现版本 `9b12354` 中，L1 C/A 交错 I/Q 指向不存在的文件时仍能启动。其他信号和 CM 会把系统错误原文显示在配置区。下表用同一路径、语言、主题和窗口大小对照两个 macOS arm64 开发包。

| 场景 | 修复前 | 修复后 |
| --- | --- | --- |
| L1 C/A，中文浅色，540 × 520 | [启动按钮可用](recovery/zh-l1ca-540-before.webp) | [提示更换文件，启动禁用](recovery/zh-l1ca-540-after.webp) |
| L1 C/A，英文深色，1568 × 900 | [检查结果与按钮矛盾](recovery/en-l1ca-1568-before.webp) | [两处状态一致](recovery/en-l1ca-1568-after.webp) |
| L2C，中文浅色，1568 × 900 | [英文系统错误](recovery/zh-l2c-1568-before.webp) | [中文恢复提示](recovery/zh-l2c-1568-after.webp) |
| L2C，英文深色，540 × 520 | [系统错误码](recovery/en-l2c-540-before.webp) | [提示使用 Change file](recovery/en-l2c-540-after.webp) |

`draft` 检查在两个窗口尺寸下用中文和英文依次选择五种信号，切换到 L2C CM，取消更换，再收起配置。缺失文件时，启动按钮不能聚焦，辅助功能树标明禁用且无点击动作。换成有同名 INI 的 `File_L2C.dat` 后，提示消失，CM 模式保留，启动恢复可用。全程使用独立任务库。

Rust 测试先让文件通过校验，再将它移走并提交草稿。另测路径指向目录、后台任务和已有队列，核对内存队列、数据库中的排队顺序及历史条数。macOS 系统辅助功能检查从旧快照复制草稿，分别在 L2C 和 L1 C/A 下读取中文提示，再收起配置核对禁用状态。其他系统对话框和拖放实测见 [#86](https://github.com/Sereinme/GNSScope/issues/86)。

## 信号选择

[#365](https://github.com/Sereinme/GNSScope/issues/365) · [中文浅色 540 × 520](zh-light-540.png) · [English dark 540 × 520](en-dark-540.png)。窄窗对照均为左侧 0.8.8，右侧开发版。

在 0.8.8 中，L2C 选项宽 39.11 pt，底色横跨 246 或 524 pt。开发版将唯一可用的信号显示为只读值，辅助功能树保留名称和 INI 说明，无点击和聚焦动作。频段只表示可选择的范围。无元数据时五选项组宽 169.56 pt，L1 双选项组宽 83.09 pt。L2C 模式仍可切换，L5 新建默认严格。无法使用的 INI 会显示原因。Rust 测试另行覆盖同名 `.LS4` 和 INI 成对拖入、单一 B1I 频段、无效布局、手动输入冲突、入队、重跑和历史记录保护。

### Ubuntu 150% 缩放下的 L1 选项

在 Ubuntu 24.04 上，配对 INI 将信号限定为 L1 C/A 和 L1C。两个选项共需 83.48 pt，包含两端各 2 pt 的留白和 2 pt 的间距。[修复前](https://github.com/Sereinme/GNSScope/issues/387) L1C 下移了 26 pt，末端空出 50.77 pt。五个窗口宽度、两种语言和两个主题共 20 组均可复现，布局告警始终为空。只关闭信号选择组的自动换行后，20 组的宽度和起点均未变，组高从 54 pt 恢复到 28 pt。两项文字都在各自的按钮范围内。

| 窗口和外观 | [`f75a8fe` 旧包](https://github.com/Sereinme/GNSScope/actions/runs/52241275313) | [`69f091b` 修复包](https://github.com/Sereinme/GNSScope/actions/runs/52252263572) |
| --- | --- | --- |
| 中文浅色，540 × 520 | [两行](signal-row/zh-light-540-before.webp) | [同排](signal-row/zh-light-540-after.webp) |
| 中文浅色，1568 × 900 | [两行](signal-row/zh-light-1568-before.webp) | [同排](signal-row/zh-light-1568-after.webp) |
| 英文深色，540 × 520 | [两行](signal-row/en-dark-540-before.webp) | [同排](signal-row/en-dark-540-after.webp) |
| 英文深色，1568 × 900 | [两行](signal-row/en-dark-1568-before.webp) | [同排](signal-row/en-dark-1568-after.webp) |

[缩放复验](https://github.com/Sereinme/GNSScope/actions/runs/52256573008)使用 Windows Server 2022 便携包和 Ubuntu 24.04 DEB 内的程序。本地 macOS arm64 签名包执行[相同脚本](https://github.com/Sereinme/GNSScope/blob/fbb83e37d442a4dcc606eef791b2d464a5dcfc29/scripts/scaled-drafts.py)。三个平台使用相同的生成输入和配对 INI，在 125%、150%、200% 下分别测试 540 × 520、1079 / 1080 / 1081 × 700 和 1568 × 900。检查范围是 Rune 离屏渲染。实体显示器缩放和跨屏移动见 [#87](https://github.com/Sereinme/GNSScope/issues/87)。

- 修复包共 396 次启动、2,880 份控件树，布局告警为零。216 次设置和草稿操作检查空白、双选项、单项只读、文件缺失、取消和恢复。180 次键盘操作中，Tab 进入已选项，End 和 Home 只移焦，Enter 和空格改变选择。逐步核对焦点框、选中标记以及辅助功能树中的名称、角色和状态。另有 20 次旧包对照、176 份控件树，单独计数。
- `cargo test --release --locked -p gnsscope signal_choices_stay_on_one_line_at_fractional_scale` 覆盖两个和五个可选信号。[草稿检查](../../../scripts/check-analysis-draft.py)逐个检查同排。[打包检查](../../../scripts/check-release-smoke.py)从 0.8.9 起在每个包中打开带同名 INI 的 L1 录制，等待元数据加载完毕，检查两项的坐标和顺序。

## 复验

[原生检查脚本](../../../scripts/check-analysis-draft.py)重放九组拖放和布局场景及五组模拟选文件场景。中文、英文各配浅色和深色，窗口为 540 × 520、1079 / 1080 / 1081 × 700 和 1568 × 900。每种组合都检查空白、L1、L5 和 L2C 四个状态。0.8.8 共 38 次启动、98 份控件树。最初的草稿开发版加入键盘、命令面板和冲突修复，合计 41 次启动、110 份控件树。补充文件移走和恢复场景后，开发版共 45 次启动、142 份控件树。各轮控件树告警均为零，均未写入分析记录。

```sh
cargo build --release --locked -p gnsscope
python3 -B scripts/qa.py --plan draft --previous "$GNSSCOPE_088"
python3 -B scripts/qa.py draft --previous "$GNSSCOPE_088"
python3 -B scripts/qa.py source desktop history l1-clock l2c-full ls4 l5 l5-archive
```

`GNSSCOPE_088` 指向 0.8.8 的可执行文件。只验当前构建时省略 `--previous` 及其参数。输入与额外依赖见 [QA 指南](../../qa.md)。

| 可执行文件 | SHA-256 |
| --- | --- |
| 0.8.8 macOS arm64 正式应用 | `cb247403b124fcebd5dada6efd8ec81ea6588608ff64d745d49b7c358505f345` |
| 0.8.9 草稿和信号选择开发构建 | `e077b9083980745259ed3c002163421dbfbb2c28929264c24aaf7abec84c5141` |
| 0.8.9 文件移走复现包 `9b12354` | `f15815274404fb222af928028dcccea8feedb2f8280ca6a879719064a0a27b03` |
| 0.8.9 文件移走修复包 | `87b245bd0a24dbc60110ecf0de9576be6b6214d40f19ebcfafb166c7a3668af2` |
| 0.8.9 录制检查修复包 | `677b0019ed56529a454d76657fdf364e1fd045951a0b428a25d65c12cd229577` |
| 0.8.9 仅用于模拟读取阻塞的测试包 | `4101f7f55482696a3eeb95fa7d1b0a984c4f51ed18751a9fe5a8c6dda051995f` |

录制检查修复后，Rust 工作区 796 项、Python 115 项、格式和 Clippy 通过。Rust 默认忽略 61 项，Python 无跳过。另行通过 CTTC 5 项、原生 LS4 配对 3 项和 L1 动态 1 项。CTTC 和 LabSat 4 的八组串并行结果与正式 0.8.8 一致。[#11](https://github.com/Sereinme/GNSScope/issues/11) 缺少 2023 年 6 月录制，四项用例未执行。正常开发包通过启动检查 11 项和原生渲染 884 项。与 `903987f` 对照，467,502 个元素的目标位置和焦点一致，589 张截图逐字节相同。其他场景含随执行时间变化的记录时间和悬停提示。

最初的草稿和信号选择开发构建通过启动检查 11 项、Rune 原生渲染 866 项，以及历史、队列、回放、实验导出、三组 LS4 配对和 L5 归档检查。`source` 通过 Rust 700 项、Python 112 项、格式和 Clippy，Rust 默认忽略 14 项，Python 无跳过。

- L1 C/A 分别检查无日期、手动参考周、指定录制日期、自动识别和周号冲突。每组对照 1,346 份快照和 63 个定位历元。
- L2C 实录 549 个历元中 334 个有定位解。4,392 行导出与独立运行的接收机逐项核对 48 个字段，另通过 33 项反例检查。
- L5 实录每种策略导出 1,800 行。严格策略拒绝了 1,002 条带不健康标志的观测，没有定位解。研究和 L1 参考策略各有 167 个定位历元，仅用于离线策略对照。
