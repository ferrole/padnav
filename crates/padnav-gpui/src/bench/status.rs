//! 测试台的状态行与测试模式横幅：没接手柄 / 接了手柄 / 测试模式中，三种
//! 样子。只依赖 gpui-kit 与主题 token，不认识应用状态。

use gpui_kit::{
    AnyElement, App, ClickEvent, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    StatefulInteractiveElement, Styled, Window, div, px, rgb,
};
use gpui_theme::{
    accent, accent_dim, border, ctrl_px, ctrl_py, ok, r_sm, surface, surface_hover, text,
    text_faint, text_muted, warn,
};

/// 退出测试模式的手柄组合，印在提示里（组合本身由面板那一侧按原始按键
/// 判定）。
pub(crate) const EXIT_CHORD: &str = "L1 + R1";

/// 「测试模式」/「退出测试」按钮的点击回调。
type OnToggle = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// 状态行 / 测试模式横幅。
#[derive(IntoElement)]
pub struct BenchStatus {
    /// 已连接的手柄数。
    connected: usize,
    /// 测试模式中：横幅高亮，说明怎么退出。
    testing: bool,
    /// 手柄导航光标落在测试台上：按钮显示为选中，提示改成「按确认键开始」。
    focused: bool,
    /// 手柄确认键的印字（Xbox "A" / Switch "B" / PS "✕"）。
    confirm: Option<&'static str>,
    /// 「测试模式」/「退出测试」按钮的点击。
    on_toggle: Option<OnToggle>,
}

impl BenchStatus {
    pub fn new() -> Self {
        Self {
            connected: 0,
            testing: false,
            focused: false,
            confirm: None,
            on_toggle: None,
        }
    }

    pub fn connected(mut self, count: usize) -> Self {
        self.connected = count;
        self
    }

    pub fn testing(mut self, on: bool) -> Self {
        self.testing = on;
        self
    }

    pub fn focused(mut self, on: bool) -> Self {
        self.focused = on;
        self
    }

    pub fn confirm(mut self, label: Option<&'static str>) -> Self {
        self.confirm = label;
        self
    }

    pub fn on_toggle(
        mut self,
        on_toggle: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_toggle = Some(Box::new(on_toggle));
        self
    }
}

impl Default for BenchStatus {
    fn default() -> Self {
        Self::new()
    }
}

impl RenderOnce for BenchStatus {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let Self {
            connected,
            testing,
            focused,
            confirm,
            on_toggle,
        } = self;
        let offline = connected == 0;
        let (title, hint) = if testing {
            (
                "测试中".to_string(),
                format!("手柄按键只点亮这里，不操作界面 · 退出：同时按 {EXIT_CHORD}，或按 Esc"),
            )
        } else if offline {
            (
                "未检测到手柄".to_string(),
                "接上 USB 线，或按任意键唤醒蓝牙手柄".to_string(),
            )
        } else {
            let title = format!("已连接 {connected} 个手柄");
            match (focused, confirm) {
                (true, Some(confirm)) => (
                    title,
                    format!("按 {confirm} 开始测试：手柄按键只点亮这里，不操作界面"),
                ),
                // 没聚焦时手柄同时在操作这个页面（按 B 就关页），得说清楚怎么
                // 才能专心试手柄。
                (false, Some(confirm)) => (
                    title,
                    format!("手柄也在操作本页 · 专心试手柄：光标移到这里按 {confirm}"),
                ),
                _ => (title, "按 Enter 或点「测试模式」即可专心试手柄".to_string()),
            }
        };
        let tone = if testing {
            accent()
        } else if offline {
            warn()
        } else {
            text()
        };
        let dot = div()
            .size(px(8.0))
            .flex_shrink_0()
            .rounded_full()
            .bg(rgb(if testing {
                accent()
            } else if offline {
                warn()
            } else {
                ok()
            }));
        let mut row = div().flex().flex_wrap().items_center().gap_2();
        if testing {
            row = row
                .px_2()
                .py_1()
                .rounded(px(r_sm()))
                .border_1()
                .border_color(rgb(accent()))
                .bg(rgb(accent_dim()));
        }
        row.child(dot)
            .child(div().text_size(px(13.0)).text_color(rgb(tone)).child(title))
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(rgb(if testing { text_muted() } else { text_faint() }))
                    .child(hint),
            )
            .children((!offline).then(|| toggle(testing, focused, on_toggle)))
    }
}

/// 「测试模式」/「退出测试」：与设置项 chip 同款——选中 = 暗强调填充 +
/// 强调描边 + 强调字。没接手柄时不显示（没有东西可测）。
fn toggle(testing: bool, focused: bool, on_toggle: Option<OnToggle>) -> AnyElement {
    let on = testing || focused;
    div()
        .id("pad-bench-toggle")
        .px(px(ctrl_px()))
        .py(px(ctrl_py()))
        .rounded(px(r_sm()))
        .cursor_pointer()
        .text_size(px(12.0))
        .border_1()
        .border_color(rgb(if on { accent() } else { border() }))
        .bg(rgb(if on { accent_dim() } else { surface() }))
        .text_color(rgb(if on { accent() } else { text_muted() }))
        .hover(|s| {
            s.border_color(rgb(accent()))
                .bg(rgb(surface_hover()))
                .text_color(rgb(accent()))
        })
        .on_click(move |ev, window, cx| {
            if let Some(on_toggle) = &on_toggle {
                on_toggle(ev, window, cx);
            }
        })
        .child(if testing {
            "退出测试"
        } else {
            "测试模式"
        })
        .into_any_element()
}
