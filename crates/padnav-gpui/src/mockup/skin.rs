//! mockup 配色：全部由主题 token 派生，不写死颜色。
//!
//! 四组材质对 (上色, 下色)：机身、凸起件（肩键 / 十字键）、凹陷件（摇杆井）、
//! 按键面。`soft` 为 false 的硬边主题（8bit / 磷光 / GameBoy）取中间色平涂、
//! 不画投影——跟主题的 `shadow` token 走。

use gpui_kit::{Hsla, rgb};

pub(super) const WHITE: Hsla = Hsla {
    h: 0.0,
    s: 0.0,
    l: 1.0,
    a: 1.0,
};
pub(super) const BLACK: Hsla = Hsla {
    h: 0.0,
    s: 0.0,
    l: 0.0,
    a: 1.0,
};

/// 点亮色上的近黑印字。
const INK_DARK: u32 = 0x0b0d12;
/// 比这个亮的点亮色配近黑印字，否则配白。
const INK_DARK_ABOVE: f64 = 0.2;

/// 机身在竖直方向上的范围（设计 px）：机身渐变与外沿的明暗都按它取。
pub(super) const BODY_SPAN: (f32, f32) = (50.0, 350.0);

#[derive(Clone, Copy)]
pub(super) struct Skin {
    /// 主题带投影 / 渐变。
    pub soft: bool,
    pub body: (Hsla, Hsla),
    /// 机身外沿的顶光 / 底影：往白 / 黑里混的比例（0..1）。
    pub lit: f32,
    pub dark: f32,
    /// 硬边主题的机身描边色（这类主题没有明暗过渡，直接勾一圈）。
    pub rim: Hsla,
    pub plate: (Hsla, Hsla),
    pub pit: (Hsla, Hsla),
    pub key: (Hsla, Hsla),
    pub cap: (Hsla, Hsla),
    /// 摇杆帽凹面：上暗下亮（凹面受顶光的明暗与凸面相反）。
    pub dish: (Hsla, Hsla),
    /// 凸起件的描边 / 上沿内高光。
    pub line: Hsla,
    /// 背光灯环暗着时的颜色。
    pub halo: Hsla,
    pub ink: Hsla,
    pub ink_dim: Hsla,
    pub text: Hsla,
    pub accent: Hsla,
    pub shadow: Hsla,
}

/// 亮度增减（HSL 的 L 加一个绝对量）：从同一个 token 派生明暗层次。
pub(super) fn lift(c: Hsla, dl: f32) -> Hsla {
    Hsla {
        l: (c.l + dl).clamp(0.0, 1.0),
        ..c
    }
}

/// `b` 按 `t` 叠在 `a` 上（两个都不透明时即线性插值）。
pub(super) fn mix(a: Hsla, b: Hsla, t: f32) -> Hsla {
    a.blend(b.alpha(t.clamp(0.0, 1.0)))
}

pub(super) fn color(hex: u32) -> Hsla {
    Hsla::from(rgb(hex))
}

/// 点亮色上的印字：按亮度取近黑或白，面键品牌色与各主题强调色上都读得清。
pub fn ink_on(hex: Option<u32>) -> Hsla {
    match hex {
        Some(hex) if gpui_theme::relative_luminance(hex) <= INK_DARK_ABOVE => WHITE,
        _ => color(INK_DARK),
    }
}

impl Skin {
    /// 上浅下深的渐变；硬边主题取中间色平涂。
    pub fn grad(&self, c: (Hsla, Hsla)) -> gpui_kit::Background {
        if self.soft {
            gpui_kit::linear_gradient(
                180.0,
                gpui_kit::linear_color_stop(c.0, 0.0),
                gpui_kit::linear_color_stop(c.1, 1.0),
            )
        } else {
            mix(c.0, c.1, 0.5).into()
        }
    }

