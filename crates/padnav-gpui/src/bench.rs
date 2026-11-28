//! 手柄测试台面板：状态行 / 设备明细 / 手柄外形 / 舞台（mockup）/ 摇杆读数 /
//! 标准按键表 / 扩展键（可重命名）。
//!
//! 每块是一个组件函数，[`render`] 只负责把它们按顺序拼起来。面板自身只显示 +
//! 少量鼠标交互，不存状态：这一帧的东西由 [`BenchProps`] 递进来，会改宿主状态
//! 的点击（测试模式开关、重命名的打开 / 保存 / 取消）经 [`BenchHooks`] 回给
//! 宿主。手柄导航在宿主那一侧——把整块测试台登记成页面的最后一站（确认 =
//! 进入测试模式），光标落点经 [`BenchFocus`] 告诉面板。

mod status;

use std::rc::Rc;

use crate::afterglow::Afterglow;
use crate::mockup::{Layout, PadMockup, ink_on};
use gpui_kit::component::button::Button;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::{
    AnyElement, App, ClickEvent, Div, Entity, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window, base::StyledExt, div, px, rgb,
};
use gpui_theme::{
    accent, accent_dim, border, mono, r_md, r_sm, sunken, surface, surface_hover, text, text_faint,
    text_muted,
};
use padnav::{
    PAD_BUTTONS, PadLive, device_deadzone, device_label, face_labels, family_note, pad_button_label,
};
pub use status::BenchStatus;

/// 退出测试模式的手柄组合（控件 id）：两颗肩键同时按住。测试模式里每颗键
/// 都要能单独试，所以退出不能占用任何一颗键。
const BENCH_EXIT_CHORD: [&str; 2] = ["lt", "rt"];

/// 面板里一个按钮的点击。
pub type OnClick = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
/// 「名」按钮的点击：参数是要重命名的控件 id。
pub type OnRename = Box<dyn Fn(&String, &mut Window, &mut App)>;

/// 手柄导航光标与测试台的关系（宿主渲染时算好交给面板）。
#[derive(Clone, Copy, Default)]
pub struct BenchFocus {
    /// 光标落在「测试模式」那一行。
    pub toggle: bool,
    /// 光标落在测试台的任意一行（舞台描焦点环）。
    pub any: bool,
}

/// 面板里会改宿主状态的点击。签名与 `Context::listener` 直出的一致，宿主拿
/// `cx.listener(...)` 装箱即可。
pub struct BenchHooks {
    /// 「测试模式 / 退出测试」按钮。
    pub toggle: OnClick,
    /// 扩展键的「名」：打开这颗键（控件 id）的重命名编辑器。
    pub rename: OnRename,
    /// 重命名编辑器的「保存」。
    pub save: OnClick,
    /// 重命名编辑器的「取消」。
    pub cancel: OnClick,
}

/// 重命名编辑器开着的时候：正在改名的控件与它的输入框。编辑器的开关和
/// 输入框都归宿主，面板只负责摆出来。
#[derive(Clone)]
pub struct RenameEdit {
    /// 正在重命名的控件 id。
    pub control: String,
    /// 它的输入框。
    pub input: Entity<InputState>,
}

/// 测试台面板这一帧要显示的东西。
pub struct BenchProps {
    /// mockup 画成哪种外形（用户选的，或跟随检测到的手柄）。
    pub layout: Layout,
    /// 编辑目标：设备硬件 key（"" = 共享默认层）。摇杆死区、按键的显示名按它取。
    pub target: String,
    /// 测试模式中（手柄按键只点亮这里）：状态行变成横幅。
    pub testing: bool,
    /// 手柄导航光标与测试台的关系。
    pub focus: BenchFocus,
    /// 「手柄外形」选项 chip，紧挨着舞台（样式归宿主）。
    pub shapes: Vec<AnyElement>,
    /// 重命名编辑器开着时；`None` = 关着。
    pub rename: Option<RenameEdit>,
}

/// 手柄上的退出组合（`BENCH_EXIT_CHORD`）此刻是否按住。测试模式里导航已经
/// 停了，宿主得绕过分发直接查原始按键。
pub fn bench_exit_requested(live: &PadLive) -> bool {
    BENCH_EXIT_CHORD
        .iter()
        .all(|id| live.pressed.iter().any(|p| p == id))
}

