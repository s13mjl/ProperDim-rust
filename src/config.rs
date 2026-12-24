//! 1:1 对应 `ConfigManager.cs` / `AppSettings` / `DimSchedule.cs`。
//! 自带极小 JSON 解析/序列化器，保持与 System.Text.Json 相同的字段名与值格式，
//! 因此可直接读取原 C# 版生成的 settings.json。

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

/// 对应 `NativeMethods.IsRunningAsMsix()`：MSIX 包内 exe 目录不可写，直接用 LocalAppData。
static MSIX_MODE: AtomicBool = AtomicBool::new(false);
pub fn set_msix(v: bool) { MSIX_MODE.store(v, Ordering::Relaxed); }

// ---------------------------------------------------------------------------
// 极简 JSON
// ---------------------------------------------------------------------------
#[derive(Clone, Debug)]
pub enum J {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<J>),
    Obj(Vec<(String, J)>),
}
impl J {
    pub fn get(&self, k: &str) -> Option<&J> {
        match self { J::Obj(v) => v.iter().find(|(n, _)| n == k).map(|(_, v)| v), _ => None }
    }
    pub fn as_bool(&self) -> Option<bool> { if let J::Bool(b) = self { Some(*b) } else { None } }
    /// 只接受有限数值：Rust 的 `"NaN".parse::<f64>()` 会成功，
    /// 但 NaN/inf 既不能参与 gamma 计算，也无法序列化成合法 JSON。
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            J::Num(n) if n.is_finite() => Some(*n),
            J::Str(s) => s.parse::<f64>().ok().filter(|v| v.is_finite()),
            _ => None,
        }
    }
    pub fn as_str(&self) -> Option<&str> { if let J::Str(s) = self { Some(s) } else { None } }
    pub fn as_arr(&self) -> Option<&[J]> { if let J::Arr(a) = self { Some(a) } else { None } }
}

