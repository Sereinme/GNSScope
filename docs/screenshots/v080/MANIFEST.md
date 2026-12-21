# GNSScope 0.8.0 · Workbench media / 工作台素材

Each pair shows the same Rune workbench state in English and Simplified Chinese. All positions come from the built-in simulation or synthetic IQ. They illustrate the example geometry and carry no claim about field accuracy.

每组素材以英文和简体中文展示同一工作台状态。画面中的位置均来自内置模拟或合成 IQ，仅用于展示示例几何，不代表实录定位精度。

## Views and sources / 画面与来源

| English | 简体中文 | Source and capture state / 数据来源与采集状态 |
| --- | --- | --- |
| [Overview](overview.png) | [总览](overview-zh.png) | Built-in PVT demo at 4.000 s. The sky plot, ENU trajectory and C/N₀ history share the cursor. / 内置定位示例，游标位于 4.000 秒，联动天空图、ENU 轨迹与载噪比历史。 |
| [Light theme](light.png) | [浅色主题](light-zh.png) | Built-in PVT demo at the same epoch, 41 of 120. / 内置定位示例，与深色总览同为第 41 个历元，共 120 个历元。 |
| [Single satellite](single.png) | [单星跟踪](single-zh.png) | Built-in demo. G16 loses lock at 5.200 s and regains it at 6.400 s, with C/N₀ at 39.9 dB-Hz. / 内置模拟，G16 在 5.200 秒失锁，6.400 秒恢复锁定，载噪比为 39.9 dB-Hz。 |
| [Spectrum and waterfall](waterfall.png) | [频谱与瀑布图](waterfall-zh.png) | Built-in demo at 6.400 s with 64 frames of peak hold and markers at −1 and +1 MHz. / 内置模拟，6.400 秒，峰值保持覆盖 64 帧，两个标记位于 −1 和 +1 MHz。 |
| [Replay](review.gif) | [回放演示](review-zh.gif) | Built-in demo. Follow G16 through loss and recovery, inspect the waterfall, then return to the overview. / 内置模拟，从总览进入 G16 单星跟踪，回看失锁和恢复过程，查看瀑布图后回到总览。 |
| [L5 timeline](l5-timeline.png) | [L5 时间轴](l5-timeline-zh.png) | Healthy synthetic IQ, `l5_navigation static`. The cursor stays on the first fix at 19.200 s while the preview shows 30.000 s. / 健康合成 IQ，游标停在 19.200 秒的首解，悬停预览为 30.000 秒。 |
| [L5 without a fix](l5-no-fix.png) | [L5 无解诊断](l5-no-fix-zh.png) | Synthetic fault injection, `l5_navigation dynamic`. At 45.000 s the receiver shows six Q5 locks and 42 I5 frames with valid CRCs. Only three pseudoranges qualify. / 合成 IQ 故障注入，45.000 秒时六路 Q5 导频均已锁定，42 帧 I5 通过 CRC 校验，只有三条合格伪距。 |
| [Run comparison](comparison.png) | [实验对照](comparison-zh.png) | G03 selected across the built-in L1 C/A demo, synthetic L2C and static synthetic L5. L5 is the baseline. / 选择 G03，对照内置 L1 C/A 模拟、合成 L2C 和静态合成 L5，以 L5 为基线。 |
| [I-only input](i-only.png) | [仅 I 路输入](i-only-zh.png) | GPS L1 C/A draft, no recording selected. Int16 LE, 4 Msps and 1.25 MHz IF. The signal and its image must be separate. / GPS L1 C/A 配置草稿，未载入录制文件。仅 I 路，Int16 小端，4 Msps，中频 1.25 MHz。需确认信号频带与镜像分开。 |

### Reading the results / 如何解读

