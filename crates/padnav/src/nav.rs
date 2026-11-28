//! UI 导航原语：键盘 / 手柄 / 鼠标三方共用的光标数学与命令表。
//!
//! 一个界面要同时支持手柄与键盘导航，只需三件事：
//! 1. 一个 [`NavList`]（渲染时按视觉顺序登记命令，光标指向其中一项）
//! 2. 把两种输入都翻译成统一 nav 语义（up / down / left / right /
//!    confirm / back / …）
//! 3. confirm 落到命令表执行（与鼠标点击同一条命令路径）
//!
//! 手柄侧由 pad_nav 的每帧轮询驱动，键盘侧由 input.rs 的按键事件驱动，
//! 两侧共用同一套 nav 处理函数与光标数学——环绕、`None` 兜底这些规则
//! 只写一遍（此前暂停菜单 / 快捷菜单 / 设置面板各写了两份逐字相同的
//! 逻辑，修一次焦点兜底要改两处）。

/// 一维光标步进：±1 环绕；光标未落位（`None`，键盘/手柄还没动过）时
/// ↑↓ 都落首项——破坏性末项（如暂停菜单的「返回库」）绝不做默认焦点。
/// 返回新光标；`len == 0`（无可导航条目）时原样返回。
pub fn nav_step(cursor: Option<usize>, delta: isize, len: usize) -> Option<usize> {
    if len == 0 {
        return cursor;
    }
    let Some(cur) = cursor else {
        return Some(0);
    };
    Some(if delta < 0 {
        if cur == 0 { len - 1 } else { cur - 1 }
    } else {
        (cur + 1) % len
    })
}

/// 环绕下标步进（tab / 栏目 / 筛选这类「环形列表」的 ±1 切换）。
/// `len == 0` 时原样返回。
pub fn cycle_index(cur: usize, delta: isize, len: usize) -> usize {
    if len == 0 {
        return cur;
    }
    (cur as isize + delta).rem_euclid(len as isize) as usize
}

/// 网格感知的 2D 步进（nav 原语）：条目序列携带列数元数据——同一网格
/// 容器的连续段共享列数（渲染端在 Grid 节点子树登记），`None` = 非网格
/// 条目。`delta`：左右 ±1、上下 ±cols。段内环绕（同 [`nav_step`] 的
/// 环约定，内置网格光标同语义）；`None` 条目 ±1 环绕整表；光标越界
/// （列表刷新变短）钳尾。
///
/// 上游：pluginkit-gpui 的 `NavItem::nav_cols`（Grid 节点渲染时自动
/// 打标）与 anyemu 插件面板导航（`plugin_panel_nav`）。任何渲染端只要
/// 用网格容器排版可交互元素，方向键 2D 语义即免费获得——这是「宿主/
/// 插件导航统一」的共用函数落点。
pub fn grid_nav_step(cursor: usize, delta: isize, cols_of: &[Option<usize>]) -> usize {
    let len = cols_of.len();
    if len == 0 {
        return cursor;
    }
    let cur = cursor.min(len - 1);
    let Some(cols) = cols_of[cur] else {
        return ((cur as isize + delta.signum()).rem_euclid(len as isize)) as usize;
    };
    let (mut s, mut e) = (cur, cur + 1);
    while s > 0 && cols_of[s - 1] == Some(cols) {
        s -= 1;
    }
    while e < len && cols_of[e] == Some(cols) {
        e += 1;
    }
    let n = (e - s) as isize;
    ((cur as isize - s as isize + delta).rem_euclid(n) + s as isize) as usize
}

/// 渲染期注册的导航条目表：渲染按视觉顺序把可交互元素的命令填进
/// [`NavList::cmds`]，光标指向其中一项。设置面板（线性表）与系统设置
/// 弹窗（线性表 + `sys_rows` 行界做 2D）共用此类型；手柄确认与键盘
/// Enter 按光标下标执行，鼠标点击闭包携带同一条命令——三条输入路径
/// 汇合到同一个命令执行函数。
///
/// **渲染端必须高亮 `cursor` 处的条目**（描边 / 反色 / 焦点环）——这是
/// 接入 padnav 的硬性约定：padnav 只算光标不画 UI，没有可见焦点，
/// 手柄用户无从知道确认会落在哪里。
pub struct NavList<C> {
    /// 当前光标（`None` = 还没用键盘/手柄动过，纯鼠标交互不受影响）。
    pub cursor: Option<usize>,
    /// 按视觉顺序登记的命令表（渲染时整体重建）。
    pub cmds: Vec<C>,
}

