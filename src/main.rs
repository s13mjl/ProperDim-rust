//! ProperDim — Rust + 纯 Win32/GDI + 原生菜单 1:1 移植版入口。
//! 对应 `App.xaml.cs::OnStartup` / `MainWindow` 的启动流程与消息循环。
//! 版本号唯一来源：`Cargo.toml` 的 `version`（`env!("CARGO_PKG_VERSION")` / 资源版本信息）。
#![deny(unsafe_op_in_unsafe_fn)]
#![windows_subsystem = "windows"]

mod app;
mod backend;
mod config;
mod i18n;
mod native;
mod theme;
mod ui;

use app::{App, AnimState};
use native::*;
use ui::dialogs::WarningAction;
use ui::WindowKind;

/// timeBeginPeriod 提升的是系统级计时精度，必须覆盖所有正常/提前退出路径。
struct TimePeriodGuard {
    active: bool,
    time_end: Option<unsafe extern "system" fn(u32) -> u32>,
}
impl Drop for TimePeriodGuard {
    fn drop(&mut self) {
        if self.active {
            if let Some(f) = self.time_end { unsafe { f(1); } }
            self.active = false;
        }
    }
}

/// 命令行开关。只做精确匹配（忽略大小写），绝不对参数做子串搜索：
/// `std::env::args()` 的第 0 项是 exe 自身路径，路径里带 `reset` / `presets`
/// 曾导致每次启动都被当成 `--reset` 而复位退出。
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct Cli {
    reset: bool,
    demo: bool,
    bench: bool,
    quickdim: bool,
    help: bool,
}

fn parse_cli(args: &[String]) -> Cli {
    let mut c = Cli::default();
    for a in args {
        match a.to_ascii_lowercase().as_str() {
            "--reset" => c.reset = true,
            "--demo" => c.demo = true,
            "--bench" => c.bench = true,
            "--quickdim" => c.quickdim = true,
            "--help" | "-h" | "/?" => c.help = true,
            _ => {}
        }
    }
    c
}

