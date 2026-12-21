# GNSScope

[English](README.md) · **简体中文** · [工作台使用指南](crates/gnsscope/README.md) · [接收机验证报告](docs/receiver-readiness-audit.md)

GNSScope 是用 Rust 编写的 **GPS 离线软件接收机**。支持 L1 C/A、L2C 和 L5 分别自主定位，按录制时间对照三个频段，也支持实验对照和科研绘图导出。在 Rune 桌面工作台中，你可以打开一段录制文件，跟踪一颗卫星从捕获、锁定到导航电文解码的过程，查看某个时刻的定位结果，也可以对比不同接收机参数下的多次运行。

[下载 GNSScope 0.8.0](https://github.com/Sereinme/GNSScope/releases/tag/v0.8.0) · [18 秒模拟演示](docs/screenshots/v070/review-zh.gif) · [版本说明](docs/releases/v0.8.0.md)

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/v070/light-zh.png">
  <img src="docs/screenshots/v070/overview-zh.png" alt="模拟数据的天空图、载噪比和卫星表">
</picture>

本页所有画面均来自内置模拟示例。 [石墨深色](docs/screenshots/v070/overview-zh.png) · [浅色](docs/screenshots/v070/light-zh.png)

## 启动工作台

可以直接下载 [macOS、Windows 或 Linux 发行包](https://github.com/Sereinme/GNSScope/releases/latest)。[Rune 工作台](crates/gnsscope/Cargo.toml)是仓库中唯一的桌面应用。如需从源码运行，请先安装稳定版 Rust 和 Git，macOS 还需要 Xcode Command Line Tools。在仓库根目录运行以下命令。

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

Linux 的 DEB 包会安装桌面入口和 GNSScope 图标。如果从 `tar.gz` 安装到当前用户目录，请将解压后的 `bin/gnsscope` 放入 `~/.local/bin/`，把 `share/` 中的内容按原目录结构合并到 `~/.local/share/`，并确保桌面会话的 `PATH` 包含 `~/.local/bin`。Wayland 桌面通过 `io.gnsscope.desktop` 将运行窗口与图标关联。

### 没有 IQ 文件也能体验回放

首次打开空运行库时，工作台会展示一段标有**模拟数据**的 12 秒八星示例。以后可通过 **命令 → 打开模拟接收机示例** 再次查看。预览不会写入历史记录。

1. 在**总览**中选中 G16，观察天空图、载噪比曲线和卫星表如何联动。
2. 点击左侧**关键事件**中的**失锁**，时间轴跳到 **5.2 秒**。G16 从天空图中消失，载噪比曲线出现缺口，跟踪星数从 8 降为 7。
3. 点击**重捕成功**跳到 **6.4 秒**，切换到**跟踪**页，检查 G16 此时的通道状态。
4. 双击图表下方的 G16 数值图例，单独查看它的曲线。点 **A**，再点击缺口左端的 **5.1 秒**。点 **B**，再点击右端的 **6.4 秒**。双击图表可以展开大图，按 Esc 返回。

<picture>
  <img src="docs/screenshots/v070/single-zh.png" alt="G16 单星同步诊断中的四条环路曲线">
</picture>

*为什么 Δt 是 1.3 秒？* 失锁事件出现在 5.2 秒，最后一条有效读数在 5.1 秒。到 6.4 秒重新锁定时，两个事件相隔 1.2 秒，两条有效读数相隔 1.3 秒。区间均值只计算这两条读数。

点击标题栏的四角图标进入专注布局，再点一次即可恢复两侧面板和原来的宽度。更多操作见[图表与布局说明](crates/gnsscope/README.md)。

如果想让接收机实际处理一段信号，可选**单星示例**生成 PRN 1 的合成 IQ。**零输入**可用于检查接收机在静默输入下的行为。

### 分析自己的 L1 C/A 录制文件

鼠标悬停在工具栏图标上，可以查看操作名称和可用的快捷键。分析页签始终显示名称。

1. 在**运行记录**旁点击带加号的文档图标新建草稿，再点**接收机配置**中的文件夹图标选择录制文件。也可以直接把文件拖进窗口。
2. 在**采样布局**中，交错数据选 **I/Q**，单路实采样选**仅 I 路**。编码支持有符号 `Int8` 和小端有符号 `Int16 LE`。按录制参数填写采样率和中频偏移。每对 I/Q 或每个单路实数都算一个采样点。
3. **分析时长**以毫秒为单位，输入正整数。分析 5 分钟可填 `300000`。从文件开头开始，达到设定时长或文件末尾时停止。默认配置为交错 `Int16 LE`、4 Msps、120 秒和全部 GPS PRN。
4. 确认录制文件检查结果、捕获搜索范围、跟踪环路和导航数据策略，点击**开始分析**。工作台支持读取匹配的 LabSat INI 文件，按需启用 RINEX 导航数据回退。
5. 点击标题栏的下载图标（**导出 CSV**），按历元和卫星保存观测快照。缺测字段留空。`elapsed_ms` 表示快照相对文件起点的时间，`pvt_age_ms` 表示当前显示的定位解时龄。

GNSScope 为 GPS L1 C/A 提供**仅 I 路**选项，并支持超过 180 秒的分析时长。非零中频下，采样后的信号频带与镜像分开时，仅 I 路即可正常分析。请按录制参数填写中频（Hz）。工作台会提示多普勒搜索范围是否与镜像重叠。零中频或中频绝对值等于采样率的一半时，仅 I 路无法区分多普勒正负，可能影响跟踪和定位。L2C、L2C CM 和 L5 仍要求交错 `Int8` I/Q。独立单路实中频录制尚未验证。当前仅用交错 IQ 转换出的实中频数据检查了仅 I 路路径。

分析任务可以暂停、继续或加入队列，接收机参数可以保存为 JSON 模板。已完成的运行记录只读。需要改参数重跑时，选择**复制到草稿**，原始结果会保留。

### 检查 GPS L5 并对照三个频段

当前发布版为 [v0.8.0](docs/releases/v0.8.0.md)，上一版 [v0.7.0](docs/releases/v0.7.0.md) 仍可下载。

1. 新建运行，选择 **GPS-L5** 和非空的完整录制文件。输入须为 30.69 Msps、零中频、有符号 `Int8` 交错 I/Q，样本必须成对。接收机在整段录制中搜索 G01–G32。不要限定时长或单星，也不要启用 RINEX 辅助或指定初始位置。
2. 查看 Q5 导频锁定、I5 符号、CNAV 帧和 L5 健康状态。导出 CSV 后核对 `sample`、`elapsed_s`、`l5_healthy` 和 `range_status`。在 59.96 秒实录中，六颗卫星共 54 帧通过 CRC，但 12 条 MT10 的第 54 位均为 1，表示 L5 不健康，因此没有合格伪距和定位解。回放会显示无解原因：没有 Q5 跟踪、MT10 将全部跟踪信号排除在测距之外、等待 MT10、解未通过质量检查，或合格伪距不足 4 条。健康合成 IQ 已获得定位解。健康 L5 实录的定位精度仍待验证。截至 2026-12-21，[GPS.gov](https://www.gps.gov/new-civil-signals)将 L5 列为预运行信号，健康位设为不健康。详见[验证结果与边界](docs/roadmap.zh-CN.md#gps-l5-验证)。
3. 打开**实验对照**，选取已完成的 L1 C/A、L2C 和 L5 运行，用旗标设定基线，选择**录制时间**。应用共同区间后选择 G28 等卫星，对照 C/N₀。每个文件各自从零计时。含 L5 时禁用 GPS 时间对齐和跨运行位置配对。这批录制缺少共钟证据，无法用于联合定位。

**升级前备份。** 先退出应用，并关闭其他正在使用该数据库的程序。将数据库、仍存在的 WAL/SHM 文件和同目录下所有 `<数据库文件名>.l5-<id>/` 目录连同 `epochs/` 一起复制到独立备份目录。保持原文件名，并让同一次备份的伴随文件放在一起。单独复制 SQLite 会缺少 L5 详情。原始 IQ 另行保留在原位置。

**回退到旧版本。**

1. 退出新版本，并确认没有分析任务正在运行。
2. 暂存当前数据库和 L5 附属目录，不要删除。旧版本可能无法显示新增信号类型或元数据。
3. 将升级前备份按原文件名复制回来，包括其中的 WAL/SHM 文件和所有 `.l5-<id>/` 目录。
4. 用恢复后的数据库启动旧版本。若要在其他位置打开恢复副本，可将 `GNSSCOPE_RUNE_LIBRARY` 指向它。仅在 0.8.0 中完成的运行保留在暂存的当前库里，再次启动 0.8.0 即可查看。

读取或导出历史不会改写已完成记录。旧 V01 归档仍可读取，会核对结构、归属和一致性，但缺少内容校验和。没有独立副本时，等长中间记录的变化可能无法发现。需要带校验的记录时，请用原始 IQ 新建运行处理。详见[归档兼容性](docs/adr/0003-sqlite-processing-run-library.md)。

## 从一张图复查原始数据

在**信号**页打开瀑布图和峰值保持。悬停读出频率、采样时间和功率。切到**跟踪**页选择 G16，沿相关器曲线查看失锁前后的变化。用图旁的导出按钮保存 SVG、PDF、300 dpi PNG、原始区间 CSV 或 JSON 参数报告。[绘图和导出说明](crates/gnsscope/README.md#科研绘图与导出)列出了坐标、单位和缺测规则。

![模拟频谱和离散 FFT 瀑布图](docs/screenshots/v070/waterfall-zh.png)

## 从事件回到环路读数

![模拟演示中的频谱、瀑布图与相关器时序](docs/screenshots/v070/review-zh.gif)

试跟踪也可能产生载噪比和多普勒读数。曲线和均值只使用确认锁定的样本。打开跟踪页的原始通道表可以核对试跟踪状态。事件日志保留原始 `LOSS`，查看分类时请区分试跟踪失败、确认失锁和证据不足。

## 检查捕获峰

在内置示例中打开**捕获**页，选择 G16。放大主峰，把指针从峰顶移到旁边的频点，同时观察码相位切片和多普勒切片。切换到三维曲面后，拖动图形可以换个角度看主峰与旁瓣。示例中的功率来自模拟数据。

新分析会保存部分 PCPS 扫描的相关功率矩阵。回放旧记录时，原有的峰值和检测门限仍然可查。要查看旧录制的矩阵，需要用原始录制文件新建一次分析。详见[工作台指南](crates/gnsscope/README.md#检查捕获矩阵)。

![三维捕获曲面与联动切片](docs/screenshots/v060/peak-zh.png)

## 复盘一次失锁

在内置示例里打开事件日志，筛选 `LOSS`，点 G16 在 5.200 秒那行的**诊断失锁**图标。上一帧确认锁定在 5.100 秒，首次确认恢复在 6.400 秒。点**对照另一颗卫星**并选 G31，就能在同一时间窗里并排查看两颗星的环路。仅有 `REACQ` 搜索记录时，仍需查看后续快照是否确认锁定。

![G16 与 G31 同窗复盘](docs/screenshots/v060/duo-zh.png)

打开已完成的解算任务，在时间轴点**实验标注**和加号，可以记下当时的快照，并按需关联卫星。重启后点标注正文就能跳回去。按 `⌘K`（Windows 和 Linux 用 `Ctrl+K`）搜索**工作区预设**，可以把当前布局命名保存。应用预设时，当前任务和回放时刻保持不变。详见[科研复盘指南](crates/gnsscope/README.md#科研复盘)。

[实验标注](docs/screenshots/v060/annotation-zh.png) · [工作区预设](docs/screenshots/v060/preset-zh.png)

## 八个分析页面

| 页面 | 可以查看的内容 |
| --- | --- |
| 总览 | 天空图、局部东向/北向/天向轨迹、位置/速度/时间（PVT）、逐星载噪比 |
| 信号 | 输入统计、幅度分布、削顶率和频谱 |
| 捕获 | 检测峰值、搜索门限、多普勒和码相位 |
| 跟踪 | 锁定状态、DLL 误差、PLL 锁定度、早/即/晚支路相关值和即时支路 IQ |
| 导航 | 位同步、子帧到达时刻与星历解码状态 |
| 观测量 | 逐星伪距、多普勒、载噪比和卫星几何信息 |
| 定位 | 相对位移、散点分布、伪距残差和卫星剔除情况 |
| 对比 | 原始解、Hatch 平滑解、卡尔曼候选解，以及两次运行的差异 |

要检查两次运行在某个时刻的差异，先在**对比**页点击**设为参考**，再从**历史记录**打开另一次运行。这个页面配对的是距各自文件起点相同时间的快照，两个时刻的 GPS 时间可能不同。

可以在运行侧栏按项目整理录制，给各次运行命名、记备注或加收藏。打开多条已完成的记录后，用运行标签来回切换，每次运行分别保留视图和游标。要检查一段时间内多组参数对定位的影响，见[项目与实验对照](crates/gnsscope/README.md#项目与实验对照)。

### 分屏、导航与恢复

点击标题栏的**分屏分析**，或按 `⌘\`（Windows/Linux 为 `Ctrl+\`）。可以在左侧打开**跟踪**并选择 G31，进入单星跟踪，再在右侧打开**观测量**并选择 G16。两侧各自保留选星，共用当前解算任务和回放历元。点击面板标题切换活动侧，页签、命令和检查器随之切换。分析区宽度小于 1000 pt 时，用顶部的左右面板切换按钮。点击一侧的 `×` 关闭该侧，也可用同一个分屏快捷键关闭另一侧。

标题栏的**后退／前进**按钮和 `⌘[`／`⌘]`（Windows/Linux 为 `Ctrl+[`／`Ctrl+]`）可恢复之前的页面、选星、历元与分屏状态。打开另一条解算任务记录会建立新的导航历史。右键可打开分析页签、卫星项和事件项的操作菜单，在另一侧打开页面或单星跟踪，也可跳转到事件快照。用 `Esc` 或点击菜单外部关闭，菜单内可用方向键和 `Enter` 操作。

启用**设置 → 启动时恢复**后，工作台恢复上次查看的已完成解算任务、回放历元和两侧页面与选星，回放从暂停状态开始。工作区偏好缺失或记录不可用时，会打开最近可用的已完成解算任务或内置示例。右上角的**设置**还可切换中英文、石墨或经典蓝外观、深浅主题、强调色和时间轴事件标记。右侧**接收机配置**面板（`⌘I`）用于修改信号处理参数。

## 接收机与源码结构

接收机以有界缓存单遍读取文件。基于 FFT 的并行码相位搜索（PCPS）完成捕获，DLL 和 Costas PLL 负责跟踪。接收机解码 GPS 导航电文并结合广播星历、伪距及多普勒观测量，计算加权最小二乘位置解、多普勒速度和平滑候选解。各通道可并行处理，结果按 PRN 顺序合并，PVT 历元按时间顺序推进。

| 目录 | 职责 |
| --- | --- |
| [crates/gnsscope](crates/gnsscope/) | Rune 工作台、分析队列、设置、SQLite 历史、回放及 CSV 导出 |
| [gnss-core](crates/gnss-core/) | 接收机核心、信号处理、观测量与 PVT |
| [gnss-data](crates/gnss-data/) | GPS L1 C/A PRN 码表 |

工作台将分析结果和偏好设置保存在 `rune-runs.sqlite3` 中。需要隔离实验记录时，可用 `GNSSCOPE_RUNE_LIBRARY` 指定独立的 SQLite 文件。

升级前请先退出应用并备份运行库所在目录，包括可能存在的 WAL 文件和所有 L5 附属目录（`<数据库>.l5-<id>/` 及其 `epochs/`）。历史记录页可查看每次运行的快照字节数和库文件合计。旧记录不会自动补捕获矩阵。旧 V01 L5 归档只核对结构、归属和一致性，不核对内容校验和。需要带 V02 校验的记录时，请用原始 IQ 重新处理。回退时先退出新版本，暂存当前库，恢复升级前备份，再用它启动旧版本。Windows 发行包未使用发布者证书签名。Linux 中文环境建议安装 Noto Sans CJK。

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

[接收机就绪审计](docs/receiver-readiness-audit.md)记录了 CTTC 和 LabSat 静态实录的验证结果。这些数据不随仓库分发。完整文件和性能回归需在本地 `data/` 下准备数据，并在 release 构建中显式选择被忽略的测试。模拟示例和界面检查无法验证实际定位精度。L5 验证使用健康合成 IQ 和 59.962557 秒 LabSat 4 不健康负例实录，检查方法与边界见[GPS L5 验证](docs/roadmap.zh-CN.md#gps-l5-验证)。

### 对照 GPS L2C 定位真值

[真值评估工具](scripts/l2c_accuracy.py)可读取 Rune 0.7.0 的 GPS-L2C 导出或核心示例的历元 CSV。准备独立、同步的天线轨迹，表头为 `gps_week,gps_sow,x_m,y_m,z_m`。使用完整 GPS 周、周内秒和 WGS84 ECEF 米坐标，按时间严格递增排列。使用装有 NumPy 的 Python 3.12，在项目根目录运行以下命令，输出目录需为新目录。

```bash
python3 -B scripts/l2c_accuracy.py --truth-only --epochs l2c.csv \
  --truth truth.csv --max-gap-s 1 --out target/l2c-truth-01
```

工具按定位结果的 GPS 时间匹配，在不超过 1 秒的真值间隔内线性插值，不外推。`truth.csv` 给出逐历元匹配状态和解算值减真值的误差，`summary.json` 汇总 ENU、水平和三维误差，并分别按全部历元和有效解统计覆盖率。真值仅供事后评估。

## 能力边界与相关文档

- 默认配置用于 GPS L1 C/A 离线定位。在 **New Run → GPS-L2C** 选择单频自主定位。输入为 10.23 Msps、零中频、有符号 Int8 交错 I/Q 整段录制。[L2C 接收机](crates/gnss-core/src/l2c.rs)从 CNAV 获取时间、星历与钟差，至少需要 4 颗可用卫星。[GPS L2C CM 单星预览](crates/gnss-core/examples/l2cm_preview.rs)仅供诊断。
- 在 **New Run → GPS-L5** 选择单频自主定位。输入为非空、完整的 30.69 Msps、零中频、有符号 Int8 交错 I/Q 录制，使用全部 PRN 和整段时长。[L5 接收机](crates/gnss-core/src/l5.rs)使用 Q5 导频测距和 I5 CNAV。单颗卫星在 MT10 第 54 位为 0（健康）、星历有效、已应用 Q5 信号间校正且跟踪质量足够时，生成合格伪距。位置解至少需要四颗独立卫星各有一条合格观测。当前 LabSat 4 L5 实录中所有跟踪信号均不健康，因此没有定位解。健康合成 IQ 已获得定位解，但健康实录的定位精度仍待验证。
- GPS L1 C/A 的**采样布局**可选交错 **I/Q** 或**仅 I 路**，编码均有符号 Int8 或小端 Int16 LE。零中频或中频绝对值等于采样率的一半时，仅 I 路的多普勒正负存在歧义。L2C、L2C CM 和 L5 要求交错 `Int8` I/Q。
- L1、L2C 和 L5 分开运行。尚未实现双频联合定位、实时 SDR 输入或实时处理时限保证。按录制时间跨频段对照不能证明共钟。
- 静态数据无法验证高动态性能。评估绝对定位精度需要测量级参考坐标或独立接收机。导航电文只提供截断的 GPS 周时，需要绝对周参考才能确定 UTC 日期。
- [项目路线图](docs/roadmap.zh-CN.md) · [领域术语表](CONTEXT.md) · [架构决策记录](docs/adr/) · [界面架构](docs/ui-architecture.md)
- [macOS 打包说明](docs/macos-packaging.md) · [发布流程](.github/workflows/release.yml) · [macOS、Windows 和 Linux 安装包及 SHA256SUMS 校验文件](https://github.com/Sereinme/GNSScope/releases)