struct Parser<'a> { b: &'a [u8], i: usize }
impl<'a> Parser<'a> {
    fn ws(&mut self) { while self.i < self.b.len() && self.b[self.i].is_ascii_whitespace() { self.i += 1; } }
    /// 严格匹配一个字面量，避免 "trueX" / "nullable" 这类垃圾混进配置。
    fn literal(&mut self, word: &[u8], val: J) -> Result<J, String> {
        if self.b.get(self.i..self.i + word.len()) == Some(word) {
            self.i += word.len();
            Ok(val)
        } else {
            Err("bad literal".into())
        }
    }
    fn val(&mut self) -> Result<J, String> {
        self.ws();
        if self.i >= self.b.len() { return Err("eof".into()); }
        match self.b[self.i] {
            b'{' => self.obj(),
            b'[' => self.arr(),
            b'"' => Ok(J::Str(self.string()?)),
            b't' => self.literal(b"true", J::Bool(true)),
            b'f' => self.literal(b"false", J::Bool(false)),
            b'n' => self.literal(b"null", J::Null),
            _ => self.num(),
        }
    }
    fn obj(&mut self) -> Result<J, String> {
        self.i += 1;
        let mut v = Vec::new();
        loop {
            self.ws();
            if self.i >= self.b.len() { return Err("eof in object".into()); }
            if self.b[self.i] == b'}' { self.i += 1; break; }
            let k = self.string()?;
            self.ws();
            if self.i >= self.b.len() || self.b[self.i] != b':' { return Err("expected :".into()); }
            self.i += 1;
            let val = self.val()?;
            v.push((k, val));
            self.ws();
            if self.i < self.b.len() && self.b[self.i] == b',' { self.i += 1; }
        }
        Ok(J::Obj(v))
    }
    fn arr(&mut self) -> Result<J, String> {
        self.i += 1;
        let mut v = Vec::new();
        loop {
            self.ws();
            if self.i >= self.b.len() { return Err("eof in array".into()); }
            if self.b[self.i] == b']' { self.i += 1; break; }
            v.push(self.val()?);
            self.ws();
            if self.i < self.b.len() && self.b[self.i] == b',' { self.i += 1; }
        }
        Ok(J::Arr(v))
    }
    /// 读取 \\uXXXX；不足四位或非法十六进制时返回 None（不推进游标）。
    fn hex4(&mut self) -> Option<u16> {
        if self.i + 4 > self.b.len() { return None; }
        let h = std::str::from_utf8(&self.b[self.i..self.i + 4]).ok()?;
        let n = u16::from_str_radix(h, 16).ok()?;
        self.i += 4;
        Some(n)
    }
    fn string(&mut self) -> Result<String, String> {
        self.ws();
        if self.i >= self.b.len() || self.b[self.i] != b'"' { return Err("expected string".into()); }
        self.i += 1;
        let mut bytes: Vec<u8> = Vec::new();
        while self.i < self.b.len() {
            let c = self.b[self.i]; self.i += 1;
            match c {
                b'"' => return Ok(String::from_utf8_lossy(&bytes).into_owned()),
                b'\\' => {
                    if self.i >= self.b.len() { return Err("bad escape".into()); }
                    let e = self.b[self.i]; self.i += 1;
                    match e {
                        b'"' => bytes.push(b'"'), b'\\' => bytes.push(b'\\'), b'/' => bytes.push(b'/'),
                        b'n' => bytes.push(b'\n'), b'r' => bytes.push(b'\r'), b't' => bytes.push(b'\t'),
                        b'b' => bytes.push(8), b'f' => bytes.push(12),
                        b'u' => {
                            let Some(n) = self.hex4() else { return Err("bad unicode".into()); };
                            if (0xD800..=0xDBFF).contains(&n) {
                                // 高代理：必须与紧随的低代理合并，否则非 BMP 字符会丢失
                                if self.b.get(self.i) == Some(&b'\\') && self.b.get(self.i + 1) == Some(&b'u') {
                                    self.i += 2;
                                    if let Some(lo) = self.hex4() {
                                        if (0xDC00..=0xDFFF).contains(&lo) {
                                            let cp = 0x10000 + (((n as u32 - 0xD800) << 10) | (lo as u32 - 0xDC00));
                                            if let Some(ch) = char::from_u32(cp) {
                                                let mut buf = [0u8; 4];
                                                bytes.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                                            }
                                            continue;
                                        }
                                    }
                                }
                                // 孤立高代理：丢弃
                            } else if !(0xDC00..=0xDFFF).contains(&n) {
                                if let Some(ch) = char::from_u32(n as u32) {
                                    let mut buf = [0u8; 4];
                                    bytes.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                                }
                            }
                        }
                        _ => bytes.push(e),
                    }
                }
                _ => bytes.push(c),
            }
        }
        Err("unterminated string".into())
    }
    fn num(&mut self) -> Result<J, String> {
        let st = self.i;
        while self.i < self.b.len() {
            match self.b[self.i] {
                b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E' => self.i += 1,
                _ => break,
            }
        }
        let s = std::str::from_utf8(&self.b[st..self.i]).map_err(|_| "bad number")?;
        s.parse::<f64>().map(J::Num).map_err(|_| "bad number".into())
    }
}
pub fn parse_json(s: &str) -> Result<J, String> {
    let mut p = Parser { b: s.as_bytes(), i: 0 };
    let v = p.val()?;
    p.ws();
    if p.i != p.b.len() { return Err("trailing data".into()); }
    Ok(v)
}

fn esc(s: &str) -> String {
    let mut o = String::new();
    for ch in s.chars() {
        match ch {
            '"' => o.push_str("\\\""), '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"), '\r' => o.push_str("\\r"), '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04X}", c as u32)),
            c => o.push(c),
        }
    }
    o
}
fn numstr(v: f64) -> String {
    // 兜底：即便上游逻辑漏出 NaN/inf，也绝不向 settings.json 写入非法 JSON。
    if !v.is_finite() { return "0".to_string(); }
    if (v - v.round()).abs() < 1e-9 { format!("{}", v.round() as i64) } else { format!("{}", v) }
}

