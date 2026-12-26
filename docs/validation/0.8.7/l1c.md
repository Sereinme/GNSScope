# 0.8.7 · GPS L1C CNAV-2 与单频定位

## 复验

从仓库根目录运行。使用 Python 3.12、NumPy、SciPy 和已缓存的 Cargo 依赖。`l1c-motion` 需要 [S1 和 S4 参考文件](../../qa.md#fixtures)，以及 [PocketSDR 的 sdr_ldpc.c](https://github.com/tomojitakasu/PocketSDR/blob/696404b6712cb8e7e9bb85b6b14e089bbc90e88e/src/sdr_ldpc.c)，SHA-256 为 `c60a744fa94565447d3edd94f2fe7fa67224d91c20c6acfed261cc3fe5a40cdc`。可用 `GNSSCOPE_CNAV2_LDPC` 指向另一目录下的同一文件。`l1c-no-nav` 只需示例程序和配有 INI 的原始 LabSat L1 录制。

```sh
cargo test --release --offline --locked -p gnss-core --lib --test component
cargo build --release --offline --locked -p gnss-core --example l1c_pvt
python3 -B scripts/gen_cnav2_ldpc.py --check target/rc070/signals/sdr_ldpc.c
python3 -B scripts/qa.py --plan l1c-motion l1c-no-nav
python3 -B scripts/qa.py l1c-motion l1c-no-nav
```

`l1c_pvt IQ_PATH OUT_DIR FS_HZ IF_HZ PRNS_CSV [serial|parallel [CHUNK_SAMPLES [DOPPLER_MAX_HZ]]]` 读取有符号 Int8 交错 I/Q。输出目录必须尚未创建。`frames.csv` 记录每个确认帧的判决右端点和跟踪段，`observations.csv` 每星每历元一行，`epochs.csv` 每 200 ms 一行并保留短尾段。两个用例都在并行 131,072 和串行 65,537 个复样本的读取块下逐字节比较三份 CSV，多星用例还反转了 PRN 顺序。

## 译码与时间

按 IS-GPS-800F 分开处理 52 符号的 SF1 和 1,748 符号的交织块。帧首和下一帧首的 TOI 必须连续且极性相同。初次同步和中断恢复时，每个帧头的错符号和擦除合计不得超过两个。完整弱周期仅在满足[同星导频辅助条件](components.md#同星导频辅助)时保留实测 L1CD 软符号，其余作为擦除。缺少周期或重捕会清空帧窗口和时间锚点。

上一帧校验通过后，仅在相隔恰好 1,800 个连续符号、TOI 也与预测一致的下一帧，允许两个帧头中的一个按 `2 × 错符号数 + 已知擦除数 ≤ 4` 判定。另一个仍须满足原条件。两种极性的[边界测试](../../../crates/gnss-core/src/nav/cnav2/tests.rs)均接受四个擦除、两个擦除加一处错误，拒绝五个擦除、三个擦除加一处错误、三个错误。冷启动时这五组输入均被拒绝。擦除不补符号，`sf1_errors` 记录当前帧头的错误和擦除总数。

按 38 × 46 去交织，SF2 和 SF3 分别通过 LDPC 校验和 CRC-24Q，另核对 SF3 的发射 PRN。空码块即使余数为零也拒绝。解码后还要用完整周号和周秒检查时间连续性，TOI 相邻无法掩盖 ITOW 跳变。

ITOW 每两小时递增一次。TOI 指示下一帧，当前帧从 `7200 × ITOW + 18 × ((TOI + 399) mod 400)` 秒开始。确认要收到 1,852 个周期，最后一个周期起点距帧首 18.51 s，判决在该窗结束后可用。与 [PocketSDR 时间换算](https://github.com/tomojitakasu/PocketSDR/blob/696404b6712cb8e7e9bb85b6b14e089bbc90e88e/src/sdr_nav.c#L726-L755)对照。测试涵盖两种极性、TOI 回绕、整周边界、ITOW 突变、失锁重捕、健康更新和导频覆盖码冲突。

- [PocketSDR 独立码字](https://github.com/tomojitakasu/PocketSDR/blob/696404b6712cb8e7e9bb85b6b14e089bbc90e88e/test/python/sdr_ldpc_test.py)分别改动 7 和 5 个硬判决后恢复原始信息位。两条码字只用于纠错验证。另构造 LDPC 合法、CRC 错误的码字验证拒绝路径。[表格与向量许可](../../../licenses/PocketSDR-BSD-2-Clause.txt)。
- [GNSSTk](https://github.com/SGL-UT/gnsstk/tree/55ea33448ed76b3ec0dae3f28aea70e3574c26ca) 的 `CNav2TestDataDef.hpp` 与 `PNBGPSCNav2DataFactory_T.cpp` 提供 G04 的 SF2、SF3 和参考字段。外部时间为 GPS 第 2049 周 345600 s，测试补入对应的 TOI 1。Toe 351000 s，Top 321300 s，URA ED −3，NED0 −4，TGD、ISC L1CP、ISC L1CD 分别为 −302、−27、−12 乘以 2⁻³⁵ s。原始 L1C 健康位为 1，拒绝测距。

## 弱信号复验

在 [FGI 的 Skydel 仿真](https://doi.org/10.23729/81073294-7c15-4bf5-b592-deb8dc618d7c)中，改动前对 G04、G12、G31 的前 25 秒试验里，G04 的 L1CD 搜索 74 次，首个已锁定输出在 14.4 s，错过 TOI 268。改动后独立搜索和同星导频辅助合计 3 次，在 0.6 s 已输出锁定，恢复了首帧。G18 原先在约 18.54 s 出现载波半周跳变，收窄低功率时的载波环后恢复 TOI 268。G09 在 TOI 273 的帧头有三个已知擦除，影响与之相邻的两帧。按已确认的边界区分擦除与错符号后，两帧都通过校验。

完整处理 120 秒 IQ，12 颗卫星各恢复 6 帧。各星 SF2 广播的预测时刻晚于播发时刻，保留 `TimeMismatch`，没有伪距或定位。[FGI-GSRx 独立对照](skydel.md)验证电文与拒解。下述运动仿真单独验证有效星历下的测距和定位。

## 动态含噪 IQ

[独立发射机](../../../scripts/l1c_simulation.py)从 S4 的八组导航字提取轨道与钟差，按 CNAV-2 字段重新编码。S4 清单 SHA-256 为 `50999353eed4b0ed7b90905cac19aff4d9f48f140fdd5980552458f4797084cb`。发射端用消元法求校验位，接收端用分层归一化最小和译码，两者使用相同的标准校验矩阵。只有发射端和[复核脚本](../../../scripts/check-l1c.py)读取参考文件。每星 SF1、SF2、SF3 分别注入 1、5、3 处错误，八星均正确恢复，TOI 54，ITOW 16，帧首 116154 s。

接收起点为 GPS 第 2435 周 116153.125 s，时长 23 s，采样率 6.25 Msps，中频 +95625 Hz，搜索半宽 4500 Hz，接收机以 12 m/s 转弯。IQ SHA-256 为 `8c2b151e1982c23eccbff9ba6a69b502a5b4b8f3fa917e9b44d1231d5b8211b7`。跟踪环将 10 ms 固定速率本地码测得的平均时延换算到积分窗起点，在各连续跟踪段内以载波平滑码相位。

| 卫星 | 采用的分量或拒绝原因 | 入解历元 | 最大伪距误差 m | 最大多普勒误差 Hz |
| --- | --- | ---: | ---: | ---: |
| G03 | L1CD，缺 L1CP 偏差 | 18 | 0.2135 | 0.0992 |
| G10 | Unhealthy | 0 | — | — |
| G25 | L1CP | 18 | 0.0862 | 0.0595 |
| G26 | L1CP | 18 | 0.1309 | 0.0511 |
| G28 | L1CP | 18 | 0.0342 | 0.0492 |
| G29 | L1CP | 18 | 0.1471 | 0.0817 |
| G31 | L1CP | 18 | 0.1121 | 0.0363 |
| G32 | MissingBias，两个 ISC 都缺失 | 0 | — | — |

共 115 个历元，首个定位时刻为 19.6 s，连续 18 次六星定位。三维误差中位数 0.203 m，最大 0.314 m，最大速度误差 0.059 m/s，最大 GPS 时间误差 1.005 ns。伪距按共同接收机钟计算，多普勒对照前 200 ms 的载波相位差。独立重算发射时刻的卫星坐标和含分量偏差的钟差，最大差分别小于 0.001 mm 和 0.002 fs。

## 天空实录的证据范围

[G28 同频录制](components.md#同频实录-g28)长 109.662292 s。549 个历元均锁定两个分量，543 个历元有 L1CO 相位。L1CD 全段同号，接收机保持 `AwaitingFrame`，没有生成电文、接收机周秒、伪距或定位。动态误差只适用于上述仿真。天空 CNAV-2 电文和实际定位精度仍需有调制数据的长实录及独立真值。
