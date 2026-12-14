# GNSScope Workbench

这是 GNSScope 的 Rune 原生桌面工作台，支持录制的 GPS L1 C/A 交错 IQ 文件。根工作区的 `gnss-gui` 仍使用 GPUI。两个应用共用 `gnss-core`，历史数据库独立。

## 启动

在 macOS 上双击工作区中的 `artifacts/GNSScope Workbench.app`。本地构建使用 ad-hoc 签名。要重新生成应用，在项目根目录执行以下命令。

```sh
./scripts/package-rune-macos.sh
open 'artifacts/GNSScope Workbench.app'
```

打包后运行 `python3 -B scripts/check-rune-workbench.py` 可验证 11 种窗口尺寸下的标题栏和图表布局，包括 1080 pt 切换点及其相邻宽度。macOS 上还会检查原生窗口按钮与工作台内容是否重叠。其余检查覆盖全部八个页面、逐星联动、时间轴、主题、配置、记录写入及重启后的历史回放。脚本使用项目 `target` 下的临时数据库和快照，退出时自动清理。

构建需要稳定版 Rust 和 Xcode Command Line Tools。Rune 是根工作区的默认成员，依赖版本由根目录的 `Cargo.lock` 统一管理。

```sh
cargo run --release --locked
cargo test --release --locked
cargo fmt -p gnsscope --check
cargo clippy --release --locked --all-targets -- -D warnings
```

本机若使用 BFSU 缓存，可以在打包脚本后或 Cargo 子命令后附加以下参数。

```sh
--config 'source.crates-io.replace-with="bfsu"' --config 'source.bfsu.registry="sparse+https://mirrors.bfsu.edu.cn/crates.io-index/"'
```

## 图标与开屏动画

[GNSScope.svg](assets/GNSScope.svg) 是应用图标和标题栏标识的矢量源文件。启动时，光点沿 G 的横笔和圆弧移动，在右上方形成星标。最后半秒，G 和星标沿弧线一起缩小，随着工作台淡入，落在左上角的标题栏图标位置。整个过程约 1.68 秒，只在启动时播放一次。点击或按 Esc 可立即跳过，也可在 **设置 → 工作台 → 开屏动画** 中关闭。开启系统的“减少动态效果”时，应用直接显示工作台。

修改 SVG 时，保留 `orbit`、`fix`、`north` 三条路径的标识。打包脚本从 SVG 生成 macOS 图标。修改字母轮廓或渐变后，先从仓库根目录重新导出开屏透明图层和 Windows 图标，再重新打包。

```sh
mkdir -p target/workbench/Workbench.iconset
xcrun swift spikes/rune/macos/WorkbenchIcon.swift target/workbench/Workbench.iconset spikes/rune/assets/orbit.png packaging/windows/GNSScope.ico
./scripts/package-rune-macos.sh
```

自动化截图默认跳过开屏。要录制原生窗口中的动画和进入工作台后的画面，请使用独立的空数据库，并确保系统可找到支持 H.264 的 FFmpeg。

```sh
GNSSCOPE_SPLASH=1 GNSSCOPE_RUNE_LIBRARY="$PWD/target/workbench/preview.sqlite3" \
  'artifacts/GNSScope Workbench.app/Contents/MacOS/GNSScope' \
  --size 1568x960 --scale 1 --frames 180 --fps 60 --video artifacts/GNSScope-Launch.mp4
```

## 工具栏与悬停提示

标题栏的左、右侧栏图标分别控制运行记录和接收机配置。右上角的下载箭头、放大镜和齿轮分别用于导出 CSV、搜索命令和打开设置。鼠标停留约 350 毫秒后会显示操作名称，有快捷键时一并显示。移开指针即可收起提示。用 Tab 键选中图标也能看到提示。

窗口窄于 1080 pt 时，点击标题栏的四格图标回到分析页。八个分析页签保留文字，时间轴始终显示当前时间、回放倍速和缩放倍率。

## 设置与外观

