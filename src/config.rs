//! 1:1 对应 `ConfigManager.cs` / `AppSettings` / `DimSchedule.cs`。
//! 自带极小 JSON 解析/序列化器，保持与 System.Text.Json 相同的字段名与值格式，
//! 因此可直接读取原 C# 版生成的 settings.json。
#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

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
        let (h, m) = self.time;
        if military { format!("{:02}:{:02}", h, m) }
        else {
            let pm = h >= 12;
            let hh = match h % 12 { 0 => 12, x => x };
            // 对应 C# 的 ToString("h:mm tt")；中文习惯写成「下午1:45」
            format!("{}{}:{:02}", if pm { "下午" } else { "上午" }, hh, m)
        }
    }

    /// 列表里显示星期：存储的是 "Mo, Tu, ..." 这类数据键，展示时翻成中文。
    pub fn display_days(&self) -> String {
        let mut parts: Vec<&str> = Vec::new();
        for p in self.days.split(|c| c == ',' || c == ' ') {
            if p.is_empty() { continue; }
            let zh = match p {
                "Mo" | "M" | "Monday" => "周一",
                "Tu" | "T" | "Tuesday" => "周二",
                "We" | "W" | "Wednesday" => "周三",
                "Th" | "Thursday" => "周四",
                "Fr" | "F" | "Friday" => "周五",
                "Sa" | "S" | "Saturday" => "周六",
                "Su" | "Sunday" => "周日",
                other => other,
            };
            parts.push(zh);
        }
        // 全选 7 天时写「每天」更清楚，也比「周一、周二…」省地方
        if parts.len() == 7 { return "每天".to_string(); }
        if parts.is_empty() { return "每天".to_string(); }
        parts.join("、")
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
        field(&mut o, "GlobalMinimum", numstr(self.global_minimum), false);
        o.push('}');
        o
    }
}

/// 对应 `ConfigManager.GetSettingsFilePath()`：优先 exe 同目录，否则 %LOCALAPPDATA%\ProperDim。
fn local_appdata_path() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
    PathBuf::from(base).join("ProperDim").join("settings.json")
}

pub fn settings_path() -> PathBuf {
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

fn backup_path(p: &Path) -> PathBuf { p.with_extension("json.bak") }

/// 先写同目录临时文件再原子替换，避免关机/崩溃时留下半截 JSON。
fn write_atomic(p: &Path, text: &str) -> std::io::Result<()> {
    let tmp = p.with_extension(format!("json.tmp{}", std::process::id()));
    fs::write(&tmp, text)?;
    // Windows 上 rename 会替换已存在的目标文件。
    fs::rename(&tmp, p)
}

pub fn load() -> AppSettings {
    let p = settings_path();
    if let Some(j) = fs::read_to_string(&p).ok().and_then(|s| parse_json(&s).ok()) {
        return AppSettings::from_json(&j);
    }
    // 主文件写坏了：回退到上一份完好备份，并顺手修复主文件。
    let bak = backup_path(&p);
    if let Some(j) = fs::read_to_string(&bak).ok().and_then(|s| parse_json(&s).ok()) {
        let s = AppSettings::from_json(&j);
        let _ = write_atomic(&p, &s.to_json());
        return s;
    }
    // 两处都损坏才回默认值；此时不再覆盖文件，留给用户/后续 save 决策。
    AppSettings::default()
}

pub fn save(s: &AppSettings) {
    let p = settings_path();
    if let Some(d) = p.parent() { let _ = fs::create_dir_all(d); }
    let text = s.to_json();
    // 保留上一份完好配置；主文件哪怕写坏，下次启动也能从备份恢复亮度/日程。
    if p.exists() { let _ = fs::copy(&p, backup_path(&p)); }
    if write_atomic(&p, &text).is_err() {
        // 原子替换失败（例如目标被占用）时退回直接写，至少不丢本次变更。
        let _ = fs::write(&p, &text);
    }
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
        assert_eq!(sc.display_time(false), "下午1:45");
        assert_eq!(sc.display(), "25%");
        // 数据键 "Mo,Tu" → 中文展示
        assert_eq!(sc.display_days(), "周一、周二");
        let all = DimSchedule { days: "Mo, Tu, We, Th, Fr, Sa, Su".into(), ..sc.clone() };
        assert_eq!(all.display_days(), "每天");
        let none = DimSchedule { days: String::new(), ..sc.clone() };
        assert_eq!(none.display_days(), "每天");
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
