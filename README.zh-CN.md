<p align="center">
  <img src="docs/screenshots/home/gnsscope.png" width="100%" alt="GNSScope">
</p>

<p align="center">
  <strong>Rust + Rune 构建的离线 GPS 与北斗软件接收机</strong><br>
  从 IQ 录制解算位置、速度和时间，逐星回放并核对每颗卫星的定位贡献。<br>
  <strong>109.66 秒实录，15.71 秒处理完成</strong> · LabSat 4 L1 C/A · Apple M5 Pro · 4 线程接收机核心
</p>

<p align="center">
  <a href="https://sereinme.github.io/GNSScope/zh/">项目主页</a> ·
  <a href="https://github.com/Sereinme/GNSScope/releases/latest"><strong>下载正式版</strong></a> ·
  <a href="#实录处理速度">性能实测</a> ·
  <a href="docs/screenshots/v080/review-zh.gif">18 秒演示</a> ·
  <a href="https://sereinme.github.io/GNSScope/zh/guide/">使用手册</a> ·
  <a href="https://sereinme.github.io/GNSScope/zh/changelog/">更新日志</a> ·
  <a href="README.md">English</a>
</p>

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/home/overview-zh-light.png">
  <img src="docs/screenshots/home/overview-zh-dark.png" width="100%" alt="内置模拟示例的第 4 秒。天空图、载噪比历史和检查器联动选中 G16，8 颗跟踪卫星中有 7 颗参与定位。">
</picture>

## 为什么用 GNSScope？

- **并行捕获与跟踪。** Rust 接收机用 Rayon 并行搜索多颗卫星，并行更新各通道的 DLL 和 PLL。大文件分块读取，一遍完成从捕获到定位的处理。通道结果按卫星编号合并，保证串并行处理顺序一致。
- **8 个页面，共用一条时间轴。** 在 L1 C/A 任务中切换[总览、信号、捕获、跟踪、导航、观测量、定位和对比](GUIDE.zh-CN.md#八个分析页面)，或分屏对照相关峰、伪距和定位残差。Rune 原生界面支持 macOS、Windows 和 Linux，后台解算时仍能回放历史记录。
- **一次对照最多 8 组实验。** 同一段 IQ 换参数重跑，保留每次的配置和结果。用独立真值评估误差，导出矢量图、原始 CSV 和[可复算的离线报告](GUIDE.zh-CN.md#复算离线实验报告)。

| [捕获 · 码相位与多普勒](GUIDE.zh-CN.md#检查捕获峰) | [跟踪 · 失锁与恢复](GUIDE.zh-CN.md#复盘一次失锁) |
| --- | --- |
| <picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/home/acquisition-zh-light.png"><img src="docs/screenshots/home/acquisition-zh-dark.png" alt="G16 模拟捕获的二维相关功率和主峰切片"></picture> | <picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/home/tracking-zh-light.png"><img src="docs/screenshots/home/tracking-zh-dark.png" alt="G16 失锁期间载噪比、多普勒和环路读数同时中断，底部显示导航子帧"></picture> |

## 实录处理速度

| GPS L1 C/A 实录 | 处理耗时 | 实时倍率 |
| --- | ---: | ---: |
| LabSat 4 · 109.66 秒，10.23 Msps，自主搜索 | **15.71 秒** | **7.0×** |
| CTTC · 100 秒，4 Msps，指定五星、粗略位置与 RINEX 星历 | **2.11 秒** | **47.3×** |

Apple M5 Pro，4 线程，接收机核心完整处理三次取中位数，不含界面绘制与写库。在同一轮 LabSat 4 对照中，并行捕获与跟踪将处理耗时从 64.54 秒缩短到 15.29 秒，**加速比为 4.2×**。[测试条件和复现方法](docs/validation/0.8.4/throughput.md)

## 没有录制文件也能试

[下载 GNSScope](https://github.com/Sereinme/GNSScope/releases/latest)，打开内置模拟示例。选中 **G16**，点击 **5.2 秒的「确认失锁」**，跟踪卫星数会从 8 颗降至 7 颗。再跳到 **6.4 秒的「恢复锁定」**，在[跟踪页查看这段缺口](GUIDE.zh-CN.md#没有-iq-文件也能体验回放)。

点击**新建分析**，拖入原始采样文件或 [LabSat 4 的 .LS4 录制](GUIDE.zh-CN.md#导入-labsat-4-录制)。每次独立处理一种信号，信号处理和结果存储均在本机完成。[0.8.8](docs/releases/v0.8.8.md) 统一了五种信号的配置布局，B1I 和 L1C 新增 Int16 LE 和单路实中频输入，可调整接收机参数。

在**总览**中查看定位时间。若 GPS L1 C/A 显示**需参考周**，选择 **PVT → 周号来源 → 指定录制日期**，填入大致日期后重新分析即可。[读取 GPS 周和 UTC](GUIDE.zh-CN.md#读取-gps-周和-utc)

| 信号 | 输入规格 | 分析内容 |
| --- | --- | --- |
| [GPS L1 C/A](GUIDE.zh-CN.md#分析自己的-l1-ca-录制文件) | Int8 或 Int16 LE，交错 I/Q 或单路实中频 | 从捕获到定位，逐星复盘失锁与恢复 |
| [GPS L1C](GUIDE.zh-CN.md#检查北斗-b1i-与-gps-l1c) | Int8 或 Int16 LE，交错 I/Q 或单路实中频，4092–40000 kSps | 跟踪 L1CD、L1CP，解码 CNAV-2，每颗卫星最多贡献一条伪距 |
| [GPS L2C](GUIDE.zh-CN.md#对照-gps-l2c-定位真值) | Int8 或 Int16 LE，交错 I/Q 或单路实中频，2500–32000 kSps | CM/CL 定位或独立的 CM 单星诊断 |
| [GPS L5](GUIDE.zh-CN.md#检查-gps-l5-并对照三个频段) | Int8 或 Int16 LE，交错 I/Q 或单路实中频，22000–80000 kSps | 跟踪 Q5、解码 I5，测距前检查信号健康状态 |
| [北斗 B1I](GUIDE.zh-CN.md#检查北斗-b1i-与-gps-l1c) | Int8 或 Int16 LE，交错 I/Q 或单路实中频，4092–40000 kSps | 解码 D1 和 D2，恢复北斗时并独立定位 |

GPS L1 C/A 与 L1C 同频，请按实际波形选择。[L2C 和 L5 定位](GUIDE.zh-CN.md#设置-l2c-和-l5-接收机参数)按整数 kSps 和带符号中频配置。独立的 CM 单星诊断仍要求 10.23 Msps、零中频 Int8 交错 I/Q。

[北斗天空实录](docs/validation/0.8.7/b1i.md)在上海和芬兰均得到定位解。[GPS L1C 定位](docs/validation/0.8.7/l1c.md)已通过仿真验证，G28 天空实录仅确认跟踪与覆盖码同步。

L5 默认严格检查健康位。[两种研究策略](docs/roadmap.zh-CN.md#gps-l5-验证)在同一段短实录上各得到 167 个定位解，健康天空长实录上的持续定位仍待验证。

## 从源码运行

安装稳定版 Rust 和 Git 后，在仓库根目录运行以下命令。

```sh
cargo run --release --locked
```

[安装说明](GUIDE.zh-CN.md#启动工作台) · [备份与回退](GUIDE.zh-CN.md#备份与回退) · [发行验证](docs/validation/0.8.8/README.md#public-release--正式发布) · [运行 QA](GUIDE.zh-CN.md#验证) · [接收机源码](crates/gnss-core/) · [路线图](docs/roadmap.zh-CN.md)