/// 带范围约束的读取：坏数据一律回落到默认值，不让它流进亮度/尺寸计算。
fn bf(j: &J, k: &str, lo: f64, hi: f64, d: f64) -> f64 {
    let v = gf(j, k, d);
    if v.is_finite() { v.clamp(lo, hi) } else { d }
}

// ---------------------------------------------------------------------------
// 数据模型
// ---------------------------------------------------------------------------
#[derive(Clone, Debug)]
pub struct DimSchedule {
    pub time: (u32, u32),      // TimeSpan -> (hour, minute)
    pub brightness: f64,
    pub days: String,
    pub last_triggered: String,
}
impl DimSchedule {
    pub fn display_time(&self, military: bool) -> String {
        crate::i18n::L.format_time(self.time.0, self.time.1, military)
    }

    /// 列表里显示星期：存储的是 "Mo, Tu, ..." 这类数据键，按界面语言展示。
    pub fn display_days(&self) -> String {
        crate::i18n::L.format_days(&self.days)
    }
    pub fn display(&self) -> String { format!("{}%", (self.brightness * 100.0).round() as i32) }
    pub fn short_days() -> [&'static str; 7] { ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"] }
    pub fn full_days() -> [&'static str; 7] {
        ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"]
    }
}

#[derive(Clone, Debug)]
pub struct AppSettings {
    pub show_on_startup: bool,
    pub close_to_tray: bool,
    pub hotkeys_enabled: bool,
    pub increase_hotkey: String,
    pub decrease_hotkey: String,
    pub schedule_toggle: bool,
    pub control_panel_left: f64,
    pub control_panel_top: f64,
    pub control_panel_width: f64,
    pub control_panel_height: f64,
    pub schedule_dialog_width: f64,
    pub schedule_dialog_height: f64,
    pub app_info_window_width: f64,
    pub app_info_window_height: f64,
    pub warning_message_width: f64,
    pub warning_message_height: f64,
    pub min_brightness_dialog_width: f64,
    pub min_brightness_dialog_height: f64,
    pub last_opacity: f64,
    pub saved_schedules: Vec<DimSchedule>,
    pub use_military_time: bool,
    pub last_schedule_days: String,
    pub swap_tray_icon_clicks: bool,
    pub global_minimum: f64,
    /// 界面语言："zh" / "en"；空字符串表示跟随 Windows 显示语言。
    pub language: String,
}
impl Default for AppSettings {
    fn default() -> Self {
        AppSettings {
            show_on_startup: true, close_to_tray: true, hotkeys_enabled: false,
            increase_hotkey: String::new(), decrease_hotkey: String::new(), schedule_toggle: false,
            control_panel_left: -1.0, control_panel_top: -1.0,
            control_panel_width: 350.0, control_panel_height: 200.0,
            schedule_dialog_width: 320.0, schedule_dialog_height: 280.0,
            app_info_window_width: 320.0, app_info_window_height: 384.0,
            warning_message_width: 300.0, warning_message_height: 150.0,
            min_brightness_dialog_width: 300.0, min_brightness_dialog_height: 260.0,
            last_opacity: 1.0, saved_schedules: Vec::new(), use_military_time: false,
            last_schedule_days: "Mo,Tu,We,Th,Fr,Sa,Su".into(),
            swap_tray_icon_clicks: false, global_minimum: 0.30,
            language: String::new(),
        }
    }
}

fn gb(j: &J, k: &str, d: bool) -> bool { j.get(k).and_then(J::as_bool).unwrap_or(d) }
fn gf(j: &J, k: &str, d: f64) -> f64 { j.get(k).and_then(J::as_f64).unwrap_or(d) }
fn gs(j: &J, k: &str, d: &str) -> String { j.get(k).and_then(J::as_str).unwrap_or(d).to_string() }

impl AppSettings {
    pub fn from_json(j: &J) -> Self {
        let d = AppSettings::default();
        let schedules = j.get("SavedSchedules").and_then(J::as_arr).unwrap_or(&[])
            .iter().map(|s| {
                let t = s.get("Time").and_then(J::as_str).unwrap_or("00:00:00");
                let parts: Vec<u32> = t.split(':').filter_map(|x| x.parse().ok()).collect();
                let hour = *parts.first().unwrap_or(&0);
                let minute = *parts.get(1).unwrap_or(&0);
                DimSchedule {
                    time: (hour.min(23), minute.min(59)),
                    brightness: bf(s, "Brightness", 0.0, 1.0, 1.0),
                    days: gs(s, "Days", ""),
                    last_triggered: gs(s, "LastTriggered", "0001-01-01T00:00:00"),
                }
            }).collect();
        AppSettings {
            show_on_startup: gb(j, "ShowOnStartup", d.show_on_startup),
            close_to_tray: gb(j, "CloseToTray", d.close_to_tray),
            hotkeys_enabled: gb(j, "HotkeysEnabled", d.hotkeys_enabled),
            increase_hotkey: gs(j, "IncreaseHotkey", ""),
            decrease_hotkey: gs(j, "DecreaseHotkey", ""),
            schedule_toggle: gb(j, "ScheduleToggle", d.schedule_toggle),
            control_panel_left: bf(j, "ControlPanelLeft", -100_000.0, 100_000.0, d.control_panel_left),
            control_panel_top: bf(j, "ControlPanelTop", -100_000.0, 100_000.0, d.control_panel_top),
            // 尺寸下限不能是 1：历史配置里被写入过 0，1px 窗口肉眼不可见。
            // 恢复到默认 350/200，保证任何情况下都能看到面板。
            control_panel_width: {
                let v = bf(j, "ControlPanelWidth", 1.0, 10_000.0, d.control_panel_width);
                if v < 200.0 { d.control_panel_width } else { v }
            },
            control_panel_height: {
                let v = bf(j, "ControlPanelHeight", 1.0, 10_000.0, d.control_panel_height);
                if v < 120.0 { d.control_panel_height } else { v }
            },
            schedule_dialog_width: bf(j, "ScheduleDialogWidth", 1.0, 10_000.0, d.schedule_dialog_width),
            schedule_dialog_height: bf(j, "ScheduleDialogHeight", 1.0, 10_000.0, d.schedule_dialog_height),
            app_info_window_width: bf(j, "AppInfoWindowWidth", 1.0, 10_000.0, d.app_info_window_width),
            app_info_window_height: bf(j, "AppInfoWindowHeight", 1.0, 10_000.0, d.app_info_window_height),
            warning_message_width: bf(j, "WarningMessageWidth", 1.0, 10_000.0, d.warning_message_width),
            warning_message_height: bf(j, "WarningMessageHeight", 1.0, 10_000.0, d.warning_message_height),
            min_brightness_dialog_width: bf(j, "MinBrightnessDialogWidth", 1.0, 10_000.0, d.min_brightness_dialog_width),
            min_brightness_dialog_height: bf(j, "MinBrightnessDialogHeight", 1.0, 10_000.0, d.min_brightness_dialog_height),
            last_opacity: bf(j, "LastOpacity", 0.0, 1.0, d.last_opacity),
            saved_schedules: schedules,
            use_military_time: gb(j, "UseMilitaryTime", d.use_military_time),
            last_schedule_days: gs(j, "LastScheduleDays", &d.last_schedule_days),
            swap_tray_icon_clicks: gb(j, "SwapTrayIconClicks", d.swap_tray_icon_clicks),
            global_minimum: bf(j, "GlobalMinimum", 0.0, 1.0, d.global_minimum),
            language: gs(j, "Language", ""),
        }
    }
    pub fn to_json(&self) -> String {
        let mut o = String::from("{\n");
        let b = |v: bool| -> String { if v { "true".into() } else { "false".into() } };
        let s = |v: &str| -> String { format!("\"{}\"", esc(v)) };
        fn field(o: &mut String, key: &str, val: String, comma: bool) {
            o.push_str(&format!("  \"{}\": {}{}\n", key, val, if comma { "," } else { "" }));
        }
        field(&mut o, "ShowOnStartup", b(self.show_on_startup), true);
        field(&mut o, "CloseToTray", b(self.close_to_tray), true);
        field(&mut o, "HotkeysEnabled", b(self.hotkeys_enabled), true);
        field(&mut o, "IncreaseHotkey", s(&self.increase_hotkey), true);
        field(&mut o, "DecreaseHotkey", s(&self.decrease_hotkey), true);
        field(&mut o, "ScheduleToggle", b(self.schedule_toggle), true);
        field(&mut o, "ControlPanelLeft", numstr(self.control_panel_left), true);
        field(&mut o, "ControlPanelTop", numstr(self.control_panel_top), true);
        field(&mut o, "ControlPanelWidth", numstr(self.control_panel_width), true);
        field(&mut o, "ControlPanelHeight", numstr(self.control_panel_height), true);
        field(&mut o, "ScheduleDialogWidth", numstr(self.schedule_dialog_width), true);
        field(&mut o, "ScheduleDialogHeight", numstr(self.schedule_dialog_height), true);
        field(&mut o, "AppInfoWindowWidth", numstr(self.app_info_window_width), true);
        field(&mut o, "AppInfoWindowHeight", numstr(self.app_info_window_height), true);
        field(&mut o, "WarningMessageWidth", numstr(self.warning_message_width), true);
        field(&mut o, "WarningMessageHeight", numstr(self.warning_message_height), true);
        field(&mut o, "MinBrightnessDialogWidth", numstr(self.min_brightness_dialog_width), true);
        field(&mut o, "MinBrightnessDialogHeight", numstr(self.min_brightness_dialog_height), true);
        field(&mut o, "LastOpacity", numstr(self.last_opacity), true);
        o.push_str("  \"SavedSchedules\": [");
        if !self.saved_schedules.is_empty() { o.push('\n'); }
        for (i, sc) in self.saved_schedules.iter().enumerate() {
            o.push_str("    {\n");
            o.push_str(&format!("      \"Time\": \"{:02}:{:02}:00\",\n", sc.time.0, sc.time.1));
            o.push_str(&format!("      \"Brightness\": {},\n", numstr(sc.brightness)));
            o.push_str(&format!("      \"Days\": {},\n", s(&sc.days)));
            o.push_str(&format!("      \"LastTriggered\": {}\n", s(&sc.last_triggered)));
            o.push_str(&format!("    }}{}\n", if i + 1 < self.saved_schedules.len() { "," } else { "" }));
        }
        if !self.saved_schedules.is_empty() { o.push_str("  ],\n"); } else { o.push_str("],\n"); }
        field(&mut o, "UseMilitaryTime", b(self.use_military_time), true);
        field(&mut o, "LastScheduleDays", s(&self.last_schedule_days), true);
        field(&mut o, "SwapTrayIconClicks", b(self.swap_tray_icon_clicks), true);
        field(&mut o, "GlobalMinimum", numstr(self.global_minimum), true);
        field(&mut o, "Language", s(&self.language), false);
        o.push('}');
        o
    }
}

/// 对应 `ConfigManager.GetSettingsFilePath()`：优先 exe 同目录，否则 %LOCALAPPDATA%\ProperDim。
fn local_appdata_path() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
    PathBuf::from(base).join("ProperDim").join("settings.json")
}

