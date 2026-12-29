//! Chinese display terms for run management and receiver configuration.
pub(super) fn lookup(s: &str) -> Option<&'static str> {
    Some(match s {
        "New run" => "新建运行",
        "Stopping" => "正在停止",
        "Running" => "运行中",
        "ACTIVE" => "运行中",
        "Latest" | "LATEST" => "最近运行",
        "Starting…" => "正在启动…",
        "Resume" => "继续",
        "Pause" => "暂停",
        "Cancel" => "取消",
        "Resume analysis" => "继续分析",
        "Pause analysis" => "暂停分析",
        "Cancel analysis" => "取消分析",
        "QUEUE" => "等待队列",
        "Move up" => "上移",
        "Move down" => "下移",
        "Remove" => "移除",
        "Move queued analysis up" => "上移排队任务",
        "Move queued analysis down" => "下移排队任务",
        "Remove queued analysis" => "移除排队任务",
        "History" | "HISTORY" => "历史记录",
        "Search runs" => "搜索运行记录",
        "Search name, date or #ID" => "搜索名称、日期或编号",
        "All" => "全部",
        "No saved runs yet." => "暂无历史记录",
        "No matching runs." => "没有匹配的记录",
        "Show more" => "显示更多",
        "RUN LANDMARKS" => "关键事件",
        "First acquisition" => "首次捕获",
        "First tracking trial" => "首次试跟踪",
        "First lock" => "首次锁定",
        "First fix" => "首次定位",
        "Loss of lock" => "失锁",
        "Reacquisition" | "reacquisition" => "重捕获",
        "Reacq. started" => "开始重捕",
        "Reacq. succeeded" => "重捕成功",
        "Paused" => "已暂停",
        "Processing" => "处理中",
        "Queued" | "QUEUED" => "排队中",
        "Preview" | "PREVIEW" => "预览",
        "Replay" => "回放",
        "Open replay" => "打开回放",
        "Loading replay…" => "正在加载回放…",
        "Replay failed" => "回放加载失败",
        "Cancel loading replay" => "取消加载回放",
        "Retry loading replay" => "重新加载回放",
        "Cancelled" => "已取消",
        "Failed" => "失败",
        "Complete" => "已完成",
        "No fix" => "未定位",
        "Start queue" => "启动队列",
        "Simulated observations  ·  100 ms" => "模拟观测量  ·  100 ms",
        "Simulated observations" => "模拟观测量",
        "Synthetic IQ" => "合成 IQ",
        "Synthetic GPS L1 C/A" => "合成 GPS L1 C/A",
        "Satellite & PVT demo" => "卫星与定位示例",
        "Unknown date" => "日期未知",
        "First file selected. Review its settings before adding another recording." => {
            "已选择第一个文件，请确认设置后再添加其他文件。"
        }
        "Waiting in queue" => "等待处理",
        "Start a new analysis" => "新建分析",
        "Analysis failed" => "分析失败",
        "Analysis cancelled" => "分析已取消",
        "Processing samples" => "正在处理采样数据",
        "GPS L1 C/A    /    OFFLINE RECEIVER" => "GPS L1 C/A    /    离线接收机",
        "Choose recording…" => "选择录制文件…",
        "Change file…" => "更换文件…",
        "Clear draft" => "清空草稿",
        "Continue draft" => "继续草稿",
        "Reset parameters" => "重置参数",
        "Available signal" => "可用信号",
        "Explore simulated data" => "查看模拟数据",
        "Queue analysis" => "加入队列",
        "Start analysis" => "开始分析",
        "Copy to draft" => "复制到草稿",
        "Run again" => "重新运行",
        "Draft" | "DRAFT" => "草稿",
        "Read only" => "只读",
        "Queue again" => "重新排队",
        "RINEX fallback" | "RINEX FALLBACK" => "备用星历",
        "Processing options" | "PROCESSING" => "处理选项",
        "Full recording" => "整段录制",
        "Layout" => "采样布局",
        "I only" => "仅 I 路",
        "Int8 I-only" => "Int8 仅 I 路",
        "Int16 LE I-only" => "Int16 LE 仅 I 路",
        "At nonzero IF, I-only input works when the signal and its mirror are separate." => {
            "仅 I 路适用于非零中频录制。请确认信号频带与镜像分开。"
        }
        "For nonzero IF, enter the recorded value. At zero IF, the Doppler sign is ambiguous." => {
            "若为非零中频录制，请填写实际中频。零中频下无法区分多普勒正负。"
        }
        "The IF is near 0 Hz. A mirror peak may interfere with acquisition." => {
            "中频接近 0 Hz，镜像峰可能干扰捕获。"
        }
        "At half the sample rate, the Doppler sign is ambiguous." => {
            "中频的绝对值等于采样率的一半，无法区分多普勒正负。"
        }
        "The IF is near half the sample rate. A mirror peak may interfere with acquisition." => {
            "中频的绝对值接近采样率的一半，镜像峰可能干扰捕获。"
        }
        "The Doppler search is clear of its mirror. Symmetric peaks are normal." => {
            "多普勒搜索范围与镜像已分开，频谱中出现对称的镜像峰是正常现象。"
        }
        "At zero IF, tracking and positioning may suffer. Use I/Q if available." => {
            "零中频下，跟踪和定位可能受影响。若同时录有 Q 路，建议选 I/Q。"
        }
        "The signal and its mirror coincide. Check the recorded sample rate and IF." => {
            "信号与镜像重合。请核对录制时的采样率和中频。"
        }
        "The Doppler search overlaps its mirror. Check the sample rate, IF and Doppler range." => {
            "多普勒搜索范围与镜像重叠。请核对采样率、中频和多普勒搜索范围。"
        }
        "On" => "开启",
        "Off" => "关闭",
        "ENV · GNSSCOPE_RINEX_NAV" => "环境变量 · GNSSCOPE_RINEX_NAV",
        "Search beside recording" => "在录制文件目录搜索",
        "Broadcast NAV only" => "仅使用广播星历",
        "Carrier aiding" => "载波辅助",
        "Hatch smoothing" => "Hatch 平滑",
        "Kalman filter" => "卡尔曼滤波",
        "Integer ms resolution" => "整毫秒求解",
        "RAIM exclusion" => "RAIM 剔除",
        "Average Doppler" => "多普勒平滑",
        "Adjacent RINEX" => "同目录 RINEX",
        "Environment path" => "环境变量路径",
        "Parallel acquisition" => "并行捕获",
        "Parallel tracking" => "并行跟踪",
        "No recording selected" => "未选择录制文件",
        "Add to queue" => "加入队列",
        "Reset recording" => "重置录制参数",
        "PRN 1 demo" => "单星示例",
        "Run example · 40 ms" => "运行单星示例 · 40 ms",
        "Zero IQ" => "零输入",
        "Run zero IQ · 40 ms" => "运行零输入示例 · 40 ms",
        "PVT demo" => "定位示例",
        "Unsupported preset version" => "不支持此模板版本",
        "Invalid initial coordinates" => "初始坐标无效",
        "Choose a GNSScope JSON preset under 1 MB" => "请选择小于 1 MB 的 GNSScope JSON 模板",
        "Receiver settings" => "接收机配置",
        "Fix invalid settings before exporting" => "请修正无效参数后再导出",
        "Save receiver settings" => "保存接收机配置",
        "Receiver preset saved" => "已保存接收机模板",
        "Open receiver settings" => "打开接收机模板",
        "Receiver preset loaded · Review the sample format and rate" => {
            "已载入模板，请核对采样格式和采样率"
        }
        "Recording check" => "录制文件检查",
        "Checking recording…" => "正在检查录制文件…",
        "Cannot check recording. Use “Change file” to retry." => {
            "无法检查录制文件，请点「更换文件」重试。"
        }
        "Load preset…" => "载入模板…",
        "Save preset…" => "保存模板…",
        "File not found. Use “Change file”." => "找不到录制文件，请点「更换文件」。",
        "File is unavailable. Choose a readable recording." => {
            "文件不可用，请选择可读取的录制文件。"
        }
        "Input file" => "输入文件",
        "File size is inconsistent with the selected interleaved IQ format." => {
            "文件大小与所选交错 IQ 格式不符。"
        }
        "All 32 GPS satellites" => "全部 32 颗 GPS 卫星",
        "Encoding" => "编码",
        "Sampling" => "采样率",
        "Window" => "分析时长",
        "Expected input" => "预计读取",
        "Search" => "搜索范围",
        "Doppler" => "多普勒",
        "PVT interval" | "pvt interval" => "定位间隔",
        "GPS reference week" | "gps reference week" => "GPS 参考周",
        "Enter a valid recording date from 1980-01-06 (YYYY-MM-DD)." => {
            "请输入有效的录制日期（YYYY-MM-DD），最早为 1980-01-06。"
        }
        "Recording time changed. Reselect the recording to refresh its INI." => {
            "录制时间已变化。请重新选择录制文件以刷新 INI。"
        }
        "Hatch  /  Kalman" => "Hatch / 卡尔曼",
        "Short or single-channel runs are for signal inspection. Use all PRNs and a longer recording for a position fix." => {
            "短时或单星运行适合信号检查。定位请使用全部 PRN 和更长的录制文件。"
        }
        "Initial position" => "初始位置",
        "Input" | "INPUT" => "输入",
        "ACQUISITION" => "捕获",
        "TRACKING" => "跟踪",
        "Cold scan" | "cold scan" => "冷启动扫描间隔",
        "Blind rescan" | "blind rescan" => "盲搜间隔",
        "Code gain" | "code gain" => "码环增益",
        "Carrier gain" | "carrier gain" => "载波环增益",
        "Tap radius" | "tap radius" => "早迟半间距",
        "samp" => "采样点",
        "Min peak / mean" | "min peak / mean" => "峰均比门限",
        "Min power ratio" | "min power ratio" => "跟踪功率门限",
        "Min range C/N₀" | "min range c/n₀" => "测距载噪比下限",
        "Min track C/N₀" | "min track c/n₀" => "跟踪载噪比下限",
        "Min coherence" | "min coherence" => "相干度下限",
        "CM coherence²" | "cm coherence²" => "CM 相干度平方",
        "Q5 coherence" | "q5 coherence" => "Q5 相干度",
        "Confirm periods" | "confirm periods" => "确认周期数",
        "Loss periods" | "loss periods" => "失锁周期数",
        "Min satellites" | "min satellites" => "定位最少卫星数",
        "Velocity residual" | "velocity residual" => "速度残差上限",
        "PRNs per scan" | "prns per scan" => "每轮搜索星数",
        "Early / late" | "early / late" => "早晚码间距",
        "C/N₀ samples" | "c/n₀ samples" => "载噪比样本数",
        "C/N₀ alpha" | "c/n₀ alpha" => "载噪比平滑系数",
        "Min PLL lock" | "min pll lock" => "PLL 锁定门限",
        "Min C/N₀" | "min c/n₀" => "载噪比下限",
        "Probation" | "probation" => "锁定确认时长",
        "Sample rate" | "sample rate" => "采样率",
        "IF offset" | "if offset" => "中频偏移",
        "Analysis window" | "analysis window" => "分析时长",
        "GPS PRN (0 = all)" | "gps prn (0 = all)" => "GPS PRN（0 全部）",
        "PRN (0 = all)" => "PRN（0=全部）",
        "BDS PRN (0 = all)" | "bds prn (0 = all)" => "北斗 PRN（0 全部）",
        "Enter 0 or distinct BeiDou PRNs from 1 to 63." => {
            "请输入 0 或不重复的北斗卫星号（1–63）。"
        }
        "Enter 0 or distinct GPS PRNs from 1 to 32." => "请输入 0 或不重复的 GPS 卫星号（1–32）。",
        "Invalid B1I or L1C receiver settings." => "请检查 B1I 或 L1C 接收机参数。",
        "Expected 4092–40000 kSps in whole kSps" => "采样率应为 4092–40000 kSps 的整数。",
        "The carrier search reaches Nyquist" => "中频绝对值与搜索半宽之和必须小于采样率的一半。",
        "Invalid component acquisition grid or threshold" => {
            "请检查多普勒搜索范围、步长和峰均比门限。"
        }
        "Invalid component retry interval or chunk size" => {
            "请检查冷启动、重捕间隔和每轮搜索星数。扫描间隔至少为积分时间加一个主码周期。"
        }
        "Keep the real IF clear of DC and Nyquist by 2.046 MHz plus the Doppler range." => {
            "实采样中频与零频和奈奎斯特频率均需相隔至少 2.046 MHz 加多普勒搜索半宽。"
        }
        "Integrate 1–4 whole primary code periods." => "积分时间应为主码周期的 1 至 4 倍。",
        "Invalid component loop gain or early/late spacing." => {
            "请检查码环增益、载波环增益和早迟间距。"
        }
        "Invalid component tracking or lock thresholds." => "请检查跟踪和锁定门限。",
        "Use a 20–3000 ms PVT interval aligned to the primary code period." => {
            "定位间隔应为 20–3000 ms，且须为主码周期的整数倍。"
        }
        "PRN (1–32)" | "prn (1–32)" => "PRN（1–32）",
        "Integration" | "integration" => "积分时间",
        "Peak / mean" | "peak / mean" => "峰均比",
        "Doppler range ±" => "多普勒范围 ±",
        "doppler range ±" => "多普勒范围",
        "Doppler step" | "doppler step" => "多普勒步长",
        "DLL bandwidth" | "dll bandwidth" => "DLL 带宽",
        "PLL bandwidth" | "pll bandwidth" => "PLL 带宽",
        "Sample rate must be 1023–24000 kSps." => "采样率应为 1023–24000 kSps。",
        "LabSat 4 INI" => "LabSat 4 配对 INI",
        gnss_core::io::labsat::MISSING => "请在 .LS4 文件旁放置唯一一份与录制同名的 INI 文件。",
        gnss_core::io::labsat::TRUNCATED => {
            "请核对 .LS4 文件长度和 INI 标注的时长，确保每个 8 字节数据块完整。"
        }
        gnss_core::io::labsat::CONFLICT => {
            "当前设置与 .LS4 元数据冲突，请重新选择录制文件并核对同名 INI。"
        }
        "Select the IQ recording beside the INI file." => "请选择与 INI 配对的 IQ 录制文件。",
        "Select a nonempty file of complete real samples." => {
            "请确认实采样文件非空，且最后一个采样点完整。"
        }
        "The LabSat 4 INI specifies interleaved I/Q." => "LabSat 4 的 INI 指定了交错 I/Q 布局。",
        "L5 health policy requires GPS-L5." => "L5 健康检查策略仅适用于 GPS-L5。",
        // Earlier runs can retain the old native-only input errors in SQLite.
        "GPS-L5 requires signed Int8 IQ, 30.69 Msps and zero IF." => {
            "GPS-L5 仅支持有符号 Int8 IQ、30.69 Msps 和零中频。"
        }
        "GPS-L5 requires a nonempty file of complete IQ pairs." => {
            "GPS-L5 需要非空且包含完整 IQ 对的文件。"
        }
        "GPS-L2C requires signed Int8 IQ, 10.23 Msps and zero IF." => {
            "GPS-L2C 仅支持有符号 Int8 IQ、10.23 Msps 和零中频。"
        }
        "GPS-L2C requires a nonempty file of complete IQ pairs." => {
            "GPS-L2C 需要非空且采样对完整的 IQ 文件。"
        }
        "GPS-L2C requires autonomous navigation." => "GPS-L2C 需要自主导航。",
        "Inconsistent CNAV receiver settings." => "CNAV 接收机设置不一致。",
        "CNAV requires autonomous navigation." => "CNAV 需要自主导航。",
        "Q5 correlation taps are one third of a chip apart." => "Q5 相关峰采样间隔为三分之一码片。",
        "CNAV requires a whole number of kSps." => "CNAV 采样率应为整数 kSps。",
        "Select a nonempty recording of complete samples." => "请选择包含完整采样的非空录制文件。",
        "L5 sample rate must be 22000–80000 kSps." => "L5 采样率应为 22000–80000 kSps。",
        "L2C sample rate must be 2500–32000 kSps." => "L2C 采样率应为 2500–32000 kSps。",
        "Keep the L5 IF at least 10.24 MHz from Nyquist and, for real samples, from DC." => {
            "L5 中频与奈奎斯特频率至少相距 10.24 MHz，实采样时与零频也须保持这一间隔。"
        }
        "Keep the L2C IF at least 1.033 MHz from Nyquist and, for real samples, from DC." => {
            "L2C 中频与奈奎斯特频率至少相距 1.033 MHz，实采样时与零频也须保持这一间隔。"
        }
        "CNAV output must be 20–3000 ms in steps of 20 ms." => {
            "CNAV 输出间隔应为 20–3000 ms，步长 20 ms。"
        }
        "Use 1–32 PRNs per scan." => "每轮搜索星数应为 1–32。",
        "Use 1–100 C/N₀ samples and a tracking minimum of 0–60 dB-Hz." => {
            "载噪比样本数应为 1–100，跟踪下限应为 0–60 dB-Hz。"
        }
        "CM squared coherence must be 0.6–1." => "CM 相干度平方应为 0.6–1。",
        "Q5 coherence must be 0.3–1." => "Q5 相干度应为 0.3–1。",
        "L2C requires 3–7 confirmation periods and immediate loss on a bad symbol." => {
            "L2C 需要连续 3–7 个周期确认，出现不合格符号即失锁。"
        }
        "L5 requires five NH20 periods and a loss threshold of 1–3 periods." => {
            "L5 需要 5 个 NH20 周期确认，失锁门限应为 1–3 个周期。"
        }
        "Invalid CNAV integration time." => "CNAV 积分时间无效。",
        "L2C Doppler step must be 5, 10 or 25 Hz." => "L2C 多普勒步长应为 5、10 或 25 Hz。",
        "L5 Doppler step must be 125, 250 or 500 Hz." => "L5 多普勒步长应为 125、250 或 500 Hz。",
        "L2C integration must be 20, 40 or 60 ms." => "L2C 积分时间应为 20、40 或 60 ms。",
        "L5 integration must be 4–20 ms." => "L5 积分时间应为 4–20 ms。",
        "Reacquisition must align with the receiver clock and be at most 60000 ms." => {
            "重捕间隔须为调度步长的整数倍，且不超过 60000 ms。"
        }
        "Code gain must be 0.01–0.35." => "码环增益应为 0.01–0.35。",
        "Carrier gain must be 0.1–0.8." => "载波环增益应为 0.1–0.8。",
        "Use 1–4 samples for L2C or 1–2 samples for L5 tap spacing." => {
            "早迟半间距应为 1–4 个采样点（L2C）或 1–2 个采样点（L5）。"
        }
        "CNAV C/N0 alpha must be 0.01–1." | "CNAV C/N₀ alpha must be 0.01–1." => {
            "CNAV 载噪比平滑系数应为 0.01–1。"
        }
        "L2C CM requires signed Int8 IQ, 10.23 Msps and zero IF." => {
            "L2C CM 仅支持有符号 Int8 IQ、10.23 Msps 和零中频。"
        }
        "L2C CM needs at least 40 ms of complete IQ pairs." => {
            "L2C CM 至少需要 40 ms 完整的 IQ 采样对。"
        }
        "Select one GPS PRN from 1 to 32." => "请选择一颗 GPS 卫星（PRN 1–32）。",
        "Signal conflicts with the recording INI." => "所选信号与录制文件的 INI 不符。",
        "Encoding, sample rate or IF conflicts with the INI. Reset parameters or change the file." => {
            "编码、采样率或中频与配套 INI 不符。请重置参数或更换文件。"
        }
        "This LabSat 4 recording requires GPS L5. Reset the recording settings." => {
            "这段 LabSat 4 录制使用 GPS L5，请重置录制设置。"
        }
        "Check the signal selection against the recording name." => {
            "请核对信号选择与录制文件名是否一致。"
        }
        "Unsupported LabSat 4 input layout. Expected one channel of signed Int8 I/Q." => {
            "不支持此 LabSat 4 输入布局。需要单路交错的有符号 Int8 I/Q。"
        }
        "Unsupported LabSat 4 band. The recording does not cover GPS L1 C/A." => {
            "不支持此 LabSat 4 频段。该录制文件未覆盖 GPS L1 C/A。"
        }
        "Intermediate frequency is outside Nyquist." => "中频超出奈奎斯特范围。",
        "Analysis window must be at least 1 ms." => "分析时长至少为 1 ms。",
        "Analysis window exceeds the supported sample count." => {
            "分析时长对应的采样点数超出支持范围。"
        }
        "GPS PRN must be 0–32 (0 searches all satellites)." => {
            "GPS PRN 应为 0–32，0 表示搜索全部卫星。"
        }
        "Integration window must be 1–40 ms." => "积分时间应为 1–40 ms。",
        "Peak / mean threshold must be 1–100." => "峰均比门限应为 1–100。",
        "Select a Doppler range on the acquisition grid." => {
            "多普勒范围应在标明的区间内，且为频率步长的整数倍。"
        }
        "Peak / mean is outside the supported range." => "峰均比门限超出标明的范围。",
        "Tracking power must be 6–100 ×." => "跟踪功率门限应为 6–100 倍。",
        "Range C/N₀ must be 25–60 dB-Hz." => "测距载噪比下限应为 25–60 dB-Hz。",
        "A fix requires 4–32 satellites." => "定位最少卫星数应为 4–32 之间的整数。",
        "Velocity residual must be 0.01–10 m/s." => "速度残差上限应为 0.01–10 m/s。",
        "Select a rescan interval aligned to the receiver clock." => {
            "盲搜间隔应在标明的区间内，且为时间步长的整数倍。"
        }
        "The CNAV search step and output interval are fixed." => {
            "CNAV 接收机的频率步长和输出间隔固定。"
        }
        "Doppler range must be 1–100000 Hz." => "多普勒范围应为 1–100000 Hz。",
        "Doppler step must be positive and allow at most 201 search bins." => {
            "多普勒步长应为正数，搜索频点不能超过 201 个。"
        }
        "Loop bandwidths must be 0.05–100 Hz." => "环路带宽应为 0.05–100 Hz。",
        "Cold scan must be 1–600000." => "冷启动扫描间隔应为 1–600000。",
        "Reacquisition must be 1–600000." => "重捕获间隔应为 1–600000。",
        "PRNs per scan must be 1–32." => "每轮搜索星数应为 1–32。",
        "Early / late must be 0.05–1.0." => "早晚码间距应为 0.05–1.0。",
        "C/N₀ samples must be 2–1000." => "载噪比样本数应为 2–1000。",
        "C/N₀ alpha must be 0.0–1.0." => "载噪比平滑系数应为 0.0–1.0。",
        "Min PLL lock must be 0.0–1.0." => "PLL 锁定门限应为 0.0–1.0。",
        "Min C/N₀ must be 0.0–80.0." => "载噪比下限应为 0.0–80.0。",
        "Probation must be 1–1000." => "锁定确认时长应为 1–1000。",
        "PVT interval must be 1–60000." => "定位间隔应为 1–60000。",
        "Saved signal data is unavailable" => "归档信号数据不可用",
        "Library unavailable" => "运行记录库不可用",
        "No complete samples in this file" => "文件中没有完整采样点",
        _ => return None,
    })
}

