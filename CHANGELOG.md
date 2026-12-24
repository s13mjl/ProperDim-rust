# Changelog

本文件记录 ProperDim-rust 的显著变更。格式参考 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/)，
版本号遵循 [语义化版本](https://semver.org/lang/zh-CN/)。

## [Unreleased]

## [1.5.2] - 2026-12-24

### Added
- Options（选项）页新增语言切换：点选「中文 / English」即时切换全部界面文案与字体，无需重启
- 所选语言写入 `settings.json` 的 `Language` 字段（`"zh"` / `"en"`），每次退出时随配置保存；未设置时跟随 Windows 显示语言
- 用户指南 `ProperDim_README.txt` 随当前界面语言释放 / 切换（用户自行修改过的文件不覆盖）
- 全部可点击控件增加「触感」：悬停显示手型光标（`IDC_HAND`），按钮/链接/复选框/单选/Tab/滑块/输入框/下拉框/预览按钮/日程行/拉伸角均有悬停高亮反馈；鼠标移出窗口自动清除高亮
- 修复右下角拉伸区看起来能拖却拖不动：`WS_POPUP` 无 `WS_THICKFRAME` 时改为手动接管缩放（捕获鼠标、按鼠标位移自由调整宽高，宽高各自独立并可分别夹紧到最小尺寸，覆盖控制面板与日程/最低亮度/关于/确认对话框）
- 支持自由缩放并可拉得足够大：取消原有 150% 上限与固定宽高比，各可缩放窗口最大可拉到 4096×4096 逻辑像素；保存/恢复窗口尺寸也改为宽高独立；各对话框右下角拉伸角改为跟随窗口底部
- 修复拖拽缩放时的画面撕裂并优化至 180fps 以上：缩放输入按 ~330Hz 上限（3ms，QPC 计时）合并，每个应用帧用 `SetWindowPos`（`SWP_NOCOPYBITS`）+ 同步 `UpdateWindow` 双缓冲画完整帧；拖拽帧直接用客户区坐标差（不再每帧 `GetCursorPos`），尺寸未变时跳过重绘，拖拽期间跳过圆角区域重建与配置保存并延后到松手时一次补做；鼠标松开时补最后一帧
- 修复缩放拖拽时新拉出的区域透明/界面未及时绘制：根因是窗口残留旧尺寸的圆角 `SetWindowRgn` 裁剪区域，窗口变大后被旧区域裁掉；现在开始拖拽时临时移除窗口区域（矩形无裁剪），松手后按最终尺寸重建圆角区域并同步重绘最终帧
- 全部圆角矩形控件（按钮、Tab、复选框、单选框、输入框/下拉框、滑块轨道、窗口圆角边框等）改为抗锯齿渲染：用 4×4 超采样生成预乘 alpha 圆角贴图并缓存，绘制时以 GDI 直边填充 + `AlphaBlend` 贴四角（9-slice），消除 GDI `RoundRect` 的硬锯齿，同时保持高帧率
- 修复抗锯齿圆角贴图 R/B 通道写反导致的黄橙色边缘：`COLORREF` 为 `0x00BBGGRR`，而 32bpp DIB 内存顺序是 `B,G,R,A`，生成贴图时按正确通道写入；抗锯齿像素测试补充蓝边色相校验
- 新增 3 项测试（悬停光标映射、自由缩放计算与边界夹紧、圆角抗锯齿像素验证），共 38 项

### Changed
- 中英文改由运行时切换，单个 `ProperDim.exe` 同时支持两种语言（移除 `--features zh` 编译开关与 `ProperDim-zh-CN.exe` 双资产）
- 删除 `zh-CN` 分支，源码统一在 `master`
- CI / Release 工作流简化为单 exe + `SHA256SUMS.txt`；Release 工作流支持手动触发（workflow_dispatch）

## [1.5.1] - 2026-12-24

### Added
- 单元测试从 17 项补到 33 项：热键键名穷举往返、Apps 键、配置损坏回退、NaN 拒绝、JSON 严格校验与代理对、
  日程冲突判定、错过日程的跨天 / LastTriggered 边界、两种界面语言的日期格式
- CI 工作流（构建英文/中文两个版本 + 测试 + 建议性 clippy）；tag 触发的 Release 工作流自动上传两个 exe 与 `SHA256SUMS.txt`

### Fixed
- 修复 `Apps` 键（右 Win 与右 Ctrl 之间）录得进但注册不了的问题；键名表合并为单一来源 `backend::KEY_NAMES`
- 修复 exe 路径含 `reset` 子串（如 `presets` 目录）时每次启动都被当成 `--reset` 复位退出的问题；命令行改为精确匹配并支持 `--help`
- 二次启动改为唤起已有实例的控制面板（含从最小化还原），不再静默退出
- 补全 Per-Monitor DPI：处理 `WM_DPICHANGED`，每个窗口按所在显示器缩放并重排（混合缩放多屏、运行中改缩放）
- 修复日程补触发在跨天时漏掉昨晚日程的问题（今天尚未到点时继续回溯前一天）
- 修复测试编译失败（`ExtraApis::libs` 私有化后无法构造测试用占位）；`ExtraApis::none()` 供生产与测试共用
- 收敛全部 13 处 `static mut`（`AtomicPtr` / `WindowCtx` / `App::scratch`），开启 `deny(unsafe_op_in_unsafe_fn)` 并补齐安全说明

### Changed
- 合并 `master` / `zh-CN` 双分支为单源码：界面文案集中到 `src/i18n.rs`，默认构建英文版、`--features zh` 构建中文版
- 版本号单一来源（`Cargo.toml`）：`VERSIONINFO`（文件说明/产品名/版本号）与 `app.manifest` 由 `build.rs` 生成并嵌入 exe
- `settings_path` 与 QPF 用 `OnceLock` 缓存（保存设置不再反复写探测文件、动画帧不再每帧查询频率），原子写失败时清理临时文件
- `--bench` 托盘提示与「打开帮助失败」弹窗的硬编码英文已随 i18n 修正
- README 补充故障排查、数据位置清单，并链接本 CHANGELOG

## [1.5.0] - 2026-11-28

### Added
- 简体中文界面（`--features zh` 构建为 `ProperDim-zh-CN.exe`；1.5.0 发布时由 `zh-CN` 分支承载）

### Fixed
- **B-01** 关机/注销被取消时不再停掉后端；关机前落盘亮度供重启恢复
- **B-02** 配置改为原子写入并保留 `.bak` 备份，解析失败时回退备份而不是清空亮度与日程
- **B-03** 拒绝 NaN/inf 数值并约束亮度与窗口尺寸范围，避免配置被写坏或窗口不可见
- **B-04** `force_reset` 改走 gamma worker 并等待写入完成，消除复位竞态
- **B-05** 退出复位取 monitors 与 targets 并集，并无条件恢复颜色矩阵
- **B-06** 热键 VK 范围校验并回传注册失败，界面不再显示虚假的「已启用」
- **B-07** 录制热键时忽略纯修饰键组合，不再保存无主键热键
- **B-08** 看门狗校核改为 RGB 三通道多点比对
- **B-09** worker 停止后拒绝新的 gamma 任务入队
- **B-10** 用短生命周期 `AppRef` 句柄替代 `&'static mut App`，消除别名 UB
- **B-11** panic 钩子改用无 join 的 `emergency_reset`，避免 gamma 线程自连接死锁
- **B-12** 单实例检测前清零 `GetLastError`，避免误判已在运行
- **B-13** JSON 严格校验字面量与结尾，并支持 UTF-16 代理对
- **B-14** 显示器枚举按设备名去重，避免重复写入同一 HDC
- **B-15** 用 RAII 管理 `timeBeginPeriod` 与动态库句柄，覆盖提前退出路径
- 快速调光（QuickDim）面板不再整窗透明
- 修复窗口最小化时被写成 0 尺寸 / -32000 坐标导致下次启动看不见面板
- 启动时不自动改亮度，屏幕保持原始状态（日程到点仍生效）

## [1.4.6] - 2026-11-09

### Added
- 首个公开的 Rust + 纯 Win32/GDI 移植版：亮度调节、多显示器、定时日程、全局热键、托盘与 QuickDim、
  最低亮度下限、与 C# 版兼容的 `settings.json`