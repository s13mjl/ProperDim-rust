//! 对应原项目的 `App.xaml` 全局样式 + 各 XAML 中的 ControlTemplate / Style。
//! 用 GDI owner-draw 复刻暗色主题、圆角窗口、自定义滑块、复选框、Tab、按钮与超链接。

use crate::native::*;
use std::collections::HashMap;

pub mod c {
    use crate::native::{rgb, COLORREF};
    pub const BG: COLORREF = rgb(0x2D, 0x2D, 0x2D);
    pub const INFO_BG: COLORREF = rgb(0x25, 0x25, 0x25);
    pub const TITLE_BG: COLORREF = rgb(0x1E, 0x1E, 0x1E);
    pub const PANEL: COLORREF = rgb(0x3E, 0x3E, 0x42);
    pub const BORDER: COLORREF = rgb(0x3F, 0x3F, 0x46);
    pub const TRACK: COLORREF = rgb(0x3E, 0x3E, 0x42);
    pub const WHITE: COLORREF = rgb(0xFF, 0xFF, 0xFF);
    pub const TITLE_TEXT: COLORREF = rgb(0xAA, 0xAA, 0xAA);
    pub const MUTED: COLORREF = rgb(0x90, 0x90, 0x90);
    pub const DIM: COLORREF = rgb(0x80, 0x80, 0x80);
    pub const LIGHT: COLORREF = rgb(0xD3, 0xD3, 0xD3);
    pub const LINK: COLORREF = rgb(0x00, 0x7A, 0xCC);
    pub const LINK_HOVER: COLORREF = rgb(0x33, 0x99, 0xFF);
    pub const RED: COLORREF = rgb(0x99, 0x33, 0x33);
    pub const RED_HOVER: COLORREF = rgb(0xB0, 0x3F, 0x3F);
    pub const PREVIEW_BLUE: COLORREF = rgb(0x57, 0x77, 0xA3);
    pub const HOVER: COLORREF = rgb(0x50, 0x50, 0x55);
    /// 悬停时的边框高亮色（按钮 / 复选框 / 输入框 / 滑块等统一用这一套「触感」）
    pub const HOVER_BORDER: COLORREF = rgb(0x7A, 0xA7, 0xD1);
    /// 悬停时未选中控件（单选、Tab）的底色
    pub const HOVER_BG: COLORREF = rgb(0x3B, 0x3B, 0x42);
    /// 对应 XAML 滑块 Thumb：`Ellipse Fill="#B8B8B8" Stroke="#7E7E7E" StrokeThickness="2"`。
    pub const THUMB: COLORREF = rgb(0xB8, 0xB8, 0xB8);
    pub const THUMB_STROKE: COLORREF = rgb(0x7E, 0x7E, 0x7E);
}

// ---------------------------------------------------------------------------
// 绘制工具
// ---------------------------------------------------------------------------

/// GDI 对象缓存。
///
/// 原来是「每次 WM_PAINT 新建 Painter → 重建 3 个字体 + 每控件一个画刷/画笔 + 新建后备位图」，
/// 亮度动画 60fps 时每秒上千次 GDI 对象创建/销毁，是拖动与动画卡顿的主因。
/// 这里把字体/画刷/画笔/后备缓冲全部按窗口线程缓存，尺寸变化时才重建。
struct GdiCache {
    /// 键为 (像素高度, 字重, 是否中文)：运行时切换语言后字体也要跟着换
    fonts: HashMap<(i32, i32, bool), HFONT>,
    brushes: HashMap<u32, HBRUSH>,
    pens: HashMap<(u32, i32), HPEN>,
    dash_pens: HashMap<u32, HPEN>,
    back: Option<(HDC, HBITMAP, isize, i32, i32)>,
}
thread_local! {
    static CACHE: std::cell::RefCell<GdiCache> = std::cell::RefCell::new(GdiCache {
        fonts: HashMap::new(), brushes: HashMap::new(), pens: HashMap::new(),
        dash_pens: HashMap::new(), back: None,
    });
}

fn cached_font(px: i32, weight: i32) -> HFONT {
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        let key = (px, weight, crate::i18n::is_zh());
        if let Some(&f) = c.fonts.get(&key) { return f; }
        // 中文界面用「微软雅黑 UI」：Segoe UI 没有中文字形，会走字体链接，中文发虚
        let face = wide(crate::i18n::L.font_face);
        let h = unsafe {
            CreateFontW(-px.max(1), 0, 0, 0, weight, 0, 0, 0, DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY,
                DEFAULT_PITCH | (FF_DONTCARE << 4), face.as_ptr())
        };
        c.fonts.insert(key, h);
        h
    })
}

fn cached_brush(color: COLORREF) -> HBRUSH {
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        let key = color as u32;
        if let Some(&b) = c.brushes.get(&key) { return b; }
        let b = unsafe { CreateSolidBrush(color) };
        c.brushes.insert(key, b);
        b
    })
}

/// 虚线画笔（`GrayFocusVisual` 用 PS_DOT）。
fn cached_dash_pen(color: COLORREF) -> HPEN {
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        let key = color as u32;
        if let Some(&p) = c.dash_pens.get(&key) { return p; }
        let p = unsafe { CreatePen(PS_DOT, 1, color) };
        c.dash_pens.insert(key, p);
        p
    })
}

fn cached_pen(color: COLORREF, width: i32) -> HPEN {
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        let key = (color as u32, width);
        if let Some(&p) = c.pens.get(&key) { return p; }
        let p = unsafe { CreatePen(PS_SOLID, width.max(1), color) };
        c.pens.insert(key, p);
        p
    })
}

/// 取（必要时重建）与窗口同尺寸的后备缓冲 DC。
fn backbuffer(hdc: HDC, w: i32, h: i32) -> HDC {
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        let (w, h) = (w.max(1), h.max(1));
        // 只增不减：多个不同尺寸的窗口共用一块够大的缓冲，避免每次切换窗口都重建 DIB。
        // 只 BitBlt 左上角 w×h，缓冲多出来的部分永远不会被呈现。
        if let Some((mem, _bmp, _old, bw, bh)) = c.back {
            if bw >= w && bh >= h { return mem; }
            unsafe {
                SelectObject(mem, _old as HGDIOBJ);
                DeleteObject(_bmp as HGDIOBJ);
                DeleteDC(mem);
            }
        }
        let (nw, nh) = (w.max(
            if let Some((_, _, _, bw, _)) = c.back { bw } else { 0 }), h.max(
            if let Some((_, _, _, _, bh)) = c.back { bh } else { 0 }));
        let mem = unsafe { CreateCompatibleDC(hdc) };
        let bmp = unsafe { CreateCompatibleBitmap(hdc, nw, nh) };
        let old = unsafe { SelectObject(mem, bmp as HGDIOBJ) } as isize;
        c.back = Some((mem, bmp, old, nw, nh));
        mem
    })
}

pub struct Painter {
    pub dc: HDC,
    pub scale: f64,
    /// 每帧复用的 GDI+ Graphics（抗锯齿圆角/圆）；GDI+ 不可用时为空。
    gfx: *mut std::ffi::c_void,
}
impl Drop for Painter {
    fn drop(&mut self) {
        gp::delete_graphics(self.gfx);
    }
}
impl Painter {
    pub fn new(dc: HDC, scale: f64) -> Self {
        Painter { dc, scale, gfx: gp::create_graphics(dc) }
    }
    pub fn px(&self, v: i32) -> i32 { (v as f64 * self.scale).round() as i32 }
    fn font(&self, size: i32, weight: i32) -> HFONT {
        // GDI 小字号中文比 WPF/DirectWrite 视觉上更细、更空；统一放大 1px 让笔画更饱满，
        // 贴近正常 Windows 桌面软件的字号观感。
        cached_font(self.px(size + 1), weight)
    }
    pub fn fill(&self, r: RECT, color: COLORREF) {
        unsafe { FillRect(self.dc, &r, cached_brush(color)); }
    }
    pub fn round(&self, r: RECT, radius: i32, fill: COLORREF, border: Option<COLORREF>) {
        // 优先用 GDI+ 抗锯齿路径画圆角矩形（GDI RoundRect 的圆角是硬锯齿）
        let radius_px = self.px(radius);
        if radius > 0 && r.width() > 0 && r.height() > 0
            && gp::round_rect(self.dc, r.left, r.top, r.width(), r.height(),
                              radius_px, fill, border) {
            return;
        }
        unsafe {
            let br = cached_brush(fill);
            let pen = cached_pen(border.unwrap_or(fill), 1);
            let old_br = SelectObject(self.dc, br as HGDIOBJ);
            let old_pen = SelectObject(self.dc, pen as HGDIOBJ);
            RoundRect(self.dc, r.left, r.top, r.right, r.bottom, radius_px * 2, radius_px * 2);
            SelectObject(self.dc, old_br);
            SelectObject(self.dc, old_pen);
        }
    }
    pub fn line(&self, x1: i32, y1: i32, x2: i32, y2: i32, color: COLORREF, width: i32) {
        unsafe {
            let pen = cached_pen(color, width);
            let old = SelectObject(self.dc, pen as HGDIOBJ);
            MoveToEx(self.dc, x1, y1, std::ptr::null_mut());
            LineTo(self.dc, x2, y2);
            SelectObject(self.dc, old);
        }
    }
    pub fn text(&mut self, s: &str, r: RECT, color: COLORREF, size: i32, flags: u32) {
        unsafe {
            let f = self.font(size, FW_NORMAL);
            let old = SelectObject(self.dc, f as HGDIOBJ);
            SetBkMode(self.dc, TRANSPARENT);
            SetTextColor(self.dc, color);
            let w = wide(s);
            let mut rr = r;
            DrawTextW(self.dc, w.as_ptr(), -1, &mut rr, flags | DT_NOPREFIX);
            SelectObject(self.dc, old);
        }
    }
    pub fn text_bold(&mut self, s: &str, r: RECT, color: COLORREF, size: i32, flags: u32) {
        unsafe {
            let f = self.font(size, FW_MEDIUM);
            let old = SelectObject(self.dc, f as HGDIOBJ);
            SetBkMode(self.dc, TRANSPARENT);
            SetTextColor(self.dc, color);
            let w = wide(s);
            let mut rr = r;
            DrawTextW(self.dc, w.as_ptr(), -1, &mut rr, flags | DT_NOPREFIX);
            SelectObject(self.dc, old);
        }
    }
    pub fn text_width(&mut self, s: &str, size: i32) -> i32 {
        unsafe {
            let f = self.font(size, FW_NORMAL);
            let old = SelectObject(self.dc, f as HGDIOBJ);
            let w = wide(s);
            let mut sz = SIZE { cx: 0, cy: 0 };
            GetTextExtentPoint32W(self.dc, w.as_ptr(), (w.len() - 1) as i32, &mut sz);
            SelectObject(self.dc, old);
            sz.cx
        }
    }
}

