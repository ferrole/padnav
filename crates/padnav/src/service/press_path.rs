//! 手柄事件 → 控件按下/松开的处理链：轮询状态、连接上报、按压判定与 UI 动作分发。

use super::*;

/// gilrs `Button` → our control id (standard-layout names).
fn button_name(b: GButton) -> Option<&'static str> {
    Some(match b {
        GButton::South => "south",
        GButton::East => "east",
        GButton::North => "north",
        GButton::West => "west",
        GButton::LeftTrigger => "lt",
        GButton::LeftTrigger2 => "lt2",
        GButton::RightTrigger => "rt",
        GButton::RightTrigger2 => "rt2",
        GButton::Select => "select",
        GButton::Start => "start",
        GButton::LeftThumb => "lthumb",
        GButton::RightThumb => "rthumb",
        GButton::C => "c",
        GButton::Z => "z",
        GButton::Mode => "mode",
        GButton::DPadUp => "dpad-up",
        GButton::DPadDown => "dpad-down",
        GButton::DPadLeft => "dpad-left",
        GButton::DPadRight => "dpad-right",
        _ => return None,
    })
}

/// Control id for a button event. Anything beyond the known standard set
/// (extra M-buttons, paddles, hotkeys on modern pads) becomes a stable
/// dynamic id from its raw event code — detectable, bindable, persistable.
fn control_id(b: GButton, code: gilrs::ev::Code) -> String {
    button_name(b).map_or_else(|| format!("code-{}", code.into_u32()), str::to_string)
}

const TRIGGERS: [GButton; 4] = [
    GButton::LeftTrigger2,
    GButton::RightTrigger2,
    GButton::LeftTrigger,
    GButton::RightTrigger,
];

