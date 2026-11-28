//! Physical gamepad input (gilrs) → joypad bindings, per console, persisted at
//! `<data_dir>/keys/<console>-gamepad.json`（目录由 [`crate::init`] 注册）。
//!
//! A single gamepad service runs for the whole app lifetime (started lazily
//! by the UI, no ROM required — the debug page reads it while nothing is
//! loaded). It publishes live state into [`service`] and, whenever a host
//! registers its input sink via [`set_target`], applies bindings through
//! the [`PadSink`] trait. anyemu wires an `EmuSink` (EmuState); any other
//! host implements the same trait to reuse the whole service.
//!
//! gilrs normalizes every pad (Xbox / DualShock / DualSense / Switch Pro /
//! 8BitDo …) to the standard layout by physical position, so one default
//! works across brands:
//! `south` = 下键, `east` = 右键, `west` = 左键, `north` = 上键.
//! On a Nintendo-layout pad those positions carry the same printed labels as
//! the SNES (B下 A右 Y左 X上), so the standard preset is label-correct there;
//! on an Xbox-layout pad the「Xbox 标签」preset re-maps by printed label.

use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{Arc, Mutex, OnceLock},
};

use gilrs::{Axis, Button as GButton, EventType, GamepadId, Gilrs};
use serde::{Deserialize, Serialize};

use crate::bindings::{self, BindingRow, BindingTable};
use crate::{ConsoleSpec, config, log};

mod padmap;
mod press_path;
pub use padmap::*;
pub use press_path::*;
#[cfg(test)]
mod press_path_tests;
#[cfg(test)]
mod tests;

/// Bindable gamepad controls, with display labels (settings-UI order).
pub const PAD_BUTTONS: &[(&str, &str)] = &[
    ("south", "下键"),
    ("east", "右键"),
    ("west", "左键"),
    ("north", "上键"),
    ("lt", "左肩键 L1"),
    ("rt", "右肩键 R1"),
    ("lt2", "左扳机 L2"),
    ("rt2", "右扳机 R2"),
    ("select", "Select / Share"),
    ("start", "Start / Options"),
    ("lthumb", "L3 摇杆按下"),
    ("rthumb", "R3 摇杆按下"),
    ("c", "C 键"),
    ("z", "Z 键"),
    ("mode", "Mode / Home"),
    ("dpad-up", "十字键 上"),
    ("dpad-down", "十字键 下"),
    ("dpad-left", "十字键 左"),
    ("dpad-right", "十字键 右"),
];

/// Stable hardware identity for a pad: `usb-VID:PID` when the backend
/// reports it (identical models share settings — usually what you want),
/// falling back to the backend UUID, then the product name.
pub fn device_key(gilrs: &Gilrs, gid: usize) -> String {
    let Some((_, pad)) = gilrs.gamepads().find(|(id, _)| usize::from(*id) == gid) else {
        return format!("id-{gid}");
    };
    match (pad.vendor_id(), pad.product_id()) {
        (Some(v), Some(p)) if v != 0 || p != 0 => format!("usb-{v:04x}:{p:04x}"),
        _ => {
            let uuid = pad.uuid();
            let hex: String = uuid.iter().map(|b| format!("{b:02x}")).collect();
            if hex.chars().any(|c| c != '0') {
                format!("uuid-{hex}")
            } else {
                format!("name-{}", pad.name())
            }
        }
    }
}

/// Best-effort layout detection from the device name (the HID/USB product
/// string the backend reports — the closest thing to layout negotiation in
/// the standard gamepad protocols).
pub fn layout_kind(name: &str) -> &'static str {
    let n = name.to_lowercase();
    if n.contains("xbox") || n.contains("x-input") || n.contains("xinput") {
        "xbox"
    } else if n.contains("dualsense")
        || n.contains("dualshock")
        || n.contains("playstation")
        || n.contains("wireless controller")
        || n.contains("ps4")
        || n.contains("ps5")
    {
        "ps"
    } else if n.contains("switch")
        || n.contains("pro controller")
        || n.contains("joy-con")
        || n.contains("nintendo")
    {
        "switch"
    } else {
        "generic"
    }
}

