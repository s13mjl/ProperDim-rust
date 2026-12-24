//! 界面文案的唯一定义处。
//!
//! 单个 exe 同时包含中英文两张文案表：在 Options（选项）页可随时切换，
//! 选择结果写入 `settings.json` 的 `Language` 字段并在每次退出时保存；
//! 未选择过时跟随 Windows 显示语言。代码里只写 `i18n::L.xxx`，
//! 新增或修改一条文案只需改这一张表。

use std::sync::atomic::{AtomicBool, Ordering};

pub struct Strings {
    pub zh: bool,
    pub font_face: &'static str,

    // ---- 通用 ----
    pub ok: &'static str,
    pub error_title: &'static str,

    // ---- main.rs ----
    pub startup_error_controller: &'static str,
    pub startup_error_mutex: &'static str,
    pub help_text: &'static str,

    // ---- app.rs ----
    pub brightness_prefix: &'static str,
    pub menu_controls: &'static str,
    pub menu_quickdim: &'static str,
    pub menu_info: &'static str,
    pub menu_exit: &'static str,
    pub open_link_failed_prefix: &'static str,

    // ---- 控制面板 ----
    pub panel_title: &'static str,
    pub tab_controls: &'static str,
    pub tab_schedule: &'static str,
    pub tab_hotkeys: &'static str,
    pub tab_options: &'static str,
    pub brightness_label: &'static str,
    pub brightness_label_w: i32,
    pub adjust_minimum: &'static str,
    pub enable_schedule: &'static str,
    pub no_schedules: &'static str,
    pub enable_hotkeys: &'static str,
    pub increase_brightness: &'static str,
    pub decrease_brightness: &'static str,
    pub hotkey_hint: &'static str,
    pub hotkey_recording_hint: &'static str,
    pub hotkey_placeholder: &'static str,
    pub opt_startup: &'static str,
    pub opt_close_to_tray: &'static str,
    pub opt_show_on_startup: &'static str,
    pub opt_swap_tray: &'static str,
    pub clear_schedule: &'static str,
    pub resync_displays: &'static str,
    pub info_link: &'static str,
    pub clear_schedule_title: &'static str,
    pub clear_schedule_msg: &'static str,
    pub resync_title: &'static str,
    pub resync_msg: &'static str,

    // ---- QuickDim 面板 ----
    pub tray_menu_title: &'static str,
    pub quickdim_title: &'static str,
    pub quickdim_controls: &'static str,
    pub quickdim_exit: &'static str,

