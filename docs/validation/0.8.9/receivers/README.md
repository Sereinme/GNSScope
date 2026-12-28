# 专用视图与卫星观测量

[#370](https://github.com/Sereinme/GNSScope/issues/370) · [开发验证](../README.md) · [L2C 交互回归](../../../../scripts/check-l2c-interaction.py)

两边分别使用 macOS arm64 的优化构建、独立任务库和相同输入。宽图上方、窄图左侧为 #369 合入后的工作台，下方或右侧为本次改动。图像按原始像素拼接。实录重新计算时，侧栏的保存时间会随运行变化。

| 对照 | 窗口 | 复查位置 |
| --- | --- | --- |
| [L2C 中文浅色](l2c-zh.webp) | 1568 × 900 | 首次定位，历元 216。对齐表头和数字，标出各星 C/N₀，保留 σρ |
| [L2C English dark](l2c-en.webp) | 540 × 520 | 同一历元滚到末行。G25 和 G28 的负多普勒不再改变 C/N₀ 所在行 |
| [L5 中文浅色](l5-zh.webp) | 1800 × 1100 | 历元 300。严格策略拒绝不健康信号，观测量与是否入解分列 |
| [B1I 中文](b1i-zh.webp) | 1568 × 900 | C06，10.400000 s。对照录制时长和导出动作 |
| [L1C English](l1c-en.webp) | 540 × 520 | G28，10.400000 s。导频锁定，尚无有效 CNAV-2 |

## 处理和回放

LabSat 4 L2C 运行到 6.1% 时暂停，退到历元 1，再跟随至历元 33。进度仍为 6.1%，继续后到 21.2%。取消只新增一条取消记录，重启可回放原记录。该进度取决于机器速度，检查脚本比较暂停前后的值与恢复后的增量。历史视图只提供回放和导出，选择历史记录不会暂停后台接收机。

L2C 按中英文、深浅色和 540 × 520、1568 × 900 组合复验，连同取消场景共 176 份控件树，零告警。Rune 运行时另测 1080 × 700、2× 缩放、只显示一个跟随按钮、键盘激活、取消中禁用动作、历元末尾不足 1 ms 的读数，以及无解原因和 σρ 的可见性。

## 数据与回归

开发构建 SHA-256 为 `1c59133b6ff6cff10a1967b8bd747398ecf61270467eec4bbcec519fcc02900d`。基线为 [#369 验证记录](../README.md#复验)中的开发构建。

- 源码检查通过 Rust 701 项、Python 112 项、格式和 Clippy。Rust 默认忽略 14 项。桌面启动 11 项、原生渲染 866 项和草稿复验通过。
- L2C 共 549 个历元，334 个定位解。4,392 行 × 48 个字段与独立运行的接收机逐项相符，33 个反例均被拒绝。LS4 三项通过。
- L5 三种策略各有 300 个历元、1,800 行 CSV。严格策略没有定位解。两种离线研究策略各有 167 个定位解和 835 条实际入解观测。原始 MT10 标志保留。归档检查无跳过。
- B1I 和 L1C 对照已保存的独立接收机结果。`component-ui`、`b1i-fgi-ui`、`l1c-skydel-ui` 分别启动 36、3、3 次。历史、队列、回放、实验导出、相关峰、CNAV 参数和质量检查均通过。

```sh
python3 -B scripts/qa.py source desktop draft history l2c-full ls4 l5 l5-archive cnav-tuning cnav-quality
python3 -B scripts/qa.py component-ui b1i-fgi-ui --component-results "$COMPONENT_RESULTS"
python3 -B scripts/qa.py l1c-skydel-ui --component-results "$SKYDEL_RESULTS"
python3 -B scripts/qa.py profile --profile-library "$REPLAY_LIBRARY"
```

录制与结果库的准备见 [QA 指南](../../../qa.md)。