/// 画一个 1px 虚线矩形（对应 XAML `Rectangle StrokeDashArray="1 2"`）。
fn dashed_frame(dc: HDC, r: &RECT, color: COLORREF) {
    unsafe {
        let pen = cached_dash_pen(color);
        let old = SelectObject(dc, pen as HGDIOBJ);
        let (l, t, rr, b) = (r.left, r.top, r.right - 1, r.bottom - 1);
        MoveToEx(dc, l, t, std::ptr::null_mut()); LineTo(dc, rr, t);
        LineTo(dc, rr, b);
        LineTo(dc, l, b);
        LineTo(dc, l, t);
        SelectObject(dc, old);
    }
}

// ---------------------------------------------------------------------------
// 控件模型（每个 XAML 元素对应一个 Widget）
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub enum Kind {
    Label(String, i32, COLORREF),
    BoldLabel(String, i32, COLORREF),
    Button(String),
    RedButton(String),
    CloseButton(String),
    CheckBox(String, bool),
    DayBox(String, bool),
    Radio(String, bool),
    Slider { min: f64, max: f64, value: f64, vertical: bool },
    Tab(String, bool),
    Link(String, COLORREF),
    TextBox(String),
    Combo(String),
    IconBox,
    PreviewButton,
    Separator,
    ResizeGrip,
    /// 自定义下拉列表面板（小时/分钟选择）
    DropdownPanel,
    /// 下拉列表的一行（文本, 是否为当前选中项）
    ComboItem(String, bool),
}

#[derive(Clone, Debug)]
pub struct Widget {
    pub id: u32,
    pub rect: RECT,
    pub kind: Kind,
    pub enabled: bool,
    pub visible: bool,
    pub hover: bool,
    /// 鼠标按在按钮上但还没松开（对应 WPF 的 IsPressed）
    pub pressed: bool,
    pub tag: String,
    /// 可点击区域（复选框/日程勾选框仅方框本身可点，不包含右侧文字区域）；None 表示整个 rect
    pub hit_rect: Option<RECT>,
}
impl Widget {
    pub fn new(id: u32, rect: RECT, kind: Kind) -> Self {
        Widget { id, rect, kind, enabled: true, visible: true, hover: false,
            pressed: false, tag: String::new(), hit_rect: None }
    }
    pub fn hit_area(&self) -> RECT { self.hit_rect.unwrap_or(self.rect) }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Click(u32),
    Check(u32, bool),
    Value(u32, f64),
    Wheel(u32, i32),
    DoubleClick(u32),
    Key(u32, i32),
    None,
}

pub struct Ui {
    pub widgets: Vec<Widget>,
    pub capture: Option<u32>,
    pub hover: Option<u32>,
    pub focus: Option<u32>,
    /// 已被按下、等待松开才触发 Click 的控件（对应 WPF 按钮在 MouseUp 时触发 Click）
    pub pressed: Option<u32>,
    /// 焦点是否来自键盘（Tab）。WPF 的 FocusVisualStyle 只在键盘聚焦时显示，
    /// 鼠标点击不显示——否则会出现一圈难看的白框。
    pub focus_visible: bool,
    pub scroll_offset: i32,
    pub selected_row: Option<usize>,
    /// true = 滑块点击（对应 Slider_ValueChanged 的非拖动分支，需要动画）；false = 拖动中。
    pub slider_click: bool,
}
impl Ui {
    pub fn new() -> Self {
        Ui { widgets: Vec::new(), capture: None, hover: None, focus: None, pressed: None,
            focus_visible: false, scroll_offset: 0, selected_row: None, slider_click: false }
    }
    pub fn clear(&mut self) {
        // 注意：scroll_offset / selected_row 是「视图状态」而不是控件状态，
        // 重建控件树时不能清零，否则每次重排都会把列表滚回顶部（上游 ListBox 不会）。
        self.widgets.clear(); self.hover = None; self.focus = None;
        self.slider_click = false;
    }
    pub fn get(&self, id: u32) -> Option<&Widget> { self.widgets.iter().find(|w| w.id == id && w.visible) }
    pub fn get_mut(&mut self, id: u32) -> Option<&mut Widget> { self.widgets.iter_mut().find(|w| w.id == id) }
    pub fn set_value(&mut self, id: u32, v: f64) {
        if let Some(w) = self.get_mut(id) {
            if let Kind::Slider { value, min, max, .. } = &mut w.kind { *value = v.clamp(*min, *max); }
        }
    }
    pub fn value(&self, id: u32) -> f64 {
        match self.get(id).map(|w| &w.kind) {
            Some(Kind::Slider { value, .. }) => *value,
            _ => 0.0,
        }
    }
    pub fn set_text(&mut self, id: u32, s: &str) {
        if let Some(w) = self.get_mut(id) {
            match &mut w.kind {
                Kind::Label(t, _, _) | Kind::BoldLabel(t, _, _) | Kind::Button(t)
                | Kind::RedButton(t) | Kind::CloseButton(t) | Kind::Link(t, _)
                | Kind::TextBox(t) | Kind::Combo(t) => *t = s.to_string(),
                _ => {}
            }
        }
    }
    pub fn set_checked(&mut self, id: u32, v: bool) {
        if let Some(w) = self.get_mut(id) {
            match &mut w.kind {
                Kind::CheckBox(_, b) | Kind::DayBox(_, b) | Kind::Radio(_, b) => *b = v,
                _ => {}
            }
        }
    }
    pub fn set_enabled(&mut self, id: u32, v: bool) {
        if let Some(w) = self.get_mut(id) { w.enabled = v; }
    }
    pub fn set_visible(&mut self, id: u32, v: bool) {
        if let Some(w) = self.get_mut(id) { w.visible = v; }
    }
    pub fn hit(&self, x: i32, y: i32) -> Option<usize> {
        self.widgets.iter().rposition(|w| w.visible && w.enabled && w.hit_area().contains(x, y))
    }

    pub fn draw(&self, p: &mut Painter) {
        let hotkey_recording = self.focus
            .and_then(|f| self.widgets.iter().find(|w| w.id == f))
            .map(|w| w.tag == "hotkey")
            .unwrap_or(false);
        for w in &self.widgets {
            if !w.visible { continue; }
            draw_widget(p, w, Some(w.id) == self.focus, hotkey_recording);
            if self.focus_visible && Some(w.id) == self.focus {
                // 对应 App.xaml 的 GrayFocusVisual：
                // Rectangle Margin="-2" StrokeThickness="1" Stroke="#888888" StrokeDashArray="1 2"
                let r = RECT::new(w.rect.left - 2, w.rect.top - 2, w.rect.right + 2, w.rect.bottom + 2);
                dashed_frame(p.dc, &r, rgb(0x88, 0x88, 0x88));
            }
        }
    }

    /// 对应 WPF 的 Tab / Shift+Tab 焦点遍历（按控件创建顺序）。
    pub fn focus_next(&mut self, back: bool) {
        let ids: Vec<u32> = self.widgets.iter()
            .filter(|w| w.visible && w.enabled && focusable(&w.kind))
            .map(|w| w.id).collect();
        if ids.is_empty() { return; }
        let cur = self.focus.and_then(|f| ids.iter().position(|&i| i == f));
        let next = match cur {
            None => if back { ids.len() - 1 } else { 0 },
            Some(p) => if back { (p + ids.len() - 1) % ids.len() } else { (p + 1) % ids.len() },
        };
        self.focus = Some(ids[next]);
        self.focus_visible = true;
    }

