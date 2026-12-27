# 0.8.8 开发版 · 五种信号的配置与回放

[配置页布局 #350](https://github.com/Sereinme/GNSScope/issues/350) · [B1I 与 L1C 参数 #351](https://github.com/Sereinme/GNSScope/issues/351) · [中文对照图](configuration-zh.png) · [English comparison](configuration-en.png) · [参数范围](../../../GUIDE.zh-CN.md#检查北斗-b1i-与-gps-l1c)

在 macOS arm64 上用本地 release 构建和独立任务库验证。每列是一次新建分析，依次为 GPS L1 C/A、L1C、L2C、L5 和北斗 B1I。为显示完整配置，另用 1568 × 1820 的 Rune 渲染窗口，从每张截图裁出同样大小的滚动区域并排展示。

![五个信号共用的折叠分组、字段和开关，L2C 保留模式切换，L5 保留健康检查策略](configuration-zh.png)

## 布局与操作

在 540 × 520、1080 × 520 和 1568 × 900 下，分别用中文和英文执行[原生配置检查](../../../scripts/check-rune-workbench.py)。以 L1 C/A 为基准，比对信号选择器、输入区、折叠标题、文本框和开关的实际坐标。检查上下滚动、折叠、可访问名称、取值提示和文字裁切。信号名保留在选择器和无障碍分组中。分组内的字段按接收机能力显示。

- [L2C 模式与 L5 健康检查策略](https://github.com/Sereinme/GNSScope/issues/353)的选择框与采样布局、编码的选择框右对齐，宽度随中英文选项调整。首尾按钮与底色边缘各留 2 像素。切换多星定位与 CM 单星诊断、切换三种健康策略后，分别核对按钮位置和选中状态。L5 默认为严格策略，两种研究策略保留独立说明和警告。
- B1I 和 L1C 各有 22 个可编辑数值或卫星列表字段、7 个开关，另可选择采样布局、编码和相关峰网格。录制元数据指定的格式、采样率和中频受文件约束。两者只使用广播星历。
- 从 0.8.7 的任务库副本离线打开四条已完成记录，导出的历元 CSV 与旧版逐字节一致，原记录字段保持不变。复制旧记录和加载相应版本 12 预设得到同样的接收机参数。新保存的 B1I 和 L1C 预设使用版本 17。

## 默认结果与参数生效检查

在相同输入、PRN 列表和搜索范围下，比较 0.8.7 存档与开发版的串行、并行结果。下列六组的 `frames.csv`、`observations.csv` 和 `epochs.csv` 均逐字节一致。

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
python3 -B scripts/qa.py source desktop
python3 -B scripts/qa.py component-codes component-iq l1c-sky l1c-motion l1c-no-nav \
  b1i-sjtu b1i-rollover b1i-fgi-full l1c-skydel component-ui b1i-fgi-ui l1c-skydel-ui
python3 -B scripts/qa.py --healthy-iq data/l5/dynamic/File_L5.dat \
  --truth data/l5/dynamic/validation/truth.csv --reference data/reference/s1 \
  cnav-quality cnav-filters cnav-tuning history l2c-full l5 l5-healthy
```

以上检查覆盖本地接收机、工作台和导出。L1C 定位采用动态仿真。实机缩放、系统输入法及各平台发行包需要另行验证。