/// Family note shown in the debug page, catalogue-style (GamePadStudio
/// reference): what works and what depends on drivers for each family.
pub fn family_note(name: &str) -> &'static str {
    let n = name.to_lowercase();
    if n.contains("dualsense") {
        "PS5 · DualSense / Edge；Edge 背键取决于驱动"
    } else if n.contains("dualshock") {
        "PS4 · DualShock 4；Share 与触摸板以驱动上报为准"
    } else if n.contains("xbox") {
        "Xbox Series / One / 360；Share 与背键需驱动，Guide 可能被系统接管"
    } else if n.contains("switch") || n.contains("pro controller") || n.contains("nintendo") {
        "Switch Pro；Capture 与 Home 按物理位置显示"
    } else if n.contains("stadia") {
        "Stadia；Capture 与 Assistant 键可用"
    } else if n.contains("8bitdo") {
        "8BitDo；不同模式（Switch/Xinput）键序不同，建议用调试页确认"
    } else {
        "通用手柄；未识别设备以原始键码（扩展键）上报"
    }
}

/// Display label for a gamepad control id. Controls beyond the standard set
/// carry a raw-hid-code id (`code-534`) and are labelled 扩展键.
pub fn pad_button_label(id: &str) -> String {
    if let Some(code) = id.strip_prefix("code-") {
        return format!("扩展键 {code}");
    }
    PAD_BUTTONS
        .iter()
        .find(|(name, _)| *name == id)
        .map_or_else(|| id.to_string(), |(_, label)| (*label).to_string())
}

// ---------------------------------------------------------------------------
// App-lifetime gamepad service
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Global per-device store: inversion and control names are properties of the
// physical pad, not of any console, so they persist independently of the
// emulator state and work with no ROM loaded.
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct DeviceStore {
    /// Keyed by device product name; "" is the shared default layer.
    devices: BTreeMap<String, DeviceProfile>,
}

// ---------------------------------------------------------------------------
// 进程级共享状态收拢（HUB）。
//
// 此前散为 4 个顶层 static（DEVICE_STORE / EMU_TARGET / UI_TAKEOVER /
// CAPTURE），现收拢进一个 const 构造的 Hub：单一入口、生命周期一致，
// 且测试可用 [`reset_hub`] 归零后驱动 press 全路径（mock sink + 捕获
// 流程），不再需要拉起 gilrs 线程。lib.rs 的 CONFIG 是宿主注入的运行
// 配置，语义不同，保持独立。
// ---------------------------------------------------------------------------

struct Hub {
    /// 每物理手柄的档案持久层（反转/标签/连发/死区，无 ROM 也可用）。
    device_store: Mutex<DeviceStore>,
    /// 设备档案是否已从磁盘懒加载（进程内一次）。
    store_loaded: std::sync::atomic::AtomicBool,
    /// 当前输入落点（生命周期语义见下方 set_target 的注释）。
    emu_target: Mutex<Option<Arc<dyn PadSink>>>,
    /// UI modal 接管镜像（导航控件吞键开关）。
    ui_takeover: std::sync::atomic::AtomicBool,
    /// 测试台测试模式：开启期间手柄按键不落任何落点。
    bench_capture: std::sync::atomic::AtomicBool,
    /// 待消费的按键捕获（一次最多一个）。
    capture: Mutex<Option<PadCapture>>,
}

static HUB: Hub = Hub {
    device_store: Mutex::new(DeviceStore {
        devices: std::collections::BTreeMap::new(),
    }),
    store_loaded: std::sync::atomic::AtomicBool::new(false),
    emu_target: Mutex::new(None),
    ui_takeover: std::sync::atomic::AtomicBool::new(false),
    bench_capture: std::sync::atomic::AtomicBool::new(false),
    capture: Mutex::new(None),
};

/// 测试专用：把 HUB 归零（落点/捕获/接管清空、设备档案标记未加载），
/// 配合测试级串行锁隔离用例。
#[cfg(test)]
fn reset_hub() {
    *HUB.emu_target.lock().unwrap() = None;
    *HUB.capture.lock().unwrap() = None;
    HUB.ui_takeover
        .store(false, std::sync::atomic::Ordering::Relaxed);
    HUB.bench_capture
        .store(false, std::sync::atomic::Ordering::Relaxed);
    *HUB.device_store.lock().unwrap() = DeviceStore::default();
    HUB.store_loaded
        .store(false, std::sync::atomic::Ordering::Relaxed);
}

