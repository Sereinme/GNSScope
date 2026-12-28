# 0.8.9 开发验证

[选择录制和管理草稿](#选择录制和管理草稿) · [等待录制检查](#等待录制检查) · [录制文件移走后](#录制文件移走后) · [信号选择](#信号选择) · [专用视图与卫星表](receivers/README.md) · [键盘、回放与实验对照](focus/README.md) · [官网导航与触控](pages/README.md) · [Wayland 重绘与 Windows 启动](platforms/README.md)

## 整窗走查

**[第二轮逐页复验](review/README.md)** 记录了三平台四档缩放下的表格翻列、卫星标识、双语对比和配置校验。可直接查看[五种信号的最窄配置](review/docks-zh.webp)、[跟踪表修复前](review/tracking-before.webp)、[修复后](review/tracking.webp)和[末列读数](review/tracking-end.webp)。

按[首次走查](https://github.com/Sereinme/GNSScope/issues/281#issuecomment-8138248918)中的影响顺序，从选择录制到复核导出逐项验收。各节保留同尺寸的中英文对照图和复验入口。

| 操作 | 走查结果 | 验收记录 |
| --- | --- | --- |
| 新建分析、选择文件 | 原文件一直留在编辑区，唯一信号仍像可切换的整行选项。新建从空白页开始，文件操作放在文件名旁，单项显示为只读值。 | [草稿](#选择录制和管理草稿) · [信号](#信号选择) |
| 暂停、跟随、查看单星 | 专用视图的入口和表头不一致，窄窗曾重复显示跟随按钮。各视图共用任务操作，回放单独控制。状态用文字标明，单位随列或数值显示。 | [四种专用视图](receivers/README.md) |
| 整理运行、定位到同一历元 | 方向键可能误动游标。现在可在页签和分组选项中浏览后确认。另测长文件名提示、运行菜单、弹窗焦点、图表范围和 A/B 游标。 | [八页、侧栏和设置](focus/README.md#页签与回放) |
| 对照与导出 | L5 时间基准只有一项，多运行表格会随说明文字错行。现在固定基准附原因，按指标对齐表头和读数，导出后独立复算。 | [实验对照](focus/README.md#实验对照) |
| 查阅手册、选择下载 | 手机菜单触控区偏小，键盘和切换语言时容易丢失当前位置。补齐焦点、锚点和 44 × 44 CSS 像素触控区。 | [双语官网](pages/README.md) |

## 选择录制和管理草稿

[#366](https://github.com/Sereinme/GNSScope/issues/366) · [使用说明](../../../GUIDE.zh-CN.md#新建分析和继续草稿) · [Recording picker](../../../GUIDE.md#start-or-continue-a-draft)

在 macOS arm64 上用同一组 LabSat 4 录制和同名 INI，对照 0.8.8 正式应用和 0.8.9 本地优化构建。两边分别使用空任务库，窗口均为 1568 × 900。

| 操作 | 0.8.8 | 0.8.9 开发版 |
| --- | --- | --- |
| 打开 L2C 后再次点新建分析 | [仍绑定原文件](before-draft-zh.png) | [空白页，可继续或清空](../../screenshots/v089/draft-zh.png) |
| 中文浅色，选择 L2C | [换文件入口在右上角](before-recording-zh.png) | [文件名旁有更换和清空按钮](../../screenshots/v089/recording-zh.png) |
| English, dark, L2C | [Folder icon and single option](before-recording.png) | [Change file, clear draft and read-only signal](../../screenshots/v089/recording.png) |

左栏、命令面板和快捷键均进入空白页。新建会暂存本窗口内尚未提交的编辑，包括未选文件时在其他信号编辑器中输入的无效文本。入队和启动会提交该草稿。继续或清空时只处理所示的一份。清空确认默认聚焦取消，按 Esc 返回原按钮。取消换文件会保留文件名、参数、模式和焦点。重置参数会重读原文件的元数据。更换录制后，手填值或模板与 INI 冲突时禁止开始分析。

## 等待录制检查

在 macOS 27.3.1 arm64 上，从 `903987f` 的 L2C CM 历史记录（G28，5482 / 5482）复制草稿时，工作台曾停止响应。两次独立采样各有 158 / 158 个主线程样本停在查找配对 INI 的 `read_dir` 内。系统为何没有返回仍未确定，见 [#382](https://github.com/Sereinme/GNSScope/issues/382)。修复后用同一任务库的副本再次复制，确认配对 INI、GPS-L2C、10.230 Msps 和 CM 单星诊断。打开系统选择器后取消，前后 125 个系统辅助功能元素一致。

下表使用同一份 `File_L2C.dat`。左列在独立测试构建中用命名管道暂停后台读取，右列使用正常签名开发包。两列分别启动并截取同尺寸窗口。读取期间保留文件名、更换和清空操作，隐藏模板、配置和底栏的信号与采样率。配置栏和工作区均禁止提交。

| 场景 | 等待读取 | 检查完成 |
| --- | --- | --- |
| 中文浅色，540 × 520 | [更换和清空](inspection/zh-light-540-waiting.webp) | [L2C 配置](inspection/zh-light-540-ready.webp) |
| 中文浅色，1568 × 900 | [检查提示](inspection/zh-light-1568-waiting.webp) | [配对 INI 和采样率](inspection/zh-light-1568-ready.webp) |
| 英文深色，540 × 520 | [Change file and clear draft](inspection/en-dark-540-waiting.webp) | [L2C configuration](inspection/en-dark-540-ready.webp) |
| 英文深色，1568 × 900 | [Checking recording](inspection/en-dark-1568-waiting.webp) | [Paired INI and sample rate](inspection/en-dark-1568-ready.webp) |

- 中文实机窗口中连续重置，四个 `gnsscope-recording` 线程各有 167 / 167 个样本停在管道读取，主线程仍处理窗口事件。第五次请求显示重试提示。释放旧请求后，重置恢复正确的信号和采样率。再次阻塞并确认清空，迟到结果未改变空白页的 224 个系统元素。
- 英文窗口在等待时新建并继续草稿，更换文件后取消，前后 83 个系统元素一致。提交复查时切换草稿再切回，放行旧提交后仍为原来的 125 个元素，没有启动或入队。两个窗口都在读取尚未放行时正常关闭。两份隔离库及正常包的库各有四条记录，逐行摘要未变，队列为空，SQLite 完整性检查通过。
- 正常开发包与 `903987f` 对照，45 张草稿截图逐字节相同，142 份控件树中的 42,826 个元素目标位置和焦点一致。新增文件操作分组稳定窄窗焦点。125%、150%、200% 下另测 132 张截图和 732 份控件树，截图相同，无布局告警。物理显示器移动与真实拖放分别由 [#87](https://github.com/Sereinme/GNSScope/issues/87) 和 [#86](https://github.com/Sereinme/GNSScope/issues/86) 跟踪。

用 `cargo test --release --locked -p gnsscope recording::tests` 复验并发上限、迟到结果、提交复查、文件恢复和成对拖入 `.LS4` 与 INI。七项测试连续运行 40 轮通过。测试中的模拟结果在读取线程释放名额后交付，避免测试自身抢占下一次请求的名额。正常包不包含命名管道入口。

## 录制文件移走后

在 [#378](https://github.com/Sereinme/GNSScope/issues/378) 的复现版本 `9b12354` 中，L1 C/A 交错 I/Q 指向不存在的文件时仍能启动。其他信号和 CM 会把系统错误原文显示在配置区。下表用同一路径、语言、主题和窗口大小对照两个 macOS arm64 开发包。

| 场景 | 修复前 | 修复后 |
| --- | --- | --- |
| L1 C/A，中文浅色，540 × 520 | [启动按钮可用](recovery/zh-l1ca-540-before.webp) | [提示更换文件，启动禁用](recovery/zh-l1ca-540-after.webp) |
| L1 C/A，英文深色，1568 × 900 | [检查结果与按钮矛盾](recovery/en-l1ca-1568-before.webp) | [两处状态一致](recovery/en-l1ca-1568-after.webp) |
| L2C，中文浅色，1568 × 900 | [英文系统错误](recovery/zh-l2c-1568-before.webp) | [中文恢复提示](recovery/zh-l2c-1568-after.webp) |
| L2C，英文深色，540 × 520 | [系统错误码](recovery/en-l2c-540-before.webp) | [提示使用 Change file](recovery/en-l2c-540-after.webp) |

`draft` 检查在两个窗口尺寸下用中文和英文依次选择五种信号，切换到 L2C CM，取消更换，再收起配置。缺失文件时，启动按钮不能聚焦，辅助功能树标明禁用且无点击动作。换成有同名 INI 的 `File_L2C.dat` 后，提示消失，CM 模式保留，启动恢复可用。全程使用独立任务库。

Rust 测试先让文件通过校验，再将它移走并提交草稿。另测路径指向目录、后台任务和已有队列，核对内存队列、数据库中的排队顺序及历史条数。macOS 系统辅助功能检查从旧快照复制草稿，分别在 L2C 和 L1 C/A 下读取中文提示，再收起配置核对禁用状态。其他系统对话框和拖放实测见 [#86](https://github.com/Sereinme/GNSScope/issues/86)。

## 信号选择

[#365](https://github.com/Sereinme/GNSScope/issues/365) · [中文浅色 540 × 520](zh-light-540.png) · [English dark 540 × 520](en-dark-540.png)。窄窗对照均为左侧 0.8.8，右侧开发版。

在 0.8.8 中，L2C 选项宽 39.11 pt，底色横跨 246 或 524 pt。开发版将唯一可用的信号显示为只读值，辅助功能树保留名称和 INI 说明，无点击和聚焦动作。频段只表示可选择的范围。无元数据时五选项组宽 169.56 pt，L1 双选项组宽 83.09 pt。L2C 模式仍可切换，L5 新建默认严格。无法使用的 INI 会显示原因。Rust 测试另行覆盖同名 `.LS4` 和 INI 成对拖入、单一 B1I 频段、无效布局、手动输入冲突、入队、重跑和历史记录保护。

### Ubuntu 150% 缩放下的 L1 选项

在 Ubuntu 24.04 上，配对 INI 将信号限定为 L1 C/A 和 L1C。两个选项共需 83.48 pt，包含两端各 2 pt 的留白和 2 pt 的间距。[修复前](https://github.com/Sereinme/GNSScope/issues/387) L1C 下移了 26 pt，末端空出 50.77 pt。五个窗口宽度、两种语言和两个主题共 20 组均可复现，布局告警始终为空。只关闭信号选择组的自动换行后，20 组的宽度和起点均未变，组高从 54 pt 恢复到 28 pt。两项文字都在各自的按钮范围内。

| 窗口和外观 | [`f75a8fe` 旧包](https://github.com/Sereinme/GNSScope/actions/runs/52241275313) | [`69f091b` 修复包](https://github.com/Sereinme/GNSScope/actions/runs/52252263572) |
| --- | --- | --- |
| 中文浅色，540 × 520 | [两行](signal-row/zh-light-540-before.webp) | [同排](signal-row/zh-light-540-after.webp) |
| 中文浅色，1568 × 900 | [两行](signal-row/zh-light-1568-before.webp) | [同排](signal-row/zh-light-1568-after.webp) |
| 英文深色，540 × 520 | [两行](signal-row/en-dark-540-before.webp) | [同排](signal-row/en-dark-540-after.webp) |
| 英文深色，1568 × 900 | [两行](signal-row/en-dark-1568-before.webp) | [同排](signal-row/en-dark-1568-after.webp) |

[缩放复验](https://github.com/Sereinme/GNSScope/actions/runs/52256573008)使用 Windows Server 2022 便携包和 Ubuntu 24.04 DEB 内的程序。本地 macOS arm64 签名包执行[相同脚本](https://github.com/Sereinme/GNSScope/blob/fbb83e37d442a4dcc606eef791b2d464a5dcfc29/scripts/scaled-drafts.py)。三个平台使用相同的生成输入和配对 INI，在 125%、150%、200% 下分别测试 540 × 520、1079 / 1080 / 1081 × 700 和 1568 × 900。检查范围是 Rune 离屏渲染。实体显示器缩放和跨屏移动见 [#87](https://github.com/Sereinme/GNSScope/issues/87)。

- 修复包共 396 次启动、2,880 份控件树，布局告警为零。216 次设置和草稿操作检查空白、双选项、单项只读、文件缺失、取消和恢复。180 次键盘操作中，Tab 进入已选项，End 和 Home 只移焦，Enter 和空格改变选择。逐步核对焦点框、选中标记以及辅助功能树中的名称、角色和状态。另有 20 次旧包对照、176 份控件树，单独计数。
- `cargo test --release --locked -p gnsscope signal_choices_stay_on_one_line_at_fractional_scale` 覆盖两个和五个可选信号。[草稿检查](../../../scripts/check-analysis-draft.py)逐个检查同排。[打包检查](../../../scripts/check-release-smoke.py)从 0.8.9 起在每个包中打开带同名 INI 的 L1 录制，等待元数据加载完毕，检查两项的坐标和顺序。

## 复验

[原生检查脚本](../../../scripts/check-analysis-draft.py)重放九组拖放和布局场景及五组模拟选文件场景。中文、英文各配浅色和深色，窗口为 540 × 520、1079 / 1080 / 1081 × 700 和 1568 × 900。每种组合都检查空白、L1、L5 和 L2C 四个状态。0.8.8 共 38 次启动、98 份控件树。最初的草稿开发版加入键盘、命令面板和冲突修复，合计 41 次启动、110 份控件树。补充文件移走和恢复场景后，开发版共 45 次启动、142 份控件树。各轮控件树告警均为零，均未写入分析记录。

```sh
cargo build --release --locked -p gnsscope
python3 -B scripts/qa.py --plan draft --previous "$GNSSCOPE_088"
python3 -B scripts/qa.py draft --previous "$GNSSCOPE_088"
python3 -B scripts/qa.py source desktop history l1-clock l2c-full ls4 l5 l5-archive
```

`GNSSCOPE_088` 指向 0.8.8 的可执行文件。只验当前构建时省略 `--previous` 及其参数。输入与额外依赖见 [QA 指南](../../qa.md)。

| 可执行文件 | SHA-256 |
| --- | --- |
| 0.8.8 macOS arm64 正式应用 | `cb247403b124fcebd5dada6efd8ec81ea6588608ff64d745d49b7c358505f345` |
| 0.8.9 草稿和信号选择开发构建 | `e077b9083980745259ed3c002163421dbfbb2c28929264c24aaf7abec84c5141` |
| 0.8.9 文件移走复现包 `9b12354` | `f15815274404fb222af928028dcccea8feedb2f8280ca6a879719064a0a27b03` |
| 0.8.9 文件移走修复包 | `87b245bd0a24dbc60110ecf0de9576be6b6214d40f19ebcfafb166c7a3668af2` |
| 0.8.9 录制检查修复包 | `677b0019ed56529a454d76657fdf364e1fd045951a0b428a25d65c12cd229577` |
| 0.8.9 仅用于模拟读取阻塞的测试包 | `4101f7f55482696a3eeb95fa7d1b0a984c4f51ed18751a9fe5a8c6dda051995f` |

录制检查修复后，Rust 工作区 796 项、Python 115 项、格式和 Clippy 通过。Rust 默认忽略 61 项，Python 无跳过。另行通过 CTTC 5 项、原生 LS4 配对 3 项和 L1 动态 1 项。CTTC 和 LabSat 4 的八组串并行结果与正式 0.8.8 一致。[#11](https://github.com/Sereinme/GNSScope/issues/11) 缺少 2023 年 6 月录制，四项用例未执行。正常开发包通过启动检查 11 项和原生渲染 884 项。与 `903987f` 对照，467,502 个元素的目标位置和焦点一致，589 张截图逐字节相同。其他场景含随执行时间变化的记录时间和悬停提示。

最初的草稿和信号选择开发构建通过启动检查 11 项、Rune 原生渲染 866 项，以及历史、队列、回放、实验导出、三组 LS4 配对和 L5 归档检查。`source` 通过 Rust 700 项、Python 112 项、格式和 Clippy，Rust 默认忽略 14 项，Python 无跳过。

- L1 C/A 分别检查无日期、手动参考周、指定录制日期、自动识别和周号冲突。每组对照 1,346 份快照和 63 个定位历元。
- L2C 实录 549 个历元中 334 个有定位解。4,392 行导出与独立运行的接收机逐项核对 48 个字段，另通过 33 项反例检查。
- L5 实录每种策略导出 1,800 行。严格策略拒绝了 1,002 条带不健康标志的观测，没有定位解。研究和 L1 参考策略各有 167 个定位历元，仅用于离线策略对照。
