# GNSScope 0.8.7 · 候选版验收

[双语发行说明](../../releases/v0.8.7.md) · [版本跟踪 #308](https://github.com/Sereinme/GNSScope/issues/308) · [汇总 PR #316](https://github.com/Sereinme/GNSScope/pull/316) · [最终候选复验 #341](https://github.com/Sereinme/GNSScope/issues/341) · [正式发布 #342](https://github.com/Sereinme/GNSScope/issues/342) · [复验命令](../../qa.md) · [发布步骤](../../releases/README.md)

本页记录 `dev/0.8.7` 的候选包及源码复验。验收时的公开稳定版为 [0.8.6](https://github.com/Sereinme/GNSScope/releases/tag/v0.8.6)。候选包和正式包可能同名，请按对应构建分别校验。发行说明中的 0.8.7 标签和下载链接待正式发布后核验。

**最终候选版**包含 [#337](https://github.com/Sereinme/GNSScope/pull/337) 和 [#340](https://github.com/Sereinme/GNSScope/pull/340) 两轮跟踪修复。详见 [GPS L1 C/A 九星实录及界面截图](tracking.md)。[上一轮验收记录与校验值](https://github.com/Sereinme/GNSScope/blob/a193e6a8a4e1e057118d723ed25e89f204c7728f/docs/validation/0.8.7/README.md#候选构建与校验值)对应修复前的构建 [52015482024](https://github.com/Sereinme/GNSScope/actions/runs/52015482024/attempts/1)。

[信号与定位证据](#信号与定位证据) · [原有 GPS 信号](#三种原有-gps-信号) · [桌面与归档](#源码桌面与归档) · [候选包校验值](#候选构建与校验值) · [升级与回退](#预设升级与回退) · [未覆盖项](#未覆盖项)

**Candidate scope.** The workbench processes one signal family per run. BeiDou B1I produced fixes on two sky recordings. GPS L1C positioning was tested in a moving-receiver simulation. The available L1C sky recording established tracking and overlay synchronization only. The external Skydel simulation provided 72 independently checked frames, all with inconsistent broadcast timing. The receiver withheld all ranges on that input.

## 信号与定位证据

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

## 三种原有 GPS 信号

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

## 源码、桌面与归档

本地使用 macOS 27.3.1 arm64，工作台 SHA-256 为 `7973905a5a8e22be4a7ab59343ee3c7fa1db8960fcda0256cc35496f8bfecdb5`。最终候选包内程序 SHA-256 为 `f132ecd801619fc8d74a37770a509dbe77cd628014ded521a6c1b7c6bbd8b54f`。两者分别使用隔离库。本轮复核 `data/SHA256SUMS` 中的 401 个文件，共 110,529,036,237 字节。原始录制和历史库不随仓库分发。

- `source rust-workspace` 通过格式、Clippy 和 747 项 Rust 工作区测试，其中包括 672 项库与二进制测试。默认忽略 60 项，另行选跑通过 56 项，剩下四项缺少录制。Python 112 项通过，零跳过。官网另有三项单元测试通过。
- 本地构建和 arm64 候选包各通过 11 项启动及 708 个原生渲染场景。共核对 408,369 个元素和 206,982 个无障碍节点。528 张截图逐像素一致，另 180 张差异限于时间、测试路径及对应提示框。
- 候选包 16 组检查共核对 85 份接收机 CSV，全部与[修复前的候选包](https://github.com/Sereinme/GNSScope/actions/runs/52015482024/attempts/1)逐字节一致。13 个回放用例、4 个工作区用例及 36 个实验导出文件通过，五项表格导出共 11,544 行，含十幅图的实验报告可离线复算。
- Skydel 工作台与其他长录制并发运行时，首次等待记录完成超过 600 秒。减少并发后，保留相同时限和全部断言，整组用时 305 秒。处理和离线回放各导出 7,200 行，均与冻结源码一致。
- 30 分钟和 2 小时合成事件分别验证归档和长导出。两小时 CSV 流式与整份导出均为 53,641,147 字节，内容相同。长时间原始 IQ 验证另见 [#46](https://github.com/Sereinme/GNSScope/issues/46)。

## 候选构建与校验值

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

## 预设、升级与回退

将六个候选包的实际大小及摘要和[发行说明](../../releases/v0.8.7.md)送入 0.8.6 更新器的隔离测试。六种包均按平台、架构和安装方式选对，大小和 SHA-256 均通过校验。更新页在中英文、深浅主题和 490 × 400、548 × 608 两种尺寸下共八个场景，143 字符摘要完整显示，滚动前后操作按钮可用。在 macOS arm64 上用两份 DMG 交换测试安装，模拟启动失败后恢复 0.8.6，正常升级重启后保留 G16 和 `T + 4.100 s` 的游标。

手动工作流从 GitHub 和 gh-proxy 下载并验证了当时公开的 **0.8.6** arm64 DMG。本地另从 GitHub 下载 0.8.6 六个正式包和校验清单，均与原存档逐字节相同，六份来源验证均指向[原发布工作流](https://github.com/Sereinme/GNSScope/actions/runs/51987427100/attempts/1)。发布前核对了原有的 14 个标签、14 个发行版和 98 个资源。

0.8.7 的更新和官网预览使用本地候选包及模拟发行元数据。中英文共八页，参数手册各 77 行。浏览器中两种语言的八个工作台视图都可切换，切换下载线路时六个安装包和校验清单同步更换地址。核对了 15 版的显示顺序和六个包的校验值。没有部署这份预览。0.8.7 的公开下载及构建来源证明留待[正式发布时核验](../../qa.md#release-verification)。

0.8.6 和候选包相互载入 [L2C、L5 预设](cnav.md#新旧预设互读)，共 20 次隔离启动。分别用对方保存的版本 6 和 7 预设重跑完整录制，两版的对应 CSV 逐字节一致。0.8.6 对两频段的版本 8、13 预设均明确拒绝，未创建记录。

从 0.8.6 升级 V01 和 V02 两份解算任务库副本，分别保留 5 条和 1 条已完成记录、2 个和 1 个排队任务，各有 6 个归档文件。重启均恢复到第 2 个历元，回放至第 300 和第 10 个历元。写入测试包含 5 个基线和 24 个故障用例，每例均通过完整性检查。L5 默认时钟继续写 V02，非默认采样率或输出间隔使用 V03。

按[备份与回退](../../../GUIDE.zh-CN.md#备份与回退)执行升级演练。先结束处理与导出，退出程序，再复制 SQLite、附属文件及整套 L5 事件和历元归档。保留升级前后两份独立备份。回退 0.8.6 时打开旧备份的副本，恢复第 2/10 个历元（0.400 s）。重新打开新版备份后，默认时钟记录停在 0.600 s，非默认时钟记录停在 3.22000002 s。移走 IQ 后重新导出与在线结果逐字节一致。

## 未覆盖项

- [#11](https://github.com/Sereinme/GNSScope/issues/11) 缺 2023 年 6 月的 LabSat 录制，四项捕获、跟踪、定位和性能测试未运行。
- [#22](https://github.com/Sereinme/GNSScope/issues/22) 尚缺两份北斗录制的采集钟源。上海带宽与日期标注有冲突。现有 GPS 实中频检查使用转换或合成输入。
- [#331](https://github.com/Sereinme/GNSScope/issues/331) 仍需带有效 CNAV-2 的 L1C 天空 IQ、观测量和定位真值。[#33](https://github.com/Sereinme/GNSScope/issues/33) 仍需健康 L5 天空实录及独立真值。
- [实体设备检查](../../qa.md#device-checks)包括中文输入法、系统文件对话框、拖放、跨屏缩放，以及 Windows 的实体拖动、贴靠浮层和旧任务栏图标缓存。无代理网络下的匿名来源验证限流见 [#306](https://github.com/Sereinme/GNSScope/issues/306)。
- 单次解算任务处理一种信号系列。仅用观测量和星历文件定位及配套界面按 [#283](https://github.com/Sereinme/GNSScope/issues/283)、[#284](https://github.com/Sereinme/GNSScope/issues/284) 排在 0.9.x。CNAV 的外部导航辅助另见 [#323](https://github.com/Sereinme/GNSScope/issues/323)。
