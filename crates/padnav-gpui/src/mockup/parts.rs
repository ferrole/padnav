//! mockup 的子组件：每个部件只管自己的画法，坐标由布局表（layout.rs）给。
//!
//! 都是纯绘制组件：带着自己的几何与这一帧的状态（点亮程度 / 模拟量 / 摇杆
//! 读数），`paint` 画形体，`label` / `readout` 出印字、图标覆盖层。

use super::painter::Painter;
use super::skin::{self, Skin, WHITE, ink_on, lift, mix};
use super::{Overlay, Pt};
use gpui_kit::assets::IconName;
use gpui_kit::{AnyElement, Bounds, Pixels, linear_color_stop, linear_gradient};

/// 方向顺序：上、下、左、右（与 `dpad-*` 控件 id 一致）。
pub(super) const DIRS: [(&str, Pt); 4] = [
    ("dpad-up", (0.0, -1.0)),
    ("dpad-down", (0.0, 1.0)),
    ("dpad-left", (-1.0, 0.0)),
    ("dpad-right", (1.0, 0.0)),
];

/// 肩键 / 扳机印字的字号（设计 px）。
const LABEL_PX: f32 = 12.0;

/// 扳机的整条高度、露出在肩键上方的那一截（设计 px）。
const TRIGGER_H: f32 = 42.0;
const TRIGGER_SHOW: f32 = 18.0;

#[derive(Clone, Copy)]
pub enum Glyph {
    Text(&'static str),
    Icon(IconName),
}

// ---------------------------------------------------------------------------
// 按键
// ---------------------------------------------------------------------------

/// 圆形（或圆角方块）按键：面键、功能键、Home / PS 键。
#[derive(Clone, Copy)]
pub struct Key {
    pub id: &'static str,
    pub c: Pt,
    /// 半径；`corner` 为 `Some` 时是边长 2r 的圆角方块。
    pub r: f32,
    pub corner: Option<f32>,
    /// 背光灯环的宽度（Home / PS 键）。
    pub halo: Option<f32>,
    pub glyph: Option<Glyph>,
    pub glyph_px: f32,
    /// 品牌色；`None` = 跟主题强调色。
    pub color: Option<u32>,
    /// 功能小键（View / Menu）：印字用次级色而不是正文色。
    pub dim: bool,
}

impl Key {
    pub(super) fn new(id: &'static str, c: Pt, r: f32) -> Self {
        Self {
            id,
            c,
            r,
            corner: None,
            halo: None,
            glyph: None,
            glyph_px: 12.0,
            color: None,
            dim: false,
        }
    }

    pub(super) fn glyph(mut self, glyph: Glyph, glyph_px: f32) -> Self {
        self.glyph = Some(glyph);
        self.glyph_px = glyph_px;
        self
    }

    pub(super) fn dim(mut self) -> Self {
        self.dim = true;
        self
    }

    pub(super) fn halo(mut self, width: f32) -> Self {
        self.halo = Some(width);
        self
    }

    pub(super) fn corner(mut self, radius: f32) -> Self {
        self.corner = Some(radius);
        self
    }

    pub(super) fn paint(&self, p: &mut Painter, skin: &Skin, lit: f32) {
        let on = skin.on(self.color);
        let radius = self.corner.unwrap_or(self.r);
        let face = skin.grad((
            mix(skin.key.0, lift(on, 0.07), lit),
            mix(skin.key.1, lift(on, -0.09), lit),
        ));
        let bounds = p.bounds(self.c, 2.0 * self.r, 2.0 * self.r);
        let shadows = p.raised(skin, on, lit, 1.5);
        p.plate(bounds, radius, face, &shadows);
        if lit < 0.999 {
            p.ring(bounds, radius, 1.0, mix(skin.line, on, lit));
        }
        if let Some(halo) = self.halo {
            // 背光灯环：暗着是一圈细白，按下时换成强调色并向内泛光。
            if skin.soft {
                p.carve(
                    bounds,
                    radius,
                    &[p.inset(0.0, 7.0, on.opacity(0.2 + 0.5 * lit))],
                );
            }
            let inset = 1.0 + halo / 2.0;
            let ring_r = radius - inset;
            p.ring(
                p.bounds(self.c, 2.0 * (self.r - inset), 2.0 * (self.r - inset)),
                ring_r.max(0.0),
                halo,
                mix(skin.halo, on, lit),
            );
        }
    }

