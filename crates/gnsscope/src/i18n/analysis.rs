//! Analysis pages. Keep standard GNSS abbreviations, units and recorded values intact.
pub(super) fn lookup(s: &str) -> Option<&'static str> {
    Some(match s {
        "Acquiring" => "捕获中",
        "Reacquiring" => "重捕获中",
        "Suspect" => "可疑",
        "Weak tracking" => "弱跟踪",
        "Tracking correlation peak" => "跟踪相关峰",
        "detected" => "已捕获",
        "none" | "NONE" => "无",
        "256-POINT FFT" => "256 点 FFT",
        "RAW" => "原始解",
        "SMOOTHED" => "平滑解",
        "KALMAN" => "卡尔曼解",
        "lost" => "失锁",
        "selected" => "选用",
        "eligible" => "可用",
        "rejected" => "拒绝",
        "unavailable" => "不可用",
        "NO DATA" => "暂无数据",
        "NO TELEMETRY IN THIS RUN" => "本次运行无遥测数据",
        "NO CONFIRMED LOCK IN THIS RUN" => "本次运行暂无确认锁定的卫星",
        "NO CONFIRMED LOCK AT CURSOR" => "当前历元无确认锁定的卫星",
        "Inspect acquisition results or raw diagnostics for channel activity." => {
            "可在捕获页或原始诊断中查看通道活动。"
        }
        "Show raw channels" => "显示原始通道",
        "Show tracked channels only" => "仅显示跟踪通道",
        "Trial" => "试跟踪",
        "Tracking history" => "跟踪历史",
        "Tracking metric" => "跟踪指标",
        "Position reference" => "位置参考点",
        "Power scale" => "功率刻度",
        "Peak navigation" => "捕获峰导航",
        "Chart range" => "图表范围",
        "Chart cursors" => "图表游标",
        "Single-satellite tracking" => "单星同步诊断",
        "Open single-satellite tracking" => "打开单星同步诊断",
        "Return to multi-satellite tracking" => "返回多星跟踪",
        "Select a satellite to open single-satellite tracking" => "选择卫星后打开单星同步诊断",
        "Synchronized tracking and navigation" => "跟踪与导航同步图",
        "Drag to seek · Wheel to zoom · Shift-wheel to scroll" => {
            "拖动定位 · 滚轮缩放 · Shift 加滚轮滚动"
        }
        "Zoom in on time" => "放大时间轴",
        "Zoom out on time" => "缩小时间轴",
        "No navigation" => "无导航数据",
        "Unconfirmed lock" => "未确认锁定",
        "Unconfirmed" => "未确认锁定",
        "No NAV" => "无导航数据",
        "Restored" => "恢复锁定",
        "Bit sync" => "位同步",
        "Subframes" => "子帧",
        "Ephemeris" => "星历",
        "chips" => "码片",
        "Event ticks show acquisition, reacquisition and loss of lock." => {
            "短刻度标记捕获、重捕获和失锁。"
        }
        "Time chart" => "时间图表",
        "Wheel to zoom · Shift-wheel to scroll · Double-click to expand" => {
            "滚轮缩放 · Shift 加滚轮滚动 · 双击放大"
        }
        "Expanded chart" => "放大图表",
        "Expand chart" => "放大图表",
        "Close expanded chart" => "返回原图",
        "Drag a zoom box" => "拖动框选放大",
        "Reset chart view" => "重置图表范围",
        "Y-axis limits" => "纵轴范围",
        "Auto Y-axis" => "自动调整纵轴",
        "Y minimum" => "纵轴下限",
        "Y maximum" => "纵轴上限",
        "Apply manual limits" => "应用手动范围",
        "Auto" => "自动",
        "Manual" => "手动",
        "Enter finite limits with minimum below maximum." => "请输入有限数值，且下限小于上限。",
        "Place cursor A" => "设置游标 A",
        "Place cursor B" => "设置游标 B",
        "Awaiting placement" => "待放置",
        "Placed" => "已放置",
        "Unset" => "未设置",
        "Click the plot or use the current snapshot" => "点击图表，或使用当前快照",
        "Click a snapshot for cursor A" => "点击快照设置游标 A",
        "Click a snapshot for cursor B" => "点击快照设置游标 B",
        "Clear A and B" => "清除游标 A 和 B",
        "Hide trace" => "隐藏曲线",
        "Satellite" => "卫星",
        "Show trace" => "显示曲线",
        "Select this satellite across pages" => "选择此卫星并联动其他页面",
        "Click to toggle · Double-click to isolate or restore all" => {
            "单击切换显隐，双击独显或恢复全部"
        }
        "Δ value" => "差值",
        "Valid samples" => "有效样本",
        "Min / Max / Mean" => "最小／最大／均值",
        "Raw channel diagnostics" => "原始通道诊断",
        "No channel diagnostics at this cursor" => "当前历元无通道诊断数据",
        "No locked samples for this metric at the cursor" => "当前历元无确认锁定的此项数据",
        "No locked samples for this metric in the run" => "本次运行无确认锁定的此项数据",
        "NO FIX" => "未定位",
        "EPOCH" => "历元",
        "Fix" => "定位",
        "Used / tracked" => "使用 / 跟踪",
        "Speed m/s" => "速度 m/s",
        "Height m" => "高程 m",
        "Mean C/N₀ dB-Hz" => "平均载噪比 dB-Hz",
        "GPS WK · SOW" => "GPS 周 · 周内秒",
        "NO PVT FIX IN THIS RUN" | "NO FIX IN THIS RUN" => "本次运行没有定位解",
        "NO FIX AT CURSOR" => "当前时刻未定位",
        "REF = FIRST FIX" => "参考点为首次定位",
        "ENU trajectory" => "ENU 轨迹",
        "NO C/N₀ OBSERVATIONS" => "暂无载噪比观测量",
        "Rows" => "分行",
        "Overlay" => "叠加",
        "Bars" => "条形",
        "C/N₀ history" => "载噪比历史",
        "Previous satellites" => "上一组卫星",
        "Next satellites" => "下一组卫星",
        "LOST" => "失锁",
        "BAR cursor" => "当前值",
        "│ run mean" => "│ 平均值",
        "│ run peak" => "│ 峰值",
        "GPS week" => "GPS 周",
        "10-bit" => "10 位",
        "Need reference week" => "需参考周",
        "Week conflict" => "周号冲突",
        "Solution time was not recorded." => "此记录未保存解算时间。",
        "UTC at the clock-corrected solution epoch." => "扣除接收机钟差后的解算历元 UTC 时间。",
        "Check the recording date, reference week and navigation file. The week sources disagree or the reference is ambiguous." => {
            "周号不一致或参考周有歧义。请核对录制日期、参考周和导航文件。"
        }
        "LNAV repeats every 1024 weeks. Choose a recording date or reference week under PVT and run again to resolve UTC." => {
            "LNAV 周号每 1024 周重复一次。请在 PVT 中指定录制日期或手动输入参考周，重新分析以确定 UTC。"
        }
        "GPS SOW" => "GPS 周内秒",
        "GPS TOD" => "GPS 日内时",
        "LATITUDE" | "Latitude" => "纬度",
        "LONGITUDE" | "Longitude" => "经度",
        "HEIGHT" | "Height" => "高程",
        "EAST" | "East" => "东向",
        "NORTH" | "North" => "北向",
        "UP" | "Up" => "天向",
        "SPEED" | "Speed" => "速度",
        "SVs used" => "使用星数",
        "Trk / vis" => "跟踪 / 可见",
        "No converged PVT fix in this run" => "本次运行无收敛定位解",
        "PVT solution" => "PVT 解算",
        "Fix age" | "PVT AGE" => "定位解时龄",
        "STATE" | "STATUS" => "状态",
        "DOPPLER Hz" => "多普勒 Hz",
        "PSEUDORANGE m" => "伪距 m",
        "AZ °" => "方位角 °",
        "EL °" => "仰角 °",
        "MEAN" | "Mean" => "均值",
        "PEAK" | "Peak" => "峰值",
        "SEEN %" => "可见率 %",
        "Sort by" => "排序依据",
        "Ascending" => "升序",
        "Descending" => "降序",
        "Satellite observations" => "卫星观测量",
        "USED" | "Used" => "使用",
        "EXCL" => "排除",
        "NO SATELLITE OBSERVATIONS AT CURSOR" => "当前时刻没有卫星观测量",
        "Satellites" | "SATELLITES" => "卫星",
        "Locked" => "锁定",
        "Tracking" => "跟踪",
        "Searching" => "搜索中",
        "Lost" => "失锁",
        "Weak" => "弱信号",
        "Acquired" => "已捕获",
        "Coasting" => "保持",
        "Idle" => "空闲",
        "Pull-in" => "牵入",
        "NO GEOMETRY AT CURSOR" => "当前时刻无卫星几何信息",
        "Select a PRN to focus" => "选择卫星以聚焦",
        "NOT REPORTED" => "暂无报告",
        "AZIMUTH" | "Azimuth" => "方位角",
        "ELEVATION" | "Elevation" => "仰角",
        "Visible" => "可见",
        "Mean el." => "平均仰角",
        "Used in PVT" => "参与定位",
        "Visible, not used" => "可见，未参与定位",
        "Lost lock" => "失锁",
        "Sky view" => "天空图",
        "Az / El · 15° rings" => "方位角 / 仰角 · 每圈 15°",
        "PCPS search" => "PCPS 搜索",
        "RUN SETTINGS" => "运行配置",
        "THRESHOLD" => "门限",
        "INTEGRATION" => "积分时间",
        "DOPPLER" => "多普勒",
        "SCANS (RUN)" => "总扫描次数",
        "No peak" => "无峰值",
        "PEAK/MEAN" | "RATIO" => "峰均比",
        "CODE chip" => "码相位 chip",
        "AT s" => "时刻 s",
        "LATEST s" | "TIME s" => "最近 s",
        "SCANS" => "扫描次数",
        "RESULT" => "结果",
        "CHANNEL" => "通道",
        "Acquisition log" => "捕获记录",
        "Acquisition results by satellite" => "逐星捕获结果",
        "No acquisition record at or before the cursor. Runs saved before diagnostics, and epochs between scans, carry none." => {
            "截至当前时刻暂无捕获记录。旧版记录和扫描间隔内的历元可能没有诊断数据。"
        }
        "Open a recording or run the example" => "打开录制文件或运行示例",
        "No searched PRNs yet" => "尚未搜索卫星",
        "Peak vs threshold" => "峰值与门限",
        "below threshold" => "低于门限",
        "│ threshold" => "│ 门限",
        "Search plane" => "搜索平面",
        "2D heatmap" => "二维热图",
        "3D surface" => "三维曲面",
        "Scan summary" => "扫描概览",
        "Acquisition scan" => "捕获扫描",
        "Choose matrix PRN" => "选择矩阵卫星",
        "Current PRN" => "当前卫星",
        "The first saved scan is ahead of the replay cursor. Move the cursor forward to view it." => {
            "首份已保存扫描晚于当前回放游标。向后拖动游标即可查看。"
        }
        "Follow focus" => "跟随面板选星",
        "Saved scan" => "已保存的扫描",
        "Previous saved scan" => "上一份已保存扫描",
        "Next saved scan" => "下一份已保存扫描",
        "Follow latest scan at cursor" => "跟随游标处最新扫描",
        "Linear" => "线性",
        "Relative power in decibels" => "以分贝显示相对功率",
        "Linear relative power" => "显示线性相对功率",
        "Locate main peak" => "定位主峰",
        "Zoom around main peak" => "放大主峰邻域",
        "Simulated scan" => "模拟扫描",
        "Synthetic IQ scan" => "合成 IQ 扫描",
        "Recorded IQ scan" => "录制 IQ 扫描",
        "Recorded I-only scan" => "单路实采样扫描",
        "Main peak" => "主峰",
        "Power" => "功率",
        "Pinned cursor" => "固定游标",
        "Below detection threshold" => "本次未通过捕获门限",
        "Detection result unavailable" => "未保存判定结果",
        "All bins have zero power" => "所有网格点的功率均为零",
        "No PCPS matrix was saved. Reanalyze the original recording to inspect the search grid." => {
            "此运行未保存 PCPS 矩阵。重新分析原录制文件即可查看搜索网格。"
        }
        "The saved PCPS matrix is invalid. Reanalyze the original recording." => {
            "保存的 PCPS 矩阵无效。请重新分析原录制文件。"
        }
        "The first saved scan for this PRN is ahead of the replay cursor. Move the cursor forward to view it." => {
            "该 PRN 的首份已保存扫描晚于当前回放游标。向后拖动游标即可查看。"
        }
        "Go to saved scan" => "跳转至已保存扫描",
        "No PCPS matrix was saved for this PRN. Choose another PRN or reanalyze the original recording." => {
            "此 PRN 未保存 PCPS 矩阵。请选择其他卫星，或重新分析原录制文件。"
        }
        "PCPS correlation heatmap" => "PCPS 相关功率热图",
        "PCPS correlation surface" => "PCPS 相关功率曲面",
        "Code phase slice" => "码相位切片",
        "Doppler slice" => "多普勒切片",
        "Code phase (chip)" => "码相位 (chip)",
        "Doppler (Hz)" => "多普勒 (Hz)",
        "Height (dB)" => "高度 (dB)",
        "Height (P/Pmax)" => "高度 (P/Pmax)",
        "Relative power (dB)" => "相对功率 (dB)",
        "Relative power (P/Pmax)" => "相对功率 (P/Pmax)",
        "Grouped heatmap cells show their maximum. The cursor reads one saved bin." => {
            "热图合并网格时显示组内最大值。游标读取单个已保存网格点。"
        }
        "Cursor" => "游标",
        "Hover to inspect · Click to pin · Drag to pan · Wheel or pinch to zoom" => {
            "悬停读数 · 单击固定 · 拖动平移 · 滚轮或捏合缩放"
        }
        "Drag to rotate · Use the slices to move the cursor" => "拖动旋转 · 在切片上移动游标",
        "Hover to inspect · Click or drag to pin" => "悬停读数 · 单击或拖动固定",
        "DOPPLER × CODE PHASE" => "多普勒 × 码相位",
        "Vertical: 0–1023 chips. Filled = detected, ring = best noise peak." => {
            "纵轴为 0–1023 码片。实心点表示捕获，空心点表示最强噪声峰。"
        }
        "Raw" => "原始解",
        "Smoothed" => "平滑解",
        "Kalman" => "卡尔曼解",
        "Available" => "可用",
        "Not converged" => "未收敛",
        "Need 5 sats" => "冷启动需五星",
        "No valid start" => "冷启动未通过",
        "Rejected" => "已拒绝",
        "Unavailable" => "不可用",
        "Candidate comparison" => "候选解对比",
        "Metric" => "指标",
        "NO PVT CANDIDATES" => "无候选解",
        "No PVT epoch produced candidate solutions in this run, or it was saved before candidates were recorded." => {
            "本次运行未产生候选解，或旧记录未保存候选解。"
        }
        "DIFFERENCES FROM" => "差值基准",
        "Candidates at cursor" => "当前历元候选解",
        "No PVT epoch is current at this cursor." => "当前时刻没有有效定位解。",
        "Offsets use the selected reference. Only eligible candidates can supply the receiver fix." => {
            "偏移量相对于所选基准。接收机只会采用通过质量检查的候选解。"
        }
        "KIND" => "类型",
        "LAT °" => "纬度 °",
        "LON °" => "经度 °",
        "H m" => "高程 m",
        "SATS" => "卫星数",
        "base" => "基准",
        "PVT candidate solutions" => "候选定位解",
        "No candidate solutions at this cursor. A PVT epoch needs at least four usable satellites." => {
            "当前时刻没有候选解，定位至少需要四颗可用卫星。"
        }
        "Relative offsets" => "相对偏移",
        "EAST / NORTH · m" => "东向 / 北向 · m",
        "Choose an available basis to see where the other solutions fall around it." => {
            "选择可用的参考解，查看其他解的相对位置。"
        }
        "No other candidate has converged at this epoch." => "此历元没有其他收敛的候选解。",
        "Difference over time" => "差值时间序列",
        "HORIZONTAL · m" => "水平 · m",
        "PLL lock" | "PLL LOCK" => "PLL 锁定度",
        "DLL error" | "DLL ERROR" => "DLL 误差",
        "Run median" | "run median" => "中位数",
        "Pinned" => "指定参考点",
        "Linear trend" => "线性趋势",
        "first fix" => "首次定位",
        "least-squares line through the run" => "全程最小二乘拟合直线",
        "SYNC ms" => "同步 ms",
        "SF #" => "子帧号",
        "LAST SF" => "最新子帧",
        "AGE s" => "时龄 s",
        "HEALTH" => "健康状态",
        "Navigation message" => "导航电文",
        "Navigation decoding help" => "导航解码说明",
        "Navigation decoding per satellite" => "逐星导航解码",
        "No channel is tracking at this cursor, so nothing is being decoded" => {
            "当前时刻无跟踪通道，暂无解码数据"
        }
        "Bit sync starts after about two seconds of tracking. Each subframe lasts 6 s, and the ephemeris needs subframes 1–3, so a first complete set takes at least 18 s of lock." => {
            "跟踪约 2 秒后开始位同步。每个子帧持续 6 秒，完整星历需要子帧 1–3，至少要连续锁定 18 秒。"
        }
        "Awaiting bit sync" => "等待位同步",
        "Not tracking" => "未跟踪",
        "Ephemeris decoded" => "星历已解码",
        "Decoding subframes" => "正在解码子帧",
        "Bit synchronised" => "已位同步",
        "Decoded parameters" => "已解码参数",
        "This run was saved before navigation diagnostics were recorded" => {
            "旧版记录未保存导航诊断数据"
        }
        "Needs a position fix" => "等待定位解",
        "EPHEMERIDES" => "星历",
        "IONOSPHERE" => "电离层",
        "Klobuchar valid" => "Klobuchar 有效",
        "Not decoded" => "未解码",
        "IONO SOURCE" => "电离层参数来源",
        "GPS TIME" => "GPS 时间",
        "no current fix" => "当前未定位",
        "Soft symbols" => "软符号",
        "No navigation symbols yet. Symbols appear once a channel has bit synchronised." => {
            "等待通道完成位同步后显示导航符号。"
        }
        "SYMBOLS" => "符号数",
        "SIGN CHANGES" => "符号翻转",
        "MEAN LEVEL" => "平均电平",
        "Each bar is one 20 ms symbol, newest on the right, scaled to the strongest symbol shown. Sign flips are data bit transitions." => {
            "每根柱对应 20 ms 的符号，按最大幅值归一化。右侧为最新符号，正负翻转表示数据位跳变。"
        }
        "Subframe arrivals" => "子帧到达时间",
        "DRAG TO SCRUB" => "拖动定位",
        "No subframe has been decoded in this run. A subframe takes 6 s; short recordings may end before one completes." => {
            "本次运行尚未解码出子帧。单个子帧持续 6 秒，录制时长可能不足。"
        }
        "Tick height grows with subframe number (1–5). Amber line is the cursor." => {
            "刻度高度对应子帧号（1–5），琥珀色竖线表示游标。"
        }
        "A fix needs at least four healthy channels with decoded ephemeris and time. Check the Tracking and Navigation pages for what is missing." => {
            "定位至少需要四颗健康卫星的星历和时间，请在跟踪与导航页检查解码状态。"
        }
        "Pin cursor" => "固定当前点",
        "Clear pin" => "清除参考点",
        "Move the cursor to a fix and pin it to set the reference." => {
            "将游标移到有定位解的时刻，再固定该解作为参考。"
        }
        "Error over time" => "偏差时间序列",
        "Horizontal scatter" => "水平散点图",
        "◆ cursor" => "◆ 当前时刻",
        "North up, east right. Bright dots are fixes up to the cursor." => {
            "上北右东，亮点表示截至游标时刻的定位解。"
        }
        "Fix at cursor" => "当前时刻定位解",
        "FIX SOURCE" => "解算时刻",
        "The first fix comes later in this run." => "尚未到首次定位时刻。",
        "SOLUTION" => "解类型",
        "RESIDUAL RMS" => "残差 RMS",
        "CLOCK BIAS" => "接收机钟差",
        "Run statistics" => "运行统计",
        "ALL FIXES" => "全部定位解",
        "No fixes to summarise" => "无定位解可供统计",
        "FIXES" => "定位次数",
        "RMS H" => "水平 RMS",
        "RMS V" => "垂直 RMS",
        "MAX H" => "水平最大值",
        "MEAN E / N / U" => "均值 E / N / U",
        "Pseudorange residuals" => "伪距残差",
        "AT CURSOR · m" => "当前时刻 · m",
        "No residuals at this epoch. They exist only while a current fix was computed from tracked satellites." => {
            "此历元没有伪距残差，仅在跟踪卫星参与定位解算时显示。"
        }
        "Grey band is the pseudorange sigma. ✕ marks a satellite excluded by RAIM; unfilled satellites were not used." => {
            "灰色区域表示伪距标准差。✕ 表示 RAIM 剔除的卫星，空心点表示未参与定位的卫星。"
        }
        "Clipping" => "削顶率",
        "DC offset" => "直流偏移",
        "I/Q gain" => "I/Q 增益差",
        "Quadrature" => "正交误差",
        "IQ front end" => "IQ 前端",
        "Real input" => "单路实采样",
        "No front-end statistics were stored for this epoch (older saved runs omit them)" => {
            "此历元未保存前端统计量，旧版记录可能缺少这些数据。"
        }
        "Block" => "数据块",
        "AMPLITUDE HISTOGRAM · −FS → +FS" => "幅度直方图 · −FS → +FS",
        "Front-end history" => "前端指标变化",
        "Process a recording to see front-end history" => "处理录制文件后显示前端指标",
        "No front-end statistics in this run (older saved runs omit them)" => {
            "本次运行未保存前端统计量。"
        }
        "RMS LEVEL · dBFS" => "均方根电平 · dBFS",
        "DC OFFSET · % FS" => "直流偏移 · % FS",
        "Spectrum summary" => "频谱统计",
        "No FFT at this epoch" => "当前历元没有频谱数据",
        "NOISE FLOOR" => "噪声底",
        "PEAK OFFSET" => "峰值频偏",
        "DC SPUR" => "直流杂散",
        "Floor is the median bin; spur is the centre bin above that floor." => {
            "噪声底取各频点功率的中位数，直流杂散取中心频点相对噪声底的增量。"
        }
        "NO TRACKED SATELLITES" => "无跟踪卫星",
        "No channel reached tracking in this run. Acquisition may not have found a signal; see the Acquisition page." => {
            "没有通道进入跟踪，请在捕获页检查信号检测结果。"
        }
        "LOCK" => "锁定度",
        "BIT ms" => "比特 ms",
        "Channels" => "跟踪通道",
        "Tracking channels at the cursor" => "当前跟踪通道",
        "No channel is searching or tracking at this cursor" => "当前时刻没有搜索或跟踪通道",
        "Correlators" => "相关器",
        "No correlator output for this satellite at the cursor. The channel was not tracking, or the run predates diagnostics." => {
            "当前卫星没有相关器输出，可能未在跟踪或历史记录缺少诊断数据。"
        }
        "PROMPT" => "即时",
        "EARLY" => "超前",
        "LATE" => "滞后",
        "Prompt phase" => "即时支路相位",
        "No prompt samples at or before the cursor for this satellite." => {
            "截至当前时刻，这颗卫星还没有即时支路采样。"
        }
        "IN-PHASE ENERGY" => "同相能量",
        "SAMPLES" => "采样点数",
        "Costas PLL puts the data signal on the I axis (either sign). A cloud that smears towards Q means carrier phase noise." => {
            "Costas 环将数据信号锁定在 I 轴的正负两侧。点云沿 Q 轴扩散通常表示存在载波相位噪声。"
        }
        "Example run · Eight GPS channels, with a G16 tracking interruption from 5.2 to 6.4 seconds." => {
            "模拟运行 · 8 个 GPS 通道，G16 在 5.2 至 6.4 秒期间失锁。"
        }
        "TIME" => "时间",
        "DETAIL" => "详情",
        "Nothing of this kind happened in the recorded epochs" => "记录的历元中没有此类事件",
        "Current" => "当前",
        "Run comparison" => "跨运行对比",
        "Pin this run" => "设为参考",
        "Replace reference" => "替换参考",
        "Pin a reference, then open another run in History. Samples are matched by elapsed time from the start of each file." => {
            "固定参考运行，再从历史记录中打开另一次运行。两组快照按文件起点的相对时间匹配。"
        }
        "Clear" => "清除",
        "No reference snapshot at this elapsed time. Choose a shared time on the ruler." => {
            "此时刻没有对应的参考快照，请选择两次运行共有的时刻。"
        }
        "Elapsed-time match" => "相对时间对齐",
        "Satellites tracked" => "跟踪星数",
        "Mean C/N₀ · dB-Hz" => "平均载噪比 · dB-Hz",
        "Height · m" => "高程 · m",
        "Speed · m/s" => "速度 · m/s",
        "Residual RMS · m" => "残差 RMS · m",
        "Same receiver settings" => "接收机配置一致",
        _ => return None,
    })
}
fn word(s: &str) -> &str {
    lookup(s)
        .or_else(|| super::receiver::lookup(s))
        .or_else(|| super::lookup(s))
        .unwrap_or(s)
}
pub(super) fn dynamic(s: &str) -> Option<String> {
    if let Some(basis) = s
        .strip_prefix("No epoch has both a ")
        .and_then(|rest| rest.strip_suffix(" basis and another converged candidate."))
    {
        let reference = match basis {
            "selected" => "最终选中解",
            "raw" => "原始解",
            "smoothed" => "平滑解",
            "kalman" => "卡尔曼解",
            _ => return None,
        };
        return Some(format!("没有历元同时包含{reference}和其他收敛的候选解。"));
    }
    if let Some(count) = s.strip_suffix(" locked")
        && count.parse::<usize>().is_ok()
    {
        return Some(format!("锁定 {count} 颗"));
    }
    if let Some((prn, event)) = s.split_once(' ')
        && prn.len() == 3
        && prn.starts_with('G')
        && prn[1..].parse::<u8>().is_ok()
    {
        let detail = match event {
            "start" => "开始跟踪",
            "locked" => "已锁定",
            "recovered" => "已恢复",
            "searching" => "搜索中",
            "weak" => "弱信号",
            "ionosphere" => "电离层参数",
            _ if event.starts_with("bit sync ") => {
                return Some(format!("{prn} 位同步 {}", &event[9..]));
            }
            _ if event.starts_with("ephemeris ") => {
                return Some(format!("{prn} 星历 {}", &event[10..]));
            }
            _ => return None,
        };
        return Some(format!("{prn} {detail}"));
    }
    if let Some((kind, count)) = s.strip_suffix(" sats").and_then(|v| v.rsplit_once(' ')) {
        return Some(format!("{} · {count} 颗卫星", word(kind)));
    }
    if let Some((range, total)) = s
        .strip_suffix(" events around the cursor")
        .and_then(|v| v.split_once(" of "))
    {
        return Some(format!("游标附近的事件 {range} / {total}"));
    }
    for suffix in [" ↑", " ↓", " · MEAN / MAX", " · TICKS: ACQ / REACQ / LOSS"] {
        if let Some(label) = s.strip_suffix(suffix) {
            let tail = match suffix {
                " · MEAN / MAX" => " · 均值 / 最大值",
                " · TICKS: ACQ / REACQ / LOSS" => " · 事件标记 ACQ / REACQ / LOSS",
                _ => suffix,
            };
            return Some(format!("{}{tail}", word(label)));
        }
    }
    if let Some(value) = s
        .strip_prefix("Relative to ")
        .and_then(|v| v.split_once(". No ground truth"))
        .map(|v| v.0)
    {
        let basis = value
            .strip_prefix("fix pinned at ")
            .map_or_else(|| word(value).to_owned(), |t| format!("{t} 的定位解"));
        return Some(format!(
            "参考点为{basis}。缺少真值，图中仅显示离散程度与漂移。"
        ));
    }
    if let Some(t) = s
        .strip_prefix("Normalized E/P/L · ±")
        .and_then(|v| v.split_once(" chip spacing."))
        .map(|v| v.0)
    {
        return Some(format!(
            "归一化 E/P/L · 间距 ±{t} 码片，灰线表示理想相关函数。"
        ));
    }
    if let Some(v) = s.strip_prefix("Centre is ")
        && let Some((who, r)) = v.split_once(" · outer ring ")
    {
        return Some(format!(
            "中心为{} · 外圈半径 {} · 北向上",
            word(who),
            r.trim_end_matches(" · north up")
        ));
    }
    if let Some(v) = s.strip_suffix("   ·   Relative differences at matched elapsed times") {
        return Some(format!(
            "{} · 相同相对时刻的差值",
            word(v).replace("Changed settings · ", "配置差异 · ")
        ));
    }
    if let Some((tracked, used)) = s
        .strip_suffix(" used")
        .and_then(|v| v.split_once(" tracked · "))
    {
        return Some(format!("{tracked} 跟踪 · {used} 参与定位"));
    }
    if let Some(v) = s.strip_prefix("No current fix at this epoch. ") {
        return Some(if v.starts_with("The first fix") {
            "当前尚未首次定位。".into()
        } else {
            format!(
                "此历元暂无有效解。{}",
                v.split(" A fix is only")
                    .next()?
                    .replace("The last fix was ", "上次定位在 ")
                    .replace(" epochs earlier, at ", " 个历元前，时刻为 ")
            )
        });
    }
    if s.starts_with("A    ") || s.starts_with("B    ") {
        return Some(
            s.split(" · ")
                .map(|v| {
                    word(v)
                        .replace("A    Current", "A    当前")
                        .replace("B    Satellite & PVT demo", "B    卫星与定位示例")
                })
                .collect::<Vec<_>>()
                .join(" · "),
        );
    }
    for (prefix, zh) in [
        ("EPOCH ", "历元 "),
        ("GRID ", "网格 "),
        ("NO FIX · LAST T+", "未定位 · 上次 T+"),
        ("ENU origin   ·   First fix at T+", "ENU 原点 · 首次定位 T+"),
        ("SELECTED · ", "已选用 · "),
        ("THRESHOLD ", "门限 "),
        ("Focus G", "聚焦 G"),
        ("Week ", "GPS 周 "),
    ] {
        if let Some(rest) = s.strip_prefix(prefix) {
            return Some(format!("{zh}{}", word(rest)));
        }
    }
    for (suffix, zh) in [
        (" EVENTS", " 个事件"),
        (" epochs", " 个历元"),
        ("× mean", "× 均值"),
        (" DETECTED · UP TO CURSOR", " 已捕获 · 截至当前时刻"),
        (" Hz step", " Hz 步长"),
        (" + GLOBAL", " + 全局"),
        (
            " is not available at this epoch, so differences cannot be computed.",
            "在当前历元不可用，无法计算差值。",
        ),
    ] {
        if let Some(rest) = s.strip_suffix(suffix) {
            return Some(format!("{}{zh}", word(rest)));
        }
    }
    None
}
