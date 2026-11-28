//! 设计坐标画笔：mockup 的所有绘制都经它落到 gpui 的绘制 API 上。
//!
//! 入参一律是设计 px（640×380 的设计空间），内部按缩放换算成逻辑 px。
//! 圆形 / 圆角件走 SDF quad（自带真实投影与内阴影），异形件走贝塞尔路径。

use super::Pt;
use super::skin::Skin;
use gpui_kit::{
    Background, BorderStyle, Bounds, BoxShadow, ContentMask, Corners, Hsla, Path, Pixels, Window,
    fill, linear_color_stop, linear_gradient, point, px, quad,
};

/// 设计空间宽度：水平带裁剪的横向覆盖范围按它算（两侧多留，横向不裁）。
const DW: f32 = super::DW;

pub(super) struct Painter<'a> {
    window: &'a mut Window,
    k: f32,
    ox: f32,
    oy: f32,
}

impl<'a> Painter<'a> {
    pub(super) fn new(window: &'a mut Window, k: f32, ox: f32, oy: f32) -> Self {
        Self { window, k, ox, oy }
    }

    pub(super) fn len(&self, v: f32) -> Pixels {
        px(v * self.k)
    }

    /// 以 `c` 为中心的矩形。
    pub(super) fn bounds(&self, c: Pt, w: f32, h: f32) -> Bounds<Pixels> {
        let pt = |q: Pt| point(px(self.ox + q.0 * self.k), px(self.oy + q.1 * self.k));
        Bounds::from_corners(
            pt((c.0 - w / 2.0, c.1 - h / 2.0)),
            pt((c.0 + w / 2.0, c.1 + h / 2.0)),
        )
    }

    pub(super) fn shadow(&self, dy: f32, blur: f32, spread: f32, color: Hsla) -> BoxShadow {
        BoxShadow {
            color,
            offset: point(px(0.0), self.len(dy)),
            blur_radius: self.len(blur),
            spread_radius: self.len(spread),
            inset: false,
        }
    }

    pub(super) fn inset(&self, dy: f32, blur: f32, color: Hsla) -> BoxShadow {
        BoxShadow {
            inset: true,
            ..self.shadow(dy, blur, 0.0, color)
        }
    }

    /// 凸起件的阴影组：落影 + 上沿内高光，点亮时再加一圈同色泛光。
    pub(super) fn raised(&self, skin: &Skin, on: Hsla, lit: f32, drop: f32) -> Vec<BoxShadow> {
        if !skin.soft {
            return Vec::new();
        }
        let mut shadows = vec![
            self.shadow(drop, 2.5, 0.0, skin.shadow),
            self.inset(1.0, 0.0, skin.line),
        ];
        if lit > 0.01 {
            shadows.push(self.shadow(0.0, 12.0, 1.5 * lit, on.opacity(0.55 * lit)));
        }
        shadows
    }

    /// 圆角件：投影 → 面 → 内阴影（与 div 的绘制顺序一致）。
    pub(super) fn plate(
        &mut self,
        bounds: Bounds<Pixels>,
        r: f32,
        bg: impl Into<Background>,
        shadows: &[BoxShadow],
    ) {
        self.plate_corners(bounds, [r; 4], bg, shadows);
    }

    /// 四角圆角各异的圆角件：`corners` = [左上, 右上, 左下, 右下]（设计 px）。
    pub(super) fn plate_corners(
        &mut self,
        bounds: Bounds<Pixels>,
        corners: [f32; 4],
        bg: impl Into<Background>,
        shadows: &[BoxShadow],
    ) {
        let [top_left, top_right, bottom_left, bottom_right] = corners.map(|r| self.len(r));
        let radii = Corners {
            top_left,
            top_right,
            bottom_left,
            bottom_right,
        };
        if !shadows.is_empty() {
            self.window.paint_drop_shadows(bounds, radii, shadows);
        }
        self.window.paint_quad(fill(bounds, bg).corner_radii(radii));
        if !shadows.is_empty() {
            self.window.paint_inset_shadows(bounds, radii, shadows);
        }
    }

