# padnav

手柄（主机式）UI 导航与输入映射服务，宿主无关。从 anyemu 前端外移而来，
下游前端（netroom 面板、测试台、其他模拟器宿主）依赖它即可获得与 anyemu
一致的手柄操作体验——**应用进程全程手柄可玩可导航，不碰键盘也能完成
全部 UI 操作**。

## 提供什么

| 模块 | 内容 |
|---|---|
| `service` | gilrs 手柄服务：控件命名（Xbox / PS / Switch 布局归一到标准位）、边沿检测、按键捕获（「按任意键…」）、动作热键分发、mode/Home 键呼出暂停菜单的 takeover 策略。落点经 [`PadSink`] trait 由宿主实现 |
| `bindings` | 键盘/手柄共用的绑定表（一控件 ↔ 一按键，连发 turbo 独立行，键位全局唯一）+ JSON 持久化 |
| `driver` | `PadNavDriver` 轮询驱动器：把 PadLive 快照翻译成 nav 语义事件（边沿检测、方向键长按重复 400ms/140ms、上下文切换基线重建），GPUI 无关 |
| `nav` | UI 导航原语：`nav_step`（±1 环绕 + None 兜底落首项）、`cycle_index`（环形列表）、`NavList`（渲染期命令表）——键盘 / 手柄 / 鼠标三方共用的光标数学 |
| `text` | 手柄文本输入：`PadKeyboard` 虚拟键盘模型（ABC / abc / 123 三页：英文大小写 + 数字 + 常用密码符号），宿主渲染网格、padnav 出光标与字符事件 |