/// 探测一次即可：exe 目录是否可写在一个进程生命周期内不会变化。
static SETTINGS_PATH: OnceLock<PathBuf> = OnceLock::new();

fn detect_settings_path() -> PathBuf {
    if MSIX_MODE.load(Ordering::Relaxed) { return local_appdata_path(); }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let p = dir.join("__properdim_write_test__.tmp");
            if fs::write(&p, "test").is_ok() {
                let _ = fs::remove_file(&p);
                return dir.join("settings.json");
            }
        }
    }
    local_appdata_path()
}

/// 对应 `ConfigManager.GetSettingsFilePath()`：优先 exe 同目录，否则 `%LOCALAPPDATA%\ProperDim`。
/// 结果用 `OnceLock` 缓存，避免每次保存（滑块停下约 1 秒防抖一次）都在 exe 目录里
/// 创建再删除探测文件 `__properdim_write_test__.tmp`。
pub fn settings_path() -> PathBuf {
    SETTINGS_PATH.get_or_init(detect_settings_path).clone()
}

fn backup_path(p: &Path) -> PathBuf { p.with_extension("json.bak") }

/// 先写同目录临时文件再原子替换，避免关机/崩溃时留下半截 JSON。
/// 失败时清理临时文件，不把 `settings.json.tmp<pid>` 留在原地。
fn write_atomic(p: &Path, text: &str) -> std::io::Result<()> {
    let tmp = p.with_extension(format!("json.tmp{}", std::process::id()));
    let res = fs::write(&tmp, text).and_then(|_| fs::rename(&tmp, p));
    if res.is_err() { let _ = fs::remove_file(&tmp); }
    res
}