单击右上角齿轮、按 **⌘,** 或从 macOS 应用菜单选择 **Settings…**，即可打开独立的设置窗口。再次打开会回到同一扇窗口。也可用 **⌘K** 搜索 Settings。切换中文后，命令搜索同时识别中英文名称。

- **界面语言** 支持简体中文和 English，初次启动默认为英文。卫星编号、计量单位、文件名和 CSV 字段保持原样。
- **外观** 可选跟随系统、浅色或深色。默认沿用之前的主题，全新安装使用深色。强调色有青碧、湖蓝、紫藤、薄荷和玫瑰五种。底栏仍可快速切换深浅色，切换后会退出跟随系统模式。
- **时间轴事件标记** 控制时间轴上的事件点和图例。隐藏标记后仍可从事件日志查看同一批接收机事件。
- **启动时恢复上次运行** 默认开启。关闭后下次打开工作台会显示八星模拟示例，历史记录仍在运行栏内。

偏好自动保存至本机运行库。按 **Esc**、**回车**、**⌘W** 或点 **完成** 关闭设置。**恢复默认设置** 只重置上述界面偏好，保留侧栏布局、接收机参数、分析队列和历史数据。接收机配置使用右侧 **Configuration** 面板，快捷键为 **⌘I**。

## 先试一次回放

首次打开空库时会显示标记为 **SIMULATED** 的 12 秒八星示例，预览本身不会创建历史记录。默认情况下，已有完整记录时自动打开最近一次成功的分析。用 **Commands → Show simulated receiver example** 可再次打开示例。

1. 在 **Overview** 里点 G16 的星空图标记或 C/N₀ 行，观察跨图高亮。
2. 在 **Run landmarks** 里点 **Loss of lock** 跳到 5.2 秒。此时 G16 已失锁，曲线断开，当前几何信息和载噪比均缺失。
3. 点 **Reacquisition** 跳到 6.4 秒，或用时间轴的播放按钮查看恢复过程。
4. 切换到 **Tracking**、**Navigation** 和 **Observations** 查看同一时刻。用 **Events** 打开事件表，输入已过秒数并按回车可以精确跳转。

**PRN 1 demo** 生成合成单星 IQ，并经过真实接收机处理。**Zero IQ** 用于检查静默输入。**PVT demo** 的多星观测量及候选解均为模拟数据。三种示例操作都可以新建可回放的运行记录。

## 分析自己的录制数据

在 **Runs** 标题旁点带加号的文档图标新建草稿，然后在 **Configuration** 里点文件夹图标（**Choose IQ…**）选择录制文件。也可以直接将文件拖入窗口。新建任务只会修改草稿。**Recording check** 根据编码、采样率和文件大小计算预计时长。检查右侧 **Configuration** 中的采样率、中频、编码和分析窗口，再点 **Start analysis**。

- 支持有符号交错 Int8 与 Int16 LE。采样率以整数 kSps 输入，范围 1023–24000。窗口从文件开头开始，取输入长度与设置时长的较小者，最多 180 秒。
- 新录制草稿默认 4 Msps、Int16 LE、120 秒、PRN 0，全搜 GPS 1–32。选择单颗卫星适合检查捕获和跟踪。完整定位还需要足够长的有效观测与星历。
- 录制文件若已压缩，先解压，并将 `.dat` 和同名 `.ini` 保存在同一目录。工作台可识别 LabSat 4 单通道交错 Int8 I/Q 的频段、采样率和中频。当前解算仅支持 GPS L1 C/A。选择 L2、L5 或超出采样率范围的文件时，工作台会说明原因并禁止启动。手动指定的输入设置和已加载的模板优先。
- 在 RINEX 分组可以启用同目录星历搜索和环境变量回退。实录默认关闭这两项。
- 开启整毫秒解算后，如果没有先验位置，且常规解算未通过质量检查，接收机会尝试用至少六颗健康卫星的多普勒观测估算粗位置。该方法适用于静止或低动态场景。粗位置只用于辅助修正整毫秒模糊度，最终定位仍须通过伪距解算和质量检查。
- **Save preset…** 和 **Load preset…** 保存及加载 JSON 配置。模板包含输入编码和接收机参数，原始文件路径由草稿另行管理。
- 后台运行期间可以暂停、继续、取消、加入队列或调整等待顺序。运行、排队和历史配置只读。用 **Copy to draft** 调参，或 **Run again** 创建另一条记录。
- 拖动左右分隔线可调整宽度，侧栏可独立折叠。窄窗通过标题栏图标切换运行记录、分析和配置。主题和宽屏布局保存在本机。

