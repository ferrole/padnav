//! padnav：手柄（主机式）UI 导航与输入映射服务，宿主无关。
//!
//! 内容分四块：
//! - [`service`]：gilrs 手柄服务（控件命名、边沿检测、绑定捕获、动作
//!   热键分发、mode 键呼出暂停菜单的 takeover 策略），宿主通过实现
//!   [`PadSink`] trait 接收翻译后的输入。
//! - [`bindings`]：键盘/手柄共用的绑定表（一控件 ↔ 一按键，turbo 独立）
//!   与 JSON 存取。
//! - [`nav`]：UI 导航原语（光标步进/环绕、渲染期命令表），键盘 / 手柄 /
//!   鼠标三方共用。
//! - [`driver`]：把 PadLive 快照翻译成 nav 语义事件的轮询驱动器（边沿
//!   检测 + 长按重复），GPUI 无关——宿主每帧喂一次、拿事件去分发。
//! - [`text`]：手柄文本输入（虚拟键盘模型：英文大小写 + 数字 + 常用
//!   符号），光标与「nav 事件 → 字符 / 退格 / 提交」的翻译在这里。
//!
//! 宿主接入三步：[`init`] 注册配置（存储目录 / 日志出口 / 电量缓存 /
//! 主机按钮表）→ 实现 [`PadSink`] 并经 [`service::set_target`] 注册 →
//! UI 每帧 [`driver::PadNavDriver::poll`] 拿 nav 事件分发。
//!
//! **接入约定（下游必须遵守）**：padnav 只提供光标（[`NavList::cursor`]、
//! [`text::PadKeyboard::cursor`]），不渲染 UI——光标可落位的元素，
//! 宿主**必须**画出可见的焦点高亮（描边 / 反色 / 焦点环），否则手柄
//! 用户无从知道确认会落在哪里，导航形同虚设。参考实现：anyemu
//! 库卡片高亮、插件面板 nav_focus 焦点环、游戏大厅 focus_ring。
//!
//! anyemu 是参考宿主：`EmuSink` 实现 PadSink（crates/anyemu/src/gamepad.rs），
//! UI 侧 GameView 消费 driver 事件（src/ui/pad_nav.rs），联机大厅
//! （src/ui/game_lobby.rs）演示 [`text::PadKeyboard`] 的完整接入。

pub mod bindings;
pub mod driver;
pub mod nav;
pub mod service;
pub mod text;
pub mod ui_nav;

pub use driver::{PadNavDriver, held_nav, nav_of};
pub use nav::{NavList, cycle_index, grid_nav_step, nav_step};
pub use service::{
    AxisInvert, DeviceProfile, PAD_BUTTONS, PadBinding, PadCapture, PadConfig, PadInfo, PadLive,
    PadMap, PadService, PadSink, active_device_key, begin_capture, cancel_capture, device_deadzone,
    device_invert, device_key, device_label, device_turbo_rate, face_labels, family_note,
    layout_kind, pad_button_label, pending_capture, preset_bindings, service, set_bench_capture,
    set_device_deadzone, set_device_invert, set_device_label, set_device_turbo_rate, set_target,
    set_ui_takeover, sync_active_device_from_selection, sync_invert_from_state, west_label,
};
pub use text::{PAGES, PadKey, PadKeyboard, PadPage, PadTextEvent};
pub use ui_nav::{rebind_ui_nav, reset_ui_nav, ui_nav_bindings, ui_nav_semantic, unbind_ui_nav};

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// 宿主的一台「主机」按钮表（preset 生成的数据源）。anyemu 的
/// `ConsoleInfo` 可低成本投影成它（id + buttons 都是 `&'static`）。
#[derive(Debug, Clone, Copy)]
pub struct ConsoleSpec {
    /// 主机 id（存储文件名、preset 特例判断用）。
    pub id: &'static str,
    /// 可绑定按键：`(id, 显示名)`，设置 UI 顺序。
    pub buttons: &'static [(&'static str, &'static str)],
}

/// 手柄电量缓存提供方。gilrs 在 macOS 上把电量一律报 Unknown，宿主
/// （anyemu）可以接入平台框架（Game Controller）的缓存；`None` 时
/// [`service`] 回落到 gilrs 自带的 `PowerInfo`。
pub trait BatteryProvider: Send + Sync + 'static {
    /// 拉取一次平台电量缓存（宿主自定节奏，通常低频轮询）。
    fn refresh(&self);
    /// 缓存版本号：变化表示有新电量可取。
    fn seq(&self) -> u64;
    /// 一台手柄的电量描述行（`None` = 平台无数据）。
    fn power_line(&self, pad_name: &str, connected_pads: usize) -> Option<String>;
    /// 无数据时给用户的原因提示（如蓝牙权限未授）。
    fn permission_hint(&self) -> Option<String>;
}

/// 宿主注册的运行环境。任何字段缺省都有安全兜底（不落盘 / eprintln /
/// gilrs 电量 / 无 preset），但宿主应当显式 `init`。
pub struct PadNavConfig {
    /// 绑定文件的存储根目录（其下 `keys/`）。`None` = 绑定不落盘（测试）。
    pub data_dir: Option<PathBuf>,
    /// 日志出口，签名对齐 anyemu `logging::append(level, msg)`。
    pub log: fn(level: &str, msg: &str),
    /// 平台电量缓存（见 [`BatteryProvider`]）。
    pub battery: Option<Arc<dyn BatteryProvider>>,
    /// 主机 id → 按钮表（preset 生成 / 恢复默认用）。
    pub console_spec: fn(console_id: &'static str) -> Option<ConsoleSpec>,
    /// 动作绑定捕获命中：把控件写进宿主的动作表（`device` 为编辑目标
    /// 硬件 key，`""` = 共享动作文件）。动作表是宿主数据且无 ROM 时
    /// 也要能捕获，所以走 config 钩子而不是 [`PadSink`]。
    pub capture_action: fn(action: &str, device: &str, control: &str),
}

impl Default for PadNavConfig {
    fn default() -> Self {
        Self {
            data_dir: None,
            log: default_log,
            battery: None,
            console_spec: |_| None,
            capture_action: |_, _, _| {},
        }
    }
}

fn default_log(level: &str, msg: &str) {
    eprintln!("[{level}] {msg}");
}

static CONFIG: Mutex<Option<Arc<PadNavConfig>>> = Mutex::new(None);

/// 注册运行环境。未 init 前先用了 [`config`] 也无妨——之后 init 仍会
/// 生效（兜底默认只在「没人 init」时存在），这对测试顺序友好。
pub fn init(config: PadNavConfig) {
    *CONFIG.lock().unwrap() = Some(Arc::new(config));
}

/// 当前配置（未 init 时返回全兜底默认）。
pub fn config() -> Arc<PadNavConfig> {
    CONFIG
        .lock()
        .unwrap()
        .clone()
        .unwrap_or_else(|| Arc::new(PadNavConfig::default()))
}

/// 通过配置的日志出口写一行日志。
pub fn log(level: &str, msg: &str) {
    (config().log)(level, msg);
}
