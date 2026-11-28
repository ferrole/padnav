//! 手柄 UI 导航的轮询驱动器：PadLive 快照 → nav 语义事件。
//!
//! GPUI 无关：宿主每帧（8ms 轮询循环即可）调用一次 [`PadNavDriver::poll`]，
//! 喂本帧按住的导航控件集合与一个上下文 token，拿回本帧要分发的 nav
//! 事件（`up` / `down` / `left` / `right` / `confirm` / `back` / `info` /
//! `menu` / `shoulder-left` / `shoulder-right` / `page-left` / `page-right`）。
//! 边沿检测、方向键长按重复（初始 400ms，之后每 140ms 一步）、上下文
//! 切换基线重建都在这里——此前这段逻辑长在 anyemu 的 GameView 里。
//!
//! nav 事件到界面动作的翻译（确认执行什么、返回关什么）是宿主的事：
//! see anyemu `ui/pad_nav.rs` 的 `pad_ui_dispatch`。

use std::time::{Duration, Instant};

use crate::service::PadLive;

/// 方向键长按重复的初始延迟。
pub const NAV_REPEAT_DELAY_MS: u64 = 400;
/// 方向键长按重复的步进间隔。
pub const NAV_REPEAT_STEP_MS: u64 = 140;

/// 手柄控件 id → UI 导航动作语义（位置语义：south 确认 / east 返回 /
/// north 详情 / west 管理菜单 / start·mode 菜单 / L1·R1 肩键 / L2·R2
/// 翻页）。左摇杆方向由 [`held_nav`] 折算成 `stick-*` 后统一走这里。
pub fn nav_of(control: &str) -> Option<&'static str> {
    Some(match control {
        "dpad-up" | "stick-up" => "up",
        "dpad-down" | "stick-down" => "down",
        "dpad-left" | "stick-left" => "left",
        "dpad-right" | "stick-right" => "right",
        "south" => "confirm",
        "east" => "back",
        "north" => "info",
        "west" => "manage",
        "start" | "mode" => "menu",
        // Select/Share：宿主的辅助面板聚焦开关（anyemu 库页聚焦插件
        // 停靠面板）。不用该语义的宿主自然忽略此事件。
        "select" => "panel",
        "lt" => "shoulder-left",
        "rt" => "shoulder-right",
        "lt2" => "page-left",
        "rt2" => "page-right",
        _ => return None,
    })
}

/// PadLive 快照 + 死区 → 本帧按住的导航语义集合（排序去重）。摇杆在
/// 死区内的方向不产生语义。
pub fn held_nav(live: &PadLive, deadzone: f32) -> Vec<&'static str> {
    // 动作键语义走可配置映射（ui_nav，JSON 持久化）；方向键在
    // ui_nav_semantic 里保持硬编码（通用惯例）
    let mut held: Vec<&'static str> = live
        .pressed
        .iter()
        .filter_map(|c| crate::ui_nav::ui_nav_semantic(c))
        .collect();
    let (sx, sy) = live.left_stick;
    for (nav, active) in [
        ("left", sx < -deadzone),
        ("right", sx > deadzone),
        ("up", sy < -deadzone),
        ("down", sy > deadzone),
    ] {
        if active {
            held.push(nav);
        }
    }
    held.sort_unstable();
    held.dedup();
    held
}

/// 上下文切换时把「此刻按住的控件」计入基线：呼出菜单时手指还在 Home
/// 上、绑定确认后手指还在确认键上，都不能在切换后立刻被当成新的导航
/// 输入再触发一次；同时清掉重复计时。
#[derive(Debug, Default)]
pub struct PadNavDriver {
    /// 上一帧按住的导航语义（边沿检测基线）。
    held: Vec<String>,
    /// 方向键下一次自动重复的时间（`None` = 没有按住的方向键）。
    repeat: Option<Instant>,
    /// 上一帧的上下文 token（宿主自定编码；变化即重建基线）。
    last_ctx: Option<u64>,
}

impl PadNavDriver {
    /// 喂一帧输入，返回本帧要分发的 nav 事件（可能为空；重复帧不发）。
    pub fn poll(&mut self, held: &[&'static str], ctx: u64) -> Vec<&'static str> {
        if self.last_ctx != Some(ctx) {
            self.last_ctx = Some(ctx);
            self.held = held.iter().map(|n| (*n).to_string()).collect();
            self.repeat = None;
            return Vec::new();
        }
        let now = Instant::now();
        let directional = |n: &str| matches!(n, "up" | "down" | "left" | "right");
        let new: Vec<&'static str> = held
            .iter()
            .copied()
            .filter(|n| !self.held.iter().any(|h| h == *n))
            .collect();
        let mut events = Vec::new();
        let repeat_due = self.repeat.is_some_and(|t| now >= t);
        if !held.is_empty() && repeat_due {
            for n in held.iter().copied().filter(|n| directional(n)) {
                events.push(n);
            }
            self.repeat = Some(now + Duration::from_millis(NAV_REPEAT_STEP_MS));
        }
        for n in new {
            events.push(n);
            if directional(n) {
                self.repeat = Some(now + Duration::from_millis(NAV_REPEAT_DELAY_MS));
            }
        }
        self.held = held.iter().map(|n| (*n).to_string()).collect();
        if held.is_empty() {
            self.repeat = None;
        }
        events
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(driver: &mut PadNavDriver, held: &[&'static str], ctx: u64) -> Vec<&'static str> {
        driver.poll(held, ctx)
    }

    #[test]
    fn context_switch_rebases_baseline() {
        let mut d = PadNavDriver::default();
        // 首帧（上下文建立）只建基线，不产生事件——切上下文瞬间按住的
        // 键（如呼出菜单的 Start）不能被当成新输入。
        assert!(step(&mut d, &["confirm"], 1).is_empty());
        // 同一帧内重复 poll 不再触发（边沿检测）。
        assert!(step(&mut d, &["confirm"], 1).is_empty());
        // 松开再按下 → 新边沿。
        assert!(step(&mut d, &[], 1).is_empty());
        assert_eq!(step(&mut d, &["confirm"], 1), vec!["confirm"]);
    }

    #[test]
    fn directional_new_press_schedules_repeat() {
        let mut d = PadNavDriver::default();
        assert!(step(&mut d, &["down"], 1).is_empty()); // 首帧建基线
        assert!(step(&mut d, &[], 1).is_empty()); // 松开
        assert_eq!(step(&mut d, &["down"], 1), vec!["down"]); // 新边沿
        // 立刻下一帧：重复未到期，无事件。
        assert!(step(&mut d, &["down"], 1).is_empty());
    }

    #[test]
    fn nav_of_positional_semantics() {
        assert_eq!(nav_of("south"), Some("confirm"));
        assert_eq!(nav_of("east"), Some("back"));
        assert_eq!(nav_of("north"), Some("info"));
        assert_eq!(nav_of("west"), Some("manage"));
        assert_eq!(nav_of("dpad-up"), Some("up"));
        assert_eq!(nav_of("stick-left"), Some("left"));
        assert_eq!(nav_of("rt2"), Some("page-right"));
        // Select/Share：辅助面板聚焦语义（宿主可忽略）
        assert_eq!(nav_of("select"), Some("panel"));
    }
}