fn device_store_path() -> Option<PathBuf> {
    bindings::keys_dir_path("gamepad-devices.json")
}

fn device_store() -> &'static Mutex<DeviceStore> {
    // 磁盘懒加载保持进程内一次（此前经 DEVICE_STORE 的 get_or_init）。
    if !HUB
        .store_loaded
        .swap(true, std::sync::atomic::Ordering::SeqCst)
    {
        let store = device_store_path()
            .and_then(|path| std::fs::read(path).ok())
            .and_then(|bytes| serde_json::from_slice::<DeviceStore>(&bytes).ok())
            .unwrap_or_default();
        *HUB.device_store.lock().unwrap() = store;
    }
    &HUB.device_store
}

fn save_device_store(store: &DeviceStore) {
    if let Some(path) = device_store_path() {
        bindings::write_json(&path, store, "手柄设备设置");
    }
}

fn store_profile(device: Option<&str>) -> DeviceProfile {
    device_store()
        .lock()
        .unwrap()
        .devices
        .get(device.unwrap_or(""))
        .cloned()
        .unwrap_or_default()
}

fn store_invert(device: Option<&str>) -> Option<AxisInvert> {
    store_profile(device).invert
}

/// Inversion for a device (falls back through the shared layer).
pub fn device_invert(device: Option<&str>) -> AxisInvert {
    store_invert(device).unwrap_or_default()
}

/// Write inversion for a device, persist.
pub fn set_device_invert(device: Option<&str>, invert: AxisInvert) {
    let mut store = device_store().lock().unwrap();
    store
        .devices
        .entry(device.unwrap_or("").to_string())
        .or_default()
        .invert = Some(invert);
    save_device_store(&store);
}

/// Custom label for a control under a device (shared layer fallback).
pub fn device_label(device: Option<&str>, control: &str) -> Option<String> {
    store_profile(device).labels.get(control).cloned()
}

/// Autofire rate in Hz for a device (default 15, clamped 5-30).
pub fn device_turbo_rate(device: Option<&str>) -> f32 {
    store_profile(device)
        .turbo_rate
        .map_or(15.0, |r| r.clamp(5, 30) as f32)
}

/// Write the autofire rate for a device, persist.
pub fn set_device_turbo_rate(device: Option<&str>, rate_hz: u8) {
    let mut store = device_store().lock().unwrap();
    store
        .devices
        .entry(device.unwrap_or("").to_string())
        .or_default()
        .turbo_rate = Some(rate_hz.clamp(5, 30));
    save_device_store(&store);
}

/// Left-stick deadzone for a device (default 0.4, clamped 0.05-0.5).
pub fn device_deadzone(device: Option<&str>) -> f32 {
    store_profile(device)
        .deadzone
        .map_or(0.4, |d| (d as f32 / 100.0).clamp(0.05, 0.5))
}

/// Write the deadzone for a device, persist.
pub fn set_device_deadzone(device: Option<&str>, deadzone: f32) {
    let mut store = device_store().lock().unwrap();
    store
        .devices
        .entry(device.unwrap_or("").to_string())
        .or_default()
        .deadzone = Some((deadzone.clamp(0.05, 0.5) * 100.0).round() as u8);
    save_device_store(&store);
}

/// Rename a control under a device (`None` clears), persist.
pub fn set_device_label(device: Option<&str>, control: &str, label: Option<&str>) {
    let mut store = device_store().lock().unwrap();
    let labels = &mut store
        .devices
        .entry(device.unwrap_or("").to_string())
        .or_default()
        .labels;
    match label {
        Some(name) => {
            labels.insert(control.to_string(), name.to_string());
        }
        None => {
            labels.remove(control);
        }
    }
    save_device_store(&store);
}

