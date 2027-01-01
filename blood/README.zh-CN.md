# GNSScope Blood 构建与操作指南

[English](README.md) · [分支首页](../README.zh-CN.md) · [架构设计](../docs/adr/0007-blood-workbench.md) · [验证与性能实测](../docs/blood/validation.zh-CN.md)

本文适用于 `rewrite/blood` 分支的 `GNSScope 0.8.9-blood.2`。接收机、任务队列、回放、制图和原生窗口共用一个可执行文件。构建和运行 Blood 版无需 Rust 或 Rune。仓库保留[稳定版实现](https://github.com/Sereinme/GNSScope/tree/main)，用于对照测试。

## 构建

安装 Git 和对应平台的 [Blood 0.0.28](https://github.com/anomalyco/blood/releases/tag/v0.0.28)，保留工具链自带的标准库和许可文件，将编译器加入 `PATH`。[三平台 CI 配置](../.github/workflows/blood.yml)列出了安装步骤、校验值和 Linux 软件包。

| 平台 | 构建环境 |
| --- | --- |
| Apple 芯片 Mac | 安装 Xcode 命令行工具。本次构建最低支持 macOS 15。打包还会调用 Python 3 和 Swift 工具链。 |
| Linux x86-64 | 安装 Clang 19、XCB、RandR、Wayland、xkbcommon、FreeType、HarfBuzz、Fontconfig、Vulkan，以及 [wgpu-native v29.0.1.1](https://github.com/gfx-rs/wgpu-native/releases/tag/v29.0.1.1) 的 WebGPU 头文件和动态库。文件面板使用 GTK 3。中文界面需要系统中有中文字库。 |
| Windows x64 | 使用 CI 中固定版本的 PowerShell 安装脚本，安装 Clang、MSVC 构建工具和 Windows SDK。在 Git Bash 执行示例，构建输出和启动文件名加 `.exe`。CI 用 `BLOOD_UI_FORCE_WARP=1` 启用软件渲染。 |

在当前分支的仓库根目录执行以下命令。[工作区](workspace.blood)包含八个包。[依赖锁文件](package.lock)固定了 `ui.desktop` 的 Windows 修复 `e6c42dd`，各平台使用同一份锁文件。

```sh
mkdir -p target
cd blood
blood --version
blood pkg fetch
blood check --frozen --all-errors
blood test --release --engine native --all-errors --frozen
blood build gnsscope.main --release --opt 3 --frozen --all-errors -o ../target/gnsscope-blood
cd ..
target/gnsscope-blood --version
target/gnsscope-blood --ui target/preview.sqlite3
```

macOS 上构建完成后运行 `scripts/package-blood-macos.sh --skip-build`，即可在访达中打开 `artifacts/GNSScope Blood.app`。脚本对本机应用做 ad hoc 签名，应用标识为 `org.gnsscope.blood`，只替换该路径下的旧 Blood 应用。如果 `blood` 是包装命令，可将 `BLOOD_TOOLCHAIN_DIR` 指向包含许可文件的工具链目录。

首次访问「文稿」「桌面」「下载」或外接设备上的录制及配套文件时，macOS 可能询问文件访问权限。默认任务库位于 Application Support。若将自定义任务库放在受保护目录中，系统可能在主窗口出现之前显示权限提示。

## 复查任务

空库会显示八星仿真。已有任务时，在「命令」中选择「显示仿真接收机示例」。预览数据保留在内存。点击检查器中的「保存演示任务」，队列会重新运行相同场景并保存正式记录。

1. 「总览」默认选中 **G16**。4.000 秒时，8 颗卫星都已锁定，8 条伪距合格，7 颗卫星参与定位。G03 没有残差，也没有记录方位和仰角，因此只出现在卫星表中。水平轨迹的东向和北向使用相同比例尺。
2. 打开「捕获」，可以看到游标之前最近一次 G16 搜索，起点是 0.998 秒。左右箭头可浏览截至当前时刻的该星搜索记录。「全部卫星」恢复完整搜索历史。这些操作都保持回放游标不动。
3. 在「关键事件」点击 **G16 确认失锁**。上一次确认锁定在 5.100 秒，四条跟踪曲线从 5.200 秒开始中断。点击「对照另一颗卫星…」，选择 G03，在同一时间轴上对照两颗卫星。窗口较窄时，点击窗格标题切换。
4. 跳到 6.400 秒的「恢复锁定」，回到「捕获」查看 G16。6.398 秒的搜索在 −750 Hz、码延迟 3,178 个采样点处检出峰值，峰均比约 137.4。重捕检出峰值后，仍需由跟踪环路确认恢复锁定。
5. 到「导航」检查电文和星历，在「观测量」查看测距状态。「定位」显示选中解、定位历史和带正负号的逐星残差。「对比」列出原始 WLS、Hatch 平滑和卡尔曼候选解的轨迹及区间覆盖率。查看候选解不会改写归档结果。

仿真预设了失锁时段，程序实际计算捕获矩阵、频谱、相关器和候选解。「内置示例」另有单星参考信号和零输入对照。示例均禁用外部辅助。

### 读卫星表

除单星 CM 诊断外，新任务默认「分行」显示。鼠标移到曲线上可以预览时间、卫星号和载噪比，表格仍显示回放游标处的读数。点击曲线才会选星并跳转。点击表头排序，用表格上方的箭头翻列。按 **G** 展开曲线后可以标记 A/B。「叠加」在同一张图上比较多颗卫星，「柱状」对比当前读数与全程均值、峰值。两个窗格分别恢复上次保存的模式，旧任务的叠加视图也会保留。

缺测用「—」表示，弱跟踪载噪比带星号。两次定位之间，「上次定位」会标出解龄，顶部质量栏只统计当前历元的测量和解算结果。固定检查器后，移动回放游标仍可保留原历元和卫星的读数。

### 快捷键与测量

下表中的 **Mod** 在 macOS 上指 Command，在 Windows 和 Linux 上指 Ctrl。表中的快捷键适用于分析区。焦点进入一组按钮时，按方向键切换，Enter 或空格确认，Tab 跳到下一组。

| 按键 | 功能 |
| --- | --- |
| Mod + K | 搜索命令，也可输入 `G16 C/N0`、`5.2 s`、`确认失锁`、`恢复锁定` 或任务编号 `#1`。按卫星查询会跳到最近的匹配锁定读数。 |
| Mod + N / O / F / 逗号 | 新建草稿、打开录制、查找任务、打开设置。 |
| Mod + 1 到 8 | 依次打开总览、信号、捕获、跟踪、导航、观测量、定位、对比。 |
| Mod + `\` / I / B | 切换分屏、检查器、任务列表。两个窗格分别保留卫星、缩放范围和图表设置。 |
| 空格 / ← / → / Home / End | 播放或暂停、前后移动历元、跳到首尾。信号页的方向键选择 FFT 频点，事件日志中选择事件。 |
| Shift + ← / →，Mod + `[` / `]` | 跳转事件，或在浏览历史中后退和前进。载入回放时可按 Esc 取消。 |
| A / B，`=` / `-` / `0`，X / Y / G | 在支持的图表中设置测量点、缩放或复位、框选、编辑纵轴或展开图表。 |
| 跟踪页 D / E / I / Q / R | 相关剖面、早即时迟三路相关臂、即时 I/Q、信号质量监测、原始通道。 |
| 信号页 W / P / R | 切换瀑布图、切换峰值保持、重置保持值。 |

A/B 测量按文件时间或 FFT 频点计算。缺测或跟踪段变化时曲线断开。跨分量或跨锁定段只给出时间差。原始通道仅在打开它的窗格显示，不影响确认锁定与测距资格。

## 处理录制

点击「新建分析」，打开文件并核对自动识别的参数。macOS、Windows 和 X11 支持文件拖放。原生 Wayland 请使用文件面板或 Mod + Shift + V 粘贴路径。后台线程检查录制。编辑中的草稿、正在处理的任务和当前回放可以分别指向不同文件。

采样率的单位是 **Hz**，数值应能被 1,000 整除。中频也以 Hz 输入，保留正负号。交错有符号 I/Q 选 `iq8` 或 `iq16`，单路有符号实中频选 `real8` 或 `real16`。16 位数据均为小端序。实中频应与零频和奈奎斯特频率留出足够间隔，避免镜像重叠。原生 `.LS4` 需为支持的单通道 Int8 I/Q 格式，同目录保留唯一的同名 INI。L1 C/A 和 L1C 共用载频，请按波形明确选择。

| 信号 | 采样率范围（Msps） | 默认输出间隔 | 注意事项 |
| --- | ---: | ---: | --- |
| `L1CA` | 1.023–80 | 1,000 ms | 自动时间不可用时，在「定位」中用日历选录制日期或填写完整 GPS 参考周。 |
| `L1C` | 4.092–40 | 200 ms | 分别跟踪 L1CD 和 L1CP，每颗卫星最多提供一条伪距。 |
| `L2C` | 2.5–32 | 200 ms | 定位使用 CM/CL。单星 CM `--preview` 要求零中频、10.23 Msps、Int8 I/Q。 |
| `L2C --preview` | 10.23 | 20 ms | `GPS-L2CM` 只搜索和跟踪一颗卫星，可读解包数据或受支持的 `.LS4`。 |
| `L5` | 22–80 | 200 ms | 常规分析保留 `strict`。`research` 和 `l1_reference` 仅供离线研究。 |
| `B1I` | 4.092–40 | 200 ms | 可选北斗 C01–C63，D1 和 D2 分别解码。 |

定位时将「卫星编号」留空或省略 `--prns` 即可搜索全部卫星。选多颗卫星时用英文逗号分隔，例如 `G03,16,G28` 或 `C01,C06`。前缀可省略，大小写均可。GPS 支持 G01–G32，北斗支持 C01–C63。重复、越界或星座前缀不匹配的编号会在任务入队前被拒绝。

要检查 CM 跟踪，请选「L2C」，打开「仅 CM 诊断」，填入单颗卫星编号。命令行可用 `target/gnsscope-blood --run cm.sqlite3 L2C recording.dat --preview --prns G28`。进入「导航」页查看即时相关值、事件时刻、多普勒和相位误差。该模式不处理 CL、CNAV、伪距和定位。要进行 `GPS-L2C` 定位，请关闭此开关。

事件表中的 `event_sample` 是码起点采样，搜索事件则记录搜索窗起点。`decision_sample_exclusive` 是判决所需输入区间的右端点，不含该采样。检测到峰值后开始试锁，后续确认锁定才计为恢复。文件末尾的短块可能再次显示上一次积分结果。与跟踪参考比对时，需要按码起点去重。

L1 C/A 可用 `--date YYYY-MM-DD` 或 `--week N` 展开广播周号。自动识别可使用录制元数据中的 UTC，或用唯一相邻且与广播数据相符的 RINEX 导航文件核对周号。若周号冲突，界面可能保留位置和周内秒，无法给出确定的 UTC。

是否使用外部星历是单独的设置。用 `--nav FILE` 指定未压缩的 RINEX 导航文件。桌面新草稿默认允许相邻导航文件补足星历。命令行需显式传入 `--discover-nav` 开启该选项，或用 `--env-nav` 读取 `GNSSCOPE_RINEX_NAV`。`--resolve-ms` 允许最多 ±2 ms 的整毫秒伪距改正。

有 [CTTC 测试录制](../docs/qa.md#fixtures)时，可用下面的命令复测 100 秒 IQ。该配置提供概略位置和参考周，不提供外部星历。

```sh
cttc=2013_04_04_GNSS_SIGNAL_at_CTTC_SPAIN
target/gnsscope-blood --summary L1CA "data/$cttc/$cttc.dat" \
  --rate 4000000 --layout iq16 --if 0 --prns 1,11,17,20,32 \
  --position 41.2747,1.9875,60 --week 1734 --interval-ms 100 --budget 5 --no-grid
```

`--scan` 仅执行捕获，`--receive` 输出文本进度，`--jsonl` 输出完整历元，`--summary` 输出统计。这些命令均不写任务库。接收时 `--profile` 保留相关剖面，`--no-grid` 省去捕获矩阵和频谱，`--raw` 关闭 Hatch 平滑和卡尔曼滤波。需要完整回放时，将 `--summary` 替换为 `--run 数据库路径`，并去掉 `--no-grid`。

## 对照与导出

在「对比」页点击「设为参考」，选另一条记录再打开「对比」。程序固定参考任务当时已发布的快照，按各自文件起点计算时间。两段录制可以有不同采样率和 GPS 起始时刻，只有相对时间精确相同的历元才会配对。展开「输入和接收机参数差异」查看具体改动。

![同一段 L5 实录在 31.8 秒的对照。两个任务均锁定六星，严格策略下无合格伪距，研究策略下有六条合格伪距、五星入解。](../docs/blood/images/compare-zh-dark.png)

图中两条记录的平均载噪比和锁定星数完全相同。MT10 将 L5 标为不健康。严格策略下没有可用伪距。研究策略保留原始健康位，允许其中五颗卫星参与定位。

从终端操作同一任务库前，先关闭工作台。在仓库根目录新建独立示例库，后续命令在同一终端执行。命令行的历元下标从零开始，`--replay` 的最后一个参数使用**绝对采样序号**。

```sh
g=target/gnsscope-blood
out=$(mktemp -d target/blood-demo.XXXXXXXX)
db="$out/demo.sqlite3"
"$g" --run "$db" --example demo
"$g" --verify "$db" 1
"$g" --replay "$db" 1 20800000
"$g" --incidents "$db" 1 --evidence > "$out/incidents.jsonl"
"$g" --export "$db" 1 solutions "$out/solutions.csv"
"$g" --plot "$db" 1 cn0 "$out/g16.svg" --prn G16
"$g" --plot "$db" 1 acquisition "$out/peak.json" --prn G16 --epoch 63
"$g" --render "$db" "$out/loss.png" 1 loss-split 1568 1000 en dark G16 --epoch 51
```

本次演示共 120 个历元、100 次定位。界面从 1 开始编号，归档和命令行下标从 0 开始。G16 在第 20,800,000 采样点确认失锁，界面显示「历元 #52」，对应下标 51、事件槽 0，前后两次确认锁定的下标为 50 和 63。`--render` 使用 `overview` 可按已保存的模式截图，也可指定 `overview-rows`、`overview-overlay` 或 `overview-bars`。导出中文截图时将 `en` 替换为 `zh`。

`--export` 可导出观测量、定位结果、电文帧、事件、符号、捕获或完整 `jsonl`。`--plot` 和 `--figure` 按扩展名选择 SVG、纯矢量 PDF、300 dpi PNG、CSV 或 JSON。请在支持硬链接的文件系统中选用新路径。`--help` 列出所有图表和指标名称。

在命令面板选择「实验对照」，可选 2 至 8 个已完成任务，或一个任务配独立真值。下面重复运行同一段演示，用两份归档验证报告复算。

实验中的 `--prn` 只筛选通道指标。带前缀的编号必须与所有选中任务的星座匹配。同时对照 GPS 和北斗时，纯数字 `4` 在两组任务中分别选中 G04 和 C04，代表两颗不同的卫星。省略该选项可保留全部通道。

```sh
"$g" --run "$db" --example demo
"$g" --compare "$db" 1,2 "$out/study.html"
"$g" --figure "$db" 1,2 "$out/strength.pdf" --metric Cn0
"$g" --recompute-report "$db" "$out/study.html" "$out/checked.html"
cmp "$out/study.html" "$out/checked.html"
```

默认按文件时间对照，`--gps` 改用 GPS 时间。静态真值可以用 `--ecef X,Y,Z` 输入米制坐标，也可以用 `--truth` 指向表头为 `x_m,y_m,z_m` 的单行数据 CSV。动态轨迹采用 `gps_week,gps_sow,x_m,y_m,z_m`，时间严格递增。参考文件上限为 128 MiB，相邻点间隔不超过两秒才插值。只要包含 L5，就只可使用文件时间和静态真值，并禁用跨任务位置及高程差。

HTML 可以离线阅读。复算需要原始任务归档，动态真值还需把原轨迹 CSV 作为最后一个参数传入。程序核对记录与参考点摘要，并要求生成的 HTML 逐字节一致。复算 `0.8.9-blood.1` 的报告时会保留原版本号。报告含录制文件名、配置和坐标，分享前请检查内容。

## 历史与备份

Rune 的 CM 历史保存了多普勒和相位，未保存 C/N₀。首次打开导入副本时直接显示「导航」页，之后恢复已保存的视图。「总览」默认曲线、A/B 读数和制图都使用多普勒。以 G28 为例，在命令面板输入 `G28 相干度` 可跳到已确认锁定的读数。查看 Blood 原生 CM 记录时输入 `G28 相干度平方`。观测表的 `lock` 列保存各自的原始量。在这两种量之间切换时，制图预设保留样式，清除坐标范围。

旧库最多保留末尾 32,768 个跟踪历元和 4,096 个事件。若历史被截断，页面会显示提示。没有捕获候选的搜索仍标为已完成，可导出空观测表，没有可跳转的历元。事件 CSV 的 `detail` 列保留原始事件名。

**关闭应用后，将数据库和同目录下所有 `<数据库名>.run-<编号>/` 文件夹一起备份。** 每个文件夹中有 `records` 和 `index`。原始 IQ、INI、导航文件和真值另行保存，以供重新处理。macOS 默认库为 `~/Library/Application Support/GNSScope/blood-runs.sqlite3`。其他平台在系统状态目录下使用 `GNSScope/blood-runs.sqlite3`。可将 `GNSSCOPE_BLOOD_LIBRARY` 设为完整数据库路径，或传入 `--ui DB` 隔离任务库。

- `--queue DB INPUT` 只入队。`--batch DB` 按顺序处理等候任务。`--run DB INPUT` 先入队，再处理包括旧任务在内的整个队列。配置有误时，命令会在打开任务库前退出。接收线程开始处理时再检查录制是否可用，文件缺失会留下可查看的失败记录。
- `--jobs DB` 打开队列并列出任务编号。与启动工作台一样，它会将上次异常退出时仍在运行或导入的任务标记为已中断。校验、回放、截图、导出和对照只读取已有库，保留各任务的状态。重新分析会分配新编号并从录制起点开始。
- 「任务与项目」支持按整份录制归组、为单条记录单独指定项目、收藏、筛选和备注。「预设与布局」分别保存接收机设置和界面布局。跨录制恢复布局时会清除原文件的测量标记和坐标轴范围。
- 导入前正常关闭 Rune，保留其 `.l5-<编号>` 文件夹。从命令面板选择「导入 Rune 历史任务」。源库只读，导入生成独立 Blood 副本。早期 V01 缺少载荷校验和，V02 和 V03 含 CRC 校验。历史缺测保留为空。若源库仍有未提交的 SQLite 日志，请保留日志并通过 Rune 正常关闭数据库。

在终端将 `rune` 设为已关闭的 Rune 数据库路径，通过 `--rune-list` 查出已完成的任务编号并赋给 `id`，再向上面的独立 Blood 库导入。

```sh
"$g" --rune-list "$rune"
"$g" --rune-verify "$rune" "$id"
"$g" --rune-import "$rune" "$id" "$db"
"$g" --jobs "$db"
```

`--save-preset` 写入可移植的 Blood 参数预设。若设置可由 Rune 表达，`--save-rune-preset` 可写入兼容预设。载入时用 `--load-preset PRESET.json FILE` 替换信号和文件参数。

固定输入时，用 `--preset` 输出含路径的完整任务配置。编辑时保留字段名，字段顺序可以调整。`--config` 会拒绝未知字段或缺少字段的配置。下面用参考信号试运行，不改动任务队列。

```sh
"$g" --preset --example reference --prns G04 > "$out/reference.json"
"$g" --summary --config "$out/reference.json"
```

详见[命令行解析](desktop/commands.blood)、[输入参数限制](receiver/config.blood)和[验收记录](../docs/blood/validation.md)。