## 页面与数据含义

| 页面 | 主要内容 |
| --- | --- |
| Overview | 星空图、首个有效定位点为原点的 ENU 轨迹、PVT、逐星 C/N₀ 和卫星状态表 |
| Signal | Hann 加窗频谱、IQ 统计量、量化分布与输入质量 |
| Acquisition | 捕获检测量、多普勒与码相位搜索结果。显示已记录的峰值点，未保存完整相关矩阵 |
| Tracking | C/N₀、多普勒、PLL 锁定、DLL 误差、E/P/L 和 Prompt IQ |
| Navigation | 逐星位同步、子帧到达、电文与星历状态 |
| Observations | 可排序的逐星观测表、相对历史统计 |
| Position | 位置与参考点的相对偏差、轨迹、残差与离散度 |
| Compare | 同一运行的 Raw、Smoothed、Kalman 候选解比较，以及跨运行的相对时间对比 |

在 **Compare** 中先点 **Pin this run**，再到左侧历史打开另一次运行。只有相对文件起点时间完全相同的快照才参与跨运行比较。两个文件的 GPS 起始时刻可能不同。相对差值不能用于宣称绝对精度。

时间轴可切换跟踪卫星数、IQ 功率、PDOP 和 C/N₀。选中 PRN 后，C/N₀ 指标跟随该星。宽窗下点击旗标（**Set A**）可测量时间差，再次点击即可清除。手动拖动活动任务的游标将退出自动跟随，点 **Follow** 恢复。

把指针移到曲线、标尺或数字上，虚线会预览对应的录制时间。悬停不会暂停回放或更改当前历元。单击或按住左右拖动即可定位。实录的快照可能间隔较长，游标会落在目标时间或之前最近的已存历元。右下角的 **− / +** 用于缩放，拖动期间可见时间范围保持不变，双击曲线或刻度即可恢复全程。回放倍速由播放键旁的按钮独立控制。

标尺按窗口宽度和缩放倍数选择主刻度，时间从录制起点算起。曲线上方的菱形标出捕获、重捕获、定位和失锁，圆点标出其他事件。同一历元只显示一个优先级最高的标记，打开 **事件日志** 可查看同一时刻的其他记录。

标题栏的下载图标（**Export CSV**）可导出当前运行已保存的观测快照，按历元与卫星分行，缺测字段留空。长文件按间隔保存显示快照，并为事件和定位输出保留额外快照。`elapsed_ms` 是快照时间，`pvt_age_ms` 是所显示定位解的时龄。旧记录若缺少诊断字段，需要重新处理原始 IQ 才能补齐。

## 快捷键

| 快捷键 | 操作 |
| --- | --- |
| ⌘K | 搜索命令和页面 |
| ⌘O / ⌘N / ⌘E | 打开录制文件、新建草稿、导出 CSV |
| ⌘1–8 | 切换分析页 |
| ⌘, | 打开设置窗口 |
| ⌘B / ⌘I | 切换运行栏、配置栏 |
| 空格 | 播放或暂停回放 |
| ← / → | 前后一步 |
| Shift + ← / → | 上一个、下一个事件 |
| Home / End | 跳到首帧或末帧 |
| Esc | 关闭命令或事件视图，清除选星 |

本机应用数据目录下的 `rune-runs.sqlite3` 保存 Rune 运行记录、配置和界面偏好。已完成的记录可以脱离原始 IQ 文件回放。等待队列会在重启时恢复，点 **Start queue** 开始。可用 `GNSSCOPE_RUNE_LIBRARY` 指定独立 SQLite 文件进行验证，避免影响日常实验记录。
