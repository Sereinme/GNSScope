# GNSScope v0.8.8 validation · 发行验收

[双语发行说明](../../releases/v0.8.8.md) · [汇总 PR #349](https://github.com/Sereinme/GNSScope/pull/349) · [候选验收 #360](https://github.com/Sereinme/GNSScope/issues/360) · [正式发布 #361](https://github.com/Sereinme/GNSScope/issues/361)

## Public release · 正式发布

The tag preserves the candidate evidence. For the downloads, use the [release page](https://github.com/Sereinme/GNSScope/releases/tag/v0.8.8) and the [post-publication checks on main](https://github.com/Sereinme/GNSScope/blob/main/docs/validation/0.8.8/README.md#public-release--正式发布).

标签内保留发布前的验收记录。正式包由标签工作流重新构建，文件名与候选包相同。发布后的下载、来源和升级复验记录见 [main 分支的验收报告](https://github.com/Sereinme/GNSScope/blob/main/docs/validation/0.8.8/README.md#public-release--正式发布)。

## Public checksums · 正式包校验值

从 GitHub 或官网下载后，请使用同一发行版的 [SHA256SUMS](https://github.com/Sereinme/GNSScope/releases/download/v0.8.8/SHA256SUMS)。[独立验证程序](../../../scripts/verify_release.py)还会核对六个包的构建来源、标签、提交和工作流。下方[候选包表](#候选构建与校验值)只用于复查手动构建。

## Final candidate · 最终候选版

The [candidate source](https://github.com/Sereinme/GNSScope/commit/7387fe0dc4e3a5dbac1ece76578e75801759a4e6) includes all five feature and fix PRs. The receiver processes one signal family per run. On the L1 C/A sky recording, entering an approximate date, entering a reference week and using an explicit INI lock time produced the same UTC for all 63 fixes. Conflicting dates left the positions and seconds of week intact.

`dev/0.8.8` 的候选提交为 `7387fe0dc4e3a5dbac1ece76578e75801759a4e6`。主程序清单、工作区锁文件和版本检查均为 `0.8.8`。手动构建时，公开稳定版为 [0.8.7](https://github.com/Sereinme/GNSScope/releases/tag/v0.8.7)。

### 源码与输入

在 macOS 27.3.1 arm64 上执行[项目 QA](../../qa.md)。数据目录的 401 个清单文件共 110,529,036,237 字节，SHA-256 全部匹配。录制文件、测试 INI 和生成的信号样本保存在本机 `data/`，每次桌面测试使用独立任务库。

- 格式、Clippy 和 112 项 Python 测试通过，Python 跳过 0 项。Rust 工作区通过 775 项，已包含库与二进制的 696 项。默认忽略 61 项，其中 57 项在专项检查中通过，另 4 项缺少录制。
- CTTC 的 5 项实录回归、CTTC 与 LabSat 4 的 8 组串并行运行、L1 动态仿真和 3 项 LS4 检查通过。LabSat 4 的相关峰关闭、并行、串行三组均有 1,346 个快照和 63 次定位。开启时各保留 22,386 个实测相关峰。
- 在 489 个带定位解的快照中，`gps_week_mod_1024` 保存 `387`。与 0.8.7 相比，每个快照序列化后增加 24 字节，整段增加 11,736 字节。复核时已按新增字段更新本地对照脚本，串并行结果一致。
- 1,800 秒和 7,200 秒合成归档通过摘要、分段和跨段读取检查。相同长度的六通道实验对照通过图表与报告导出。这两项使用生成的数据，长时间连续实录处理仍需单独验证。

### 五种信号与定位时间

见[中英文配置截图、参数对照和复验步骤](configuration.md)。每次分析只选择一个信号系列，完成记录保持只读。

| 信号 | 验证输入与结果 |
| --- | --- |
| GPS L1 C/A | LabSat 4 原始 INI 只得到截断周 `387`。手动参考周、指定日期和测试 INI 的锁定时间均得到周 `2435`。冲突时保留定位解和周内秒。另用 CTTC 实录核对 RINEX 2 与 3，关闭备用星历仍得到周 `1734`，共 51 次定位。[逐历元结果](configuration.md#定位历元与-utc) |
| GPS L1C | 动态仿真得到 18 次定位。G28 天空录制仅确认跟踪与覆盖码同步。[Skydel 仿真](../0.8.7/skydel.md)核对了 600 个历元、72 帧 CNAV-2，按星历时效检查保留 0 次定位。 |
| GPS L2C | 核对多星定位与 CM 单星诊断、各星 CM/CL 锁定、CNAV 解码、UTC 与逐历元 CSV。[独立对照方法](../0.8.7/cnav.md) |
| GPS L5 | 实录默认严格策略为 0 次定位，研究与 L1 参考各 167 次。两种研究策略仅限离线研究。健康信号采用仿真输入。 |
| 北斗 B1I | [上海、芬兰实录](../0.8.7/b1i.md)分别得到 99、184 次定位。跨周仿真得到 66 次定位。另用芬兰原始实中频直接输入，比对串行、并行和重启后的导出。 |

北斗 B1I 与 GPS L1C 的 7 组输入包括芬兰短、长两段、上海、北斗跨周、L1C 动态、无有效电文和 Skydel。逐组核对串行、并行的 `frames.csv`、`observations.csv` 与 `epochs.csv`，42 个文件均与 0.8.7 相同。

### 候选构建与校验值

[手动工作流](https://github.com/Sereinme/GNSScope/actions/runs/52197692731)仅生成测试归档。[第 1 轮的 macOS arm64 任务](https://github.com/Sereinme/GNSScope/actions/runs/52197692731/job/161412013121)通过编译、接收机、工作台和在线更新检查，在 `hdiutil create` 时报告 `Resource busy`，未生成该平台的候选包。同一提交在本机隔离目录中创建、校验和只读挂载 DMG 成功，签名和 11 个启动场景通过。

### 预设、升级与回退

先退出应用，按[备份与回退步骤](../../../GUIDE.zh-CN.md#备份与回退)复制任务库、SQLite 附属文件以及 L5 的事件和历元两套归档。升级前后的备份分别保存。回退时用旧版打开升级前备份的副本。

0.8.7 和本地 0.8.8 在独立副本中完成 23 次预设检查启动。17 项读写对照通过。0.8.8 将版本 12 的 B1I 与 L1C 预设按原接收机默认值读入并保存为版本 17。0.8.7 对两个版本 17、手动参考周版本 18、录制日期版本 19 均提示版本不受支持。L2C 与 L5 的 6 份质量、跟踪和输入预设可双向交换。自动识别预设不携带特定录制的锁定时间。

## 未覆盖项

- [#11](https://github.com/Sereinme/GNSScope/issues/11) 缺少 2023 年 6 月 LabSat 实录，未运行对应的捕获、跟踪、定位和性能四项测试。
- [#33](https://github.com/Sereinme/GNSScope/issues/33) 仍需有独立真值的健康 L5 天空录制。[#331](https://github.com/Sereinme/GNSScope/issues/331) 仍需有有效 CNAV-2 和定位真值的 L1C 天空录制。[#99](https://github.com/Sereinme/GNSScope/issues/99) 跟踪跨闰秒 IQ 的端到端验证。
- [#85](https://github.com/Sereinme/GNSScope/issues/85)、[#86](https://github.com/Sereinme/GNSScope/issues/86)、[#87](https://github.com/Sereinme/GNSScope/issues/87) 分别跟踪中文输入法、系统文件对话框与拖放、实体显示器缩放。离屏渲染和脚本动作未覆盖这些实机操作。
- 观测文件配合 NAV/RNX 文件独立定位和相应界面由 [#283](https://github.com/Sereinme/GNSScope/issues/283)、[#284](https://github.com/Sereinme/GNSScope/issues/284) 在 0.9.x 跟进。当前版本不做联合定位。
