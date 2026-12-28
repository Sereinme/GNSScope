# 0.8.9 第二轮整窗走查

[开发验证](../README.md) · [范围与验收条件 #392](https://github.com/Sereinme/GNSScope/issues/392) · [开发构建](https://github.com/Sereinme/GNSScope/actions/runs/52294309596) · [中文手册](../../../../GUIDE.zh-CN.md#新建分析和继续草稿) · [English guide](../../../../GUIDE.md#start-or-continue-a-draft)

在 540 × 520 的跟踪页，G16 的码相位 `496.9` 曾只显示 `496.`。候选解比较中，北向差值 `+1.89` 只剩一个加号。两处的控件树都有完整读数，Rune 也没有报告裁切。复验时把表格滚到窗口内，检查首末两端的实际画面，并逐行比对改动前后的字段、顺序和精度。

[表格与分屏](#表格游标与分屏) · [选星与图表](#选星与图表) · [配置与状态](#配置与状态反馈) · [接收机与回放](#接收机与回放) · [复验范围](#复验范围) · [复现步骤](#复现步骤)

| 问题 | 同平台、同尺寸的复验结果 |
| --- | --- |
| [表格断字 #394](https://github.com/Sereinme/GNSScope/issues/394) | 旧版跟踪 144 处、导航 48 处、候选解比较 48 处。新版 240 个场景在起始位置均显示完整列。 |
| [对比来源 #393](https://github.com/Sereinme/GNSScope/issues/393) | 120 个中文场景的 A、B 两行已随界面语言显示。另核对 120 个英文场景。 |
| [卫星标识 #396](https://github.com/Sereinme/GNSScope/issues/396) | 240 张天空图中，标签框相交从 288 对降到 0，标签接触卫星标记从 480 对降到 0。 |
| [配置反馈 #397](https://github.com/Sereinme/GNSScope/issues/397) | 5,376 个输入框与各自标签对齐，336 个载噪比单位与可访问名称一致。校验失败只保留一条原因。 |

## 表格、游标与分屏

打开已保存的「卫星与定位示例」，选择 G16，停在第 42 / 120 个历元，游标为 `T + 4.100 s`。在「对比」中先设为参考，再滚到候选解列表。下面每行的三张图均为同平台、同语言、同主题的 540 × 520 整窗，缩放为 100%。

| 页面 | 改动前 | 改动后，起始位置 | 选择「查看后面的列」 |
| --- | --- | --- | --- |
| 跟踪 · macOS | [码相位小数位被截断](tracking-before.webp) | [到 E−L 为止](tracking.webp) | [G16 为 496.9 chip](tracking-end.webp) |
| 导航 · Windows | [IODE 只看到 IOD](navigation-before.webp) | [到 AGE 为止](navigation.webp) | [IODE、TOE、HEALTH](navigation-end.webp) |
| 对比 · macOS | [右端只剩正负号](candidates-before.webp) | [到东向分量为止](candidates.webp) | [北向差值 +1.89 和 −0.48 m](candidates-end.webp) |
| 观测量 · macOS | [末列在窗口外](observations-before.webp) | [标题旁出现翻列按钮](observations.webp) | [均值、峰值和可见率](observations-end.webp) |

[列宽计算](../../../../crates/gnsscope/src/workbench/table.rs)使用表格自身的可视宽度，表头和各行共用列边界。首尾停在完整列上，中途仍能用滚轮或触控板连续横移。Ubuntu 150% 下，[1079 pt 窗口](break-1079.webp)的导航表宽 708.72 pt，能放下全部十列，隐藏翻列按钮。[1080](break-1080.webp) 和 [1081](break-1081.webp) pt 窗口同时展开两侧栏，表格可视宽度缩至 556 和 557 pt，首屏显示到 IODE，翻列后可读到健康状态。

在首列时左箭头禁用，末列时右箭头禁用。键盘用 Tab 进入可用按钮，按 Enter 或空格后，焦点移到可返回的按钮。[键盘测试](../../../../crates/gnsscope/src/workbench/controls/tests.rs)还覆盖双栏各自只剩 475.5 pt 表格宽度的情形。[双表测试](../../../../crates/gnsscope/src/workspace/tests.rs)在右表滚到中途，再点击左表，分别核对滚动位置、选星和暂停状态。翻列按钮与图题共用一行，窄窗仍保留原来的表格行数和时间轴高度。

分屏另用左侧 G31 单星跟踪、右侧 G16 观测量。[起始画面](split-first.webp) → [横向滚到可见率](split-wheel.webp) → [返回首列](split-back.webp)。两边共用时间游标。48 组往返都能读到末列，左图 96 次逐像素比较完全相同。回到起点后，右表内部的 48 次像素比较也相同，比较范围排除边框和滚动条。

## 选星与图表

| 页面 | 核对内容 |
| --- | --- |
| 总览 | [原天空图](sky-before.webp)的 30° 刻度压在 G03 标记上。[调整后](sky.webp)刻度沿同一高度角环移到空处。G16 保留选中圆环、编号和数据区读数。 |
| 信号 | [窄窗频谱](iq.webp)在图题旁放缩放和 A/B 标记，频率、功率单位紧邻图表，时间轴保留同一游标。 |
| 捕获 | [原图](acquisition-before.webp)与[修复后](acquisition.webp)对照选择器、扫描状态、峰值及检查器。扫描时间取自该次扫描，和回放时间分别显示。 |
| 跟踪与导航 | 图题中的卫星编号跟随选择。[实录中的试跟踪失败](loss.webp)保留事件时间、前一个快照和缺测标记，锁定与失锁另用文字和图形标明。 |
| 观测量与定位 | 卫星行和历史图题使用同一编号色。[定位读数](position.webp)保留解算时间、时龄和精度单位。总览已有完整定位摘要时，检查器默认折叠相应读数。 |
| 对比 | Ubuntu 中文界面固定参考后，[原来的两行英文](reference-before.webp)均改为[中文名称和格式](reference.webp)。切换语言后，两行随当前语言更新，真实文件名原样显示。 |

[天空图](../../../../crates/gnsscope/src/workbench/observations/sky.rs)按 15 pt 行高放置标签，选中标记预留 10 pt，其他标记预留 6 pt。优先保留选中卫星的位置。示例中的 8 个编号、4 个方位和两条角度刻度分别检查。图上没有空间时可省略受遮挡的角度刻度。其他历元和更密集的星座仍受可用面积限制。

主场景中的 6,864 处 G16 文字均使用同一组颜色，深色为 `#eaa48c`，浅色为 `#9c3a10`。捕获矩阵可以单独选星。[回归用例](../../../../crates/gnsscope/src/workbench/diagnostics/acquisition/tests.rs)保留全局 G16，局部选择 G03，核对检查器跟随 G03。浅色 Graphite 下，未选中编号与白底的对比度从 4.47∶1 提高到 6.26∶1。分屏另取 Graphite 和 Classic Blue 的深浅主题，用编号前景色和截图实测行底色计算对比度。普通行 G03、交替行 G07、选中行 G16 中，最低为浅色 Classic Blue 的 G07，达到 5.13∶1。

[跨运行对比测试](../../../../crates/gnsscope/src/workbench/comparison.rs)还用与内置示例同名的真实文件名，核对只翻译编码和「当前」。两组快照时间不重合时，参考值和差值缺失，不插值或外推。[实验对照导出面板](axes.webp)在中文下显示录制时间和 `C/N₀ (dB-Hz)`，可与[上一次构建](axes-before.webp)比较。导出文件、预设轴标识和命令输入沿用原格式。

## 配置与状态反馈

[五种信号，中文浅色](docks-zh.webp) · [English, dark](docks-en.webp)。从左至右为 GPS L1 C/A、L1C、L2C、L5 和北斗 B1I。每列来自独立草稿，按原始像素并排展示 1568 × 1820 窗口中的 250 pt 配置栏。未选录制时保留拖放区，开始分析禁用。每次分析只处理一种信号。

| 界面元素 | 尺寸和位置 |
| --- | --- |
| 标题与读数 | 配置和设置标题 16 pt、字重 560，分析区图题 14 pt、字重 610。表头 11.5 pt，输入数值 12 pt、字重 450。窄窗优先保留读数和单位。 |
| 留白和控件 | 面板内边距 12 pt，相邻控件间距 4 pt，相关内容间距 8 pt，分组间距 16 pt。翻列和帮助图标按钮 28 × 28 pt、圆角 6 pt。 |
| 参数行 | 输入框 76 × 28 pt、圆角 6 pt。单位槽宽 35 pt、字号 11.5 pt。侧栏不足 262 pt 时标签从 13 pt 调为 12 pt，行内间距为 3 pt。最窄时标签宽 101 pt。 |
| 选择与提交 | 信号组高 28 pt、外圆角 8 pt。周号来源、L5 策略和 L2C 模式高 24 pt。启动按钮高 32 pt。选择项、图标和提交操作按各自用途保持相同尺寸。 |

macOS 另测 250、261、262 和 315 pt，覆盖标签字号切换点两侧。40 个长窗口的 896 个输入框全部在滚动区内，标签和单位单行显示，四档宽度下的字段值和可访问名称一致。L1 C/A、L1C、L2C、L5、B1I 五个默认配置分别有 20、22、24、24、22 个输入框。L2C 的失锁周期和 L5 的确认周期是只读值。

| 状态或操作 | 实测结果 |
| --- | --- |
| [新建](blank.webp) → [等待](waiting.webp) → [就绪](ready.webp) | 新建从选文件开始。等待时显示时钟，可更换或清空，不显示上次的配置。文件和配置都通过后显示勾号。 |
| L5 测距载噪比下限填 24 | [原先仍有勾号，错误出现两次](invalid-before.webp)。现在有失败标记和一条 `25–60 dB-Hz` 提示，随启动或入队按钮在[侧栏](invalid.webp)和[主区](invalid-closed.webp)间移动。辅助功能树只有一个同名状态节点。 |
| L2C 和 L5 | 对照[单位改动前](units-before.webp)与[改动后](units.webp)。平滑系数填 0 时，[英文错误](alpha-before.webp)也已[与输入标签统一](alpha.webp)。输入 0.01 后，接收机配置保留该值。 |
| 菜单、悬停和焦点 | [周号来源](week.webp)保留自动识别、指定录制日期和手动参考周。[L5](policy.webp)默认严格。菜单的选中项与键盘焦点分别核对。导航帮助可用[悬停](hover.webp)或[键盘](focus.webp)查看。 |
| 设置 | [常规](settings-general.webp)、[外观](settings-appearance.webp)、[更新](settings-updates.webp)、[关于](settings-about.webp)在 490 × 400 和 744 × 488 下核对当前页签、选中状态、按钮和内容边界。 |

等待画面使用独立测试程序，在录制读取线程中用命名管道延迟返回。完成画面使用普通签名开发包。两张图来自相同输入和窗口尺寸的两次启动。双语等待、完成、平滑系数错误和导出面板共 14 个场景，另行核对 4,912 个元素和 2,969 个辅助功能节点。已完成记录和图表预设未改变。产品不含测试管道。

## 接收机与回放

**从界面改值到重启回放。** 在 macOS 上用一份无 INI 的全零 Int8 I/Q 文件，分五次新建任务。将各信号默认配置中的 112 个输入框逐个改成非默认值，反转 38 个开关，均选择宽相关峰网格。每次只处理一个信号，指定 PRN 7、时长 421 ms、输出间隔 140 ms。核对提交前的输入值、开关的可访问状态、已完成任务的接收机参数和重新打开后复制出的草稿。

| 信号 | 输入框 / 开关 | 采样率 kSps | 处理样本数 | 回放 |
| --- | ---: | ---: | ---: | --- |
| L1 C/A | 20 / 10 | 4,092 | 1,722,732 | 421 个 1 ms 快照，逐个核对起始样本和长度 |
| L1C | 22 / 7 | 12,276 | 5,168,196 | 140、280、420、421 ms |
| L2C | 24 / 7 | 12,276 | 5,168,196 | 140、280、420、421 ms |
| L5 | 24 / 7 | 32,736 | 13,781,856 | 140、280、420、421 ms，严格策略 |
| B1I | 22 / 7 | 12,276 | 5,168,196 | 140、280、420、421 ms |

10 次启动、36 份控件树全部通过，复制配置后原记录字段摘要保持一致。全零输入验证配置传递、样本数和回放时刻。锁定、测距与定位使用下面的实录和仿真分项验证。并行开关改变调度，串行和并行的处理结果应保持一致。

| 输入及视图 | 本轮检查 |
| --- | --- |
| L1 C/A | [周号复验](../../0.8.8/configuration.md#定位历元与-utc)的五种情形各有 1,346 份快照、63 个定位历元。CTTC 5 项、L1 动态 1 项和 LabSat 4 原生配对 3 项另行通过。 |
| [L1C](l1c.webp) 和[北斗 B1I](b1i.webp) | 动态仿真 G28 和上海实录 C06 分别用 627 ms 输入、140 ms 输出间隔，均保留 5 个历元。提高跟踪门限后不再确认锁定。全段多星数据启用卡尔曼滤波后分别有 17 和 98 个历元的位置变化，原始伪距保持一致。另测 Skydel 和芬兰实录。 |
| [L2C 多星](l2c.webp) 和 [CM 单星](cm.webp) | 多星导出 549 个历元、4,392 行，核对 48 个精确字段和 33 个负例。独立参考匹配 64 帧、2,672 条伪距和 334 个闭环定位结果。CM 的 G28 全段为 5,482 个历元，只有单星诊断。 |
| [L5 严格策略](l5.webp) | 实录 MT10 标记不健康，300 个历元中没有合格伪距或定位。研究和 L1 参考策略各有 167 个定位历元，仅用于离线研究。健康信号的静态、动态仿真分别有 85、115 个定位历元。真实健康信号及独立真值仍见 [#33](https://github.com/Sereinme/GNSScope/issues/33)。 |

[单参数实录对照](../../../../scripts/check-cnav-quality.py)中，只调整测距载噪比下限，L2C 的合格伪距从 2,672 条变为 334 条，L5 研究策略从 1,002 条变为 193 条。单独收紧速度残差门限时，定位历元数不变，速度结果分别从 334 和 167 个减为 277 和 105 个。提高最少入解卫星数时，两者均不再定位，合格伪距数保持不变。

[跟踪环路复验](../../../../scripts/check-cnav-tuning.py)共启动 34 次，导出 22 份 CSV。用 LabSat 4 的 G28，分别处理 L2C 和 L5 的前 627 ms。单独改动码环增益或相关器半径会改变符号采样位置，改动载波环增益会改变多普勒。平滑系数改为 0.5 后，末次载噪比分别从 51.345626 变为 51.613363 dB-Hz、从 52.634320 变为 52.623733 dB-Hz，符号采样位置及多普勒不变。组合参数重跑的 CSV 逐字节相同。转换成实中频后，两组各有 24 个历元，串行、并行和离线回放导出的 CSV 相同。

CTTC 和 LabSat 4 各运行串行、并行捕获、并行跟踪及二者并行四种方式。共 8 组，每组 22 个结果字段与基线相同。112 份 CSV 均与原基线的 SHA-256 一致，并与上轮已逐字节核对的副本再次逐字节比较。实验导出另行复算 5 组，源库摘要不变。V01、V02 升级后重启分别恢复到历元 2 / 300 和 2 / 10。L5 的 1,800 s 和 7,200 s 归档以及 29 项写入故障检查通过。

用 V01 升级库的隔离副本核对 [L5 分段读取](../../../../crates/gnsscope/src/workbench/comparison/experiments/indexed_tests.rs)。全段、3–5 s、58 s 至结束、仅末历元分别读出 300、11、11、1 个历元。四个窗口的流式 CSV 和 JSON 均与内存导出逐字节相同。另核对三次动态运行与真值匹配的 55、56、55 个历元，三维位置误差均方根分别为 0.710、0.979、0.743 m。

## 复验范围

产品代码为 [`ea6bbfa`](https://github.com/Sereinme/GNSScope/commit/ea6bbfa5800e4baaf15f12cdc24de39a41970a9b)。用 [#391 合入的版本](https://github.com/Sereinme/GNSScope/commit/a9af89ebb9c53f082061962035b4122aa823987c)作对照。Windows 与 Ubuntu 的[基线](https://github.com/Sereinme/GNSScope/actions/runs/52284624064)使用 [`1e4fa99` 的开发包](https://github.com/Sereinme/GNSScope/actions/runs/52260073103)，与合入版本仅差文档和截图。macOS 基线为 `acdf957`，两者在构建源码上的差异只影响 MSVC 栈预留。

三平台各测 100%、125%、150%、200% 的 Rune 离屏缩放。每档用中英文、深浅主题的四种组合，在 540 × 520、1079 / 1080 / 1081 × 700、1568 × 900 下各测八个分析页，在 490 × 400 和 744 × 488 下各测四个设置页。每档共 192 个主场景，与基线一一对应。每个平台只和本平台的原记录摘要比较，核对任务编号、来源、完成状态、配置和快照。

| 运行环境 | 程序 SHA-256 前 12 位 | 主场景 | 主场景元素 | 主场景辅助功能节点 | 另测配置、翻列、分屏 |
| --- | --- | ---: | ---: | ---: | ---: |
| macOS 27.3.1 arm64，本地优化构建 | `0a0670859957` | 768 | 420,976 | 230,776 | 80 + 64 + 48 |
| Windows Server 2022 x86_64，便携包 | `a4369fe9c69d` | 768 | 427,248 | 234,616 | 80 + 64 + 48 |
| Ubuntu 24.04 x86_64，DEB | `6e73173bfd9a` | 768 | 420,976 | 230,776 | 80 + 64 + 48 |
| 合计 | | 2,304 | 1,269,200 | 696,168 | 576 |

- [Windows 和 Ubuntu 的八组复验](https://github.com/Sereinme/GNSScope/actions/runs/52299238737)均通过。回读日志、归档校验值、每组的程序和任务摘要。三平台 2,880 份截图和控件树共 1,574,496 个元素、865,560 个辅助功能节点，布局告警和 `textCut` 均为零。逐页查看各档缩放的窄窗图，并对照断字、临界宽度、选星、配置及分屏原图。本文链接的 54 张无损 WebP 与对应截图或拼图解码后的 RGB 像素相同。
- 逐列核对 1,392 张表，含 96 组首尾往返的 192 张补充画面。105,264 个表头和读数字符串与基线一致，91,488 个数据单元与表头对齐。1,824 个翻列按钮的尺寸、可访问名称、焦点及禁用状态符合预期。连续滚动过程中允许视口边界经过列内。
- 主场景中另查可见文字的横向越窗和直属父元素越界，均为零。时间轴、相关峰和东向坐标的 1,680 对文字布局框有交叠，逐处从截图测量字形间隙，最小分别为 44.8、12.5 和 4 pt。垂直滚动区的上下边缘可显示相邻内容的一部分。
- [中间构建](https://github.com/Sereinme/GNSScope/actions/runs/52289961595)曾把参数栏宽度用于检查器，导致总览的定位摘要重复展开。[修正后](https://github.com/Sereinme/GNSScope/commit/1b2c599b5de586d61964d0f4621fae8de972b9d3)只有参数行按侧栏宽度排版，检查器按分析区宽度决定默认折叠。最终[四种目标平台的六个开发包](https://github.com/Sereinme/GNSScope/actions/runs/52294309596)通过 72 项启动、四条 0.8.0 升级及两条 Windows 自动更新检查，跳过发布。

本机 [QA](../../../qa.md) 分六批执行 38 项检查，包含两套升级库和两组健康 L5 仿真。格式及 Clippy 通过，Rust 工作区 806 项通过，默认忽略 61 项。Python 125 项通过，无跳过。桌面检查包括 12 项启动、886 次原生渲染、45 次草稿启动的 142 份控件树和 13 个历史回放场景。

按测试名核对日志，61 个默认忽略项中有 22 项在专项检查中另行通过，未重复计入工作区总数。其中包括 [CNAV 实录](../../../../crates/gnss-core/tests/cnav_config.rs)六项、L1 C/A 相关峰两项、捕获网格绘制、动态真值匹配和 L5 分段读取。G31 的 732 个复相关值与直接求和的最大绝对误差约为 `4.021 × 10⁻¹⁰`。标准网格下，串行和并行各有 22,386 份相关峰。这两次运行和关闭网格的对照运行均有 1,346 份快照和 63 个定位历元。

**未覆盖的条件。** [#11](https://github.com/Sereinme/GNSScope/issues/11) 的 2023 年 6 月 LabSat 录制缺失，四项历史捕获、跟踪、定位及性能用例未执行。真实中文输入法与候选窗、原生文件面板和读屏体验、实体显示器跨屏与 Wayland 硬件 GPU、Windows 人工单击仍分别见 [#85](https://github.com/Sereinme/GNSScope/issues/85)、[#86](https://github.com/Sereinme/GNSScope/issues/86)、[#87](https://github.com/Sereinme/GNSScope/issues/87) 和 [#363](https://github.com/Sereinme/GNSScope/issues/363)。

## 复现步骤

在仓库根目录使用 Python 3.11 或更新版本，像素检查需 Pillow。[诊断分支](https://github.com/Sereinme/GNSScope/tree/d6444718d6e5d9c51b2d218ba210e187072d409c/scripts)保留了脚本，测试工作流与延迟程序均单独管理。若本地没有该提交，先执行 `git fetch origin qa/089-visual`。下例在 macOS 上运行一档，需将 `BASE_BIN` 设为同平台基线程序的路径，`target/release/gnsscope` 为待测程序。每次用新目录。其他档位将 `scale` 换成 125、150、200。

```sh
tools=target/qa/visual-tools
root=target/qa/visual-review
scale=100
mkdir -p "$tools"
git archive d6444718d6e5d9c51b2d218ba210e187072d409c scripts | tar -x -C "$tools"
python3 -B "$tools/scripts/visual-pages.py" "$scale" --binary "$BASE_BIN" \
  --out "$root/before/visual-macos-$scale"
python3 -B "$tools/scripts/visual-pages.py" "$scale" --binary target/release/gnsscope \
  --matrix --out "$root/after/visual-macos-$scale"
python3 -B "$tools/scripts/review-visual-pages.py" "$root/after/visual-macos-$scale"
python3 -B "$tools/scripts/compare-visual-pages.py" "$root/before" "$root/after"
python3 -B "$tools/scripts/review-visual-pixels.py" "$root/before" "$root/after"
```

将 Windows 与 Ubuntu 的基线和复验归档分别解压到 `before` 和 `after` 下同名的 `visual-平台-缩放` 目录，可用同一组脚本对照。归档有保留期限，也可用两版程序在对应平台重新生成。主矩阵外的 macOS 输入与重启检查只需运行一次。

```sh
python3 -B "$tools/scripts/check-visual-settings.py" --binary target/release/gnsscope \
  --out "$root/edited" --input-dir data/qa/visual-review/edited
```