- The [L5 example](../../../crates/gnss-core/examples/l5_navigation.rs) generates G01–G06 at 30.69 Msps. In the 36 s static run, all 85 epochs from the first fix through the end have solutions. In the 90 s dynamic run, MT10 flags G01–G03 as unhealthy from 31.2 s until fixes resume at 55.2 s. The screenshot shows this interval. The scenario also injects a later CRC fault.
- [L5 示例](../../../crates/gnss-core/examples/l5_navigation.rs) 以 30.69 Msps 合成 G01–G06。36 秒静态样例从首解到结束的 85 个历元均有解。90 秒动态样例中，MT10 自 31.2 秒起将 G01–G03 标为不健康，55.2 秒恢复定位。无解截图取自这段时间。该场景随后还会注入 CRC 故障。
- The comparison shows how to select three independent runs. The [synthetic L2C input](../../../scripts/l2c_synthetic.py) lasts 54 s. The built-in L1 C/A demo stores 120 simulated epochs and zero IQ samples, so the common file-time interval reads **0–0 s**. The interval statistics cannot measure cross-band performance. L5 uses elapsed file time only, with no verified shared clock or combined solution.
- 实验对照图展示三条独立运行的选择方式。[合成 L2C 输入](../../../scripts/l2c_synthetic.py) 长 54 秒。内置 L1 C/A 示例保存了 120 个模拟历元，IQ 样本数为零，因此公共录制时间显示为 **0–0 秒**。区间统计不能用于比较各频点的性能。L5 仅按文件起点对齐，未验证共钟，也不进行联合解算。

## Capture and checks / 采集与核验

| Capture build / 采集程序 | Identifier / 标识 |
| --- | --- |
| Desktop source / 桌面源码提交 | `594093bf8c0233ef1419ab7c2ae7ec954fd38897` |
| Executable SHA-256 / 可执行文件 SHA-256 | `0ac23a08cd8bfada1600a4a7a27fcf624587b568e0e961b39c6118ba31dddb4a` |
| Source for the saved runs / 生成运行记录的源码提交 | `7dae48c5026b9843da7980c0423739c0fe2ed93d` |

Rune rendered each view headlessly at 1568×1040 and scale 1 with `--script`, `--at`, `--tree` and `--snap`. FFmpeg scaled each 180-frame replay to 1120×742 at 10 fps for an 18 s loop. The two languages follow the same replay timeline.

Rune 以 1568×1040 视口、1 倍比例执行无头脚本并直接截图。每段回放由 FFmpeg 将 180 帧缩放至 1120×742，以每秒 10 帧循环播放 18 秒。中英文回放的游标时间逐帧一致。

The synthetic runs used isolated libraries. Replay preserved all stored results. Both L5 runs used V02 archives and passed the generator’s truth checks. The desktop build exported the same epoch CSVs byte for byte, with 1,080 data rows for the static run and 2,700 for the dynamic run.

合成样例使用隔离库，回放前后已保存的结果一致。两组 L5 样例均使用 V02 归档，并通过合成真值核验。用定稿程序重新导出的历元 CSV 与原文件逐字节一致，静态样例有 1,080 行数据，动态样例有 2,700 行。

✓ marks a privacy pass. The checks covered PNGs, GIF frames, Rune element trees and file metadata. The assets contain no personal library data, field recordings, measured locations, machine paths or debug overlays. Separate `--chrome` runs reported zero overlapping controls. Rune reported no layout warnings.

✓ 表示通过隐私核查。检查范围包括 PNG、GIF 各帧、Rune 元素树和文件元数据。素材不含个人库数据、现场录制、实测位置、机器路径或调试框。单独启用 `--chrome` 复核时，窗口控制区重叠数为零，Rune 未报告布局警告。

## Files / 文件清单

