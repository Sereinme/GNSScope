//! Presentation-only localization. Receiver snapshots, command IDs, serialized values
//! and exported columns stay language neutral. Each view sets its own rendering scope.
mod analysis;
mod receiver;
use crate::preferences::Language;
use rune::Label;
use std::cell::Cell;

thread_local! {static LANGUAGE:Cell<Language>=const { Cell::new(Language::English) };}

pub fn render<T>(lang: Language, view: impl FnOnce() -> T) -> T {
    let previous = LANGUAGE.replace(lang);
    let tree = view();
    LANGUAGE.set(previous);
    tree
}
pub fn display(value: String) -> String {
    if LANGUAGE.get() == Language::Chinese
        && let Some(localized) = chinese(&value)
    {
        localized
    } else {
        value
    }
}
pub fn tr(value: &str) -> String {
    translated(LANGUAGE.get(), value)
}
pub fn translated(lang: Language, value: &str) -> String {
    if lang == Language::Chinese
        && let Some(localized) = chinese(value)
    {
        localized
    } else {
        value.into()
    }
}
fn chinese(s: &str) -> Option<String> {
    if !s.as_bytes().iter().any(u8::is_ascii_alphabetic) {
        return None;
    }
    if let Some(value) = lookup(s)
        .or_else(|| receiver::lookup(s))
        .or_else(|| analysis::lookup(s))
    {
        return Some(value.into());
    }
    if let Some(error) = s.strip_prefix("Could not save personal layout · ") {
        return Some(format!("无法保存个人布局 · {error}"));
    }
    if let Some(error) = s.strip_prefix("Could not save analysis workspace: ") {
        return Some(format!("无法保存分析工作区 · {error}"));
    }
    if let Some(text) = receiver::dynamic(s).or_else(|| analysis::dynamic(s)) {
        return Some(text);
    }
    None
}
fn lookup(s: &str) -> Option<&'static str> {
    Some(match s {
        "Investigate loss of lock" => "诊断失锁",
        "Loss snapshot" => "失锁快照",
        "Last confirmed lock" => "失锁前最近确认锁定",
        "No earlier locked snapshot" => "没有更早的锁定快照",
        "Next saved channel state" => "下一快照的通道状态",
        "Previous snapshot" => "上一快照",
        "Time before loss" => "距失锁事件的时间差",
        "No preceding snapshot" => "此事件没有上一快照",
        "Trial tracking" => "试跟踪",
        "Trial tracking failed" | "Trial failed" => "试跟踪失败",
        "Confirmed loss of lock" | "Confirmed loss" => "确认失锁",
        "Loss unconfirmed" => "失锁未确认",
        "Reacquisition search" => "正在重捕",
        "Reacquisition detection" | "Reacq. detection" => "重捕检出",
        "Reacquisition unconfirmed" | "Reacq. unconfirmed" => "重捕未确认",
        "Lock restored" => "恢复锁定",
        "Lock confirmed" => "确认锁定",
        "Lock unconfirmed" => "锁定未确认",
        "Inspect recorded LOSS" => "查看原始 LOSS 证据",
        "No matching events in this run." => "当前解算任务无匹配事件。",
        "No recorded LOSS events in this run." => "当前解算任务未保存 LOSS 事件。",
        "Satellite unavailable in this snapshot" => "该快照缺少可判读的卫星记录",
        "No confirmed lock for this satellite in this run" => "本次运行未记录该星确认锁定",
        "No measurements saved during confirmed lock" => "确认锁定的快照中没有保存环路读数",
        "Confirmed recovery" => "首次确认恢复",
        "Observed loss interval" => "观测到的失锁间隔",
        "No confirmed recovery through" => "截至此时未见确认恢复",
        "Previous loss for this satellite" => "该星上一次失锁",
        "Next loss for this satellite" => "该星下一次失锁",
        "Compare another satellite" => "对照另一颗卫星",
        "No satellite has comparable measurements" => "当前时间窗没有可对照的卫星观测",
        "Annotations" => "实验标注",
        "Add annotation at cursor" => "在游标处添加标注",
        "Annotation text" => "标注内容",
        "Attach satellite" => "关联卫星",
        "Edit annotation" => "修改标注",
        "Delete annotation" => "删除标注",
        "No annotations for this run" => "此解算任务暂无标注",
        "Workspace presets" => "工作区预设",
        "Save new preset" => "保存为新预设",
        "Preset name" => "预设名称",
        "Apply workspace preset" => "应用工作区预设",
        "Rename preset" => "重命名预设",
        "Update with current workspace" => "用当前工作区更新预设",
        "Delete preset" => "删除预设",
        "No saved workspace presets" => "暂无工作区预设",
        "Cancel deletion" => "取消删除",
        "Confirm delete" => "确认删除",
        "Close panel" => "关闭面板",
        "Save" => "保存",
        "Could not read annotations" => "无法读取实验标注",
        "Some saved annotations could not be read" => "部分实验标注无法读取",
        "Could not read workspace presets" => "无法读取工作区预设",
        "Some workspace presets could not be read" => "部分工作区预设无法读取",
        "Could not save research changes" => "无法保存更改",
        "Enter 1–2000 characters for the annotation" => "标注内容须为 1–2000 字符",
        "Enter 1–80 characters for the preset name" => "预设名称须为 1–80 字符",
        "A workspace preset already has this name" => "已有同名工作区预设",
        "Go back" => "后退",
        "Go forward" => "前进",
        "Split analysis" => "分屏分析",
        "Close other pane" => "关闭另一侧面板",
        "Close pane" => "关闭面板",
        "Activate left pane" => "激活左侧面板",
        "Activate right pane" => "激活右侧面板",
        "Open in this pane" => "在当前面板打开",
        "Open in other pane" => "在另一侧打开",
        "Track in other pane" => "在另一侧打开单星跟踪",
        "Locate in other pane" => "在另一侧定位到快照",
        "Jump to snapshot" => "跳转到快照",
        "Analysis actions" => "分析操作",
        "Settings" => "设置",
        "General" => "常规",
        "Updates" => "更新",
        "Theme" => "主题",
        "Connection" => "更新线路",
        "GitHub direct" => "GitHub 直连",
        "Download via gh-proxy" => "通过 gh-proxy 下载",
        "Check at launch" => "启动时检查更新",
        "Retry" => "重试",
        "Update settings" => "更新设置",
        "Save again" => "重新保存",
        "About" => "关于",
        "About GNSScope" => "关于 GNSScope",
        "Copy version info" => "复制版本信息",
        "Copied" => "已复制",
        "Copy failed" => "复制失败",
        "Release notes" => "发行说明",
        "Check for updates" => "检查更新",
        "Update now" => "立即更新",
        "Cancel download" => "取消下载",
        "Official download" => "官方下载",
        "Quit and install" => "退出并安装",
        "Later" => "稍后更新",
        "Could not open browser" => "无法打开浏览器",
        "Settings…" => "设置…",
        "Language" => "界面语言",
        "APPEARANCE" | "Appearance" => "外观",
        "WORKSPACE" => "工作台",
        "System" => "跟随系统",
        "Light" => "浅色",
        "Dark" => "深色",
        "Accent color" => "强调色",
        "Teal" => "青碧",
        "Blue" => "湖蓝",
        "Violet" => "紫藤",
        "Green" => "薄荷",
        "Rose" => "玫瑰",
        "Launch animation" => "开屏动画",
        "Play once at startup. Click or press Esc to skip." => {
            "启动时播放一次，点击或按 Esc 跳过。"
        }
        "Skip animation" => "跳过开屏动画",
        "No observations" => "暂无观测量",
        "Timeline markers" => "时间轴事件标记",
        "Show acquisition, tracking and positioning events." => {
            "在时间轴上标出捕获、跟踪和定位等事件。"
        }
        "Reopen last run" => "启动时恢复上次运行",
        "Restore the workspace for the last viewed completed run at launch." => {
            "启动时恢复上次查看的已完成解算任务及其工作区。"
        }
        "Restore defaults" => "恢复默认设置",
        "Changes save automatically" => "更改会自动保存",
        "Could not save settings" => "设置未能保存",
        "Done" => "完成",
        "Overview" => "总览",
        "Signal" => "信号",
        "Acquisition" => "捕获",
        "Tracking" => "跟踪",
        "Navigation" => "导航",
        "Observations" => "观测量",
        "Position" => "定位",
        "Compare" => "对比",
        "Runs" => "运行记录",
        "Show runs sidebar" => "显示运行记录侧栏",
        "Hide runs sidebar" => "隐藏运行记录侧栏",
        "Configuration" => "接收机配置",
        "Show configuration sidebar" => "显示接收机配置侧栏",
        "Hide configuration sidebar" => "隐藏接收机配置侧栏",
        "Show inspector and configuration sidebar" => "显示检查器与配置侧栏",
        "Hide inspector and configuration sidebar" => "隐藏检查器与配置侧栏",
        "Config" => "配置",
        "Analysis" => "分析",
        "Show analysis" => "显示分析页",
        "Signal workbench" => "信号工作台",
        "SIMULATED" => "模拟数据",
        "SYNTHETIC" => "合成信号",
        "Simulated" => "模拟",
        "Dismiss" => "关闭",
        "Dismiss notice" => "关闭通知",
        "Close" => "关闭",
        "Export CSV" => "导出 CSV",
        "Commands" => "命令",
        "Close commands" => "关闭命令面板",
        "Event log" => "事件日志",
        "Selected" => "已选用",
        "New analysis" => "新建分析",
        "Open recording" => "打开录制文件",
        "Toggle configuration" => "显示或隐藏接收机配置",
        "Toggle inspector and configuration" => "显示或隐藏检查器与配置",
        "Switch light / dark theme" => "切换深浅主题",
        "Current theme" => "当前主题",
        "Restore default layout" => "恢复默认布局",
        "Enter focus layout" => "进入专注布局",
        "Exit focus layout" => "退出专注布局",
        "Save personal layout" => "保存个人布局",
        "Restore personal layout" => "恢复个人布局",
        "Personal layout saved" => "个人布局已保存",
        "Show simulated receiver example" => "打开模拟接收机示例",
        "Export observations as CSV" => "导出观测量为 CSV",
        "View event log" => "查看事件日志",
        "Hide event log" => "隐藏事件日志",
        "Clear satellite focus" => "取消聚焦卫星",
        "Command search" => "搜索命令",
        "Search commands or analysis views…" => "搜索命令或分析页面…",
        "No matching commands" => "没有匹配的命令",
        "Open a recording or run the built-in example" => "打开录制文件或运行内置示例",
        "No FFT available at this epoch" => "当前历元没有频谱数据",
        "Spectrum" => "频谱",
        "Power per FFT bin (dBFS) · MHz" => "频点功率 (dBFS) · MHz",
        "Detected" => "已捕获",
        "Scan window not reached" => "未达到搜索时长",
        "No detection" => "未检测到信号",
        "Awaiting data" => "等待数据",
        "Receiver" => "接收机",
        "All GPS · PCPS" => "GPS 全星 · PCPS",
        "Code phase" => "码相位",
        "AT CURSOR" => "当前游标",
        "Samples" => "采样点数",
        "Time cursor" => "时间游标",
        "Drag to seek" => "拖动定位",
        "Drag to seek · Double-click to show full run" => "拖动定位 · 双击恢复全程",
        "First epoch" => "首历元",
        "Previous epoch" => "上一历元",
        "Pause replay" => "暂停回放",
        "Play replay" => "开始回放",
        "Next epoch" => "下一历元",
        "Last epoch" => "末历元",
        "Replay speed" => "回放倍速",
        "Space" => "空格",
        "Follow" => "跟随",
        "Follow latest epoch" => "跟随最新历元",
        "Stop following latest epoch" => "停止跟随最新历元",
        "Clear A" => "清除 A",
        "Set A" => "标记 A",
        "Cycle timeline measurement" => "切换时间轴指标",
        "Events" => "事件",
        "Zoom out" => "缩小",
        "Zoom in" => "放大",
        "Time in seconds" => "时间（秒）",
        "Seconds" => "秒",
        "Receiver events" => "接收机事件",
        "Previous" => "上一个",
        "Next" => "下一个",
        "Previous event" => "上一个事件",
        "Next event" => "下一个事件",
        "Jump to entered time" => "跳转到输入的时间",
        "Go" => "跳转",
        "Select an event to inspect the same instant across every analysis view." => {
            "选择一个事件，即可在所有分析页查看对应时刻。"
        }
        "No receiver events saved for this recording." => "此次运行未记录接收机事件。",
        "Tracked SVs" => "跟踪星数",
        "Enter elapsed time in seconds, for example 5.7" => "请输入相对时间（秒），例如 5.7",
        "Export visible run observations" => "导出本次运行的观测量",
        "Export selected PCPS scan as CSV" => "将所选 PCPS 扫描导出为 CSV",
        "PCPS scan CSV saved" => "PCPS 扫描 CSV 已保存",
        "Could not save PCPS scan CSV" => "无法保存 PCPS 扫描 CSV",
        "Could not open the PCPS CSV save dialog" => "无法打开 PCPS CSV 保存对话框",
        "Choose IQ or real recording" => "选择 IQ 或单路实采样文件",
        _ => return None,
    })
}

