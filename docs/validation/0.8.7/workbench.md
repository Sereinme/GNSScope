# 0.8.7 · 北斗 B1I 与 GPS L1C 工作台验收

## 复验方法

在 macOS 上准备 Python 3.11 或更新版、NumPy、SciPy 和 Pillow。按[北斗接收机](b1i.md)和 [L1C 接收机](l1c.md)的说明放置原始录制、广播星历和独立参考文件。接收机只读取 IQ。广播星历文件用于生成仿真信号和独立核对。

```sh
cargo build --release --locked -p gnsscope
cargo build --release --locked -p gnss-core --example b1i_pvt --example l1c_pvt
python3 -B scripts/qa.py --plan l1c-motion b1i-sjtu b1i-rollover l1c-no-nav component-ui
python3 -B scripts/qa.py l1c-motion b1i-sjtu b1i-rollover l1c-no-nav component-ui
python3 -B scripts/qa.py --plan b1i-fgi-full b1i-fgi-ui
python3 -B scripts/qa.py b1i-fgi-full b1i-fgi-ui
python3 -B scripts/qa.py --plan l1c-skydel l1c-skydel-ui
python3 -B scripts/qa.py l1c-skydel l1c-skydel-ui
```

可用 `python3 -B scripts/qa.py component-ui --component-results DIR` 复用上述四项核心验收的同一份输出目录。保留其中的 IQ、子报告和 `parallel/` 下三份 CSV。脚本检查各项通过状态和输入摘要，分别启动工作台，在新的私有库中输入参数并执行接收机，再从完成记录导出。原始 LabSat L1 录制和 INI 仍须可用。

芬兰实录单独运行。已有全段结果时，可用 `python3 -B scripts/qa.py b1i-fgi-ui --component-results DIR`，其中 `DIR` 是 `b1i-fgi-full/` 的父目录。仅有两秒负例的目录无法复用。此项不依赖 LabSat 录制。

