# 0.8.9 开发验证

[专用视图与卫星表](receivers/README.md)

## 选择录制和管理草稿

[#366](https://github.com/Sereinme/GNSScope/issues/366) · [使用说明](../../../GUIDE.zh-CN.md#新建分析和继续草稿) · [Recording picker](../../../GUIDE.md#start-or-continue-a-draft)

在 macOS arm64 上用同一组 LabSat 4 录制和同名 INI，对照 0.8.8 正式应用和 0.8.9 本地优化构建。两边分别使用空任务库，窗口均为 1568 × 900。

| 操作 | 0.8.8 | 0.8.9 开发版 |
| --- | --- | --- |
| 打开 L2C 后再次点新建分析 | [仍绑定原文件](before-draft-zh.png) | [空白页，可继续或清空](../../screenshots/v089/draft-zh.png) |
| 中文浅色，选择 L2C | [换文件入口在右上角](before-recording-zh.png) | [文件名旁有更换和清空按钮](../../screenshots/v089/recording-zh.png) |
| English, dark, L2C | [Folder icon and single option](before-recording.png) | [Change file, clear draft and read-only signal](../../screenshots/v089/recording.png) |

左栏、命令面板和快捷键均进入空白页。新建会暂存本窗口内尚未提交的编辑，包括未选文件时在其他信号编辑器中输入的无效文本。入队和启动会提交该草稿。继续或清空时只处理所示的一份。清空确认默认聚焦取消，按 Esc 返回原按钮。取消换文件会保留文件名、参数、模式和焦点。重置参数会重读原文件的元数据。更换录制后，手填值或模板与 INI 冲突时禁止开始分析。

## 信号选择

[#365](https://github.com/Sereinme/GNSScope/issues/365) · [中文浅色 540 × 520](zh-light-540.png) · [English dark 540 × 520](en-dark-540.png)。窄窗对照均为左侧 0.8.8，右侧开发版。

在 0.8.8 中，L2C 选项宽 39.11 pt，底色横跨 246 或 524 pt。开发版将唯一可用的信号显示为只读值，辅助功能树保留名称和 INI 说明，无点击和聚焦动作。频段只表示可选择的范围。无元数据时五选项组宽 169.56 pt，L1 双选项组宽 83.09 pt。L2C 模式仍可切换，L5 新建默认严格。无法使用的 INI 会显示原因。Rust 测试另行覆盖同名 `.LS4` 和 INI 成对拖入、单一 B1I 频段、无效布局、手动输入冲突、入队、重跑和历史记录保护。

## 复验

[原生检查脚本](../../../scripts/check-analysis-draft.py)重放九组拖放和布局场景及五组模拟选文件场景。中文、英文各配浅色和深色，窗口为 540 × 520、1079 / 1080 / 1081 × 700 和 1568 × 900。每种组合都检查空白、L1、L5 和 L2C 四个状态。0.8.8 共 38 次启动、98 份控件树。开发版加入键盘、命令面板和冲突修复，合计 41 次启动、110 份控件树。两边控件树告警均为零，均未写入分析记录。系统文件对话框和鼠标拖放实机检查见 [#86](https://github.com/Sereinme/GNSScope/issues/86)。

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

同一构建通过启动检查 11 项、Rune 原生渲染 866 项，以及历史、队列、回放、实验导出、三组 LS4 配对和 L5 归档检查。`source` 通过 Rust 700 项、Python 112 项、格式和 Clippy，Rust 默认忽略 14 项，Python 无跳过。

- L1 C/A 分别检查无日期、手动参考周、指定录制日期、自动识别和周号冲突。每组对照 1,346 份快照和 63 个定位历元。
- L2C 实录 549 个历元中 334 个有定位解。4,392 行导出与独立运行的接收机逐项核对 48 个字段，另通过 33 项反例检查。
- L5 实录每种策略导出 1,800 行。严格策略拒绝了 1,002 条带不健康标志的观测，没有定位解。研究和 L1 参考策略各有 167 个定位历元，仅用于离线策略对照。
