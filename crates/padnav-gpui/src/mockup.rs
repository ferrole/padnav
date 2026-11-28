//! 手柄 mockup 组件：Xbox / PlayStation / Switch 三种手柄各画各的外形。
//!
//! 核心是组件 [`PadMockup`]：喂一帧的 [`PadState`]（哪些键点亮、扳机
//! 行程、摇杆读数），它渲染成占满父容器宽度的「舞台」，手柄居中、按可用宽度
//! 等比缩放。只收纯数据，不认识手柄服务——手柄快照到 [`PadState`] 的换算在
//! [`crate::Afterglow`]。内部是几个各管一件事的小模块：
//!
//! - `layout`：三种手柄的布局表——机身轮廓 + 每个部件的位置、尺寸、印字；
//! - `parts`：按键、肩键 / 扳机、摇杆、十字键、触摸板，各管各的画法；
//! - `body`：机身（贝塞尔轮廓 + 内倒角顶光/底影 + 投影）；
//! - `skin`：由主题 token 派生的配色，换主题 / 深浅 / 硬边主题自动跟随；
//! - `painter`：设计坐标画笔，所有绘制经它落到 gpui。
//!
//! 坐标一律落在 640×380 的设计空间里。圆形 / 圆角件是 gpui 的 SDF quad（自带
//! 真实投影与内阴影），异形件是贝塞尔路径，印字和图标是绝对定位的覆盖层。
//!
//! 无头渲染测试（不上屏、直接出图）见 `tests/pad_mockup_render.rs`。

mod body;
mod layout;
mod painter;
mod parts;
mod skin;

use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::{
    AnyElement, App, Bounds, Hsla, IntoElement, ParentElement, Pixels, RenderOnce, Styled, Window,
    canvas, container_query, div, px, svg,
};

pub use layout::Layout;
// 另外对外两样：摇杆井半径（读数换算成设计坐标、像素取样要用）与点亮色上
// 的印字色（面板的点亮小片要用）。
pub use parts::WELL;
pub use skin::ink_on;

use body::Body;
use painter::Painter;
use parts::{DIRS, Stick, Touchpad};
use skin::Skin;

/// 设计坐标点。
pub type Pt = (f32, f32);

/// 设计空间尺寸。
pub const DW: f32 = 640.0;
pub const DH: f32 = 380.0;
/// 缩放范围：窄窗口跟着缩，到 640×1.1 封顶（再大会占满整个滚动视口）。
const K_MIN: f32 = 0.45;
const K_MAX: f32 = 1.1;
/// 舞台左右留白（逻辑 px）。舞台高度恒为宽度 × DH/DW，纵向余量由此而来。
const PAD_X: f32 = 14.0;
/// 舞台最大宽度 = 设计宽度 × 上限缩放 + 两侧留白。
pub const STAGE_MAX_W: f32 = DW * K_MAX + 2.0 * PAD_X;

/// 舞台尺寸 → (缩放, 设计空间在舞台内的左上角)。
pub fn fit(w: f32, h: f32) -> (f32, f32, f32) {
    let k = ((w - 2.0 * PAD_X) / DW).clamp(K_MIN, K_MAX);
    // 原点对齐整像素：相邻 quad 的共边不会因取整不同漏出接缝。
    let ox = ((w - DW * k) / 2.0).round();
    let oy = ((h - DH * k) / 2.0).round();
    (k, ox, oy)
}

