//! 手柄文本输入：虚拟键盘模型（英文大小写 + 数字 + 常用密码符号），GPUI 无关。
//!
//! 职责切分：键盘网格的状态（当前页 / 光标）与「nav 事件 → 字符 / 退格 /
//! 提交」的翻译在这里；网格的渲染与**焦点高亮是宿主必须实现的部分**——
//! 光标所在格必须画出可见高亮（描边 / 反色 / 焦点环），否则手柄用户无从
//! 知道确认会落在哪格（见 README「接入约定」）。方向长按重复由
//! [`crate::PadNavDriver`] 统一处理：宿主把每帧 poll 出的 nav 事件原样喂给
//! [`PadKeyboard::handle_nav`]，按住方向即连续移格。
//!
//! 三页循环：`ABC`（大写）→ `abc`（小写）→ `123`（数字 + 常用密码符号），
//! 肩键或网格上的「切换」键翻页。`back`（B）固定为退格——主机惯例；
//! 提交 / 取消是网格上的显式键，输入缓冲区归宿主管理（padnav 只出事件，
//! 不存文本）。

use crate::nav::cycle_index;

/// 键盘网格上的一格。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PadKey {
    /// 字符键：确认输出该字符。
    Char(char),
    /// 空格（输出 `' '`；单独成键只为渲染占一整格）。
    Space,
    /// 退格。
    Backspace,
    /// 提交：宿主完成输入（关键盘 / 确认文本框）。
    Submit,
    /// 取消：宿主放弃输入。
    Cancel,
    /// 切到下一页（与肩键同效，纯为可发现性）。
    Switch,
}

/// 一个字符页：名字（页签文案）+ 行表。行表必须非空，每行必须非空。
#[derive(Debug)]
pub struct PadPage {
    pub name: &'static str,
    pub rows: &'static [&'static [PadKey]],
}

use PadKey::{Backspace, Cancel, Char, Space, Submit, Switch};

/// 底部动作行（每页共享）：切换 / 空格 / 退格 / 取消 / 完成。
const ACTION_ROW: &[PadKey] = &[Switch, Space, Backspace, Cancel, Submit];

/// 全部字符页（`PadKeyboard` 默认布局）。宿主想要自定义布局时直接
/// 自己攒 [`PadPage`] 列表喂给 [`PadKeyboard::with_layout`]。
pub const PAGES: &[PadPage] = &[
    PadPage {
        name: "ABC",
        rows: &[
            &[
                Char('Q'),
                Char('W'),
                Char('E'),
                Char('R'),
                Char('T'),
                Char('Y'),
                Char('U'),
                Char('I'),
                Char('O'),
                Char('P'),
            ],
            &[
                Char('A'),
                Char('S'),
                Char('D'),
                Char('F'),
                Char('G'),
                Char('H'),
                Char('J'),
                Char('K'),
                Char('L'),
            ],
            &[
                Char('Z'),
                Char('X'),
                Char('C'),
                Char('V'),
                Char('B'),
                Char('N'),
                Char('M'),
            ],
            ACTION_ROW,
        ],
    },
    PadPage {
        name: "abc",
        rows: &[
            &[
                Char('q'),
                Char('w'),
                Char('e'),
                Char('r'),
                Char('t'),
                Char('y'),
                Char('u'),
                Char('i'),
                Char('o'),
                Char('p'),
            ],
            &[
                Char('a'),
                Char('s'),
                Char('d'),
                Char('f'),
                Char('g'),
                Char('h'),
                Char('j'),
                Char('k'),
                Char('l'),
            ],
            &[
                Char('z'),
                Char('x'),
                Char('c'),
                Char('v'),
                Char('b'),
                Char('n'),
                Char('m'),
            ],
            ACTION_ROW,
        ],
    },
    PadPage {
        name: "123",
        rows: &[
            &[
                Char('1'),
                Char('2'),
                Char('3'),
                Char('4'),
                Char('5'),
                Char('6'),
                Char('7'),
                Char('8'),
                Char('9'),
                Char('0'),
            ],
            &[
                Char('-'),
                Char('/'),
                Char(':'),
                Char(';'),
                Char('('),
                Char(')'),
                Char('$'),
                Char('&'),
                Char('@'),
                Char('"'),
            ],
            &[
                Char('.'),
                Char(','),
                Char('?'),
                Char('!'),
                Char('\''),
                Char('+'),
                Char('='),
                Char('*'),
                Char('#'),
                Char('%'),
            ],
            ACTION_ROW,
        ],
    },
];

