# GNSScope v0.8.8 validation · 发行验收

[双语发行说明](../../releases/v0.8.8.md) · [汇总 PR #349](https://github.com/Sereinme/GNSScope/pull/349) · [候选验收 #360](https://github.com/Sereinme/GNSScope/issues/360) · [正式发布 #361](https://github.com/Sereinme/GNSScope/issues/361)

从[官网](https://sereinme.github.io/GNSScope/zh/#downloads)或 GitHub 下载后，请按[正式包校验值](#public-checksums--正式包校验值)核对文件。另见[升级与回退](#stable-app-and-recovery--正式版复验与回退)、[五种信号的配置与定位时间](configuration.md)和[未覆盖项](#未覆盖项)。

## Public release · 正式发布

[GNSScope v0.8.8](https://github.com/Sereinme/GNSScope/releases/tag/v0.8.8) became the latest stable release at `2026-12-28T02:25:35Z` (北京时间 2026 年 12 月 28 日 10:25:35). GitHub release `500255301` contains six packages and `SHA256SUMS`. The [version check](https://github.com/Sereinme/GNSScope/actions/runs/52203920793/job/161431883346) passed on the first attempt. The [second attempt](https://github.com/Sereinme/GNSScope/actions/runs/52203920793/attempts/2) completed the Windows build and [published the release](https://github.com/Sereinme/GNSScope/actions/runs/52203920793/job/161449009429).

The [annotated tag](https://github.com/Sereinme/GNSScope/tree/v0.8.8) `e27b0e1777d51366fd87f76af284c49c677dfbbf` points to [the merge of #349](https://github.com/Sereinme/GNSScope/commit/dab5f2a355a0d072c86e13605a35248632c35d56). Its tree matches the reviewed `dev/0.8.8` branch. The 13 files changed after the [final candidate](#候选构建与校验值) were documentation and website files. The [report at the tag](https://github.com/Sereinme/GNSScope/blob/v0.8.8/docs/validation/0.8.8/README.md) preserves the original candidate results.

[首轮 Windows 任务](https://github.com/Sereinme/GNSScope/actions/runs/52203920793/job/161431950088)通过两种包的 22 项启动检查和三次升级重启。随后在 Windows Server 2022 上测试便携版，设置窗口最大化后，脚本发出还原操作，35 秒内仍检测到最大化状态。进程当时仍在运行。该轮没有上传 Windows 包，发布步骤跳过。还原超时的原因由 [#363](https://github.com/Sereinme/GNSScope/issues/363) 跟进。

第 2 轮在同一标签上仅重跑失败的 Windows 任务。核对执行时间、步骤、归档 ID 和摘要后，确认两个 Mac 包和两个 Linux 包均来自第 1 轮。六个正式包各通过 11 项启动检查，共 66 项。四个平台均通过从 0.8.0 升级并重启的检查。两种 Mac 交换应用，Windows 覆盖安装，Linux 升级 DEB。

[Windows 重跑](https://github.com/Sereinme/GNSScope/actions/runs/52203920793/job/161441949275)中，便携版和安装版各通过 10 个渲染场景。工作台和设置窗口均通过 32、128 像素图标、标题栏命中区域、最大化、还原、最小化、重新显示及关闭检查。两次运行使用相同的系统镜像和 100% 窗口缩放。[日志对照](https://github.com/Sereinme/GNSScope/issues/363#issuecomment-8136746769)未能确定首轮超时的原因。逐像素截图和对比度结果见[候选构建](#候选构建与校验值)。

## Public checksums · 正式包校验值

六个正式包共 137,569,585 字节。请按下表核对官网下载的文件。[候选包](#候选构建与校验值)与正式包同名，校验值不同。macOS 13 及以上版本请按芯片选择 DMG。应用使用临时签名，未经 Apple 公证。Windows 包无发布者签名。Linux 需要 glibc 2.35 或更高版本及 Vulkan。

| 正式下载 | 构建轮次 | 字节数 | SHA-256 |
| --- | ---: | ---: | --- |
| [GNSScope-v0.8.8-macos-arm64.dmg](https://github.com/Sereinme/GNSScope/releases/download/v0.8.8/GNSScope-v0.8.8-macos-arm64.dmg) | [1](https://github.com/Sereinme/GNSScope/actions/runs/52203920793/job/161431950038) | 25,552,768 | `44dee25d8c6af2afc2693636b1e28163e842f96b34ae8d1cb5e96634949846e7` |
| [GNSScope-v0.8.8-macos-x86_64.dmg](https://github.com/Sereinme/GNSScope/releases/download/v0.8.8/GNSScope-v0.8.8-macos-x86_64.dmg) | [1](https://github.com/Sereinme/GNSScope/actions/runs/52203920793/job/161431950094) | 27,602,519 | `2dc65d34b09e1a9a596b457ccdc34a8c3671fe957b43fd13398b5c6128a59d87` |
| [GNSScope-v0.8.8-windows-x86_64-setup.exe](https://github.com/Sereinme/GNSScope/releases/download/v0.8.8/GNSScope-v0.8.8-windows-x86_64-setup.exe) | [2](https://github.com/Sereinme/GNSScope/actions/runs/52203920793/job/161441949275) | 16,198,232 | `65b51a99a8be280edb2928a3db533d41ed68ccb55502090c1d51d6c5ab72e1dc` |
| [GNSScope-v0.8.8-windows-x86_64-portable.zip](https://github.com/Sereinme/GNSScope/releases/download/v0.8.8/GNSScope-v0.8.8-windows-x86_64-portable.zip) | [2](https://github.com/Sereinme/GNSScope/actions/runs/52203920793/job/161441949275) | 20,581,259 | `263bb531a18fdfe8adde98f01c3213922e1cd0ac6e2f7542357b242ed83dd7e1` |
| [GNSScope-v0.8.8-linux-x86_64.deb](https://github.com/Sereinme/GNSScope/releases/download/v0.8.8/GNSScope-v0.8.8-linux-x86_64.deb) | [1](https://github.com/Sereinme/GNSScope/actions/runs/52203920793/job/161431950039) | 20,746,892 | `85d8a1a96073079a504581e6623e057646b16e198ab5240b752f087a66b770fd` |
| [GNSScope-v0.8.8-linux-x86_64.tar.gz](https://github.com/Sereinme/GNSScope/releases/download/v0.8.8/GNSScope-v0.8.8-linux-x86_64.tar.gz) | [1](https://github.com/Sereinme/GNSScope/actions/runs/52203920793/job/161431950039) | 26,887,915 | `53fbff25f444f4150cf9c681c4b7c7f5b034c9fc0827fe1131cfdd27012f8fc3` |
| [SHA256SUMS](https://github.com/Sereinme/GNSScope/releases/download/v0.8.8/SHA256SUMS) | [2](https://github.com/Sereinme/GNSScope/actions/runs/52203920793/attempts/2) | 615 | `3a98391b8722ab1eecddc144b02744d0966c042fc870609542367c4d52f1c7bd` |

All six public packages matched `SHA256SUMS` and the corresponding files in the four Actions archives byte for byte. The [read-only verifier](../../qa.md#release-verification) checked each package against the same [signed provenance statement](https://github.com/Sereinme/GNSScope/attestations). It covers all six packages and identifies the tag push, commit, GitHub-hosted runner and second attempt of the release workflow. The annotated Git tag itself is unsigned.

Both macOS executables and the Linux executable matched the final candidate byte for byte. The Windows executable differed in 24 bytes confined to PE timestamps and the debug identifier. The bilingual READMEs and guides in the Windows ZIP and Linux packages matched the tagged files after line-ending normalization.

### 官网与历史版本

[官网部署](https://github.com/Sereinme/GNSScope/actions/runs/52209387280)完成后，按正式标签和实际发行数据重建站点，线上八页和 51 个静态文件与构建结果逐字节相同。在[中文](https://sereinme.github.io/GNSScope/zh/#downloads)和[英文](https://sereinme.github.io/GNSScope/#downloads)下载页切换 gh-proxy 和 GitHub 直连，七个链接同步切换，展开的六个 SHA-256 均与上表一致。从两条线路各下载七个文件，均与 GitHub API 返回的文件逐字节相同。

在 390 和 1,440 像素宽的浏览器视口下，两种语言的首页、手册、教程和更新日志均无横向溢出。首页各有八张工作台截图，可切换、放大和关闭。手册各有 82 个参数行。中英文搜索“周号来源”“指定录制日期”“手动参考周”均跳转到对应行。切换语言后，[手册](https://sereinme.github.io/GNSScope/zh/guide/#pvt-settings)保留 PVT 章节，[更新日志](https://sereinme.github.io/GNSScope/zh/changelog/#v0.8.8)保留版本号。

GitHub 公开正文与[标签中的发行说明](https://github.com/Sereinme/GNSScope/blob/v0.8.8/docs/releases/v0.8.8.md)一致，31 处链接涉及 23 个不同目标，均已核对。五个功能和修复 PR 的合并提交均在标签历史中。[与 0.8.7 的比较](https://github.com/Sereinme/GNSScope/compare/v0.8.7...v0.8.8)包含 24 个新增提交。

更新日志收录 16 个版本。发布前的 15 个标签对象及其提交、15 份发行版的标识与正文、105 个下载资源的标识、时间、大小、地址和摘要保持不变。重新下载 15 份旧校验清单，逐一核对了 90 个包的摘要。另从 [0.8.5](https://github.com/Sereinme/GNSScope/releases/tag/v0.8.5) 下载全部七个文件，与发布前逐字节一致，六个安装包的来源验证均通过。

## Stable app and recovery · 正式版复验与回退

**标签源码。** 从 `v0.8.8` 单独导出 766 个文件，逐一核对 Git 对象后执行[源码与接收机检查](../../qa.md#choose-checks)。格式、Clippy、775 项 Rust 工作区测试和 112 项 Python 测试通过，官网另有 3 项单元测试通过。Python 跳过 0 项。Rust 默认忽略 61 项，其中 57 项已在冻结源码上单独通过，4 项缺少 [#11 的录制](https://github.com/Sereinme/GNSScope/issues/11)。

CTTC 的 5 项实录检查、L1 动态仿真和 3 项 LS4 检查均通过。CTTC 与 LabSat 4 各跑串行、捕获并行、跟踪并行和两者并行四种模式。CTTC 每次定位 750 次，首次在 25.1 秒。LabSat 4 每次定位 63 次，首次在 47 秒。八次运行的有序观测、事件、定位和最终状态摘要均与冻结源码一致。复核 `data/` 下清单列出的 401 个文件，共 110,529,036,237 字节，SHA-256 全部匹配。另在 `data/qa/` 下归档并核对本次验收的 80 份测试输入，共 37,907,240,703 字节。

**Apple 芯片 Mac 应用。** 在 macOS 27.3.1 arm64 上从[正式构建的 DMG](https://github.com/Sereinme/GNSScope/actions/runs/52203920793/job/161431950038)中复制应用，使用独立任务库完成 17 组、27 项[项目检查](../../qa.md#choose-checks)。可执行文件 SHA-256 为 `cb247403b124fcebd5dada6efd8ec81ea6588608ff64d745d49b7c358505f345`。最终候选、标签构建和公开下载的三份应用中，九个文件分别逐字节相同。三份 DMG 各通过 11 项断网启动检查，导出的 CSV 也相同。

**界面与回放。** 逐一比对候选版与标签构建的 884 个原生场景，核对 466,745 个界面元素和 239,973 个无障碍节点。589 幅画面逐像素相同，另 295 幅的差异限于记录时间、测试路径及其提示框。另验 50 个中英文配置视图和 8 个周号来源视图。[配置对照](configuration.md)中的两张周号来源拼图与标签构建输出逐字节相同。

**定位与导出。** 五种信号分别运行。85 份接收机 CSV 与最终候选版和 0.8.7 正式版相同。36 个实验导出文件与本地构建逐字节相同，实验对照共导出 11,544 行，已完成记录不变。

| 检查 | 标签构建的结果 |
| --- | --- |
| [GPS L1 C/A 周号来源](configuration.md#定位历元与-utc) | LabSat 4 五次分析各得到 63 次定位。指定日期、手动周号和测试 INI 锁定时间得到相同的 UTC。CTTC 原始 RINEX 2 与按相同记录重排的 RINEX 3 各得到 51 次定位。时间来源冲突时保留位置和周内秒。 |
| GPS L1C 与北斗 B1I | L1C 动态仿真得到 18 次定位。Skydel 仿真核对 600 个历元和 72 帧 CNAV-2，时标冲突时无定位。上海、芬兰 B1I 天空实录分别定位 99 和 184 次。 |
| GPS L2C | 核对 549 个历元、4,392 行，每行比较 48 个字段，33 项负例均被拒绝。S4 独立核对 64 帧、2,672 条伪距，复算 334 次定位。 |
| GPS L5 | 天空实录在默认严格策略下无定位，研究与 L1 参考策略各定位 167 次。健康信号静态与动态仿真在严格策略下分别定位 85、115 次。29 种归档故障场景通过完整性检查。 |

**整段录制与仿真。** LabSat 4 格式的 L1 C/A、L2C 和 L5 仿真分别定位 251、700 和 790 次。L1 C/A 的 1,018 个带定位解的快照新增截断周 `142`，其余定位字段和候选解均与 0.8.7 一致。L2C 的 LS4 与解包数据导出相同。另用 TEX-CUP 的 L2C 实录核对 1,500 个历元，其中 934 次定位均可匹配参考轨迹。离线回放后导出的 10,481 行与首次处理和 0.8.7 的导出相同。

严格策略下，200 秒 L5 仿真的 790 次定位中有 789 次可按相对时间匹配位置真值。另用 300 秒健康 L5 仿真得到 1,405 次定位，均有对应真值。两组历元 CSV、电文、事件与历元归档记录均与 0.8.7 逐字节相同。用 Python 3.9.6 和 3.12.16 分别[复算误差](../../../scripts/l5_accuracy.py)，同一解释器下新旧两版结果完全一致。解释器之间的三项最大误差各相差一个浮点末位，均方根误差相同。

### 更新器与任务库

**Windows 安装版。** 在 0.8.7 的独立工作区上分别执行旧版和新版更新命令。两次都在含中文、空格与 `&` 的原目录内只打开一个 0.8.8 工作台，退出码为 0，重启后恢复原记录、回放位置和设置。安装程序写入的可执行文件与便携 ZIP 中的程序相同，桌面和开始菜单的快捷方式均指向新程序及其图标。便携版仍需手动更新。

**Mac 在线检查。** 用 0.8.7 和 0.8.8 公开应用的隔离副本分别检查两条线路。旧版均识别 0.8.8，开始下载后取消可再次下载。GitHub 线路显示更新摘要，gh-proxy 的校验清单不含摘要。新版均提示没有更新的正式版。另用 0.8.7 更新器测试两条线路的下载、完整性校验和校验清单回退，得到相同的 arm64 DMG 摘要。本机访问 GitHub 时使用系统 HTTPS 代理。

**换包与回退。** 在 0.8.7 更新器源码上附加隔离测试，使用 GitHub 公开发行信息、六个包和签名来源证明。中英文、深浅主题、两种窗口尺寸共八个组合都完整显示 191 字符的摘要。六个包均通过选择和来源检查。模拟新程序启动失败后恢复 0.8.7，正常升级重启后保留 G16 和 4.100 秒游标。首次并行检查时本地脚本为两项检查分配了同一个日志文件，换包测试未启动。分开日志后重新执行，在线检查和换包测试均通过。

**预设兼容。** 两个正式版共启动 23 次，17 项预设读写对照与候选验收相同。旧版正确拒绝 B1I 和 L1C 的两份版本 17 预设、手动周号的版本 18 预设及录制日期的版本 19 预设。L2C 和 L5 的六份预设可双向交换。

**任务库恢复。** 从 0.8.7 的两份任务库副本升级。V01 的 5 条记录和 2 项排队任务、V02 的 1 条记录和 1 项排队任务均保留。两份库各自的 6 个 L5 归档文件保持不变。重启均恢复到第 2 个历元，可分别跳至第 300、10 个历元。另在原始录制离线时用两套备份恢复，旧版回到第 2/10 个历元，新版能查看原记录并恢复 V03 至第 24/24 个历元。离线导出的 CSV 与备份前相同。[备份和回退操作](../../../GUIDE.zh-CN.md#备份与回退)

## Final candidate · 最终候选版

The [candidate source](https://github.com/Sereinme/GNSScope/commit/7387fe0dc4e3a5dbac1ece76578e75801759a4e6) includes all five feature and fix PRs. The receiver processes one signal family per run. On the L1 C/A sky recording, entering an approximate date, entering a reference week and using an explicit INI lock time produced the same UTC for all 63 fixes. Conflicting dates left the positions and seconds of week intact.

`dev/0.8.8` 的候选提交为 `7387fe0dc4e3a5dbac1ece76578e75801759a4e6`。主程序清单、工作区锁文件和版本检查均为 `0.8.8`。手动构建时，公开稳定版为 [0.8.7](https://github.com/Sereinme/GNSScope/releases/tag/v0.8.7)。

发布前保存了 15 个历史标签对象和对应提交、15 份发行版及 105 个下载资源的清单。逐份下载 15 个版本的 `SHA256SUMS`，其中 90 个包的摘要均与 GitHub 一致。另从 [0.8.5](https://github.com/Sereinme/GNSScope/releases/tag/v0.8.5) 重新下载六个安装包，校验和与构建来源均通过验证。

### 源码与输入

在 macOS 27.3.1 arm64 上执行[项目 QA](../../qa.md)。数据目录的 401 个清单文件共 110,529,036,237 字节，SHA-256 全部匹配。录制文件、测试 INI 和生成的信号样本保存在本机 `data/`，每次桌面测试使用独立任务库。

- 格式、Clippy 和 112 项 Python 测试通过，Python 跳过 0 项。Rust 工作区通过 775 项，已包含库与二进制的 696 项。默认忽略 61 项，其中 57 项在专项检查中通过，另 4 项缺少录制。
- CTTC 的 5 项实录回归、CTTC 与 LabSat 4 的 8 组串并行运行、L1 动态仿真和 3 项 LS4 检查通过。LabSat 4 的相关峰关闭、并行、串行三组均有 1,346 个快照和 63 次定位。开启时各保留 22,386 个实测相关峰。
- 独立核对 G28 的 8 帧 L2C CM 和 9 帧 L5 I5 电文，CRC 全部通过。分别翻转每一位，2,400 次和 2,700 次均被拒绝。两段录制不重叠，各自解出 GPS 周 `2435`。
- 在 489 个带定位解的快照中，`gps_week_mod_1024` 保存 `387`。与 0.8.7 相比，每个快照序列化后增加 24 字节，整段增加 11,736 字节。复核时已按新增字段更新本地对照脚本，串并行结果一致。
- 1,800 秒和 7,200 秒合成归档通过摘要、分段和跨段读取检查。相同长度的六通道实验对照通过图表与报告导出。这两项使用生成的数据，长时间连续实录处理仍需单独验证。

### 五种信号与定位时间

见[中英文配置截图、参数对照和复验步骤](configuration.md)。每次分析只选择一个信号系列，完成记录保持只读。

| 信号 | 验证输入与结果 |
| --- | --- |
| GPS L1 C/A | LabSat 4 原始 INI 只得到截断周 `387`。手动参考周、指定日期和测试 INI 的锁定时间均得到周 `2435`。冲突时保留定位解和周内秒。另用 CTTC 实录核对 RINEX 2 与 3，关闭备用星历仍得到周 `1734`，共 51 次定位。[逐历元结果](configuration.md#定位历元与-utc) |
| GPS L1C | 动态仿真得到 18 次定位。G28 天空录制仅确认跟踪与覆盖码同步。[Skydel 仿真](../0.8.7/skydel.md)解出 72 帧 CNAV-2。广播预测时刻晚于播发时刻，600 个历元均无合格伪距或定位解。 |
| GPS L2C | 核对多星定位与 CM 单星诊断、各星 CM/CL 锁定、CNAV 解码、UTC 与逐历元 CSV。[独立对照方法](../0.8.7/cnav.md) |
| GPS L5 | 实录默认严格策略为 0 次定位，研究与 L1 参考各 167 次。两种研究策略仅限离线研究。健康信号采用仿真输入。 |
| 北斗 B1I | [上海、芬兰实录](../0.8.7/b1i.md)分别得到 99、184 次定位。跨周仿真得到 66 次定位。另用芬兰原始实中频直接输入，比对串行、并行和重启后的导出。 |

北斗 B1I 与 GPS L1C 的 7 组输入包括芬兰短、长两段、上海、北斗跨周、L1C 动态、无有效电文和 Skydel。逐组核对串行、并行的 `frames.csv`、`observations.csv` 与 `epochs.csv`，42 个文件均与 0.8.7 相同。

### 候选构建与校验值

[手动工作流](https://github.com/Sereinme/GNSScope/actions/runs/52197692731)仅生成测试归档。[第 1 轮的 macOS arm64 任务](https://github.com/Sereinme/GNSScope/actions/runs/52197692731/job/161412013121)通过编译、接收机、工作台和在线更新检查，在 `hdiutil create` 时报告 `Resource busy`，未生成该平台的候选包。同一提交在本机隔离目录中创建、校验和只读挂载 DMG 成功，签名和 11 个启动场景通过。

[第 2 轮](https://github.com/Sereinme/GNSScope/actions/runs/52197692731/attempts/2)在同一提交上仅重跑失败的 Apple 芯片 Mac 任务。根据执行起止时间、步骤和归档 ID 核实，其余三个平台保留第 1 轮的成功结果。四份归档的摘要与 GitHub 一致，解出六个包，每包 11 项启动检查，共 66 项通过。公开发布步骤已跳过。下表链接指向各包实际生成的任务。

| 候选包 | 构建轮次 | 字节数 | SHA-256 |
| --- | ---: | ---: | --- |
| `GNSScope-v0.8.8-macos-arm64.dmg` | [2](https://github.com/Sereinme/GNSScope/actions/runs/52197692731/job/161422193322) | 25,425,137 | `f0e8712a43829ec2149a58d3397cfc9a0ea686ec66dfbe8f34560e59d66e6726` |
| `GNSScope-v0.8.8-macos-x86_64.dmg` | [1](https://github.com/Sereinme/GNSScope/actions/runs/52197692731/job/161412013188) | 27,602,507 | `6d81ea439b0cdff7fc681e1fa8b7c29f147cf32072d9967fade8f05ff4a228be` |
| `GNSScope-v0.8.8-windows-x86_64-setup.exe` | [1](https://github.com/Sereinme/GNSScope/actions/runs/52197692731/job/161412013141) | 16,197,837 | `2ea4b105c9019e4dd491f481bca004970fe79b6ebb37b9ba4532a9212bb21d2c` |
| `GNSScope-v0.8.8-windows-x86_64-portable.zip` | [1](https://github.com/Sereinme/GNSScope/actions/runs/52197692731/job/161412013141) | 20,581,037 | `9b530298607b0d4d697522e2449449fdec7ea5b34fbdc79a51904590c674df48` |
| `GNSScope-v0.8.8-linux-x86_64.deb` | [1](https://github.com/Sereinme/GNSScope/actions/runs/52197692731/job/161412013195) | 20,747,308 | `dee760177e8dd99face14b67717da906ad0eeb01e2282ce4d27b738198fed6a9` |
| `GNSScope-v0.8.8-linux-x86_64.tar.gz` | [1](https://github.com/Sereinme/GNSScope/actions/runs/52197692731/job/161412013195) | 26,887,171 | `988d1eb6249e726a2fd5a1a47d506039231b94044452359f361d329a37a922dc` |

- [Windows x86_64](https://github.com/Sereinme/GNSScope/actions/runs/52197692731/job/161412013141) 安装版与便携版共 22 项启动检查通过。两种包的 10 对窗口截图逐像素一致。以 100%、125%、150%、200% 比例渲染，60 个标题栏按钮均有中英文辅助功能标签，最低对比度 9.18∶1。另在 100% 的 Windows 桌面检查主窗口和设置窗口的图标、拖动、缩放与关闭。
- [Linux x86_64](https://github.com/Sereinme/GNSScope/actions/runs/52197692731/job/161412013195) 的 DEB 和 tar.gz 共 22 项启动检查通过。两包中的可执行文件相同。核对了架构、glibc 2.35 下限、桌面入口、图标、双语文档和许可证。DEB 从 0.8.0 升级并重启后恢复原工作区。
- [Intel Mac](https://github.com/Sereinme/GNSScope/actions/runs/52197692731/job/161412013188) 的 DMG 校验、只读挂载、架构、最低系统版本、临时签名、11 项启动检查及从 0.8.0 换包重启通过。
- [Apple 芯片 Mac](https://github.com/Sereinme/GNSScope/actions/runs/52197692731/job/161422193322) 通过 227 项接收机测试、466 项工作台测试、3 项在线更新检查、DMG 校验、只读挂载、架构、临时签名、11 项启动检查和从 0.8.0 换包重启。两种 Mac 包的最低系统版本均为 macOS 13。

### 打包应用复验

从 Apple 芯片 Mac 候选 DMG 复制应用后，复核程序 SHA-256 为 `cb247403b124fcebd5dada6efd8ec81ea6588608ff64d745d49b7c358505f345`。按[检查组](../../qa.md#choose-checks)执行 17 组、27 项检查，另用独立脚本核对界面、周号、旧版更新器和回退。

- 11 项本机启动和 884 项原生渲染均通过。中英文共 50 个配置视图与本地源码构建截图一致。另检查 8 个周号来源视图，两张拼图与文档中的图片逐字节相同。
- 复验五种信号的定位时间、回放、队列及导出。85 份接收机 CSV 与 0.8.7 正式版存档逐字节一致。实验导出共 11,544 行，36 个导出文件与 0.8.8 本地构建相同，原有记录未修改。
- L2C 导出含 549 个历元、4,392 行，逐行核对 48 个字段，并执行 33 项负例。S4 独立核对 64 帧、2,672 条伪距，复算 334 次定位。L5 严格策略在静态和动态健康仿真中分别得到 85、115 次定位。归档的 29 个故障场景通过完整性检查。
- 使用候选包的实际大小和摘要在本机生成双语官网八页，核对 16 个版本的更新日志、两条下载线路、六个包和校验文件。此处的 0.8.8 发行数据仅用于预览。

### 预设、升级与回退

先退出应用，按[备份与回退步骤](../../../GUIDE.zh-CN.md#备份与回退)复制任务库、SQLite 附属文件以及 L5 的事件和历元两套归档。升级前后的备份分别保存。回退时用旧版打开升级前备份的副本。

Windows 先验证 0.8.0 安装版直接升级。随后用 0.8.7 安装包各准备一份工作区，分别复现旧更新器无参数启动安装程序的方式，以及新版更新器的安装命令。两次均在含中文、空格与 `&` 的原目录中自动打开一个 0.8.8 工作台，程序摘要与便携版相同，退出码均为 0。重启后找回原运行记录、回放位置和设置。另核对开始菜单及桌面快捷方式的程序和图标。便携版仍需手动更新。

在 0.8.7 更新器源码上附加隔离测试，使用候选包清单和发行正文。中英文、深浅主题及 490 × 400 和 548 × 608 两种窗口的八种组合均完整显示 191 字符的更新摘要。更新器能为六种安装包选择正确的文件。模拟 Mac 新程序启动失败后恢复到 0.8.7。正常升级重启到 0.8.8 后，原工作区仍选中 G16，游标为 4.100 秒。

0.8.7 正式版和 0.8.8 候选版在独立副本中完成 23 次预设检查启动。17 项读写对照通过。0.8.8 将版本 12 的 B1I 与 L1C 预设按原接收机默认值读入并保存为版本 17。0.8.7 对两个版本 17、手动参考周版本 18、录制日期版本 19 均提示版本不受支持。L2C 与 L5 的 6 份质量、跟踪和输入预设可双向交换。自动识别预设不携带特定录制的锁定时间。

V01 库的 5 条记录、2 个排队任务与 V02 库的 1 条记录、1 个排队任务均保留，两份库各有 6 个 L5 归档文件。升级后各自恢复到第 2 个历元，并可跳到第 300 和第 10 个历元。另用两份备份模拟录制文件离线。旧版恢复到第 2/10 个历元，新版可回放原有记录和 V02、V03 记录。V03 恢复到第 24/24 个历元，离线导出的 CSV 与原始导出相同。

## 未覆盖项

- [#11](https://github.com/Sereinme/GNSScope/issues/11) 缺少 2023 年 6 月 LabSat 实录，未运行对应的捕获、跟踪、定位和性能四项测试。
- [#33](https://github.com/Sereinme/GNSScope/issues/33) 仍需有独立真值的健康 L5 天空录制。[#331](https://github.com/Sereinme/GNSScope/issues/331) 仍需有有效 CNAV-2 和定位真值的 L1C 天空录制。[#99](https://github.com/Sereinme/GNSScope/issues/99) 跟踪跨闰秒 IQ 的端到端验证。
- [#85](https://github.com/Sereinme/GNSScope/issues/85)、[#86](https://github.com/Sereinme/GNSScope/issues/86)、[#87](https://github.com/Sereinme/GNSScope/issues/87) 分别跟踪中文输入法、系统文件对话框与拖放、实体显示器缩放。离屏渲染和脚本动作未覆盖这些实机操作。
- 观测文件配合 NAV/RNX 文件独立定位和相应界面由 [#283](https://github.com/Sereinme/GNSScope/issues/283)、[#284](https://github.com/Sereinme/GNSScope/issues/284) 在 0.9.x 跟进。当前版本不做联合定位。