    pub fn mouse_down(&mut self, x: i32, y: i32) -> Event {
        let Some(i) = self.hit(x, y) else {
            // 对应 HotkeysTab_MouseDown：点击空白处夺走 TextBox 焦点
            self.focus = None;
            self.focus_visible = false;
            return Event::None;
        };
        let id = self.widgets[i].id;
        let kind = self.widgets[i].kind.clone();
        if focusable(&kind) { self.focus = Some(id); }
        // 鼠标点击不显示焦点框（对应 WPF 只在 ShowKeyboardCues 为真时显示 FocusVisualStyle）
        self.focus_visible = false;
        // 对应 WPF：Button / Hyperlink 在 MouseUp 时才 Click。
        // 原来按下就触发，导致「点 Cool 时窗口在还没点完就消失」。
        if matches!(kind, Kind::Button(_) | Kind::RedButton(_) | Kind::CloseButton(_) | Kind::Link(..)) {
            self.pressed = Some(id);
            for w in &mut self.widgets { w.pressed = Some(w.id) == self.pressed; }
            return Event::None;
        }
        match kind {
            Kind::Slider { min, max, vertical, .. } => {
                self.capture = Some(id);
                self.slider_click = true;
                let r = self.widgets[i].rect;
                let v = if self.widgets[i].tag.starts_with("scrollbar") {
                    // 滚动条：从上往下数值递增（与垂直滑块方向相反）
                    scrollbar_value(r, y, min, max)
                } else {
                    slider_value(r, x, y, min, max, vertical)
                };
                self.set_value(id, v);
                Event::Value(id, v)
            }
            Kind::CheckBox(_, b) | Kind::DayBox(_, b) => {
                self.set_checked(id, !b);
                Event::Check(id, !b)
            }
            // 单选按钮（AM/PM）不自行反选：由窗口层维护互斥组（对应 RadioButton GroupName 行为）
            Kind::Radio(..) => {
                self.set_checked(id, true);
                Event::Click(id)
            }
            Kind::TextBox(_) | Kind::Combo(_) => {
                self.focus = Some(id);
                Event::Click(id)
            }
            _ => Event::Click(id),
        }
    }
    pub fn mouse_move(&mut self, x: i32, y: i32) -> Event {
        if let Some(cap) = self.capture {
            self.slider_click = false;
            if let Some(w) = self.widgets.iter().find(|w| w.id == cap) {
                let (min, max, vertical, r) = match &w.kind {
                    Kind::Slider { min, max, vertical, .. } => (*min, *max, *vertical, w.rect),
                    _ => return Event::None,
                };
                let v = if w.tag.starts_with("scrollbar") {
                    scrollbar_value(r, y, min, max)
                } else {
                    slider_value(r, x, y, min, max, vertical)
                };
                self.set_value(cap, v);
                return Event::Value(cap, v);
            }
        }
        let h = self.hit(x, y).map(|i| self.widgets[i].id);
        if h != self.hover {
            self.hover = h;
            for w in &mut self.widgets { w.hover = Some(w.id) == h; }
            return Event::None;
        }
        Event::None
    }
    pub fn mouse_up(&mut self, x: i32, y: i32) -> Event {
        self.capture = None;
        // 对应 _isDragging = false：松手后滚轮/键盘改值恢复为动画分支
        self.slider_click = false;
        let pressed = self.pressed.take();
        for w in &mut self.widgets { w.pressed = false; }
        if let Some(pid) = pressed {
            if self.hit(x, y).map(|i| self.widgets[i].id) == Some(pid) {
                return Event::Click(pid);
            }
        }
        Event::None
    }
    pub fn wheel(&mut self, x: i32, y: i32, delta: i32) -> Event {
        let Some(i) = self.hit(x, y) else { return Event::None; };
        let id = self.widgets[i].id;
        // 对应 DimmerSlider_MouseWheel / MenuSlider 全局滚轮：
        //   Ctrl 或右键按住 → ±1%；否则按 5% 网格吸附（((cur+4)/5)*5，向上恰好等于当前值时 +5）
        // 对应 ScheduleDialog/MinDialog：固定 ±1%（以 tag="fine" 标记）
        let fine_key = unsafe { GetAsyncKeyState(VK_CONTROL) != 0 || GetAsyncKeyState(0x02) != 0 };
        let (min, max, value, tag) = match &self.widgets[i].kind {
            Kind::Slider { min, max, value, .. } => (*min, *max, *value, self.widgets[i].tag.clone()),
            _ => return Event::Wheel(id, delta),
        };
        let v = if tag == "fine" {
            let step = if delta > 0 { 0.01 } else { -0.01 };
            (value + step).clamp(min, max)
        } else if tag.starts_with("scrollbar") {
            // 滚轮每格滚动 1 项：向上滚内容向下（数值减小），向下滚数值增大（滑块向下走）
            let step = if delta > 0 { -1.0 } else { 1.0 };
            (value + step).clamp(min, max)
        } else {
            let cur = (value * 100.0).round() as i32;
            let mut pct = if fine_key {
                if delta > 0 { cur + 1 } else { cur - 1 }
            } else if delta > 0 {
                let n = ((cur + 4) / 5) * 5;
                if n == cur { n + 5 } else { n }
            } else {
                ((cur - 1) / 5) * 5
            };
            let lo = (min * 100.0).round() as i32;
            let hi = (max * 100.0).round() as i32;
            pct = pct.clamp(lo, hi);
            pct as f64 / 100.0
        };
        self.set_value(id, v);
        Event::Value(id, v)
    }
}

/// 对应 WPF 中可接受键盘焦点的元素（Label / 装饰元素不可聚焦）。
fn focusable(k: &Kind) -> bool {
    !matches!(k, Kind::Label(..) | Kind::BoldLabel(..) | Kind::IconBox
        | Kind::Separator | Kind::ResizeGrip | Kind::DropdownPanel | Kind::ComboItem(..))
}

fn slider_value(r: RECT, x: i32, y: i32, min: f64, max: f64, vertical: bool) -> f64 {
    let pad = 9;
    let t = if vertical {
        let h = (r.height() - pad * 2).max(1);
        1.0 - ((y - r.top - pad) as f64 / h as f64)
    } else {
        let w = (r.width() - pad * 2).max(1);
        (x - r.left - pad) as f64 / w as f64
    };
    min + t.clamp(0.0, 1.0) * (max - min)
}

/// 滚动条（tag 以 "scrollbar" 开头）的点击/拖动取值：从轨道顶部到底部数值递增，
/// 与常规滚动条方向一致（向下滚动 → 数值增大 → 滑块往下走）。
fn scrollbar_value(r: RECT, y: i32, min: f64, max: f64) -> f64 {
    let pad = 2;
    let h = (r.height() - pad * 2).max(1);
    let t = ((y - r.top - pad) as f64 / h as f64).clamp(0.0, 1.0);
    min + t * (max - min)
}

