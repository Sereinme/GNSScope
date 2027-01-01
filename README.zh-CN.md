# GNSScope Blood

[构建与操作指南](blood/README.zh-CN.md) · [架构设计](docs/adr/0007-blood-workbench.md) · [数值验证与性能实测](docs/blood/validation.zh-CN.md) · [English](README.md)

GNSScope 在本机处理 GPS 和北斗录制。选中一颗卫星，可以从捕获峰一直查到跟踪环路、导航电文、合格伪距和最终参与定位的观测量。

`rewrite/blood` 分支使用 [Blood 0.0.28](https://github.com/anomalyco/blood/releases/tag/v0.0.28) 构建 **0.8.9-blood.2**。接收机、任务库、实验分析和原生桌面在同一程序中运行。[Rust 与 Rune 稳定分支](https://github.com/Sereinme/GNSScope/tree/main)、[正式版下载](https://github.com/Sereinme/GNSScope/releases/latest)和[稳定版手册](GUIDE.zh-CN.md)保留原入口。

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/blood/images/overview-zh-light.png">
  <img src="docs/blood/images/overview-zh-dark.png" width="100%" alt="八星仿真的第 4 秒。载噪比曲线、天空图、卫星表和检查器联动选中 G16，8 条伪距合格，7 颗卫星参与定位。">
</picture>

## 不用录制文件，先看一次失锁

安装[对应平台的构建环境](blood/README.zh-CN.md#构建)，从仓库根目录执行以下命令。Windows 上的输出和启动文件名使用 `gnsscope-blood.exe`。

```sh
mkdir -p target
cd blood
blood pkg fetch
blood build gnsscope.main --release --opt 3 --frozen --all-errors -o ../target/gnsscope-blood
cd ..
target/gnsscope-blood --ui target/preview.sqlite3
```

空库会打开一段 12 秒的八星仿真，游标停在 **4.000 秒**，默认选中 **G16**。「总览」并排显示天空图、水平轨迹和当前定位解。卫星表把每颗卫星的载噪比历史与游标时刻的读数放在同一行。G03 的伪距合格，实际参与定位的是另外 7 颗卫星。

切到「捕获」，游标仍在 4.000 秒，可以看到 G16 在 **0.998 秒**的搜索峰。在「关键事件」点击 **5.200 秒**的「G16 确认失锁」，通过「对照另一颗卫星…」选择 G03。G16 的曲线中断了 **1.200 秒**。跳到 **6.400 秒**的「恢复锁定」，再到「捕获」查看 **6.398 秒**的重捕结果。演示预设了失锁时段，程序根据仿真数据计算捕获矩阵、频谱和候选定位解。点击检查器里的「保存演示任务」后，就能添加注释和导出结果。

| [跟踪时的失锁缺口](blood/README.zh-CN.md#复查任务) | [恢复前的捕获峰](blood/README.zh-CN.md#复查任务) |
| --- | --- |
| <picture><source media="(prefers-color-scheme: light)" srcset="docs/blood/images/loss-zh-light.png"><img src="docs/blood/images/loss-zh-dark.png" alt="G16 失锁时，载噪比、多普勒和环路曲线同时中断，另一侧 G03 的读数保持连续。"></picture> | <picture><source media="(prefers-color-scheme: light)" srcset="docs/blood/images/acquisition-zh-light.png"><img src="docs/blood/images/acquisition-zh-dark.png" alt="G16 捕获成功时的二维功率热图、三维曲面、码延迟和多普勒切片。"></picture> |

## 处理录制文件

点击「新建分析」，选择原始 IQ、实中频文件，或带同名 INI 的受支持单通道 LabSat 4 `.LS4`。开始前核对波形、采样率和中频符号。每次独立处理一种信号，当前范围限于离线录制和仿真，未接入实时 SDR 或联合定位。

| 信号 | 可复查的内容 | 本分支验证结果 |
| --- | --- | --- |
| GPS L1 C/A | LNAV 奇偶校验、参考周、可选 RINEX 和卫星剔除 | CTTC 无外部星历时定位 750 次，LabSat 4 实录定位 81 次 |
| GPS L1C | 数据与导频锁定、覆盖码、CNAV-2 和时间一致性 | 动态仿真得到 18 个六星解。G28 天空实录仅验证跟踪和覆盖码同步 |
| GPS L2C | CM 符号、CL 相位和 CNAV | LabSat 4 S4 实录定位 334 次，TEX-CUP 两路录制分别为 906、934 次 |
| GPS L5 | Q5 锁定、I5 电文、MT10 健康位、测距资格和实际入解 | 短实录在严格策略下无合格伪距。五分钟仿真得到 1,405 个定位解 |
| 北斗 B1I | D1 与 D2、BCH、北斗时和独立定位 | 上海、芬兰实录分别定位 99、184 次 |

L5 默认为 `strict`。`research` 和 `l1_reference` 两种策略仅供离线研究。健康 L5 天空长实录上的持续定位仍缺独立真值验证。[查看数值误差、适用范围和六组同输入性能对照](docs/blood/validation.zh-CN.md)。

## 回放与对照

八个分析页共用时间轴。两个窗格分别保留选星、图表设置和缩放范围。可以把检查器固定在一个历元，再跳转到其他事件，也能在后台处理下一段录制时查看历史。两次运行可以按文件时间逐帧对照，[多任务实验](blood/README.zh-CN.md#对照与导出)最多选择八条记录，支持导出矢量图、300 dpi PNG、原始序列和可复算的离线 HTML 报告。

Blood 使用独立的 `blood-runs.sqlite3`。**备份时请同时保留数据库和同目录下配套的 `.run-` 文件夹。** 从已关闭的 Rune 库[导入历史](blood/README.zh-CN.md#历史与备份)会创建独立副本。重新分析会生成一条新记录。
