# 键盘、回放与实验对照

[#372](https://github.com/Sereinme/GNSScope/issues/372) · [整窗走查](../README.md#整窗走查) · [Rune 控件约定](../../../ui-architecture.md#shared-rune-controls) · [复验准备](../../../qa.md)

## 页签与回放

在同一条 LabSat 4 L1 C/A 记录上暂停，选择 G31 和第 901 个历元（样本 536860170，52.479 s）。焦点位于**跟踪**页签时按一次 `→`。改前回放前进至 52.626 s，G31 的 C/N₀ 从 46.7 变成 46.2 dB-Hz。改后焦点移到**导航**，仍显示跟踪页，按回车才切页。切页后样本、卫星和暂停状态不变。

对照图均来自 macOS arm64 优化构建。宽图上方、窄图左侧是 [#370 合入后](https://github.com/Sereinme/GNSScope/commit/9a17109d1b4e4c8fb0fc345c862ad66890d2a195)的工作台，另一侧为本次改动。两侧使用独立任务库、同一初始状态和同一组操作。截图按原始像素无损拼接。

| 同一操作 | 窗口 | 改后检查点 |
| --- | --- | --- |
| [Tracking，按 `→`](tabs-en.webp) | 1568 × 900 | 选中底色留在 Tracking，焦点框移到 Navigation |
| [跟踪，按 `→` 再按回车](navigation-zh.webp) | 1568 × 900 | 导航页、时间轴和检查器均保留 G31 所在历元 |
| [跟踪指标，按 `→`](metric-zh.webp) | 540 × 520 | 聚焦多普勒，曲线仍为 C/N₀ |
| [检查器，按 `→`](inspector-zh.webp) | 540 × 520 | 聚焦配置，继续显示检查器读数。固定快照按钮单独聚焦 |
| [外观，按 `←`](theme-zh.webp) | 490 × 400，2× | 聚焦浅色，勾选仍在深色。确认后才修改偏好 |
| [Compare，设为参考](compare-en.webp) | 540 × 520 | 同一记录同时作为 A 和 B，六项差值为零。指标、单位与数字分列 |

[中文浅色八页](pages-zh.webp) · [English dark, eight pages](pages-en.webp) · [G16 弱跟踪](weak-zh.webp)

每个构建各检查 112 个桌面场景。八页、两侧栏、跟踪指标和页签覆盖中英文、深浅色、540 × 520 和 1568 × 900。设置另测 490 × 400 和 744 × 488，均为 2×。检查控件树与辅助功能树中的焦点、选中状态和标签。28 个跟踪场景中，G31 在选星区、跟踪读数和检查器等位置保持同色，深色为 `#c3aae7`，浅色为 `#6e459d`。选中星另有边框和表格底色。

G16 在 5.009 s（样本 51242070）仍有 21 点实测相关峰，检查器显示弱跟踪，`Δ ratio` 显示 `—`，图下说明未确认锁定，SQM 不可用。下一历元 5.010 s（样本 51252300）恢复锁定，读数为 `-0.18132`。六组相关峰检查及五步键盘回放通过，核对了 66 行相关器和 4,038 行 SQM 导出。

## 实验对照

| 同一操作 | 窗口 | 改后检查点 |
| --- | --- | --- |
| [选入 L5 与 L2C，指定 G28](l5-zh.webp) | 540 × 520 | 时间基准只读，保留原因、起止秒数和公共区间操作。辅助功能树无可点击或聚焦的单项按钮 |
| [查看两次运行统计](mixed-en.webp) | 1568 × 900 | 严格策略说明占用额外一行时，表头和同名指标仍逐行对齐。缺测保留 `—` |
| [三条 L2C 记录，以 #5 为基线](baseline-en.webp) | 540 × 520 | `Δ #5` 只标在差值列上。数字与列头右边缘对齐，各次运行顺序堆叠 |

L5 与 L2C 以 #1 为基线，输入 54–60 s，实际公共区间截至 59.962557 s。G28 分别有 31 和 30 个 C/N₀ 读数。只比较距各自文件起点的时间，未验证共钟，不做跨运行 L5 位置配对或联合定位。L2C 对照以 #3 的副本作为 #5、#6，检查 50–80 s 的 151 个配对历元及重启恢复。副本用于检查界面与基线选择，不能视为三次独立测量。

每个构建各检查 32 个实验对照场景。改后逐项核对表头和 17 行指标，宽窗同名行的纵坐标一致，窄窗逐次排列。另在 640、952、1080、1140 和 1452 pt 及各自前后 1 pt 复验 60 个场景，覆盖侧栏出现和一至三列切换。使用英文深色 1× 与中文浅色 2×。共 144 对改前改后截图和 60 个边界场景，控件树均无布局告警。三套任务库共 10 条运行记录、一条 L5 归档绑定和六个归档文件与原始副本一致。

## 复验

| 可执行文件 | SHA-256 |
| --- | --- |
| 改前 | `1c59133b6ff6cff10a1967b8bd747398ecf61270467eec4bbcec519fcc02900d` |
| 改后 | `f469148170ecb84553764e8d0970c005bb74e1eddf14641539c9bc3a711c5e31` |

```sh
cargo build --release --locked -p gnsscope
python3 -B scripts/qa.py source desktop draft history l5-strict cnav-tuning cnav-quality
python3 -B scripts/qa.py profile --profile-library "$REPLAY_LIBRARY"
python3 -B scripts/qa.py l2c-ui --l2c-library "$L2C_LIBRARY"
python3 -B scripts/qa.py component-ui b1i-fgi-ui --component-results "$COMPONENT_RESULTS"
python3 -B scripts/qa.py l1c-skydel-ui --component-results "$SKYDEL_RESULTS"
```

`REPLAY_LIBRARY` 和 `L2C_LIBRARY` 分别来自已完成的 `replay` 和 `l2c` 检查。上面的回归包含[实录键盘操作](../../../../scripts/check-tracking-profile.py)、[L2C 表格与重启](../../../../scripts/check-u3-workspace.py)和 [L5 对照](../../../../scripts/check-l5-workbench.py)。截图另按上表的步骤采集。

- 19 项检查全部通过。格式和 Clippy 通过，Rust 707 项通过、14 项默认忽略，Python 114 项通过、无跳过。Rune 运行时另测减少动态效果、双栏作用域、文本编辑、辅助功能点击和设置恢复。
- 启动 11 项，原生渲染 866 项。草稿 41 次启动、110 份控件树，回放 13 项无跳过，L2C 交互 176 份控件树。批量导出复核 770 行和 10 张图，HTML 报告按两次运行的 327 和 211 个历元复算。
- L5 严格策略、CNAV 参数和质量分别启动 23、34 和 18 次。B1I 与 L1C 共用检查启动 36 次，芬兰 B1I 实录与 Skydel L1C 各启动 3 次。接收机、数据库格式和归档格式没有改动。
- [官网](../pages/README.md)更新双语说明后用 v0.8.8 的正式发行数据重建。三个单元测试、Chromium 和 WebKit 共 384 组布局、桌面键盘、模拟触控及 Chromium 上的 24 个 axe 场景通过。

本次仅验证开发构建。系统文件对话框和实体屏幕缩放分别由 [#86](https://github.com/Sereinme/GNSScope/issues/86) 和 [#87](https://github.com/Sereinme/GNSScope/issues/87) 跟踪。缺少 [#11](https://github.com/Sereinme/GNSScope/issues/11) 的 2023 年 6 月录制，未执行该组四项历史测试。
