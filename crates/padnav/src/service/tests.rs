use super::*;

fn acts(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

// —— decide_press：策略链优先级 ——

/// 按住型动作（倒带）压倒一切开关语义：按下不进 run_actions。
#[test]
fn rewind_press_beats_actions() {
    let a = acts(&["rewind", "save_state"]);
    assert_eq!(
        decide_press("lt", true, &a, false, false, true),
        PressDecision::HoldAction("rewind")
    );
}

/// 倒带的释放同样被消费（幽灵按压防护：释放不得落进 apply_control）。
#[test]
fn rewind_release_is_consumed() {
    let a = acts(&["rewind"]);
    assert_eq!(
        decide_press("lt", false, &a, false, false, true),
        PressDecision::HoldAction("rewind")
    );
}

/// 新按住型动作（加速）与倒带同通道：按下/松开都进 HoldAction，
/// 不进开关语义。
#[test]
fn ff_hold_press_is_hold_action() {
    let a = acts(&["ff_hold"]);
    assert_eq!(
        decide_press("lb", true, &a, false, false, true),
        PressDecision::HoldAction("ff_hold")
    );
    assert_eq!(
        decide_press("lb", false, &a, false, false, true),
        PressDecision::HoldAction("ff_hold")
    );
}

/// 绑定了动作的控件按下不再驱动玩法；释放则照常透传到游戏键
/// （按住保存键期间松开，不能让游戏读到幽灵按压以外的副作用——
/// 开关动作只在按下沿触发）。
#[test]
fn action_press_consumed_release_passes() {
    let a = acts(&["save_state"]);
    assert_eq!(
        decide_press("lb", true, &a, false, false, true),
        PressDecision::Actions
    );
    assert_eq!(
        decide_press("lb", false, &a, false, false, true),
        PressDecision::ApplyControl
    );
}

/// mode 键：游戏进行中（未暂停 + 有游戏 + 未被 UI 接管）呼出菜单。
#[test]
fn mode_opens_pause_menu_mid_game() {
    assert_eq!(
        decide_press("mode", true, &[], false, false, true),
        PressDecision::OpenPauseMenu
    );
}

/// mode 键不呼出的情形：无游戏 / 已暂停（再按 = 继续，由 UI 处理）/
/// UI 已接管。
#[test]
fn mode_blocked_without_game_or_when_paused() {
    assert_eq!(
        decide_press("mode", true, &[], false, false, false),
        PressDecision::ApplyControl
    );
    assert_eq!(
        decide_press("mode", true, &[], false, true, true),
        PressDecision::SwallowedByUi // mode 在 UI_CONTROLS 里，菜单期间吞
    );
    assert_eq!(
        decide_press("mode", true, &[], true, false, true),
        PressDecision::SwallowedByUi
    );
}

/// UI 接管/暂停期间：导航控件吞掉，非导航控件（游戏键如 select）
/// 照常落到游戏——暂停画面仍需可交互的游戏输入（如 ROM 菜单）。
#[test]
fn takeover_swallows_nav_controls_only() {
    assert_eq!(
        decide_press("south", true, &[], true, false, true),
        PressDecision::SwallowedByUi
    );
    assert_eq!(
        decide_press("select", true, &[], true, false, true),
        PressDecision::ApplyControl
    );
    // 暂停但无游戏（错误画面）时不吞：UI_CONTROLS 判据含 game_present。
    assert_eq!(
        decide_press("south", true, &[], false, true, false),
        PressDecision::ApplyControl
    );
}

/// 释放事件永远透传：菜单打开时按住的键松开要干净地结束（同键盘
/// modal 路径的契约）。
#[test]
fn release_always_applies() {
    assert_eq!(
        decide_press("south", false, &[], true, true, true),
        PressDecision::ApplyControl
    );
}

// —— hysteresis_edge：模拟量滞回 ——

#[test]
fn hysteresis_enter_and_exit_thresholds() {
    // > 0.2 进入；< 0.1 退出；中间区（0.1~0.2）保持现状。
    assert_eq!(hysteresis_edge(false, 0.25), Some(true));
    assert_eq!(hysteresis_edge(false, 0.15), None); // 中间区不进入
    assert_eq!(hysteresis_edge(true, 0.15), None); // 中间区不退出
    assert_eq!(hysteresis_edge(true, 0.05), Some(false));
    assert_eq!(hysteresis_edge(false, 0.05), None);
    assert_eq!(hysteresis_edge(true, 0.25), None); // 已按下保持
}
