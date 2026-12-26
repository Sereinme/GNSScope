# 0.8.7 · 北斗 B1I 单系统接收与定位

上海交大约 60 秒的天空实录产生 99 个定位历元。前 47 个历元由四颗 IGSO 独立解算，随后一个历元有两颗 GEO 加入，最后 51 个历元由四颗 GEO 和四颗 IGSO 共同解算。MEO 的跟踪有芬兰天空实录，星历有独立参考，跨周定位使用已知真值的合成 IQ。三类证据分别复验。

## 复验入口

在仓库根目录执行。准备带有 NumPy 和 SciPy 的 Python 环境。`b1i-rollover` 还需要[固定的 PocketSDR 码发生器](../../qa.md#fixtures)。把下面的原始输入放入 `data/b1i/` 或用 `GNSSCOPE_B1I_DIR` 指向所在目录。三项可以单独运行，均无需联网。

```sh
cargo build --locked --release --offline -p gnss-core --example b1i_pvt --example component_iq
cargo test --locked --release --offline -p gnss-core --lib b1i
cargo test --locked --release --offline -p gnss-core --test component
python3 -B scripts/qa.py --plan component-codes component-iq b1i-sjtu b1i-fgi b1i-rollover
python3 -B scripts/qa.py component-codes component-iq b1i-sjtu b1i-fgi b1i-rollover
```

| 检查 | 输入与 SHA-256 | 输入范围 |
| --- | --- | --- |
| `b1i-sjtu` | [SJTU_Beidou2-B1.dat](https://sdr.ion.org/SJTU/SJTU_Beidou2-B1.dat) `c7d9f786dc2f6f388cd9b8cc994943a2ed6920d1954143ce24daef1262581194`，配套 [SDRX](https://sdr.ion.org/SJTU/SJTU_Beidou2-B1.sdrx) `066db3b25db3c9ff4673dfc53592bf6853dd90e08ea2357f008846d815848c04` | 全部 749,899,776 字节。25 Msps，实中频 6.25 MHz，每字节先低后高两个四位 TCA 样本。钟源未确认。 |
| `b1i-fgi` | [rawData_BeiDouB1_Chapter5_7.dat](https://tiedostopalvelu.maanmittauslaitos.fi/tp/julkinen/lataus/tuotteet/FGI-GSRx-OS-DATAFILES/FGI-GSRx%20Raw%20IQ%20Data/BeiDouB1/rawData_BeiDouB1_Chapter5_7.dat)，前 52,000,000 字节 `63512d0e8c6a52086a7cb65452deb6f1c9e3360e4ed69377e1b30079d7a19010` | 26 Msps，实中频 6.5 MHz，8 MHz 带宽，有符号 Int8。[配套参数](https://github.com/nlsfi/FGI-GSRx/blob/45a9db743201179690fb26614486be539b30a100/param/default_param_BeiDouB1_Chapter5.txt)标注 2014-01-31，起始时刻和钟源未核实。可用 `GNSSCOPE_FGI_B1I` 指向含有此前缀的文件。 |
| `b1i-rollover` | [BKG BRDC00WRD_R_20172400000_01D_CN.rnx.gz](https://igs.bkg.bund.de/root_ftp/IGS/BRDC/2017/240/BRDC00WRD_R_20172400000_01D_CN.rnx.gz) `6d04dcd6af5c8af08728ce8b164d7dcc6a32bd603df21b3c1eb40cce7085a837` | 仅用来生成仿真信号。接收机读取 32 秒、5 Msps、−170375 Hz 中频的交错 Int8 IQ。 |

[`check-b1i.py`](../../../scripts/check-b1i.py) 将两份实中频乘以循环序列 `1, -j, -1, j`。低通滤波器为 `firwin(81, .222, window=('kaiser', 6.))`，跨块保留 80 个样本，四倍抽取，乘 20 后就近取整并限幅。保留滤波延迟，无补零尾段。接收机分别读取 6.25 和 6.5 Msps 的零中频交错 Int8 IQ。复验目录保留转换后的 IQ、摘要、串行和并行各三份 CSV。反转 PRN 顺序并将每块复样本数从 131072 改成 65537 后，三个用例的 CSV 各自逐字节相同。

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

## 芬兰实录与跨周仿真

芬兰前两秒的 C07、C09、C10、C11、C13、C14 均能锁定，依次测得多普勒中位数约为 +2345、+762、+3229、−1628、+5127、+3363 Hz。搜索半宽 6000 Hz。两秒不够接收完整 D1 子帧，无星历、接收时标或定位输出。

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
