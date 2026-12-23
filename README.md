# ProperDim · Rust 移植版

把 [ProperDim](https://github.com/crustyoldhuman/ProperDim)（C# / WPF 的屏幕调光工具）用 **Rust + 纯 Win32 / GDI** 重写了一遍：
零第三方 crate、单个 exe、常驻内存约 15 MB，不需要 .NET 运行时。

> **语言切换**：同一份源码构建出两个版本 —— 默认英文界面（`ProperDim.exe`），
> `--features zh` 为简体中文界面（`ProperDim-zh-CN.exe`，文案表在 `src/i18n.rs`，字体换成「微软雅黑 UI」）。
> Release 里两个 exe 同源同提交，变更记录见 [CHANGELOG.md](CHANGELOG.md)。

![控制面板](preview/frontend.png)

## 功能

- **全局亮度调节**：硬件 gamma LUT + Magnification 两层叠加，1% – 100% 无级调节，带缓动动画
- **多显示器**：逐屏应用，识别虚拟屏 / 远程桌面 / 采集卡，读取 HDR 状态；Per-Monitor V2 DPI，混合缩放多屏下窗口按所在显示器重排
- **定时计划**：按「时间 + 星期」触发；开机、锁屏解锁、休眠唤醒后自动补上错过的计划
- **全局热键**：点一下输入框，按什么键就是什么键，即时生效
- **托盘 + QuickDim**：托盘左键开面板、右键弹滑块，滚轮按 5% 吸附；面板收进托盘后再点图标会唤起已有面板
- **最低亮度下限**：给夜间使用留一条安全底线，防止热键把屏幕按到全黑
- **配置**：`settings.json` 与 C# 版完全兼容，可直接互读（优先存 exe 同目录，不可写时用 `%LOCALAPPDATA%\ProperDim\`）

## 下载

到 [Releases](https://github.com/s13mjl/ProperDim-rust/releases) 下载后双击就能用，两个版本功能完全一致，只是界面语言不同：

| 文件 | 界面 | 构建方式 |
|---|---|---|
| `ProperDim.exe` | English | `cargo build --release --offline` |
| `ProperDim-zh-CN.exe` | 简体中文 | `cargo build --release --offline --features zh` |
| `SHA256SUMS.txt` | — | 两个 exe 的 SHA-256 校验值（与 Release 资产一同发布） |

- 免安装，不用 .NET 运行时，单个 exe 约 850 KB；首次运行会在 exe 同目录释放用户指南 `ProperDim_README.txt`
- 需要 Windows 10 及以上（x64）
- 卸载时复位亮度用 `ProperDim.exe --reset`

## 使用

| 操作 | 说明 |
|---|---|
| 托盘左键 | 打开控制面板（已打开/在托盘里则唤起已有面板） |
| 托盘右键 | 弹 QuickDim 滑块（Options 里可切换成原生菜单 / 互换左右键） |
| 控制面板 ✕ | 最小化到托盘（Options 里可改成直接退出） |
| Ctrl + 滚轮 | 精确 1% 调亮度，否则按 5% 吸附 |
| Tab / Shift+Tab | 键盘遍历控件 |

## 从源码构建

```bash
cargo build --release --offline                     # 英文版 → target/release/ProperDim.exe
cargo build --release --offline --features zh       # 中文版 → target/release/ProperDim.exe（改名为 ProperDim-zh-CN.exe）
cargo test --offline                                # 33 项单元测试（英文）
cargo test --offline --features zh                  # 33 项单元测试（中文）
```

除了正常启动，还有这些命令行开关（精确匹配，不受 exe 所在路径影响）：

```bash
ProperDim.exe --demo      # 只演示界面，后端打桩，不改实际亮度
ProperDim.exe --bench     # 性能实测，结果写到同目录 bench.txt
ProperDim.exe --quickdim  # 启动时直接弹出快速调光面板（调试用）
ProperDim.exe --reset     # 把所有显示器 gamma 复位到 100% 后退出（卸载/排障用）
ProperDim.exe --help      # 弹窗显示用法
```

目标平台 `x86_64-pc-windows-msvc`。图标、`VERSIONINFO` 与 `app.manifest` 由 `build.rs` 直接生成 `.res` 交给链接器，
不依赖 Windows SDK 的 `rc.exe`；版本号只在 `Cargo.toml` 写一处。

## 故障排查

| 现象 | 原因 / 处理 |
|---|---|
| 面板不见了 / 关掉后想再打开 | 点桌面或开始菜单图标即可唤起已有面板（程序是单实例，第二个实例会把面板调到前台并还原最小化）；也可以点托盘图标，或换个启动参数 `ProperDim.exe --quickdim` 直接弹 QuickDim |
| 屏幕颜色异常、退出后没恢复 | 运行 `ProperDim.exe --reset` 把 gamma 与颜色矩阵复位到 100%；该命令在单实例检查之前执行，主程序运行中也能用 |
| 勾选「启用热键」后马上被弹回 | 热键注册失败（被其它程序占用或组合键无效）会自动取消勾选；换一组组合键，或关掉占用它的程序。请在输入框里直接按键录制，而不是手打 |
| 配置写坏 / 程序恢复默认设置 | 主配置解析失败会自动回退到 `settings.json.bak` 并修复主文件；两处都损坏才回默认值 |
| 程序崩溃 | 看 `%LOCALAPPDATA%\ProperDim\CrashLogs\Crash_*.txt`（含 panic 信息）；崩溃钩子会尽力把屏幕亮度复位 |
| 面板尺寸/位置异常 | 点托盘图标打开面板时会自愈：过小的窗口恢复成 350×200 并移到屏幕中间 |

## 文件与注册表

| 位置 | 何时创建 | 删除后影响 |
|---|---|---|
| `<exe 目录>\settings.json` | 首次保存设置（亮度、日程、热键、窗口位置等） | 恢复默认配置；不影响屏幕当前状态 |
| `<exe 目录>\settings.json.bak` | 每次保存前自动备份上一份完好配置 | 失去「主配置损坏自动回退」能力 |
| `%LOCALAPPDATA%\ProperDim\settings.json` | 仅当 exe 目录不可写（含 MSIX 包内）时改存这里 | 同第一行 |
| `<exe 目录>\ProperDim_README.txt` | 首次运行释放内嵌用户指南 | 下次启动会重新释放（仅当文件不存在时） |
| `%LOCALAPPDATA%\ProperDim\CrashLogs\Crash_*.txt` | 发生未捕获崩溃时 | 只丢失崩溃日志，无其它影响 |
| 注册表 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\ProperDim` | 勾选「开机时自动运行 ProperDim」时写入；程序启动时自修复指向当前 exe | 取消勾选、删除该值或卸载即取消自启 |

> 迁移或备份时，把 exe、`settings.json`、`settings.json.bak` 一起带走即可（可选的还有 `ProperDim_README.txt`）。

## 实现说明

| Rust 文件 | 对应上游 | 内容 |
|---|---|---|
| `src/native.rs` | `NativeMethods.cs` | 全部 Win32 常量 / 结构体 / DllImport，含结构体布局断言 |
| `src/theme.rs` | `App.xaml` + 各 ControlTemplate | 暗色主题、双缓冲 GDI、圆角窗口、自绘控件、GDI+ 抗锯齿 |
| `src/config.rs` | `ConfigManager.cs` | 26 个配置字段、手写 JSON（与 System.Text.Json 的格式一致） |
| `src/backend.rs` | `HardwareGammaService.cs` | gamma LUT、watchdog、Magnification、显示器枚举、热键解析 |
| `src/app.rs` | `App.xaml.cs` / `MainWindow.xaml.cs` | 托盘、亮度映射与动画、计划调度、会话/电源、崩溃恢复 |
| `src/ui/*` | 各 `Window` / `ControlPanel` / 对话框 | 窗口框架、四个 Tab、QuickDim、四个对话框 |
| `src/i18n.rs` | 无（移植版新增） | 中英文两张静态文案表，`--features zh` 切换 |
| `src/main.rs` | `App.OnStartup` | 单实例、命令行解析、DPI、消息循环 |

三个踩过的坑，写在这里免得后来者再踩：

1. **`SetDeviceGammaRamp` 单次阻塞约 11ms**（驱动在等垂直同步）。放在 UI 线程上会直接吃掉 16ms 的帧预算，所以 gamma 写入走专用工作线程，UI 只投递「目标值」，并且只保留最新值（合并槽）。
2. **`WM_TIMER` 会被系统合并**——队列里还有别的消息时，两拍只给一拍。拿它当动画帧时钟，帧间隔会稳定地变成 16/31ms 交替。改成由消息循环按截止时间驱动（`MsgWaitForMultipleObjectsEx` 超时 + 到期 tick）。
3. **高刷鼠标的 `WM_MOUSEMOVE` 会把 `WM_PAINT` 饿死**（后者的消息优先级更低），拖动时表现为拖影、一顿一顿。按 ~100Hz 合并拖动输入后重绘才跟得上。

## 与上游的差异

功能与交互按上游逐行对齐，包括那些容易漏掉的细节：`CloseToTray=false` 真正退出、日程列表按「下次触发时间」排序、`ValidateTime` 的星期交集判定、预览隔离与 500ms 防抖、热键录制、窗口尺寸/位置持久化、崩溃时恢复屏幕亮度等。

仍然存在的差异都属于**框架机制**层面，不影响功能：

1. **托盘右键默认是原生弹出菜单**，上游是自绘的 QuickDim 滑块窗口（Options 里可切换）
2. **WPF 的 GPU 观感机制**无法逐行对应：`DropShadowEffect`、`VisualBrush` + `OpacityMask`、分层窗口透明度动画；圆角已用 `SetWindowRgn` 等价实现
3. **滚动条为自绘近似**：缺少 `ScrollViewer` 的平滑滚动动画与像素级拖动换算
4. **窗口拖拽**：上游锁定宽高比、只允许横向拖动；本版用系统边框自由拖拽，仅用 `WM_GETMINMAXINFO` 限制在 150% 以内
5. **ComboBox** 用原生弹出菜单替代 WPF 下拉框
6. **焦点顺序**按控件创建顺序（WPF 按视觉树 + `FocusScope`）
7. 上游的死代码 / 无等价物未移植：`SetCursorPos`（从未调用）、`MonitorsChanged`（无订阅者）、MSIX `StartupTask`（WinRT）

## 许可

沿用上游的 [GPL-3.0](LICENSE)。原作者 **Kevin Stanislawski**（[crustyoldhuman](https://github.com/crustyoldhuman)），本项目是基于其 [ProperDim](https://github.com/crustyoldhuman/ProperDim) 的二次开发。

> 上游部分源文件头部另有 Apache-2.0 + Commons Clause 的声明，与仓库 LICENSE（GPL-3.0）不一致；本项目以 LICENSE 为准。