# GNSScope — Domain Glossary

本文档是 GNSScope 项目的一体语言（ubiquitous language）。所有代码、文档、Issue 必须使用这里定义的术语，不得使用同义词。

`rewrite/blood` 沿用这些领域术语。下文涉及 Rust、Rune 和 Cargo 的实现细节描述稳定版对照程序。[Blood 工作台](docs/adr/0007-blood-workbench.md)使用 `radio.Key` 标识信号分量和 PRN，按独立卫星数决定定位资格。它使用独立的 `blood-runs.sqlite3` 和逐任务归档，接收机与桌面共用一份历元定义。

---

## 信号处理流程

- **IQ 文件**（IQ file）的交错采样顺序为 `I0, Q0, I1, Q1, …`，每对 I/Q 对应一个采样时刻。GPS L1 C/A 支持有符号 `Int8` 和小端有符号 `Int16`。CTTC 回归使用 GNSS-SDR 的 `2013_04_04_GNSS_SIGNAL_at_CTTC_SPAIN`（100 秒 GPS L1 C/A，4 Msps，零中频，16 位交错采样）。
- **LabSat 4 原生录制**（LabSat 4 native recording）指单通道、有符号 8 位 I/Q 的 `.LS4` 文件及同目录下唯一的同名 INI。读取时逐个反转 8 字节块内的字节顺序，还原按时间排列的四对 I/Q。导出的 `.dat` 已按采样顺序排列。两种文件均按复样本计数，见[成对输入验证](docs/validation/0.8.4/labsat4.md)。
- **单路实采样**（I only）按 `I0, I1, …` 存储，每个标量对应一个采样时刻。五种信号的定位模式均支持与交错 I/Q 相同的有符号 Int8 和小端 Int16 LE。接收机以原采样率将 `(I, 0)` 送入混频器。非零中频下，采样信号频带与镜像分开时可用。零中频或中频绝对值等于采样率的一半时，多普勒正负存在镜像歧义。GPS L1C 和北斗 B1I 要求中频与零频和奈奎斯特频率均相隔至少 2.046 MHz 加多普勒搜索半宽。L2C CM 单星预览仍要求交错 `Int8` I/Q。
- **采样率**（sample rate, fs）是每秒的采样时刻数。Rune 工作台按整数 kSps 输入，Blood 工作台按 Hz 输入，数值需能被 1,000 整除。
- **中频**（intermediate frequency, IF）：ADC 采样后的残余载波频率，零中频时为 0 Hz。
- **环路带宽**（loop bandwidth）：跟踪环路（DLL/PLL）的噪声带宽，单位 Hz。
- **捕获**（acquisition）：在频率-码相位二维搜索空间中检测信号，输出粗略的多普勒频率和码相位。采用**并行码相位搜索**（Parallel Code Phase Search, PCPS），通过 FFT 计算本地 PRN 码与输入信号的循环互相关，逐多普勒频点扫描。稳定版使用 **RustFFT**，Blood 版使用 `radio` 包中的双精度 FFT。
- **跟踪**（tracking）：对捕获到的信号进行精密跟踪，持续输出解扩后的符号、载噪比（C/N₀）和码相位/载波相位。当前生产实现采用**二阶 DLL + 二阶 Costas PLL**（两象限反正切鉴别器）。
- **DLL**（Delay Lock Loop）：码跟踪环，采用非相干早减迟归一化鉴别器（`dll_nc_e_minus_l_normalized`），E/L 间距可配。
- **PLL**（Phase Lock Loop）：载波相位跟踪环，默认 Costas PLL，对导航电文 180° 相位翻转免疫。
- **FLL**（Frequency Lock Loop）：未来可用于弱信号初始锁定或高动态场景的载波频率跟踪环。当前接收机尚未实现可工作的 FLL 辅助，因此 GUI 不暴露对应配置。
- **导航电文解码**（nav message decoding）：从跟踪输出的符号流中提取定位必需信息——星历（ephemeris）、电离层参数、UTC 参数、卫星健康状态。**不实现完整历书（almanac）解码**（离线场景已知大致时间，历书无必要）。
- **电离层延迟**（ionospheric delay）：单频接收机使用 GPS 广播的 **Klobuchar 模型**（8 参数 α₀-α₃, β₀-β₃），从导航电文第 4 子帧提取。
- **对流层延迟**（tropospheric delay）：采用 **Saastamoinen 模型**，气象参数先硬编码标准值（P=1013.25 hPa, T=20°C, RH=50%），后续考虑 GUI 可配。
- **伪距**（pseudorange）：利用卫星发射时间和本地接收时间计算的粗略距离，含钟差。M1 采用**相对伪距**（以 IQ 文件第一帧为时间零点），M2 解码 TOW 后转为绝对伪距。
- **PRN 码**（PRN code）：GPS L1 C/A 的 Gold 码序列，32 颗卫星各 1023 码片。采用**硬编码查找表**（`const PRN_CODES: [[i8; 1023]; 32]`），编译时生成。
- **多普勒频率**（doppler frequency）：卫星与接收机相对运动造成的载波频率偏移，典型范围 ±10 kHz。
- **捕获检测**（acquisition detection）：PCPS 结果中峰值/均值比超过设定阈值则判定信号存在，阈值由期望虚警率 PFA 推导。
- **PVT 解算**（PVT solution）：利用至少 4 颗卫星的伪距和多普勒测量，通过**加权最小二乘**（Weighted Least Squares, WLS）求解接收机位置（Position）、速度（Velocity）和时间（Time）。权重基于各卫星跟踪通道输出的 **C/N₀**（载噪比越高，权重越大）。