pub(super) fn dynamic(s: &str) -> Option<String> {
    if (s.starts_with("Unsupported LabSat 4 band") || s.starts_with("This LabSat 4 recording"))
        && let Some((band, rate)) = s.split_once('\n')
    {
        return Some(format!(
            "{}\n{}",
            super::chinese(band)?,
            super::chinese(rate)?
        ));
    }
    if let Some(hz) = s
        .strip_prefix("Unsupported LabSat 4 sample rate: ")
        .and_then(|s| {
            s.strip_suffix(" Hz. Use a recording sampled at 1023–24000 kSps in whole kSps.")
        })
    {
        return Some(format!(
            "不支持 LabSat 4 的 {hz} Hz 采样率。录制采样率须为 1023–24000 kSps 范围内的整数 kSps。"
        ));
    }
    if let Some(rest) = s.strip_prefix("Read only · ") {
        return Some(format!("只读 · {}", lookup(rest).unwrap_or(rest)));
    }
    if let Some(rest) = s.strip_prefix("Epoch ") {
        return Some(format!("历元 {rest}"));
    }
    if let Some(rest) = s.strip_prefix("Replay  #")
        && let Some((id, status)) = rest.split_once(" · ")
    {
        return Some(format!(
            "回放  #{id} · {}",
            lookup(status).unwrap_or(status)
        ));
    }
    if let Some((n, status)) = s.split_once(" used  ·  ") {
        return Some(format!(
            "{n} 参与定位 · {}",
            super::lookup(status).unwrap_or(status)
        ));
    }
    if let Some(rest) = s
        .strip_prefix("Added to queue · ")
        .and_then(|v| v.strip_suffix(" waiting"))
    {
        return Some(format!("已加入队列 · {rest} 项等待中"));
    }
    if let Some(rest) = s
        .strip_prefix("Enter a valid ")
        .and_then(|v| v.strip_suffix('.'))
    {
        return Some(format!("请输入有效的{}。", lookup(rest).unwrap_or(rest)));
    }
    if let Some(idx) = s.strip_prefix("Position ").and_then(|v| {
        v.strip_suffix(" · This configuration is frozen. Copy it to edit a new analysis.")
    }) {
        return Some(format!(
            "队列第 {idx} 项 · 此配置只读，复制到草稿后可修改。"
        ));
    }
    for (prefix, zh) in [
        ("CSV saved · ", "CSV 已保存 · "),
        ("Could not export: ", "导出失败 · "),
        ("Queued ", "排队中 "),
        ("Could not read IQ: ", "IQ 读取失败 · "),
        ("Could not read recording: ", "录制文件读取失败 · "),
        ("Could not save settings · ", "设置保存失败 · "),
        ("Run was not saved: ", "运行记录保存失败 · "),
        ("Preset was not loaded · ", "模板载入失败 · "),
        ("Seed ", "初始位置 "),
        ("Processing  ", "处理中  "),
        ("Paused  ", "已暂停  "),
        ("Could not read archive: ", "读取记录失败 · "),
        ("Could not open archive: ", "打开记录库失败 · "),
        ("Could not replay run: ", "回放失败 · "),
    ] {
        if let Some(rest) = s.strip_prefix(prefix) {
            return Some(format!("{zh}{rest}"));
        }
    }
    for (tail, zh) in [
        (" tracked", " 颗跟踪"),
        (" saved", " 条记录"),
        (" · interleaved I/Q", " · 交错 I/Q"),
        (" · I only", " · 仅 I 路"),
        (" · single channel", " · 单通道"),
        (
            " samples processed · No saved observations",
            " 个采样点 · 未保存观测量",
        ),
        (" samples processed", " 个采样点已处理"),
        (" samples", " 个采样点"),
        (" scans", " 次搜索"),
    ] {
        if let Some(rest) = s.strip_suffix(tail) {
            return Some(format!(
                "{}{zh}",
                rest.replace(" samples   /   ", " 个采样点   /   ")
            ));
        }
    }
    None
}
