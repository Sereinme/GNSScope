# Wayland 重绘与 Windows 启动

[返回 0.8.9 开发验证](../README.md) · [Wayland 残影 #389](https://github.com/Sereinme/GNSScope/issues/389) · [Windows 栈溢出 #390](https://github.com/Sereinme/GNSScope/issues/390)

## Wayland 画面与焦点

旧版在新建分析时仍能看到上一条记录的时间轴。按 Enter 打开清空确认框后，AT-SPI 已把焦点移到「取消」，屏幕上却看不到对话框。静置五秒，画面依旧。只检查控件树或三张连续相同的截图，都会漏掉这个问题。

下表截取[同一轮对照](https://github.com/Sereinme/GNSScope/actions/runs/52261738118)中首次稳定的窗口画面。两边均使用 Ubuntu 24.04.5、Sway、默认 CPU 绘制及 1568 × 900 窗口。每个状态都在额外移动指针前取图。链接指向从合成器原图无损裁出的工作台。

| 操作 | [旧包 `69f091b`](https://github.com/Sereinme/GNSScope/actions/runs/52252263572) | [修复包 `acdf957`](https://github.com/Sereinme/GNSScope/actions/runs/52258379949) | 修复后的焦点 |
| --- | --- | --- | --- |
| 回放中按 Ctrl+N | [上次分析仍在背景中](blank-before.webp) | [空白草稿](blank.webp) | 选择录制文件 |
| 用系统面板选入 L2C | [选文件按钮覆盖参数](first-before.webp) | [输入、质量和配置](first.webp) | 更换文件 |
| 在「清空草稿」按 Enter | [仍是原草稿](confirm-before.webp) | [显示文件名和确认选项](confirm.webp) | 取消 |
| 选中清空并确认 | [仍有弹窗和文件名](cleared-before.webp) | [与新建逐像素相同](blank.webp) | 选择录制文件 |

### 帧回调和空闲停绘

[旧版 Rune](https://github.com/anomalyco/rune/blob/17fec8d01a98ea09cb7b5a519545d8f710b4724c/crates/rune/src/window/linux/cpu_frame.rs#L414-L422) 在合成器控制绘制时序时，提交 CPU 帧后没有继续请求重绘。[Rune #3133](https://github.com/anomalyco/rune/pull/3133) 补上请求。工作区和桌面依赖统一使用 [`75cb4df`](https://github.com/anomalyco/rune/blob/75cb4df281b5a16d7f306a98e3a4e2721ff2d36a/crates/rune/src/window/linux/cpu_frame.rs#L462-L475)。过渡结束后仍停绘。

[测试脚本](https://github.com/Sereinme/GNSScope/blob/4bcf0093ac4183d0501de34428400b1952b774e7/scripts/linux-dialogs.py)先等 AT-SPI 状态稳定，再以至少 350 ms 的间隔截取连续三张相同画面。静置五秒后再截一次，最后把指针移入空白处再移出，不点击。通过 `WAYLAND_DEBUG=client` 的 `get_xdg_surface` 确定主表面。从按键按下或选文件后键盘焦点返回开始，统计至指针进入窗口。每格的 `.frame()`、缓冲区挂接、`.commit()` 和对应 `wl_callback.done` 的次数相同。

| 包和绘制条件 | 新建 | 选入 | 打开确认框 | 确认清空 | 最后一次回调至指针移入的最短间隔 |
| --- | ---: | ---: | ---: | ---: | ---: |
| 旧包，默认 CPU | 2 | 1 | 1 | 1 | 7.27 s |
| 修复包，默认 CPU | 47 | 45 | 47 | 47 | 6.53 s |
| 修复包，两个输出均为 60 Hz，CPU | 46 | 45 | 46 | 47 | 6.49 s |
| 修复包，系统关闭动画，CPU | 14 | 12 | 13 | 13 | 7.06 s |
| 修复包，wgpu Vulkan，llvmpipe | 39 | 44 | 34 | 37 | 6.51 s |

旧包四处都要移动指针才会改变画面。[此前的对照](https://github.com/Sereinme/GNSScope/actions/runs/52255576754)中，单独指定 60 Hz 也会复现。修复包四组的首次稳定画面、五秒静置画面和移入移出后的画面逐像素一致。三组 CPU 各 23 张稳定截图跨组逐字节相同。关闭动画时，`gsettings` 和 GTK 门户都返回 `false`，四次操作的末次回调在 200.7–229.4 ms 内到达。Vulkan 使用软件驱动，硬件 GPU 未测。

### 文件面板、拖放和跨屏

每组使用独立的示例任务库。修复包的四组 Wayland 和一组 X11 各完成 11 次系统打开或保存，以及两次独立 GTK 应用发起的拖放。取消更换保留 L2C 草稿，取消清空返回「清空草稿」。奇数长度的 I/Q 和误选 INI 均阻止启动，重新选入配对录制后恢复。导出到只读目录收到错误 13，恢复权限后同名重试成功。每份 CSV 均为 960 行数据、20 列、206,858 字节，与独立导出及[旧版 X11](https://github.com/Sereinme/GNSScope/actions/runs/52248745203)逐字节一致。程序正常退出，六份输入及已完成记录的摘要未变，队列为空。

Wayland 禁用 XWayland。每组 59 次窗口观测均为 `xdg_shell`。回放、[L2C 草稿](draft-display-2.webp)各从 1740 × 1060 的 1× 输出移到 3480 × 2120 的 2× 输出再返回。合成器依次报告 `preferred_scale` 为 120、240、120、240、120。去掉临时提示后，跨屏前后的 353 个回放元素和 225 个草稿元素分别一致。AT-SPI 在回放中报告总览和检查器页签为 `selected`，信号与模式的单选按钮仍用 `checked`。

[默认 CPU 追加复验](https://github.com/Sereinme/GNSScope/actions/runs/52264155104)关闭 Sway 的指针自动移位，取消或拖放后也不主动移动指针。四个关键画面分别提交 45、45、45、46 帧，最后一次回调后至少 6.65 秒没有新提交。新建和清空、取消清空前后、两次打开确认框的整屏图像分别一致。取消选文件或更换时，差异限于按钮焦点框和快捷键提示。两次拖放和用面板选择同一文件的结果，除[软件光标所在的两块 16 × 23 像素区域](https://github.com/Sereinme/GNSScope/blob/ef2d36ce4f80f48b3373560e43d12f3b80fe1185/scripts/linux-dialogs.py#L436-L453)外逐像素一致。取消选入、取消更换和取消清空后，焦点分别回到选择录制文件、更换文件和清空草稿。

## Windows 旧库恢复

[更新 Rune](https://github.com/Sereinme/GNSScope/actions/runs/52256810008/job/161600977768) 和[修正离屏设置页](https://github.com/Sereinme/GNSScope/actions/runs/52258379949/job/161606029636)后，Windows Server 2022 的两次构建都在 0.8.0 升级后的首次离屏启动 `upgraded` 退出。退出码均为 `3221225725`（`0xC00000FD`），标准错误记录 `thread 'main' … has overflowed its stack`。此时还没有执行 [#363](https://github.com/Sereinme/GNSScope/issues/363) 的标题栏操作。

[独立对照](https://github.com/Sereinme/GNSScope/actions/runs/52264935230/job/161627569086)使用 `1e4fa99` 的便携程序和同一份 0.8.0 任务库的副本。按 1、8、2、4、1、8 MiB 的顺序分别启动。8 MiB 使用包内原文件。其余副本通过 MSVC `editbin` 修改栈预留，逐字节检查只允许 PE 校验和与栈预留量有变化。初始提交均为 4 KiB。[对照脚本](https://github.com/Sereinme/GNSScope/blob/911481f0a56823dca157d6c9472b339820c70496/scripts/stack-comparison.py)在每次启动前和试验结束后检查原库摘要。

| 栈预留 | 离屏升级、重启和关于页 | 普通桌面打开旧库 |
| --- | --- | --- |
| 1 MiB | 两次均在首次启动时栈溢出 | 通过 |
| 2 MiB | 通过 1 次 | 未测 |
| 4 MiB | 通过 1 次 | 未测 |
| 8 MiB | 通过 2 次 | 通过 |

四组成功的离屏检查在首次启动和重启时均恢复[中文浅色跟踪页](windows-tracking.webp)、G16 和 `T + 4.100 s`。八张工作台截图逐字节一致，四张关于页截图也一致。桌面两组均通过工作台与设置的窗口操作、32 和 128 像素图标以及中文 UI Automation 检查。已完成记录摘要保持不变，队列为空。此次对照只在离屏恢复中复现了溢出，不能据此推断其他工作负载的最小栈需求。

[构建脚本](../../../../crates/gnsscope/build.rs)只为 MSVC 下的 `gnsscope` 指定 `/STACK:8388608`，为更复杂的视图保留余量。初始提交量仍由链接器决定。0.8.9 起，打包检查从安装版和便携版读取 PE32+ 头，拒绝预留不足 8 MiB 的程序。另测旧版的 1 MiB、截断文件和错误类型。旧版本准备流程和升级断言不变。

### 标题栏和系统文件面板

[Windows 打包检查](https://github.com/Sereinme/GNSScope/actions/runs/52260073103/job/161611634624)在 DPI 96 下分别以两种松开路径检查两种包。共完成 40 次操作，32 次按钮命中与投递均成功。工作台和设置的客户区从 1568 × 900 和 744 × 488 最大化至 1024 × 728，再恢复原位置与尺寸。设置还原为 203–204 ms。两包的七种图标尺寸均通过，20 张渲染截图与 `903987f` 的[第二轮](https://github.com/Sereinme/GNSScope/actions/runs/52233464560/attempts/2)逐字节相同。

[系统输入对照](https://github.com/Sereinme/GNSScope/actions/runs/52265460577)另起四个进程，将工作台调到虚拟屏幕内的 960 × 664。核对前台窗口和指针下的窗口后，以 `SendInput` 单击。32 次单击和 8 次最小化后的重新显示均通过。设置还原为 219–312 ms，工作台还原为 203–218 ms。四次工作台重新显示后均先恢复前台焦点，再点击关闭。

[系统面板和拖放](https://github.com/Sereinme/GNSScope/actions/runs/52264935574)中，两包各通过 11 次打开或保存、两次跨应用拖放和 21 份 UI Automation 快照。总览、跟踪、返回总览三次读到八个分析页签，只有当前页签选中。取消打开和保存后 292 个元素保持一致。不可写目录由系统面板拦截，拒绝改存其他位置后恢复目录权限，原名导出成功。取消更换、从错误恢复和拖入配对文件后，167 个 L2C 草稿元素一致。清空确认默认聚焦取消。

## macOS 系统页签和文件面板

托管 macOS 15 arm64 的[首次查询](https://github.com/Sereinme/GNSScope/actions/runs/52260948331)在设置窗口读到空内容组，截图已显示「常规」。[XCTest 复验](https://github.com/Sereinme/GNSScope/actions/runs/52262322782)打开设置只点击一次，等待辅助功能树提供全部页签。第二次查询已能读取四项。工作台从总览切至跟踪再返回，设置从常规依次切到外观、更新、关于再返回。八组共 44 个系统页签值逐一核对，每组仅当前项为 1。回放游标保持 `T + 4.000 s`。八次 `NSOpenPanel` 包含五次确认和三次取消，另有两次跨应用 AppKit 拖放。退出后历史摘要、队列和输入均未改变。

[保存面板复验](https://github.com/Sereinme/GNSScope/actions/runs/52263617148)先取消 `NSSavePanel`，再将同一条示例记录导出为 `导出 目录/观测 数据.csv`。[追加只读目录测试](https://github.com/Sereinme/GNSScope/actions/runs/52264935925)时，系统拒绝了 XCTest 进程更改目录权限的请求，测试在点击保存前中止。

[`1e4fa99` 的同名重试](https://github.com/Sereinme/GNSScope/actions/runs/52265942287)改由创建空目录的进程设置权限。在面板中确认目录和文件名后，将目录改为 `0555` 再点击保存。工作台显示 `Permission denied (os error 13)`，目录保持为空。改回 `0755` 后选择相同路径，导出成功，错误提示消失。取消保存、失败和成功后，键盘焦点都回到总览，游标保持 `T + 4.000 s`。本轮核对 53 张截图、55 份系统控件树及 44 个页签值。六份输入和已完成记录摘要未变，队列为空，程序正常退出。

另在本机隔离库中通过系统辅助功能接口切换语言，工作台和设置都显示中文，回放游标未变。退出后 SQLite 完整性检查通过，已完成记录摘要未变，队列为空。

## 三平台导出和缩放

各系统面板导出的 CSV 均与同平台的参考文件逐字节相同，每份含 960 行数据、20 列。macOS、Windows 和 Linux 依次为 206,855、206,857 和 206,858 字节。以 macOS 为参照，Windows 有 14 个单元格、Linux 有 7 个单元格的浮点尾数不同。差异限于方位角、高度角、多普勒频率和载噪比，最大绝对差为多普勒频率的 6 × 10⁻¹³ Hz。示例数据用于核对导出流程，实录定位另行验证。

[Windows 便携包和 Ubuntu DEB](https://github.com/Sereinme/GNSScope/actions/runs/52264935173)使用 `1e4fa99`，本地 macOS arm64 签名包使用 `acdf957`。三个平台使用相同输入，在 125%、150%、200% 下分别检查中英文和深浅主题。工作台尺寸为 540 × 520、1079 / 1080 / 1081 × 700 和 1568 × 900，设置为 744 × 488。以下均为 Rune 离屏检查。

| 检查 | 启动次数 | 控件树 | 结果 |
| --- | ---: | ---: | --- |
| 设置和草稿 | 216 | 1,296 | 1,080 次同时显示更换与清空，按钮同高且文字完整。文件缺失或取消更换后保留错误提示。 |
| 信号组键盘操作 | 180 | 1,584 | Tab 进入当前项，End 和 Home 只移动焦点，Enter 和空格确认。焦点框、选中标记和辅助功能状态分别核对。 |
| [侧栏隐藏与恢复](https://github.com/Sereinme/GNSScope/blob/132583f127870fefaf5f4998031d106d21a24668/scripts/scaled-drafts.py#L183-L219) | 180 | 900 | 选中 L1C，依次切换配置、运行记录、运行记录、配置。首尾布局一致，文件和选择保留。两处按钮声明的展开状态、动作及受控区域与实际显示一致。 |

合计 576 次启动、3,780 份控件树、1,119,072 个元素，布局告警为零。前两组的 396 张截图与 [Rune 更新前的同一组场景](https://github.com/Sereinme/GNSScope/actions/runs/52256573008)逐字节相同。另在 Ubuntu 150% 使用旧包 `f75a8fe` 做 20 次对照，176 份控件树均复现 [L1C 下移 26 pt](../README.md#ubuntu-150-缩放下的-l1-选项)。本轮新包均同排，组高 28 pt。

## 开发包和复验范围

[`1e4fa99` 四平台构建](https://github.com/Sereinme/GNSScope/actions/runs/52260073103)使用 Rust 1.101.0。六包各 12 项启动、四条 0.8.0 升级和 Windows 从 0.8.7 走两条自动更新路径均通过，发布跳过。两个 DMG 均首次创建成功，另行只读挂载后检查架构、签名和版本。下表为包内程序的 SHA-256。Linux 和 macOS arm64 的程序与 `acdf957` 对应包中用于系统面板检查的程序相同。

| 系统 | 包 | 程序 SHA-256 |
| --- | --- | --- |
| macOS 15 arm64 | DMG | `7598d991effe3c4f3d7f745483a7dd532940dfe9f4e9df69a1a508223a3d2597` |
| macOS 15 x86_64 | DMG | `a9fc727eb0c8c202910e74543ea5fd66b0dc2c15f82a8271b08c181f732ed296` |
| Windows Server 2022 x86_64 | 安装版、便携版 | `5b24d21a1b1aa789531b82505f3fbb6493bbfe17a08a2ad2799e51acf68d02d3` |
| Ubuntu 24.04 x86_64 | DEB、tar.gz | `b53e360fedb345357e5f6ade17ee3ef1b6cba6611c69b5c9a46eb04204a40d6b` |

## 离屏设置页与本地回归

新版 Rune [只在可见窗口查找等待目标](https://github.com/anomalyco/rune/blob/75cb4df281b5a16d7f306a98e3a4e2721ff2d36a/crates/rune/src/tooling/headless/windows.rs#L702-L706)。直接点击隐藏的设置页可能成功，带 `wait_s` 的相同操作却超时。`e65ba70` 的 20 组复现用例在 `acdf957` 上全部通过。[窗口初始化](../../../../crates/gnsscope/src/preferences.rs)仅在离屏且显式指定 `--window settings` 时显示设置。桌面启动时仍隐藏设置窗口。[打包检查](../../../../scripts/check-release-smoke.py)从 0.8.9 起等待中文选项出现，0.8.8 正式应用原有的 11 项检查仍通过。

在 macOS arm64 上用 `acdf957` 本地签名包对照 `69f091b`。884 份原生渲染共 467,502 个元素，位置、焦点、控件选择和顺序一致，布局告警为零。555 对图片逐字节相同，280 对仅在文字区域有差异。其余 49 对涉及记录时间和提示框 15 对、图标及过渡帧 30 对、图表 4 对。辅助功能树共 240,335 个节点，4,940 个页签保留选中状态并移除重复的勾选状态。七个带时间的提示框边界随文字宽度改变。

45 次草稿启动中，44 张截图相同，另一张相差「选择录制文件」的悬停提示。V01 和 V02 旧库分别有 5 条和 1 条记录，每库 6 个 L5 归档文件，摘要均与原基线一致。另行核对 112 对 CSV，内容逐字节相同。L2C 为 549 个历元、4,392 行 × 48 字段，33 个反例均通过。L5 不健康样本在默认 `strict` 下无定位，离线研究用的 `research` 与 `l1_reference` 各 167 次。归档写入故障的 29 项检查通过。

`1e4fa99` 的格式、Clippy、Rust 工作区 798 项和 Python 125 项通过。Rust 默认忽略 61 项，Python 无跳过。单独运行的捕获网格绘制和 LabSat 4 跟踪相关剖面两项通过。关闭剖面、并行及串行采集剖面三种方式都得到 1,346 个历元和 63 次定位。

`acdf957` 另行通过 CTTC 5 项、LS4 配对 3 项和 L1 动态 1 项。八组串并行结果的 22 个字段分别与 0.8.8 一致。[#11](https://github.com/Sereinme/GNSScope/issues/11) 缺少 2023 年 6 月的录制，四项历史用例未执行。

以上托管桌面、虚拟输出、离屏渲染和本机辅助功能接口分别记录。实体设备上的[文件操作](https://github.com/Sereinme/GNSScope/issues/86)、[跨屏缩放](https://github.com/Sereinme/GNSScope/issues/87)、[Windows 人工单击](https://github.com/Sereinme/GNSScope/issues/363)及人工读屏仍待补充。