/// Which stick axes read inverted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AxisInvert {
    #[serde(default)]
    pub lx: bool,
    #[serde(default)]
    pub ly: bool,
    #[serde(default)]
    pub rx: bool,
    #[serde(default)]
    pub ry: bool,
}

/// Per-device settings layered over the console defaults. `None`/missing
/// fields fall back to the top-level config.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceProfile {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    bindings: Vec<PadBinding>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    stick_as_dpad: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    invert: Option<AxisInvert>,
    /// Autofire rate in Hz (GamePadStudio-style TURBO_RATE_RANGE 5-30).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    turbo_rate: Option<u8>,
    /// Left-stick deadzone before a direction counts (0.05-0.5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    deadzone: Option<u8>,

    /// Custom control names (control id → display label), persisted.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    labels: BTreeMap<String, String>,
}

const EVENT_LOG_CAP: usize = 16;

/// Live gamepad state published by the service for the debug page: connected
/// pads, held controls, analog levels, both sticks and the raw event stream
/// (for diagnosing button conflicts / missing mappings).
/// Per-device static-ish info reported by the backend.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PadInfo {
    /// Stable hardware key (usb-VID:PID / uuid).
    pub key: String,
    pub name: String,
    /// Battery state, human-readable ("有线" / "放电 80%" / "未知" …).
    pub power: String,
    /// Whether the backend can drive the force-feedback motors here.
    pub rumble: bool,
}

#[derive(Debug, Clone, Default)]
pub struct PadLive {
    /// `(gilrs id, name, device key)` of connected pads.
    pub connected: Vec<(usize, String, String)>,
    /// Backend-reported info per pad (battery, rumble support), keyed by id.
    pub info: Vec<(usize, PadInfo)>,
    /// Current pad→player assignment (mirrors the service selection).
    pub selection: [Option<usize>; 2],
    /// Named controls currently held, across all pads.
    pub pressed: Vec<String>,
    /// Analog level (0.0-1.0) per control, for controls with travel
    /// (triggers, and face buttons on backends that report values).
    pub values: Vec<(String, f32)>,
    /// Left stick, raw axis values.
    pub left_stick: (f32, f32),
    /// Right stick, raw axis values.
    pub right_stick: (f32, f32),
    /// Last raw events, newest last (capped).
    pub events: Vec<String>,
}

/// The always-on gamepad service: one gilrs context, one polling thread.
pub struct PadService {
    live: Arc<Mutex<PadLive>>,
    /// Which connected pad (raw gilrs id) drives which player; `None` = no
    /// pad assigned. Pads are auto-assigned to free slots on connect.
    selection: Arc<Mutex<[Option<usize>; 2]>>,
    /// Mirror of the active inversion settings, for the event thread to read
    /// cheaply (and with no emulator running).
    invert: Arc<Mutex<AxisInvert>>,
    /// Last-seen battery-cache seq, so refreshed levels are pushed into the
    /// live info exactly once per cache change.
    power_seq: std::sync::atomic::AtomicU64,
}

static SERVICE: OnceLock<PadService> = OnceLock::new();

/// The app's gamepad service, started on first use (cheap; no ROM needed).
pub fn service() -> &'static PadService {
    SERVICE.get_or_init(PadService::start)
}