/// 测试台面板。`live` 是这一帧的手柄快照；`glow` 记着点亮余晖，宿主每帧
/// 先 [`Afterglow::track`] 一次。
pub fn render(
    live: &PadLive,
    glow: &Afterglow,
    props: BenchProps,
    hooks: BenchHooks,
) -> AnyElement {
    let BenchProps {
        layout,
        target,
        testing,
        focus,
        shapes,
        rename,
    } = props;
    let connected = !live.connected.is_empty();
    let deadzone = device_deadzone(Some(&target));
    let mockup = PadMockup::new(layout, glow.mockup_state(live)).deadzone(deadzone);
    let hooks = Rc::new(hooks);
    let status = BenchStatus::new()
        .connected(live.connected.len())
        .testing(testing)
        .focused(focus.toggle)
        .confirm(face_labels().map(|(confirm, _, _)| confirm))
        .on_toggle({
            let hooks = Rc::clone(&hooks);
            move |ev, window, cx| (hooks.toggle)(ev, window, cx)
        });

    div()
        .v_flex()
        .gap(px(10.0))
        .p(px(12.0))
        .rounded(px(r_md()))
        .border_1()
        .border_color(rgb(border()))
        .bg(rgb(surface()))
        .child(status)
        .children(connected.then(|| devices(live)))
        .child(shapes_row(shapes))
        .child(stage(mockup, testing || focus.any))
        .child(caption(format!(
            "摇杆帽上的小环是死区边界（{deadzone:.2}，上方「摇杆死区」可调）：帽心落在环内 = 读数被当作零"
        )))
        .child(readouts(live, deadzone))
        .child(controls(live))
        .child(caption(
            "扩展按键（标准布局之外，可在「动作」「键位」栏目绑定为手柄键；点「名」重命名）：",
        ))
        .child(extras(live, &target, &hooks))
        .children(
            rename
                .as_ref()
                .map(|edit| rename_editor(edit, &target, &hooks)),
        )
        .into_any_element()
}

/// 设备明细：每只手柄一行信息小片 + 家族说明。
fn devices(live: &PadLive) -> AnyElement {
    let mut rows = div().v_flex().gap_1();
    for (_, info) in &live.info {
        let usb = info.key.strip_prefix("usb-").map(|id| format!("USB {id}"));
        rows = rows.child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_1()
                .child(chip(info.name.clone(), Tone::Strong))
                .child(chip(format!("电量 {}", info.power), Tone::Plain))
                .child(chip(
                    if info.rumble {
                        "震动 可用"
                    } else {
                        "震动 后端不支持"
                    }
                    .to_string(),
                    Tone::Plain,
                ))
                .children(usb.map(caption))
                .child(caption(family_note(&info.name))),
        );
    }
    let mut col = div().v_flex().gap_1().child(rows);
    if live.info.is_empty() {
        col = col.child(caption(
            "（电量与震动能力取决于系统后端：macOS 的 HID 不上报电量时显示未知）",
        ));
    }
    col.into_any_element()
}

/// 「手柄外形」选项行：紧挨着舞台，选哪个立刻在下面的手柄上看到。
fn shapes_row(shapes: Vec<AnyElement>) -> AnyElement {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_2()
        .child(caption("手柄外形"))
        .children(shapes)
        .child(caption(
            "「自动」跟随检测到的手柄类型；未识别时画 Xbox 外形",
        ))
        .into_any_element()
}

/// 舞台：下沉底色上居中放手柄 mockup。`lit`（测试模式中，或导航光标落在
/// 测试台上）时描一圈强调色。
fn stage(mockup: PadMockup, lit: bool) -> AnyElement {
    div()
        .relative()
        .rounded(px(r_md()))
        .bg(rgb(sunken()))
        .flex()
        .justify_center()
        .child(mockup)
        // 焦点环盖在舞台上、不占布局：进出测试模式时舞台尺寸不动。
        .children(lit.then(|| {
            div()
                .absolute()
                .inset_0()
                .rounded(px(r_md()))
                .border_1()
                .border_color(rgb(accent()))
        }))
        .into_any_element()
}

/// 两根摇杆的读数；越出死区后染强调色。
fn readouts(live: &PadLive, deadzone: f32) -> AnyElement {
    let stick = |label: &str, (x, y): (f32, f32)| {
        let color = if x * x + y * y > deadzone * deadzone {
            accent()
        } else {
            text_muted()
        };
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(caption(label))
            .child(
                div()
                    .font_family(mono())
                    .text_size(px(12.0))
                    .text_color(rgb(color))
                    .child(format!("X {x:+.2}   Y {y:+.2}")),
            )
    };
    div()
        .flex()
        .gap(px(20.0))
        .child(stick("左摇杆", live.left_stick))
        .child(stick("右摇杆", live.right_stick))
        .into_any_element()
}

/// 标准按键表：按下点亮，带模拟量的附读数。mockup 上没有位置的 C / Z 键也在这里亮。
fn controls(live: &PadLive) -> AnyElement {
    let mut row = div().flex().flex_wrap().gap_1();
    for (id, label) in PAD_BUTTONS {
        let (lit, value) = reading(live, id);
        let text = if value > 0.01 {
            format!("{label} {value:.2}")
        } else {
            (*label).to_string()
        };
        row = row.child(chip(text, if lit { Tone::Lit } else { Tone::Plain }));
    }
    row.into_any_element()
}

