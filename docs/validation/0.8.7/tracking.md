# GPS L1 C/A 跟踪相关峰与九星 C/N₀

[峰形显示 #335](https://github.com/Sereinme/GNSScope/issues/335) · [间歇空白 #336](https://github.com/Sereinme/GNSScope/issues/336) · [操作指南](../../../GUIDE.zh-CN.md#复核跟踪相关峰) · [0.8.7 候选版验收](README.md)

LabSat 4 实录中，九颗卫星在 **2.020 s** 首次同时确认锁定。此后保存了 1,318 个历元。修复后，每颗星的每个保存历元都有 C/N₀ 和同窗的 21 点实测峰形，共 **11,862 个读数，缺测 0 个**。接收机对完整录制的 1,910,004 次通道更新逐次检查，确认失锁 0 次。另有 446 次试跟踪结束，均发生在相应通道确认锁定之前。

## 逐帧看峰形

在**跟踪**页选中 G31，把游标移到 52.479 s。多星和单星视图使用相同的起始样本 `536860170`。实线连接该星在同一 1 ms 积分窗内的复相关幅度。默认网格范围为 ±1 码片，步长 0.10 码片。大圆点标记早、即时、晚支路。**理想峰**开关只控制虚线。两图的 Δ ratio 均为 `+0.1057`，检查器显示 `+0.10569`。可用[环路幅度和带符号的 I/Q](../0.8.6/tracking.md#reading-the-values--复核读数)复算。

| 多星跟踪 | 单星同步诊断，叠加理想峰 |
| --- | --- |
| [![G31 多星页，九星读数和实测峰形](tracking-multi.png)](tracking-multi.png) | [![G31 单星页，同一时刻与理想峰对比](tracking-single.png)](tracking-single.png) |

以下两图相隔 1 ms。G16 在 5.009 s 的早支路一侧抬高，DLL 误差为 `+0.257` 码片。下一毫秒误差回到 `−0.099` 码片，通道从 `Suspect` 直接恢复到 `Healthy`，没有经过重捕。两帧的平滑 C/N₀ 都是 35.7 dB-Hz。仅凭这两帧无法判断畸变的物理原因。

| 5.009 s · 弱跟踪，8 颗确认锁定 | 5.010 s · 恢复，9 颗确认锁定 |
| --- | --- |
| ![G16 早支路一侧抬高，SQM 留空](tracking-weak.png) | ![G16 恢复确认锁定，Δ ratio 为 −0.1813](tracking-recovered.png) |

## 空白从哪里来

| 修复前的表现 | 复查结果与处理 |
| --- | --- |
| 3.131–3.470 s 的 20 个快照中，有 38 个已锁定的逐星 C/N₀ 为空 | 位同步清空了 Prompt 缓冲区和已有平滑值。现在同一跟踪器在等待完整对齐窗口时保留已有估计。首个完整窗口独立初始化平滑器，若功率无效则留空。通道准入仍等待完整窗口 |
| 359 个弱跟踪读数在界面上消失 | 记录里有当时的 C/N₀ 和相关点。现在同一连续跟踪段中，已有确认锁定且当前有跟踪样本的通道可显示有效读数，标记为弱跟踪。确认锁定计数、跨星均值和 SQM 继续只取确认锁定的通道。失锁、重捕或重新试跟踪会中断这段历史 |
| 处理结束时九颗星的 C/N₀ 一起消失 | 最后 2,988 个复样本凑不满 1 ms。旧程序在 109.662 s 保存了没有跟踪更新的尾段。新程序的末帧始于 109.661 s，起始样本 `1121832030`，包含完整的 10,230 个复样本。进度、总样本和时长包含尾段。整份文件不足 1 ms 时仍可查看 IQ 快照 |

默认连续 2 个不合格的跟踪历元进入弱跟踪，连续 50 个才判失锁。359 个弱跟踪读数中，185 个当时的 DLL 误差绝对值超过 0.25 码片。下表按保存快照计数，快照的时间间隔不等。弱跟踪列不能用于推算持续时间或失锁次数。

| 卫星 | 原位同步缺测数 | 弱跟踪读数 | 新末帧 C/N₀（dB-Hz） |
| --- | ---: | ---: | ---: |
| G03 | 5 | 37 | 41.4 |
| G10 | 7 | 116 | 37.0 |
| G16 | 0 | 130 | 38.1 |
| G25 | 6 | 17 | 44.0 |
| G26 | 2 | 17 | 43.8 |
| G28 | 7 | 3 | 47.3 |
| G29 | 3 | 19 | 41.9 |
| G31 | 2 | 10 | 46.6 |
| G32 | 6 | 10 | 45.6 |

## 复验范围

使用 `data/labsat4/File_L1C(A).dat` 和同名 INI，交错 Int8 I/Q、10.23 Msps、零中频，共 1,121,845,248 个复样本。输入 SHA-256 为 `62abc88b72299d633a75377330a7a3658fa84f327dd629220f49edabf27fe65b`。两次使用相同的默认配置和独立的解算任务库。下列结果来自 macOS arm64 本地 release 构建，程序 SHA-256 为 `e519eec3d5b852b8818c330b6ceb9e5cef71454a45293c4a770043d87cdd8752`。[原候选构建](https://github.com/Sereinme/GNSScope/actions/runs/52015482024/attempts/1)未包含这次修复。

- 逐字段对照修复前后的 1,346 个保存历元。末帧之前仅 38 个原来缺测的 C/N₀ 有变化。全部通道状态、保存事件和 63 次独立定位解相同。489 个快照带有位置，其中包含沿用最近一次解的快照。末帧提前 1 ms，所用位置的时龄从 663 ms 变为 662 ms。
- 在原生多星页逐帧核对 1,318 个保存历元的 11,862 个读数和锁定计数。1,005 帧九星均确认锁定，313 帧含弱跟踪。359 个弱跟踪读数全部带星号。选中 G16 时，峰形与 Δ ratio 的位置全程固定。另用中文界面重放原记录缺值的全部 21 帧，核对九星的 189 个显示值。
- G31 的 12 个积分窗各取 61 个延迟点，与逐样本独立求和比较，732 个复相关值的最大绝对误差为 `4.021 × 10⁻¹⁰`。标准网格串并行各保存 22,386 份峰形，序列化快照逐字节一致。去掉可选峰形后与关闭采样的运行一致。CTTC 和 LabSat 4 各四种执行组合的观测、事件、定位和最终状态在各自的录制内一致。另验 CTTC 强制失锁与重捕、五星动态轨迹。
- 在 1,280 × 760 与 1,568 × 900 下核对多星、单星首屏，另验 540 × 520 滚动、双栏、中英文、深浅主题、选星、单步、暂停、继续与拖动。用 0.8.5 三点记录、修复前和修复后的 21 点记录分别回放，核对导出和设置、快照摘要。三点记录导出 3 行，标准网格导出 66 行，SQM 时序各 4,038 行。旧记录中没有保存的相关点和 C/N₀ 仍然缺测，可用原始 IQ 新建分析。
- 格式与 Clippy 通过。Rust 工作区 743 项通过，默认忽略 60 项。其中另行选跑通过 11 项，覆盖两项峰形对照、L1 事件身份、两项 CTTC 长录制测试、两项流式基准、五星动态和三项 LS4 对照。其余 49 项本轮未选，其中四项仍缺 [2023 年录制](https://github.com/Sereinme/GNSScope/issues/11)。Python 112 项通过，零跳过。工作台 11 项启动检查通过，修复前后两份实录库各通过 708 个原生渲染场景。另验历史回放、工作区、信号和导出。此次未重新制作四平台候选包。

## 复现

按 [QA 环境说明](../../qa.md)准备依赖和本地录制。每次使用新的输出目录。`--live` 会在隔离库中重新处理整段录制。

```sh
export GNSSCOPE_LABSAT4_IQ="$PWD/data/labsat4/File_L1C(A).dat"
export GNSSCOPE_L1_DYNAMIC="$PWD/data/l1ca/motion"
cargo build --release --locked -p gnsscope
cargo test --release --locked -p gnss-core --lib profile_real_iq_matches_independent_direct_sum -- --ignored --nocapture
cargo test --release --locked -p gnsscope profile_labsat_serial_parallel_and_off_match -- --ignored --nocapture
cargo test --release --locked -p gnss-core --test signal labsat_l1_streaming_event_identities -- --ignored --nocapture
python3 -B scripts/qa.py --out target/qa/l1-check source rust-workspace receiver l1-dynamic ls4 history
python3 -B scripts/check-tracking-profile.py --binary target/release/gnsscope --library target/qa/l1-check/replay/history.sqlite3 --out target/qa/l1-live --live
python3 -B scripts/qa.py --event-replay-library target/qa/l1-live/live.sqlite3 desktop
```
