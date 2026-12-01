//! 机身组件：贝塞尔轮廓 + 内倒角（顶光 / 底影）+ 投影。
//!
//! 轮廓折线按 (外形, 缩放) 缓存——设置页每帧重建元素树，不缓存的话每帧都要
//! 重做贝塞尔采样和逐点偏移。缓存是进程级的纯几何缓存，与主题无关。
//!
//! 投影是一圈圈互不相交的环，倒角是一层层不透明的壳：当初的渲染器（gpui 0.3.12）
//! 要求同一绘制序的路径互不重叠，层层嵌套的半透明路径（描边叠出来的影）不满足。

use super::layout::Layout;
use super::painter::Painter;
use super::skin::{BODY_SPAN, Skin};
use super::{DW, Pt};
use gpui_kit::{FillOptions, FillRule, Path, PathBuilder, PathStyle, Pixels, point, px};
use std::sync::{Arc, Mutex};

/// 一段三次贝塞尔：(控制点 1, 控制点 2, 终点)。
pub(super) type Seg = (Pt, Pt, Pt);

/// 机身投影：路径没有 SDF 模糊，用逐层外扩的环叠出来，(层数, 总外扩的逻辑 px, 最里一圈的不透明度)。
const SHADOW: (usize, f32, f32) = (12, 16.0, 0.5);

/// 倒角的几层壳：(向内偏移的逻辑 px, 这一层的明暗占外沿的比例)，最里一层是机身本体。
const SHELLS: [(f32, f32); 4] = [(0.0, 1.0), (1.25, 0.45), (3.0, 0.18), (5.0, 0.0)];

/// 既不受光也不背光的高度（设计 px）：顶光从机身上沿淡到这里，底影从这里淡到下沿。
const NEUTRAL: f32 = 185.0;

/// 每段贝塞尔的采样数：倒角轮廓要准，投影是糊的、可以粗。
const STEPS: (usize, usize) = (16, 6);

/// 第 `i` 圈外沿处的累计不透明度（离轮廓越远越淡）。
const fn shadow_cum(i: usize) -> f32 {
    if i >= SHADOW.0 {
        0.0
    } else {
        let t = (i as f32 + 1.0) / SHADOW.0 as f32;
        SHADOW.2 * (1.0 - t) * (1.0 - t)
    }
}

/// 每一圈投影：(外扩的逻辑 px, 这一圈自己的不透明度)——叠起来就是上面的累计曲线。
const fn shadow_rings() -> [(f32, f32); SHADOW.0] {
    let mut out = [(0.0f32, 0.0f32); SHADOW.0];
    let mut i = 0;
    while i < SHADOW.0 {
        let inner = shadow_cum(i);
        let outer = shadow_cum(i + 1);
        out[i] = (
            SHADOW.1 * (i as f32 + 1.0) / SHADOW.0 as f32,
            (inner - outer) / (1.0 - outer),
        );
        i += 1;
    }
    out
}

static SHADOW_RINGS: [(f32, f32); SHADOW.0] = shadow_rings();

/// 某个 (外形, 缩放) 下机身的全部形状，以设计空间原点为基准。
struct BodyCache {
    key: (Layout, u32),
    /// 由外到内的几层壳（见 [`SHELLS`]）。
    shells: [Shape; SHELLS.len()],
    /// 由内到外的投影环。
    shadow: Vec<(Shape, f32)>,
}

/// 一块可填充的形状：若干条闭合折线（逻辑 px）。
pub(super) struct Shape {
    contours: Vec<Vec<Pt>>,
    /// 折线的上下沿：路径渐变按形状自身的范围映射。
    top: f32,
    bottom: f32,
}

impl Shape {
    fn new(contours: Vec<Vec<Pt>>) -> Self {
        let top = contours
            .iter()
            .flatten()
            .map(|p| p.1)
            .fold(f32::INFINITY, f32::min);
        let bottom = contours
            .iter()
            .flatten()
            .map(|p| p.1)
            .fold(f32::NEG_INFINITY, f32::max);
        Self {
            contours,
            top,
            bottom,
        }
    }

    pub(super) fn top(&self) -> f32 {
        self.top
    }

    pub(super) fn bottom(&self) -> f32 {
        self.bottom
    }

    /// 平移 (`dx`, `dy`) 后构建成 gpui 路径。构建好的 `Path` 不能再挪，只能每帧
    /// 重建；坐标非有限时 gpui 拒绝构建。
    pub(super) fn path(&self, dx: f32, dy: f32) -> Option<Path> {
        let mut b = PathBuilder::fill().with_style(PathStyle::Fill(FillOptions {
            // 默认是偶奇规则，这里一直按非零规则画：外扩的投影轮廓可能自交，
            // 偶奇规则会把交叠处打成洞。
            fill_rule: FillRule::NonZero,
        }));
        for pts in &self.contours {
            contour(&mut b, pts, dx, dy);
        }
        b.build().ok()
    }
}

/// 只留最近一份：窗口拖宽时缩放连续变化，不留旧缩放的路径。
static CACHE: Mutex<Option<Arc<BodyCache>>> = Mutex::new(None);

#[derive(Clone)]
pub(super) struct Body {
    cache: Arc<BodyCache>,
}

impl Body {
    pub(super) fn new(layout: Layout, k: f32) -> Self {
        let mut slot = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        let key = (layout, k.to_bits());
        let cache = match slot.as_ref().filter(|c| c.key == key) {
            Some(hit) => Arc::clone(hit),
            None => {
                let built = Arc::new(build(layout, k));
                *slot = Some(Arc::clone(&built));
                built
            }
        };
        Self { cache }
    }