    /// 只画落影：几个相接的件共用一圈投影时，先把影一起铺完再铺面。
    pub(super) fn drop(&mut self, bounds: Bounds<Pixels>, r: f32, shadows: &[BoxShadow]) {
        if !shadows.is_empty() {
            self.window
                .paint_drop_shadows(bounds, self.len(r).into(), shadows);
        }
    }

    /// 空心圆环（描边画在盒子内侧）。
    pub(super) fn ring(&mut self, bounds: Bounds<Pixels>, r: f32, width: f32, color: Hsla) {
        self.window.paint_quad(quad(
            bounds,
            self.len(r),
            Hsla { a: 0.0, ..color },
            self.len(width),
            color,
            BorderStyle::Solid,
        ));
    }

    /// 只画内阴影：凹点这类「有凹陷、没有面」的地方。
    pub(super) fn carve(&mut self, bounds: Bounds<Pixels>, r: f32, shadows: &[BoxShadow]) {
        if !shadows.is_empty() {
            self.window
                .paint_inset_shadows(bounds, self.len(r).into(), shadows);
        }
    }

    /// 向外泛光（点亮的按键、指示灯）。
    pub(super) fn glow(
        &mut self,
        bounds: Bounds<Pixels>,
        r: f32,
        color: Hsla,
        blur: f32,
        spread: f32,
    ) {
        self.window.paint_drop_shadows(
            bounds,
            self.len(r).into(),
            &[self.shadow(0.0, blur, spread, color)],
        );
    }

    /// 路径：缓存里的路径以设计空间原点为基准，这里平移到舞台上的位置。
    pub(super) fn path(&mut self, path: &Path<Pixels>, bg: impl Into<Background>) {
        self.paint(shifted(path, self.ox, self.oy), bg);
    }

    /// 竖直渐变的路径：`from` / `to` 是 (颜色, 所在设计高度)。
    ///
    /// 路径渐变是按「路径范围 ∩ 当前裁剪区」映射的，页面滚到一半时会整体错位；
    /// 这里按实际的交集换算 stop 位置，把两端钉在设计高度上。
    pub(super) fn path_ramp(&mut self, path: &Path<Pixels>, from: (Hsla, f32), to: (Hsla, f32)) {
        let path = shifted(path, self.ox, self.oy);
        let visible = path.bounds.intersect(&self.window.content_mask().bounds);
        let (top, height) = (visible.origin.y.as_f32(), visible.size.height.as_f32());
        let stop = |(color, y): (Hsla, f32)| {
            linear_color_stop(color, ((self.oy + y * self.k) - top) / height)
        };
        let (from, to) = (stop(from), stop(to));
        self.paint(path, linear_gradient(180.0, from, to));
    }

    fn paint(&mut self, path: Path<Pixels>, bg: impl Into<Background>) {
        self.window.paint_path(path, bg);
    }

    /// 只画在设计空间的某段水平带里（`top..bottom`，设计 px）。
    pub(super) fn within<R>(
        &mut self,
        top: f32,
        bottom: f32,
        paint: impl FnOnce(&mut Painter) -> R,
    ) -> R {
        let (ox, oy, k) = (self.ox, self.oy, self.k);
        let mask = ContentMask {
            bounds: Bounds::from_corners(
                point(px(ox - 8192.0), px(oy + top * k)),
                point(px(ox + DW * k + 8192.0), px(oy + bottom * k)),
            ),
        };
        self.window.with_content_mask(Some(mask), |window| {
            paint(&mut Painter::new(window, k, ox, oy))
        })
    }
}

/// 平移一条已三角化的路径：缓存复用时每帧只挪位置，不重新三角化。
fn shifted(src: &Path<Pixels>, dx: f32, dy: f32) -> Path<Pixels> {
    let delta = point(px(dx), px(dy));
    let mut out = src.clone();
    for v in &mut out.vertices {
        v.xy_position += delta;
    }
    out.bounds.origin += delta;
    out
}