pub fn load() -> AppSettings {
    load_from(&settings_path())
}

fn load_from(p: &Path) -> AppSettings {
    if let Some(j) = fs::read_to_string(p).ok().and_then(|s| parse_json(&s).ok()) {
        return AppSettings::from_json(&j);
    }
    // 主文件写坏了：回退到上一份完好备份，并顺手修复主文件。
    let bak = backup_path(p);
    if let Some(j) = fs::read_to_string(&bak).ok().and_then(|s| parse_json(&s).ok()) {
        let s = AppSettings::from_json(&j);
        let _ = write_atomic(p, &s.to_json());
        return s;
    }
    // 两处都损坏才回默认值；此时不再覆盖文件，留给用户/后续 save 决策。
    AppSettings::default()
}

pub fn save(s: &AppSettings) {
    save_to(&settings_path(), s);
}

fn save_to(p: &Path, s: &AppSettings) {
    if let Some(d) = p.parent() { let _ = fs::create_dir_all(d); }
    let text = s.to_json();
    // 保留上一份完好配置；主文件哪怕写坏，下次启动也能从备份恢复亮度/日程。
    if p.exists() { let _ = fs::copy(p, backup_path(p)); }
    if write_atomic(p, &text).is_err() {
        // 原子替换失败（例如目标被占用）时退回直接写，至少不丢本次变更。
        let _ = fs::write(p, &text);
    }
}

