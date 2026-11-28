//! 三种手柄的布局表：机身轮廓 + 每个部件的位置、尺寸、印字。
//!
//! 坐标都在 640×380 的设计空间里（原点在左上，机身左右对称、中线在 x=320）。
//! 每种外形一张表——要改某种手柄的样子只动这一张表；部件怎么画在 parts.rs。

use super::Pt;
use super::body::Seg;
use super::parts::{Bar, DPad, Glyph, Key, cluster};
use gpui_kit::assets::IconName;

/// 面键品牌色（Xbox 的 A/B/X/Y、PS 的 ✕/○/□/△）。
const GREEN: u32 = 0x4ade80;
const RED: u32 = 0xf87171;
const BLUE: u32 = 0x60a5fa;
const YELLOW: u32 = 0xfacc15;
const PINK: u32 = 0xf472b6;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Layout {
    Xbox,
    Ps,
    Switch,
}

impl Layout {
    pub const ALL: [Layout; 3] = [Self::Xbox, Self::Ps, Self::Switch];

    /// 设置里存的标识。
    pub fn key(self) -> &'static str {
        match self {
            Self::Xbox => "xbox",
            Self::Ps => "ps",
            Self::Switch => "switch",
        }
    }

    /// 设置里的显示名。
    pub fn title(self) -> &'static str {
        match self {
            Self::Xbox => "Xbox",
            Self::Ps => "PlayStation",
            Self::Switch => "Switch",
        }
    }

    /// 标识 → 外形：既认 [`Self::key`]，也认 `padnav::layout_kind` 的结果；
    /// 不认识的（`"generic"`）一律按 Xbox 画。
    pub fn parse(name: &str) -> Self {
        match name {
            "ps" => Self::Ps,
            "switch" => Self::Switch,
            _ => Self::Xbox,
        }
    }

    /// 机身轮廓：顶心 + 左半的各段（顶心 → 肩 → 握把 → 裆心），右半镜像。
    pub fn outline(self) -> (Pt, &'static [Seg]) {
        const XBOX: [Seg; 6] = [
            ((250.0, 50.0), (160.0, 50.0), (122.0, 50.0)),
            ((86.0, 50.0), (64.0, 66.0), (58.0, 96.0)),
            ((53.0, 124.0), (40.0, 152.0), (38.0, 186.0)),
            ((36.0, 224.0), (62.0, 274.0), (88.0, 312.0)),
            ((104.0, 336.0), (148.0, 348.0), (170.0, 324.0)),
            ((196.0, 300.0), (286.0, 268.0), (320.0, 268.0)),
        ];
        const PS: [Seg; 6] = [
            ((250.0, 50.0), (170.0, 50.0), (132.0, 50.0)),
            ((86.0, 50.0), (56.0, 74.0), (52.0, 112.0)),
            ((48.0, 150.0), (46.0, 186.0), (52.0, 224.0)),
            ((58.0, 266.0), (66.0, 304.0), (88.0, 330.0)),
            ((104.0, 350.0), (140.0, 354.0), (158.0, 330.0)),
            ((184.0, 302.0), (246.0, 280.0), (320.0, 278.0)),
        ];
        const SWITCH: [Seg; 6] = [
            ((250.0, 50.0), (170.0, 50.0), (132.0, 50.0)),
            ((88.0, 50.0), (60.0, 76.0), (60.0, 120.0)),
            ((60.0, 150.0), (60.0, 180.0), (60.0, 210.0)),
            ((60.0, 250.0), (70.0, 292.0), (92.0, 322.0)),
            ((108.0, 346.0), (150.0, 354.0), (170.0, 330.0)),
            ((188.0, 308.0), (240.0, 292.0), (320.0, 290.0)),
        ];
        let segs = match self {
            Self::Xbox => &XBOX,
            Self::Ps => &PS,
            Self::Switch => &SWITCH,
        };
        ((320.0, 50.0), segs)
    }

    /// 这副外形的部件表。
    pub fn model(self) -> Model {
        // 印字统一用应用自己的叫法（与按键表、绑定界面一致：肩键 L1/R1、扳机 L2/R2），
        // 不照搬各家手柄的丝印（LB/RB、ZL/ZR）——看到的键名和别处对得上。
        // Xbox / PS 共用的一对模拟扳机（画在肩键后面）。
        let triggers = || {
            vec![
                Bar::trigger("lt2", (197.0, 39.0), 94.0, "L2"),
                Bar::trigger("rt2", (443.0, 39.0), 94.0, "R2"),
            ]
        };
        match self {
            Self::Xbox => {
                let mut keys = vec![
                    Key::new("mode", (320.0, 128.0), 20.0)
                        .halo(2.0)
                        .dim()
                        .glyph(Glyph::Icon(IconName::House), 18.0),
                    Key::new("select", (282.0, 152.0), 10.0)
                        .dim()
                        .glyph(Glyph::Icon(IconName::Copy), 12.0),
                    Key::new("start", (358.0, 152.0), 10.0)
                        .dim()
                        .glyph(Glyph::Icon(IconName::Menu), 12.0),
                ];
                keys.extend(cluster(
                    (448.0, 134.0),
                    21.0,
                    48.0,
                    18.0,
                    [
                        (Glyph::Text("A"), Some(GREEN)),
                        (Glyph::Text("B"), Some(RED)),
                        (Glyph::Text("X"), Some(BLUE)),
                        (Glyph::Text("Y"), Some(YELLOW)),
                    ],
                ));
                Model {
                    triggers: triggers(),
                    bars: vec![
                        Bar::bumper("lt", (213.0, 48.0), 174.0, 24.0, "L1"),
                        Bar::bumper("rt", (427.0, 48.0), 174.0, 24.0, "R1"),
                    ],
                    dpad: DPad::Cross {
                        c: (240.0, 236.0),
                        half: 34.0,
                        arm: 28.0,
                        dish: true,
                    },
                    sticks: [(202.0, 138.0), (396.0, 232.0)],
                    keys,
                    touchpad: false,
                    decals: vec![],
                }
            }
            Self::Ps => {
                let mut keys = vec![
                    Key::new("mode", (320.0, 172.0), 12.0)
                        .halo(1.5)
                        .dim()
                        .glyph(Glyph::Icon(IconName::House), 13.0),
                ];
                keys.extend(cluster(
                    (488.0, 140.0),
                    19.0,
                    46.0,
                    20.0,
                    [
                        (Glyph::Icon(IconName::X), Some(BLUE)),
                        (Glyph::Icon(IconName::Circle), Some(RED)),
                        (Glyph::Icon(IconName::Square), Some(PINK)),
                        (Glyph::Icon(IconName::Triangle), Some(GREEN)),
                    ],
                ));
                Model {
                    triggers: triggers(),
                    bars: vec![
                        Bar::bumper("lt", (192.0, 48.0), 160.0, 24.0, "L1"),
                        Bar::bumper("rt", (448.0, 48.0), 160.0, 24.0, "R1"),
                        // Share / Options：触摸板两侧的竖向小键。
                        Bar::pill("select", (224.0, 124.0), 9.0, 20.0),
                        Bar::pill("start", (416.0, 124.0), 9.0, 20.0),
                    ],
                    dpad: DPad::Split {
                        c: (156.0, 140.0),
                        size: 30.0,
                        r: 9.0,
                        offset: 27.0,
                    },
                    sticks: [(204.0, 232.0), (436.0, 232.0)],
                    keys,
                    touchpad: true,
                    decals: vec![
                        ((224.0, 158.0), "SHARE", 9.0),
                        ((416.0, 158.0), "OPTIONS", 9.0),
                    ],
                }
            }
            Self::Switch => {
                let mut keys = vec![
                    Key::new("select", (262.0, 142.0), 9.5)
                        .dim()
                        .glyph(Glyph::Icon(IconName::Minus), 13.0),
                    Key::new("start", (378.0, 142.0), 9.5)
                        .dim()
                        .glyph(Glyph::Icon(IconName::Plus), 13.0),
                    Key::new("mode", (320.0, 184.0), 13.0)
                        .corner(8.0)
                        .halo(1.5)
                        .dim()
                        .glyph(Glyph::Icon(IconName::House), 14.0),
                ];
                keys.extend(cluster(
                    (468.0, 142.0),
                    20.0,
                    48.0,
                    18.0,
                    [
                        (Glyph::Text("B"), None),
                        (Glyph::Text("A"), None),
                        (Glyph::Text("Y"), None),
                        (Glyph::Text("X"), None),
                    ],
                ));
                Model {
                    // ZL / ZR 扳机比肩键更靠外，包着机身的肩角。
                    triggers: vec![
                        Bar::trigger("lt2", (150.0, 38.0), 70.0, "L2"),
                        Bar::trigger("rt2", (490.0, 38.0), 70.0, "R2"),
                    ],
                    bars: vec![
                        Bar::bumper("lt", (182.0, 49.0), 58.0, 22.0, "L1"),
                        Bar::bumper("rt", (458.0, 49.0), 58.0, 22.0, "R1"),
                    ],
                    dpad: DPad::Cross {
                        c: (172.0, 140.0),
                        half: 32.0,
                        arm: 30.0,
                        dish: false,
                    },
                    sticks: [(236.0, 239.0), (404.0, 239.0)],
                    keys,
                    touchpad: false,
                    decals: vec![],
                }
            }
        }
    }
}

/// 一种手柄的全部部件（画法见 parts.rs）。
pub struct Model {
    /// 扳机：画在机身后面，只露出肩键上方的一截。
    pub triggers: Vec<Bar>,
    /// 肩键与小长条件：画在机身上面。
    pub bars: Vec<Bar>,
    pub dpad: DPad,
    pub sticks: [Pt; 2],
    pub keys: Vec<Key>,
    /// 带触摸板（PS）。
    pub touchpad: bool,
    /// 机身丝印：(位置, 文字, 字号)。
    pub decals: Vec<(Pt, &'static str, f32)>,
}