fn draw_widget(p: &mut Painter, w: &Widget, focused: bool, hotkey_recording: bool) {
    let r = w.rect;
    let dim = !w.enabled;
    let hot = w.hover && !dim;
    let fg = if dim { c::DIM } else { c::WHITE };
    match &w.kind {
        Kind::Label(s, size, color) => {
            let multi = w.tag == "wrap" || w.tag == "wrap_center";
            let mut flags: u32 = if w.tag == "center" || w.tag == "wrap_center" { DT_CENTER } else { DT_LEFT };
            if multi { flags |= DT_WORDBREAK; } else { flags |= DT_VCENTER | DT_SINGLELINE; }
            // 正在录入热键时，下方提示切换为「正在录入…Esc 清空」，给出明确的等待输入反馈
            if w.tag == "hotkey_hint" && hotkey_recording {
                p.text(crate::i18n::L.hotkey_recording_hint, r, c::HOVER_BORDER, *size, flags);
                return;
            }
            // 日程列表行（可点击选中/双击编辑）悬停时文字提亮
            let col = if dim { c::DIM } else if hot && w.tag.starts_with("row") { c::WHITE } else { *color };
            p.text(s, r, col, *size, flags);
        }
        Kind::BoldLabel(s, size, color) => {
            let flags = if w.tag == "center" { DT_CENTER } else { DT_LEFT };
            p.text_bold(s, r, if dim { c::DIM } else { *color }, *size,
                flags | DT_VCENTER | DT_SINGLELINE);
        }
        Kind::CloseButton(s) => {
            // 标题栏最小化/关闭按钮：无边框扁平样式，悬停/按下显示圆角底色（关闭为红色），
            // 图标用抗锯齿短线条绘制，替代原来带边框的小方框 + 文字字符
            let is_min = s == "−";
            if hot || w.pressed {
                let bg = if is_min {
                    if w.pressed { rgb(0x2A, 0x2A, 0x2E) } else { rgb(0x3F, 0x3F, 0x46) }
                } else if w.pressed { rgb(0x9E, 0x22, 0x18) } else { rgb(0xC4, 0x2B, 0x1C) };
                let br = RECT::new(r.left + 2, r.top + 3, r.right - 2, r.bottom - 3);
                p.round(br, 4, bg, None);
            }
            let col = if dim { c::DIM } else if hot || w.pressed { c::WHITE } else { c::LIGHT };
            let icon_sz = p.px(16);
            let cx = (r.left + r.right) / 2;
            let cy = (r.top + r.bottom) / 2;
            let area = RECT::new(cx - icon_sz / 2, cy - icon_sz / 2,
                cx - icon_sz / 2 + icon_sz, cy - icon_sz / 2 + icon_sz);
            let which = if is_min { 0 } else { 1 };
            if !gp::draw_caption_icon(p.dc, which, area, col) {
                p.text(s, r, col, 11, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            }
        }
        Kind::Button(s) | Kind::RedButton(s) => {
            let base = match w.kind {
                Kind::RedButton(_) => c::RED,
                _ => c::PANEL,
            };
            let fill = if w.pressed {
                match w.kind {
                    Kind::RedButton(_) => rgb(0x7A, 0x28, 0x28),
                    _ => rgb(0x2A, 0x2A, 0x2E),
                }
            } else if w.hover {
                match w.kind {
                    Kind::RedButton(_) => c::RED_HOVER,
                    _ => c::HOVER,
                }
            } else { base };
            let border = if w.pressed || hot { c::HOVER_BORDER } else { c::BORDER };
            p.round(RECT::new(r.left, r.top, r.right - 1, r.bottom - 1), 2, fill, Some(border));
            let tr = r.deflate(0);
            p.text(s, tr, fg, 11, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        }
        Kind::CheckBox(s, checked) | Kind::DayBox(s, checked) => {
            let box_sz = p.px(16);
            let br = RECT::new(r.left, r.top + (r.height() - box_sz) / 2, r.left + box_sz, r.top + (r.height() + box_sz) / 2);
            let box_fill = if hot { c::HOVER } else { c::PANEL };
            let box_border = if hot { c::HOVER_BORDER } else { c::BORDER };
            p.round(RECT::new(br.left, br.top, br.right - 1, br.bottom - 1), 2, box_fill, Some(box_border));
            if *checked {
                let cx = (br.left + br.right) / 2;
                let cy = (br.top + br.bottom) / 2;
                // 抗锯齿矢量勾号（8×8 超采样预乘 alpha 贴图 + AlphaBlend）；不可用时回退 GDI 折线
                if !gp::draw_checkmark(p.dc, br, c::WHITE) {
                    p.line(cx - p.px(4), cy, cx - p.px(1), cy + p.px(3), c::WHITE, p.px(2));
                    p.line(cx - p.px(1), cy + p.px(3), cx + p.px(4), cy - p.px(3), c::WHITE, p.px(2));
                }
            }
            let tr = RECT::new(br.right + p.px(5), r.top, r.right, r.bottom);
            let text_col = if dim { c::DIM } else if hot { c::WHITE } else { c::LIGHT };
            p.text(s, tr, text_col, 11, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
        }
        Kind::Radio(s, checked) => {
            let fill = if *checked { c::PANEL } else if hot { c::HOVER_BG } else { c::TITLE_BG };
            let border = if hot { c::HOVER_BORDER } else { c::BORDER };
            p.round(RECT::new(r.left, r.top, r.right - 1, r.bottom - 1), 2, fill, Some(border));
            let col = if *checked { c::WHITE } else if hot { c::LIGHT } else { c::DIM };
            p.text(s, r, col, 11, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        }
        Kind::Slider { min, max, value, vertical } => {
            // 自定义滚动条（小时/分钟下拉列表）：细长圆角轨道 + 按比例长度的滑块，
            // 替代原先突兀的圆形滑块（且方向与常规滚动一致：向下滚滑块向下走）。
            if w.tag.starts_with("scrollbar") && *vertical {
                let vis: f64 = w.tag.strip_prefix("scrollbar")
                    .and_then(|s| s.trim().parse::<f64>().ok())
                    .unwrap_or(8.0).max(1.0);
                let track_top = r.top + 2;
                let track_bot = r.bottom - 2;
                let track_h = (track_bot - track_top).max(8);
                let sw = p.px(4);
                let cx = (r.left + r.right) / 2;
                p.round(RECT::new(cx - sw / 2, track_top, cx + sw / 2, track_bot),
                    2, rgb(0x2A, 0x2A, 0x2F), None);
                let span = (*max - *min).max(1e-9);
                let frac = ((*value - min) / span).clamp(0.0, 1.0);
                let total = span + vis;
                let min_thumb = (12.0 * p.scale).round() as i32;
                let thumb_h = (((track_h as f64) * (vis / total).clamp(0.0, 1.0)).round() as i32)
                    .clamp(min_thumb.min(track_h), track_h);
                let ty = track_top + (((track_h - thumb_h) as f64) * frac).round() as i32;
                let thumb_col = if hot { c::LIGHT } else { rgb(0x8A, 0x8A, 0x92) };
                p.round(RECT::new(cx - sw / 2 - 1, ty, cx + sw / 2 + 1, ty + thumb_h),
                    2, thumb_col, None);
                return;
            }
            let t = if (*max - *min).abs() < 1e-9 { 0.0 } else { (value - min) / (max - min) };
            let track_fill = if hot { c::HOVER } else { c::TRACK };
            let thumb_fill = if dim { c::DIM } else if hot { c::WHITE } else { c::THUMB };
            let thumb_stroke = if hot { c::HOVER_BORDER } else { c::THUMB_STROKE };
            if *vertical {
                let cx = (r.left + r.right) / 2;
                let tw = p.px(5);
                let track = RECT::new(cx - tw / 2, r.top + p.px(6), cx + tw / 2, r.bottom - p.px(6));
                p.round(track, 2, track_fill, None);
                let cy = track.bottom - (t.clamp(0.0, 1.0) * track.height() as f64).round() as i32;
                let d = p.px(18);
                if !gp::fill_circle_with(p.gfx, cx, cy, d, thumb_fill, Some((thumb_stroke, p.px(2)))) {
                    p.round(RECT::new(cx - d / 2, cy - d / 2, cx + d / 2, cy + d / 2), d / 2, thumb_fill, Some(thumb_stroke));
                }
            } else {
                let cy = (r.top + r.bottom) / 2;
                let th = p.px(6);
                let track = RECT::new(r.left + p.px(5), cy - th / 2, r.right - p.px(5), cy + th / 2);
                p.round(track, 3, track_fill, None);
                let cx = track.left + (t.clamp(0.0, 1.0) * track.width() as f64).round() as i32;
                let d = p.px(18);
                // 上游是 Ellipse（矢量圆），GDI 的 RoundRect 会有锯齿 → 用 GDI+ 抗锯齿绘制
                if !gp::fill_circle_with(p.gfx, cx, cy, d, thumb_fill, Some((thumb_stroke, p.px(2)))) {
                    p.round(RECT::new(cx - d / 2, cy - d / 2, cx + d / 2, cy + d / 2), d / 2, thumb_fill, Some(thumb_stroke));
                }
            }
        }
        Kind::Tab(s, active) => {
            let fill = if *active { c::PANEL } else if hot { c::HOVER_BG } else { c::BG };
            let border = if hot { c::HOVER_BORDER } else { c::BORDER };
            // 不再用填充条盖住选中标签的底边：保持四边圆角边框完整（悬停时蓝色边框底部不再被截断）
            p.round(RECT::new(r.left, r.top, r.right - 1, r.bottom + 2), 3, fill, Some(border));
            p.text(s, r, if *active || hot { c::WHITE } else { c::MUTED }, 11, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        }
        Kind::Link(s, color) => {
            let col = if hot { c::LINK_HOVER } else { *color };
            let right = w.tag.contains("right");
            // 上游这些链接都在 HorizontalAlignment=Center 的 TextBlock 里：
            // 文字必须居中，不能按控件左边界左对齐（否则整体偏左）
            let flags = if right { DT_RIGHT } else { DT_CENTER };
            p.text(s, r, col, 11, flags | DT_VCENTER | DT_SINGLELINE);
            if !w.tag.contains("nounderline") {
                let tw = p.text_width(s, 11).min(r.width());
                let x0 = if right { r.right - tw } else { r.left + (r.width() - tw) / 2 };
                let y = (r.top + r.bottom) / 2 + p.px(7);
                p.line(x0, y, x0 + tw, y, col, 1);
            }
        }
        Kind::TextBox(s) | Kind::Combo(s) => {
            let is_hotkey = w.tag == "hotkey";
            let recording = is_hotkey && focused;
            let border = if recording || hot { c::HOVER_BORDER } else { c::BORDER };
            let box_fill = if recording { c::HOVER_BG } else { c::PANEL };
            p.round(RECT::new(r.left, r.top, r.right - 1, r.bottom - 1), 2, box_fill, Some(border));
            let tr = r.deflate(p.px(4));
            if recording {
                // 等待录入热键：空值显示占位提示；已有值也高亮显示，配合下方蓝色提示文字
                if s.trim().is_empty() {
                    p.text(crate::i18n::L.hotkey_placeholder, tr, c::HOVER_BORDER, 11,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE);
                } else {
                    p.text(s, tr, c::HOVER_BORDER, 11,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE);
                }
            } else if is_hotkey {
                // 热键文本在输入框内居中
                p.text(s, tr, fg, 11, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            } else {
                p.text(s, tr, fg, 11, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
            }
            if matches!(w.kind, Kind::Combo(_)) {
                let cx = r.right - p.px(12);
                let cy = (r.top + r.bottom) / 2;
                let arrow = if hot { c::WHITE } else { c::LIGHT };
                p.line(cx - p.px(3), cy - p.px(1), cx, cy + p.px(2), arrow, 1);
                p.line(cx, cy + p.px(2), cx + p.px(3), cy - p.px(1), arrow, 1);
            }
        }
        Kind::IconBox => {
            // 图标由窗口层用 DrawIconEx 绘制，这里只保留占位框
        }
        Kind::PreviewButton => {
            let fill = if hot { c::HOVER } else { c::PANEL };
            let border = if hot { c::HOVER_BORDER } else { c::BORDER };
            p.round(RECT::new(r.left, r.top, r.right - 1, r.bottom - 1), 2, fill, Some(border));
            let cx = (r.left + r.right) / 2;
            let cy = (r.top + r.bottom) / 2;
            let d = p.px(10);
            p.round(RECT::new(cx - d, cy - d / 2, cx + d, cy + d / 2), 5, c::PREVIEW_BLUE, None);
            p.round(RECT::new(cx - 2, cy - 2, cx + 2, cy + 2), 2, c::TITLE_BG, None);
        }
        Kind::DropdownPanel => {
            p.round(RECT::new(r.left, r.top, r.right - 1, r.bottom - 1), 3, c::PANEL, Some(c::BORDER));
        }
        Kind::ComboItem(s, selected) => {
            let fill = if hot { c::HOVER } else if *selected { c::HOVER_BG } else { c::PANEL };
            p.fill(r, fill);
            let col = if *selected || hot { c::WHITE } else { c::LIGHT };
            p.text(s, r, col, 11, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        }
        Kind::Separator => { p.line(r.left, (r.top + r.bottom) / 2, r.right, (r.top + r.bottom) / 2, c::BORDER, 1); }
        Kind::ResizeGrip => {
            let col = if hot { c::LIGHT } else { c::DIM };
            for i in 0..3 {
                let o = p.px(3 + i * 3);
                p.line(r.right - o, r.bottom - p.px(2), r.right - p.px(2), r.bottom - o, col, 1);
            }
        }
    }
}

/// 双缓冲绘制入口：对应 WPF 的 composition / 离屏渲染。
pub fn paint_window(hwnd: HWND, ui: &Ui, bg: COLORREF, title: Option<(RECT, &str)>,
                    icon: HICON, icon_large: HICON, scale: f64) {
    unsafe {
        let mut ps: PAINTSTRUCT = std::mem::zeroed();
        let hdc = BeginPaint(hwnd, &mut ps);
        if hdc == NULL { return; }
        let mut cr = RECT::default();
        GetClientRect(hwnd, &mut cr);
        // 复用后备缓冲（尺寸不变时不再每次分配 DIB）
        let mem = backbuffer(hdc, cr.width(), cr.height());

        {
            let mut p = Painter::new(mem, scale);
            p.fill(cr, bg);
            // 圆角窗口边框（对应 XAML 的最外层 Border CornerRadius=8）
            p.round(RECT::new(0, 0, cr.width() - 1, cr.height() - 1), 8, bg, Some(c::BORDER));
            if let Some((tr, text)) = title {
                p.fill(tr, c::TITLE_BG);
                let ix = tr.left + p.px(10);
                let iy = tr.top + (tr.height() - p.px(16)) / 2;
                if icon != NULL {
                    DrawIconEx(mem, ix, iy, icon, p.px(16), p.px(16), 0, 0, 0x0003);
                }
                let mut tx = tr;
                tx.left = ix + p.px(24);
                p.text(text, tx, c::TITLE_TEXT, 12, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
            }
            ui.draw(&mut p);
            // 内容区图标（对应 AppInfoWindow 的 65×65 Image）
            for wi in &ui.widgets {
                if !wi.visible { continue; }
                if let Kind::IconBox = wi.kind {
                    let big = if icon_large != NULL { icon_large } else { icon };
                    if big != NULL {
                        DrawIconEx(mem, wi.rect.left, wi.rect.top, big,
                            wi.rect.width(), wi.rect.height(), 0, 0, 0x0003);
                    }
                }
            }
        }

        BitBlt(hdc, 0, 0, cr.width(), cr.height(), mem, 0, 0, SRCCOPY);
        EndPaint(hwnd, &ps);
    }
}

pub fn apply_round_region(hwnd: HWND, w: i32, h: i32, radius: i32) {
    unsafe {
        let rgn = CreateRoundRectRgn(0, 0, w, h, radius * 2, radius * 2);
        if rgn != NULL { SetWindowRgn(hwnd, rgn, TRUE); }
    }
}

/// GDI+ 动态封装：抗锯齿圆（对应 WPF 的 `Ellipse`）；圆角矩形改用「局部抗锯齿圆角贴图 + AlphaBlend」，
/// 每次绘制只需几次 GDI 调用（GDI+ 路径每控件创建/渲染开销太大，拖拽 >180fps 时撑不住）。
/// GDI+ / AlphaBlend 不可用时调用方退回 GDI 的 `RoundRect`，不影响功能。
pub mod gp {
    use crate::native::*;
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::ffi::c_void;
    use std::sync::OnceLock;

    #[repr(C)]
    struct StartupInput {
        version: u32,
        callback: *const c_void,
        suppress_bg: i32,
        suppress_codecs: i32,
    }

    type FnStartup = unsafe extern "system" fn(*mut usize, *const StartupInput, *mut c_void) -> i32;
    type FnCreateFromHdc = unsafe extern "system" fn(HDC, *mut *mut c_void) -> i32;
    type FnSetSmoothing = unsafe extern "system" fn(*mut c_void, i32) -> i32;
    type FnSolidFill = unsafe extern "system" fn(u32, *mut *mut c_void) -> i32;
    type FnPen1 = unsafe extern "system" fn(u32, f32, i32, *mut *mut c_void) -> i32;
    type FnEllipse = unsafe extern "system" fn(*mut c_void, *mut c_void, f32, f32, f32, f32) -> i32;
    type FnDelete = unsafe extern "system" fn(*mut c_void) -> i32;
    type FnAlphaBlend = unsafe extern "system" fn(HDC, i32, i32, i32, i32,
        HDC, i32, i32, i32, i32, BLENDFUNCTION) -> BOOL;

    struct Apis {
        create_from_hdc: FnCreateFromHdc,
        set_smoothing: FnSetSmoothing,
        solid_fill: FnSolidFill,
        pen1: FnPen1,
        fill_ellipse: FnEllipse,
        draw_ellipse: FnEllipse,
        delete_graphics: FnDelete,
        alpha_blend: FnAlphaBlend,
    }

    static APIS: OnceLock<Option<Apis>> = OnceLock::new();

    /// 缓存 GDI+ 画刷/画笔（按 颜色 / (颜色, 线宽)），避免每帧每控件重复创建内核对象。
    struct GpCache {
        brushes: HashMap<u32, usize>,
        pens: HashMap<(u32, i32), usize>,
    }
    thread_local! {
        static GP_CACHE: RefCell<GpCache> = RefCell::new(GpCache {
            brushes: HashMap::new(),
            pens: HashMap::new(),
        });
    }

    /// COLORREF(0x00BBGGRR) → GDI+ ARGB(0xAARRGGBB)
    fn argb(c: COLORREF) -> u32 {
        0xFF00_0000 | ((c & 0xFF) << 16) | (c & 0x00FF_00) | ((c >> 16) & 0xFF)
    }

    fn load() -> Option<Apis> {
        unsafe {
            let lib = wide("gdiplus.dll");
            let h = LoadLibraryW(lib.as_ptr());
            if h == 0 { return None; }
            // SAFETY: 调用方在 `load()` 里已确认 h 是 LoadLibrary 成功返回的模块句柄
            unsafe fn sym(h: HMODULE, name: &str) -> *const c_void {
                let mut v = name.as_bytes().to_vec();
                v.push(0);
                unsafe { GetProcAddress(h, v.as_ptr()) }
            }
            macro_rules! sym_as {
                ($h:expr, $name:literal, $t:ty) => {{
                    let p = sym($h, $name);
                    if p.is_null() { return None; }
                    std::mem::transmute::<*const c_void, $t>(p)
                }};
            }
            let startup = sym_as!(h, "GdiplusStartup", FnStartup);
            let create_from_hdc = sym_as!(h, "GdipCreateFromHDC", FnCreateFromHdc);
            let set_smoothing = sym_as!(h, "GdipSetSmoothingMode", FnSetSmoothing);
            let solid_fill = sym_as!(h, "GdipCreateSolidFill", FnSolidFill);
            let pen1 = sym_as!(h, "GdipCreatePen1", FnPen1);
            let fill_ellipse = sym_as!(h, "GdipFillEllipse", FnEllipse);
            let draw_ellipse = sym_as!(h, "GdipDrawEllipse", FnEllipse);
            let delete_graphics = sym_as!(h, "GdipDeleteGraphics", FnDelete);

            let ms_lib = wide("msimg32.dll");
            let ms = LoadLibraryW(ms_lib.as_ptr());
            if ms == 0 { return None; }
            let alpha_blend = sym_as!(ms, "AlphaBlend", FnAlphaBlend);

            let mut token: usize = 0;
            let input = StartupInput {
                version: 1, callback: std::ptr::null(), suppress_bg: 0, suppress_codecs: 0,
            };
            if startup(&mut token, &input, std::ptr::null_mut()) != 0 { return None; }

            Some(Apis {
                create_from_hdc, set_smoothing, solid_fill, pen1,
                fill_ellipse, draw_ellipse, delete_graphics, alpha_blend,
            })
        }
    }

    fn apis() -> Option<&'static Apis> { APIS.get_or_init(load).as_ref() }

    fn cached_brush(a: &Apis, color: COLORREF) -> *mut c_void {
        let key = argb(color);
        GP_CACHE.with(|c| {
            let mut c = c.borrow_mut();
            if let Some(&p) = c.brushes.get(&key) { return p as *mut c_void; }
            let mut br: *mut c_void = std::ptr::null_mut();
            unsafe { if (a.solid_fill)(key, &mut br) != 0 { return std::ptr::null_mut(); } }
            c.brushes.insert(key, br as usize);
            br
        })
    }

    fn cached_pen(a: &Apis, color: COLORREF, width: i32) -> *mut c_void {
        let w = width.max(1);
        let key = (argb(color), w);
        GP_CACHE.with(|c| {
            let mut c = c.borrow_mut();
            if let Some(&p) = c.pens.get(&key) { return p as *mut c_void; }
            let mut pen: *mut c_void = std::ptr::null_mut();
            unsafe {
                if (a.pen1)(key.0, w as f32, 2 /* UnitPixel */, &mut pen) != 0 {
                    return std::ptr::null_mut();
                }
            }
            c.pens.insert(key, pen as usize);
            pen
        })
    }

    /// 创建并配置好抗锯齿平滑模式的 GDI+ Graphics；失败返回空指针。
    pub fn create_graphics(dc: HDC) -> *mut c_void {
        let Some(a) = apis() else { return std::ptr::null_mut(); };
        unsafe {
            let mut g: *mut c_void = std::ptr::null_mut();
            if (a.create_from_hdc)(dc, &mut g) != 0 || g.is_null() { return std::ptr::null_mut(); }
            (a.set_smoothing)(g, 4); // SmoothingModeAntiAlias
            g
        }
    }

    pub fn delete_graphics(g: *mut c_void) {
        if g.is_null() { return; }
        if let Some(a) = apis() { unsafe { (a.delete_graphics)(g); } }
    }

    /// 在已创建的 Graphics 上画抗锯齿圆（可选描边）。返回 false 表示不可用。
    pub fn fill_circle_with(g: *mut c_void, cx: i32, cy: i32, d: i32,
                            fill: COLORREF, stroke: Option<(COLORREF, i32)>) -> bool {
        if g.is_null() || d <= 0 { return false; }
        let Some(a) = apis() else { return false; };
        // 描边居中落在路径上：内缩半个笔宽，保证整体不超出 d×d
        let inset = stroke.map(|(_, w)| (w.max(1) / 2) as f32).unwrap_or(0.0);
        let x = cx as f32 - d as f32 / 2.0 + inset;
        let y = cy as f32 - d as f32 / 2.0 + inset;
        let s = d as f32 - inset * 2.0;
        unsafe {
            let br = cached_brush(a, fill);
            if !br.is_null() { (a.fill_ellipse)(g, br, x, y, s, s); }
            if let Some((col, w)) = stroke {
                let pen = cached_pen(a, col, w);
                if !pen.is_null() { (a.draw_ellipse)(g, pen, x, y, s, s); }
            }
        }
        true
    }

    // ---------------------------------------------------------------
    // 抗锯齿圆角矩形：9-slice + 预乘 alpha 圆角贴图
    // ---------------------------------------------------------------

    #[derive(Clone, Copy, PartialEq, Eq, Hash)]
    struct SpriteKey { c: i32, r: i32, fill: u32, border: u32, has_border: bool }

    #[derive(Clone, Copy)]
    struct Sprite { dc: HDC, _bmp: HBITMAP }

    thread_local! {
        static SPRITES: RefCell<HashMap<SpriteKey, [Sprite; 4]>> = RefCell::new(HashMap::new());
        static CHECK_SPRITES: RefCell<HashMap<(i32, u32), Sprite>> = RefCell::new(HashMap::new());
        static CAPTION_SPRITES: RefCell<HashMap<(u8, i32, u32), Sprite>> = RefCell::new(HashMap::new());
    }

    /// 用 4×4 超采样生成某个圆角矩形的 4 个角贴图（TL/TR/BL/BR，预乘 alpha）。
    /// 贴图尺寸 c = min(r+1, w/2, h/2)：正常尺寸下 c=r+1（圆角 + 1px 直边过渡），
    /// 细长胶囊（如滑块轨道）时 c 自动缩小到半宽/半高，四角刚好拼成两端半圆。
    fn build_sprites(key: SpriteKey) -> Option<[Sprite; 4]> {
        let c = key.c;
        if c <= 0 { return None; }
        let r = key.r as f32;
        // COLORREF 是 0x00BBGGRR：低字节是 R、高字节是 B；而 32bpp DIB 内存顺序是 B,G,R,A。
        // 注意别把高低字节写反，否则蓝色边框的圆角会变成黄橙色。
        let fr = (key.fill & 0xFF) as f32;
        let fg = ((key.fill >> 8) & 0xFF) as f32;
        let fb = ((key.fill >> 16) & 0xFF) as f32;
        let br = (key.border & 0xFF) as f32;
        let bg = ((key.border >> 8) & 0xFF) as f32;
        let bb = ((key.border >> 16) & 0xFF) as f32;
        let has_b = key.has_border;
        const N: i32 = 4;
        let inv = 1.0f32 / (N * N) as f32;
        let cf = c as f32;
        let mut out = [Sprite { dc: 0, _bmp: 0 }; 4];
        for corner in 0..4 {
            let mirror_x = corner == 1 || corner == 3;
            let mirror_y = corner == 2 || corner == 3;
            let mut bmi = BITMAPINFO::default();
            bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = c;
            bmi.bmiHeader.biHeight = -c; // 负高度 = 自顶向下
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = 0; // BI_RGB
            let mut bits: *mut c_void = std::ptr::null_mut();
            unsafe {
                let dc = CreateCompatibleDC(NULL);
                if dc == 0 { return None; }
                let bmp = CreateDIBSection(dc, &bmi, 0, &mut bits, 0, 0);
                if bmp == 0 || bits.is_null() { DeleteDC(dc); return None; }
                SelectObject(dc, bmp as HGDIOBJ);
                let pixels = std::slice::from_raw_parts_mut(bits as *mut u8, (c * c * 4) as usize);
                for py in 0..c {
                    for px in 0..c {
                        let mut fcnt = 0u32;
                        let mut bcnt = 0u32;
                        for sy in 0..N {
                            for sx in 0..N {
                                let lx = px as f32 + (sx as f32 + 0.5) / N as f32;
                                let ly = py as f32 + (sy as f32 + 0.5) / N as f32;
                                // 镜像到「左上角」坐标系：dx/dy 是到两条外边的距离
                                let dx = if mirror_x { cf - lx } else { lx };
                                let dy = if mirror_y { cf - ly } else { ly };
                                let ax = dx - r;
                                let ay = dy - r;
                                let d2 = ax * ax + ay * ay;
                                let inside_outer = dx >= r || dy >= r || d2 <= r * r;
                                if !inside_outer { continue; }
                                let inside_inner = if has_b {
                                    let ri = (r - 1.0).max(0.0);
                                    dx >= 1.0 && dy >= 1.0
                                        && (dx >= r || dy >= r || d2 <= ri * ri)
                                } else { true };
                                if inside_inner { fcnt += 1; } else { bcnt += 1; }
                            }
                        }
                        let idx = ((py * c + px) * 4) as usize;
                        let total = (fcnt + bcnt) as f32;
                        // 预乘 alpha：每个子样本按它的颜色累加，未覆盖样本贡献 0；DIB 字节序为 B,G,R,A
                        pixels[idx] = ((fcnt as f32 * fb + bcnt as f32 * bb) * inv).round().min(255.0) as u8;
                        pixels[idx + 1] = ((fcnt as f32 * fg + bcnt as f32 * bg) * inv).round().min(255.0) as u8;
                        pixels[idx + 2] = ((fcnt as f32 * fr + bcnt as f32 * br) * inv).round().min(255.0) as u8;
                        pixels[idx + 3] = (total * inv * 255.0).round().min(255.0) as u8;
                    }
                }
                out[corner] = Sprite { dc, _bmp: bmp };
            }
        }
        Some(out)
    }

    fn dist_to_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
        let vx = bx - ax;
        let vy = by - ay;
        let wx = px - ax;
        let wy = py - ay;
        let t = ((wx * vx + wy * vy) / (vx * vx + vy * vy).max(1e-6)).clamp(0.0, 1.0);
        let dx = px - (ax + t * vx);
        let dy = py - (ay + t * vy);
        (dx * dx + dy * dy).sqrt()
    }

    /// 生成抗锯齿勾号贴图（圆头粗折线，8×8 超采样，预乘 alpha）。
    fn build_check_sprite(s: i32, color: COLORREF) -> Option<Sprite> {
        if s <= 0 { return None; }
        let cr = (color & 0xFF) as f32;
        let cg = ((color >> 8) & 0xFF) as f32;
        let cb = ((color >> 16) & 0xFF) as f32;
        let sf = s as f32;
        let (ax, ay) = (0.24 * sf, 0.53 * sf);
        let (bx, by) = (0.43 * sf, 0.72 * sf);
        let (cx, cy) = (0.77 * sf, 0.29 * sf);
        let half_w = (0.072 * sf).max(1.0);
        const N: i32 = 8;
        let inv = 1.0f32 / (N * N) as f32;
        let mut bmi = BITMAPINFO::default();
        bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = s;
        bmi.bmiHeader.biHeight = -s;
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = 0;
        let mut bits: *mut c_void = std::ptr::null_mut();
        unsafe {
            let dc = CreateCompatibleDC(NULL);
            if dc == 0 { return None; }
            let bmp = CreateDIBSection(dc, &bmi, 0, &mut bits, 0, 0);
            if bmp == 0 || bits.is_null() { DeleteDC(dc); return None; }
            SelectObject(dc, bmp as HGDIOBJ);
            let pixels = std::slice::from_raw_parts_mut(bits as *mut u8, (s * s * 4) as usize);
            for py in 0..s {
                for px in 0..s {
                    let mut cnt = 0u32;
                    for sy in 0..N {
                        for sx in 0..N {
                            let x = px as f32 + (sx as f32 + 0.5) / N as f32;
                            let y = py as f32 + (sy as f32 + 0.5) / N as f32;
                            let d1 = dist_to_segment(x, y, ax, ay, bx, by);
                            let d2 = dist_to_segment(x, y, bx, by, cx, cy);
                            if d1.min(d2) <= half_w { cnt += 1; }
                        }
                    }
                    let cov = cnt as f32 * inv;
                    let idx = ((py * s + px) * 4) as usize;
                    pixels[idx] = (cb * cov).round().min(255.0) as u8;
                    pixels[idx + 1] = (cg * cov).round().min(255.0) as u8;
                    pixels[idx + 2] = (cr * cov).round().min(255.0) as u8;
                    pixels[idx + 3] = (cov * 255.0).round().min(255.0) as u8;
                }
            }
            Some(Sprite { dc, _bmp: bmp })
        }
    }

    /// 生成标题栏最小化(0)/关闭(1)图标贴图（抗锯齿短线，8×8 超采样，预乘 alpha）。
    fn build_caption_sprite(which: u8, s: i32, color: COLORREF) -> Option<Sprite> {
        if s <= 0 { return None; }
        let cr = (color & 0xFF) as f32;
        let cg = ((color >> 8) & 0xFF) as f32;
        let cb = ((color >> 16) & 0xFF) as f32;
        let sf = s as f32;
        let half_w = (0.05 * sf).max(0.6);
        let segs: [(f32, f32, f32, f32); 2] = if which == 0 {
            // 最小化：水平短线
            [(0.27 * sf, 0.5 * sf, 0.73 * sf, 0.5 * sf), (0.0, 0.0, 0.0, 0.0)]
        } else {
            // 关闭：两条对角斜线
            [(0.30 * sf, 0.30 * sf, 0.70 * sf, 0.70 * sf),
             (0.70 * sf, 0.30 * sf, 0.30 * sf, 0.70 * sf)]
        };
        const N: i32 = 8;
        let inv = 1.0f32 / (N * N) as f32;
        let mut bmi = BITMAPINFO::default();
        bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = s;
        bmi.bmiHeader.biHeight = -s;
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = 0;
        let mut bits: *mut c_void = std::ptr::null_mut();
        unsafe {
            let dc = CreateCompatibleDC(NULL);
            if dc == 0 { return None; }
            let bmp = CreateDIBSection(dc, &bmi, 0, &mut bits, 0, 0);
            if bmp == 0 || bits.is_null() { DeleteDC(dc); return None; }
            SelectObject(dc, bmp as HGDIOBJ);
            let pixels = std::slice::from_raw_parts_mut(bits as *mut u8, (s * s * 4) as usize);
            let nsegs = if which == 0 { 1 } else { 2 };
            for py in 0..s {
                for px in 0..s {
                    let mut cnt = 0u32;
                    for sy in 0..N {
                        for sx in 0..N {
                            let x = px as f32 + (sx as f32 + 0.5) / N as f32;
                            let y = py as f32 + (sy as f32 + 0.5) / N as f32;
                            let mut dmin = f32::MAX;
                            for seg in &segs[..nsegs] {
                                dmin = dmin.min(dist_to_segment(x, y, seg.0, seg.1, seg.2, seg.3));
                            }
                            if dmin <= half_w { cnt += 1; }
                        }
                    }
                    let cov = cnt as f32 * inv;
                    let idx = ((py * s + px) * 4) as usize;
                    pixels[idx] = (cb * cov).round().min(255.0) as u8;
                    pixels[idx + 1] = (cg * cov).round().min(255.0) as u8;
                    pixels[idx + 2] = (cr * cov).round().min(255.0) as u8;
                    pixels[idx + 3] = (cov * 255.0).round().min(255.0) as u8;
                }
            }
            Some(Sprite { dc, _bmp: bmp })
        }
    }

    /// 在 area 区域画抗锯齿标题栏图标（0=最小化，1=关闭）；返回 false 表示不可用。
    pub fn draw_caption_icon(dc: HDC, which: u8, area: RECT, color: COLORREF) -> bool {
        let s = area.width().min(area.height());
        if dc == 0 || s <= 0 { return false; }
        let Some(a) = apis() else { return false; };
        let key = (which, s, color);
        let sprite = CAPTION_SPRITES.with(|cell| {
            let mut m = cell.borrow_mut();
            if let Some(sp) = m.get(&key) { return Some(*sp); }
            match build_caption_sprite(which, s, color) {
                Some(sp) => { m.insert(key, sp); Some(sp) }
                None => None,
            }
        });
        let Some(sp) = sprite else { return false; };
        let bf = BLENDFUNCTION { BlendOp: 0, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: 1 };
        let w = area.width().min(s);
        unsafe {
            (a.alpha_blend)(dc, area.left, area.top, w, s, sp.dc, 0, 0, w, s, bf);
        }
        true
    }

    /// 在 dc 的 box 区域画一个抗锯齿勾号；返回 false 表示不可用（调用方回退 GDI）。
    pub fn draw_checkmark(dc: HDC, area: RECT, color: COLORREF) -> bool {
        let s = area.width().min(area.height());
        if dc == 0 || s <= 0 { return false; }
        let Some(a) = apis() else { return false; };
        let key = (s, color);
        let sprite = CHECK_SPRITES.with(|cell| {
            let mut m = cell.borrow_mut();
            if let Some(sp) = m.get(&key) { return Some(*sp); }
            match build_check_sprite(s, color) {
                Some(sp) => { m.insert(key, sp); Some(sp) }
                None => None,
            }
        });
        let Some(sp) = sprite else { return false; };
        let bf = BLENDFUNCTION { BlendOp: 0, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: 1 };
        unsafe {
            (a.alpha_blend)(dc, area.left, area.top, s, s, sp.dc, 0, 0, s, s, bf);
        }
        true
    }

    /// 画一个抗锯齿圆角矩形（可选 1px 描边）；返回 false 时调用方回退 GDI `RoundRect`。
    pub fn round_rect(dc: HDC, x: i32, y: i32, w: i32, h: i32, radius: i32,
                      fill: COLORREF, border: Option<COLORREF>) -> bool {
        if w <= 0 || h <= 0 || radius <= 0 || dc == 0 { return false; }
        let Some(a) = apis() else { return false; };
        let r = radius.min(w / 2).min(h / 2);
        if r <= 0 { return false; }
        let c = (r + 1).min(w / 2).min(h / 2).max(1);
        let key = SpriteKey { c, r, fill, border: border.unwrap_or(0), has_border: border.is_some() };
        let sprites = SPRITES.with(|cell| {
            let mut m = cell.borrow_mut();
            if let Some(sp) = m.get(&key) { return Some(*sp); }
            match build_sprites(key) {
                Some(sp) => { m.insert(key, sp); Some(sp) }
                None => None,
            }
        });
        let Some(sprites) = sprites else { return false; };
        let right = x + w;
        let bottom = y + h;
        unsafe {
            let fill_br = super::cached_brush(fill);
            // 中间十字填充（四角贴图之外的全部区域）
            if right - c > x + c {
                let mid = RECT::new(x + c, y, right - c, bottom);
                FillRect(dc, &mid, fill_br);
            }
            if bottom - c > y + c {
                let left_mid = RECT::new(x, y + c, x + c, bottom - c);
                FillRect(dc, &left_mid, fill_br);
                let right_mid = RECT::new(right - c, y + c, right, bottom - c);
                FillRect(dc, &right_mid, fill_br);
            }
            // 四条直边描边
            if let Some(bc) = border {
                let border_br = super::cached_brush(bc);
                if right - c > x + c {
                    let top = RECT::new(x + c, y, right - c, y + 1);
                    FillRect(dc, &top, border_br);
                    let bot = RECT::new(x + c, bottom - 1, right - c, bottom);
                    FillRect(dc, &bot, border_br);
                }
                if bottom - c > y + c {
                    let left = RECT::new(x, y + c, x + 1, bottom - c);
                    FillRect(dc, &left, border_br);
                    let right_b = RECT::new(right - 1, y + c, right, bottom - c);
                    FillRect(dc, &right_b, border_br);
                }
            }
            let bf = BLENDFUNCTION { BlendOp: 0, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: 1 };
            let pos = [(x, y), (right - c, y), (x, bottom - c), (right - c, bottom - c)];
            for (i, sp) in sprites.iter().enumerate() {
                (a.alpha_blend)(dc, pos[i].0, pos[i].1, c, c, sp.dc, 0, 0, c, c, bf);
            }
        }
        true
    }

    /// 独立画抗锯齿圆（内部临时创建 Graphics，供测试/无 Painter 场景使用）。
    #[cfg(test)]
    pub fn fill_circle(dc: HDC, cx: i32, cy: i32, d: i32,
                       fill: COLORREF, stroke: Option<(COLORREF, i32)>) -> bool {
        let g = create_graphics(dc);
        if g.is_null() { return false; }
        let ok = fill_circle_with(g, cx, cy, d, fill, stroke);
        delete_graphics(g);
        ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 亮度动画每 16ms 重绘一次；绘制路径必须是「查缓存 + 画」，不能每次重建 GDI 对象。
    /// 这里用真实窗口尺寸 + 近似控件数量做绝对上限回归（原来每次重绘要新建字体/画刷/位图）。
    #[test]
    fn repaint_is_cheap_enough_for_60fps() {
        unsafe {
            let dc = CreateCompatibleDC(NULL);
            let bmp = CreateCompatibleBitmap(dc, 525, 300);
            let old = SelectObject(dc, bmp as HGDIOBJ);

            let mut ui = Ui::new();
            let mut y = 0;
            while y < 260 {
                ui.widgets.push(Widget::new(1000 + y as u32, RECT::new(10, y, 200, y + 18),
                    Kind::Label("Brightness Level: ".into(), 14, c::WHITE)));
                ui.widgets.push(Widget::new(2000 + y as u32, RECT::new(210, y, 500, y + 18),
                    Kind::Button("20%".into())));
                y += 20;
            }
            ui.widgets.push(Widget::new(1, RECT::new(20, 82, 505, 102),
                Kind::Slider { min: 0.01, max: 1.0, value: 0.62, vertical: false }));
            ui.widgets.push(Widget::new(2, RECT::new(100, 130, 300, 148),
                Kind::Link("Adjust Minimum".into(), c::MUTED)));

            let frames = 200;
            let t0 = GetTickCount64();
            for _ in 0..frames {
                let mut p = Painter::new(dc, 1.0);
                p.fill(RECT::new(0, 0, 525, 300), c::BG);
                ui.draw(&mut p);
            }
            let total = GetTickCount64() - t0;
            let per = total as f64 / frames as f64;

            SelectObject(dc, old);
            DeleteObject(bmp as HGDIOBJ);
            DeleteDC(dc);

            // 16ms 一帧的预算里，绘制应占用很小一部分；超过 4ms 说明又退回了逐对象创建
            assert!(per < 4.0, "单帧绘制 {:.2}ms，超过 4ms 预算（{} 帧共 {}ms）", per, frames, total);
        }
    }

    #[test]
    fn round_rect_is_antialiased() {
        // 圆角四角必须有半透明过渡像素（纯 GDI RoundRect 只有背景/填充两种硬颜色 → 锯齿）
        unsafe {
            // 注意：必须用屏幕 DC 创建兼容位图，用内存 DC 建出来的是 1bpp 单色位图
            let screen = GetDC(0);
            let dc = CreateCompatibleDC(screen);
            let bmp = CreateCompatibleBitmap(screen, 40, 30);
            let old = SelectObject(dc, bmp as HGDIOBJ);
            let p = Painter::new(dc, 1.0);
            let bg = rgb(0x00, 0x00, 0x00);
            let fill = c::PANEL;
            let border = c::BORDER;
            p.fill(RECT::new(0, 0, 40, 30), bg);
            // w=32,h=24,radius=4，放在 (4,3)
            p.round(RECT::new(4, 3, 36, 27), 4, fill, Some(border));
            let mut blended = 0;
            let mut bad_hue = 0;
            for y in 2..10 {
                for x in 3..12 {
                    let px = GetPixel(p.dc, x, y);
                    if px != bg && px != fill && px != border {
                        blended += 1;
                        // 蓝色边框 + 蓝灰填充的抗锯齿过渡像素，B 通道必须大于等于 R 通道
                        // （通道写反会出现 R 高 B 低的黄橙色边）
                        if (px >> 16) & 0xFF < px & 0xFF { bad_hue += 1; }
                    }
                }
            }
            // 外角（完全在圆角外）应保持背景，中心应为填充色
            let corner = GetPixel(p.dc, 4, 3);
            let center = GetPixel(p.dc, 20, 15);
            drop(p);
            SelectObject(dc, old);
            DeleteObject(bmp as HGDIOBJ);
            DeleteDC(dc);
            ReleaseDC(0, screen);
            assert!(blended > 0, "圆角没有任何抗锯齿过渡像素");
            assert_eq!(bad_hue, 0, "抗锯齿过渡像素颜色通道写反（出现黄/橙色边缘）");
            assert_eq!(corner, bg, "圆角外侧应透明（露出背景）");
            assert_eq!(center, fill, "控件中心应为填充色，实际 {:06X} 期望 {:06X}", center, fill);
        }
    }

    #[test]
    fn thumb_uses_antialiased_gdiplus() {
        // 圆点必须能走 GDI+ 抗锯齿路径（失败会回退成锯齿的 RoundRect）
        unsafe {
            let dc = CreateCompatibleDC(NULL);
            let bmp = CreateCompatibleBitmap(dc, 32, 32);
            let old = SelectObject(dc, bmp as HGDIOBJ);
            let ok = gp::fill_circle(dc, 16, 16, 18, c::THUMB, Some((c::THUMB_STROKE, 2)));
            SelectObject(dc, old);
            DeleteObject(bmp as HGDIOBJ);
            DeleteDC(dc);
            assert!(ok, "GDI+ 未加载，圆点会退回带锯齿的 GDI 实现");
        }
    }


    fn slider(min: f64, max: f64, value: f64, tag: &str) -> Ui {
        let mut ui = Ui::new();
        let mut w = Widget::new(1, RECT::new(0, 0, 100, 20),
            Kind::Slider { min, max, value, vertical: false });
        w.tag = tag.to_string();
        ui.widgets.push(w);
        ui
    }

    #[test]
    fn wheel_snaps_to_five_percent_grid() {
        // 对应 DimmerSlider_MouseWheel：((cur+4)/5)*5，47 → 50
        let mut ui = slider(0.01, 1.0, 0.47, "");
        match ui.wheel(50, 10, 120) {
            Event::Value(_, v) => assert!((v - 0.50).abs() < 1e-9, "{}", v),
            other => panic!("{:?}", other),
        }
        // 向下：47 → 45
        ui.set_value(1, 0.47);
        match ui.wheel(50, 10, -120) {
            Event::Value(_, v) => assert!((v - 0.45).abs() < 1e-9, "{}", v),
            other => panic!("{:?}", other),
        }
        // 已是网格点时向上必须前进一格：50 → 55
        ui.set_value(1, 0.50);
        match ui.wheel(50, 10, 120) {
            Event::Value(_, v) => assert!((v - 0.55).abs() < 1e-9, "{}", v),
            other => panic!("{:?}", other),
        }
    }

    #[test]
    fn fine_slider_uses_one_percent() {
        // 对应 ScheduleDialog/MinDialog：滚轮固定 ±1%，与总跨度无关
        let mut ui = slider(0.01, 0.40, 0.30, "fine");
        match ui.wheel(50, 10, 120) {
            Event::Value(_, v) => assert!((v - 0.31).abs() < 1e-9, "{}", v),
            other => panic!("{:?}", other),
        }
    }
}