- **GPS 参考周**（GPS reference week）用于将 L1 C/A 的 10 位 LNAV 广播周号展开为完整 GPS 周号。周号来源可选自动识别、指定录制日期或手动参考周。参考周可以与定位历元所在周不同。UTC 取自扣除接收机钟差后的解算历元。依据不足时保留截断周号，周号冲突时保留位置和周内秒。见[实录对照](docs/validation/0.8.8/configuration.md#定位历元与-utc)。
- **PVT 候选解**（PVT candidate）：同一 PVT epoch 内由 Raw WLS、载波平滑 WLS（Smoothed）或 Kalman 产生的可比较解。候选解包含位置、速度、钟差、质量和卫星诊断；候选解存在不表示它被接收机采用。
- **最终选中解**（selected PVT solution）：接收机在一个 PVT epoch 内按质量门限和 `Kalman > Smoothed WLS > Raw WLS` 优先级自动选择的输出。GUI 默认曲线只展示最终选中解；历史结果中的选择不可由界面改写。
- **候选解比较**（candidate comparison）：针对当前选中 epoch 的只读专家诊断视图，对比 Raw、Smoothed 和 Kalman 候选解及其相对差值、可用状态和拒绝信息。它不改变最终选中解，也不触发重新处理。
- **解算任务记录**（processing run）：一次针对指定 IQ 文件、使用固定配置执行的完整接收机处理记录。记录具有独立身份和不可变配置快照，可处于排队、处理中、已完成、失败、已取消或已中断状态；已完成记录包含可跨应用重启查看的 PVT 历史与通道诊断结果。重复处理同一 IQ 文件仍产生新的解算任务记录。
- **已中断任务**（interrupted processing run）：应用或系统在任务正常终止前退出而留下的解算任务记录。已中断任务保留退出前产生的结果，但不包含可恢复的接收机内部状态；重新处理会创建新任务并从 IQ 文件开头开始。
- **解算任务队列**（processing run queue）：等待成为活动解算任务的有序任务集合。同一时刻最多存在一个活动解算任务；活动任务终止后，队首任务自动开始。排队任务可以取消或调整顺序，但不会并行占用接收机处理资源。
- **解算任务库**（processing run library）：本机持久保存解算任务记录的集合，为 GUI 侧边栏提供历史浏览、状态恢复和结果重放。解算任务库不复制或拥有原始 IQ 文件。
- **天空图**（sky plot）：以接收机为中心、天顶为圆心、地平线为外圈的卫星方位角/高度角极坐标视图。天空图按解算 epoch 展示卫星几何位置，并以有限的视觉编码表达通道状态、C/N₀ 和 PVT 使用状态；它不是卫星轨道或星座结构示意图。
- **活动解算任务**（active processing run）：当前由后台接收机持续处理的解算任务记录。活动解算任务独立于 GUI 当前查看内容，在用户浏览其他历史记录时仍继续处理并更新自身状态。
- **选中解算任务**（selected processing run）：GUI 主工作区当前展示的解算任务记录，可以是活动任务或任意历史任务。选中任务只控制查看焦点，不控制后台处理生命周期。

## MVP 分阶段路线

完整产品路线见 [`docs/roadmap.md`](docs/roadmap.md)；本节只保留最初的 M0-M2 分阶段定义。

| 阶段 | 交付物 | 验收标准 |
|---|---|---|
| **M0** | `gnss-core`：PRN 码生成 + PCPS 捕获（单通道、固定参数） | 给定已知的 IQ 测试文件，能正确检测到 ≥4 颗卫星，输出多普勒和码相位 |
| **M1** | + 跟踪 + 导航电文解码 | 能输出子帧数据（TLM+HOW），校验通过 |
| **M2** | + PVT + GUI | 完整端到端：选择文件 → 处理 → 地图上显示定位结果 + 图表 |

## 技术选型

- **线性代数**：**nalgebra**（`SMatrix` 栈上定长矩阵，适合 PVT 的 4×4~8×8 矩阵运算）
- **FFT**：**RustFFT**（纯 Rust，SIMD 加速，捕获用）
- **大文件 IO**：`IqReader` 使用 `BufReader<File>` 按采样布局顺序读取交错 IQ 或单路实采样。
- **并行化**：**Rayon**（每 chunk 内 32 通道相关器并行计算）
- **图表**：工作台用 Rune 的原生绘图接口绘制天空图、C/N₀ 历史曲线和 ENU 轨迹。图表共享回放游标和选星状态，按快照读取数据。
- **坐标转换**：**自己实现** WGS84 ECEF ↔ LLA（迭代算法，约 30 行）
- **PRN 码**：硬编码查找表 `const PRN_CODES: [[i8; 1023]; 32]`

## 系统架构

- **离线接收机**（offline receiver）：从本地 IQ 文件读取数据进行后处理，不做实时流式处理。采用**分段流式流水线**架构（见 ADR-0001）——IQ 文件按固定大小 chunk 分段读取，单遍遍历，每 chunk 内所有通道并行处理。
- **多通道并行处理**（multi-channel parallel）：所有 32 颗 GPS L1 C/A 卫星（PRN 1-32）同时捕获和跟踪。每个活跃通道维护独立的跟踪状态。
- **通道**（channel）处理一颗卫星的一种信号分量。同一记录中按 `SignalKey` 区分信号与 PRN，按 `SatelliteId` 统计独立卫星，见 [ADR-0002](docs/adr/0002-signal-trait-abstraction.md)。GPS L1 C/A 支持从捕获到定位。GPS L2C CM 单星预览支持捕获、跟踪和重捕，按 20 ms 码周期更新。重捕候选需经跟踪确认才算恢复。`sample` 表示码起点，`decision_sample_exclusive` 表示判决所需输入区间的右端点（不含）。
- **GPS L1C** 的 L1CD 数据分量采用 BOC(1,1)，L1CP 导频分量采用 TMBOC(6,1,4/33)，覆盖码为 L1CO。两者主码周期均为 10 ms。与同频的 GPS L1 C/A 分开记录。
- **CNAV-2** 是 GPS L1CD 上的导航电文。每帧 18 秒，SF1 的 TOI 指向下一帧。SF2 传输周数、ITOW、星历、钟差、L1C 健康及分量偏差，SF3 第 1 页包含电离层参数。L1CP 只提供导频观测。优先采用覆盖码与数据时标一致且偏差已知的导频，单颗卫星最多提供一条伪距。`receiver_time` 是接收机时刻，`system_time` 是定位后扣除接收机钟差的 GPS 时刻。
- **北斗 B1I** 的主码周期为 1 ms。D1 每个 20 ms 符号叠加 NH20，D2 每个符号持续 2 ms。北斗使用 Cxx 卫星标识和 BDT 时标。
- **GPS L2C 单频自主定位**（standalone GPS L2C PVT）在配置和导出中使用 `GPS-L2C`。CM 携带编码符号，CL 为长码导频，两者同星只计一次。取 CM 符号的绝对样点与通过校验的 CNAV 时间建立联系，对齐到全星共用的接收时刻。`sample` 是观测时刻，`processed_samples` 是当前处理批次的进度。旧 `GPS-L2CM` 记录只保留单星诊断。
- **GPS L5 单频自主定位**（standalone GPS L5 PVT）在配置和导出中使用 `GPS-L5`。Q5 导频用于捕获、跟踪和测码，I5 携带 CNAV，两者同星只计一次。单星选择和每轮 PRN 预算限制候选接纳与输出，仍保留其他 PRN 的干扰检查。
- **CNAV 接收机配置**（CNAV receiver settings）分别用于 GPS L2C 和 GPS L5。默认处理整段录制和 G01–G32，也可从文件开头限定毫秒数或指定单颗卫星。两条链路每 20 ms 更新跟踪环路，码环和载波环使用无量纲增益，早迟半间距按内部跟踪采样点表示。只使用本连续段的电文时标、星历、健康和偏差，不读外部导航文件或初始位置。
- **文件采样时钟**（file sample clock）以文件起点为零，交错数据每对 I/Q、实采样每个标量计一次。CNAV 定位内部跟踪频率为 L2C 10.23 Msps、L5 30.69 Msps。发布、进度、归档、回放和对照都用原文件时钟，`elapsed_s = sample / rate_hz`。L2C、L5、B1I、L1C 的输出间隔为 20–3000 ms，默认 200 ms。L2C、L5 步长 20 ms，B1I 步长 1 ms，L1C 步长 10 ms。末尾保留短历元。各文件采样原点独立，不能据此推断共钟。
- **广播健康状态**（broadcast health）取自同星 I5 CNAV MT10。按 IS-GPS-705 从 1 起算，第 54 位表示 L5，第 52 位表示 L1。0 表示健康，1 表示不健康。`l5_healthy` 和 `l1_healthy` 分别保存两项判读，尚未解出时留空。通过 CRC 不代表健康。
- **L5 健康检查策略**（L5 health policy）在一次运行中固定。默认 `strict` 要求 L5 健康。`research` 允许使用标为不健康的 L5。`l1_reference` 要求同一条 MT10 指示 L1 健康，无需 L1 文件。后两者均标记 `research_only=true`。三种策略都等待本次连续跟踪段的 MT10，失锁后重新判定。旧记录按严格模式读取。
- **合格伪距**（qualified pseudorange）要求通过所选健康检查，并满足跟踪质量、时标、星历、钟差和 Q5 信号间校正要求。`range_status` 区分 `no_lock`、`awaiting_mt10`、`unhealthy_mt10`（严格模式拒绝）、`unhealthy_l1_mt10`（L1 参考模式拒绝）、`missing_or_stale_cei`、`quality_or_time` 和 `available`。只有 `available` 表示存在合格伪距。至少四颗独立卫星有合格伪距才可尝试定位，实际入解另看 `used`。
- **读取 chunk**（read chunk）：IQ 文件每次进入有界流式流水线的可配置批次。接收机把读取批次继续切分为 1 ms GPS L1 C/A 跟踪步；捕获可以跨多个跟踪步进行非相干累积，跟踪环仍每 1 ms 更新一次。
- **GUI** 的稳定版程序 `gnsscope` 使用 Rune 构建。工作台提供文件选择、参数配置、任务队列、诊断图表、历史重放和 CSV 导出。Rune 运行记录和界面偏好保存在 `rune-runs.sqlite3`。
- **线程模型**：接收机在独立工作线程处理信号。稳定版使用 **Rayon**，按约 100 ms 的间隔通过 Rune 的 `handle.update` 提交进度和新增快照。Blood 版使用任务池并行捕获和跟踪，通过有界通道交付新增历元的索引及任务终态。两版均按 PRN 顺序合并通道结果，PVT 历元按时间顺序串行推进。
