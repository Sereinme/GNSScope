# GNSScope

[English](README.md) · **简体中文** · [工作台使用指南](crates/gnsscope/README.md) · [接收机验证报告](docs/receiver-readiness-audit.md)

GNSScope 是用 Rust 编写的 **GPS 离线软件接收机**。可分别处理 L1 C/A、L2C 和 L5 录制，查看哪些卫星参与了定位，导出图表和原始观测量。

[下载 GNSScope 0.8.2](https://github.com/Sereinme/GNSScope/releases/tag/v0.8.2) · [18 秒模拟演示](docs/screenshots/v080/review-zh.gif) · [版本说明](docs/releases/v0.8.2.md#简体中文) · [备份与回退](#备份与回退)

**0.8.3 开发预览** · 点击左侧记录即可回到上次查看的位置。[项目管理](docs/validation/0.8.3/README.md#projects-in-the-filter-menu)已移到放大镜旁的筛选菜单。打开[命令面板](docs/validation/0.8.3/README.md#commands-and-new-analysis)可分屏、进入专注布局或跳到指定历元。[查看分析页面](docs/validation/0.8.3/README.md#analysis-and-replay) · [与 0.8.2 的同历元对照](docs/validation/0.8.3/README.md#one-current-run)。

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/v083/workflow/overview-zh-light.png">
  <img src="docs/screenshots/v083/workflow/overview-zh-dark.png" alt="GNSScope 0.8.3 开发版在 4.000 秒的天空图、定位结果、载噪比历史和卫星表，时间轴显示一次确认失锁和一次恢复锁定">
</picture>

| [GPS L5 · 已定位](#检查-gps-l5-并对照三个频段) | [GPS L5 · 观测量不足](#检查-gps-l5-并对照三个频段) |
| --- | --- |
| ![健康合成 IQ 在 19.200 秒首次定位，六颗卫星入解](docs/screenshots/v080/l5-timeline-zh.png) | ![合成 MT10 故障下六路 Q5 仍锁定，只有三条合格伪距](docs/screenshots/v080/l5-no-fix-zh.png) |
| 健康合成 IQ。游标停在 19.200 秒的首解，悬停预览 30.000 秒。 | 合成故障注入。45.000 秒时六路导频均锁定，只有三颗卫星可用于测距。 |
| **[L1 C/A · 仅 I 路中频提示](#分析自己的-l1-ca-录制文件)** | **[三频实验对照](#检查-gps-l5-并对照三个频段)** |
| ![仅 I 路配置草稿中的非零中频与镜像提示](docs/screenshots/v080/i-only-zh.png) | ![三次独立运行按各自录制起点对照](docs/screenshots/v080/comparison-zh.png) |
| 配置示例，未载入录制。采样率 4 Msps、中频 1.25 MHz，多普勒搜索范围与镜像分开。 | 三次独立运行按各自录制起点对照。未验证共钟，不做跨频联合解算。 |

图中的 L5 定位结果来自合成 IQ。现有天空实录只用于验证不健康信号的拒解行为。[验证范围](docs/roadmap.zh-CN.md#gps-l5-验证) · [截图与数据来源](docs/screenshots/v080/MANIFEST.md)

## 启动工作台

升级前请先[备份解算任务库](#备份与回退)。从 0.8.1 升级时，可打开**设置 → 关于 → 检查更新**。手动安装或从 0.8.0 及更早版本升级时，请下载 [0.8.2 官方发行包](https://github.com/Sereinme/GNSScope/releases/tag/v0.8.2)。

- **macOS**　Apple 芯片和 Intel 两个 DMG 均需 macOS 13.0 或更新版本。
- **Linux x86_64**　DEB 和 `tar.gz` 均需 glibc 2.35 或更新版本（Debian 和 Ubuntu 上为 `libc6 >= 2.35`）以及可用的 Vulkan 驱动。本次 CI 在 Ubuntu 22.04 上解包验证。
- **Windows x64**　安装版和便携 ZIP 均无发布者签名。

[Rune 工作台](crates/gnsscope/Cargo.toml)是仓库中唯一的桌面应用。如需从源码运行，请先安装稳定版 Rust 和 Git，macOS 还需要 Xcode Command Line Tools。在仓库根目录运行以下命令。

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

### 检查更新

在 **0.8.3 开发版**打开**设置 → 更新**。默认使用 **GitHub 直连**。直连不畅时，可选择 **gh-proxy** 后重新检查。`gh-proxy.com` 仅中转公开版本信息、安装包和来源证明。录制文件、路径和解算任务记录保留在本机。**设置 → 关于**仍可离线查看或复制版本、系统和架构。已发布的 0.8.1 和 0.8.2 沿用[关于页的更新流程](docs/validation/0.8.1/README.md#updates)。

新库默认关闭两个开关。单独开启**启动时检查更新**只会检查正式版。开启**自动下载并安装**会同时开启检查，下载对应平台的安装包，在本机校验 SHA-256 和官方发行工作流的来源证明。旧版的检查偏好不会授权自动安装。下载中可取消，验证后可选择**退出并安装**，或点**稍后更新**跳过本次退出安装。关闭启动检查也会关闭自动安装。

请先[备份解算任务库](#备份与回退)，暂停回放，完成队列、编辑和导出。正常退出时，若无待处理工作且保存成功，macOS 可写的应用副本会自动更新并重启。Windows 安装版和 Linux DEB 会打开系统安装程序，可能需要确认。便携 ZIP 和 tar.gz 需手动安装。详见[验证与恢复说明](docs/validation/0.8.3/README.md#stable-updates)。

### 没有 IQ 文件也能体验回放

首次打开空运行库时，工作台会展示一段标有**模拟数据**的 12 秒八星示例。以后可通过 **命令 → 打开模拟接收机示例** 再次查看。预览不会写入历史记录。

1. 在**总览**中选中 G16，观察天空图、载噪比曲线和卫星表如何联动。
2. 点击左侧**关键事件**中的**确认失锁**，时间轴跳到 **5.2 秒**。G16 从天空图中消失，载噪比曲线出现缺口，跟踪星数从 8 降为 7。
3. 点击**恢复锁定**跳到 **6.4 秒**，切到[跟踪](docs/screenshots/v083/analysis/tracking-zh.png)页。如果 G16 尚未选中，点击它的编号。点击**打开单星同步诊断**，查看[四条同步曲线和导航状态带](docs/screenshots/v083/analysis/single-zh.png)。
4. 返回多星跟踪。开发版中，单击 **G16 编号左侧的短线**可隐藏或显示曲线，双击可单独查看 G16，再次双击恢复全部。
5. [测量缺口](docs/screenshots/v083/analysis/measure-zh.png)时，点 **A**，再点缺口前最后一个有效点 **5.1 秒**。点 **B**，再点恢复后的第一个有效点 **6.4 秒**。双击图表可以展开大图，按 Esc 返回。

在 4.000 秒时选中 G16，点[检查器](docs/screenshots/v083/analysis/inspector-zh.png)顶部的图钉，再跳到失锁时刻。图表和状态栏跟随游标，右栏仍显示第 41 个快照的读数。再次点图钉即可查看失锁时的缺测项。宽窗时间轴会列出可见范围内确认失锁和恢复锁定的次数。悬停在标记上可查看详情，完整记录见事件日志。

*为什么 Δt 是 1.3 秒？* 失锁事件出现在 5.2 秒，最后一条有效读数在 5.1 秒。到 6.4 秒重新锁定时，两个事件相隔 1.2 秒，两条有效读数相隔 1.3 秒。区间均值只计算这两条读数。

按 `⌘K`（Windows 和 Linux 用 `Ctrl+K`）打开**命令**，试着输入 `G16 PLL` 或 `6.4 s`。用 ↑、↓ 选择，按回车执行。按一次 Esc 或点击面板外侧即可返回原视图。选择**进入专注布局**可收起两侧面板，点击随后出现的四角图标可恢复原来的宽度。要同时查看同一条记录的两个页面，选择**分屏分析**。

如果想让接收机实际处理一段信号，可选**单星示例**生成 PRN 1 的合成 IQ。**零输入**可用于检查接收机在静默输入下的行为。

### 分析自己的 L1 C/A 录制文件

鼠标悬停在工具栏图标上，可以查看操作名称和可用的快捷键。分析页签始终显示名称。

1. 在**运行记录**中点击[新建分析](docs/screenshots/v083/draft-zh.png)，再点**选择录制文件…**，或把文件拖进窗口。确认右侧**配置**选中了 **L1 C/A**。[录制文件检查](docs/screenshots/v083/recording-zh.png)会显示可用时长和预计读取量。
2. 在**采样布局**中，交错数据选 **I/Q**，单路实采样选**仅 I 路**。编码支持有符号 `Int8` 和小端有符号 `Int16 LE`。按录制参数填写**采样率**（整数，1023–24000 kSps）和**中频偏移**（Hz）。每对 I/Q 或每个单路实数都算一个采样点，选仅 I 路时也要填原采样率。
3. **分析时长**以毫秒为单位，输入正整数。分析 5 分钟可填 `300000`。从文件开头开始，达到设定时长或文件末尾时停止。默认配置为交错 `Int16 LE`、4 Msps、120 秒和全部 GPS PRN。
4. 确认录制文件检查结果、捕获搜索范围、跟踪环路和导航数据策略，点击**开始分析**。工作台支持读取匹配的 LabSat INI 文件，按需启用 RINEX 导航数据回退。
5. 选择**命令 → 导出观测量为 CSV**，或按 `⌘E`（Windows 和 Linux 用 `Ctrl+E`），按历元和卫星保存观测快照。在**观测量**页，窗口宽度足够时标题栏也会显示下载图标。缺测字段留空。`elapsed_ms` 表示快照相对文件起点的时间，`pvt_age_ms` 表示当前显示的定位解时龄。

**仅 I 路**适用于非零中频、采样后信号频带与镜像分开的录制。中频接近零或其绝对值接近采样率的一半时，**录制文件检查**会提示多普勒搜索范围是否与镜像重叠。实际信号带宽仍须对照录制参数核实。零中频或中频绝对值等于采样率的一半时，仅 I 路无法区分多普勒正负。已用生成的样本及由交错 IQ 转换的实中频数据检查此功能，尚未验证独立采集的单路实中频录制。L2C、L2C CM 和 L5 要求交错 `Int8` I/Q。

分析任务可以暂停、继续或加入队列，接收机参数可以保存为 JSON 模板。需要改参数重跑时，选择**复制到草稿**，原始结果会保留。按 `⌘F` 或 `Ctrl+F` 可按名称、日期或 `#编号` 搜索。若要永久移除一条记录及其标注，打开该行的**… → 删除分析记录…**并确认。原始 IQ、同源其他分析和导出文件都会保留。

### 检查 GPS L5 并对照三个频段

要复现上方两张 L5 截图，请在仓库根目录运行[导航示例](crates/gnss-core/examples/l5_navigation.rs)，使用尚不存在的输出目录。36 秒静态场景会生成约 2.21 GB 的健康合成 IQ。第二条命令可选，另生成约 5.52 GB 的 90 秒动态合成 IQ，包含人为注入的 MT10 健康位和 CRC 故障。

```sh
cargo run --release --locked -p gnss-core --example l5_navigation -- static l5static
cargo run --release --locked -p gnss-core --example l5_navigation -- dynamic l5moving
```

1. 点击**新建分析 → 选择录制文件…**，打开 `l5static/File_L5.dat` 或自己的完整非空录制。输入须为 30.69 Msps、零中频、有符号 `Int8` 交错 I/Q，样本必须成对。在**配置**中选 **L5**，点击**开始分析**。接收机在整段录制中搜索 G01–G32，不使用 RINEX 辅助或初始位置。
2. 静态示例在 19.2 秒首次显示**已定位**。在时间轴上悬停预览文件时间，单击或拖动后松开可跳到最近历元。时间轴获得焦点后，按方向键逐历元查看，按 `Home` 或 `End` 跳到首末历元。
3. 用 `l5moving/File_L5.dat` 另做一次分析。45 秒时，六路 Q5 均锁定，42 帧 I5 通过 CRC，页面仍显示**观测量不足**。MT10 将 G01–G03 标为不健康，只剩 3 条合格伪距。移到 55.2 秒可看到恢复定位。
4. 点击**导出历元 CSV**，按 `prn` 和 `sample` 筛选，核对 `elapsed_s`、`l5_healthy` 和 `range_status`。`awaiting_mt10` 表示健康状态未知，`unhealthy_mt10` 表示不健康，`available` 表示已生成合格伪距。是否入解另看 `used`。
5. 点击**实验对照**打开**多运行实验对照**，选取已完成的 L1 C/A、L2C 和 L5 运行。在**基线与对齐**中用旗标设定基线，按**录制时间 · s** 填入起点与终点，点击**应用公共区间**。选取各次运行中都有的 PRN 对照 C/N₀。含 L5 时无法按 GPS 绝对时间对齐，也不能跨运行配对 L5 位置。相同偏移不能证明共钟，不能用于联合定位。

**检查 I/Q 方向**　接收机按 `I + jQ` 读取文件。零中频下，正多普勒对应复载波逆时针旋转。若已知参考信号的多普勒符号相反，请核对录制设备的 I/Q 顺序和频谱方向。确认反转后，在副本上恢复标准方向，再新建分析。接收机不会自动识别反转。详见[配对试验与恢复步骤](docs/validation/0.8.1/receiver.md#recording-orientation)。

**验证范围**

59.96 秒的 LabSat 4 天空实录仅用于验证拒解。六颗卫星共 54 帧 CNAV 通过 CRC，但 12 条 MT10 的 L5 健康位（第 54 位）均为 1，表示不健康，因此没有合格伪距和定位解。健康合成 IQ 已获得定位解。健康天空实录的精度与持续定位能力仍待验证。详见[验证结果与信号状态](docs/roadmap.zh-CN.md#gps-l5-验证)。

### 备份与回退

1. **升级前**，等活动任务结束，退出 GNSScope，并关闭其他所有写入该库的程序。将数据库、仍存在的 `-wal` 和 `-shm` 文件、同目录下所有 `<数据库文件名>.l5-<id>/` 目录及其中的 `epochs/` 按原名一起复制到独立备份目录。原始 IQ 另行备份。
2. **回退前**，再次关闭所有写入程序。另建目录，完整备份 0.8.2 的数据库、仍存在的 `-wal` 和 `-shm` 文件及全部 `<数据库文件名>.l5-<id>/` 目录。两套备份分别保存，不混用文件。
3. 将升级前的整套备份复制到空目录，把 `GNSSCOPE_RUNE_LIBRARY` 指向恢复出的 SQLite **文件**，再启动[旧版](docs/releases/v0.8.1.md)。不要用旧版打开新版库。
4. 要查看 0.8.2 中新增的记录，将保存的 **0.8.2 整套备份**复制到另一个空目录，把 `GNSSCOPE_RUNE_LIBRARY` 改为该副本的数据库文件路径，再启动 0.8.2。请保留两边的历史，两个库不会自动合并。

**L5 V01** 在回放和实验对照中显示只读提示，CSV 导出对话框提示「仅能部分核验」。工作台会检查结构和归属，用 SQLite 核对末历元，并核对与事件共有的字段。V01 没有内容校验和，中间历元的 `q5_coherence` 等字段发生等长改动时，回放与 CSV 导出都可能漏检。需要 V02 校验时，请用原始 IQ 新建一次分析。回放和导出均保留已完成记录。详见[归档兼容性](docs/adr/0003-sqlite-processing-run-library.md)。

## 从一张图复查原始数据

在内置模拟示例的**信号**页按 `W` 打开[瀑布图](docs/screenshots/v080/waterfall-zh.png)，按 `P` 开启**峰值保持**。悬停读出频率、采样时间和功率。切到**跟踪**页选择 G16，沿相关器曲线查看失锁前后的变化。用图旁的导出按钮保存 SVG、PDF、300 dpi PNG、原始区间 CSV 或 JSON 参数报告。[绘图和导出说明](crates/gnsscope/README.md#科研绘图与导出)列出了坐标、单位和缺测规则。

**多运行实验对照**按输出分辨率精简密集曲线。JSON 报告逐历元统计，CSV 保留逐条测量值。详见[长时录制导出验证](docs/validation/0.8.1/README.md#research-exports)。

### 复算离线实验报告

在**多运行实验对照**里选择 2–8 条已完成的记录，或一条记录和独立真值。设置时间基准、公共区间和通道筛选条件。外部文件的来源默认为**未核实**，确定后再选**实录**或**仿真**。点击**导出实验报告 · HTML**，即可离线查看参数、统计、曲线和缺测情况。没有独立真值时，位置差只表示相对基线的偏差。

在另一工作区使用同一构建和[完整的运行库副本](#备份与回退)。从源码构建的 macOS 或 Linux 版本可执行以下命令。

```sh
GNSSCOPE_RUNE_LIBRARY=/path/to/copy/rune-runs.sqlite3 \
  target/release/gnsscope --recompute-report report.html verified.html
```

使用动态真值时，在命令末尾追加原始轨迹 CSV 路径。静态坐标已经保存在报告中。程序从已保存的记录复算，结果与原报告逐字节相同才会写入新文件。请留意旧记录缺失参数的提示，尤其是用于换算时间的采样率。分享前请检查报告中的文件名和位置。详见[操作步骤](crates/gnsscope/README.md#离线实验报告)和[验证范围](docs/validation/0.8.2/README.md)。

## 从事件回到环路读数

<details>
<summary>观看 18 秒内置模拟演示</summary>

![跟随 G16 查看失锁与恢复，检查瀑布图后回到总览](docs/screenshots/v080/review-zh.gif)

</details>

试跟踪也可能产生载噪比和多普勒读数。曲线和均值只使用确认锁定的样本。打开跟踪页的原始通道表可以核对试跟踪状态。事件日志保留原始 `LOSS`，查看分类时请区分试跟踪失败、确认失锁和证据不足。

## 检查捕获峰

在内置示例中打开**捕获**页，选择 G16。放大主峰，把指针从峰顶移到旁边的频点，同时观察码相位切片和多普勒切片。切换到三维曲面后，拖动图形可以换个角度看主峰与旁瓣。示例中的功率来自模拟数据。

新分析会保存部分 PCPS 扫描的相关功率矩阵。回放旧记录时，原有的峰值和检测门限仍然可查。要查看旧录制的矩阵，需要用原始录制文件新建一次分析。详见[工作台指南](crates/gnsscope/README.md#检查捕获矩阵)。

## 复盘一次失锁

在内置示例里打开事件日志，筛选 `LOSS`，点 G16 在 5.200 秒那行的**诊断失锁**图标。上一帧确认锁定在 5.100 秒，首次确认恢复在 6.400 秒。点**对照另一颗卫星**并选 G31，就能在同一时间窗里并排查看两颗星的环路。仅有 `REACQ` 搜索记录时，仍需查看后续快照是否确认锁定。

打开已完成的解算任务，在时间轴点**实验标注**和加号，可以记下当时的快照，并按需关联卫星。重启后点标注正文就能跳回去。按 `⌘K`（Windows 和 Linux 用 `Ctrl+K`）搜索**工作区预设**，可以把当前布局命名保存。应用预设时，当前任务和回放时刻保持不变。详见[科研复盘指南](crates/gnsscope/README.md#科研复盘)。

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

要检查两次 L1 C/A 运行在某个时刻的差异，先在**对比**页点击**设为参考**，再从**运行记录**选择另一次运行并打开**对比**。这个页面配对的是距各自文件起点相同时间的快照，两个时刻的 GPS 时间可能不同。

在 0.8.3 开发版中，打开**运行记录 → 筛选、分组与项目**即可新建、重命名或选择项目。空库时点**管理项目**。选中项目后，点**从历史记录归入**整理整段录制。单条记录的 **…** 菜单可改名、写备注、调整项目归属或加收藏。点项目名旁的 **×** 只清除项目筛选，保留搜索词、状态和收藏条件。

工作台一次显示一条记录。切换后再回来，游标会回到该记录上次查看的历元。查看历史记录时，后台分析继续运行。

用[实验对照](crates/gnsscope/README.md#项目与实验对照)检查多组参数对定位的影响。核对绝对误差时，可提供独立的静态天线坐标。若 GPS 时间可核实，L1 C/A 和 L2C 的定位解还可对照带 GPS 时间的 ECEF 轨迹。

### 分屏、导航与恢复

在命令面板选择[分屏分析](docs/screenshots/v083/analysis/split-zh.png)，或按 `⌘\`（Windows/Linux 为 `Ctrl+\`）。可以在左侧打开**跟踪**并选择 G31，进入单星跟踪，再在右侧打开**观测量**并选择 G16。两侧各自保留选星，共用当前解算任务和回放历元。点击面板标题切换活动侧，页签、命令和检查器随之切换。分析区宽度小于 1000 pt 时，用顶部的左右面板切换按钮。点击一侧的 `×` 关闭该侧，也可用同一个分屏快捷键关闭另一侧。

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

**运行记录**页可查看快照字节数和库文件合计。L5 详情保存在数据库旁的附属目录中，请按[备份与回退](#备份与回退)的步骤保留。Windows 发行包未使用发布者证书签名。Linux 中文环境建议安装 Noto Sans CJK。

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

- 默认配置用于 GPS L1 C/A 离线定位。在**配置**中选 **L2C** 可进行 L2C 单频自主定位。输入为 10.23 Msps、零中频、有符号 Int8 交错 I/Q 整段录制。[L2C 接收机](crates/gnss-core/src/l2c.rs)从 CNAV 获取时间、星历与钟差，至少需要 4 颗可用卫星。[GPS L2C CM 单星预览](crates/gnss-core/examples/l2cm_preview.rs)仅供诊断。
- [L5 接收机](crates/gnss-core/src/l5.rs)使用 Q5 导频测距和 I5 CNAV。单颗卫星在 MT10 第 54 位为 0（健康）、星历有效、已应用 Q5 信号间校正且跟踪质量达标时，才能生成合格伪距。至少四颗独立卫星有合格观测才可尝试定位。[运行合成示例](#检查-gps-l5-并对照三个频段)。
- GPS L1 C/A 的**采样布局**可选交错 **I/Q** 或**仅 I 路**，编码均有符号 Int8 或小端 Int16 LE。零中频或中频绝对值等于采样率的一半时，仅 I 路的多普勒正负存在歧义。L2C、L2C CM 和 L5 要求交错 `Int8` I/Q。
- L1、L2C 和 L5 分开运行。尚未实现双频联合定位、实时 SDR 输入或实时处理时限保证。按录制时间跨频段对照不能证明共钟。
- 静态数据无法验证高动态性能。评估绝对定位精度需要测量级参考坐标或独立接收机。导航电文只提供截断的 GPS 周时，需要绝对周参考才能确定 UTC 日期。
- [项目路线图](docs/roadmap.zh-CN.md) · [相较 0.8.1 的变更](https://github.com/Sereinme/GNSScope/compare/v0.8.1...v0.8.2) · [领域术语表](CONTEXT.md) · [架构决策记录](docs/adr/) · [界面架构](docs/ui-architecture.md)
- [macOS 打包说明](docs/macos-packaging.md) · [发布流程](.github/workflows/release.yml) · [macOS、Windows 和 Linux 安装包及 SHA256SUMS 校验文件](https://github.com/Sereinme/GNSScope/releases)
