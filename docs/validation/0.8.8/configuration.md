# 0.8.8 · 五种信号的配置与回放

[配置页布局 #350](https://github.com/Sereinme/GNSScope/issues/350) · [B1I 与 L1C 参数 #351](https://github.com/Sereinme/GNSScope/issues/351) · [中文对照图](configuration-zh.png) · [English comparison](configuration-en.png) · [参数范围](../../../GUIDE.zh-CN.md#检查北斗-b1i-与-gps-l1c)

在 macOS arm64 上用本地 release 构建和独立任务库验证。每列是一次新建分析，依次为 GPS L1 C/A、L1C、L2C、L5 和北斗 B1I。为显示完整配置，另用 1568 × 1820 的 Rune 渲染窗口，从每张截图裁出同样大小的滚动区域并排展示。

![五个信号共用的折叠分组、字段和开关，L2C 保留模式切换，L5 保留健康检查策略](configuration-zh.png)

## 布局与操作

在 540 × 520、1080 × 520 和 1568 × 900 下，分别用中文和英文执行[原生配置检查](../../../scripts/check-rune-workbench.py)。以 L1 C/A 为基准，比对信号选择器、输入区、折叠标题、文本框和开关的实际坐标。检查上下滚动、折叠、可访问名称、取值提示和文字裁切。信号名保留在选择器和无障碍分组中。分组内的字段按接收机能力显示。

- [L2C 模式与 L5 健康检查策略](https://github.com/Sereinme/GNSScope/issues/356)各有一个普通字重的标签，选择框与采样布局、编码右对齐。L2C 的「模式」旁保留多星定位与 CM 单星诊断两个选项。L5 使用单行下拉框，默认为严格策略，两种研究策略保留说明和警告。完成的记录显示运行时选项。
- 在 540、1079、1080 和 1568 pt 窗宽下额外核对中英文共 40 个选中状态。标签字重为 400，选择框随内容调整宽度，文字没有裁切。另检查下拉框打开时的焦点、方向键、确认、取消和关闭后的焦点恢复。
- B1I 和 L1C 各有 22 个可编辑数值或卫星列表字段、7 个开关，另可选择采样布局、编码和相关峰网格。录制元数据指定的格式、采样率和中频受文件约束。两者只使用广播星历。
- 从 0.8.7 的任务库副本离线打开四条已完成记录，导出的历元 CSV 与旧版逐字节一致，原记录字段保持不变。复制旧记录和加载相应版本 12 预设得到同样的接收机参数。新保存的 B1I 和 L1C 预设使用版本 17。

## 定位历元与 UTC

[周号来源 #358](https://github.com/Sereinme/GNSScope/issues/358) · [PVT 时间 #355](https://github.com/Sereinme/GNSScope/issues/355) · [GPS 周号 #116](https://github.com/Sereinme/GNSScope/issues/116) · [操作说明](../../../GUIDE.zh-CN.md#读取-gps-周和-utc) · [Week source](week-en.png) · [English comparison](pvt-en.png)

**配置 → L1 C/A → PVT → 周号来源**默认使用自动识别。下图依次显示下拉菜单、日历、选定日期后的参考周和手动输入。选择 `2026-07-01` 后预览 `2425`。这个数值仅用于判断广播周号属于哪个 1024 周周期。

![周号来源下拉菜单、选择日期、预览参考周和手动输入](week-zh.png)

在中英文界面检查右对齐、菜单焦点和日期错误提示。日期框拒绝 `2026-02-29`。日历可用方向键跨月，按 Enter 选中，按 Esc 取消。关闭后焦点回到日历按钮。系统日期只决定尚未填写日期且没有 INI 时间时日历打开的月份。

下图截取同一份 [LabSat 4 L1 C/A 录制](../0.8.7/inputs.md#天空实录)的最后一次定位。左侧未设置参考周，右侧在新任务中明确指定 `2435`。两次分析均从首个样本开始，独立处理 L1 C/A。

![同一定位历元，左侧显示广播周号 387 和需参考周，右侧显示完整周号 2435 和 UTC](pvt-zh.png)

LNAV 的周号只有 10 位。`2435` 与 `1411` 除以 1024 的余数均为 `387`，因此仅凭本段 L1 C/A 电文无法确定日期。测试人员从同组录制的独立 L2C、L5 电文核对了完整周 `2435`。原始 L1 C/A 的 INI 缺少明确 UTC 字段，`DATE=19/11/2021` 与信号不符。接收机忽略普通 `DATE`、`TIME`，也不使用其他信号的结果、系统时间或文件修改时间。

[实录对照脚本](../../../scripts/check-l1-clock.py)对同一份 IQ 完整处理五次。后两组用指向原始 IQ 的相对链接和独立测试 INI，保留原文件。

| 周号来源 | 输入 | 参考周 | 定位结果 |
| --- | --- | ---: | --- |
| 自动识别 | 原始 INI | — | `387 (10 位)`，需参考周 |
| 手动参考周 | `2435` | 2435 | 完整周 `2435`，显示 UTC |
| 指定录制日期 | 日历选择 `2026-07-01` | 2425 | 完整周 `2435`，显示 UTC |
| 自动识别 | `UTC_LOCK_TIME=2026-09-07 08:12:48` | 2435 | 完整周 `2435`，显示 UTC |
| 自动识别 | `UTC_LOCK_TIME=2026-09-14 08:12:48` | 2436 | 周号冲突，完整周和 UTC 均为空 |

每次处理 1,121,845,248 对样本，生成 1,346 个快照。其中 489 个快照带定位解，共 63 个不同的定位历元。逐快照核对样本索引和已选定位解，除周号、冲突标记和 UTC 外，所有字段相同。三组成功解出完整周的结果首末 UTC 均为 `2026-09-07 08:12:48.560` 和 `2026-09-07 08:13:50.560`。

重启后，总览、定位、导航和检查器显示一致。只读配置保留每个任务的来源。版本 18 预设恢复手动周，版本 19 恢复指定日期。自动识别预设不保存 INI 时间。复制带锁定时刻的任务，再选择原始 IQ 并载入该预设，参考周预览消失。每次启动均核对已有任务的所有存储字段。另在 [#357](https://github.com/Sereinme/GNSScope/pull/357) 的旧库副本中回放两条任务，原有的截断周和完整周读数均保留，旧版预设恢复 `2435`，两条任务的所有字段均未更改。

另在任务库副本中将参考周设为 `1923`，它与 `1411`、`2435` 都相差 512 周。重新分析后，总览显示「周号冲突」，切换到英文重启后显示 `Week conflict`。完整周和 UTC 均为空，仍有 63 次定位，489 个带定位解的快照中，周内秒、位置和钟差与未设置参考周时一致。

**RINEX 周号核对**使用 2013 年 CTTC 实录与 `brdc0940.13n`。关闭两项备用星历开关后，自动识别逐星核对 IODE、IODC、Toe、Toc、轨道和钟差参数，再将 `710` 展开为 `1734`。定位仍使用信号中解出的星历。对照组与自动识别组各有 1,329 个快照，其中 717 个带定位解，共 51 个不同历元。首末 UTC 为 `2013-04-04 06:23:57.031` 和 `2013-04-04 06:24:47.031`。除周号和 UTC 外，逐快照位置解一致。[接收机回归](../../../crates/gnss-core/tests/streaming_runner_real.rs)还比较了全部收敛历元的候选解、卫星和质量字段。

将原文件的 457 条星历按 RINEX 3.04 的列宽重排，再用同一份 IQ 验证，所有历元的 UTC 与 RINEX 2.10 相同。两份导航文件同时放在录制目录时，自动识别保留 `710`，不按文件顺序选择。只放一份匹配星历，再在同名 INI 中加入 `UTC=2032-11-18T06:23:57Z`，该时间比实际定位时间晚 1024 周，低 10 位仍一致。完整周号相互矛盾，全部 51 次定位均报告冲突并保留周内秒和位置。

| 验证输入 | 时间读数与边界 |
| --- | --- |
| [CTTC 实录](../../../crates/gnss-core/tests/streaming_runner_real.rs)与 [L1 C/A 动态仿真](../../../crates/gnss-core/tests/l1_dynamic_time.rs) | 匹配的 RINEX 星历给出完整 GPS 周 `1734` 和 UTC。无辅助动态仿真保留 `142`（10 位）及钟差校正后的周内秒。 |
| [L2C 实录](../../../scripts/check-l2c-pvt.py)与 [L5 回放](../../../scripts/check-l5-workbench.py) | 按解算 GPST 独立换算 UTC。L5 实录严格策略为 0 次定位，UTC 显示 `—`。两种离线研究策略各 167 次定位。健康信号动态仿真有 115 次定位。 |
| [B1I 与 L1C](../../../scripts/check-component-workbench.py) | 用已核对的系统时 CSV 复算末历元 UTC。芬兰和上海录制的 BDT 与 UTC 分别相差 2 和 4 秒。另核对 B1I 跨周仿真、L1C 动态仿真和无定位输入。 |
| [周号判定](../../../crates/gnss-core/src/pvt/continuous.rs)与[毫秒舍入](../../../crates/gnsscope/src/workbench/fix_time.rs) | 覆盖 1023 到 0 的翻转、钟差跨周、相差 512 周的歧义、RINEX 与 LNAV 或参考周冲突、2016 年末的 `23:59:60` 和旧快照。冲突时不输出绝对日期。 |

闰秒由[时间转换测试](../../../crates/gnss-core/src/pvt/time.rs)和显示测试覆盖。[跨闰秒的端到端 IQ 验证 #99](https://github.com/Sereinme/GNSScope/issues/99)仍未完成。

## 默认结果与参数生效检查

在相同输入、PRN 列表和搜索范围下，比较 0.8.7 存档与 0.8.8 的串行、并行结果。下列六组的 `frames.csv`、`observations.csv` 和 `epochs.csv` 均逐字节一致。

| 输入 | 定位历元数 | 核对内容 |
| --- | ---: | --- |
| [上海 B1I 实录](../0.8.7/b1i.md#上海实录) | 99 | D1、D2 和不同轨道类型 |
| [芬兰 B1I 实录](../0.8.7/b1i.md#芬兰实录) | 184 | 转换后的 6.5 Msps I/Q，53 个子帧，830 条伪距入解 |
| B1I 跨周仿真 | 66 | 时标跨周及冲突排除 |
| [L1C 动态仿真](../0.8.7/l1c.md) | 18 | 8 颗卫星，各分量独立跟踪，每星至多一条伪距 |
| LabSat 4 G28 天空实录 | 0 | 覆盖码同步，无有效 CNAV-2 电文 |
| [L1C Skydel 仿真](../0.8.7/skydel.md) | 0 | 命中全部 72 帧，时标冲突时无合格伪距 |

在[工作台回归](../../../scripts/check-component-workbench.py)中，分别选上海实录的 C06 和动态仿真的 G28，将分析时长设为 627 ms、定位间隔设为 140 ms。发布时刻为 140、280、420、560、627 ms。完整历元包含 61 点实测相关峰，重启后导出的 CSV 相同。只将跟踪载噪比下限调到 80 dB-Hz，两组均不再确认锁定或输出相关峰。对全段多星数据启用卡尔曼滤波，B1I 和 L1C 分别有 98 和 17 个历元的位置发生变化，伪距、入解卫星和定位覆盖保持一致。

另用[芬兰原始实中频文件](../0.8.7/b1i.md#复验入口)直接测试。选择 B1I、仅 I 路、Int8，采样率填 `26000` kSps，中频填 `6500000` Hz，PRN 填 `7,9,10,11,13,14`，其余保留默认值。全段 61.374464 秒输出 307 个历元、1842 行，确认 59 个子帧。24.8 秒首次定位，184 个历元共使用 920 条伪距。C13 未入解。串行、并行和重启回放导出的 CSV 逐字节一致。此输入按原采样率处理，与上表经低通滤波和四倍抽取的 I/Q 分开验收。参考坐标仅用于回归比较。

## 复验

按 [QA 指南](../../qa.md#fixtures)准备录制、参考文件、NumPy、SciPy 和 Pillow。先加 `--plan` 检查输入。长时间运行中保持可执行文件不变。

```sh
cargo build --release --locked -p gnsscope
cargo build --release --locked -p gnss-core --example component_iq --example b1i_pvt --example l1c_pvt --example l2c_pvt
cargo test --release --locked -p gnss-core --test component
python3 -B scripts/qa.py source rust-workspace desktop
GNSSCOPE_L1_DYNAMIC="$PWD/data/l1ca/motion" python3 -B scripts/qa.py receiver l1-dynamic ls4
python3 -B scripts/qa.py l1-clock history
python3 -B scripts/qa.py component-codes component-iq l1c-sky l1c-motion l1c-no-nav \
  b1i-sjtu b1i-rollover b1i-fgi-full l1c-skydel component-ui b1i-fgi-ui l1c-skydel-ui
python3 -B scripts/qa.py --healthy-iq data/l5/dynamic/File_L5.dat \
  --truth data/l5/dynamic/validation/truth.csv --reference data/reference/s1 \
  cnav-quality cnav-filters cnav-tuning l2c-full s4 l5 l5-healthy
```

以上检查覆盖本地接收机、工作台和导出。L1C 定位采用动态仿真。实机缩放、系统输入法及各平台发行包需要另行验证。
