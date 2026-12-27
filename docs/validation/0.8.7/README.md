# GNSScope v0.8.7 validation · 发行验收

[双语发行说明](../../releases/v0.8.7.md) · [版本跟踪 #308](https://github.com/Sereinme/GNSScope/issues/308) · [汇总 PR #316](https://github.com/Sereinme/GNSScope/pull/316) · [最终候选复验 #341](https://github.com/Sereinme/GNSScope/issues/341) · [正式发布 #342](https://github.com/Sereinme/GNSScope/issues/342) · [复验命令](../../qa.md) · [发布步骤](../../releases/README.md)

0.8.7 已通过四平台六个正式包的下载、来源和启动检查。请用[正式包校验值](#public-checksums--正式包校验值)核对从 GitHub 或官网下载的文件。[候选包](#候选构建与校验值)与正式包同名，校验值不同。另见[升级与回退](#预设升级与回退)、[九星跟踪实录](tracking.md)和[未覆盖项](#未覆盖项)。

## Public release · 正式发布

[GNSScope v0.8.7](https://github.com/Sereinme/GNSScope/releases/tag/v0.8.7) became the latest stable release at `2026-12-27T08:11:32Z` (北京时间 2026 年 12 月 27 日 16:11:32). GitHub release `499320073` contains six packages and `SHA256SUMS`. The [version check](https://github.com/Sereinme/GNSScope/actions/runs/52075008379/job/161018270153) passed on the first attempt. The [second attempt](https://github.com/Sereinme/GNSScope/actions/runs/52075008379/attempts/2) completed the Intel Mac build and [published the release](https://github.com/Sereinme/GNSScope/actions/runs/52075008379/job/161032827253). The six packages passed 66 startup checks in total. Upgrades from 0.8.0 passed on all four targets.

The [annotated tag](https://github.com/Sereinme/GNSScope/tree/v0.8.7) points to [the merge of #316](https://github.com/Sereinme/GNSScope/commit/805934c401813818503688b1bde348e66682308d). Only the two READMEs, the two user guides, the release notes and this index changed after the [final candidate](#候选构建与校验值). The [report at the tag](https://github.com/Sereinme/GNSScope/blob/v0.8.7/docs/validation/0.8.7/README.md) preserves the original candidate results.

[第 1 次运行](https://github.com/Sereinme/GNSScope/actions/runs/52075008379/attempts/1)中，[Intel Mac 任务](https://github.com/Sereinme/GNSScope/actions/runs/52075008379/job/161018321151)读取 crates.io 的 `crossbeam-epoch` 索引超时，Cargo 退出码为 101。该平台未生成 DMG，发布步骤跳过。重跑失败任务时保留了原标签、提交和其余三个平台的归档。下表按实际生成归档的轮次列出任务，已核对构建机、起止时间、步骤、归档标识和 SHA-256。

| 构建任务 | 运行轮次 | 安装包 | 启动检查 | 从 0.8.0 升级 |
| --- | ---: | --- | ---: | --- |
| [macOS arm64](https://github.com/Sereinme/GNSScope/actions/runs/52075008379/job/161018321045) | 1 | DMG | 11 | 交换应用并重启 |
| [macOS x86_64](https://github.com/Sereinme/GNSScope/actions/runs/52075008379/job/161026281076) | 2 | DMG | 11 | 交换应用并重启 |
| [Windows x86_64](https://github.com/Sereinme/GNSScope/actions/runs/52075008379/job/161018321130) | 1 | 安装版、便携 ZIP | 22 | 覆盖安装并重启 |
| [Linux x86_64](https://github.com/Sereinme/GNSScope/actions/runs/52075008379/job/161018321114) | 1 | DEB、tar.gz | 22 | DEB 升级并重启 |

Windows 安装版和便携版各通过十个窗口场景。正式构建日志中的场景、尺寸、缩放和标题栏区域与候选包记录一致。两种安装方式均检查了工作台和设置窗口的标题栏操作及 32、128 像素图标。另验桌面和开始菜单快捷方式。下文的逐像素对照和对比度数据来自[候选构建](#候选构建与校验值)。

## Public checksums · 正式包校验值

六个正式包共 137,055,340 字节。[SHA256SUMS](https://github.com/Sereinme/GNSScope/releases/download/v0.8.7/SHA256SUMS) 为 615 字节，文件自身的 SHA-256 为 `0bf191046fb00958bdcb9b17f9b1c106a9ef1b5265b077352a1163337e9943e9`。macOS 13 及以上版本请按芯片选择 DMG。应用使用临时签名，未经 Apple 公证。Windows 包无发布者签名。Linux 需要 glibc 2.35 或更高版本及 Vulkan。

| 正式下载 | 字节数 | SHA-256 |
| --- | ---: | --- |
| [GNSScope-v0.8.7-macos-arm64.dmg](https://github.com/Sereinme/GNSScope/releases/download/v0.8.7/GNSScope-v0.8.7-macos-arm64.dmg) | 25,448,597 | `1c20681aa01ad1b5fddef6e33b72de62c174d068ec993900a1f451f83d8e8cb5` |
| [GNSScope-v0.8.7-macos-x86_64.dmg](https://github.com/Sereinme/GNSScope/releases/download/v0.8.7/GNSScope-v0.8.7-macos-x86_64.dmg) | 27,509,748 | `7dcee63de3e7e7f0c76cdd199a1db15e95f213c20418676277dfc9b3d49a3f78` |
| [GNSScope-v0.8.7-windows-x86_64-setup.exe](https://github.com/Sereinme/GNSScope/releases/download/v0.8.7/GNSScope-v0.8.7-windows-x86_64-setup.exe) | 16,133,493 | `f0e797656778d8f35334afbf47572ef8eed61c3f51debf6c3936aed043ddf1c4` |
| [GNSScope-v0.8.7-windows-x86_64-portable.zip](https://github.com/Sereinme/GNSScope/releases/download/v0.8.7/GNSScope-v0.8.7-windows-x86_64-portable.zip) | 20,497,717 | `389c72eb1c741a56f91929ded8149cea71ba6be7547b42eb5472e2956259d806` |
| [GNSScope-v0.8.7-linux-x86_64.deb](https://github.com/Sereinme/GNSScope/releases/download/v0.8.7/GNSScope-v0.8.7-linux-x86_64.deb) | 20,688,784 | `10ff30f079389fc9240e0a9773e47d103d1756eb414112a11d739447dba1ffdb` |
| [GNSScope-v0.8.7-linux-x86_64.tar.gz](https://github.com/Sereinme/GNSScope/releases/download/v0.8.7/GNSScope-v0.8.7-linux-x86_64.tar.gz) | 26,777,001 | `8f4b7a4f872647c4fe61bed92d8c8faf5d0c508ea5402281668c01735acc3e84` |

We downloaded all seven files from the public release. Each package matched its checksum and was byte-for-byte identical to the file in its platform’s Actions archive. The six [provenance checks](https://github.com/Sereinme/GNSScope/attestations) verified one signed statement covering all six packages. It identifies the push of `refs/tags/v0.8.7`, the release workflow and a GitHub-hosted runner. To repeat the checks, run the [read-only verifier](../../qa.md#release-verification) with tag `v0.8.7` and commit `805934c401813818503688b1bde348e66682308d`.

公开发行说明的正文与标签内的[双语原文](../../releases/v0.8.7.md)一致。核对了 GitHub 渲染后的 49 处链接，涉及 31 个不同目标。说明中列出的 13 个 PR 都已合入 `dev/0.8.7`，合并提交均在正式标签的历史中。[与 0.8.6 的比较](https://github.com/Sereinme/GNSScope/compare/v0.8.6...v0.8.7)包含 43 个新增提交。

The macOS arm64, macOS x86_64 and Linux executables matched the final candidate byte for byte. The Windows executable had SHA-256 `cbfe8d8b16728ed0b2745e770cb489fa886447065ecd4d67b00a6c95fb872a71`. Its 24 changed bytes were confined to PE timestamps and the debug identifier. The updated bilingual READMEs and guides in the Windows ZIP and Linux packages matched the tagged files after line-ending normalization.

### 官网与历史版本

[官网部署](https://github.com/Sereinme/GNSScope/actions/runs/52079645845)后，线上八页和 51 个静态文件与按正式标签和公开发行信息重建的站点逐字节相同。在[中文](https://sereinme.github.io/GNSScope/zh/#downloads)和[英文](https://sereinme.github.io/GNSScope/#downloads)下载页切换 gh-proxy 和 GitHub 直连，六个安装包和校验清单的链接同步切换。展开后的六个 SHA-256 均与上表一致。通过 gh-proxy 下载的七个文件与 GitHub 原件逐字节相同。

浏览器检查覆盖两种语言的首页、手册、教程和更新日志。390 和 1,440 像素宽的视口下，八页都没有横向溢出。各语言八幅工作台预览均能切换、放大。展开教程中的示例和演示后，各有四幅截图和一段动画正常显示。手册各有 77 个参数行，搜索 `C/N0 samples` 或“载噪比样本数”可跳转到对应行。在[跟踪手册](https://sereinme.github.io/GNSScope/zh/guide/#tracking)和[更新日志](https://sereinme.github.io/GNSScope/zh/changelog/#v0.8.7)切换语言，所选章节和版本均保留。

更新日志收录 15 个版本。发布前已有的 14 个标签对象及其提交、14 份发行版的标识与正文、98 个资源的标识、大小、时间、下载地址和摘要均未变化。发布前曾从 [0.8.5](https://github.com/Sereinme/GNSScope/releases/tag/v0.8.5) 和 [0.8.6](https://github.com/Sereinme/GNSScope/releases/tag/v0.8.6) 各下载六个安装包和一份校验清单。14 个文件均与各自的原始存档逐字节相同，12 个安装包均通过来源验证。

## Stable app and recovery · 正式版复验与回退

**正式标签源码。** 在 macOS 27.3.1 arm64 上重新执行 `source rust-workspace receiver`。格式和 Clippy 通过，747 项 Rust 工作区测试通过，其中包含 672 项库与二进制测试。Python 112 项全部通过，零跳过，官网另有三项通过。默认忽略的 60 项中，冻结源码已另行通过 56 项，余下四项缺少[历史录制](#未覆盖项)。

CTTC 和 LabSat 4 各用四种串并行组合，收敛次数分别为 750 和 63，首次定位分别为 25.1 s 和 47 s。八组有序观测、事件、定位和最终状态摘要均与冻结源码相同。实录回归后重新计算 `data/SHA256SUMS` 所列 401 个文件的 SHA-256，共 110,529,036,237 字节，全部与测试前一致。验收生成的 71 份信号输入共 13,731,693,529 字节，另存于 `data/qa/` 并逐份校验，不随安装包分发。

**Apple 芯片 Mac 应用。** 用标签构建的 arm64 DMG 在隔离库中完成 16 组验收。程序 SHA-256 为 `f132ecd801619fc8d74a37770a509dbe77cd628014ded521a6c1b7c6bbd8b54f`。最终候选、标签构建和公开下载三份应用内的九个文件均逐字节相同。分别只读挂载标签构建和重新下载的 DMG，各运行 11 项断网启动检查。两轮有六幅画面逐像素相同，另五幅仅记录时间和导出路径不同，导出的 CSV 相同。

标签构建另跑 708 个原生场景。对照冻结源码的渲染结果，核对了 408,369 个元素和 206,982 个无障碍节点。528 幅画面逐像素相同，180 幅仅时间、测试路径及相关提示框有差异。

| 检查 | 正式构建结果 |
| --- | --- |
| [五种信号](#信号与定位证据)与导出 | 85 份接收机 CSV 与最终候选包逐字节相同，36 个实验文件与源码构建一致。Skydel 的处理和离线回放各输出 7,200 行，时标冲突时零伪距、零定位 |
| [L1 C/A 跟踪](tracking.md) | LabSat 4 九星首次同时确认锁定后，处理和回放各核对 1,318 个历元、11,862 个读数，缺测 0 个，弱跟踪 359 个。整段 63 次定位、22,386 组峰形、470,106 对复相关值。20 个图像区域与候选包逐像素相同，峰形和 SQM 的六份导出与源码构建一致 |
| [L2C 与 L5](cnav.md) | L2C 核对 549 个历元、4,392 行、48 个字段和 33 项负例。S4 独立复核 64 帧、2,672 条伪距及 334 次定位。TEX-CUP 的 10,481 行和 19 个等待重捕确认的历元与冻结源码一致 |
| [长录制与仿真](#三种原有-gps-信号) | L1 C/A、L2C、L5 三组 LS4 仿真分别定位 251、700、790 次，TEX-CUP 实录定位 934 次。五分钟健康 L5 仿真在三种策略下各定位 1,405 次。LabSat 4 的 L5 实录在严格策略下仍无合格伪距 |

**总览与跟踪。** 逐帧检查 [LabSat 4 九星实录](tracking.md)的 98 幅总览画面、882 条曲线。从每颗星首次确认锁定到当前游标，未发现低对比度空隙，曲线右端空白为 0 像素。另在叠加图中暂停处理，依次切换到柱状图和分行图，游标保持在 19.257 s，恢复后前进到 27.999 s。G31 在 52.479 s 的 Δ ratio 在多星、单星及两种窗口宽度下均为 `+0.1057`。

另用内置示例验证失锁。G16 在 5.2–6.3 s 失锁，6.4 s 恢复。分行图在失锁时显示“失锁”或 `LOST`，叠加图显示 `—`。在两种尺寸、英文浅色和中文深色下，分别将游标移到失锁期间和恢复后，检查 16 幅画面。锁定段的 5,060 个采样像素列均有曲线，失锁区间的 596 列和起锁前的 464 列均无 G16 曲线。检查时避开了线段端点和失锁区间内的游标。

对照原来有缺测的 21 个实录历元，0.8.5 和修复前的候选记录各保留 47 个空值，末帧仍始于 109.662 s。新分析的 189 个读数全部有效，末帧取最后一个完整积分窗，始于 109.661 s。要补充旧记录缺失的读数或峰形，请使用原始 IQ 新建分析。

### 预设、升级与回退

0.8.6 更新器按平台、架构和安装方式选对了六个正式包，逐一验证大小、摘要和构建来源。正式发行信息在中英文、深浅主题和 490 × 400、548 × 608 两种窗口尺寸的八个组合中均完整显示 143 字符的双语摘要。在 Apple 芯片 Mac 上用独立应用副本模拟新版启动失败，工作台自动恢复 0.8.6。再次升级并重启后，“关于”页显示 0.8.7，仍选中 G16，游标停在 `T + 4.100 s`，已完成记录不变。

The 0.8.6 updater downloaded the public arm64 DMG, verified its digest and provenance without a token, and unpacked the app in three separate runs. The complete checks took 319.38 s on GitHub without a proxy, 10.69 s on GitHub through the configured macOS HTTPS proxy and 118.78 s on gh-proxy. These are single runs. The checksum fallback returned the same digest on both download routes with and without the system proxy. The unproxied run did not encounter the anonymous API rate limit tracked in [#306](https://github.com/Sereinme/GNSScope/issues/306).

在隔离副本的“设置 → 更新”页，分别通过 GitHub（经系统 HTTPS 代理及不使用代理）和 gh-proxy 检查更新。0.8.6 都能发现 0.8.7 并开始下载，取消后可重新下载。GitHub 线路显示完整双语摘要，gh-proxy 线路不显示中转的正文。0.8.7 在三种情况下均提示已是最新版。

从 0.8.5 和 0.8.6 的公开应用分别保存 GitHub、gh-proxy 两种下载线路和启动检查开关的组合。八组配置共 32 次断网启动，升级、重新保存和重启后，界面、无障碍状态和数据库中的选项均一致。

0.8.6 与 0.8.7 互读 L2C、L5 预设，共 20 次隔离启动。0.8.6 在四个负例中均拒绝不支持的预设。V01 和 V02 库升级后分别保留 5 条和 1 条已完成记录、2 个和 1 个排队任务及各自的六个附属文件。两份库重启后都从第 2 个历元恢复，分别回放到第 300 和第 10 个历元。写入与完整性检查包含 5 个基线和 24 个故障用例，全部通过。

候选包与标签构建各自新建 31 份 L5 记录，含 29 份 V02 和 2 份 V03，共 5,511 个历元。每份记录的开始时间、归档标识及校验值均与自己的 SQLite 绑定一致。逐段核对时钟、偏移和数据后，两次处理的事件与历元内容逐字节相同。用两份应用交叉离线复算 Research 与 L1 reference 的四份实验报告，均复现原文件。两种策略仅供离线研究。

按[备份与回退步骤](../../../GUIDE.zh-CN.md#备份与回退)分别恢复两份库的副本。0.8.6 用升级前的备份恢复到 0.400 s。0.8.7 用新版备份打开默认时钟记录时停在 0.600 s，打开非默认时钟记录时停在第 24 个历元（3.22000002 s）。移走 IQ 后的导出与原文件逐字节一致。

## Final candidate · 最终候选版

以下记录对应 `dev/0.8.7` 的手动构建和源码复验。候选验收时的公开稳定版为 [0.8.6](https://github.com/Sereinme/GNSScope/releases/tag/v0.8.6)。

**最终候选版**包含 [#337](https://github.com/Sereinme/GNSScope/pull/337) 和 [#340](https://github.com/Sereinme/GNSScope/pull/340) 两轮跟踪修复。详见 [GPS L1 C/A 九星实录及界面截图](tracking.md)。[上一轮验收记录与校验值](https://github.com/Sereinme/GNSScope/blob/a193e6a8a4e1e057118d723ed25e89f204c7728f/docs/validation/0.8.7/README.md#候选构建与校验值)对应修复前的构建 [52015482024](https://github.com/Sereinme/GNSScope/actions/runs/52015482024/attempts/1)。

[信号与定位证据](#信号与定位证据) · [原有 GPS 信号](#三种原有-gps-信号) · [桌面与归档](#源码桌面与归档) · [候选包校验值](#候选构建与校验值) · [升级与回退](#候选包的预设升级与回退) · [未覆盖项](#未覆盖项)

**Candidate scope.** The workbench processes one signal family per run. BeiDou B1I produced fixes on two sky recordings. GPS L1C positioning was tested in a moving-receiver simulation. The available L1C sky recording established tracking and overlay synchronization only. The external Skydel simulation provided 72 independently checked frames, all with inconsistent broadcast timing. The receiver withheld all ranges on that input.

### 信号与定位证据

| 输入 | 接收结果 | 对照与限制 |
| --- | --- | --- |
| [北斗 B1I，上海](b1i.md#上海实录) | 共解出 502 个 D1/D2 子帧。4 颗 GEO、4 颗 IGSO 提供 602 条入解伪距，40.4 s 起定位 99 次 | 相对配套 XML 的三维距离中位数 2.30 m，最大 5.48 m。子帧总数含 C05 的 74 个子帧，因页组不全，该星未入解 |
| [北斗 B1I，芬兰](b1i.md#芬兰实录) | 2 颗 MEO、3 颗 IGSO 有贡献，53 个 D1 子帧，830 条伪距入解，24.8 s 起定位 184 次 | 相对配套坐标的三维距离中位数 7.059 m，最大 13.758 m。C07 重捕后等待新时标和星历，C13 不健康 |
| [北斗 B1I，跨周仿真](b1i.md#跨周仿真) | 跨 BDT 周界，66 次五星定位 | 最大三维误差小于 0.993 m，三颗异常卫星未入解 |
| [GPS L1C，LabSat 4 实录](components.md#同频实录-g28) | G28 两个分量各锁定 10,959 周期，零失锁，543 个历元确认 L1CO | 数据符号全程同号。无 CNAV-2、伪距或定位。同频 L1 C/A 仅用于事后复核时标 |
| [GPS L1C，动态含噪仿真](l1c.md#动态含噪-iq) | 8 帧 CNAV-2，19.6 s 起连续 18 次六星定位。G03 采用 L1CD，另五星采用 L1CP | 最大三维误差 0.314 m，速度误差小于 0.059 m/s，时间误差小于 1.005 ns。拒绝不健康和缺少分量偏差的卫星 |
| [GPS L1C，FGI Skydel 仿真](skydel.md) | 12 星各 6 帧，与 FGI-GSRx 独立对照。600 个历元无伪距或定位 | 预测时刻比帧首晚 2,304–2,394 s。23.6 s 时有 8 星完成首帧判决，23.8 s 时 12 星全部完成。保留健康位和时标冲突诊断 |

[四种信号的采集清单](inputs.md)列出采样率、中频、带宽、量化、时间与钟源、卫星和规范。使用固定版本的 PocketSDR 逐项比对 [127 组分量](components.md)，覆盖 783,618 个主码码片、4,711,938 个波形采样和 58,660 个二级码码片。北斗实录的配套坐标用于回归比较。上海八星和芬兰四星对照同期广播星历，芬兰 C11 的两轮电文由同一份 IQ 独立开环解调，再用 RTKLIB 复算。

冻结源码另行复跑四段 GPS L1C 和三段 L5 公开天空录制。每段各用串行和并行处理，21 份 CSV 均与已归档的逐星、历元和电文结果逐字节相同。PocketSDR 的 2.1 s L1C 片段中，G04、G18 的两个分量各锁定 203 个周期，并确认 L1CO。Fraunhofer IIS 的 [Flexiband 屋顶录制](https://www.iis.fraunhofer.de/en/ff/lv/lok/leist/test/flexiband.html)取 L5 前 28 s，G01、G06、G09 各解出四帧。前两星的 MT10 健康位为 `001`，G09 只有 MT0。严格模式无合格伪距。上述片段没有独立定位真值。

[工作台六组输入](workbench.md)共启动 30 次，逐行核对 2,031 个历元、14,791 行、675 个帧或子帧和 367 个定位历元。每颗 GPS 卫星最多一条伪距。确认时间以判决完成时刻为准。离线回放、选星、重启和导出均保留已完成解算任务记录。候选包与本地构建的逐星 CSV 逐字节一致。

### 三种原有 GPS 信号

[L2C 和 L5 参数复验](cnav.md)覆盖输入、捕获与重捕、跟踪、质量门限、权重、相关峰、Hatch、Kalman、RAIM 和串并行执行。输出间隔为 20–3,000 ms，步长 20 ms，默认 200 ms。文件末尾只余一个采样点时仍保留末历元。各项适用条件见[中文参数表](../../../GUIDE.zh-CN.md#设置-l2c-和-l5-接收机参数)和 [English settings guide](../../../GUIDE.md#configure-the-l2c-and-l5-receivers)。

| 输入与检查 | 结果 |
| --- | --- |
| L1 C/A，CTTC 和 LabSat 4 | 各用四种执行组合。CTTC 3,869 条观测、810 历元、750 次收敛，首次定位 25.1 s。LabSat 4 为 827 条、99 历元、63 次收敛，首次定位 47 s。各自的有序观测、事件、定位和最终状态摘要相同 |
| [L1 C/A，跟踪页与 C/N₀](tracking.md) | 冻结源码和 arm64 最终候选包分别处理 LabSat 4 实录。首次九星锁定后，1,318 个保存历元共 11,862 个 C/N₀ 读数，缺测 0 个，弱跟踪 359 个，确认失锁 0 次。多星与单星页显示同一积分窗的实测相关峰 |
| [L1 C/A，五星运动仿真](../0.8.4/l1-dynamic.md) | 候选包读取原生 LS4，49–299 s 共 251 个定位历元，三维位置和速度误差的均方根为 5.361 m 和 0.0200 m/s |
| L2C，LabSat 4 | 549 历元、4,392 行、每行精确核对 48 项字段，33 项负例通过。S4 独立核对 64 帧、2,672 条伪距和 334 次定位 |
| [L2C，TEX-CUP 实录](cnav.md#tex-cup-重捕与天线真值) | 1,500 历元、934 次定位与速度全部对照独立天线真值。重捕时少了 19 行提前公布的锁定。99,400 个 CM 符号和 10,481 行共有记录均与基线相同 |
| L5，LabSat 4 | 六颗卫星均广播 L5 不健康。默认严格策略零伪距、零定位。Research 和 L1 reference 各 1,002 条合格伪距、835 条入解、167 次定位，仅供离线研究 |
| L5，静态和动态仿真 | 严格策略分别产生 85 和 115 次定位，最大三维误差分别小于 0.345 和 0.354 m。动态仿真开启滤波后有 112 个 Hatch 候选，三个连续区间分别从原始解开始 |
| L5，五分钟健康仿真 | 三种策略各有 1,500 个历元，19.2 s 起得到 1,405 次位置和速度、8,430 条伪距入解。原始事件相同，逐星导出仅策略和研究标记不同。位置误差均方根 0.245 m，速度误差均方根 0.0333 m/s |

对照 0.8.6 正式包的 42 份 LabSat 及仿真 CSV，41 份逐字节相同。另一份在 L2C 跟踪功率门限设为 100 倍时移除了四行尚未确认的 G29 锁定记录，测距和定位结果相同。上表的 TEX-CUP 是单独的长实录检查。另验 200 s 的 L2C 和 L5 仿真，原生 LS4 与解包 IQ 分别得到相同的 700 和 790 次定位。

**九星跟踪复验。** 候选包实时处理后保存的 1,346 个历元与冻结源码的快照逐字节一致。整段有 22,386 组实测峰形，每组 21 个复相关点。逐组核对即时支路 I/Q、超前和滞后支路的同相值及幅度。G31 在 52.479 s 的 Δ ratio 复算为 `+0.105694`，多星与单星视图均显示 `+0.1057`。相关峰和 SQM 各自导出的 CSV、JSON、SVG 与源码构建相同。

在 1568 × 900 窗口中以每秒 5 帧抓取 98 帧，按每颗星的实际起锁时刻检查至游标位置。882 条曲线均未出现低对比度空隙，游标右侧最大空白为 0 像素。暂停后切换叠加图、柱状图和分行图，所选样本不变，恢复后继续推进。一次并发处理时，切换前后两次取样落在同一历元，进度断言未通过。降低负载后按相同时间点复测通过。

用同一个候选包打开三份独立库，复查原来出现空值的 21 个历元。0.8.5 和修复前的候选记录各保留 47 个空值及 109.662 s 尾帧。新分析的 189 个读数均有效，末帧始于 109.661 s。三份库中已完成记录的设置和快照均未变化。旧版仅有三个相关点的记录仍按三点显示。

### 源码、桌面与归档

本地使用 macOS 27.3.1 arm64，工作台 SHA-256 为 `7973905a5a8e22be4a7ab59343ee3c7fa1db8960fcda0256cc35496f8bfecdb5`。最终候选包内程序 SHA-256 为 `f132ecd801619fc8d74a37770a509dbe77cd628014ded521a6c1b7c6bbd8b54f`。两者分别使用隔离库。本轮复核 `data/SHA256SUMS` 中的 401 个文件，共 110,529,036,237 字节。原始录制和历史库不随仓库分发。

- `source rust-workspace` 通过格式、Clippy 和 747 项 Rust 工作区测试，其中包括 672 项库与二进制测试。默认忽略 60 项，另行选跑通过 56 项，剩下四项缺少录制。Python 112 项通过，零跳过。官网另有三项单元测试通过。
- 本地构建和 arm64 候选包各通过 11 项启动及 708 个原生渲染场景。共核对 408,369 个元素和 206,982 个无障碍节点。528 张截图逐像素一致，另 180 张差异限于时间、测试路径及对应提示框。
- 候选包 16 组检查共核对 85 份接收机 CSV，全部与[修复前的候选包](https://github.com/Sereinme/GNSScope/actions/runs/52015482024/attempts/1)逐字节一致。13 个回放用例、4 个工作区用例及 36 个实验导出文件通过，五项表格导出共 11,544 行，含十幅图的实验报告可离线复算。
- Skydel 工作台与其他长录制并发运行时，首次等待记录完成超过 600 秒。减少并发后，保留相同时限和全部断言，整组用时 305 秒。处理和离线回放各导出 7,200 行，均与冻结源码一致。
- 30 分钟和 2 小时合成事件分别验证归档和长导出。两小时 CSV 流式与整份导出均为 53,641,147 字节，内容相同。长时间原始 IQ 验证另见 [#46](https://github.com/Sereinme/GNSScope/issues/46)。

### 候选构建与校验值

2026-12-27（北京时间）从 `dev/0.8.7` 的 [a193e6a](https://github.com/Sereinme/GNSScope/commit/a193e6a8a4e1e057118d723ed25e89f204c7728f) 手动触发[最终候选构建 52071424813，第 1 次运行](https://github.com/Sereinme/GNSScope/actions/runs/52071424813/attempts/1)。版本检查和四平台构建均通过，发布步骤按预期跳过。冻结后仅更新双语 README、操作指南、发行说明和本页。候选包随附的指南仍举例使用 0.8.6 校验清单，正式包的指南改为 0.8.7。

| 构建任务 | 包格式 | 启动检查 | 从 0.8.0 升级 |
| --- | --- | ---: | --- |
| [macOS arm64](https://github.com/Sereinme/GNSScope/actions/runs/52071424813/job/161007001846) | DMG | 11 | 交换应用，重启后核对关于页 |
| [macOS x86_64](https://github.com/Sereinme/GNSScope/actions/runs/52071424813/job/161007001891) | DMG | 11 | 交换应用，重启后核对关于页 |
| [Windows x86_64](https://github.com/Sereinme/GNSScope/actions/runs/52071424813/job/161007001845) | 安装版、便携 ZIP | 22 | Inno Setup 覆盖安装，再次启动后核对保存的视图 |
| [Linux x86_64](https://github.com/Sereinme/GNSScope/actions/runs/52071424813/job/161007001841) | DEB、tar.gz | 22 | 通过 DEB 升级，再次启动后核对保存的视图 |

逐份核对 GitHub 上四个构建归档的 SHA-256 和字节数，解出六个候选包共 137,036,959 字节。每包通过 11 项[启动检查](../../../scripts/check-release-smoke.py)，共 66 项。以下校验值只适用于本次手动构建。

| 候选文件 | 字节数 | SHA-256 |
| --- | ---: | --- |
| `GNSScope-v0.8.7-linux-x86_64.deb` | 20,688,834 | `5f318b50642f19b6fecb6023546de5820e38ca86c76f46d32d6d46d4f4f48632` |
| `GNSScope-v0.8.7-linux-x86_64.tar.gz` | 26,777,142 | `e8e14ff5269d0af90caf398a0f1eeeebb637aa146759883e0540ea1cb17d7b77` |
| `GNSScope-v0.8.7-macos-arm64.dmg` | 25,448,588 | `9d33680ee7d7ab687bd61339a09fd1f7247db3994592b72a275a35d33000de41` |
| `GNSScope-v0.8.7-macos-x86_64.dmg` | 27,488,159 | `448a7f046ac42c05f38dac82b7bf4f85247fa72c5b08a76568d08435a50e79b2` |
| `GNSScope-v0.8.7-windows-x86_64-portable.zip` | 20,497,803 | `1f0dbbe32bc0e4e2e4894ac5b818f898d55dc9a91b659403ab8081e00ba586de` |
| `GNSScope-v0.8.7-windows-x86_64-setup.exe` | 16,136,433 | `b5954cfe660593d84c52b299def3ce95a5d96ee1fd6bc92469f9cbb1a2ce7ce3` |

两份 DMG 均经只读挂载，核对 0.8.7 版本、架构、UUID、最低系统版本 macOS 13 和临时签名。应用未经 Apple 公证。Windows 安装版与便携版使用相同的 x64 程序，无发布者签名。Linux 两包中的程序逐字节相同，要求 glibc 2.35 或更高版本及 Vulkan。

Windows Server 2022 的[窗口检查](../../../scripts/check-windows-frame.py)为安装版和便携版各保存十个场景。离屏缩放覆盖 100%、125%、150%、200%，十对截图逐像素一致。60 个窗口按钮均有正确的双语标签和点击动作，测得最低对比度为 9.18∶1。实际窗口按 100% 缩放检查标题栏命中区域、最大化、还原、最小化及关闭。四个窗口的 32、128 像素图标均与 ICO 独立解码结果相同。另验开始菜单和桌面快捷方式。`windows-frame` 归档的 SHA-256 为 `5e7d2b6bf01dc1cdcc039df5b6f482c43d6015acbac98278697317926c364be9`。

### 候选包的预设、升级与回退

将六个候选包的实际大小及摘要和[发行说明](../../releases/v0.8.7.md)送入 0.8.6 更新器的隔离测试。六种包均按平台、架构和安装方式选对，大小和 SHA-256 均通过校验。更新页在中英文、深浅主题和 490 × 400、548 × 608 两种尺寸下共八个场景，143 字符摘要完整显示，滚动前后操作按钮可用。在 macOS arm64 上用两份 DMG 交换测试安装，模拟启动失败后恢复 0.8.6，正常升级重启后保留 G16 和 `T + 4.100 s` 的游标。

手动工作流从 GitHub 和 gh-proxy 下载并验证了当时公开的 **0.8.6** arm64 DMG。本地另从 GitHub 下载 0.8.6 六个正式包和校验清单，均与原存档逐字节相同，六份来源验证均指向[原发布工作流](https://github.com/Sereinme/GNSScope/actions/runs/51987427100/attempts/1)。发布前核对了原有的 14 个标签、14 个发行版和 98 个资源。

0.8.7 的更新和官网预览使用本地候选包及模拟发行元数据。中英文共八页，参数手册各 77 行。浏览器中两种语言的八个工作台视图都可切换，切换下载线路时六个安装包和校验清单同步更换地址。核对了 15 版的显示顺序和六个包的校验值。没有部署这份预览。公开下载及来源证明见[正式版验收](#public-release--正式发布)。

0.8.6 和候选包相互载入 [L2C、L5 预设](cnav.md#新旧预设互读)，共 20 次隔离启动。分别用对方保存的版本 6 和 7 预设重跑完整录制，两版的对应 CSV 逐字节一致。0.8.6 对两频段的版本 8、13 预设均明确拒绝，未创建记录。

从 0.8.6 升级 V01 和 V02 两份解算任务库副本，分别保留 5 条和 1 条已完成记录、2 个和 1 个排队任务，各有 6 个归档文件。重启均恢复到第 2 个历元，回放至第 300 和第 10 个历元。写入测试包含 5 个基线和 24 个故障用例，每例均通过完整性检查。L5 默认时钟继续写 V02，非默认采样率或输出间隔使用 V03。

按[备份与回退](../../../GUIDE.zh-CN.md#备份与回退)执行升级演练。先结束处理与导出，退出程序，再复制 SQLite、附属文件及整套 L5 事件和历元归档。保留升级前后两份独立备份。回退 0.8.6 时打开旧备份的副本，恢复第 2/10 个历元（0.400 s）。重新打开新版备份后，默认时钟记录停在 0.600 s，非默认时钟记录停在 3.22000002 s。移走 IQ 后重新导出与在线结果逐字节一致。

## 未覆盖项

- [#11](https://github.com/Sereinme/GNSScope/issues/11) 缺 2023 年 6 月的 LabSat 录制，四项捕获、跟踪、定位和性能测试未运行。
- [#22](https://github.com/Sereinme/GNSScope/issues/22) 尚缺两份北斗录制的采集钟源。上海带宽与日期标注有冲突。现有 GPS 实中频检查使用转换或合成输入。
- [#331](https://github.com/Sereinme/GNSScope/issues/331) 仍需带有效 CNAV-2 的 L1C 天空 IQ、观测量和定位真值。[#33](https://github.com/Sereinme/GNSScope/issues/33) 仍需健康 L5 天空实录及独立真值。
- 尚未进行的[实体设备检查](../../qa.md#device-checks)包括[中文输入法](https://github.com/Sereinme/GNSScope/issues/85)、[系统文件对话框和拖放](https://github.com/Sereinme/GNSScope/issues/86)、[跨屏缩放](https://github.com/Sereinme/GNSScope/issues/87)，以及 Windows 的实体拖动、贴靠浮层和旧任务栏图标缓存。
- 本次无代理下载通过了匿名来源验证。未触发 GitHub 限流，配额耗尽后的恢复仍由 [#306](https://github.com/Sereinme/GNSScope/issues/306) 跟踪。
- 单次解算任务处理一种信号系列。仅用观测量和星历文件定位及配套界面按 [#283](https://github.com/Sereinme/GNSScope/issues/283)、[#284](https://github.com/Sereinme/GNSScope/issues/284) 排在 0.9.x。CNAV 的外部导航辅助另见 [#323](https://github.com/Sereinme/GNSScope/issues/323)。
