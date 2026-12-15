# GNSScope

[English](README.md) · **简体中文** · [工作台使用指南](spikes/rune/README.md) · [接收机验证报告](docs/receiver-readiness-audit.md)

GNSScope 是用 Rust 编写的 **GPS L1 C/A 离线软件接收机**。在 Rune 桌面工作台中，你可以打开一段 IQ 录制文件，跟踪一颗卫星从捕获、锁定到导航电文解码的过程，查看某个时刻的定位结果，也可以对比不同接收机参数下的两次运行。

[下载 GNSScope](https://github.com/Sereinme/GNSScope/releases/latest) · [观看 14 秒实录回放](docs/screenshots/tracking-replay-zh.mp4) · [v0.5.0 更新说明](docs/releases/v0.5.0.md)

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/workbench-light-zh.png">
  <img src="docs/screenshots/workbench-overview-zh.png" alt="GNSScope 回放 LabSat 4 实采数据，展示第 46.999 秒的九条载噪比曲线、锁定通道表、相关器和即时支路 IQ">
</picture>

*这段 GPS L1 C/A 信号由 LabSat 4 以 10.230 Msps 采集。第 46.999 秒，接收机首次定位，9 颗锁定卫星全部参与解算。* [深色主题](docs/screenshots/workbench-overview-zh.png) · [浅色主题](docs/screenshots/workbench-light-zh.png)

## 启动工作台

可以直接下载 [macOS、Windows 或 Linux 发行包](https://github.com/Sereinme/GNSScope/releases/latest)。[Rune 工作台](spikes/rune/Cargo.toml)是仓库中唯一的桌面应用。如需从源码运行，请先安装稳定版 Rust 和 Git，macOS 还需要 Xcode Command Line Tools。在仓库根目录运行以下命令。

```sh
cargo run --release --locked
```

如果希望在 macOS 上双击启动，可用[打包脚本](scripts/package-rune-macos.sh)生成 `.app`。本地应用使用 ad-hoc 签名，未经 Apple 公证。

```sh
./scripts/package-rune-macos.sh
open 'artifacts/GNSScope Workbench.app'
```

**切换中文**时，点击右上角齿轮或按 `⌘,`，在 **Language** 中选择 **简体中文**。界面立即切换，设置会自动保存。

执行 `cargo build --release --locked` 会生成 `target/release/gnsscope`，Windows 下为 `gnsscope.exe`。使用 `./scripts/package-macos-release.sh` 可生成 macOS 磁盘映像。

### 没有 IQ 文件也能体验回放

首次打开空运行库时，工作台会展示一段标有**模拟数据**的 12 秒八星示例。以后可通过 **命令 → 打开模拟接收机示例** 再次查看。预览不会写入历史记录。

1. 在**总览**中选中 G16，观察天空图、载噪比曲线和卫星表如何联动。
2. 点击左侧**关键事件**中的**失锁**，时间轴跳到 **5.2 秒**。G16 从天空图中消失，载噪比曲线出现缺口，跟踪星数从 8 降为 7。
3. 点击**重捕成功**跳到 **6.4 秒**，切换到**跟踪**页，检查 G16 此时的通道状态。
4. 双击图表下方的 G16 数值图例，单独查看它的曲线。点 **A**，再点击缺口左端的 **5.1 秒**。点 **B**，再点击右端的 **6.4 秒**。双击图表可以展开大图，按 Esc 返回。

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/tracking-ab-light-zh.png">
  <img src="docs/screenshots/tracking-ab-zh.png" alt="内置模拟示例中，G16 的载噪比曲线在 5.1 秒和 6.4 秒之间断开，A、B 测量结果包含两条有效快照">
</picture>

*为什么 Δt 是 1.3 秒？* 失锁事件出现在 5.2 秒，最后一条有效读数在 5.1 秒。到 6.4 秒重新锁定时，两个事件相隔 1.2 秒，两条有效读数相隔 1.3 秒。区间均值只计算这两条读数。

点击标题栏的四角图标进入专注布局，再点一次即可恢复两侧面板和原来的宽度。更多操作见[图表与布局说明](spikes/rune/README.md)。

如果想让接收机实际处理一段信号，可选**单星示例**生成 PRN 1 的合成 IQ。**零输入**可用于检查接收机在静默输入下的行为。

### 分析自己的录制文件

鼠标悬停在工具栏图标上，可以查看操作名称和可用的快捷键。分析页签始终显示名称。

1. 在**运行记录**旁点击带加号的文档图标新建草稿，再点**接收机配置**中的文件夹图标选择 IQ 文件。也可以直接把文件拖进窗口。
2. 核对交错 IQ 编码、采样率、中频偏移和分析时长。支持有符号 `Int8` 和小端 `Int16`。新建录制草稿默认采用 4 Msps、`Int16 LE`、120 秒和全部 GPS PRN。当前工作台从文件开头读取，最长分析 180 秒。
3. 确认捕获搜索范围、跟踪环路和导航数据策略，点击**开始分析**。工作台支持读取匹配的 LabSat INI 文件，按需启用 RINEX 导航数据回退。
4. 点击标题栏的下载图标（**导出 CSV**），按历元和卫星保存观测快照。缺测字段留空。`elapsed_ms` 表示快照相对文件起点的时间，`pvt_age_ms` 表示当前显示的定位解时龄。

分析任务可以暂停、继续或加入队列，接收机参数可以保存为 JSON 模板。已完成的运行记录只读。需要改参数重跑时，选择**复制到草稿**，原始结果会保留。

## 实录回放 · G16 为什么暂时从表里消失了？

![实测回放中，G16 在 59.999 秒进入可疑状态，下一条快照恢复锁定。打开原始通道表后，试跟踪数据仍不会进入曲线。](docs/screenshots/tracking-replay-zh.gif)

在 **59.999 秒**的快照里，接收机将 G16 标为「可疑」。它的历史曲线仍在，当前读数留空，锁定星数降到 8。到下一条快照 **60.123 秒**，G16 恢复锁定，表里又有 9 颗星。

试跟踪时也能算出载噪比和多普勒。工作台按每条快照的锁定状态绘图，只有确认锁定的样本才计入平均载噪比。要检查反复重捕的通道，在**跟踪**页点击通道表右上角的**显示原始通道**图标。这段实录可以展开查看全部 32 个通道，曲线仍只显示确认锁定的样本。

[完整实录演示（MP4）](docs/screenshots/tracking-replay-zh.mp4)还展示了多普勒和 PLL 锁定度。画面使用匿名文件名，时间相对录制起点计算。原始录制文件不随仓库分发。

## 八个分析页面

| 页面 | 可以查看的内容 |
| --- | --- |
| 总览 | 天空图、局部东向/北向/天向轨迹、位置/速度/时间（PVT）、逐星载噪比 |
| 信号 | IQ 统计、幅度分布、削顶率和频谱 |
| 捕获 | 检测峰值、搜索门限、多普勒和码相位 |
| 跟踪 | 锁定状态、DLL 误差、PLL 锁定度、早/即/晚支路相关值和即时支路 IQ |
| 导航 | 位同步、子帧到达时刻与星历解码状态 |
| 观测量 | 逐星伪距、多普勒、载噪比和卫星几何信息 |
| 定位 | 相对位移、散点分布、伪距残差和卫星剔除情况 |
| 对比 | 原始解、Hatch 平滑解、卡尔曼候选解，以及两次运行的差异 |

跨运行对比时，先在**对比**页点击**设为参考**，再从**历史记录**打开另一次运行。工作台只比较相对各自文件起点经过时间完全相同的快照。若两个文件的 GPS 起始时刻不同，配对的快照也可能对应不同的绝对时间。

右上角的**设置**窗口可切换中英文、跟随系统外观或手动选择深浅主题，并提供五种强调色。还可控制时间轴事件标记及启动时是否恢复最近一次成功运行。右侧**接收机配置**面板（`⌘I`）用于修改信号处理参数。

## 接收机与源码结构

接收机以有界缓存单遍读取文件。基于 FFT 的并行码相位搜索（PCPS）完成捕获，DLL 和 Costas PLL 负责跟踪。接收机解码 GPS 导航电文并结合广播星历、伪距及多普勒观测量，计算加权最小二乘位置解、多普勒速度和平滑候选解。各通道可并行处理，结果按 PRN 顺序合并，PVT 历元按时间顺序推进。

| 目录 | 职责 |
| --- | --- |
| [spikes/rune](spikes/rune/) | Rune 工作台、分析队列、设置、SQLite 历史、回放及 CSV 导出 |
| [gnss-core](crates/gnss-core/) | 接收机核心、信号处理、观测量与 PVT |
| [gnss-data](crates/gnss-data/) | GPS L1 C/A PRN 码表 |

工作台将分析结果和偏好设置保存在 `rune-runs.sqlite3` 中。需要隔离实验记录时，可用 `GNSSCOPE_RUNE_LIBRARY` 指定独立的 SQLite 文件。

## 验证

在仓库根目录执行以下工作台检查。最后一条是 macOS 原生界面回归测试，需要 Python 3 和上文生成的 `.app`，测试会使用临时数据库。

```sh
cargo test --release --locked
cargo fmt -p gnsscope --check
cargo clippy --release --locked --all-targets -- -D warnings
python3 -B scripts/check-rune-workbench.py
```

以下命令检查工作台、接收机核心和 PRN 码表，单元测试无需外部实录。

```sh
cargo test --release --workspace --locked --lib --bins
cargo fmt --all --check
cargo clippy --release --workspace --locked --all-targets -- -D warnings
```

执行 `cargo test --release --workspace --locked` 可同时运行集成测试。其中 `bit_sync_analysis` 和 `doppler_verify` 需要 `data/2013_04_04_GNSS_SIGNAL_at_CTTC_SPAIN/2013_04_04_GNSS_SIGNAL_at_CTTC_SPAIN.dat`。

[接收机就绪审计](docs/receiver-readiness-audit.md)记录了 CTTC 和 LabSat 静态实录的验证结果。这些数据不随仓库分发。完整文件和性能回归需在本地 `data/` 下准备数据，并在 release 构建中显式选择被忽略的测试。模拟示例和界面检查无法验证实际定位精度。

## 能力边界与相关文档

- 当前接收机仅处理录制的 GPS L1 C/A 信号，尚未实现实时 SDR 输入、实时处理时限保证、多星座及多频点接收。
- 静态数据无法验证高动态性能。评估绝对定位精度需要测量级参考坐标或独立接收机。导航电文只提供截断的 GPS 周时，需要绝对周参考才能确定 UTC 日期。
- [项目路线图](docs/roadmap.md) · [领域术语表](CONTEXT.md) · [架构决策记录](docs/adr/) · [界面架构](docs/ui-architecture.md)
- [macOS 打包说明](docs/macos-packaging.md) · [发布流程](.github/workflows/release.yml) · [macOS、Windows 和 Linux 安装包及 SHA256SUMS 校验文件](https://github.com/Sereinme/GNSScope/releases)
