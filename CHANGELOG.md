# Changelog

本文件记录 ProperDim-rust 的显著变更。格式参考 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/)，
版本号遵循 [语义化版本](https://semver.org/lang/zh-CN/)。

## [Unreleased]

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