//! 1:1 对应 `ScheduleDialog` / `MinBrightnessDialog` / `AppInfoWindow` / `WarningMessage`。

use crate::app;
use crate::config::{self, DimSchedule};
use crate::i18n;
use crate::native::*;
use crate::theme::{c, Event, Kind};
use crate::ui::{self, s, mk, WindowCtx, WindowKind};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum WarningAction { #[default] None, ClearSchedule, Resync }

// ---- 控件 ID ----
const ID_CLOSE: u32 = 10;
const ID_SCH_HOUR: u32 = 20;
const ID_SCH_MINUTE: u32 = 21;
const ID_SCH_AM: u32 = 22;
const ID_SCH_PM: u32 = 23;
const ID_SCH_24H: u32 = 24;
const ID_SCH_SLIDER: u32 = 25;
const ID_SCH_BRIGHTNESS_TEXT: u32 = 4;
const ID_SCH_DAY_BASE: u32 = 30;
const ID_SCH_ADD: u32 = 40;
const ID_MIN_SLIDER: u32 = 50;
const ID_MIN_PREVIEW: u32 = 51;
const ID_MIN_OK: u32 = 52;
const ID_MIN_CANCEL: u32 = 53;
const ID_INFO_LINK_BASE: u32 = 60;
const ID_INFO_COOL: u32 = 70;
const ID_INFO_HELP: u32 = 71;
const ID_WARN_YES: u32 = 80;
const ID_WARN_NO: u32 = 81;
// 自定义下拉列表（小时/分钟选择）：固定 8 行可滚动，替代过长的原生弹出菜单
const ID_COMBO_PANEL: u32 = 390;
const ID_COMBO_SCROLL: u32 = 391;
const ID_COMBO_ITEM_BASE: u32 = 400;
const COMBO_VISIBLE_ROWS: usize = 8;
const COMBO_ROW_H: i32 = 20;

/// 该控件 id 是否属于小时/分钟下拉列表（点击列表外要关闭下拉，不能触发底层控件）
pub fn combo_widget_id(id: u32) -> bool {
    id == ID_COMBO_PANEL || id == ID_COMBO_SCROLL
        || (ID_COMBO_ITEM_BASE..ID_COMBO_ITEM_BASE + COMBO_VISIBLE_ROWS as u32).contains(&id)
}

const SCH_W: i32 = 320;
const SCH_H: i32 = 288;
const MIN_W: i32 = 300;
const MIN_H: i32 = 260;
const INFO_W: i32 = 320;
const INFO_H: i32 = 394;
const WARN_W: i32 = 300;
const WARN_H: i32 = 150;

/// 对话框的暂时状态。挂在 `App::scratch` 上，窗口关闭即复位（不再用 static mut）。
#[derive(Clone)]
pub struct DialogScratch {
    pub sch_time: (u32, u32),
    pub sch_pm: bool,
    pub sch_24h: bool,
    pub sch_brightness: f64,
    /// 对应 `DialogDimmerSlider.Minimum = ConfigManager.Settings.GlobalMinimum`。
    pub sch_min: f64,
    pub sch_days: [bool; 7],
    /// 小时/分钟下拉列表状态：(0=小时, 1=分钟, 第一行对应的选项下标)
    pub combo_open: Option<(u8, usize)>,
    pub min_value: f64,
    pub warn_title: String,
    pub warn_message: String,
    pub warn_ok_only: bool,
    pub warn_custom: String,
}
impl Default for DialogScratch {
    fn default() -> Self {
        DialogScratch {
            sch_time: (12, 0), sch_pm: false, sch_24h: false, sch_brightness: 1.0,
            sch_min: 0.30, sch_days: [true; 7], combo_open: None, min_value: 0.30,
            warn_title: String::new(), warn_message: String::new(),
            warn_ok_only: false, warn_custom: String::new(),
        }
    }
}

/// UI 顺序 M,T,W,Th,F,S,Su → C# 的短日名（对应 `_shortDays[DayOfWeek]`）。
const UI_SHORT: [&str; 7] = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"];

fn center_window(hwnd: HWND, w: i32, h: i32) {
    unsafe {
        // 对应 WindowStartupLocation=CenterOwner：以控制面板所在显示器的工作区居中
        let owner = app::app().hwnd_panel;
        let (mut mx, mut my, mut mw, mut mh) = (0, 0,
            GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        if owner != NULL {
            let mon = MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFOEXW::default();
            mi.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
            if mon != NULL && GetMonitorInfoW(mon, &mut mi) != 0 {
                let r = mi.rcWork;
                mx = r.left; my = r.top; mw = r.right - r.left; mh = r.bottom - r.top;
            }
        }
        SetWindowPos(hwnd, HWND_TOP, mx + (mw - w) / 2, my + (mh - h) / 2,
            w, h, SWP_NOACTIVATE);
    }
}
/// 对应各窗口的 `ApplySavedSize()`：宽高都 >= MinWidth/MinHeight 时采用保存的尺寸
/// （宽、高各自独立，可自由缩放，最大 4096 逻辑像素）；否则用默认尺寸。
fn saved_size(kind: WindowKind) -> (i32, i32) {
    let st = &app::app().settings;
    let (sw, sh, min_w, min_h, def_w, def_h): (f64, f64, f64, f64, f64, f64) = match kind {
        WindowKind::ScheduleDialog => (st.schedule_dialog_width, st.schedule_dialog_height, 320.0, 280.0, 320.0, 280.0),
        WindowKind::MinDialog => (st.min_brightness_dialog_width, st.min_brightness_dialog_height, 300.0, 260.0, 300.0, 260.0),
        WindowKind::InfoWindow => (st.app_info_window_width, st.app_info_window_height, 320.0, 394.0, 320.0, 394.0),
        WindowKind::Warning => (st.warning_message_width, st.warning_message_height, 300.0, 150.0, 300.0, 150.0),
        _ => (320.0, 280.0, 320.0, 280.0, 320.0, 280.0),
    };
    if sw >= min_w && sh >= min_h {
        (sw.min(ui::MAX_WINDOW_W as f64).round() as i32,
         sh.min(ui::MAX_WINDOW_H as f64).round() as i32)
    } else {
        (def_w as i32, def_h as i32)
    }
}

fn show_or_create(slot: &mut HWND, cls_name: &str, title: &str, cw: i32, ch: i32, make: impl FnOnce() -> WindowCtx) {
    let cls = ui::register_class(cls_name);
    if *slot == NULL {
        *slot = ui::create_window(&cls, title, 0, 0, s(cw), s(ch), WS_EX_TOOLWINDOW, make(), false);
    }
    let h = *slot;
    if h == NULL { return; }
    // 窗口可能早已创建：标题跟随当前界面语言更新
    unsafe {
        let t = wide(title);
        SetWindowTextW(h, t.as_ptr());
    }
    // 模态对话框以控制面板为所有者：保证它始终位于主窗口之上（并随主窗口一起最小化/分组），
    // 同时避免对话框创建成无所有者的顶层窗口后被其它应用压到主窗口后面、主窗口又被模态禁用而全都点不了。
    let panel = app::app().hwnd_panel;
    if panel != NULL {
        unsafe { SetWindowLongPtrW(h, GWLP_HWNDPARENT, panel as isize); }
    }
    // 先移到所有者窗口所在显示器（跨 DPI 时系统会发 WM_DPICHANGED 重算尺寸与布局）
    center_window(h, s(cw), s(ch));
    let mut cr = RECT::default();
    unsafe { GetClientRect(h, &mut cr); }
    if let Some(ctx) = unsafe { (ui::get_ctx(h) as *mut WindowCtx).as_mut() } {
        ui::relayout_public(ctx, cr.width(), cr.height());
    }
    app::begin_modal(); // 对应 ShowDialog()
    unsafe {
        ShowWindow(h, SW_SHOW);
        // 不强制 HWND_TOPMOST：对话框已归属主面板，正常随本应用一起切前/切后，
        // 避免把对话框单独悬浮在其他应用（如资源管理器）之上造成层级怪异。
        SetForegroundWindow(h);
        InvalidateRect(h, std::ptr::null(), FALSE);
    }
}

// ---------------------------------------------------------------------------
// ScheduleDialog / Event Scheduler
// ---------------------------------------------------------------------------
pub fn show_schedule(edit: Option<usize>) {
    let mut a = app::app();
    a.edit_schedule_index = edit;
    a.scratch.combo_open = None;
    let st = a.settings.clone();
    let min_g = st.global_minimum.clamp(0.01, 1.0);
    {
        let sc = &mut a.scratch;
        sc.sch_24h = st.use_military_time;
        sc.sch_min = min_g;
        if let Some(i) = edit {
            if let Some(s) = st.saved_schedules.get(i) {
                sc.sch_time = s.time;
                sc.sch_pm = s.time.0 >= 12;
                sc.sch_brightness = s.brightness.max(min_g).min(1.0);
                // 对应 SetDayCheckboxes：兼容 "Mo" / "M" / "Monday" 等形式，按 ',' 与 ' ' 分割
                let parts: Vec<&str> = s.days.split(|c| c == ',' || c == ' ')
                    .filter(|x| !x.is_empty()).collect();
                let aliases = [("Mo", "M", "Monday"), ("Tu", "T", "Tuesday"),
                    ("We", "W", "Wednesday"), ("Th", "", "Thursday"),
                    ("Fr", "F", "Friday"), ("Sa", "S", "Saturday"),
                    ("Su", "", "Sunday")];
                for k in 0..7 {
                    let (a1, a2, full) = aliases[k];
                    sc.sch_days[k] = parts.iter().any(|p| *p == a1 || *p == full || (!a2.is_empty() && *p == a2));
                }
            }
        } else {
            // 对应 Add 模式默认值：当前时间 + Max(Minimum, LastOpacity)
            let mut now = SYSTEMTIME::default();
            unsafe { GetLocalTime(&mut now); }
            sc.sch_time = (now.wHour as u32, now.wMinute as u32);
            sc.sch_pm = sc.sch_time.0 >= 12;
            sc.sch_brightness = st.last_opacity.max(min_g).min(1.0);
            // 对应 string.IsNullOrEmpty(savedDays) → 全选
            let days_src = if st.last_schedule_days.trim().is_empty() {
                "Mo, Tu, We, Th, Fr, Sa, Su".to_string()
            } else { st.last_schedule_days.clone() };
            for (k, d) in UI_SHORT.iter().enumerate() {
                sc.sch_days[k] = days_src.contains(d);
            }
        }
    }
    let hwnd = &mut app::app().hwnd_schedule as *mut HWND;
    let (cw, ch) = saved_size(WindowKind::ScheduleDialog);
    let l = i18n::L;
    show_or_create(unsafe { &mut *hwnd }, "ProperDimRustSchedule", l.schedule_title, cw, ch,
        || { let mut c = WindowCtx::new(WindowKind::ScheduleDialog, l.schedule_title, true); c.bg = c::BG; c.resizable = true; c.min_w = 320; c.min_h = 280; c.max_w = ui::MAX_WINDOW_W; c.max_h = ui::MAX_WINDOW_H; c });
}

pub fn layout_schedule(ctx: &mut WindowCtx, w: i32, h: i32) {
    let l = i18n::L;
    ctx.title = l.schedule_title.to_string();
    let a = app::app();
    let (hour, minute) = a.scratch.sch_time;
    let (pm, is24, brightness, days, sch_min, combo_open) = (a.scratch.sch_pm, a.scratch.sch_24h,
        a.scratch.sch_brightness, a.scratch.sch_days, a.scratch.sch_min, a.scratch.combo_open);
    let editing = a.edit_schedule_index.is_some();
    ctx.ui.clear();
    ctx.ui.widgets.push(mk(ctx, ID_CLOSE, w - 32, 0, 32, 32, Kind::CloseButton("✕".into())));
    let mut t = mk(ctx, 1, 0, 38, w, 18, Kind::Label(l.time_label.into(), 12, c::LIGHT));
    t.tag = "center".into();
    ctx.ui.widgets.push(t);

    let hh = if is24 { hour } else { let x = hour % 12; if x == 0 { 12 } else { x } };
    ctx.ui.widgets.push(mk(ctx, ID_SCH_HOUR, 62, 58, 65, 24, Kind::Combo(format!("{:02}", hh))));
    let mut colon = mk(ctx, 2, 127, 58, 12, 24, Kind::Label(":".into(), 13, c::WHITE));
    colon.tag = "center".into();
    ctx.ui.widgets.push(colon);
    ctx.ui.widgets.push(mk(ctx, ID_SCH_MINUTE, 139, 58, 65, 24, Kind::Combo(format!("{:02}", minute))));
    ctx.ui.widgets.push(mk(ctx, ID_SCH_AM, 210, 58, 42, 24, Kind::Radio(l.am.into(), !pm && !is24)));
    ctx.ui.widgets.push(mk(ctx, ID_SCH_PM, 254, 58, 42, 24, Kind::Radio(l.pm.into(), pm && !is24)));
    if is24 {
        ctx.ui.set_visible(ID_SCH_AM, false);
        ctx.ui.set_visible(ID_SCH_PM, false);
    }

    ctx.ui.widgets.push(mk(ctx, ID_SCH_24H, 20, 88, 220, 20,
        Kind::CheckBox(l.use_24h.into(), is24)));

    let pct = format!("{}%", (brightness * 100.0).round() as i32);
    ctx.ui.widgets.push(mk(ctx, 3, 66, 112, 108, 18, Kind::Label(l.brightness_prefix.into(), 12, c::WHITE)));
    ctx.ui.widgets.push(mk(ctx, ID_SCH_BRIGHTNESS_TEXT, 172, 112, 46, 18,
        Kind::Label(pct, 12, c::WHITE)));
    let mut sld = mk(ctx, ID_SCH_SLIDER, 20, 134, 240, 24,
        Kind::Slider { min: sch_min, max: 1.0, value: brightness, vertical: false });
    sld.tag = "fine".into(); // 对应 DialogDimmerSlider_PreviewMouseWheel：固定 ±1%
    ctx.ui.widgets.push(sld);

    let mut days_label = mk(ctx, 5, 0, 162, w, 18, Kind::Label(l.days_active.into(), 12, c::LIGHT));
    days_label.tag = "center".into();
    ctx.ui.widgets.push(days_label);
    let labels = l.day_short;
    for i in 0..7 {
        ctx.ui.widgets.push(mk(ctx, ID_SCH_DAY_BASE + i, 10 + i as i32 * 43, 184, 40, 20,
            Kind::DayBox(labels[i as usize].into(), days[i as usize])));
    }
    // 对应 ValidateTime：时段冲突时把 Add 按钮改为提示文案并禁用（不是弹窗）
    let actual_hour = if is24 { hour } else if pm { (hour % 12) + 12 } else { hour % 12 };
    let cur_days = UI_SHORT.iter().enumerate()
        .filter(|(k, _)| days[*k]).map(|(_, d)| *d).collect::<Vec<_>>().join(",");
    let conflict = config::schedule_conflicts(&a.settings.saved_schedules,
        (actual_hour, minute), &cur_days, a.edit_schedule_index);
    let label = if conflict { l.slot_conflict.to_string() }
        else if editing { l.update_event.into() } else { l.add_event.into() };
    let bw = if conflict { 200 } else { 130 };
    let mut btn = mk(ctx, ID_SCH_ADD, (w - bw) / 2, 218, bw, 25, Kind::Button(label));
    btn.enabled = !conflict;
    ctx.ui.widgets.push(btn);
    ctx.ui.widgets.push(mk(ctx, 999, w - 14, h - 14, 12, 12, Kind::ResizeGrip));

    // 小时/分钟下拉列表：固定最多 8 行，可滚轮/拖动滚动条查看更多选项
    if let Some((which, scroll)) = combo_open {
        let values: Vec<u32> = if which == 0 {
            if is24 { (0..24).collect() } else { (1..=12).collect() }
        } else {
            (0..60).collect()
        };
        let visible = values.len().min(COMBO_VISIBLE_ROWS);
        let max_scroll = values.len().saturating_sub(visible);
        let scroll = scroll.min(max_scroll);
        let x0 = if which == 0 { 62 } else { 139 };
        let pw = 65;
        let py = 82;
        let ph = visible as i32 * COMBO_ROW_H + 4;
        ctx.ui.widgets.push(mk(ctx, ID_COMBO_PANEL, x0, py, pw, ph, Kind::DropdownPanel));
        let cur_val = if which == 0 {
            if is24 { hour } else { let x = hour % 12; if x == 0 { 12 } else { x } }
        } else { minute };
        for row in 0..visible {
            let idx = scroll + row;
            let v = values[idx];
            ctx.ui.widgets.push(mk(ctx, ID_COMBO_ITEM_BASE + row as u32,
                x0 + 2, py + 2 + row as i32 * COMBO_ROW_H, pw - 18, 19,
                Kind::ComboItem(format!("{:02}", v), v == cur_val)));
        }
        if max_scroll > 0 {
            let mut sb = mk(ctx, ID_COMBO_SCROLL, x0 + pw - 10, py + 4, 8,
                visible as i32 * COMBO_ROW_H - 4,
                Kind::Slider { min: 0.0, max: max_scroll as f64, value: scroll as f64, vertical: true });
            sb.tag = format!("scrollbar {}", visible);
            ctx.ui.widgets.push(sb);
        }
    }
}

pub fn on_schedule(ctx: &mut WindowCtx, ev: Event, hwnd: HWND) {
    match ev {
        Event::Click(id) => {
            match id {
                ID_CLOSE => {
                    // 先恢复主面板可用/激活，再隐藏对话框，避免隐藏时系统把被禁用的主面板连带最小化
                    app::end_modal();
                    unsafe { ShowWindow(hwnd, SW_HIDE); }
                    app::trigger_save();
                }
                ID_SCH_HOUR => {
                    let (h, is24) = {
                        let a = app::app();
                        (a.scratch.sch_time.0, a.scratch.sch_24h)
                    };
                    let cur = if is24 { h } else { let x = h % 12; if x == 0 { 12 } else { x } } as usize;
                    let len = if is24 { 24 } else { 12 };
                    let visible = len.min(COMBO_VISIBLE_ROWS);
                    let max_scroll = len.saturating_sub(visible);
                    let scroll = cur.saturating_sub(visible / 2).min(max_scroll);
                    app::app().scratch.combo_open = Some((0, scroll));
                    relayout_hwnd(ctx, hwnd);
                }
                ID_SCH_MINUTE => {
                    let cur = app::app().scratch.sch_time.1 as usize;
                    let visible = 60usize.min(COMBO_VISIBLE_ROWS);
                    let max_scroll = 60usize.saturating_sub(visible);
                    let scroll = cur.saturating_sub(visible / 2).min(max_scroll);
                    app::app().scratch.combo_open = Some((1, scroll));
                    relayout_hwnd(ctx, hwnd);
                }
                ID_SCH_AM | ID_SCH_PM => {
                    app::app().scratch.sch_pm = id == ID_SCH_PM;
                    relayout_hwnd(ctx, hwnd);
                }
                ID_SCH_ADD => add_schedule(ctx, hwnd),
                i if (ID_COMBO_ITEM_BASE..ID_COMBO_ITEM_BASE + COMBO_VISIBLE_ROWS as u32).contains(&i) => {
                    if let Some((which, scroll)) = app::app().scratch.combo_open {
                        let row = (i - ID_COMBO_ITEM_BASE) as usize;
                        let (is24, pm) = (app::app().scratch.sch_24h, app::app().scratch.sch_pm);
                        let len = if which == 0 {
                            if is24 { 24 } else { 12 }
                        } else { 60 };
                        let idx = scroll + row;
                        if idx < len {
                            let mut a = app::app();
                            if which == 0 {
                                let picked = if is24 { idx as u32 } else { (idx + 1) as u32 };
                                let new_h = if is24 { picked } else {
                                    let mut hh = picked % 12;
                                    if pm { hh += 12; }
                                    if hh == 12 && !pm { hh = 0; }
                                    hh
                                };
                                let m = a.scratch.sch_time.1;
                                a.scratch.sch_time = (new_h, m);
                            } else {
                                let h = a.scratch.sch_time.0;
                                a.scratch.sch_time = (h, idx as u32);
                            }
                        }
                        app::app().scratch.combo_open = None;
                        relayout_hwnd(ctx, hwnd);
                    }
                }
                i if (ID_SCH_DAY_BASE..ID_SCH_DAY_BASE + 7).contains(&i) => {
                    let k = (i - ID_SCH_DAY_BASE) as usize;
                    let mut a = app::app();
                    let cur = a.scratch.sch_days[k];
                    a.scratch.sch_days[k] = !cur;
                    relayout_hwnd(ctx, hwnd);
                }
                _ => {}
            }
        }
        Event::Check(id, v) => {
            if (ID_SCH_DAY_BASE..ID_SCH_DAY_BASE + 7).contains(&id) {
                // 对应 DayCheck_Changed -> ValidateTime()：即时刷新按钮的冲突状态
                relayout_hwnd(ctx, hwnd);
                return;
            }
            if id == ID_SCH_24H {
                // 对应 Is24hCheck_Changed：切回 12 小时制时同步 AM/PM，并隐藏 AM/PM 控件
                let mut a = app::app();
                let h = a.scratch.sch_time.0;
                if !v { a.scratch.sch_pm = h >= 12; }
                a.scratch.sch_24h = v;
                a.settings.use_military_time = v;
                app::trigger_save();
                relayout_hwnd(ctx, hwnd);
            }
        }
        Event::Value(id, v) => {
            if id == ID_SCH_SLIDER {
                app::app().scratch.sch_brightness = v;
                // 与主面板滑块一致：即时更新百分比文字（不整窗重排，避免拖动卡顿/闪烁）
                ctx.ui.set_text(ID_SCH_BRIGHTNESS_TEXT, &format!("{}%", (v * 100.0).round() as i32));
                // 拖动时实时预览目标亮度（点击用起始预览，拖动中连续更新，松手由 WM_LBUTTONUP 恢复）
                if ctx.ui.capture == Some(ID_SCH_SLIDER) {
                    if ctx.ui.slider_click { app::start_preview(v); } else { app::preview_value(v); }
                }
                unsafe { InvalidateRect(hwnd, std::ptr::null(), FALSE); }
            } else if id == ID_COMBO_SCROLL {
                if let Some((which, _)) = app::app().scratch.combo_open {
                    app::app().scratch.combo_open = Some((which, v.round() as usize));
                    relayout_hwnd(ctx, hwnd);
                }
            }
        }
        Event::Wheel(_, delta) => {
            // 滚轮滚动小时/分钟下拉列表
            if let Some((which, scroll)) = app::app().scratch.combo_open {
                let (is24,) = (app::app().scratch.sch_24h,);
                let len: usize = if which == 0 { if is24 { 24 } else { 12 } } else { 60 };
                let max_scroll = len.saturating_sub(len.min(COMBO_VISIBLE_ROWS));
                let step = if delta > 0 { -1isize } else { 1isize };
                let ns = (scroll as isize + step).clamp(0, max_scroll as isize) as usize;
                app::app().scratch.combo_open = Some((which, ns));
                relayout_hwnd(ctx, hwnd);
            }
        }
        _ => {}
    }
}

fn relayout_hwnd(ctx: &mut WindowCtx, hwnd: HWND) {
    let mut cr = RECT::default();
    unsafe { GetClientRect(hwnd, &mut cr); }
    ui::relayout_public(ctx, cr.width(), cr.height());
}

fn add_schedule(_ctx: &mut WindowCtx, hwnd: HWND) {
    let (time, pm, is24, brightness, days) = {
        let a = app::app();
        let sc = &a.scratch;
        (sc.sch_time, sc.sch_pm, sc.sch_24h, sc.sch_brightness, sc.sch_days)
    };
    if !days.iter().any(|b| *b) {
        let l = i18n::L;
        show_warning(l.missing_days_title, l.missing_days_msg, true, l.missing_days_ok, WarningAction::None);
        return;
    }
    let mut hour = time.0;
    if !is24 {
        hour = if pm { (hour % 12) + 12 } else { hour % 12 };
    }
    let time = (hour, time.1);
    let short = UI_SHORT;
    let mut day_str = String::new();
    for (i, d) in short.iter().enumerate() {
        if days[i] { if !day_str.is_empty() { day_str.push_str(", "); } day_str.push_str(d); }
    }
    let mut a = app::app();
    // 对应 ValidateTime：时间相同且星期集合有交集才算冲突
    let duplicate = config::schedule_conflicts(&a.settings.saved_schedules, time, &day_str, a.edit_schedule_index);
    // 上游通过 ValidateTime 禁用 Add 按钮；这里保留一道静默防线
    if duplicate { return; }
    let mut st = SYSTEMTIME::default();
    unsafe { GetLocalTime(&mut st); }
    let now_stamp = format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond);
    // 对应 Add_Click：编辑时沿用旧 LastTriggered，新建时为 DateTime.Now（不是 MinValue）
    let last_triggered = a.edit_schedule_index
        .and_then(|i| a.settings.saved_schedules.get(i).map(|s| s.last_triggered.clone()))
        .unwrap_or_else(|| now_stamp.clone());
    // 上游 Add_Click 用 string.Join(", ", selectedDays)，即使全选也写显式列表
    let sc = DimSchedule { time, brightness, days: day_str.clone(), last_triggered };
    if let Some(i) = a.edit_schedule_index {
        if i < a.settings.saved_schedules.len() { a.settings.saved_schedules[i] = sc; }
    } else {
        a.settings.saved_schedules.push(sc);
    }
    // 上游不重排存储顺序（显示顺序由 RefreshList 的排序副本决定）
    // 对应 Add_Click：保存本次选择的星期
    a.settings.last_schedule_days = day_str;
    a.edit_schedule_index = None;
    config::save(&a.settings);
    app::end_modal();
    unsafe { ShowWindow(hwnd, SW_HIDE); }
    refresh_panel();
}

fn refresh_panel() {
    let h = app::app().hwnd_panel;
    if h == NULL { return; }
    let mut cr = RECT::default();
    unsafe { GetClientRect(h, &mut cr); }
    if let Some(ctx) = unsafe { (ui::get_ctx(h) as *mut WindowCtx).as_mut() } {
        ui::relayout_public(ctx, cr.width(), cr.height());
        unsafe { InvalidateRect(h, std::ptr::null(), FALSE); }
    }
}

// ---------------------------------------------------------------------------
// MinBrightnessDialog
// ---------------------------------------------------------------------------
pub fn show_min() {
    {
        let mut a = app::app();
        a.scratch.min_value = a.settings.global_minimum;
    }
    let hwnd = &mut app::app().hwnd_min as *mut HWND;
    let (cw, ch) = saved_size(WindowKind::MinDialog);
    let l = i18n::L;
    show_or_create(unsafe { &mut *hwnd }, "ProperDimRustMin", "ProperDim", cw, ch,
        || { let mut c = WindowCtx::new(WindowKind::MinDialog, l.min_title, true); c.bg = c::BG; c.resizable = true; c.min_w = 300; c.min_h = 260; c.max_w = ui::MAX_WINDOW_W; c.max_h = ui::MAX_WINDOW_H; c });
}

pub fn layout_min(ctx: &mut WindowCtx, w: i32, h: i32) {
    let l = i18n::L;
    ctx.title = l.min_title.to_string();
    let v = app::app().scratch.min_value;
    ctx.ui.clear();
    ctx.ui.widgets.push(mk(ctx, ID_CLOSE, w - 45, 0, 45, 30, Kind::CloseButton("✕".into())));
    let mut intro = mk(ctx, 1, 15, 34, w - 30, 34,
        Kind::Label(l.min_intro.into(), 11, c::MUTED));
    intro.tag = "wrap_center".into();
    ctx.ui.widgets.push(intro);
    ctx.ui.widgets.push(mk(ctx, 2, 40, 76, 150, 20,
        Kind::Label(l.min_label.into(), 14, c::WHITE)));
    ctx.ui.widgets.push(mk(ctx, 3, 190, 76, 46, 20,
        Kind::Label(format!("{}%", (v * 100.0).round() as i32), 14, c::WHITE)));
    let mut sld = mk(ctx, ID_MIN_SLIDER, 15, 102, 230, 24,
        Kind::Slider { min: 0.01, max: 0.40, value: v, vertical: false });
    sld.tag = "fine".into(); // 对应 MinSlider_MouseWheel：固定 ±1%
    ctx.ui.widgets.push(sld);
    ctx.ui.widgets.push(mk(ctx, ID_MIN_PREVIEW, 252, 104, 24, 20, Kind::PreviewButton));
    if let Some(t) = ctx.ui.widgets.last_mut() { t.tag = "preview".into(); }
    let mut note = mk(ctx, 4, 15, 132, w - 30, 52,
        Kind::Label(l.min_tip.into(), 11, c::MUTED));
    note.tag = "wrap_center".into();
    ctx.ui.widgets.push(note);
    ctx.ui.widgets.push(mk(ctx, ID_MIN_OK, 40, 198, 100, 25, Kind::Button(l.min_ok.into())));
    ctx.ui.widgets.push(mk(ctx, ID_MIN_CANCEL, 160, 198, 100, 25, Kind::Button(l.min_cancel.into())));
    ctx.ui.widgets.push(mk(ctx, 999, w - 14, h - 14, 12, 12, Kind::ResizeGrip));
}

pub fn on_min(ctx: &mut WindowCtx, ev: Event, hwnd: HWND) {
    match ev {
        Event::Click(id) => match id {
            ID_CLOSE | ID_MIN_CANCEL => { app::end_modal(); unsafe { ShowWindow(hwnd, SW_HIDE); } app::trigger_save(); },
            ID_MIN_PREVIEW => {
                let v = app::app().scratch.min_value;
                app::start_preview(v);
            }
            ID_MIN_OK => {
                let v = app::app().scratch.min_value;
                let mut a = app::app();
                a.settings.global_minimum = v;
                config::save(&a.settings);
                let cur = a.current_brightness;
                app::apply_brightness(cur, false, false, 0, false);
                app::end_modal();
                unsafe { ShowWindow(hwnd, SW_HIDE); }
            }
            _ => {}
        },
        Event::Value(id, v) => {
            if id == ID_MIN_SLIDER {
                app::app().scratch.min_value = v;
                // 对应 MinSlider_PreviewMouseMove：拖动时实时预览最小亮度的实际效果
                if ctx.ui.capture == Some(ID_MIN_SLIDER) {
                    if ctx.ui.slider_click { app::start_preview(v); } else { app::preview_value(v); }
                }
                relayout_hwnd(ctx, hwnd);
            }
        }
        Event::Key(_, vk) if vk == VK_RETURN || vk == VK_SPACE => {
            let v = app::app().scratch.min_value;
            app::start_preview(v);
        }
        _ => {}
    }
}

// ---------------------------------------------------------------------------
// AppInfoWindow
// ---------------------------------------------------------------------------
/// 只保留两个仓库地址：上游项目 + 本移植版仓库。
const INFO_URLS: &[&str] = &[
    "https://github.com/crustyoldhuman/ProperDim",
    "https://github.com/s13mjl/ProperDim-rust",
];

pub fn show_info() {
    // 对应上游 `AppInfoWindow { Owner = this }` + ShowDialog：Info 是控制面板的模态子窗口，
    // 所以打开它时面板必须已经可见。这样点 Cool「返回」时只是隐藏 Info，
    // 面板不需要重新 ShowWindow —— 从根源上避免「返回时主窗口闪一下」。
    let panel_visible = {
        let a = app::app();
        a.hwnd_panel != NULL && unsafe { IsWindowVisible(a.hwnd_panel) } != 0
    };
    if !panel_visible { app::show_control_panel(); }
    let hwnd = &mut app::app().hwnd_info as *mut HWND;
    let (cw, ch) = saved_size(WindowKind::InfoWindow);
    let l = i18n::L;
    show_or_create(unsafe { &mut *hwnd }, "ProperDimRustInfo", l.info_title, cw, ch,
        || { let mut c = WindowCtx::new(WindowKind::InfoWindow, l.info_title, true); c.bg = c::INFO_BG; c.resizable = true; c.min_w = 320; c.min_h = 394; c.max_w = ui::MAX_WINDOW_W; c.max_h = ui::MAX_WINDOW_H; c });
}

pub fn layout_info(ctx: &mut WindowCtx, w: i32, h: i32) {
    let l = i18n::L;
    ctx.title = l.info_title.to_string();
    ctx.ui.clear();
    ctx.ui.widgets.push(mk(ctx, ID_CLOSE, w - 40, 0, 40, 30, Kind::CloseButton("✕".into())));
    // 图标（对应 AppInfoWindow 里 65×65 的 Image）
    ctx.ui.widgets.push(mk(ctx, 1, (w - 65) / 2, 80, 65, 65, Kind::IconBox));
    let mut name = mk(ctx, 2, 0, 152, w, 32, Kind::BoldLabel("ProperDim".into(), 24, c::WHITE));
    name.tag = "center".into();
    ctx.ui.widgets.push(name);
    let mut ver = mk(ctx, 3, 0, 186, w, 18, Kind::Label(l.version_label(env!("CARGO_PKG_VERSION")), 12, c::DIM));
    ver.tag = "center".into();
    ctx.ui.widgets.push(ver);

    // 仅两个仓库链接：上游 + 本移植版
    for (i, url) in INFO_URLS.iter().enumerate() {
        let mut l = mk(ctx, ID_INFO_LINK_BASE + i as u32, 20, 232 + i as i32 * 26, w - 40, 20,
            Kind::Link((*url).into(), c::LINK));
        l.tag = "link".into();
        ctx.ui.widgets.push(l);
    }

    ctx.ui.widgets.push(mk(ctx, ID_INFO_COOL, (w - 110) / 2, 300, 110, 26, Kind::Button(l.info_cool.into())));
    // 对应 XAML：HorizontalAlignment="Right" 且 TextDecorations="None"
    let mut help = mk(ctx, ID_INFO_HELP, w - 70, 34, 62, 16, Kind::Link(l.info_help.into(), c::DIM));
    help.tag = "right nounderline".into();
    ctx.ui.widgets.push(help);
    ctx.ui.widgets.push(mk(ctx, 999, w - 14, h - 14, 12, 12, Kind::ResizeGrip));
}

/// 关闭 Info 并「返回」：Info 可能是从 QuickDim / 托盘菜单打开的，
/// 那时控制面板本来就是隐藏的，直接隐藏 Info 会让人以为整个程序被关掉了。
fn close_info(hwnd: HWND) {
    app::end_modal();
    unsafe { ShowWindow(hwnd, SW_HIDE); }
    app::trigger_save();
    let panel_visible = {
        let a = app::app();
        a.hwnd_panel != NULL && unsafe { IsWindowVisible(a.hwnd_panel) } != 0
    };
    if panel_visible {
        let h = app::app().hwnd_panel;
        unsafe { SetForegroundWindow(h); }
    } else {
        app::show_control_panel();
    }
}

pub fn on_info(_ctx: &mut WindowCtx, ev: Event, hwnd: HWND) {
    if let Event::Click(id) = ev {
        match id {
            ID_CLOSE | ID_INFO_COOL => close_info(hwnd),
            ID_INFO_HELP => {
                let path = app::readme_path();
                let s = wide(&path.to_string_lossy());
                let op = wide("open");
                let r = unsafe {
                    ShellExecuteW(NULL, op.as_ptr(), s.as_ptr(), std::ptr::null(),
                        std::ptr::null(), SW_SHOWNORMAL)
                };
                if (r as isize) <= 32 {
                    let l = i18n::L;
                    show_warning(l.error_title, &l.help_open_failed(&path.to_string_lossy()),
                        true, l.ok, WarningAction::None);
                }
            }
            i if (ID_INFO_LINK_BASE..ID_INFO_LINK_BASE + 2).contains(&i) => {
                app::open_url(INFO_URLS[(i - ID_INFO_LINK_BASE) as usize]);
            }
            _ => {}
        }
    }
}

// ---------------------------------------------------------------------------
// WarningMessage
// ---------------------------------------------------------------------------
pub fn show_warning(title: &str, message: &str, ok_only: bool, custom: &str, action: WarningAction) {
    let mut a = app::app();
    {
        let sc = &mut a.scratch;
        sc.warn_title = title.to_string();
        sc.warn_message = message.to_string();
        sc.warn_ok_only = ok_only;
        sc.warn_custom = if custom.is_empty() { i18n::L.ok.into() } else { custom.to_string() };
    }
    a.warning_action = action;
    a.warning_result = None;
    let hwnd = &mut a.hwnd_warning as *mut HWND;
    let (cw, ch) = saved_size(WindowKind::Warning);
    show_or_create(unsafe { &mut *hwnd }, "ProperDimRustWarning", title, cw, ch,
        || { let mut c = WindowCtx::new(WindowKind::Warning, "", true); c.bg = c::BG; c.resizable = true; c.min_w = 300; c.min_h = 150; c.max_w = ui::MAX_WINDOW_W; c.max_h = ui::MAX_WINDOW_H; c });
}

pub fn layout_warning(ctx: &mut WindowCtx, w: i32, h: i32) {
    let (title, message, ok_only, custom) = {
        let a = app::app();
        let sc = &a.scratch;
        (sc.warn_title.clone(), sc.warn_message.clone(), sc.warn_ok_only, sc.warn_custom.clone())
    };
    ctx.title = title;
    ctx.ui.clear();
    let mut msg = mk(ctx, 1, 15, 36, w - 30, 58, Kind::Label(message, 11, c::WHITE));
    msg.tag = "wrap_center".into();
    ctx.ui.widgets.push(msg);
    if ok_only {
        ctx.ui.widgets.push(mk(ctx, ID_WARN_YES, (w - 75) / 2, 100, 75, 25, Kind::Button(custom)));
    } else {
        let l = i18n::L;
        ctx.ui.widgets.push(mk(ctx, ID_WARN_YES, 60, 100, 75, 25, Kind::Button(l.warn_yes.into())));
        ctx.ui.widgets.push(mk(ctx, ID_WARN_NO, 160, 100, 75, 25, Kind::Button(l.warn_no.into())));
    }
    ctx.ui.widgets.push(mk(ctx, 999, w - 14, h - 14, 12, 12, Kind::ResizeGrip));
}

pub fn on_warning(_ctx: &mut WindowCtx, ev: Event, hwnd: HWND) {
    if let Event::Click(id) = ev {
        let yes = id == ID_WARN_YES;
        let mut a = app::app();
        a.warning_result = Some(yes);
        let action = a.warning_action;
        app::end_modal();
        unsafe { ShowWindow(hwnd, SW_HIDE); }
        if yes {
            match action {
                WarningAction::ClearSchedule => {
                    app::app().settings.saved_schedules.clear();
                    app::trigger_save();
                    refresh_panel();
                }
                WarningAction::Resync => app::resync_displays(),
                WarningAction::None => {}
            }
        }
    }
}