/// [`PadKeyboard::handle_nav`] 吐出的文本事件（输入缓冲区归宿主）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PadTextEvent {
    /// 输入一个字符（空格也是它，`' '`）。
    Char(char),
    /// 删掉缓冲区末尾一个字符。
    Backspace,
    /// 完成输入。
    Submit,
    /// 放弃输入。
    Cancel,
}

/// 手柄虚拟键盘状态机：当前页 + 光标。宿主持有它，渲染当前页网格并
/// **高亮 [`PadKeyboard::cursor`] 所在格**，每帧把 [`crate::PadNavDriver`]
/// poll 出的 nav 事件喂进 [`PadKeyboard::handle_nav`]。
#[derive(Debug, Clone)]
pub struct PadKeyboard {
    pages: &'static [PadPage],
    page: usize,
    row: usize,
    col: usize,
}

impl Default for PadKeyboard {
    fn default() -> Self {
        Self::new()
    }
}

impl PadKeyboard {
    /// 默认布局（[`PAGES`]），光标落 (0, 0)。
    pub fn new() -> Self {
        Self::with_layout(PAGES)
    }

    /// 自定义布局。页与行必须非空。
    pub fn with_layout(pages: &'static [PadPage]) -> Self {
        Self {
            pages,
            page: 0,
            row: 0,
            col: 0,
        }
    }