pub fn install_native(lang: Language) {
    rune::labels::set_locale(lang.choose("en", "zh-Hans"));
    rune::set_labels(move |item| {
        if lang == Language::English {
            return None;
        }
        Some(
            match item {
                Label::Cut => "剪切",
                Label::Copy => "拷贝",
                Label::Paste => "粘贴",
                Label::SelectAll => "全选",
                Label::Undo => "撤销",
                Label::Redo => "重做",
                Label::Close => "关闭",
                Label::Minimize => "最小化",
                Label::Maximize => "最大化",
                Label::Restore => "还原",
                Label::Zoom => "缩放",
                Label::BringAllToFront => "前置全部窗口",
                Label::Menu("Edit") => "编辑",
                Label::Menu("Window") => "窗口",
                Label::Services => "服务",
                Label::HideOthers => "隐藏其他",
                Label::ShowAll => "显示全部",
                Label::EmojiAndSymbols => "表情与符号",
                Label::StartDictation => "开始听写",
                Label::About(app) => return Some(format!("关于 {app}")),
                Label::Hide(app) => return Some(format!("隐藏 {app}")),
                Label::Quit(app) => return Some(format!("退出 {app}")),
                _ => return None,
            }
            .into(),
        )
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn view_locale_preserves_data_and_does_not_leak() {
        render(Language::Chinese, || {
            assert_eq!(tr("Overview"), "总览");
            for (_, _, title) in crate::Page::ALL {
                assert_ne!(tr(title), title);
            }
            for value in [
                "G16",
                "-3145.5 Hz",
                "/IQ/Dark/Signal.dat",
                "GPS L1 C/A",
                "C/N₀ · dB-Hz",
                "116.324178°",
            ] {
                assert_eq!(tr(value), value);
            }
            assert_eq!(render(Language::English, || tr("Settings")), "Settings");
            assert_eq!(tr("Settings"), "设置");
        });
        assert_eq!(tr("Settings"), "Settings");
    }
}