[FGI Skydel 外部仿真](skydel.md#数据与复验)使用同一套三份原文件。已有完整接收机报告时，可用 `python3 -B scripts/qa.py l1c-skydel-ui --component-results DIR`，其中 `DIR` 是 `l1c-skydel/` 的父目录。工作台仅需原始 IQ。脚本先核实 IQ 和三份核心 CSV 的摘要，再按保存的 PRN 顺序逐星核对。

## 桌面与核心逐行核对

本地 macOS 27.3.1 arm64，工作台可执行文件 SHA-256 为 `8b17f4607ac3831ed71360306d5a7247de11272689d81f9de4c492ce9b8eb4cf`。以下数据来自[原生窗口脚本](../../../scripts/check-component-workbench.py)。每一行对应一个历元中的一颗所选卫星，包含未锁定的卫星。每颗 GPS 卫星的两个分量共用一行。

| 输入 | 历元 | 逐星行 | 确认帧或子帧 | 定位历元 | 每行精确核对字段 |
| --- | ---: | ---: | ---: | ---: | ---: |
| L1C 八星动态仿真 | 115 | 920 | 8 | 18 | 59 |
| 上海 B1I 天空实录 | 300 | 3,000 | 502 | 99 | 62 |
| B1I 跨周仿真 | 160 | 1,280 | 40 | 66 | 62 |
| LabSat G28 同频实录 | 549 | 549 | 0 | 0 | 59 |
| 芬兰 B1I 天空实录 | 307 | 1,842 | 53 | 184 | 62 |
| FGI Skydel 十二星 L1C 仿真 | 600 | 7,200 | 72 | 0 | 59 |
| 合计 | 2,031 | 14,791 | 675 | 367 | — |

六组输入共启动工作台 30 次。按采样序号核对跟踪段、分量、L1CO、电文判决时刻、原始健康、测距资格、入解、坐标、钟差与速度等字段。时钟漂移核对有无，L1C 经纬高核对有无，ECEF 坐标逐值核对。界面最新电文只取当前数据跟踪段且判决已完成的帧。北斗 `frame_week` 仅来自 D1 子帧 1 或 D2 子帧 1 第 1 页。跨周仿真中 C13 广播第 607 周，保留原值并拒绝测距。G28 实录仅确认双分量跟踪和覆盖码同步，未生成 CNAV-2、时间、伪距或定位。

## 记录与交互

- `component-ui` 共 24 次原生启动，在 540 × 520 和 1568 × 900 两种尺寸下检查中英文读数、时间轴、选星、导出控件和可见像素。对同一份 L1 录制显式切换 L1 C/A 和 L1C。键盘选择 C06 或 G28 并跳至 10.4 s，跨记录切换和重启后分别恢复。
- `b1i-fgi-ui` 另启动三次。移走测试用 IQ 链接后，重启恢复 C11、BDT 第 421 周和末历元 61.374464 s。跳到 24.8 s 核对 C14 入解，48 s 核对 C07 重捕后等待时标、C13 不健康，二者均无伪距且未入解。在线和离线 CSV 逐字节相同，SHA-256 为 `51c527bb75febc61ca22840e381fa54b8517e2ee4fa15907fe1abce399cadd2e`。
- `l1c-skydel-ui` 另启动三次。移走 IQ 链接后，重启恢复 G04、120 s 末历元和 TOI 273。回看 23.4、23.6、23.8 s 时分别有 0、8、12 颗卫星解出电文。23.6 s 的 G04 仍等待 CNAV-2，同一历元的 G31 已有 TOI 268。到 23.8 s，G04 同时显示 `Healthy` 与 `Time mismatch`。接收时刻、定位时刻、发射时刻和伪距都为空，入解数始终为零。记录中的配置和快照未变。在线和离线 CSV 逐字节相同，SHA-256 为 `a0654e2dc574102f17d3677b8203231b0b7081074b97bf0b30e225cea4f3cc45`。
- 移走测试库专用的 IQ 符号链接目录，重启后拖至首末历元。L1C 动态仿真和上海北斗实录的离线导出分别与在线结果逐字节一致。复制到草稿并往返版本 12 预设，逐项核对接收机设置。每次启动前后复核既有记录的字段摘要。
- 暂停 L1C 后排入 B1I，取消前者，取消记录没有完成快照。后者仅处理 C06，发布于 200、400、600、627 ms。重跑创建另一条记录，CSV 完全一致。单元测试另覆盖不足 1 ms 的尾段、相同编号的不同星座、无信号、独立导频失锁与损坏快照。

## 兼容性与边界

- `source rust-workspace` 通过格式、Clippy、665 项 Rust 库和二进制测试（忽略 14 项）。工作区合计 740 项通过、60 项忽略，包含前述 Rust 测试。新增 [TEX-CUP 重捕检查](cnav.md#tex-cup-重捕与天线真值)后，Python 测试共 112 项通过，零跳过。另选 `receiver l1-dynamic ls4` 通过 CTTC 4 项、流式 8 次、动态 L1 C/A 1 项和三频配对输入 3 项。
- 从 0.8.6 正式可执行文件 `772a08cd30b1a1817785e8453b275b90ba45f9b9dcbd2b1ebf097140baed5f21` 升级两套隔离库。V01 保留 5 条记录、2 个队列项，V02 保留 1 条记录、1 个队列项。两库分别核对 6 个归档文件，重启恢复各自第 2 个历元，末历元分别为 300 和 10。`l5-faults` 通过 29 项检查，未跳过用例。

自动化覆盖 Rune 的输入事件和文件对话框替身。系统输入法、原生对话框、实际拖放及屏幕缩放仍按 #85–#87 在实体设备验收。上海 XML 和芬兰配套参数的坐标仅作距离参考。L1C 仿真精度不能用于推断天空实录精度。[有效 CNAV-2 天空录制](https://github.com/Sereinme/GNSScope/issues/331)、[2023 年 6 月录制](https://github.com/Sereinme/GNSScope/issues/11)和[健康 L5 天空实录及独立真值](https://github.com/Sereinme/GNSScope/issues/33)仍待补充。