依赖极轻：只有 `gilrs`、`serde`、`serde_json`。UI 框架无关（anyemu 用
GPUI，宿主用什么都行）。配套的 GPUI 组件（手柄测试台：mockup / 状态行 /
面板）在同一仓库的 crate
[`padnav-gpui`](https://github.com/ferrole/padnav/tree/master/crates/padnav-gpui)，
用法见它的 README。

## 接入约定：焦点高亮（下游必须实现）

**padnav 只提供光标，不渲染 UI。** 光标可落位的元素，宿主必须画出
**可见的焦点高亮**（描边 / 反色 / 焦点环，任选其一但要一眼可辨）：

- `NavList` / 线性光标 → 高亮 `cursor` 下标处的条目；
- 2D 网格（虚拟键盘、卡片网格）→ 高亮 `(row, col)` 所在格；
- 插件控件表 → 高亮 `nav_focus` 指向的控件。

没有可见焦点，手柄用户无从知道「确认」会落在哪里——导航等于没有做。
这是接入 padnav 的硬性约定，不是可选的打磨项。参考实现：anyemu 库
卡片高亮、游戏大厅 `focus_ring`（accent 描边 + 半透明底）、暂停菜单
光标条。焦点高亮请配移动音效（可选）与滚动跟随（焦点移动时把落点
滚进可视区）一起做，三者合起来才是完整的「主机式」手感。

## 宿主接入三步

### 1. 注册运行环境

```rust
padnav::init(padnav::PadNavConfig {
    // 绑定文件存储根目录（其下 keys/）；None = 不落盘（测试）
    data_dir: Some(dirs::data_dir().unwrap().join("myapp")),
    // 日志出口，签名 (level, msg)
    log: |level, msg| eprintln!("[{level}] {msg}"),
    // 可选：平台电量缓存（gilrs 在 macOS 把电量一律报 Unknown）
    battery: None,
    // 主机 id → 按钮表（默认按键 preset 的数据源）
    console_spec: |id| match id {
        "myconsole" => Some(padnav::ConsoleSpec {
            id,
            buttons: &[("a", "A 键"), ("b", "B 键"), ("start", "Start")],
        }),
        _ => None,
    },
    // 动作绑定捕获命中（「按任意键绑动作」）：写回宿主的动作表。
    // 动作表是宿主数据、且无 ROM 时也要能捕获，所以走 config 钩子
    // 而不是 PadSink。
    capture_action: |action, device, control| { /* 写动作表 */ },
});
```

必须在任何绑定读写 / 服务启动之前调用。所有字段都有安全兜底（不落盘 /
eprintln / gilrs 自带电量 / 无 preset），漏了不会 panic。

### 2. 实现 `PadSink` 并注册

```rust
struct MySink(/* 你的游戏状态 */);

impl padnav::PadSink for MySink {
    fn game_present(&self) -> bool { /* 已加载或加载失败 */ }
    fn paused(&self) -> bool { /* ... */ }
    fn pause_for_menu(&self) { /* mode/Home 键：呼出暂停菜单 */ }
    fn actions_for(&self, device: Option<&str>, control: &str) -> Vec<String> {
        /* 该控件命中的动作热键；非空时服务不再喂游戏按键 */
    }
    fn run_actions(&self, actions: &[String]) { /* 暂停/静音/截图… */ }
    fn capture_binding(&self, player, button, control, turbo) { /* 写映射 */ }
    fn apply_control(&self, control, pressed, assigned) { /* 应用到绑定 */ }
    fn apply_stick(&self, x, y, assigned, held_dirs) { /* 摇杆：直通或折算十字键 */ }
    fn invert(&self) -> padnav::AxisInvert { /* 轴反转（调试显示镜像） */ }
    fn sync_device_profile(&self, device) -> bool { /* 换 pad 重载映射 */ }
}

// 游戏启动时注册；关闭后 Weak 自动失效
padnav::service::set_target(std::sync::Arc::new(my_sink));
```

服务侧已内置的策略（宿主不用操心）：动作热键优先于游戏按键、绑定捕获
在一切反应之前消费、mode 键呼出/继续暂停菜单、暂停或 UI 弹层打开时导航
控件吞键不漏进游戏。

### 3. UI 每帧轮询 nav 事件

```rust
// 8ms 级别的帧循环里：
let live = padnav::service().live();
let held = padnav::held_nav(&live, deadzone);          // 本帧按住的语义集合
let ctx = /* 当前界面 token（u64），界面切换即换值 */;
for nav in driver.poll(&held, ctx) {
    match nav {
        "confirm" => {/* 确认 */} "back" => {/* 返回 */}
        "up" | "down" | "left" | "right" => {/* 光标移动 */}
        "menu" => {/* 呼出菜单 */} /* shoulder-*/"left"|"right"、page-*… */
        _ => {}
    }
}
```

`ctx` 变化时驱动器自动重建边沿基线——呼出菜单时手指还按在 Home 键上、
绑定确认后手指还在确认键上，都不会被误判成新的导航输入。

### 4. 文本输入：数字和英文（PadKeyboard）

需要用纯手柄填文本框（房间密码、服务器地址、搜索词……）时，挂一块
虚拟键盘：

```rust
use padnav::{PadKeyboard, PadTextEvent};

let mut kb = PadKeyboard::new();
// 每帧把 PadNavDriver poll 出的 nav 事件原样喂进来：
for nav in driver.poll(&held, ctx) {
    if let Some(ev) = kb.handle_nav(nav) {
        match ev {
            PadTextEvent::Char(c) => buffer.push(c),
            PadTextEvent::Backspace => { buffer.pop(); }
            PadTextEvent::Submit => {/* 写回目标输入框，关键盘 */}
            PadTextEvent::Cancel => {/* 丢弃草稿，关键盘 */}
        }
    }
}
```

- 三页循环 `ABC → abc → 123`（123 页含常用密码符号 `- / : ; ( ) $ & @ " . , ? ! ' + = * # %`），
  L1/R1 肩键或网格上的「切换」键翻页；
- `back`（B）固定为退格——主机惯例；提交 / 取消是网格上的显式键；
- 键盘只出事件不存文本：输入缓冲区归宿主（草稿在 `Submit` 时写回
  目标输入框）；
- **渲染端必须高亮 `kb.cursor()` 所在格**（见「接入约定」），并显示
  当前草稿——用户得知道自己敲了什么。

参考实现：anyemu 联机大厅（crates/anyemu/src/ui/game_lobby.rs）——
手柄光标落在密码 / 令牌 / 搜索框上按 A（confirm）即弹出键盘。

UI 侧的光标状态用 [`padnav::NavList`]（渲染期按视觉顺序登记命令，
confirm 按光标执行，与鼠标点击同一条路径）和 [`padnav::nav_step`] /
[`padnav::cycle_index`] 组织，环绕与「破坏性末项不做默认焦点」的规则
只写一遍。参考实现：anyemu `src/ui/pad_nav.rs`。

## nav 语义词汇表

| 控件（gilrs 标准布局） | 语义 |
|---|---|
| `south` / `east` / `north` | `confirm`（确认）/ `back`（返回）/ `info`（详情）——**位置语义**，Switch/PS/Xbox 布局的印字差异由宿主提示文案层处理 |
| `dpad-*`、左摇杆（死区外） | `up` / `down` / `left` / `right` |
| `start`、`mode` | `menu`（呼出菜单；游戏进行中由服务当 power 键处理） |
| `lt` / `rt` | `shoulder-left` / `shoulder-right`（tab / 栏目 / 筛选环绕切换） |
| `lt2` / `rt2` | `page-left` / `page-right`（翻页） |

## 存储布局

```
<data_dir>/keys/
  ├── gamepad-devices.json              # 按设备档案：轴反转/连发速率/死区/控件改名
  ├── <console>-gamepad.json            # 默认映射
  └── <console>-gamepad-usb-xxxx:xxxx.json   # 每台手柄的映射（usb-VID:PID / uuid）
```

键位全局唯一、一控件驱动一键、连发独立行——不变式由 `bindings::BindingTable`
保证（含单元测试）。

## 测试

```sh
cargo test -p padnav
```

anyemu 是参考宿主：`EmuSink` 实现（`crates/anyemu/src/gamepad.rs`）、
UI 分发与键盘共用导航入口（`crates/anyemu/src/ui/pad_nav.rs` +
`ui/input.rs`）。