/// 一帧的手柄状态（纯数据）。
///
/// 点亮程度是 0..1 的连续量：按住为 1，松开后的余晖淡出由调用方算，
/// 组件只管按这个量插值配色。
#[derive(Clone, Default)]
pub struct PadState {
    lit: Vec<(&'static str, f32)>,
    analog: Vec<(&'static str, f32)>,
    pub left_stick: Pt,
    pub right_stick: Pt,
}

impl PadState {
    /// 记一笔点亮程度（0..1）。
    pub fn lit(mut self, id: &'static str, amount: f32) -> Self {
        self.lit.push((id, amount.clamp(0.0, 1.0)));
        self
    }

    /// 记一笔模拟量行程（0..1），扳机用。
    pub fn analog(mut self, id: &'static str, value: f32) -> Self {
        self.analog.push((id, value.clamp(0.0, 1.0)));
        self
    }

    /// 两根摇杆的读数（各 -1..1，上为负）。
    pub fn sticks(mut self, left: Pt, right: Pt) -> Self {
        self.left_stick = left;
        self.right_stick = right;
        self
    }

    fn lit_of(&self, id: &str) -> f32 {
        self.lit
            .iter()
            .find(|(k, _)| *k == id)
            .map_or(0.0, |(_, v)| *v)
    }

    fn analog_of(&self, id: &str) -> f32 {
        self.analog
            .iter()
            .find(|(k, _)| *k == id)
            .map_or(0.0, |(_, v)| *v)
    }
}

/// 手柄 mockup 组件。
///
/// 占满父容器宽度（高度按 DH/DW 定），手柄居中；宽度超过 640×1.1 后不再放大。
#[derive(Clone, IntoElement)]
pub struct PadMockup {
    layout: Layout,
    state: PadState,
    deadzone: f32,
}

impl PadMockup {
    pub fn new(layout: Layout, state: PadState) -> Self {
        Self {
            layout,
            state,
            deadzone: 0.0,
        }
    }

    /// 摇杆死区（0..1）：画在摇杆帽上的小环，帽心落在环内 = 读数被当作零。
    pub fn deadzone(mut self, deadzone: f32) -> Self {
        self.deadzone = deadzone.clamp(0.0, 1.0);
        self
    }
}

impl RenderOnce for PadMockup {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let Self {
            layout,
            state,
            deadzone,
        } = self;
        container_query(move |size, _, _| {
            let (k, ox, oy) = fit(size.width.as_f32(), size.height.as_f32());
            let frame = Frame {
                skin: skin::skin(),
                body: Body::new(layout, k),
                model: Arc::new(layout.model()),
                state,
                deadzone,
                k,
            };
            let draw = canvas(|_, _, _| (), {
                let frame = frame.clone();
                move |bounds, (), window, _| frame.paint(bounds, window)
            })
            .absolute()
            .inset_0();
            let glyphs = Overlay { k, ox, oy }.glyphs(&frame);
            div().size_full().relative().child(draw).children(glyphs)
        })
        .w_full()
        .max_w(px(STAGE_MAX_W))
        .h_auto()
        // aspect_ratio 是「宽 / 高」，传反了盒子会高出一倍多，机身就被居中到舞台外面。
        .aspect_ratio(DW / DH)
    }
}

/// 这一帧要画的全部内容：先量出舞台尺寸（缩放）再建，画笔与印字层共用。
#[derive(Clone)]
struct Frame {
    skin: Skin,
    body: Body,
    model: Arc<layout::Model>,
    state: PadState,
    deadzone: f32,
    k: f32,
}

impl Frame {
    /// 形体层：扳机（机身后面）→ 机身 → 触摸板 → 肩键 → 十字键 → 摇杆 → 按键。
    fn paint(&self, bounds: Bounds<Pixels>, window: &mut Window) {
        let (_, ox, oy) = fit(bounds.size.width.as_f32(), bounds.size.height.as_f32());
        let mut p = Painter::new(
            window,
            self.k,
            bounds.origin.x.as_f32() + ox,
            bounds.origin.y.as_f32() + oy,
        );
        let (skin, state, model) = (&self.skin, &self.state, &self.model);
        for bar in &model.triggers {
            bar.paint(&mut p, skin, state.lit_of(bar.id), state.analog_of(bar.id));
        }
        self.body.paint(&mut p, skin);
        if model.touchpad {
            Touchpad.paint(&mut p, skin);
        }
        for bar in &model.bars {
            bar.paint(&mut p, skin, state.lit_of(bar.id), 0.0);
        }
        model
            .dpad
            .paint(&mut p, skin, DIRS.map(|(id, _)| state.lit_of(id)));
        let [left, right] = model.sticks;
        for (c, value, id) in [
            (left, state.left_stick, "lthumb"),
            (right, state.right_stick, "rthumb"),
        ] {
            Stick {
                c,
                value,
                lit: state.lit_of(id),
                deadzone: self.deadzone,
            }
            .paint(&mut p, skin);
        }
        for key in &model.keys {
            key.paint(&mut p, skin, state.lit_of(key.id));
        }
    }
}

/// 印字层：文字与图标覆盖层，和画笔用同一套设计坐标。
struct Overlay {
    k: f32,
    ox: f32,
    oy: f32,
}

impl Overlay {
    fn text(&self, c: Pt, text: String, px_size: f32, color: Hsla) -> AnyElement {
        let size = (px_size * self.k).round().max(9.0);
        let side = px_size * 2.6;
        div()
            .absolute()
            .left(px(self.ox + (c.0 - side / 2.0) * self.k))
            .top(px(self.oy + (c.1 - side / 2.0) * self.k))
            .size(px(side * self.k))
            .flex()
            .items_center()
            .justify_center()
            .font_family(gpui_theme::mono())
            .text_size(px(size))
            .line_height(px(size * 1.3))
            .text_color(color)
            .whitespace_nowrap()
            .child(text)
            .into_any_element()
    }

    fn icon(&self, c: Pt, name: IconName, px_size: f32, color: Hsla) -> AnyElement {
        svg()
            .path(name.path())
            .absolute()
            .left(px(self.ox + (c.0 - px_size / 2.0) * self.k))
            .top(px(self.oy + (c.1 - px_size / 2.0) * self.k))
            .size(px(px_size * self.k))
            .text_color(color)
            .into_any_element()
    }

    fn glyphs(&self, frame: &Frame) -> Vec<AnyElement> {
        let (skin, state, model) = (&frame.skin, &frame.state, &frame.model);
        let mut out = Vec::new();
        for bar in &model.triggers {
            let (lit, fill) = (state.lit_of(bar.id), state.analog_of(bar.id));
            out.extend(bar.label(self, skin, lit, fill));
            out.extend(bar.readout(self, skin, fill));
        }
        for bar in &model.bars {
            out.extend(bar.label(self, skin, state.lit_of(bar.id), 0.0));
        }
        for (at, text, px_size) in &model.decals {
            out.push(self.text(*at, text.to_string(), *px_size, skin.ink_dim));
        }
        for key in &model.keys {
            out.extend(key.label(self, skin, state.lit_of(key.id)));
        }
        out
    }
}
