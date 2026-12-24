//! 窗口框架：统一窗口类、WndProc 分发、双缓冲绘制、标题栏拖动、消息路由。
//! 对应 C# 里 `Window` / `WindowChrome` / `Dispatcher` 提供的公共行为。
#![allow(dead_code)]

pub mod dialogs;
pub mod panels;

use crate::app;
use crate::native::*;
use crate::theme::{self, c, paint_window, Event, Kind, Ui, Widget};
use std::ffi::c_void;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WindowKind {
    Controller,
    ControlPanel,
    TrayMenu,
    ScheduleDialog,
    MinDialog,
    InfoWindow,
    Warning,
}

pub struct WindowCtx {
    pub kind: WindowKind,
    pub ui: Ui,
    pub title: String,
    pub show_title: bool,
    pub bg: COLORREF,
    /// 最小尺寸（逻辑像素，如 350/200）；物理值在 WM_GETMINMAXINFO 按 scale 现算
    pub min_w: i32,
    pub min_h: i32,
    pub resizable: bool,
    pub hide_on_deactivate: bool,
    /// 窗口样式（默认 WS_POPUP）；控制面板需要 WS_MINIMIZEBOX 才能最小化到任务栏。
    pub win_style: u32,
    /// 拖拽拉伸上限（对应上游 ResizeThumb 的 150% 限制），0 表示不限制。
    pub max_w: i32,
    pub max_h: i32,
    /// 上一次处理拖动事件的时间（用于把高刷鼠标的输入合并到帧率）
    pub drag_tick: u64,
    /// 本窗口所在显示器的缩放比（逻辑像素 → 物理像素）。Per-Monitor V2 下每个窗口各自一份。
    pub scale: f64,
    /// 控制面板当前 Tab（原 panels.rs 的 static mut CURRENT_TAB）。
    pub tab: u32,
    /// 是否已向系统登记 TrackMouseEvent(TME_LEAVE)（用于清除移出窗口后的 hover 高亮）
    pub tracking_mouse: bool,
    /// 手动拖拽缩放状态（WS_POPUP 没有 WS_THICKFRAME，DefWindowProc 不会进入系统缩放循环）
    pub resizing: bool,
    /// 开始拖拽时鼠标的客户区坐标（窗口左上角不动，客户区坐标差即位移，无需每帧 GetCursorPos）
    pub resize_start_cursor: POINT,
    pub resize_start_size: (i32, i32),
    /// 上一次已应用的窗口尺寸，用于跳过尺寸未变化的重复重绘
    pub resize_last_size: (i32, i32),
    /// 上次应用缩放时刻（QPC），用于把高刷鼠标的输入合并到目标帧率
    pub resize_qpc: i64,
}

impl WindowCtx {
    pub fn new(kind: WindowKind, title: &str, show_title: bool) -> Self {
        WindowCtx {
            kind, ui: Ui::new(), title: title.to_string(), show_title,
            bg: c::BG, min_w: 0, min_h: 0, resizable: false, hide_on_deactivate: false,
            win_style: WS_POPUP, max_w: 0, max_h: 0, drag_tick: 0,
            scale: app::app().scale,
            tab: 0,
            tracking_mouse: false,
            resizing: false,
            resize_start_cursor: POINT::default(),
            resize_start_size: (0, 0),
            resize_last_size: (0, 0),
            resize_qpc: 0,
        }
    }
    pub fn px(&self, v: i32) -> i32 { s_at(v, self.scale) }
    pub fn title_rect(&self, w: i32, _h: i32) -> Option<RECT> {
        if !self.show_title { None } else { Some(RECT::new(1, 1, w - 1, 1 + self.px(30))) }
    }
}

/// 逻辑像素 → 物理像素（对应 XAML 的 DIP）。
pub fn s_at(v: i32, scale: f64) -> i32 { (v as f64 * scale).round() as i32 }
/// 以启动时主屏的缩放比换算（用于应用级图标等不属于某个窗口的尺寸）。
pub fn s(v: i32) -> i32 { s_at(v, app::app().scale) }

pub const CLASS_PREFIX: &str = "ProperDimRust";
/// 隐藏的控制器窗口类名；第二个实例用它 FindWindow 找到已有实例并唤起面板。
pub const CONTROLLER_CLASS: &str = "ProperDimRustController";

pub fn register_class(name: &str) -> Vec<u16> {
    let cls = wide(name);
    unsafe {
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.lpfnWndProc = Some(wnd_proc);
        wc.hInstance = app::app().instance;
        wc.hIcon = app::app().icon;
        wc.hCursor = LoadCursorW(NULL as HINSTANCE, IDC_ARROW);
        wc.hbrBackground = 0;
        wc.lpszClassName = cls.as_ptr();
        RegisterClassW(&wc);
    }
    cls
}