    // ---- 日程对话框 ----
    pub schedule_title: &'static str,
    pub time_label: &'static str,
    pub am: &'static str,
    pub pm: &'static str,
    pub use_24h: &'static str,
    pub days_active: &'static str,
    pub day_short: [&'static str; 7],
    pub slot_conflict: &'static str,
    pub update_event: &'static str,
    pub add_event: &'static str,
    pub missing_days_title: &'static str,
    pub missing_days_msg: &'static str,
    pub missing_days_ok: &'static str,

    // ---- 最低亮度对话框 ----
    pub min_title: &'static str,
    pub min_intro: &'static str,
    pub min_label: &'static str,
    pub min_tip: &'static str,
    pub min_ok: &'static str,
    pub min_cancel: &'static str,

    // ---- 关于窗口 ----
    pub info_title: &'static str,
    pub version_prefix: &'static str,
    pub info_cool: &'static str,
    pub info_help: &'static str,
    pub help_open_failed_prefix: &'static str,

    // ---- 确认框 ----
    pub warn_yes: &'static str,
    pub warn_no: &'static str,

    // ---- 语言切换（Options 页） ----
    pub lang_label: &'static str,
    pub lang_zh: &'static str,
    pub lang_en: &'static str,
}

#[allow(dead_code)]
pub const EN: Strings = Strings {
    zh: false,
    font_face: "Segoe UI",

    ok: "OK",
    error_title: "Error",

    startup_error_controller: "Startup Error: failed to create controller window",
    startup_error_mutex: "Startup Error: failed to create single-instance mutex",
    help_text: "Usage:\n  ProperDim.exe [options]\n\nOptions:\n  --demo      Run UI only (backend stubbed, screen untouched)\n  --bench     Measure performance, write bench.txt next to the exe\n  --quickdim  Open the QuickDim panel on launch\n  --reset     Reset screen gamma to 100% and exit\n  --help      Show this help",

    brightness_prefix: "Brightness: ",
    menu_controls: "Controls",
    menu_quickdim: "QuickDim",
    menu_info: "Info...",
    menu_exit: "Exit",
    open_link_failed_prefix: "Unable to open link: ",

    panel_title: "ProperDim Control Panel",
    tab_controls: "Controls",
    tab_schedule: "Schedule",
    tab_hotkeys: "Hotkeys",
    tab_options: "Options",
    brightness_label: "Brightness Level: ",
    brightness_label_w: 118,
    adjust_minimum: "Adjust Minimum",
    enable_schedule: "Enable Schedule",
    no_schedules: "No Schedules",
    enable_hotkeys: "Enable Hotkeys",
    increase_brightness: "Increase Brightness:",
    decrease_brightness: "Decrease Brightness:",
    hotkey_hint: "Click a field, then press desired keys",
    hotkey_recording_hint: "Recording hotkey: press keys now, Esc clears",
    hotkey_placeholder: "Press a hotkey...",
    opt_startup: "Run ProperDim when Windows starts",
    opt_close_to_tray: "Close button minimizes to system tray",
    opt_show_on_startup: "Show Controls window on app startup",
    opt_swap_tray: "Swap tray icon left/right click buttons",
    clear_schedule: "Clear Schedule",
    resync_displays: "Resync Displays",
    info_link: "Info...",
    clear_schedule_title: "Clear Schedule",
    clear_schedule_msg: "You are about to completely wipe all of your scheduled events. Is this what you truly desire?",
    resync_title: "Reset Brightness",
    resync_msg: "You are about to reset your brightness settings. Your schedule will remain intact. Is this what you truly desire?",

    tray_menu_title: "ProperDim Menu",
    quickdim_title: "QuickDim",
    quickdim_controls: "Controls",
    quickdim_exit: "Exit",

    schedule_title: "Event Scheduler",
    time_label: "Time",
    am: "AM",
    pm: "PM",
    use_24h: "Use 24-hour clock",
    days_active: "Days Active",
    day_short: ["M", "T", "W", "Th", "F", "S", "Su"],
    slot_conflict: "Timeslot already scheduled",
    update_event: "Update Event",
    add_event: "Add Event",
    missing_days_title: "Missing Event Information",
    missing_days_msg: "You forgot to select the event days!",
    missing_days_ok: "Oops",

    min_title: "Adjust Minimum Brightness",
    min_intro: "Adjust the slider below to set the absolute minimum brightness.",
    min_label: "Minimum Brightness: ",
    min_tip: "TIP: Enable hotkeys before saving changes here so you can't accidentally blackout your screen.",
    min_ok: "Looks good",
    min_cancel: "Never mind",

    info_title: "ProperDim Info",
    version_prefix: "Version ",
    info_cool: "Cool",
    info_help: "View help",
    help_open_failed_prefix: "Unable to open help file: ",

    warn_yes: "It is",
    warn_no: "It's not",

    lang_label: "Language:",
    lang_zh: "中文",
    lang_en: "English",
};

#[allow(dead_code)]
pub const ZH: Strings = Strings {
    zh: true,
    font_face: "Microsoft YaHei UI",

    ok: "确定",
    error_title: "错误",

    startup_error_controller: "启动错误：创建控制器窗口失败",
    startup_error_mutex: "启动错误：创建单实例互斥体失败",
    help_text: "用法：\n  ProperDim.exe [选项]\n\n选项：\n  --demo      只演示界面（后端打桩，不修改屏幕亮度）\n  --bench     性能实测，结果写到 exe 同目录 bench.txt\n  --quickdim  启动时直接弹出快速调光面板\n  --reset     复位屏幕亮度到 100% 并退出\n  --help      显示本帮助",

    brightness_prefix: "亮度：",
    menu_controls: "控制面板",
    menu_quickdim: "快速调光",
    menu_info: "关于...",
    menu_exit: "退出",
    open_link_failed_prefix: "无法打开链接：",

    panel_title: "ProperDim 控制面板",
    tab_controls: "控制",
    tab_schedule: "日程",
    tab_hotkeys: "热键",
    tab_options: "选项",
    brightness_label: "亮度：",
    brightness_label_w: 50,
    adjust_minimum: "调整最低亮度",
    enable_schedule: "启用日程",
    no_schedules: "暂无日程",
    enable_hotkeys: "启用热键",
    increase_brightness: "提高亮度：",
    decrease_brightness: "降低亮度：",
    hotkey_hint: "点一下输入框，然后按下想用的组合键",
    hotkey_recording_hint: "正在录入热键：请按下组合键，按 Esc 清空",
    hotkey_placeholder: "请按下热键…",
    opt_startup: "开机时自动运行 ProperDim",
    opt_close_to_tray: "点关闭按钮时最小化到系统托盘",
    opt_show_on_startup: "启动时显示控制面板",
    opt_swap_tray: "交换托盘图标的左右键功能",
    clear_schedule: "清空日程",
    resync_displays: "重置显示器",
    info_link: "关于...",
    clear_schedule_title: "清空日程",
    clear_schedule_msg: "将清空所有已保存的日程，此操作不可恢复。",
    resync_title: "重置亮度",
    resync_msg: "将重置亮度设置，已保存的日程不受影响。",

    tray_menu_title: "ProperDim 菜单",
    quickdim_title: "快速调光",
    quickdim_controls: "控制面板",
    quickdim_exit: "退出",

    schedule_title: "日程设置",
    time_label: "时间",
    am: "上午",
    pm: "下午",
    use_24h: "使用 24 小时制",
    days_active: "生效日",
    day_short: ["一", "二", "三", "四", "五", "六", "日"],
    slot_conflict: "该时段已有日程",
    update_event: "更新日程",
    add_event: "添加日程",
    missing_days_title: "缺少日程信息",
    missing_days_msg: "你还没有选择生效的星期！",
    missing_days_ok: "知道了",

    min_title: "调整最低亮度",
    min_intro: "拖动下方滑块，设定屏幕能达到的最低亮度。",
    min_label: "最低亮度：",
    min_tip: "提示：建议先启用热键，再调整这里。",
    min_ok: "就这样",
    min_cancel: "算了",

    info_title: "关于 ProperDim",
    version_prefix: "版本 ",
    info_cool: "好的",
    info_help: "查看帮助",
    help_open_failed_prefix: "无法打开帮助文件：",

    warn_yes: "确定",
    warn_no: "取消",

    lang_label: "语言：",
    lang_zh: "中文",
    lang_en: "English",
};

static USE_ZH: AtomicBool = AtomicBool::new(false);

/// 当前界面语言是否为简体中文。
pub fn is_zh() -> bool { USE_ZH.load(Ordering::Relaxed) }

/// 切换界面语言（立即对之后所有 `i18n::L` 访问生效）。
pub fn set_language(zh: bool) { USE_ZH.store(zh, Ordering::Relaxed); }

/// 解析 `settings.json` 的 `Language` 字段：`"zh"`/`"zh-CN"` → 中文，
/// `"en"`/`"en-US"` → 英文，空或无法识别时跟随系统 UI 语言
/// （`system_langid` 为主语言 ID，0x04 = 中文）。
pub fn resolve_zh(setting: &str, system_langid: u16) -> bool {
    let s = setting.trim().to_ascii_lowercase();
    if s == "zh" || s.starts_with("zh-") || s.starts_with("zh_") { return true; }
    if s == "en" || s.starts_with("en-") || s.starts_with("en_") { return false; }
    (system_langid & 0x03FF) == 0x04
}

/// 运行时可切换的文案表代理：`i18n::L.xxx` 每次访问都按当前语言取表，
/// 所以调用处（`let l = i18n::L;` / `l.xxx`）无需关心语言是编译期还是运行期决定的。
#[derive(Clone, Copy)]
pub struct LangProxy;
impl std::ops::Deref for LangProxy {
    type Target = Strings;
    fn deref(&self) -> &'static Strings {
        if is_zh() { &ZH } else { &EN }
    }
}
pub static L: LangProxy = LangProxy;