/// 星期别名（"M" / "Monday" / "Mo"）→ 规范短名。
fn canonical_day(p: &str) -> Option<&'static str> {
    match p {
        "Mo" | "M" | "Monday" => Some("Mo"),
        "Tu" | "T" | "Tuesday" => Some("Tu"),
        "We" | "W" | "Wednesday" => Some("We"),
        "Th" | "Thursday" => Some("Th"),
        "Fr" | "F" | "Friday" => Some("Fr"),
        "Sa" | "S" | "Saturday" => Some("Sa"),
        "Su" | "Sunday" => Some("Su"),
        _ => None,
    }
}

/// 两组星期字符串是否有交集（兼容 "Mo,Tu" / "Mo, Tu" / 别名）。
pub fn days_overlap(a: &str, b: &str) -> bool {
    let set = |s: &str| -> Vec<&'static str> {
        s.split(|c| c == ',' || c == ' ').filter_map(canonical_day).collect()
    };
    let (sa, sb) = (set(a), set(b));
    sa.iter().any(|d| sb.contains(d))
}

/// 对应 ValidateTime：时间相同且星期集合有交集才算冲突；`skip` 是正在编辑的那一条。
pub fn schedule_conflicts(list: &[DimSchedule], time: (u32, u32), days: &str, skip: Option<usize>) -> bool {
    list.iter().enumerate().any(|(i, sc)| {
        skip != Some(i) && sc.time == time && days_overlap(&sc.days, days)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn json_roundtrip() {
        let s = AppSettings::default();
        let text = s.to_json();
        let parsed = parse_json(&text).expect("valid json");
        let s2 = AppSettings::from_json(&parsed);
        assert!(s2.show_on_startup);
        assert_eq!(s2.last_opacity, 1.0);
        assert!((s2.global_minimum - 0.30).abs() < 1e-9);
        assert_eq!(s2.last_schedule_days, "Mo,Tu,We,Th,Fr,Sa,Su");
    }
    #[test]
    fn schedule_display_formats() {
        let sc = DimSchedule { time: (13, 45), brightness: 0.25,
            days: "Mo,Tu".into(), last_triggered: "0001-01-01T00:00:00".into() };
        assert_eq!(sc.display_time(true), "13:45");
        assert_eq!(sc.display_time(false), crate::i18n::L.format_time(13, 45, false));
        assert_eq!(sc.display(), "25%");
        assert_eq!(sc.display_days(), crate::i18n::L.format_days("Mo,Tu"));
        let all = DimSchedule { days: "Mo, Tu, We, Th, Fr, Sa, Su".into(), ..sc.clone() };
        assert_eq!(all.display_days(), crate::i18n::L.format_days("Mo, Tu, We, Th, Fr, Sa, Su"));
        let none = DimSchedule { days: String::new(), ..sc.clone() };
        assert_eq!(none.display_days(), crate::i18n::L.format_days(""));
    }
    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("properdim_test_{}_{}", std::process::id(), tag));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn corrupt_main_config_falls_back_to_bak_and_repairs() {
        let dir = temp_dir("bak_fallback");
        let p = dir.join("settings.json");
        let mut good = AppSettings::default();
        good.last_opacity = 0.42;
        good.global_minimum = 0.20;
        write_atomic(&p, &good.to_json()).unwrap();
        fs::copy(&p, backup_path(&p)).unwrap();
        fs::write(&p, "{broken").unwrap();

        let loaded = load_from(&p);
        assert!((loaded.last_opacity - 0.42).abs() < 1e-9);
        assert!((loaded.global_minimum - 0.20).abs() < 1e-9);
        // 主文件已用备份内容修复
        let repaired = fs::read_to_string(&p).unwrap();
        assert!(parse_json(&repaired).is_ok());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn both_configs_corrupt_returns_default_without_overwriting() {
        let dir = temp_dir("both_bad");
        let p = dir.join("settings.json");
        fs::write(&p, "{broken").unwrap();
        fs::write(backup_path(&p), "also broken").unwrap();
        let loaded = load_from(&p);
        assert!((loaded.last_opacity - 1.0).abs() < 1e-9);
        assert_eq!(fs::read_to_string(&p).unwrap(), "{broken");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_keeps_previous_good_config_as_bak() {
        let dir = temp_dir("save_bak");
        let p = dir.join("settings.json");
        let mut s = AppSettings::default();
        s.last_opacity = 0.51;
        save_to(&p, &s);
        s.last_opacity = 0.77;
        save_to(&p, &s);
        let bak = parse_json(&fs::read_to_string(backup_path(&p)).unwrap()).unwrap();
        assert!((AppSettings::from_json(&bak).last_opacity - 0.51).abs() < 1e-9);
        let main = parse_json(&fs::read_to_string(&p).unwrap()).unwrap();
        assert!((AppSettings::from_json(&main).last_opacity - 0.77).abs() < 1e-9);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_nan_and_infinity_values() {
        let raw = r#"{"LastOpacity":"NaN","GlobalMinimum":"inf","ControlPanelWidth":"-inf"}"#;
        let s = AppSettings::from_json(&parse_json(raw).unwrap());
        assert_eq!(s.last_opacity, 1.0);
        assert!((s.global_minimum - 0.30).abs() < 1e-9);
        assert_eq!(s.control_panel_width, 350.0);
        assert!(J::Num(f64::NAN).as_f64().is_none());
        assert!(J::Num(f64::INFINITY).as_f64().is_none());
    }

    #[test]
    fn json_rejects_trailing_garbage_and_bad_literals() {
        assert!(parse_json("trueX").is_err());
        assert!(parse_json("123 456").is_err());
        assert!(parse_json("{\"a\":1}trailing").is_err());
        assert!(parse_json("tru").is_err());
        assert!(parse_json("nullable").is_err());
        assert!(parse_json("\"unterminated").is_err());
    }

    #[test]
    fn json_parses_utf16_surrogate_pairs() {
        let j = parse_json(r#""\uD83D\uDE00""#).unwrap();
        assert_eq!(j.as_str(), Some("😀"));
        // 孤立高代理丢弃，不生成非法字符
        let lone = parse_json(r#""\uD83D""#).unwrap();
        assert_eq!(lone.as_str(), Some(""));
        // 普通 BMP 转义
        let bmp = parse_json(r#""\u4E2D\u6587""#).unwrap();
        assert_eq!(bmp.as_str(), Some("中文"));
    }

    #[test]
    fn schedule_conflict_requires_same_time_and_overlapping_days() {
        let s = |time, days: &str| DimSchedule {
            time, brightness: 0.5, days: days.into(),
            last_triggered: "0001-01-01T00:00:00".into(),
        };
        let list = vec![s((7, 30), "Mo, Tu")];
        assert!(schedule_conflicts(&list, (7, 30), "Tu,We", None));
        assert!(schedule_conflicts(&list, (7, 30), "Tuesday", None));
        assert!(!schedule_conflicts(&list, (7, 30), "We,Th", None));
        assert!(!schedule_conflicts(&list, (7, 31), "Mo", None));
        // 编辑自身不算冲突
        assert!(!schedule_conflicts(&list, (7, 30), "Mo", Some(0)));
        // 空星期（每天）不与任何具体星期冲突（与上游一致：空集合无交集）
        assert!(!schedule_conflicts(&list, (7, 30), "", None));
    }

    #[test]
fn write_atomic_cleans_tmp_on_failure() {
        let dir = temp_dir("atomic_fail");
        // 让目标路径是一个目录 → rename 必然失败，临时文件必须被清掉
        let target = dir.join("settings.json");
        fs::create_dir(&target).unwrap();
        assert!(write_atomic(&target, "{}").is_err());
        let tmp = target.with_extension(format!("json.tmp{}", std::process::id()));
        assert!(!tmp.exists(), "失败后残留临时文件 {}", tmp.display());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn language_roundtrips_through_json() {
        let mut s = AppSettings::default();
        assert_eq!(s.language, "");
        s.language = "zh".into();
        let s2 = AppSettings::from_json(&parse_json(&s.to_json()).unwrap());
        assert_eq!(s2.language, "zh");
        s.language = "en".into();
        let s3 = AppSettings::from_json(&parse_json(&s.to_json()).unwrap());
        assert_eq!(s3.language, "en");
        // 老版本 JSON 没有 Language 字段 → 空字符串（跟随系统）
        let old = AppSettings::from_json(&parse_json(r#"{"LastOpacity":1.0}"#).unwrap());
        assert_eq!(old.language, "");
    }

    #[test]
    fn reads_original_csharp_json() {
        let raw = r#"{"ShowOnStartup":false,"GlobalMinimum":0.15,"SavedSchedules":[{"Time":"07:03:00","Brightness":0.4,"Days":"Mo,We","LastTriggered":"2026-11-01T07:03:00"}],"LastOpacity":0.66}"#;
        let s = AppSettings::from_json(&parse_json(raw).unwrap());
        assert!(!s.show_on_startup);
        assert!((s.global_minimum - 0.15).abs() < 1e-9);
        assert_eq!(s.saved_schedules[0].time, (7, 3));
        assert_eq!(s.last_opacity, 0.66);
    }
}