    /// 印字 / 图标覆盖层。
    pub(super) fn label(&self, ov: &Overlay, skin: &Skin, lit: f32) -> Option<AnyElement> {
        let color = if lit > 0.5 {
            ink_on(self.color)
        } else if self.dim {
            skin.ink
        } else {
            skin.brand_ink(self.color)
        };
        Some(match self.glyph? {
            Glyph::Text(t) => ov.text(self.c, t.to_string(), self.glyph_px, color),
            Glyph::Icon(name) => ov.icon(self.c, name, self.glyph_px, color),
        })
    }
}

/// 四颗一簇的面键：`[南, 东, 西, 北]` 的印字与品牌色。
pub(super) fn cluster(
    c: Pt,
    r: f32,
    dist: f32,
    glyph_px: f32,
    faces: [(Glyph, Option<u32>); 4],
) -> Vec<Key> {
    [
        ("south", (c.0, c.1 + dist)),
        ("east", (c.0 + dist, c.1)),
        ("west", (c.0 - dist, c.1)),
        ("north", (c.0, c.1 - dist)),
    ]
    .into_iter()
    .zip(faces)
    .map(|((id, at), (glyph, color))| {
        let mut key = Key::new(id, at, r).glyph(glyph, glyph_px);
        key.color = color;
        key
    })
    .collect()
}

// ---------------------------------------------------------------------------
// 肩键 / 扳机 / 长条件
// ---------------------------------------------------------------------------

/// 圆角条：肩键、扳机、Share / Options 这类长条件。
#[derive(Clone, Copy)]
pub struct Bar {
    pub id: &'static str,
    pub c: Pt,
    pub w: f32,
    pub h: f32,
    pub r: f32,
    /// 印字中心与内容（空串 = 不印）。
    pub label_at: Pt,
    pub label: &'static str,
    /// 顶部露出来的部分占整条高度的比例：扳机的下半截压在肩键后面，
    /// 模拟量的「液面」只按露出来的这一截算（1.0 = 整条可见、非模拟量）。
    pub visible: f32,
    /// 是否扳机（有模拟量行程；印字上方另出读数）。
    pub analog: bool,
}

impl Bar {
    pub(super) fn bumper(id: &'static str, c: Pt, w: f32, h: f32, label: &'static str) -> Self {
        Self {
            id,
            c,
            w,
            h,
            r: h / 2.0,
            label_at: c,
            label,
            visible: 1.0,
            analog: false,
        }
    }

    /// 扳机：画在肩键后面的模拟量键，宽 `w`，只露出顶部一截。
    pub(super) fn trigger(id: &'static str, c: Pt, w: f32, label: &'static str) -> Self {
        Self {
            id,
            c,
            w,
            h: TRIGGER_H,
            r: 10.0,
            label_at: (c.0, c.1 - 12.0),
            label,
            visible: TRIGGER_SHOW / TRIGGER_H,
            analog: true,
        }
    }

    pub(super) fn pill(id: &'static str, c: Pt, w: f32, h: f32) -> Self {
        Self {
            id,
            c,
            w,
            h,
            r: w / 2.0,
            label_at: c,
            label: "",
            visible: 1.0,
            analog: false,
        }
    }