    /// 机身色在高度 `y`（设计 px）处的取值，再按 `amount` 往白里混（受光，> 0）
    /// 或往黑里压（背光，< 0）。
    pub fn shade(&self, y: f32, amount: f32) -> Hsla {
        let t = ((y - BODY_SPAN.0) / (BODY_SPAN.1 - BODY_SPAN.0)).clamp(0.0, 1.0);
        let base = mix(self.body.0, self.body.1, t);
        if amount >= 0.0 {
            mix(base, WHITE, amount)
        } else {
            mix(base, BLACK, -amount)
        }
    }

    /// 部件的品牌色；`None` = 跟主题强调色。
    pub fn on(&self, brand: Option<u32>) -> Hsla {
        brand.map_or(self.accent, color)
    }

    /// 没点亮时按键上的印字：品牌色的字在浅色底上压暗一档才读得清。
    pub fn brand_ink(&self, brand: Option<u32>) -> Hsla {
        let ink = brand.map_or(self.text, color);
        if gpui_theme::light() {
            lift(ink, -0.12)
        } else {
            ink
        }
    }
}

pub(super) fn skin() -> Skin {
    let soft = gpui_theme::shadow_on();
    let accent = color(gpui_theme::accent());
    let ink = color(gpui_theme::text_muted());
    let ink_dim = color(gpui_theme::text_faint());
    let text = color(gpui_theme::text());
    let surf = color(gpui_theme::surface());
    let s2 = color(gpui_theme::surface2());
    let sunken = color(gpui_theme::sunken());
    if gpui_theme::light() {
        Skin {
            soft,
            // 浅色主题的舞台底色与面板色本来就挨得近：机身往白里提，才立得起来。
            body: (mix(surf, WHITE, 0.5), lift(surf, 0.06)),
            lit: 0.6,
            dark: 0.22,
            rim: color(gpui_theme::border()),
            plate: (lift(s2, 0.05), lift(s2, -0.06)),
            pit: (lift(sunken, -0.2), lift(sunken, -0.13)),
            key: (lift(s2, 0.04), lift(s2, -0.1)),
            cap: (lift(s2, 0.08), lift(s2, -0.06)),
            dish: (lift(s2, -0.18), lift(s2, -0.07)),
            line: BLACK.opacity(0.18),
            halo: ink_dim,
            ink,
            ink_dim,
            text,
            accent,
            shadow: color(0x4a3a22).opacity(0.3),
        }
    } else {
        let hover = color(gpui_theme::surface_hover());
        Skin {
            soft,
            // 深色下渐变拉太开，握把会糊进舞台底色：只留一点顶光。
            body: (lift(s2, 0.06), lift(s2, 0.02)),
            lit: 0.2,
            dark: 0.45,
            rim: color(gpui_theme::border_bright()),
            plate: (lift(hover, 0.1), lift(hover, -0.02)),
            pit: (sunken, lift(sunken, 0.025)),
            key: (lift(surf, 0.035), lift(surf, -0.055)),
            cap: (lift(hover, 0.12), lift(hover, -0.03)),
            dish: (lift(surf, -0.02), lift(surf, 0.075)),
            line: WHITE.opacity(0.1),
            halo: WHITE.opacity(0.6),
            ink,
            ink_dim,
            text,
            accent,
            shadow: BLACK.opacity(0.55),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ink_on;
    use gpui_kit::Hsla;

    /// 点亮色上的印字必须读得清：所有内置主题的强调色 + 面键品牌色，对比度 ≥ 4.5。
    #[test]
    fn lit_ink_is_readable_in_every_theme() {
        fn hex_of(c: Hsla) -> u32 {
            let c = c.to_rgb();
            let channel = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
            (channel(c.r) << 16) | (channel(c.g) << 8) | channel(c.b)
        }
        let mut lit = vec![0x4ade80, 0xf87171, 0x60a5fa, 0xfacc15, 0xf472b6];
        for id in gpui_theme::ThemeId::all() {
            lit.push(gpui_theme::theme(id).unwrap().accent);
        }
        for hex in lit {
            let ratio = gpui_theme::contrast_ratio(hex, hex_of(ink_on(Some(hex))));
            assert!(ratio >= 4.5, "{hex:06x} 上的印字对比度只有 {ratio:.2}");
        }
    }
}