impl<C> NavList<C> {
    pub fn with_cursor(cursor: Option<usize>) -> Self {
        Self {
            cursor,
            cmds: Vec::new(),
        }
    }

    /// 下标处的命令（系统设置弹窗的 2D 导航按扁平下标取）。
    pub fn get(&self, idx: usize) -> Option<&C> {
        self.cmds.get(idx)
    }

    /// 光标处的命令（confirm 执行入口；未落位 / 越界 → `None`）。
    pub fn confirm(&self) -> Option<&C> {
        self.cursor.and_then(|c| self.cmds.get(c))
    }

    /// 光标步进（环绕 + 兜底），落位后高亮与确认都指它。
    pub fn step(&mut self, delta: isize) {
        self.cursor = nav_step(self.cursor, delta, self.cmds.len());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nav_step_wraps_both_directions() {
        // 首项 ↑ 环绕到末项；末项 ↓ 环绕回首项。
        assert_eq!(nav_step(Some(0), -1, 5), Some(4));
        assert_eq!(nav_step(Some(4), 1, 5), Some(0));
        assert_eq!(nav_step(Some(2), 1, 5), Some(3));
        assert_eq!(nav_step(Some(2), -1, 5), Some(1));
    }

    #[test]
    fn nav_step_fallback_starts_at_top() {
        // 线性菜单：↑↓ 从 None 都落首项（继续游戏），不回绕到破坏性末项。
        assert_eq!(nav_step(None, -1, 5), Some(0));
        assert_eq!(nav_step(None, 1, 5), Some(0));
    }

    #[test]
    fn nav_step_empty_list_is_noop() {
        assert_eq!(nav_step(None, 1, 0), None);
        assert_eq!(nav_step(Some(3), -1, 0), Some(3));
    }

    #[test]
    fn cycle_index_wraps() {
        assert_eq!(cycle_index(0, -1, 3), 2);
        assert_eq!(cycle_index(2, 1, 3), 0);
        assert_eq!(cycle_index(1, 1, 3), 2);
        assert_eq!(cycle_index(1, 1, 0), 1);
    }

    #[test]
    fn grid_nav_step_segment_math() {
        // 4 列网格段（8 项）+ 尾部 2 个非网格条目
        let cols = [Some(4); 8]
            .to_vec()
            .into_iter()
            .chain([None, None])
            .collect::<Vec<_>>();
        // 上下 ±4 段内环绕
        assert_eq!(grid_nav_step(0, 4, &cols), 4);
        assert_eq!(grid_nav_step(5, 4, &cols), 1); // 末行环绕回首行
        assert_eq!(grid_nav_step(2, -4, &cols), 6);
        // 左右 ±1
        assert_eq!(grid_nav_step(4, 1, &cols), 5);
        assert_eq!(grid_nav_step(4, -1, &cols), 3); // 行首环绕上行行尾
        // 非网格条目线性环绕整表
        assert_eq!(grid_nav_step(8, 1, &cols), 9);
        assert_eq!(grid_nav_step(9, 1, &cols), 0);
        assert_eq!(grid_nav_step(8, -1, &cols), 7);
        // 光标越界先钳尾再步进（环绕回首项）；空表 no-op
        assert_eq!(grid_nav_step(99, 1, &cols), 0);
        assert_eq!(grid_nav_step(0, 1, &[]), 0);
    }

    #[test]
    fn nav_list_step_confirm_roundtrip() {
        let mut nav = NavList::with_cursor(None);
        nav.cmds = vec![10, 20, 30];
        assert_eq!(nav.confirm(), None);
        nav.step(1);
        assert_eq!(nav.confirm(), Some(&10));
        nav.step(1);
        nav.step(1);
        assert_eq!(nav.confirm(), Some(&30));
        nav.step(1);
        assert_eq!(nav.confirm(), Some(&10)); // 末项环绕回首项
        nav.step(-1);
        assert_eq!(nav.confirm(), Some(&30));
    }
}