    /// `lit` = 数字按下的点亮程度，`fill` = 模拟量行程（0..1）。
    pub(super) fn paint(&self, p: &mut Painter, skin: &Skin, lit: f32, fill: f32) {
        let on = skin.accent;
        let bg = if fill > 0.004 {
            // 模拟量填充：两档渐变的 stop 位置就是「液面」，底色在上、点亮色在下。
            let level = (self.visible * (1.0 - fill)).clamp(0.004, 0.996);
            linear_gradient(
                180.0,
                linear_color_stop(mix(skin.plate.0, skin.plate.1, 0.5), level),
                linear_color_stop(on, (level + 0.004).min(1.0)),
            )
        } else {
            skin.grad((
                mix(skin.plate.0, lift(on, 0.08), lit),
                mix(skin.plate.1, lift(on, -0.08), lit),
            ))
        };
        let bounds = p.bounds(self.c, self.w, self.h);
        let shadows = p.raised(skin, on, lit, 2.5);
        p.plate(bounds, self.r, bg, &shadows);
        if lit < 0.999 {
            p.ring(bounds, self.r, 1.0, mix(skin.line, on, lit));
        }
    }

    /// 印字覆盖层（内容取 `label`）。
    pub(super) fn label(
        &self,
        ov: &Overlay,
        skin: &Skin,
        lit: f32,
        fill: f32,
    ) -> Option<AnyElement> {
        if self.label.is_empty() {
            return None;
        }
        // 液面漫过印字后换成点亮色上的印字色。
        let wet = if fill > 0.2 { 1.0 } else { lit };
        Some(ov.text(
            self.label_at,
            self.label.to_string(),
            LABEL_PX,
            mix(skin.ink, ink_on(None), wet),
        ))
    }