impl Strings {
    pub fn brightness_tip(&self, pct: i32) -> String { format!("{}{}%", self.brightness_prefix, pct) }
    pub fn open_link_failed(&self, url: &str) -> String { format!("{}{}", self.open_link_failed_prefix, url) }
    pub fn help_open_failed(&self, path: &str) -> String { format!("{}{}", self.help_open_failed_prefix, path) }
    pub fn version_label(&self, ver: &str) -> String { format!("{}{}", self.version_prefix, ver) }

    pub fn bench_header(&self, n: usize) -> String {
        if self.zh { format!("=== 每次调用耗时（{} 次，单位 ms）===", n) }
        else { format!("=== Per-call cost ({} runs, ms) ===", n) }
    }
    pub fn bench_apply_name(&self) -> &'static str { if self.zh { "apply_brightness(后端)" } else { "apply_brightness(backend)" } }
    pub fn bench_apply_same_name(&self) -> &'static str {
        if self.zh { "apply_brightness(同值早退)" } else { "apply_brightness(same value early-out)" }
    }
    pub fn bench_apply_low_name(&self) -> &'static str {
        if self.zh { "apply_brightness(<50%,含放大)" } else { "apply_brightness(<50%, magnified)" }
    }
    pub fn bench_panel_repaint_name(&self) -> &'static str { if self.zh { "panel 整窗重绘" } else { "panel full repaint" } }
    pub fn bench_anim_header(&self, frames: usize) -> String {
        if self.zh { format!("\n=== 动画帧（400ms，共 {} 帧）===", frames) }
        else { format!("\n=== Animation frames (400ms, {} frames) ===", frames) }
    }
    pub fn bench_frame_stats(&self, avg: f64, p50: u64, p95: u64, max: u64) -> String {
        if self.zh { format!("帧间隔 ms: avg {:.1}  p50 {}  p95 {}  max {}", avg, p50, p95, max) }
        else { format!("frame delta ms: avg {:.1}  p50 {}  p95 {}  max {}", avg, p50, p95, max) }
    }
    pub fn bench_first_frames(&self, show: &[u64]) -> String {
        if self.zh { format!("前 40 帧: {:?}", show) } else { format!("first 40 frames: {:?}", show) }
    }

    /// 对应 C# 的 `TimeSpan.ToString("h:mm tt")`（英文）或中文「下午1:45」。
    pub fn format_time(&self, h: u32, m: u32, military: bool) -> String {
        if military { return format!("{:02}:{:02}", h, m); }
        let pm = h >= 12;
        let hh = match h % 12 { 0 => 12, x => x };
        if self.zh {
            format!("{}{}:{:02}", if pm { self.pm } else { self.am }, hh, m)
        } else {
            format!("{}:{:02} {}", hh, m, if pm { self.pm } else { self.am })
        }
    }

    /// 列表里显示星期：存储的是 "Mo, Tu, ..." 这类数据键，按界面语言展示。
    pub fn format_days(&self, days: &str) -> String {
        let mut parts: Vec<String> = Vec::new();
        for p in days.split(|c| c == ',' || c == ' ') {
            if p.is_empty() { continue; }
            let label = if self.zh {
                match p {
                    "Mo" | "M" | "Monday" => "周一",
                    "Tu" | "T" | "Tuesday" => "周二",
                    "We" | "W" | "Wednesday" => "周三",
                    "Th" | "Thursday" => "周四",
                    "Fr" | "F" | "Friday" => "周五",
                    "Sa" | "S" | "Saturday" => "周六",
                    "Su" | "Sunday" => "周日",
                    other => other,
                }.to_string()
            } else {
                match p {
                    "Mo" | "M" | "Monday" => "Mo",
                    "Tu" | "T" | "Tuesday" => "Tu",
                    "We" | "W" | "Wednesday" => "We",
                    "Th" | "Thursday" => "Th",
                    "Fr" | "F" | "Friday" => "Fr",
                    "Sa" | "S" | "Saturday" => "Sa",
                    "Su" | "Sunday" => "Su",
                    other => other,
                }.to_string()
            };
            parts.push(label);
        }
        if parts.is_empty() || parts.len() == 7 {
            return if self.zh { "每天".to_string() } else { "Every day".to_string() };
        }
        parts.join(if self.zh { "、" } else { ", " })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_resolution_prefers_setting_then_system() {
        // 显式设置优先
        assert!(resolve_zh("zh", 0x0409));
        assert!(resolve_zh("zh-CN", 0x0409));
        assert!(!resolve_zh("en", 0x0804));
        assert!(!resolve_zh("en-US", 0x0804));
        // 空 / 无法识别 → 跟随系统主语言（0x04 = 中文）
        assert!(resolve_zh("", 0x0804)); // 简体中文
        assert!(resolve_zh("", 0x0404)); // 繁体中文
        assert!(!resolve_zh("", 0x0409)); // 英文
        assert!(resolve_zh("auto", 0x0804));
        assert!(!resolve_zh("auto", 0x0411)); // 日文
    }

    #[test]
    fn both_languages_cover_schedule_formats() {
        assert_eq!(EN.format_time(13, 45, false), "1:45 PM");
        assert_eq!(EN.format_time(0, 5, false), "12:05 AM");
        assert_eq!(ZH.format_time(13, 45, false), "下午1:45");
        assert_eq!(ZH.format_time(0, 5, false), "上午12:05");
        assert_eq!(EN.format_time(13, 45, true), "13:45");
        assert_eq!(EN.format_days("Mo,Tu"), "Mo, Tu");
        assert_eq!(EN.format_days("Mo, Tu, We, Th, Fr, Sa, Su"), "Every day");
        assert_eq!(EN.format_days(""), "Every day");
        assert_eq!(ZH.format_days("Mo,Tu"), "周一、周二");
        assert_eq!(ZH.format_days("Mo, Tu, We, Th, Fr, Sa, Su"), "每天");
        assert_eq!(ZH.format_days(""), "每天");
    }
}