    pub(super) fn paint(&self, p: &mut Painter, skin: &Skin) {
        for (path, alpha) in &self.cache.shadow {
            p.path(path, skin.shadow.opacity(*alpha));
        }
        if skin.soft {
            // 上半受光、下半背光。每层壳在各半段里都是一条竖直渐变：从明暗全量
            // 的那端淡回机身原色，两段在原色处相接；越靠外的层明暗越足。
            let half = |p: &mut Painter, full: f32, amount: f32| {
                p.within(NEUTRAL.min(full), NEUTRAL.max(full), |p| {
                    for (path, &(_, share)) in self.cache.shells.iter().zip(&SHELLS) {
                        let amount = amount * share;
                        p.path_ramp(
                            path,
                            (skin.shade(full, amount), full),
                            (skin.shade(NEUTRAL, 0.0), NEUTRAL),
                        );
                    }
                })
            };
            half(p, BODY_SPAN.0, skin.lit);
            half(p, BODY_SPAN.1, -skin.dark);
        } else {
            // 硬边主题没有明暗过渡：外沿一圈主题描边色，里面平涂。
            p.path(&self.cache.shells[0], skin.rim);
            p.path(&self.cache.shells[1], skin.grad(skin.body));
        }
    }
}

fn build(layout: Layout, k: f32) -> BodyCache {
    let fine = outline(layout, STEPS.0);
    let shells = SHELLS.map(|(inset, _)| polygon(&inset_by(&fine, inset / k), k));
    let coarse = outline(layout, STEPS.1);
    let mut shadow = Vec::with_capacity(SHADOW_RINGS.len());
    let mut inner: Option<Vec<Pt>> = None;
    for &(reach, alpha) in SHADOW_RINGS.iter() {
        // 越外圈越往下坠：上方几乎不见影，下方影子渐宽。
        let outer = inset_by(&coarse, -reach / k);
        let outer = shifted(&outer, (0.0, (1.5 + 0.45 * reach) / k));
        shadow.push((ring(&outer, inner.as_deref(), k), alpha));
        inner = Some(outer);
    }
    BodyCache {
        key: (layout, k.to_bits()),
        shells,
        shadow,
    }
}

/// 闭合轮廓的折线（设计坐标，不重复首点）：顶心沿左半到裆心，再沿镜像的右半回到顶心。
fn outline(layout: Layout, steps: usize) -> Vec<Pt> {
    let (start, segs) = layout.outline();
    let mut left = vec![start];
    for &(c1, c2, end) in segs {
        let from = *left.last().expect("左半轮廓非空");
        for i in 1..=steps {
            left.push(cubic(from, c1, c2, end, i as f32 / steps as f32));
        }
    }
    let mut pts = left.clone();
    pts.extend(
        left.iter()
            .rev()
            .skip(1)
            .take(left.len() - 2)
            .map(|&(x, y)| (DW - x, y)),
    );
    pts
}

fn cubic(p0: Pt, p1: Pt, p2: Pt, p3: Pt, t: f32) -> Pt {
    let m = |a: f32, b: f32| a + (b - a) * t;
    let (ab, bc, cd) = (
        (m(p0.0, p1.0), m(p0.1, p1.1)),
        (m(p1.0, p2.0), m(p1.1, p2.1)),
        (m(p2.0, p3.0), m(p2.1, p3.1)),
    );
    let (abc, bcd) = (
        (m(ab.0, bc.0), m(ab.1, bc.1)),
        (m(bc.0, cd.0), m(bc.1, cd.1)),
    );
    (m(abc.0, bcd.0), m(abc.1, bcd.1))
}

/// 折线逐点沿法线偏移 `d`（设计 px，正 = 向内）。屏幕坐标 y 向下，沿行进方向看
/// 内侧在右手边，法向是 (dy, -dx)。
fn inset_by(pts: &[Pt], d: f32) -> Vec<Pt> {
    let n = pts.len();
    (0..n)
        .map(|i| {
            let (before, after) = (pts[(i + n - 1) % n], pts[(i + 1) % n]);
            let (dx, dy) = (after.0 - before.0, after.1 - before.1);
            let len = (dx * dx + dy * dy).sqrt().max(1e-6);
            (pts[i].0 + dy / len * d, pts[i].1 - dx / len * d)
        })
        .collect()
}

fn shifted(pts: &[Pt], by: Pt) -> Vec<Pt> {
    pts.iter().map(|&(x, y)| (x + by.0, y + by.1)).collect()
}

fn scaled(pts: &[Pt], k: f32) -> Vec<Pt> {
    pts.iter().map(|&(x, y)| (x * k, y * k)).collect()
}

fn at(q: Pt, dx: f32, dy: f32) -> gpui_kit::Point<Pixels> {
    point(px(q.0 + dx), px(q.1 + dy))
}

fn contour(b: &mut PathBuilder, pts: &[Pt], dx: f32, dy: f32) {
    b.move_to(at(pts[0], dx, dy));
    for q in &pts[1..] {
        b.line_to(at(*q, dx, dy));
    }
    b.close();
}

fn polygon(pts: &[Pt], k: f32) -> Shape {
    Shape::new(vec![scaled(pts, k)])
}

/// 两条闭合折线之间的环：内圈反向绕，非零环绕规则下中间是空的。`inner` 为空 = 实心。
fn ring(outer: &[Pt], inner: Option<&[Pt]>, k: f32) -> Shape {
    let mut contours = vec![scaled(outer, k)];
    if let Some(inner) = inner {
        let reversed: Vec<Pt> = inner.iter().rev().copied().collect();
        contours.push(scaled(&reversed, k));
    }
    Shape::new(contours)
}
