//! 点亮余晖：把手柄快照（[`PadLive`]）换算成 mockup 的输入（[`PadState`]）。
//!
//! 按住 = 全亮；松开后在一段时间里淡出——瞬时熄灭显得生硬。

use std::collections::HashMap;
use std::time::{Duration, Instant};

use padnav::PadLive;

use crate::mockup::PadState;

/// 松开后的余晖时长：点亮状态在这段时间里淡出。
const AFTERGLOW: Duration = Duration::from_millis(150);

/// mockup 上会点亮的控件（`PAD_BUTTONS` 里的 C / Z 键没有对应的位置，不在此列）。
const MOCK_CONTROLS: [&str; 17] = [
    "south",
    "east",
    "west",
    "north",
    "lt",
    "rt",
    "lt2",
    "rt2",
    "select",
    "start",
    "lthumb",
    "rthumb",
    "mode",
    "dpad-up",
    "dpad-down",
    "dpad-left",
    "dpad-right",
];

/// 点亮余晖的逐帧状态。宿主持有，测试台可见时每帧 [`track`](Self::track) 一次。
#[derive(Default)]
pub struct Afterglow {
    /// 上一帧按住的控件（边沿检测：谁在这一帧松开）。
    held: Vec<String>,
    /// 控件 → 松开时刻（余晖淡出的起点）。
    afterglow: HashMap<String, Instant>,
}

impl Afterglow {
    /// 逐帧喂入 live 状态：记下松开边沿。
    pub fn track(&mut self, live: &PadLive) {
        let now = Instant::now();
        for id in &self.held {
            if !live.pressed.contains(id) {
                self.afterglow.insert(id.clone(), now);
            }
        }
        self.held.clone_from(&live.pressed);
        self.afterglow
            .retain(|_, t| now.duration_since(*t) < AFTERGLOW);
    }

    /// 控件的点亮程度：按住 = 1，松开后在 [`AFTERGLOW`] 里线性淡出到 0。
    fn lit(&self, id: &str, live: &PadLive) -> f32 {
        if live.pressed.iter().any(|p| p == id) {
            return 1.0;
        }
        self.afterglow.get(id).map_or(0.0, |t| {
            1.0 - (t.elapsed().as_secs_f32() / AFTERGLOW.as_secs_f32()).clamp(0.0, 1.0)
        })
    }

    /// 这一帧喂给 mockup 的状态。
    pub fn mockup_state(&self, live: &PadLive) -> PadState {
        let value = |id: &str| {
            live.values
                .iter()
                .find(|(n, _)| n == id)
                .map_or(0.0, |(_, v)| *v)
        };
        let state = PadState::default().sticks(live.left_stick, live.right_stick);
        let state = MOCK_CONTROLS
            .iter()
            .fold(state, |state, id| state.lit(id, self.lit(id, live)));
        state
            .analog("lt2", value("lt2"))
            .analog("rt2", value("rt2"))
    }
}