/// 手柄输入落点抽象：gilrs 线程把翻译后的控件事件应用到「当前游戏」。
/// 手柄服务侧的策略（绑定捕获、动作热键优先、mode 键呼出暂停菜单、
/// 导航控件吞键）都在本模块；落点只需实现「怎么把一条事件写进游戏
/// 状态」。anyemu 的实现是 [`EmuSink`]（包住 [`crate::emu::EmuState`]）；
/// 其他宿主（测试台 / 下游前端）实现同一 trait 即可复用整个手柄服务。
pub trait PadSink: Send + Sync + 'static {
    /// 游戏已加载或加载失败（决定 mode 键是否呼出暂停菜单、导航控件
    /// 是否吞键）。
    fn game_present(&self) -> bool;
    /// 游戏是否处于暂停（暂停菜单可见时导航控件归 UI）。
    fn paused(&self) -> bool;
    /// mode/Home 键呼出暂停菜单（主机式 takeover）。
    fn pause_for_menu(&self);
    /// 应用一批用户动作（暂停/静音/截图等热键命中）。
    fn run_actions(&self, actions: &[String]);
    /// 按住型动作通道（「倒带」「加速」这类按住生效、松开还原的动作）：
    /// 按下开始、松开结束，两端都在 [`press`] 里消费——不落游戏键、
    /// 不走 [`Self::run_actions`] 的开关语义。`action` = 动作 id（宿主
    /// 动作表的 key）。默认 no-op（宿主不接即无此动作）。
    fn set_hold_action(&self, _action: &str, _pressed: bool) {}
    /// 该控件的动作绑定（`device` = 控件所属手柄的硬件 key）。动作优先
    /// 于游戏按键——查表策略在宿主（anyemu 的 hotkeys 模块），服务侧
    /// 不认识动作表。
    fn actions_for(&self, device: Option<&str>, control: &str) -> Vec<String>;
    /// 按键捕获命中：把控件写进该按钮的手柄映射。
    fn capture_binding(&self, player: usize, button: &str, control: &str, turbo: bool);
    /// 应用一条控件 press/release 到所有命中的玩家绑定。
    fn apply_control(&self, control: &str, pressed: bool, assigned: &[usize]);
    /// 左摇杆事件：模拟轴直通或十字键折算（反转/死区/暂停释放策略由
    /// 实现自决）。`held_dirs` 是该 pad 的十字折算基线，跨事件保持，
    /// 释放时由实现写回 false。
    fn apply_stick(&self, x: f32, y: f32, assigned: &[usize], held_dirs: &mut [bool; 4]);
    /// 右摇杆事件（归一化轴值，是否消费由实现自决）。多数数字平台无
    /// 游戏语义；Flash 用它做可选的虚拟鼠标源。默认 no-op。
    fn apply_right_stick(&self, _x: f32, _y: f32, _assigned: &[usize]) {}
    /// 当前生效的轴反转设置（无 ROM 时调试页的摇杆显示镜像）。
    fn invert(&self) -> AxisInvert;
    /// 落点是否仍指向活着的游戏。EmuSink 持 Weak，游戏关闭后返回
    /// false——服务侧据此回退到无 ROM 的设备档案镜像，否则过期落点
    /// 会用默认值（无反转）永久遮蔽真实配置。
    fn is_alive(&self) -> bool {
        true
    }
    /// 同步活动设备档案（自动分配换 pad 时重载映射）。返回是否发生
    /// 重载；`None` = 该主机的默认档案。
    fn sync_device_profile(&self, device: Option<&str>) -> bool;
}

/// 当前接收输入的落点。注册表持有强引用——「游戏关闭后自动失效」的
/// 生命周期语义由落点自己实现（内部持 Weak，宿主的 Emulator 关闭时
/// Weak 失效，落点方法安静退化），注册表只留一个轻量对象，不会延长
/// 游戏状态的生命周期。
/// Point the gamepad service at a running emulator's input sink.
pub fn set_target(sink: Arc<dyn PadSink>) {
    *HUB.emu_target.lock().unwrap() = Some(Arc::clone(&sink));
}

fn target() -> Option<Arc<dyn PadSink>> {
    HUB.emu_target.lock().unwrap().clone()
}

/// Update the UI-modal takeover mirror (called from the UI poll loop).
/// While set, navigation controls are swallowed so panel input never leaks
/// into the (running) game.
pub fn set_ui_takeover(on: bool) {
    HUB.ui_takeover
        .store(on, std::sync::atomic::Ordering::Relaxed);
}

/// 测试台的测试模式开关（宿主 UI 轮询里每帧同步）。开启期间手柄按键只给
/// 测试台看：按下与松开都不落任何落点——不触发动作热键、不进按住通道、
/// 不落游戏键。设置页可以盖在暂停的游戏上，试按键不能把游戏里的动作带出来。
pub fn set_bench_capture(on: bool) {
    HUB.bench_capture
        .store(on, std::sync::atomic::Ordering::Relaxed);
}