| File / 文件 | Language / 语言 | Theme / 主题 | Pixels / 像素 | Bytes / 字节 | SHA-256 | Privacy / 隐私 |
| --- | --- | --- | --- | ---: | --- | --- |
| [overview.png](overview.png) | en | Dark / 深色 | 1568×1040 | 343173 | `e79ef371460d8370af8cfb6e830f0f62e060d6ee1b196f499b06e7e0ecd00ed4` | ✓ |
| [overview-zh.png](overview-zh.png) | zh-Hans | Dark / 深色 | 1568×1040 | 347020 | `c81714960da23f2f379cd98c66bfe47f807ff058c8763fa9f617a13288d8fb93` | ✓ |
| [light.png](light.png) | en | Light / 浅色 | 1568×1040 | 328089 | `e84f876a29872c2723d7681e1b3c1db42fb143a719914c82485112b0964b8a19` | ✓ |
| [light-zh.png](light-zh.png) | zh-Hans | Light / 浅色 | 1568×1040 | 333783 | `4fd1d39b15c3057d23904bd812dd5f0c0bdb474b12379897cbf83fa2aa68f82c` | ✓ |
| [single.png](single.png) | en | Dark / 深色 | 1568×1040 | 186377 | `7f3643f866929e5f68718c94633d66e067d6cfd2194a5b58999a1bb97f0b0266` | ✓ |
| [single-zh.png](single-zh.png) | zh-Hans | Dark / 深色 | 1568×1040 | 191117 | `1788712b8824ede0ecf6bbc9a8578445f66ab105a4db634cfa4710fb0c4619b0` | ✓ |
| [waterfall.png](waterfall.png) | en | Dark / 深色 | 1568×1040 | 315927 | `3524abcab7b3e974eba0970ed53c44c3dd6491899e8a8a3a9bc8577d295ef6d7` | ✓ |
| [waterfall-zh.png](waterfall-zh.png) | zh-Hans | Dark / 深色 | 1568×1040 | 328157 | `8b874d87c8b76d19d271eec6e58568c8b134fa3d25d428308c7944397d767ea5` | ✓ |
| [review.gif](review.gif) | en | Dark / 深色 | 1120×742 | 2854387 | `61645ebda6af042a7d08cb6ca0e578d67f0669300e78108340b268f5882388f2` | ✓ |
| [review-zh.gif](review-zh.gif) | zh-Hans | Dark / 深色 | 1120×742 | 2776073 | `88318addb3d78bbaa3015f11bbe6a548143ada2408ccdf681d0428a7d51c253d` | ✓ |
| [l5-timeline.png](l5-timeline.png) | en | Dark / 深色 | 1568×1040 | 174298 | `bbbbf9f111a564d9b6221e2a0fd985c78aad2714a3cba50c35134cf40379a2e4` | ✓ |
| [l5-timeline-zh.png](l5-timeline-zh.png) | zh-Hans | Dark / 深色 | 1568×1040 | 178314 | `da7998dcd28ab7d058cd3f9d84a54610688407cc536cb742caf1d19d6fcd9727` | ✓ |
| [l5-no-fix.png](l5-no-fix.png) | en | Dark / 深色 | 1568×1040 | 153560 | `8676c660e8960a19d17cf674864f914a1d4e53a50e11d27f79c1e171788323e8` | ✓ |
| [l5-no-fix-zh.png](l5-no-fix-zh.png) | zh-Hans | Dark / 深色 | 1568×1040 | 159196 | `a21a07e75ac092021e4ceee593ce7d3530c5ff166174c468c87c699bb9f30395` | ✓ |
| [comparison.png](comparison.png) | en | Dark / 深色 | 1568×1040 | 260073 | `61d29e5814815703263ad9dd5857f982099d0976a6760acdc5f254c6d082497f` | ✓ |
| [comparison-zh.png](comparison-zh.png) | zh-Hans | Dark / 深色 | 1568×1040 | 265972 | `cec46a0ecd5522d62174352bd503706152b40bb5abec41c37cd02c39b1e13b66` | ✓ |
| [i-only.png](i-only.png) | en | Dark / 深色 | 1568×1040 | 151562 | `833afbe3d97826b2eb181f5649c68442eb9f4691e05f620a8f0c81f67b6fb440` | ✓ |
| [i-only-zh.png](i-only-zh.png) | zh-Hans | Dark / 深色 | 1568×1040 | 171421 | `4e4d7e37161197a1193e5386ac26c000b9d6434d2fdfad0032d1de9690e40865` | ✓ |