    /// 当前页。
    pub fn page(&self) -> &'static PadPage {
        &self.pages[self.page]
    }

    /// 当前页在布局中的下标（宿主渲染页签高亮用）。
    pub fn page_index(&self) -> usize {
        self.page
    }

    /// 布局总页数。
    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    /// 光标 `(row, col)`——**渲染端必须在此格画焦点高亮**。
    pub fn cursor(&self) -> (usize, usize) {
        (self.row, self.col)
    }

    /// 光标所在格的键。
    pub fn key(&self) -> PadKey {
        self.pages[self.page].rows[self.row][self.col]
    }

    /// 光标直接落位（鼠标点击网格时先落位再 confirm）；越界钳回合法
    /// 位置。
    pub fn set_cursor(&mut self, row: usize, col: usize) {
        self.row = row.min(self.pages[self.page].rows.len() - 1);
        self.col = col.min(self.pages[self.page].rows[self.row].len() - 1);
    }

    /// 键的渲染文案。`Switch` 的文案是下一页的页名（如 `abc`），
    /// 让用户看得见下一站是哪。
    pub fn key_label(&self, key: PadKey) -> String {
        match key {
            PadKey::Char(c) => c.to_string(),
            PadKey::Space => "空格".into(),
            PadKey::Backspace => "⌫".into(),
            PadKey::Submit => "完成".into(),
            PadKey::Cancel => "取消".into(),
            PadKey::Switch => self.pages[(self.page + 1) % self.pages.len()].name.into(),
        }
    }

    /// 喂一条 nav 事件（[`crate::PadNavDriver`] poll 的输出原样转发）。
    /// 返回本事件产生的文本动作；`None` = 只是移了光标 / 翻了页 /
    /// 语义与键盘无关（`menu` / `info` 等留给宿主）。
    ///
    /// 语义表：←→ 行内环绕；↑↓ 行间环绕（列位保持，越界钳到行末）；
    /// 肩键翻页；确认 = 输出光标格（「切换」格只翻页）；`back`（B）=
    /// 退格（主机惯例，不动光标）。
    pub fn handle_nav(&mut self, nav: &str) -> Option<PadTextEvent> {
        match nav {
            "left" | "right" => {
                let len = self.pages[self.page].rows[self.row].len();
                let delta: isize = if nav == "left" { -1 } else { 1 };
                self.col = cycle_index(self.col, delta, len);
            }
            "up" | "down" => {
                let delta: isize = if nav == "up" { -1 } else { 1 };
                self.row = cycle_index(self.row, delta, self.pages[self.page].rows.len());
                // 列位保持；新行更短时钳到行末。
                self.col = self.col.min(self.pages[self.page].rows[self.row].len() - 1);
            }
            "shoulder-left" => self.cycle_page(-1),
            "shoulder-right" => self.cycle_page(1),
            "confirm" => {
                return match self.key() {
                    PadKey::Char(c) => Some(PadTextEvent::Char(c)),
                    PadKey::Space => Some(PadTextEvent::Char(' ')),
                    PadKey::Backspace => Some(PadTextEvent::Backspace),
                    PadKey::Submit => Some(PadTextEvent::Submit),
                    PadKey::Cancel => Some(PadTextEvent::Cancel),
                    PadKey::Switch => {
                        self.cycle_page(1);
                        None
                    }
                };
            }
            "back" => return Some(PadTextEvent::Backspace),
            _ => {}
        }
        None
    }

    fn cycle_page(&mut self, delta: isize) {
        self.page = cycle_index(self.page, delta, self.pages.len());
        // 新页行数 / 行长可能不同，光标钳回合法位置。
        self.row = self.row.min(self.pages[self.page].rows.len() - 1);
        self.col = self.col.min(self.pages[self.page].rows[self.row].len() - 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 寻址辅助：从 (0,0) 出发，先肩键翻到目标页，再 down×r、right×c，
    /// 最后 confirm——得到触达字符 `target` 的完整 nav 步骤序列。
    fn addr(target: char) -> Vec<&'static str> {
        for (pi, page) in PAGES.iter().enumerate() {
            for (ri, row) in page.rows.iter().enumerate() {
                if let Some(ci) = row.iter().position(|k| *k == PadKey::Char(target)) {
                    let mut steps: Vec<&'static str> = Vec::new();
                    for _ in 0..pi {
                        steps.push("shoulder-right");
                    }
                    for _ in 0..ri {
                        steps.push("down");
                    }
                    for _ in 0..ci {
                        steps.push("right");
                    }
                    steps.push("confirm");
                    return steps;
                }
            }
        }
        panic!("char {target:?} not in layout");
    }

    /// 逐字符敲入 `text`：每个字符用一块新键盘按寻址步骤走（键盘无
    /// 缓冲区，文本在测试里另行拼接，与真实宿主把草稿存宿主侧一致）。
    fn type_text(text: &str) -> String {
        let mut out = String::new();
        for c in text.chars() {
            let mut kb = PadKeyboard::new();
            for step in addr(c) {
                if let Some(ev) = kb.handle_nav(step) {
                    match ev {
                        PadTextEvent::Char(ch) => out.push(ch),
                        _ => panic!("unexpected {ev:?} while typing {c:?}"),
                    }
                }
            }
        }
        out
    }

    #[test]
    fn types_uppercase_lowercase_digits() {
        assert_eq!(type_text("Hi5"), "Hi5");
    }

    #[test]
    fn space_backspace_submit_cancel_via_keys() {
        let mut kb = PadKeyboard::new();
        // 动作行在第 4 行（row 3）：down×3 → (3,0)=切换。
        for _ in 0..3 {
            kb.handle_nav("down");
        }
        assert_eq!(kb.cursor(), (3, 0));
        assert_eq!(kb.key(), PadKey::Switch);
        // 确认「切换」只翻页，不出事件；页名 ABC → abc。
        assert_eq!(kb.handle_nav("confirm"), None);
        assert_eq!(kb.page().name, "abc");
        // 右移到空格。
        kb.handle_nav("right");
        assert_eq!(kb.handle_nav("confirm"), Some(PadTextEvent::Char(' ')));
        // ⌫ 格。
        kb.handle_nav("right");
        assert_eq!(kb.handle_nav("confirm"), Some(PadTextEvent::Backspace));
        // 取消格。
        kb.handle_nav("right");
        assert_eq!(kb.handle_nav("confirm"), Some(PadTextEvent::Cancel));
        // 完成格。
        kb.handle_nav("right");
        assert_eq!(kb.handle_nav("confirm"), Some(PadTextEvent::Submit));
    }

    #[test]
    fn back_key_is_backspace_and_keeps_cursor() {
        let mut kb = PadKeyboard::new();
        kb.handle_nav("right");
        let before = kb.cursor();
        assert_eq!(kb.handle_nav("back"), Some(PadTextEvent::Backspace));
        assert_eq!(kb.cursor(), before);
    }

    #[test]
    fn horizontal_wrap_within_row() {
        let mut kb = PadKeyboard::new();
        // 第 0 行 10 键：left 从 (0,0) 环绕到 (0,9)。
        kb.handle_nav("left");
        assert_eq!(kb.cursor(), (0, 9));
        kb.handle_nav("right");
        assert_eq!(kb.cursor(), (0, 0));
    }

    #[test]
    fn vertical_move_keeps_column_clamped() {
        let mut kb = PadKeyboard::new();
        // (0,9) 下移到第 1 行（9 键）→ 列钳到 8。
        kb.handle_nav("left");
        kb.handle_nav("down");
        assert_eq!(kb.cursor(), (1, 8));
        // 再下移到第 2 行（7 键）→ 钳到 6。
        kb.handle_nav("down");
        assert_eq!(kb.cursor(), (2, 6));
    }

    #[test]
    fn shoulder_cycles_pages_and_clamps() {
        let mut kb = PadKeyboard::new();
        kb.handle_nav("left"); // (0,9)
        kb.handle_nav("shoulder-right"); // ABC → abc，首行同为 10 键，列位保持
        assert_eq!(kb.page().name, "abc");
        assert_eq!(kb.cursor(), (0, 9));
        // abc 第 2 行只有 9 键：下移后列钳到 8；上移回首行列位保持 8
        // （列位保持，不自动恢复）。
        kb.handle_nav("down");
        assert_eq!(kb.cursor(), (1, 8));
        kb.handle_nav("up");
        assert_eq!(kb.cursor(), (0, 8));
        kb.handle_nav("shoulder-right"); // abc → 123
        assert_eq!(kb.page().name, "123");
        kb.handle_nav("shoulder-right"); // 123 → ABC（环绕）
        assert_eq!(kb.page().name, "ABC");
        kb.handle_nav("shoulder-left"); // ABC → 123（反向环绕）
        assert_eq!(kb.page().name, "123");
    }

    #[test]
    fn digit_page_has_digits_in_order() {
        assert_eq!(type_text("42"), "42");
        assert_eq!(type_text("09"), "09");
        // 123 页第二三行是常用密码符号。
        assert_eq!(type_text("-/@"), "-/@");
        assert_eq!(type_text(".#'"), ".#'");
    }

    #[test]
    fn key_labels_nonempty() {
        let kb = PadKeyboard::new();
        for page in PAGES {
            for row in page.rows {
                for &key in *row {
                    assert!(!kb.key_label(key).is_empty());
                }
            }
        }
        // Switch 的文案指向下一页。
        assert_eq!(kb.key_label(PadKey::Switch), "abc");
    }

    #[test]
    fn unrelated_nav_semantics_are_ignored() {
        let mut kb = PadKeyboard::new();
        for nav in ["menu", "info", "manage", "panel", "page-left", "page-right"] {
            assert_eq!(kb.handle_nav(nav), None);
            assert_eq!(kb.cursor(), (0, 0));
        }
    }
}
