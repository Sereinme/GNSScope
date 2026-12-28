# 0.8.9 开发验证

[选择录制和管理草稿](#选择录制和管理草稿) · [录制文件移走后](#录制文件移走后) · [信号选择](#信号选择) · [专用视图与卫星表](receivers/README.md) · [键盘、回放与实验对照](focus/README.md) · [官网导航与触控](pages/README.md)

## 整窗走查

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

最初的草稿和信号选择开发构建通过启动检查 11 项、Rune 原生渲染 866 项，以及历史、队列、回放、实验导出、三组 LS4 配对和 L5 归档检查。`source` 通过 Rust 700 项、Python 112 项、格式和 Clippy，Rust 默认忽略 14 项，Python 无跳过。

- L1 C/A 分别检查无日期、手动参考周、指定录制日期、自动识别和周号冲突。每组对照 1,346 份快照和 63 个定位历元。
- L2C 实录 549 个历元中 334 个有定位解。4,392 行导出与独立运行的接收机逐项核对 48 个字段，另通过 33 项反例检查。
- L5 实录每种策略导出 1,800 行。严格策略拒绝了 1,002 条带不健康标志的观测，没有定位解。研究和 L1 参考策略各有 167 个定位历元，仅用于离线策略对照。