fn main() {
    // 崩溃日志（对应 App.LogCrash / CrashLogs）
    std::panic::set_hook(Box::new(|info| {
        let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
        let dir = std::path::PathBuf::from(base).join("ProperDim").join("CrashLogs");
        let _ = std::fs::create_dir_all(&dir);
        let mut st = SYSTEMTIME::default();
        unsafe { GetLocalTime(&mut st); }
        let name = format!("Crash_{:04}-{:02}-{:02}_{:02}-{:02}-{:02}.txt",
            st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond);
        let _ = std::fs::write(dir.join(name), format!("{}", info));
        // 对应 App.xaml.cs 的 UnhandledException -> LogCrash + EmergencyReset。
        // 只做无 join 的直接复位：panic 若来自 gamma worker，shutdown() 会自连接死锁。
        if app::has_app() { app::app().backend.emergency_reset(); }
    }));

    let args: Vec<String> = std::env::args().collect();
    let cli = parse_cli(&args);
    // 先按系统显示语言初始化（--help 与启动早期错误提示用），读完配置后再以 Language 字段为准
    i18n::set_language(i18n::resolve_zh("", unsafe { GetUserDefaultUILanguage() }));
    if cli.help {
        unsafe {
            let t = wide(i18n::L.help_text);
            let c = wide("ProperDim");
            MessageBoxW(NULL, t.as_ptr(), c.as_ptr(), 0);
            ExitProcess(0);
        }
    }
    let demo = cli.demo
        || std::env::var("PROPERDIM_DEMO").map(|v| v == "1").unwrap_or(false);
    let bench = cli.bench;

    // 对应 App.xaml.cs：卸载器 reset 必须在单实例检查之前，否则主程序运行时会被 Mutex 挡掉
    if cli.reset {
        synchronous_reset();
        unsafe { ExitProcess(0); }
    }

    // 1. 单实例检查（对应 App.xaml.cs 的 Mutex("ProperDim_Unique_Mutex")）
    unsafe {
        let name = wide("ProperDim_Unique_Mutex");
        // GetLastError 只在失败时有保证；成功返回时它可能残留旧值 183，
        // 不先清零会把首个实例误判成“已在运行”。
        SetLastError(0);
        let m = CreateMutexW(std::ptr::null(), FALSE, name.as_ptr());
        let last_error = GetLastError();
        if m == NULL {
            // 互斥体真的创建失败（权限/资源问题）：明确报错，不和「已存在」混在一起静默退出
            let t = wide(i18n::L.startup_error_mutex);
            let c = wide("ProperDim");
            MessageBoxW(NULL, t.as_ptr(), c.as_ptr(), 0x10);
            ExitProcess(1);
        }
        if last_error == 183 /* ERROR_ALREADY_EXISTS */ {
            // 已有实例：通知它把控制面板调到前台（面板收进托盘后再点图标不再毫无反应）。
            // 刚启动的实例可能还没来得及创建控制器窗口，短暂重试几次。
            let cls = wide(ui::CONTROLLER_CLASS);
            let mut h = FindWindowW(cls.as_ptr(), std::ptr::null());
            let mut tries = 0;
            while h == NULL && tries < 20 {
                std::thread::sleep(std::time::Duration::from_millis(50));
                h = FindWindowW(cls.as_ptr(), std::ptr::null());
                tries += 1;
            }
            if h != NULL { PostMessageW(h, WM_APP_SHOW, 0, 0); }
            ExitProcess(0);
        }
    }

    // 3. DPI（对应 app.manifest 的 PerMonitorV2）
    unsafe { SetProcessDpiAwarenessContext(-4isize); }

    let instance = unsafe { GetModuleHandleW(std::ptr::null()) };
    // 此时还不知道 DPI，先占位；算出 scale 后再按物理像素加载真正的图标
    let icon = NULL;
    let extra_apis = ExtraApis::load();
    config::set_msix(extra_apis.is_msix());

    // 界面语言：settings.json 的 Language 优先，未设置（或无法识别）时跟随 Windows 显示语言。
    // 必须在释放帮助文件、创建任何窗口之前确定。
    let settings = config::load();
    let system_langid = unsafe { GetUserDefaultUILanguage() };
    i18n::set_language(i18n::resolve_zh(&settings.language, system_langid));
    app::ensure_readme();
    // 亮度动画用 16ms 定时器；默认 15.6ms 的时钟粒度会让帧间隔忽长忽短（观感一卡一卡）
    let time_period = if let Some(f) = extra_apis.time_begin {
        unsafe { f(1); }
        TimePeriodGuard { active: true, time_end: extra_apis.time_end }
    } else {
        TimePeriodGuard { active: false, time_end: extra_apis.time_end }
    };

    // 4. 控制器窗口（对应隐藏的 MainWindow / TaskbarIcon 宿主）
    let cls = {
        let mut app_stub = App {
            settings,
            backend: backend::create_backend(demo),
            icon, icon_large: NULL, scale: 1.0, instance,
            hwnd_controller: NULL, hwnd_panel: NULL, hwnd_tray_menu: NULL,
            hwnd_schedule: NULL, hwnd_min: NULL, hwnd_info: NULL, hwnd_warning: NULL,
            current_brightness: 1.0, last_hardware: 1.0, locked_hardware: 1.0,
            last_triggered: (-1, -1), last_hotkey_tick: 0, last_toggle_tick: 0,
            last_menu_close_tick: 0, is_shutting_down: false,
            preview_active: false, preview_restore: 1.0,
            preview_isolated: false, last_user_interaction: 0,
            save_pending: false,
            edit_schedule_index: None, warning_action: WarningAction::None,
            warning_result: None,             anim: AnimState::default(),
            anim_updating: false,
            monitors: Vec::new(), tray_added: false,
            extra: extra_apis, hook: NULL, wts_registered: false, modal_depth: 0,
            scratch: ui::dialogs::DialogScratch::default(),
        };
        app_stub.current_brightness = app_stub.settings.last_opacity;
        app::init(app_stub);
        ui::register_class(ui::CONTROLLER_CLASS)
    };

    let controller_ctx = ui::WindowCtx::new(WindowKind::Controller, "", false);
    // 这个窗口永远不显示（只收托盘/热键/定时器消息），用 WS_EX_TOOLWINDOW 即可。
    // 绝不能加 WS_EX_LAYERED：未设 LayeredWindowAttributes 的分层窗口会整窗透明。
    let controller = ui::create_window(&cls, "ProperDim Controller", 0, 0, 0, 0,
        WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT, controller_ctx, false);
    if controller == NULL {
        unsafe {
            let t = wide(i18n::L.startup_error_controller);
            let c = wide("ProperDim");
            MessageBoxW(NULL, t.as_ptr(), c.as_ptr(), 0x10);
            drop(time_period);
            ExitProcess(1);
        }
    }

    // 以实际 DPI 计算缩放（对应 WPF 的 DIP → 物理像素）
    let dpi = unsafe { GetDpiForWindow(controller) };
    let scale = if dpi > 0 { dpi as f64 / 96.0 } else { 1.0 };
    {
        let mut a = app::app();
        a.hwnd_controller = controller;
        a.scale = scale;
        // 按实际 DPI 取对应尺寸的图标资源（16px 给托盘/标题栏，64px 给 Info 窗口大图）
        a.icon = app::load_icon(ui::s(16));
        a.icon_large = app::load_icon(ui::s(64));
    }
    let icon = app::app().icon;

    // 对应 ControlPanel.Window_Loaded 的 SELF-REPAIR：确保注册表自启动项指向当前 exe
    if !app::app().extra.is_msix() {
        let en = ui::panels::auto_start();
        ui::panels::set_auto_start(en);
    }

    // 5. 托盘、定时器、热键、显示器、会话通知（对应 MainWindow 构造函数 + SystemEvents）
    app::tray_add(controller, icon);
    app::register_session_notification(controller);
    unsafe {
        SetTimer(controller, app::TIMER_SCHEDULE, 10_000, std::ptr::null());
        SetTimer(controller, app::TIMER_WATCHDOG, 1_000, std::ptr::null());
    }
    {
        let mut a = app::app();
        let (inc, dec, en) = (a.settings.increase_hotkey.clone(), a.settings.decrease_hotkey.clone(),
            a.settings.hotkeys_enabled);
        let _ = a.backend.register_hotkeys(controller, en, &inc, &dec);
        a.monitors = a.backend.refresh_monitors();
    }

    // 性能实测模式：测完直接退出（结果写到 exe 同目录 bench.txt）
    if bench {
        app::show_control_panel();
        app::bench();
        // 必须把 gamma 复位，否则测完屏幕会留在暗的状态
        app::app().backend.shutdown();
        app::tray_remove(controller);
        drop(time_period);
        unsafe { ExitProcess(0); }
    }

    // 6. 只初始化日程状态，不应用亮度：屏幕保持启动前的原始亮度。
    // 日程到点仍会由 TIMER_SCHEDULE 正常触发。
    app::init_schedule_state();

    // 7. 按配置显示控制面板（对应 ShowOnStartup）
    if app::app().settings.show_on_startup { app::show_control_panel(); }

    // 调试开关：直接弹出快速调光面板（托盘点击不方便自动化验证）
    if cli.quickdim {
        ui::panels::show_tray_menu();
    }

    // 8. 消息循环（对应 WPF Dispatcher）
    //
    // 动画帧由本循环按截止时间驱动，不再用 WM_TIMER：WM_TIMER 是低优先级消息，
    // 队列里还有其它消息时会被系统合并，实测会让帧间隔变成 16/31ms 交替（肉眼一卡一卡）。
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    let mut last_tick = qpc_now();
    loop {
        let wait = if app::anim_active() { 8 } else { INFINITE };
        unsafe {
            MsgWaitForMultipleObjectsEx(0, std::ptr::null(), wait, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        }
        let mut quit = false;
        unsafe {
            while PeekMessageW(&mut msg, NULL, 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_QUIT { quit = true; break; }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        if quit || (app::has_app() && app::app().is_shutting_down) { break; }
        if app::anim_active() && qpc_ms(qpc_now() - last_tick) >= 15.0 {
            app::anim_tick();
            last_tick = qpc_now();
        }
    }

    app::unregister_session_notification(controller);
    app::remove_mouse_hook();
    drop(time_period);
    app::shutdown_app();
}

fn synchronous_reset() {
    let mut b = backend::create_backend(false);
    b.refresh_monitors();
    b.force_reset();
    b.shutdown();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cli(args: &[&str]) -> Cli {
        let v: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        parse_cli(&v)
    }

    #[test]
    fn cli_parsing_is_exact_and_never_substring() {
        assert!(cli(&["ProperDim.exe", "--reset"]).reset);
        assert!(cli(&["ProperDim.exe", "--RESET"]).reset);
        // 曾经被 contains("reset") 误伤的真实路径与参数
        assert!(!cli(&["ProperDim.exe", "--no-reset"]).reset);
        assert!(!cli(&["C:\\reset\\a.txt"]).reset);
        assert!(!cli(&["D:\\presets\\ProperDim.exe"]).reset);
        assert!(!cli(&["D:\\presets\\ProperDim.exe", "--demo"]).reset);

        let c = cli(&["ProperDim.exe", "--demo", "--bench", "--quickdim"]);
        assert!(c.demo && c.bench && c.quickdim && !c.reset && !c.help);
        assert!(cli(&["ProperDim.exe", "--help"]).help);
        assert!(cli(&["ProperDim.exe", "-h"]).help);
        assert_eq!(cli(&["ProperDim.exe"]), Cli::default());
        // 未知参数一律忽略，不影响其它开关
        assert_eq!(cli(&["ProperDim.exe", "--unknown"]), Cli::default());
    }
}