/// What the next physical pad press should capture into (the settings
/// pages' "press any button…" flow). Service-level so captures work with no
/// emulator running — there is exactly one pending capture at a time, and
/// the UI mirrors read [`pending_capture`] to detect consumption.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PadCapture {
    /// Bind the pressed control to this game button.
    Button {
        player: usize,
        button: String,
        turbo: bool,
    },
    /// Bind the pressed control to this mappable action (`device` is the
    /// edit-target hardware key, "" = the shared actions file).
    Action { action: String, device: String },
    /// Bind the pressed control to this UI-nav semantic（padnav 自有数据，
    /// 直接写 ui_nav 配置）。
    UiNav { semantic: String },
}

/// Request a capture: the next pad press binds into the capture's target.
pub fn begin_capture(capture: PadCapture) {
    *HUB.capture.lock().unwrap() = Some(capture);
}

/// Cancel any pending capture.
pub fn cancel_capture() {
    *HUB.capture.lock().unwrap() = None;
}

/// The pending capture, if any (UI change detection: cleared = consumed).
pub fn pending_capture() -> Option<PadCapture> {
    HUB.capture.lock().unwrap().clone()
}

fn take_capture() -> Option<PadCapture> {
    HUB.capture.lock().unwrap().take()
}

/// The hardware key of the pad assigned to player 1 (drives which actions
/// file keyboard hotkeys resolve against).
pub fn active_device_key() -> Option<String> {
    let live = service().live();
    live.selection[0].and_then(|gid| {
        live.connected
            .iter()
            .find(|(g, _, _)| *g == gid)
            .map(|(_, _, k)| k.clone())
    })
}

/// The printed face-button labels of the player-1 pad for the UI nav
/// semantics (确认 = south 位置, 返回 = east 位置, 详情 = north 位置):
/// Switch-layout pads print B/A/X there (west = Y), Xbox prints A/B/Y
/// (west = X), PlayStation prints ✕/○/△ (west = □). `None` when no pad
/// is assigned (hint bars fall back to keyboard wording).
pub fn face_labels() -> Option<(&'static str, &'static str, &'static str)> {
    let live = service().live();
    let gid = live.selection[0]?;
    let name = live
        .info
        .iter()
        .find(|(g, _)| *g == gid)
        .map(|(_, i)| i.name.clone())?;
    Some(match layout_kind(&name) {
        "switch" => ("B", "A", "X"),
        "ps" => ("✕", "○", "△"),
        _ => ("A", "B", "Y"),
    })
}

/// The printed label of the west face button (管理菜单位置) for the
/// player-1 pad: Switch west = Y, Xbox west = X, PlayStation west = □.
/// `None` when no pad is assigned.
pub fn west_label() -> Option<&'static str> {
    let live = service().live();
    let gid = live.selection[0]?;
    let name = live
        .info
        .iter()
        .find(|(g, _)| *g == gid)
        .map(|(_, i)| i.name.clone())?;
    Some(match layout_kind(&name) {
        "switch" => "Y",
        "ps" => "□",
        _ => "X",
    })
}

impl PadService {
    fn start() -> Self {
        let live = Arc::new(Mutex::new(PadLive::default()));
        let selection = Arc::new(Mutex::new([None; 2]));
        let service = Self {
            live: Arc::clone(&live),
            selection: Arc::clone(&selection),
            invert: Arc::new(Mutex::new(AxisInvert::default())),
            power_seq: Default::default(),
        };
        let mut gilrs = match Gilrs::new() {
            Ok(g) => g,
            Err(e) => {
                eprintln!("手柄不可用: {e}");
                return service;
            }
        };
        report_connected(&gilrs, &live, &selection, &service.invert);
        let invert_mirror = Arc::clone(&service.invert);
        let spawned = std::thread::Builder::new()
            .name("gamepad".into())
            .spawn(move || {
                let mut pads: std::collections::HashMap<GamepadId, PadPollState> =
                    std::collections::HashMap::new();
                // `next_event` is a non-blocking poll: keep polling forever,
                // sleeping between idle passes.
                loop {
                    while let Some(ev) = gilrs.next_event() {
                        handle_event(&mut gilrs, &live, &selection, &invert_mirror, ev, &mut pads);
                    }
                    std::thread::sleep(std::time::Duration::from_millis(2));
                }
            });
        if let Err(e) = spawned {
            eprintln!("手柄线程启动失败: {e}");
        }
        service
    }