/// 扩展按键（背键、M1-M4、热键…）：手柄以动态 id 上报的都在这里，每颗带一个
/// 「名」按钮打开重命名。
fn extras(live: &PadLive, target: &str, hooks: &Rc<BenchHooks>) -> AnyElement {
    let mut ids: Vec<String> = live
        .values
        .iter()
        .map(|(n, _)| n.clone())
        .chain(live.pressed.iter().cloned())
        .filter(|n| n.starts_with("code-"))
        .collect();
    ids.sort();
    ids.dedup();
    let mut row = div().flex().flex_wrap().gap_1();
    if ids.is_empty() {
        return row
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(rgb(text_faint()))
                    .child("（手柄没有报告标准布局之外的按键）"),
            )
            .into_any_element();
    }
    for id in ids {
        let (lit, value) = reading(live, &id);
        let base = device_label(Some(target), &id).unwrap_or_else(|| pad_button_label(&id));
        let text = if value > 0.01 {
            format!("{base} {value:.2}")
        } else {
            base
        };
        row = row.child(
            div()
                .flex()
                .items_center()
                .gap_1()
                .child(chip(text, if lit { Tone::Lit } else { Tone::Plain }))
                .child(
                    div()
                        .id(format!("debug-rename-{id}"))
                        .px_1()
                        .py(px(2.0))
                        .rounded(px(r_sm()))
                        .cursor_pointer()
                        .text_size(px(10.0))
                        .bg(rgb(surface()))
                        .text_color(rgb(text_muted()))
                        .hover(|s| s.bg(rgb(accent_dim())).text_color(rgb(gpui_theme::text())))
                        .on_click({
                            let hooks = Rc::clone(hooks);
                            move |_ev, window, cx| (hooks.rename)(&id, window, cx)
                        })
                        .child("名"),
                ),
        );
    }
    row.into_any_element()
}

/// Inline rename editor shown while an (often unknown) control is
/// being renamed: type a name, press Enter or 保存.
fn rename_editor(edit: &RenameEdit, target: &str, hooks: &Rc<BenchHooks>) -> AnyElement {
    let control = edit.control.as_str();
    let current = device_label(Some(target), control).unwrap_or_else(|| pad_button_label(control));
    div()
        .flex()
        .items_center()
        .gap_2()
        .child(
            div()
                .text_size(px(11.0))
                .text_color(rgb(text_faint()))
                .child(format!("重命名 {}（当前：{}）→", control, current)),
        )
        .child(Input::new(&edit.input).w(px(180.0)).text_size(px(12.0)))
        .child(Button::new("rename-save").label("保存").on_click({
            let hooks = Rc::clone(hooks);
            move |ev, window, cx| (hooks.save)(ev, window, cx)
        }))
        .child(Button::new("rename-cancel").label("取消").on_click({
            let hooks = Rc::clone(hooks);
            move |ev, window, cx| (hooks.cancel)(ev, window, cx)
        }))
        .into_any_element()
}

/// 某个控件此刻是否按住、模拟量读数（0..1）。
fn reading(live: &PadLive, id: &str) -> (bool, f32) {
    (
        live.pressed.iter().any(|p| p == id),
        live.values
            .iter()
            .find(|(n, _)| n == id)
            .map_or(0.0, |(_, v)| *v),
    )
}

enum Tone {
    /// 设备名这类要突出的：正文色。
    Strong,
    Plain,
    /// 按下点亮：强调色实底。
    Lit,
}

/// 测试台里的状态小片（设备信息 / 按键表）。
fn chip(label: String, tone: Tone) -> AnyElement {
    let lit = matches!(tone, Tone::Lit);
    div()
        .px_2()
        .py_1()
        .rounded(px(r_sm()))
        .text_size(px(11.0))
        .border_1()
        .border_color(rgb(if lit { accent() } else { border() }))
        .bg(rgb(match tone {
            Tone::Strong => surface_hover(),
            Tone::Plain => gpui_theme::surface2(),
            Tone::Lit => accent(),
        }))
        .text_color(match tone {
            Tone::Strong => gpui_kit::Hsla::from(rgb(text())),
            Tone::Plain => gpui_kit::Hsla::from(rgb(text_muted())),
            Tone::Lit => ink_on(None),
        })
        .child(label)
        .into_any_element()
}

/// 小号灰色说明文字。
fn caption(label: impl Into<String>) -> Div {
    div()
        .text_size(px(11.0))
        .text_color(rgb(text_faint()))
        .child(label.into())
}

#[cfg(test)]
mod tests {
    use super::bench_exit_requested;
    use padnav::PadLive;

    /// 退出测试模式的组合：两颗肩键都按住才算——单按一颗不行，它也要能单独试。
    #[test]
    fn bench_exit_needs_both_shoulders() {
        let mut live = PadLive::default();
        assert!(!bench_exit_requested(&live));
        live.pressed.push("lt".into());
        assert!(!bench_exit_requested(&live), "只按一颗肩键不能退出测试模式");
        live.pressed.push("south".into());
        assert!(!bench_exit_requested(&live));
        live.pressed.push("rt".into());
        assert!(bench_exit_requested(&live));
    }
}