pub fn create_window(
    cls: &[u16], title: &str, x: i32, y: i32, w: i32, h: i32,
    ex_style: u32, ctx: WindowCtx, visible: bool,
) -> HWND {
    let t = wide(title);
    let a = app::app();
    let style = ctx.win_style | if visible { WS_VISIBLE } else { 0 };
    let boxed = Box::into_raw(Box::new(ctx));
    let hwnd = unsafe {
        CreateWindowExW(
            ex_style, cls.as_ptr(), t.as_ptr(), style,
            x, y, w, h, NULL, NULL, a.instance, boxed as *const c_void,
        )
    };
    if hwnd == NULL { unsafe { drop(Box::from_raw(boxed)); } return NULL; }
    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, boxed as isize);
        let icon = app::app().icon;
        if icon != NULL {
            SendMessageW(hwnd, WM_SETICON, ICON_BIG, icon as isize);
            SendMessageW(hwnd, WM_SETICON, ICON_SMALL, icon as isize);
        }
        // 窗口可能被直接创建在另一块缩放比不同的显示器上（例如上次保存的面板位置）：
        // 按窗口实际所在显示器的 DPI 重新换算物理尺寸，避免初始就偏大/偏小。
        let ctx_ref = &mut *boxed;
        let old_scale = ctx_ref.scale;
        let dpi = GetDpiForWindow(hwnd);
        if dpi > 0 {
            let new_scale = dpi as f64 / 96.0;
            if (new_scale - old_scale).abs() > 1e-9 {
                ctx_ref.scale = new_scale;
                if w > 0 && h > 0 && old_scale > 0.0 {
                    let nw = (w as f64 / old_scale * new_scale).round() as i32;
                    let nh = (h as f64 / old_scale * new_scale).round() as i32;
                    SetWindowPos(hwnd, NULL, 0, 0, nw, nh, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
                }
            }
        }
        let mut cr = RECT::default();
        GetClientRect(hwnd, &mut cr);
        theme::apply_round_region(hwnd, cr.width(), cr.height(), ctx_ref.px(8));
        app::app().extra.apply_window_attributes(hwnd);
        relayout(ctx_ref, cr.width(), cr.height());
    }
    hwnd
}

/// SAFETY: `hwnd` 必须是本进程创建的窗口；非本模块创建的窗口返回 0（由调用方按空指针处理）。
pub fn get_ctx(hwnd: HWND) -> *mut WindowCtx {
    unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut WindowCtx }
}

/// 缩放拖拽的目标帧间隔：约 330Hz 上限，留足余量保证 180fps 以上（实际帧率受鼠标回报率/绘制耗时限制）。
const RESIZE_FRAME_MS: f64 = 3.0;

/// 可缩放窗口允许拉到的最大逻辑尺寸：足够大（4K 级），同时避免极端病态值。
pub const MAX_WINDOW_W: i32 = 4096;
pub const MAX_WINDOW_H: i32 = 4096;

/// 根据鼠标位移计算新的窗口尺寸：宽、高各自独立变化（自由缩放），
/// 仅受各窗口自己的最小/最大尺寸限制。
fn resized_size(start: (i32, i32), min: (i32, i32), max: (i32, i32), dx: i32, dy: i32) -> (i32, i32) {
    let mut nw = start.0 + dx;
    let mut nh = start.1 + dy;
    if min.0 > 0 { nw = nw.max(min.0); }
    if min.1 > 0 { nh = nh.max(min.1); }
    if max.0 > 0 { nw = nw.min(max.0); }
    if max.1 > 0 { nh = nh.min(max.1); }
    (nw.max(1), nh.max(1))
}

/// 开始手动拖拽缩放：记录按下时的光标位置（转为客户区坐标，窗口左上角固定不动）
/// 与窗口物理尺寸，并捕获鼠标。
fn begin_resize(ctx: &mut WindowCtx, hwnd: HWND, cursor_screen: POINT) {
    let mut wr = RECT::default();
    unsafe { GetWindowRect(hwnd, &mut wr); }
    let mut pt = cursor_screen;
    unsafe { ScreenToClient(hwnd, &mut pt); }
    ctx.resizing = true;
    ctx.resize_start_cursor = pt;
    ctx.resize_start_size = (wr.width(), wr.height());
    ctx.resize_last_size = ctx.resize_start_size;
    ctx.resize_qpc = 0;
    // 先移除圆角窗口区域：否则窗口变大时，超出旧尺寸的部分会被旧的窗口区域裁掉，
    // 表现为新拉出来的区域透明/不显示。松手后再按最终尺寸重建圆角区域。
    unsafe { SetWindowRgn(hwnd, NULL, TRUE); }
    unsafe { SetCapture(hwnd); }
}

/// 把当前鼠标位移（客户区坐标差）应用到窗口尺寸（宽高独立、受 min/max 限制），
/// 并同步完成整帧重绘。尺寸没有变化（例如顶到最小/最大边界）时直接跳过，避免无效重绘。
/// 关键：SetWindowPos 用 SWP_NOCOPYBITS 不保留旧画面，随后 Invalidate + UpdateWindow
/// 同步画完新一帧再返回消息循环——否则快速拖动时 WM_PAINT 会被鼠标消息饿死，
/// 窗口表面停留在被拉伸的旧画面上，看起来就是严重撕裂/拖影。
fn apply_resize(ctx: &mut WindowCtx, hwnd: HWND, x: i32, y: i32) {
    let dx = x - ctx.resize_start_cursor.x;
    let dy = y - ctx.resize_start_cursor.y;
    let (nw, nh) = resized_size(
        ctx.resize_start_size,
        (ctx.px(ctx.min_w), ctx.px(ctx.min_h)),
        (ctx.px(ctx.max_w), ctx.px(ctx.max_h)),
        dx, dy);
    if (nw, nh) == ctx.resize_last_size {
        ctx.resize_qpc = qpc_now();
        return;
    }
    unsafe {
        SetWindowPos(hwnd, NULL, 0, 0, nw, nh,
            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOCOPYBITS);
        InvalidateRect(hwnd, std::ptr::null(), FALSE);
        UpdateWindow(hwnd);
    }
    ctx.resize_last_size = (nw, nh);
    ctx.resize_qpc = qpc_now();
}