    /// Snapshot of the live state for rendering.
    pub fn live(&self) -> PadLive {
        self.live.lock().unwrap().clone()
    }

    /// How many pads are connected. Cheap enough to call every frame.
    pub fn connected_count(&self) -> usize {
        self.live.lock().map_or(0, |live| live.connected.len())
    }

    /// Assign a connected pad to a player (`None` = unassign).
    pub fn select(&self, player: usize, pad_id: Option<usize>) {
        if player < 2 {
            self.selection.lock().unwrap()[player] = pad_id;
            if let Ok(mut live) = self.live.lock() {
                live.selection = *self.selection.lock().unwrap();
            }
            if player == 0 {
                let key = pad_id.and_then(|gid| {
                    self.live.lock().ok().and_then(|live| {
                        live.connected
                            .iter()
                            .find(|(g, _, _)| *g == gid)
                            .map(|(_, _, k)| k.clone())
                    })
                });
                if let Ok(mut mirror) = self.invert.lock() {
                    *mirror = device_invert(key.as_deref());
                }
            }
        }
    }

    /// Current pad→player assignment.
    pub fn selection(&self) -> [Option<usize>; 2] {
        *self.selection.lock().unwrap()
    }

    /// Update the inversion mirror (call whenever the persisted config
    /// changes or a different device profile activates).
    pub fn set_invert(&self, inv: AxisInvert) {
        *self.invert.lock().unwrap() = inv;
    }

    /// Push newly-cached battery levels into the live pad info. Called from
    /// the UI poll (the ObjC side of battery refresh stays on the main
    /// thread); a no-op until the configured [`crate::BatteryProvider`]
    /// reports a new cache seq.
    pub fn refresh_power_lines(&self) {
        let Some(battery) = config().battery.clone() else {
            return;
        };
        let seq = battery.seq();
        if seq == self.power_seq.load(std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        self.power_seq
            .store(seq, std::sync::atomic::Ordering::Relaxed);
        let connected = self
            .live
            .lock()
            .map(|live| live.connected.len())
            .unwrap_or(0);
        if let Ok(mut live) = self.live.lock() {
            for (_, pad) in live.info.iter_mut() {
                match battery.power_line(&pad.name, connected) {
                    Some(line) => pad.power = line,
                    // 读不到就写明原因；原因没了（比如蓝牙又打开）回到「未知」，
                    // 不留着过期的提示。
                    None => match battery.permission_hint() {
                        Some(hint) => pad.power = hint,
                        None if pad.power.starts_with("蓝牙") => pad.power = "电量未知".into(),
                        None => {}
                    },
                }
            }
        }
    }

    /// The inversion mirror.
    pub fn invert(&self) -> AxisInvert {
        *self.invert.lock().unwrap()
    }
}

/// Activate the assigned player-1 pad's device profile and sync the
/// inversion mirror. Needed at emulator startup: the auto-activation in
/// `report_connected` only fires on Connected events, so a pad that was
/// already connected before the app launched never activates its profile.
pub fn sync_active_device_from_selection() {
    let Some(sink) = target().filter(|sink| sink.is_alive()) else {
        return;
    };
    let live = service().live();
    let want = live.selection[0].and_then(|gid| {
        live.connected
            .iter()
            .find(|(g, _, _)| *g == gid)
            .map(|(_, _, k)| k.clone())
    });
    if sink.sync_device_profile(want.as_deref()) {
        log(
            "DEBUG",
            &format!(
                "device profile: synced want={want:?} invert={:?}",
                sink.invert()
            ),
        );
    }
    sync_invert_from_state();
}

/// Push the emulator's effective inversion into the service mirror.
pub fn sync_invert_from_state() {
    // 死落点不回写：EmuSink 在游戏关闭后 invert() 退化为默认值，
    // 写进镜像会把设备档案里的真实反转配置抹掉。
    if let Some(sink) = target().filter(|sink| sink.is_alive()) {
        service().set_invert(sink.invert());
    }
}
