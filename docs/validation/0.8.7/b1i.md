# 0.8.7 · 北斗 B1I 单系统接收与定位

两份天空实录都从 IQ 独立定位。上海录制产生 99 个定位历元，四颗 IGSO 先独立解算 47 次，随后两颗 GEO 加入一个历元，最后 51 个历元由四颗 GEO 和四颗 IGSO 共同解算。芬兰录制中，两颗 MEO 和两颗 IGSO 连续入解 184 次，另有一颗 IGSO 入解 94 次。跨周定位使用已知真值的合成 IQ。

## 复验入口

在仓库根目录执行。准备带有 NumPy 和 SciPy 的 Python 环境。`b1i-fgi-full` 和 `b1i-rollover` 还需要[固定的 PocketSDR 码发生器](../../qa.md#fixtures)。把下面的原始输入放入 `data/b1i/` 或用 `GNSSCOPE_B1I_DIR` 指向所在目录。四项均可单独离线运行。

```sh
cargo build --locked --release --offline -p gnss-core --example b1i_pvt --example component_iq
cargo test --locked --release --offline -p gnss-core --lib b1i
cargo test --locked --release --offline -p gnss-core --test component
python3 -B scripts/qa.py --plan component-codes component-iq b1i-sjtu b1i-fgi b1i-fgi-full b1i-rollover
python3 -B scripts/qa.py component-codes component-iq b1i-sjtu b1i-fgi b1i-fgi-full b1i-rollover
```

| 检查 | 输入与 SHA-256 | 输入范围 |
| --- | --- | --- |
| `b1i-sjtu` | [SJTU_Beidou2-B1.dat](https://sdr.ion.org/SJTU/SJTU_Beidou2-B1.dat) `c7d9f786dc2f6f388cd9b8cc994943a2ed6920d1954143ce24daef1262581194`，配套 [SDRX](https://sdr.ion.org/SJTU/SJTU_Beidou2-B1.sdrx) `066db3b25db3c9ff4673dfc53592bf6853dd90e08ea2357f008846d815848c04` | 全部 749,899,776 字节。25 Msps，实中频 6.25 MHz，每字节先低后高两个四位 TCA 样本。钟源未确认。 |
| `b1i-fgi` | [rawData_BeiDouB1_Chapter5_7.dat](https://tiedostopalvelu.maanmittauslaitos.fi/tp/julkinen/lataus/tuotteet/FGI-GSRx-OS-DATAFILES/FGI-GSRx%20Raw%20IQ%20Data/BeiDouB1/rawData_BeiDouB1_Chapter5_7.dat)，前 52,000,000 字节 `63512d0e8c6a52086a7cb65452deb6f1c9e3360e4ed69377e1b30079d7a19010` | 26 Msps，实中频 6.5 MHz，8 MHz 带宽，有符号 Int8。[配套参数](https://github.com/nlsfi/FGI-GSRx/blob/45a9db743201179690fb26614486be539b30a100/param/default_param_BeiDouB1_Chapter5.txt)标注 2014-01-31，起始时刻和钟源未核实。可用 `GNSSCOPE_FGI_B1I` 指向含有此前缀的文件。 |
| `b1i-fgi-full` | 同一文件全部 1,595,736,064 字节 `777b162cc26ea94581784cef9de949ecd121448d49371ffaf3076f269266b117` | 同一个 `GNSSCOPE_FGI_B1I` 路径。输入必须完整。转换后为 398,934,016 对 I/Q，摘要 `0ef15c6e79c1155ba6745e9dbda8d881469accc5ab2f0fe8827fe1d1768d857d`。 |
| `b1i-rollover` | [BKG BRDC00WRD_R_20172400000_01D_CN.rnx.gz](https://igs.bkg.bund.de/root_ftp/IGS/BRDC/2017/240/BRDC00WRD_R_20172400000_01D_CN.rnx.gz) `6d04dcd6af5c8af08728ce8b164d7dcc6a32bd603df21b3c1eb40cce7085a837` | 仅用来生成仿真信号。接收机读取 32 秒、5 Msps、−170375 Hz 中频的交错 Int8 IQ。 |

[`check-b1i.py`](../../../scripts/check-b1i.py) 将两份实中频乘以循环序列 `1, -j, -1, j`。低通滤波器为 `firwin(81, .222, window=('kaiser', 6.))`，跨块保留 80 个样本，四倍抽取，乘 20 后就近取整并限幅。保留滤波延迟，无补零尾段。接收机分别读取 6.25 和 6.5 Msps 的零中频交错 Int8 IQ。复验目录保留转换后的 IQ、摘要、串行和并行各三份 CSV。反转 PRN 顺序并将每块复样本数从 131072 改成 65537 后，四个用例的 CSV 各自逐字节相同。

## 上海实录

[数据页](https://sdr.ion.org/api-sample-data.html)标注 2017-08-28 和 8 MHz，SDRX 标注 2016-01-19 和 4 MHz。首个完整 D2 子帧从 BDT 周内 115898.4 秒开始，后续广播给出第 608 周，与 2017-08-28 一致。独立的同日广播星历进一步确认了日期。用码相位变化与载波多普勒的符号核对样本顺序。对最后一个短历元使用实际样本间隔。

| 卫星 | 电文和轨道 | 每星解码子帧 | 每星有合格伪距及多普勒的历元 | 每星实际入解 |
| --- | --- | ---: | ---: | ---: |
| C06、C08、C09、C13 | D1，IGSO | 9 | 99 | 99 |
| C01、C03 | D2，GEO | 98 | 52 | 52 |
| C02、C04 | D2，GEO | 98 | 51 | 51 |
| C05 | D2，失锁后页组不完整 | 74 | 0 | 0 |
| C07 | 未锁定 | 0 | 0 | 0 |

八颗入解卫星各有 59,985 个锁定的主码周期。星历共同对应 BDT 第 608 周，Toe 115200 秒，AODE 1、AODC 0。独立复算使用 [RTKLIB](https://github.com/tomojitakasu/RTKLIB/tree/71db0ffa0d9735697c6adfd06fdf766d0e5ce807) 的 `readrnx` 从上表 BKG 文件按卫星、周、Toe、AODE 和 AODC 选记录，在 `timeadd(eph.toe, 720)` 调用 `eph2pos`，钟差减去 `tgd[0]`。对照值固定在检查脚本中。三维卫星坐标最大差 0.153 毫米，B1I 钟差最大差小于 0.54 飞秒。相邻伪距变化与多普勒积分的差最大 1.11 米。

首次定位在 40.4 秒，末历元在 59.99198208 秒。相对 XML 的 `31.025035° N, 121.439447° E, 36.31 m`，三维距离中位数 2.30 米、最大 5.48 米，速度模最大 0.441 m/s。XML 未证明天线坐标精度，日期也有冲突。这些距离用于回归比较，不能作为测量级精度结论。

## 芬兰实录

芬兰前两秒的 C07、C09、C10、C11、C13、C14 均能锁定，依次测得多普勒中位数约为 +2345、+762、+3229、−1628、+5127、+3363 Hz。搜索半宽 6000 Hz。两秒不够接收完整 D1 子帧，无星历、接收时标或定位输出。

全段 61.374464 s 产生 307 个历元、1,842 行逐星记录，末段 174.464 ms。共确认 53 个 D1 子帧，无 BCH 纠错。按解算的 BDT 回推，文件起点约为第 421 周 466133.681486 s，即 2014-01-31 09:28:53.681486 BDT。录制设备的钟源未确认。24.8 s 起连续定位 184 次，其中五星 94 次、四星 90 次，830 条合格伪距全部入解。

| 卫星 | 轨道 | 每星确认子帧 | 每星完整星历组 | 每星入解历元 | 轨道与钟差参考 |
| --- | --- | ---: | ---: | ---: | --- |
| C07 | IGSO | 7 | 1 | 94 | 同期 MGEX |
| C09、C10 | IGSO | 10 | 2 | 184 | 同期 MGEX |
| C11 | MEO | 10 | 2 | 184 | 同源独立开环解调和 RTKLIB |
| C14 | MEO | 10 | 2 | 184 | 同期 MGEX |
| C13 | 未组齐星历 | 6 | 0 | 0 | 同期 MGEX 确认不健康 |

C07 在 31.2 s 变弱，31.4 s 恢复入解。43.8 s 失锁，47.2 s 重新锁定，余下子帧不足以在新段重建时标与星历，全程未复用旧段伪距。C13 的 SatH1 在 12.8–14.8 s 和 42.8–52.4 s 共 60 个历元置位。15.0 s、52.6 s 失锁后清除原段健康状态。两颗星在 48 s 都能跟踪，但分别因等待时标和不健康被拒绝。见[工作台离线回放](workbench.md#记录与交互)。

相对配套参数中的 `60.161086788889° N, 24.545448080556° E, 54.1640000026673 m`，三维距离中位数 7.059 m、最大 13.758 m。最大速度模 0.845 m/s，相邻合格伪距变化与多普勒积分的差最大 1.065 m。配套坐标仅用于回归距离比较，缺少独立天线测量真值。

### 两种星历复核

[`b1i_fgi.py`](../../../scripts/b1i_fgi.py) 固定了 RTKLIB `71db0ffa` 的复算值。所有完整星历的 Toe 为 464400 s，第一组发送周内秒 466140，第二组 466170。C07、C09、C10 的 AODE/AODC 为 1/0，C11 为 15/0，C14 为 21/12。两组均在对应的发送时刻调用 `eph2pos`，钟差扣除 `tgd[0]`。

1. [BKG MGEX 2014/031](https://igs.bkg.bund.de/root_ftp/MGEX/BRDC_v3/2014/031/brdm0310.14p.Z) 压缩文件 SHA-256 为 `de4f74e70197d7d0129fd29a8b4c01c19bf7ef463f799eb0243e6bce25f3d833`，解压后为 `1243cd5847d71d79ed345f206fdc9276258dcd6ffc57ca882c9dd210338b5d64`。用 `readrnx` 按周、Toe、卫星和数据龄期筛选，在 `timeadd(eph.toe, sent_sow - 464400)` 复算。C07、C09、C10、C14 共七组比较，卫星坐标最大差小于 0.018 mm，钟差最大差小于 0.028 fs。C13 的 `svh` 为 1。
2. 该文件缺少 C11 同期星历。另用固定的 PocketSDR 主码和 NH20，从转换后 IQ 的 6.4 s、36.4 s 分别以 −1628 Hz、−1629 Hz 开环搜索，独立估计码相位和 NH20 起点，逐符号差分解调。每组检查四个前导码和前三个子帧的全部 BCH 校验块，将 900 bit 去交织后按每子帧 38 字节保存为 `C11-6400.bin` 和 `C11-36400.bin`。两组首样本与接收机各差不到一个复样本。按 114 字节调用 `decode_bds_d1`，设置 `eph.sat = satno(SYS_CMP, 11)`，在 `eph.ttr` 复算，两组卫星坐标差均小于 0.001 mm。此项使用同一录制，可复核解调和计算，不能代替外部星历。

## 跨周仿真

[`b1i_simulation.py`](../../../scripts/b1i_simulation.py) 取 BKG 2017-08-28 01:00:00 的八颗 D1 卫星，把 Toe 移至周内 604768 秒，同时调整升交点经度以保持地固系几何。用原始星历独立求光行时、地球自转、卫星钟差、相对论、TGD1 和对流层延迟，按接收时间调制主码、NH20 和载波。仿真钟从 BDT 第 608 周 604769.5 秒开始，天线位于赤道、东经 130°、椭球高 0 米。各星第二子帧都注入一个受保护的单比特错误。

| 卫星 | 预期与实测 |
| --- | --- |
| C06、C07、C09 | IGSO 各入解 66 次 |
| C11、C14 | MEO 各入解 66 次 |
| C08 | SatH1 置位，`Unhealthy`，零合格伪距 |
| C10 | URA 15，`NoAccuracy`，零合格伪距 |
| C13 | 广播第 607 周，`TimeMismatch`，零合格伪距 |

八个错误全部纠正。第 608、609 周分别定位 58、8 次。最大伪距误差 0.813 米、最大多普勒误差 0.182 Hz，三维距离中位数 0.619 米、最大 0.993 米，最大速度模 0.066 m/s，系统接收时刻最大误差 1.47 ns。伪距对照保留共同接收机钟差，多普勒与前 200 ms 的时延变化对照。

## 电文、轨道与输出边界

按 BDS-SIS-ICD-B1I 3.0 处理 D1/D2。D1 每符号 20 个主码周期，至少 16 个有效。D2 同时检验两条 2 ms 符号边界，每符号至少一个有效周期，相反符号拒收。两个相邻同极性前导码间隔 300 bit。先去交织，再对 BCH(15,11) 的每一块纠正单比特错误。同块多位错误可能误纠，故另查子帧编号、时间、页号和连续性，每子帧超过四次纠正即拒收。无噪声 C06 对 C01、C12 的异常互相关作为误锁回归。

D1 集齐子帧 1–3，D2 集齐子帧 1 的第 1–10 页。D2 每 600 ms 一个子帧，五个子帧共用 SOW，每三秒递增。失锁、跨段、错序和时间跳变均不能拼接星历。GEO 使用独立的 −5° 旋转。SatH1、URA 和完整周数独立检查，星历相对 Toe 限于 ±7200 秒。另用 [GNSSTk 导航字](https://github.com/SGL-UT/gnsstk/tree/55ea33448ed76b3ec0dae3f28aea70e3574c26ca/core/tests/NewNav)和 [VILL00ESP C11 星历](https://github.com/geospace-code/georinex/blob/8d1210a0f1ada71ff7b8d0484cfaf22ff154a38e/src/georinex/tests/data/VILL00ESP_R_20181700000_01D_MN.rnx.gz)独立检查 IGSO、GEO 和 MEO 的轨道与钟差。

`b1i_pvt IQ_PATH OUT_DIR FS_HZ IF_HZ PRNS_CSV [serial|parallel [CHUNK_SAMPLES [DOPPLER_MAX_HZ]]]` 要求新目录和互异的北斗 PRN。`frames.csv` 区分子帧首样本和做出判决的复样本右端点。`observations.csv` 每星每历元一行，`Available` 表示可测距，`used` 表示实际进入选中解。`epochs.csv` 每 200 ms 及文件尾输出，`receiver_*` 为未扣除接收机钟差的公共时钟，`bdt_*` 仅在定位通过后给出。接收机只读取 IQ，不接收参考坐标或外部星历。