/// 根据控件类型决定悬停光标：可点击控件显示手型（IDC_HAND），拉伸角显示斜向双箭头。
fn widget_cursor(kind: &Kind, tag: &str) -> *const u16 {
    match kind {
        Kind::Button(_) | Kind::RedButton(_) | Kind::CloseButton(_) | Kind::CheckBox(..)
        | Kind::DayBox(..) | Kind::Radio(..) | Kind::Tab(..) | Kind::Link(..)
        | Kind::TextBox(_) | Kind::Combo(_) | Kind::PreviewButton
        | Kind::Slider { .. } | Kind::ComboItem(..) => IDC_HAND,
        // 日程列表行是 Label，但单击选中、双击/回车编辑，也算可点击区域
        Kind::Label(..) if tag.starts_with("row") => IDC_HAND,
        Kind::ResizeGrip => IDC_SIZENWSE,
        _ => IDC_ARROW,
    }
}

pub fn refresh(hwnd: HWND) {
    unsafe { InvalidateRect(hwnd, std::ptr::null(), FALSE); }
}

/// 统一窗口过程：所有窗口共用，按 kind 把事件交给对应模块。
///
/// SAFETY: 所有消息都来自系统；`lparam` 中声明的指针类型只在对应消息语义下解引用
/// （如 WM_DPICHANGED 的 RECT*、WM_GETMINMAXINFO 的 MINMAXINFO*）。
/// `get_ctx` 指向的 WindowCtx 在 create_window 里堆分配，窗口销毁时在 WM_NCDESTROY 释放，
/// 消息只在该窗口存活期间派发到这里。
pub unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: UINT, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
    let p = get_ctx(hwnd);
    if p.is_null() { return DefWindowProcW(hwnd, msg, wparam, lparam); }

    // 应用级消息：无论哪个窗口收到都路由到 app
    match msg {
        WM_APP_TRAY => { app::handle_tray_msg(lparam); return 0; }
        WM_APP_SHOW => { app::show_control_panel(); return 0; }
        WM_HOTKEY => { app::on_hotkey(wparam as i32); return 0; }
        WM_TIMER => { app::handle_timer(wparam); return 0; }
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE => { app::debounce_refresh(); return 0; }
        WM_WTSSESSION_CHANGE => { app::handle_session_change(wparam); return 0; }
        WM_POWERBROADCAST => { app::handle_power(wparam); return 0; }
        WM_QUERYENDSESSION => { return 1; }
        WM_ENDSESSION => { app::handle_end_session(wparam); return 0; }
        _ => {}
    }

    let ctx = &mut *p;
    match msg {
        WM_ERASEBKGND => return 1,
        WM_SETCURSOR => {
            if ctx.resizing {
                SetCursor(LoadCursorW(NULL as HINSTANCE, IDC_SIZENWSE));
                return 1;
            }
            // 鼠标悬停在可点击控件上时显示手型，让控件看起来/感觉上能点；
            // 窗口右下角拉伸区显示斜向双箭头。
            let hit = loword(lparam as usize);
            let cur = if hit == HTCLIENT as i32 {
                let mut pt = POINT::default();
                GetCursorPos(&mut pt);
                ScreenToClient(hwnd, &mut pt);
                match ctx.ui.hit(pt.x, pt.y) {
                    Some(i) => {
                        let w = &ctx.ui.widgets[i];
                        widget_cursor(&w.kind, &w.tag)
                    }
                    None => IDC_ARROW,
                }
            } else if hit == HTBOTTOMRIGHT as i32 {
                IDC_SIZENWSE
            } else {
                IDC_ARROW
            };
            SetCursor(LoadCursorW(NULL as HINSTANCE, cur));
            return 1;
        }
        WM_MOUSELEAVE => {
            // 鼠标移出窗口：清掉 hover 高亮，避免按钮一直保持高亮
            ctx.tracking_mouse = false;
            ctx.ui.hover = None;
            for w in &mut ctx.ui.widgets { w.hover = false; }
            InvalidateRect(hwnd, std::ptr::null(), FALSE);
            return 0;
        }
        WM_CAPTURECHANGED => {
            // 捕获被系统收走（例如 Alt+Tab 切走）时结束拖拽缩放，避免状态卡住
            if ctx.resizing {
                ctx.resizing = false;
                ctx.resize_qpc = 0;
                let mut cr = RECT::default();
                GetClientRect(hwnd, &mut cr);
                theme::apply_round_region(hwnd, cr.width(), cr.height(), ctx.px(8));
                InvalidateRect(hwnd, std::ptr::null(), FALSE);
                UpdateWindow(hwnd);
                app::trigger_save();
            }
            return 0;
        }
        WM_PAINT => {
            let mut cr = RECT::default();
            GetClientRect(hwnd, &mut cr);
            let tr = ctx.title_rect(cr.width(), cr.height());
            let title = tr.as_ref().map(|_| (tr.unwrap(), ctx.title.as_str()));
            paint_window(hwnd, &ctx.ui, ctx.bg, title,
                app::app().icon, app::app().icon_large, ctx.scale);
            return 0;
        }
        WM_DPICHANGED => {
            // Per-Monitor V2：窗口被拖到另一块缩放比不同的显示器（或用户改了缩放）时，
            // wParam 低字是新 DPI，lParam 是系统建议的新位置与尺寸（保持逻辑尺寸不变）。
            let dpi = (wparam & 0xFFFF) as u32;
            if dpi > 0 { ctx.scale = dpi as f64 / 96.0; }
            if lparam != 0 {
                let r = *(lparam as *const RECT);
                SetWindowPos(hwnd, NULL, r.left, r.top, r.width(), r.height(),
                    SWP_NOZORDER | SWP_NOACTIVATE);
            }
            let mut cr = RECT::default();
            GetClientRect(hwnd, &mut cr);
            theme::apply_round_region(hwnd, cr.width(), cr.height(), ctx.px(8));
            relayout(ctx, cr.width(), cr.height());
            InvalidateRect(hwnd, std::ptr::null(), TRUE);
            return 0;
        }
        WM_NCHITTEST => {
            let x = lparam_x(lparam); let y = lparam_y(lparam);
            let mut r = RECT::default(); GetWindowRect(hwnd, &mut r);
            let px = x - r.left; let py = y - r.top;
            if ctx.show_title && py < ctx.px(30) && px < r.width() - ctx.px(70) { return HTCAPTION; }
            if ctx.resizable && px > r.width() - ctx.px(16) && py > r.height() - ctx.px(16) { return HTBOTTOMRIGHT; }
            return HTCLIENT;
        }
        WM_NCLBUTTONDOWN => {
            // WS_POPUP（无 WS_THICKFRAME）下 DefWindowProc 不会进入系统缩放循环，
            // 右下角拉伸由这里手动接管：记录起点并捕获鼠标，交给 WM_MOUSEMOVE 调整尺寸。
            if ctx.resizable && (wparam as i32) == HTBOTTOMRIGHT as i32 {
                let pt = POINT { x: lparam_x(lparam), y: lparam_y(lparam) };
                begin_resize(ctx, hwnd, pt);
                return 0;
            }
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        WM_LBUTTONDOWN => {
            let x = lparam_x(lparam); let y = lparam_y(lparam);
            let mut cr = RECT::default(); GetClientRect(hwnd, &mut cr);
            // 下拉列表打开时：点击列表外仅关闭下拉（不触发底层控件/拖动），点击列表内走正常控件流程
            if ctx.kind == WindowKind::ScheduleDialog
                && app::app().scratch.combo_open.is_some() {
                let inside = ctx.ui.hit(x, y)
                    .map(|i| dialogs::combo_widget_id(ctx.ui.widgets[i].id))
                    .unwrap_or(false);
                if !inside {
                    app::app().scratch.combo_open = None;
                    relayout(ctx, cr.width(), cr.height());
                    InvalidateRect(hwnd, std::ptr::null(), FALSE);
                    return 0;
                }
            }
            if ctx.show_title && y < ctx.px(30) && x < cr.width() - ctx.px(70) {
                ReleaseCapture();
                SendMessageW(hwnd, 0x00A1 /* WM_NCLBUTTONDOWN */, HTCAPTION as WPARAM, 0);
                return 0;
            }
            if ctx.resizable && x > cr.width() - ctx.px(16) && y > cr.height() - ctx.px(16) {
                let mut pt = POINT::default();
                GetCursorPos(&mut pt);
                begin_resize(ctx, hwnd, pt);
                return 0;
            }
            let prev_focus = ctx.ui.focus;
            let ev = ctx.ui.mouse_down(x, y);
            if prev_focus != ctx.ui.focus {
                // 焦点变化（例如进入/离开热键输入框）要立即刷新录入提示与焦点外观
                InvalidateRect(hwnd, std::ptr::null(), FALSE);
            }
            if ctx.ui.capture.is_some() { SetCapture(hwnd); }
            dispatch(ctx, ev, hwnd);
            return 0;
        }
        WM_LBUTTONUP => {
            let x = lparam_x(lparam); let y = lparam_y(lparam);
            if ctx.resizing {
                // 补一次最终位置（可能被帧率节流丢掉最后一帧），并同步画完整帧
                apply_resize(ctx, hwnd, x, y);
                ctx.resizing = false;
                ctx.resize_qpc = 0;
                // 拖拽期间跳过的圆角区域与配置保存，在结束时补做一次
                let mut cr = RECT::default();
                GetClientRect(hwnd, &mut cr);
                theme::apply_round_region(hwnd, cr.width(), cr.height(), ctx.px(8));
                // 重新套上圆角区域后同步画一次最终帧（四个圆角恢复透明裁剪）
                InvalidateRect(hwnd, std::ptr::null(), FALSE);
                UpdateWindow(hwnd);
                app::trigger_save();
                ReleaseCapture();
                return 0;
            }
            let x = lparam_x(lparam); let y = lparam_y(lparam);
            let had_pressed = ctx.ui.pressed.is_some();
            let was_slider = ctx.ui.capture.is_some();
            // 节流期间可能丢掉了最后一个位置：补算并真正应用，保证停在鼠标实际位置
            if was_slider {
                if let Event::Value(id, v) = ctx.ui.mouse_move(x, y) {
                    dispatch(ctx, Event::Value(id, v), hwnd);
                }
            }
            let ev = ctx.ui.mouse_up(x, y);
            if ctx.ui.capture.is_none() { ReleaseCapture(); }
            if app::app().preview_active { app::stop_preview(); }
            // 拖动结束：补一次托盘 ToolTip（拖动期间为了流畅性是不刷的）
            if was_slider { app::set_tooltip_brightness(); }
            // 按下态被清掉但没触发 Click（例如移出按钮后松手）也要擦掉高亮
            if ev == Event::None && had_pressed {
                InvalidateRect(hwnd, std::ptr::null(), FALSE);
            }
            dispatch(ctx, ev, hwnd);
            return 0;
        }
        WM_LBUTTONDBLCLK => {
            let x = lparam_x(lparam); let y = lparam_y(lparam);
            if let Some(i) = ctx.ui.hit(x, y) {
                let id = ctx.ui.widgets[i].id;
                dispatch(ctx, Event::DoubleClick(id), hwnd);
            }
            return 0;
        }
        WM_MOUSEMOVE => {
            let x = lparam_x(lparam); let y = lparam_y(lparam);
            // 拖拽右下角缩放中：按 QPC 节流到目标帧率（约 330Hz 上限，保证 180fps 以上），
// 每个应用帧都同步重绘（避免撕裂/拖影）；尺寸未变时跳过重绘。
            if ctx.resizing {
                if ctx.resize_qpc != 0 && qpc_ms(qpc_now() - ctx.resize_qpc) < RESIZE_FRAME_MS {
                    return 0;
                }
                apply_resize(ctx, hwnd, x, y);
                return 0;
            }
            // 登记「鼠标离开窗口」通知，用于清除 hover 高亮
            if !ctx.tracking_mouse {
                let mut tme = TRACKMOUSEEVENT {
                    cb_size: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dw_flags: TME_LEAVE, hwnd_track: hwnd, dw_hover_time: 0,
                };
                TrackMouseEvent(&mut tme);
                ctx.tracking_mouse = true;
            }
            // 拖动滑块时按 ~100Hz 合并输入：否则 1000Hz 鼠标每秒上千条 WM_MOUSEMOVE
            // 会把队列占满，低优先级的 WM_PAINT 拿不到执行机会 → 拖影/一顿一顿。
            if ctx.ui.capture.is_some() {
                let now = app::now_ms();
                if now.saturating_sub(ctx.drag_tick) < 10 { return 0; }
                ctx.drag_tick = now;
            }
            // 对应 PreviewButton_MouseLeave：按住预览按钮移出时恢复；
            // 拖动滑块时的预览（capture 为滑块）不能被这里误停，否则每帧「恢复→预览」来回跳会闪屏。
            if app::app().preview_active && ctx.ui.capture.is_none() {
                let over = ctx.ui.widgets.iter().any(|ww| ww.tag == "preview" && ww.rect.contains(x, y));
                if !over { app::stop_preview(); }
            }
            let prev_hover = ctx.ui.hover;
            let prev_capture = ctx.ui.capture;
            let ev = ctx.ui.mouse_move(x, y);
            // 高刷新率鼠标每秒可发上千次移动事件，状态没变化时不要整窗重绘
            if ev != Event::None || prev_hover != ctx.ui.hover || prev_capture != ctx.ui.capture {
                InvalidateRect(hwnd, std::ptr::null(), FALSE);
            }
            dispatch(ctx, ev, hwnd);
            return 0;
        }
        WM_MOUSEWHEEL => {
            let x = lparam_x(lparam); let y = lparam_y(lparam);
            let mut pt = POINT { x, y };
            ScreenToClient(hwnd, &mut pt);
            let delta = ((wparam >> 16) & 0xFFFF) as u16 as i16 as i32;
            let ev = ctx.ui.wheel(pt.x, pt.y, delta);
            // 列表/Tab 空白区域也要能滚动（对应 ScheduleList_PreviewMouseWheel / TabsArea_MouseWheel）
            let ev = if ev == Event::None { Event::Wheel(0, delta) } else { ev };
            dispatch(ctx, ev, hwnd);
            return 0;
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let vk = wparam as i32;
            // 正在录入热键时优先处理：Esc 清空该热键（不再把窗口最小化/隐藏），其余按键录制组合键
            if let Some(id) = ctx.ui.focus {
                let is_hotkey = ctx.ui.get(id).map(|w| w.tag.as_str()) == Some("hotkey");
                if is_hotkey {
                    if msg == WM_KEYDOWN && vk == VK_ESCAPE {
                        panels::clear_hotkey(ctx, id);
                        ctx.ui.focus = None;
                        ctx.ui.focus_visible = false;
                        InvalidateRect(hwnd, std::ptr::null(), FALSE);
                    } else {
                        panels::record_hotkey(ctx, id, wparam as u32, lparam);
                    }
                    return 0;
                }
            }
            // 下拉列表打开时 Esc 先关闭下拉，不关闭整个日程对话框
            if ctx.kind == WindowKind::ScheduleDialog
                && app::app().scratch.combo_open.is_some()
                && msg == WM_KEYDOWN && vk == VK_ESCAPE {
                app::app().scratch.combo_open = None;
                let mut cr = RECT::default();
                GetClientRect(hwnd, &mut cr);
                relayout(ctx, cr.width(), cr.height());
                InvalidateRect(hwnd, std::ptr::null(), FALSE);
                return 0;
            }
            if msg == WM_KEYDOWN && vk == VK_ESCAPE {
                match ctx.kind {
                    WindowKind::Controller => {}
                    // 对应 ControlPanel 的 PreviewKeyDown：Esc 走 HandleClosure（受 CloseToTray 影响）
                    WindowKind::ControlPanel => app::hide_control_panel(true),
                    WindowKind::Warning => {
                        // 对应 WarningMessage：Esc = 回答 "No"
                        app::app().warning_result = Some(false);
                        app::end_modal();
                        ShowWindow(hwnd, SW_HIDE);
                    }
                    _ => {
                        app::end_modal();
                        ShowWindow(hwnd, SW_HIDE);
                    }
                }
                return 0;
            }
            // 对应 HotkeyTextBox_PreviewKeyDown：录制组合键（已在上面热键焦点分支处理；此处保留给非热键焦点场景）
            if let Some(id) = ctx.ui.focus {
                let is_hotkey = ctx.ui.get(id).map(|w| w.tag.as_str()) == Some("hotkey");
                if is_hotkey {
                    panels::record_hotkey(ctx, id, wparam as u32, lparam);
                    return 0;
                }
            }
            // 对应 WPF 的 Tab 焦点遍历
            if msg == WM_KEYDOWN && vk == VK_TAB {
                let back = GetAsyncKeyState(VK_SHIFT) != 0;
                ctx.ui.focus_next(back);
                // 焦点框是画出来的，切换焦点后必须重绘
                InvalidateRect(hwnd, std::ptr::null(), FALSE);
                return 0;
            }
            // 对应 App.xaml.cs 的 RegisterClassHandler：CheckBox(Enter) / Hyperlink(Enter+Space)
            if vk == VK_RETURN || vk == VK_SPACE {
                if let Some(id) = ctx.ui.focus {
                    if let Some(k) = ctx.ui.get(id).map(|w| w.kind.clone()) {
                        match k {
                            Kind::CheckBox(_, b) | Kind::DayBox(_, b) => {
                                ctx.ui.set_checked(id, !b);
                                dispatch(ctx, Event::Check(id, !b), hwnd);
                            }
                            Kind::TextBox(_) | Kind::Combo(_) => {}
                            // 日程行是 Label，但上游 Enter/Space 是「编辑选中项」而非点击
                            Kind::Label(..) if ctx.ui.get(id).map(|w| w.tag.starts_with("row")).unwrap_or(false) => {
                                dispatch(ctx, Event::Key(0, vk), hwnd);
                            }
                            _ => { dispatch(ctx, Event::Click(id), hwnd); }
                        }
                        return 0;
                    }
                }
                // 无焦点时退化为鼠标悬停控件（保持可用性）
                if let Some(id) = ctx.ui.hover {
                    if let Some(k) = ctx.ui.get(id).map(|w| w.kind.clone()) {
                        match k {
                            Kind::CheckBox(_, b) | Kind::DayBox(_, b) => {
                                dispatch(ctx, Event::Check(id, !b), hwnd); return 0;
                            }
                            Kind::Link(..) => { dispatch(ctx, Event::Click(id), hwnd); return 0; }
                            _ => {}
                        }
                    }
                }
            }
            dispatch(ctx, Event::Key(0, vk), hwnd);
            return 0;
        }
        WM_KEYUP => {
            if app::app().preview_active { app::stop_preview(); }
            return 0;
        }
        WM_CHAR => {
            if let Some(id) = ctx.ui.focus {
                if ctx.ui.get(id).map(|w| w.tag.as_str()) == Some("hotkey") { return 0; }
                let ch = char::from_u32(wparam as u32).unwrap_or('\0');
                if ch == '\u{0008}' {
                    let old = match ctx.ui.get(id).map(|w| &w.kind) {
                        Some(Kind::TextBox(t)) | Some(Kind::Combo(t)) => t.clone(), _ => String::new(),
                    };
                    let mut n = old; n.pop(); ctx.ui.set_text(id, &n);
                } else if ch >= ' ' && ch != '\u{7f}' {
                    let old = match ctx.ui.get(id).map(|w| &w.kind) {
                        Some(Kind::TextBox(t)) | Some(Kind::Combo(t)) => t.clone(), _ => String::new(),
                    };
                    ctx.ui.set_text(id, &format!("{}{}", old, ch));
                }
                InvalidateRect(hwnd, std::ptr::null(), FALSE);
            }
            return 0;
        }
        WM_ACTIVATE => {
            if ctx.hide_on_deactivate && (wparam & 0xFFFF) == 0 {
                ShowWindow(hwnd, SW_HIDE);
                app::remove_mouse_hook();
                app::check_and_close_overflow();
                app::app().last_menu_close_tick = app::now_ms();
                app::set_tooltip_brightness();
            }
            // 主控制面板被重新激活（如点击任务栏图标）时，若还有模态对话框打开，
            // 把对话框带回前台，保证它始终压在主窗口上面且可操作。
            if ctx.kind == WindowKind::ControlPanel && (wparam & 0xFFFF) != 0
                && app::app().modal_depth > 0 {
                app::focus_modal_dialog();
            }
            return 0;
        }
        WM_GETMINMAXINFO => {
            let mm = &mut *(lparam as *mut MINMAXINFO);
            if ctx.min_w > 0 {
                mm.ptMinTrackSize.x = ctx.px(ctx.min_w);
                mm.ptMinTrackSize.y = ctx.px(ctx.min_h);
            }
            // 对应 ResizeThumb_DragDelta 的 min/maxWidth：用户拖拽不能超过 150%
            if ctx.max_w > 0 {
                mm.ptMaxTrackSize.x = ctx.px(ctx.max_w);
                mm.ptMaxTrackSize.y = ctx.px(ctx.max_h);
            }
            return 0;
        }
        WM_SIZE => {
            let w = loword(lparam as usize); let h = hiword(lparam as usize);
            // 拖拽缩放期间跳过圆角区域重建（SetWindowRgn 较重），结束时补一次
            if !ctx.resizing {
                theme::apply_round_region(hwnd, w, h, ctx.px(8));
            }
            // 最小化时 wParam=SIZE_MINIMIZED、w/h=0。若把 0 写进配置，
            // 下次启动会按 0 尺寸创建窗口，表现为“进程在、窗口看不见”。
            // 同理过滤其它 0 尺寸消息（窗口刚创建/销毁时也可能出现）。
            if wparam != SIZE_MINIMIZED && w > 0 && h > 0 {
                let sc = ctx.scale;
                let lw = (w as f64 / sc).round();
                let lh = (h as f64 / sc).round();
                let mut a = app::app();
                match ctx.kind {
                    WindowKind::ControlPanel => {
                        a.settings.control_panel_width = lw; a.settings.control_panel_height = lh;
                        if !ctx.resizing { app::trigger_save(); }
                    }
                    WindowKind::ScheduleDialog => {
                        a.settings.schedule_dialog_width = lw; a.settings.schedule_dialog_height = lh;
                        if !ctx.resizing { app::trigger_save(); }
                    }
                    WindowKind::MinDialog => {
                        a.settings.min_brightness_dialog_width = lw; a.settings.min_brightness_dialog_height = lh;
                        if !ctx.resizing { app::trigger_save(); }
                    }
                    WindowKind::InfoWindow => {
                        a.settings.app_info_window_width = lw; a.settings.app_info_window_height = lh;
                        if !ctx.resizing { app::trigger_save(); }
                    }
                    WindowKind::Warning => {
                        a.settings.warning_message_width = lw; a.settings.warning_message_height = lh;
                        if !ctx.resizing { app::trigger_save(); }
                    }
                    _ => {}
                }
            }
            relayout(ctx, w, h);
            // 尺寸变化后显式请求重绘（配合 SetWindowPos 的同步 UpdateWindow，避免残影/撕裂）
            InvalidateRect(hwnd, std::ptr::null(), FALSE);
            return 0;
        }
        WM_MOVE => {
            // 对应 Window_LocationChanged：持久化窗口位置。
            // 最小化时 Windows 会把窗口挪到 (-32000,-32000)，必须跳过，
            // 否则这个屏幕外坐标会被保存，下次启动位置校验失败、状态错乱。
            if ctx.kind == WindowKind::ControlPanel
                && IsIconic(hwnd) == 0 {
                let mut r = RECT::default();
                GetWindowRect(hwnd, &mut r);
                if r.left > -30_000 && r.top > -30_000 {
                    let mut a = app::app();
                    a.settings.control_panel_left = r.left as f64;
                    a.settings.control_panel_top = r.top as f64;
                    app::trigger_save();
                }
            }
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        WM_CLOSE => {
            if ctx.kind == WindowKind::ControlPanel { app::hide_control_panel(true); }
            else {
                if matches!(ctx.kind, WindowKind::ScheduleDialog | WindowKind::MinDialog
                    | WindowKind::InfoWindow | WindowKind::Warning) { app::end_modal(); }
                ShowWindow(hwnd, SW_HIDE);
            }
            return 0;
        }
        WM_NCDESTROY => {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            drop(Box::from_raw(p));
            return 0;
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
    }
}

fn relayout(ctx: &mut WindowCtx, pw: i32, ph: i32) {
    let sc = ctx.scale;
    let w = (pw as f64 / sc).round() as i32;
    let h = (ph as f64 / sc).round() as i32;
    match ctx.kind {
        WindowKind::ControlPanel => panels::layout_control_panel(ctx, w, h),
        WindowKind::TrayMenu => panels::layout_tray_menu(ctx, w, h),
        WindowKind::ScheduleDialog => dialogs::layout_schedule(ctx, w, h),
        WindowKind::MinDialog => dialogs::layout_min(ctx, w, h),
        WindowKind::InfoWindow => dialogs::layout_info(ctx, w, h),
        WindowKind::Warning => dialogs::layout_warning(ctx, w, h),
        WindowKind::Controller => {}
    }
}

/// 供各窗口在切换 Tab / 数据变化后重建控件树。
pub fn relayout_public(ctx: &mut WindowCtx, w: i32, h: i32) { relayout(ctx, w, h); }

fn dispatch(ctx: &mut WindowCtx, ev: Event, hwnd: HWND) {
    if ev == Event::None { return; }
    match ctx.kind {
        WindowKind::ControlPanel => panels::on_control_panel(ctx, ev, hwnd),
        WindowKind::TrayMenu => panels::on_tray_menu(ctx, ev, hwnd),
        WindowKind::ScheduleDialog => dialogs::on_schedule(ctx, ev, hwnd),
        WindowKind::MinDialog => dialogs::on_min(ctx, ev, hwnd),
        WindowKind::InfoWindow => dialogs::on_info(ctx, ev, hwnd),
        WindowKind::Warning => dialogs::on_warning(ctx, ev, hwnd),
        WindowKind::Controller => {}
    }
    unsafe { InvalidateRect(hwnd, std::ptr::null(), FALSE); }
}

pub fn hide(hwnd: HWND) { if hwnd != NULL { unsafe { ShowWindow(hwnd, SW_HIDE); } } }
pub fn show(hwnd: HWND) { if hwnd != NULL { unsafe { ShowWindow(hwnd, SW_SHOW); SetForegroundWindow(hwnd); } } }

/// 便捷构造控件（坐标按窗口所在显示器的 scale 换算成物理像素）
pub fn mk(ctx: &WindowCtx, id: u32, x: i32, y: i32, cw: i32, ch: i32, kind: Kind) -> Widget {
    let sc = ctx.scale;
    let rect = RECT::new(s_at(x, sc), s_at(y, sc), s_at(x + cw, sc), s_at(y + ch, sc));
    let mut w = Widget::new(id, rect, kind);
    // 复选框/日程勾选框只有左侧方框本身可点击/悬停，右侧文字区域不再响应
    if matches!(w.kind, Kind::CheckBox(..) | Kind::DayBox(..)) {
        let bs = s_at(16, sc);
        let top = rect.top + (rect.height() - bs) / 2;
        w.hit_rect = Some(RECT::new(rect.left, top, rect.left + bs, top + bs));
    }
    w
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resize_is_free_and_clamped() {
        // 宽高各自独立变化：只拖右边只变宽，只拖下边只变高
        assert_eq!(resized_size((350, 200), (350, 200), (4096, 4096), 70, 0), (420, 200));
        assert_eq!(resized_size((350, 200), (350, 200), (4096, 4096), 0, 60), (350, 260));
        assert_eq!(resized_size((350, 200), (350, 200), (4096, 4096), 70, 40), (420, 240));
        // 往左上拖超出下限：各自夹在最小尺寸
        assert_eq!(resized_size((350, 200), (350, 200), (4096, 4096), -100, -50), (350, 200));
        // 可以拉得很大（上限 4096 逻辑像素），超出上限时夹住
        assert_eq!(resized_size((350, 200), (350, 200), (4096, 4096), 1200, 800), (1550, 1000));
        assert_eq!(resized_size((350, 200), (350, 200), (4096, 4096), 10000, 10000), (4096, 4096));
    }

    #[test]
    fn clickable_widgets_use_hand_cursor() {
        // 按钮 / 链接 / 复选框 / 单选 / Tab / 输入框 / 下拉框 / 滑块 / 预览按钮 → 手型
        for kind in [
            Kind::Button("OK".into()), Kind::RedButton("Clear".into()),
            Kind::CloseButton("✕".into()), Kind::CheckBox("x".into(), false),
            Kind::DayBox("一".into(), true), Kind::Radio("中文".into(), true),
            Kind::Tab("控制".into(), true), Kind::Link("关于".into(), 0),
            Kind::TextBox(String::new()), Kind::Combo(String::new()),
            Kind::PreviewButton, Kind::Slider { min: 0.0, max: 1.0, value: 0.5, vertical: false },
        ] {
            assert_eq!(widget_cursor(&kind, ""), IDC_HAND, "kind={:?}", kind);
        }
        // 日程列表行标签（tag 以 row 开头）可点击；普通标签保持箭头
        assert_eq!(widget_cursor(&Kind::Label("07:30".into(), 11, 0), "row3"), IDC_HAND);
        assert_eq!(widget_cursor(&Kind::Label("亮度：".into(), 14, 0), ""), IDC_ARROW);
        // 拉伸角 → 斜向双箭头；图标/分隔线保持箭头
        assert_eq!(widget_cursor(&Kind::ResizeGrip, ""), IDC_SIZENWSE);
        assert_eq!(widget_cursor(&Kind::IconBox, ""), IDC_ARROW);
        assert_eq!(widget_cursor(&Kind::Separator, ""), IDC_ARROW);
    }
}