    /// 扳机的行程读数（只在有模拟量时出现，印在扳机上方）。
    pub(super) fn readout(&self, ov: &Overlay, skin: &Skin, fill: f32) -> Option<AnyElement> {
        if !self.analog || fill <= 0.004 {
            return None;
        }
        Some(ov.text(
            (self.c.0, self.c.1 - self.h / 2.0 - 8.0),
            format!("{}%", (fill * 100.0).round() as u32),
            10.0,
            skin.accent,
        ))
    }
}

// ---------------------------------------------------------------------------
// 摇杆
// ---------------------------------------------------------------------------

/// 摇杆井半径 / 帽半径 / 可动行程（设计 px）。
pub const WELL: f32 = 44.0;
pub(super) const CAP: f32 = 30.0;
pub(super) const TRAVEL: f32 = 12.0;

#[derive(Clone, Copy)]
pub(super) struct Stick {
    pub c: Pt,
    /// 摇杆读数（-1..1，上为负）。
    pub value: Pt,
    /// 摇杆按下的点亮程度。
    pub lit: f32,
    pub deadzone: f32,
}

impl Stick {
    pub(super) fn paint(&self, p: &mut Painter, skin: &Skin) {
        let (c, v) = (self.c, self.value);
        let well = p.bounds(c, 2.0 * WELL, 2.0 * WELL);
        let mut shadows = Vec::new();
        if skin.soft {
            shadows.push(p.inset(3.0, 5.0, skin.shadow.opacity(0.9)));
            shadows.push(p.inset(-1.0, 0.0, WHITE.opacity(0.07)));
        }
        p.plate(well, WELL, skin.grad(skin.pit), &shadows);
        // 轴向刻度。
        for (_, (dx, dy)) in DIRS {
            let at = (c.0 + dx * (WELL - 5.5), c.1 + dy * (WELL - 5.5));
            let (w, h) = if dx == 0.0 { (1.6, 5.0) } else { (5.0, 1.6) };
            p.plate(p.bounds(at, w, h), 0.8, skin.ink_dim.opacity(0.8), &[]);
        }
        if self.lit > 0.01 {
            if skin.soft {
                p.glow(well, WELL, skin.accent.opacity(0.5 * self.lit), 10.0, 1.0);
            }
            p.ring(
                p.bounds(c, 2.0 * (WELL - 1.0), 2.0 * (WELL - 1.0)),
                WELL - 1.0,
                2.0,
                skin.accent.opacity(self.lit),
            );
        }
        // 帽：凸缘 + 凹面 + 防滑环，随摇杆读数平移。
        let cc = (c.0 + v.0 * TRAVEL, c.1 + v.1 * TRAVEL);
        let cap = p.bounds(cc, 2.0 * CAP, 2.0 * CAP);
        let shadows = if skin.soft {
            vec![p.shadow(2.0, 4.0, 0.0, skin.shadow)]
        } else {
            Vec::new()
        };
        p.plate(cap, CAP, skin.grad(skin.cap), &shadows);
        let dish = CAP - 5.0;
        let shadows = if skin.soft {
            vec![p.inset(2.0, 3.0, skin.shadow.opacity(0.8))]
        } else {
            Vec::new()
        };
        p.plate(
            p.bounds(cc, 2.0 * dish, 2.0 * dish),
            dish,
            skin.grad(skin.dish),
            &shadows,
        );
        p.ring(
            p.bounds(cc, 2.0 * (dish - 3.5), 2.0 * (dish - 3.5)),
            dish - 3.5,
            1.0,
            skin.line,
        );
        // 死区环（井坐标系，盖在帽上）：帽心落在这个环里 = 读数还在死区内。
        let dz = (self.deadzone * TRAVEL).max(3.0);
        let ring = p.bounds(c, 2.0 * dz, 2.0 * dz);
        p.plate(ring, dz, skin.accent.opacity(0.18), &[]);
        p.ring(ring, dz, 1.2, skin.accent.opacity(0.9));
        let inside = (v.0 * v.0 + v.1 * v.1).sqrt() <= self.deadzone;
        p.plate(
            p.bounds(cc, 4.0, 4.0),
            2.0,
            if inside {
                WHITE.opacity(0.8)
            } else {
                skin.accent
            },
            &[],
        );
    }
}

// ---------------------------------------------------------------------------
// 十字键
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
pub enum DPad {
    /// 一体十字：中心、半长、臂宽、是否坐在圆盘凹槽里。
    Cross {
        c: Pt,
        half: f32,
        arm: f32,
        dish: bool,
    },
    /// 四颗分立的方向键（PS）：中心、边长、圆角、离簇心的距离。
    Split {
        c: Pt,
        size: f32,
        r: f32,
        offset: f32,
    },
}

impl DPad {
    /// `lit` 按 [`DIRS`] 的顺序：上、下、左、右。
    pub(super) fn paint(&self, p: &mut Painter, skin: &Skin, lit: [f32; 4]) {
        match *self {
            DPad::Cross { c, half, arm, dish } => {
                if dish {
                    let d = half + 7.0;
                    let mut shadows = Vec::new();
                    if skin.soft {
                        shadows.push(p.inset(2.5, 4.0, skin.shadow.opacity(0.9)));
                        shadows.push(p.inset(-1.0, 0.0, WHITE.opacity(0.06)));
                    }
                    p.plate(
                        p.bounds(c, 2.0 * d, 2.0 * d),
                        d,
                        skin.grad(skin.pit),
                        &shadows,
                    );
                }
                let reach = half + arm / 2.0;
                let r = arm * 0.22;
                let bars = [p.bounds(c, arm, 2.0 * reach), p.bounds(c, 2.0 * reach, arm)];
                // 一体十字 = 竖横两根条叠成一整块：落影先一起铺（谁也不把影子投到谁
                // 身上），再用大 1px 的条垫出一圈描边，最后铺面——接缝处不露线。
                if skin.soft {
                    let shadows = [p.shadow(1.5, 2.5, 0.0, skin.shadow)];
                    for bar in bars {
                        p.drop(bar, r, &shadows);
                    }
                }
                let outline = if skin.soft {
                    skin.grad((skin.line, skin::BLACK.opacity(0.45)))
                } else {
                    skin.line.into()
                };
                for bar in bars {
                    p.plate(bar.dilate(p.len(1.0)), r + 1.0, outline, &[]);
                }
                for bar in bars {
                    p.plate(bar, r, skin.grad(skin.plate), &[]);
                }
                for (i, (_, dir)) in DIRS.iter().enumerate() {
                    if lit[i] > 0.01 {
                        lit_arm(p, skin, c, half, arm, *dir, lit[i]);
                    }
                }
                if skin.soft {
                    // 臂端的凹点。
                    for (_, (dx, dy)) in &DIRS {
                        let at = (c.0 + dx * (half - 10.0), c.1 + dy * (half - 10.0));
                        p.carve(
                            p.bounds(at, 11.0, 11.0),
                            5.5,
                            &[
                                p.inset(1.0, 2.0, skin.shadow.opacity(0.9)),
                                p.inset(-1.0, 0.0, WHITE.opacity(0.08)),
                            ],
                        );
                    }
                }
            }
            DPad::Split { c, size, r, offset } => {
                for (i, (_, (dx, dy))) in DIRS.iter().enumerate() {
                    block(
                        p,
                        skin,
                        p.bounds((c.0 + dx * offset, c.1 + dy * offset), size, size),
                        r,
                        lit[i],
                    );
                }
            }
        }
    }
}

/// 一体十字里点亮的那个臂：连着中心块一起亮，外端圆角、里端直角，向外泛光。
/// `half` / `arm` 与 [`DPad::Cross`] 的同名字段是一个意思。
fn lit_arm(p: &mut Painter, skin: &Skin, c: Pt, half: f32, arm: f32, dir: Pt, lit: f32) {
    let (reach, r) = (half + arm / 2.0, arm * 0.22);
    let (dx, dy) = dir;
    let (w, h) = if dx == 0.0 {
        (arm, reach + arm / 2.0)
    } else {
        (reach + arm / 2.0, arm)
    };
    let off = (reach - arm / 2.0) / 2.0;
    let bar = p.bounds((c.0 + dx * off, c.1 + dy * off), w, h);
    let corners = match dir {
        (0.0, -1.0) => [r, r, 0.0, 0.0],
        (0.0, 1.0) => [0.0, 0.0, r, r],
        (-1.0, 0.0) => [r, 0.0, r, 0.0],
        _ => [0.0, r, 0.0, r],
    };
    let on = skin.accent;
    if skin.soft {
        p.glow(bar, r, on.opacity(0.55 * lit), 12.0, 1.5 * lit);
    }
    p.plate_corners(
        bar,
        corners,
        skin.grad((lift(on, 0.08), lift(on, -0.08))),
        &[],
    );
}

/// 凸起的按键块（PS 的分立方向键）：按下时点亮并向外泛光。
fn block(p: &mut Painter, skin: &Skin, bounds: Bounds<Pixels>, r: f32, lit: f32) {
    let on = skin.accent;
    let face = skin.grad((
        mix(skin.plate.0, lift(on, 0.08), lit),
        mix(skin.plate.1, lift(on, -0.08), lit),
    ));
    let shadows = p.raised(skin, on, lit, 1.5);
    p.plate(bounds, r, face, &shadows);
    if lit < 0.999 {
        p.ring(bounds, r, 1.0, mix(skin.line, on, lit));
    }
}

// ---------------------------------------------------------------------------
// 触摸板（PS）
// ---------------------------------------------------------------------------

pub(super) struct Touchpad;

impl Touchpad {
    pub(super) fn paint(&self, p: &mut Painter, skin: &Skin) {
        let bounds = p.bounds((320.0, 105.0), 160.0, 82.0);
        let mut shadows = Vec::new();
        if skin.soft {
            shadows.push(p.inset(1.5, 0.0, skin::BLACK.opacity(0.45)));
            shadows.push(p.inset(-1.0, 0.0, skin.line));
        }
        p.plate(bounds, 10.0, skin.grad(skin.plate), &shadows);
        // 两侧的指示灯条。
        for x in [232.0, 408.0] {
            let bar = p.bounds((x, 91.0), 5.0, 38.0);
            if skin.soft {
                p.glow(bar, 2.5, skin.accent.opacity(0.55), 7.0, 1.0);
            }
            p.plate(
                bar,
                2.5,
                skin.grad((lift(skin.accent, 0.12), skin.accent)),
                &[],
            );
        }
    }
}