/// Per-pad poll state: stick positions and the d-pad directions derived from
/// the left stick, analog-trigger pressed states, and controls held
/// (standard or dynamic ids).
#[derive(Default)]
pub(super) struct PadPollState {
    x: f32,
    y: f32,
    rx: f32,
    ry: f32,
    dirs: [bool; 4],             // left, right, up, down
    trig: [bool; 4],             // lt2, rt2, lt, rt
    pressed: Vec<String>,        // control ids currently held (edge-detection source)
    trig_ids: [&'static str; 4], // control id per TRIGGERS entry
}

/// Refresh the connected-pad list in the live state. Newly connected pads are
/// auto-assigned to the first free player slot; disconnected pads release
/// their slot.
pub(super) fn report_connected(
    gilrs: &Gilrs,
    live: &Arc<Mutex<PadLive>>,
    selection: &Mutex<[Option<usize>; 2]>,
    invert_mirror: &Mutex<AxisInvert>,
) {
    let mut connected = Vec::new();
    let mut info = Vec::new();
    let pad_count = gilrs.gamepads().count();
    for (gid, pad) in gilrs.gamepads() {
        let gid = usize::from(gid);
        let key = device_key(gilrs, gid);
        let name = pad.name().to_string();
        connected.push((gid, name.clone(), key.clone()));
        // macOS: gilrs reports Unknown unconditionally; prefer the Game
        // Controller framework cache when it can attribute a level. When
        // neither has data, surface the Bluetooth permission/power reason
        // instead of a bare "电量未知".
        let battery = config().battery.clone();
        let power = battery
            .as_ref()
            .and_then(|b| b.power_line(&name, pad_count))
            .or_else(|| battery.as_ref().and_then(|b| b.permission_hint()))
            .unwrap_or_else(|| match pad.power_info() {
                gilrs::PowerInfo::Unknown => "电量未知".to_string(),
                gilrs::PowerInfo::Wired => "有线供电".to_string(),
                gilrs::PowerInfo::Charged => "已充满".to_string(),
                gilrs::PowerInfo::Charging(p) => format!("充电中 {p}%"),
                gilrs::PowerInfo::Discharging(p) => format!("电池 {p}%"),
            });
        info.push((
            gid,
            PadInfo {
                key,
                name,
                power,
                rumble: pad.is_ff_supported(),
            },
        ));
    }
    let mut sel = selection.lock().unwrap();
    let known: Vec<usize> = connected.iter().map(|(gid, _, _)| *gid).collect();
    // Release slots whose pad is gone.
    for slot in sel.iter_mut() {
        if slot.is_some_and(|id| !known.contains(&id)) {
            *slot = None;
        }
    }
    // Auto-assign new pads to the first free slot.
    for gid in known {
        if sel.iter().all(|s| *s != Some(gid))
            && let Some(free) = sel.iter().position(|s| s.is_none())
        {
            sel[free] = Some(gid);
        }
    }

    let sel_snapshot = *sel;
    drop(sel);
    if let Ok(mut live) = live.lock() {
        live.connected = connected;
        live.info = info;
        live.selection = sel_snapshot;
    }
    // Keep the no-ROM inversion mirror in step with the assigned pad's
    // device profile: the debug page's stick display reads this mirror until
    // an emulator takes over, so it must not wait for a ROM load.
    {
        let active = sel_snapshot[0].map(|gid| device_key(gilrs, gid));
        if let Ok(mut mirror) = invert_mirror.lock() {
            *mirror = device_invert(active.as_deref());
        }
    }
    // Keep the emulator's active device profile in step with the auto
    // assignment (player 1's pad) — keyed by hardware id.
    if let Some(sink) = target().filter(|sink| sink.is_alive()) {
        let want = sel_snapshot[0].map(|gid| device_key(gilrs, gid));
        sink.sync_device_profile(want.as_deref());
        // 直接写镜像，不走 sync_invert_from_state()——本函数会在
        // PadService::start（OnceLock 初始化闭包）内被调用，那里再
        // 调 service() 是重入，会永久死锁。
        if let Ok(mut mirror) = invert_mirror.lock() {
            *mirror = sink.invert();
        }
    }
}

fn push_event(live: &Mutex<PadLive>, line: String) {
    if let Ok(mut live) = live.lock() {
        live.events.push(line);
        if live.events.len() > EVENT_LOG_CAP {
            let overflow = live.events.len() - EVENT_LOG_CAP;
            live.events.drain(0..overflow);
        }
    }
}

fn set_value(live: &Mutex<PadLive>, name: &str, value: f32) {
    if let Ok(mut live) = live.lock() {
        let value = value.clamp(0.0, 1.0);
        if let Some(slot) = live.values.iter_mut().find(|(n, _)| n == name) {
            slot.1 = value;
        } else {
            live.values.push((name.to_string(), value));
            live.values.sort_by(|a, b| a.0.cmp(&b.0));
        }
    }
}

pub(super) fn handle_event(
    gilrs: &mut Gilrs,
    live: &Arc<Mutex<PadLive>>,
    selection: &Mutex<[Option<usize>; 2]>,
    invert_mirror: &Mutex<AxisInvert>,
    ev: gilrs::Event,
    pads: &mut std::collections::HashMap<GamepadId, PadPollState>,
) {
    // Debug stream: every raw event, so unmapped buttons (which arrive as
    // `Unknown` and are otherwise dropped) stay visible for diagnosis.
    push_event(live, format!("{:?}", ev.event));
    let dev_key = device_key(gilrs, usize::from(ev.id));
    // Players this pad drives; an unassigned pad only feeds the debug page.
    let assigned: Vec<usize> = {
        let sel = selection.lock().unwrap();
        (0..2)
            .filter(|&p| sel[p] == Some(usize::from(ev.id)))
            .collect()
    };
    // 输入落点（无 ROM 时为 None：按键只进调试页）。
    let sink = target();
    match ev.event {
        EventType::Connected => report_connected(gilrs, live, selection, invert_mirror),
        EventType::Disconnected => {
            pads.remove(&ev.id);
            report_connected(gilrs, live, selection, invert_mirror);
            publish_pressed(pads, live);
        }
        // Edge detection is centralized on `pad.pressed`: a physical press
        // may arrive as ButtonPressed AND as a ButtonChanged value crossing
        // (many pads emit both streams) — only the transition INTO the set
        // dispatches, so toggle actions fire exactly once per press.
        EventType::ButtonPressed(b, code) => {
            let id = control_id(b, code);
            let first = {
                let pad = pads.entry(ev.id).or_default();
                if pad.pressed.contains(&id) {
                    false
                } else {
                    pad.pressed.push(id.clone());
                    true
                }
            };
            set_value(live, &id, 1.0);
            publish_pressed(pads, live);
            if first {
                press(&id, true, &assigned, &dev_key);
            }
        }
        EventType::ButtonReleased(b, code) => {
            let id = control_id(b, code);
            if let Some(pad) = pads.get_mut(&ev.id) {
                pad.pressed.retain(|n| *n != id);
            }
            set_value(live, &id, 0.0);
            publish_pressed(pads, live);
            press(&id, false, &assigned, &dev_key);
        }
        // Analog controls arrive as value streams: track the travel for the
        // debug page, and cross the press threshold for triggers and dynamic
        // controls (raw codes — e.g. unmapped L2/R2) with hysteresis.
        EventType::ButtonChanged(b, value, code) => {
            let id = control_id(b, code);
            set_value(live, &id, value);
            let is_trigger = TRIGGERS.iter().position(|t| *t == b);
            let pad = pads.entry(ev.id).or_default();
            let was = pad.pressed.contains(&id);
            match hysteresis_edge(was, value) {
                Some(true) => {
                    pad.pressed.push(id.clone());
                    if let Some(idx) = is_trigger {
                        pad.trig[idx] = true;
                        pad.trig_ids[idx] = button_name(b).unwrap_or("");
                    }
                    publish_pressed(pads, live);
                    press(&id, true, &assigned, &dev_key);
                }
                Some(false) => {
                    pad.pressed.retain(|n| *n != id);
                    if let Some(idx) = is_trigger {
                        pad.trig[idx] = false;
                    }
                    publish_pressed(pads, live);
                    press(&id, false, &assigned, &dev_key);
                }
                None => {}
            }
        }
        EventType::AxisChanged(Axis::LeftStickX, value, _) => {
            let pad = pads.entry(ev.id).or_default();
            pad.x = value;
            let shown = apply_invert(value, true, false);
            if let Ok(mut live) = live.lock() {
                live.left_stick.0 = shown;
            }
            if let Some(sink) = &sink {
                sink.apply_stick(pad.x, pad.y, &assigned, &mut pad.dirs);
            }
        }
        EventType::AxisChanged(Axis::LeftStickY, value, _) => {
            let pad = pads.entry(ev.id).or_default();
            pad.y = value;
            let shown = apply_invert(value, false, true);
            if let Ok(mut live) = live.lock() {
                live.left_stick.1 = shown;
            }
            if let Some(sink) = &sink {
                sink.apply_stick(pad.x, pad.y, &assigned, &mut pad.dirs);
            }
        }
        EventType::AxisChanged(Axis::RightStickX, value, _) => {
            let pad = pads.entry(ev.id).or_default();
            pad.rx = value;
            if let Ok(mut live) = live.lock() {
                live.right_stick.0 = apply_invert(value, true, false);
            }
            if let Some(sink) = &sink {
                sink.apply_right_stick(pad.rx, pad.ry, &assigned);
            }
        }
        EventType::AxisChanged(Axis::RightStickY, value, _) => {
            let pad = pads.entry(ev.id).or_default();
            pad.ry = value;
            if let Ok(mut live) = live.lock() {
                live.right_stick.1 = apply_invert(value, false, true);
            }
            if let Some(sink) = &sink {
                sink.apply_right_stick(pad.rx, pad.ry, &assigned);
            }
        }
        _ => {}
    }
}

/// Negate an axis value per the effective inversion settings. Reads the
/// console's pad map when an emulator is running (authoritative, per-device
/// profile), falling back to the service mirror so the debug page reflects
/// inversion with no ROM loaded.
fn apply_invert(value: f32, x: bool, y: bool) -> f32 {
    let inv = target()
        .filter(|sink| sink.is_alive())
        .map(|sink| sink.invert())
        .unwrap_or_else(|| service().invert());
    if (x && inv.lx) || (y && inv.ly) {
        -value
    } else {
        value
    }
}

/// Merge held controls across pads into the shared live state.
fn publish_pressed(
    pads: &std::collections::HashMap<GamepadId, PadPollState>,
    live: &Mutex<PadLive>,
) {
    let mut pressed: Vec<String> = pads
        .values()
        .flat_map(|p| p.pressed.iter().cloned())
        .collect();
    pressed.sort();
    pressed.dedup();
    if let Ok(mut live) = live.lock() {
        live.pressed = pressed;
    }
}

/// Controls the pause menu owns while it is visible: the gamepad thread
/// swallows them (the paused game must not receive them), and the UI layer
/// reads them as menu navigation instead. Order matches [`PAD_BUTTONS`]
/// positional semantics: south = 确认, east = 返回, north = 详情,
/// lt/rt = 内核切换, mode = 呼出/继续.
pub const UI_CONTROLS: &[&str] = &[
    "south",
    "east",
    "north",
    "west",
    "lt",
    "rt",
    "mode",
    "dpad-up",
    "dpad-down",
    "dpad-left",
    "dpad-right",
];

/// `press` 策略链的判定结果（不含任何全局读取，纯函数可测——见
/// [`decide_press`] 与 `press_path_tests` 模块的全路径测试）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PressDecision {
    /// 按住型动作（倒带/加速）：按下开始、松开结束，两端都消费——释放
    /// 不得落进 apply_control（游戏键会读到一次幽灵按压），按下也不进
    /// run_actions（按住型动作不是开关）。携带动作 id（宿主动作表的
    /// key），[`press`] 据此调 [`PadSink::set_hold_action`]。
    HoldAction(&'static str),
    /// 开关型动作热键（优先于游戏键）：绑定动作的控件不再驱动玩法。
    Actions,
    /// mode 键（主机式 power 键）呼出暂停菜单。
    OpenPauseMenu,
    /// UI 接管/暂停菜单期间吞掉：导航控件归 UI，不漏进暂停的游戏。
    SwallowedByUi,
    /// 正常落到游戏按键。
    ApplyControl,
}

/// press 策略链的纯决策部分。优先级（从高到低）：按住型动作、开关动作、
/// mode 呼出、UI 吞键、游戏键。`takeover`/`paused`/`game_present`
/// 由调用方从全局读入，这里不碰任何 Mutex/Atomic。
/// 按住型动作表（按住生效、松开还原）：命中即走 [`PadSink::set_hold_action`]
/// 按住通道，不吃开关语义、不落游戏键。宿主动作表新增按住型动作时在
/// 这里登记 id（与服务侧策略一致：按住型压倒一切开关语义）。
const HOLD_ACTIONS: [&str; 2] = ["rewind", "ff_hold"];

pub(super) fn decide_press(
    pad_button: &str,
    pressed: bool,
    actions: &[String],
    takeover: bool,
    paused: bool,
    game_present: bool,
) -> PressDecision {
    for id in HOLD_ACTIONS {
        if actions.iter().any(|a| a == id) {
            return PressDecision::HoldAction(id);
        }
    }
    if pressed {
        if !actions.is_empty() {
            return PressDecision::Actions;
        }
        // 主机式 power 键：游戏进行中按下 = 呼出暂停菜单，再按 = 继续
        // （UI 侧处理 toggle）。「游戏已加载」的判据在 sink（game_present）。
        if pad_button == "mode" && !paused && game_present && !takeover {
            return PressDecision::OpenPauseMenu;
        }
        // 暂停菜单可见或 UI modal 打开时，导航控件归 UI 所有。
        if (takeover || (paused && game_present)) && UI_CONTROLS.contains(&pad_button) {
            return PressDecision::SwallowedByUi;
        }
    }
    PressDecision::ApplyControl
}

/// 模拟量按压的滞回边沿：value > 0.2 进入按下集合、value < 0.1 退出，
/// 中间区保持现状（防触发键临界值抖动）。返回 Some(true/false) = 进入/
/// 退出按下集合的转移。
pub(super) fn hysteresis_edge(was: bool, value: f32) -> Option<bool> {
    if !was && value > 0.2 {
        Some(true)
    } else if was && value < 0.1 {
        Some(false)
    } else {
        None
    }
}

/// Press / release every console button bound to `pad_button` on the players
/// this pad drives; while a capture is pending, the first pressed control
/// becomes the new binding (capture works from any pad, with or without a
/// running emulator). Action hotkeys take precedence over game buttons: a
/// control bound to an action no longer drives gameplay, so save/load on a
/// shoulder key never mangles a run. They fire regardless of player
/// assignment.
///
/// Host-style UI takeover: a `mode`（Home/Guide/power 键）press while a game
/// runs unpaused opens the pause menu; pressing it again resumes (the UI
/// side handles the toggle). `mode` 没有默认游戏绑定，不会抢占任何游戏
/// 按键；user-mapped actions still win. While the pause menu is visible,
/// the navigation controls are swallowed here so menu input never leaks
/// into the (paused) game. Release events always pass through, so a button
/// held when the menu opened is released cleanly — same contract as the
/// keyboard modal path.
pub(super) fn press(pad_button: &str, pressed: bool, assigned: &[usize], device: &str) {
    if pressed {
        // Consume the pending capture (button binding or action binding)
        // before anything else can react to the press.
        if let Some(capture) = take_capture() {
            match capture {
                PadCapture::Action { action, device } => {
                    // 动作表是宿主数据（无 ROM 也要能捕获），经 config 钩子
                    // 写回，服务侧不认识动作表。
                    (config().capture_action)(&action, &device, pad_button);
                }
                PadCapture::UiNav { semantic } => {
                    crate::ui_nav::rebind_ui_nav(&semantic, pad_button);
                }
                PadCapture::Button {
                    player,
                    button,
                    turbo,
                } => {
                    if let Some(sink) = target() {
                        sink.capture_binding(player, &button, pad_button, turbo);
                    }
                }
            }
            return;
        }
    }
    // 测试模式：按键只给测试台看，按下与松开都不往下发。
    if HUB.bench_capture.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let Some(sink) = target() else {
        return;
    };
    // This pad's own actions first, then the shared defaults (the action
    // table lives behind the sink — see `PadSink::actions_for`).
    let actions = sink.actions_for(Some(device), pad_button);
    match decide_press(
        pad_button,
        pressed,
        &actions,
        HUB.ui_takeover.load(std::sync::atomic::Ordering::Relaxed),
        sink.paused(),
        sink.game_present(),
    ) {
        PressDecision::HoldAction(action) => sink.set_hold_action(action, pressed),
        PressDecision::Actions => sink.run_actions(&actions),
        PressDecision::OpenPauseMenu => sink.pause_for_menu(),
        PressDecision::SwallowedByUi => {}
        PressDecision::ApplyControl => sink.apply_control(pad_button, pressed, assigned),
    }
}
