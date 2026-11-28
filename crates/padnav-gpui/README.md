# padnav-gpui

[`padnav`](https://github.com/ferrole/padnav/tree/master/crates/padnav) 的 GPUI
组件层——手柄测试台。padnav 只算不画（框架无关），这里放它配套的 GPUI 组件：
配色与字体全部取自 `gpui-theme` 的 token，换主题 / 深浅 / 硬边主题自动跟随。

三层，各取所需：

| 层 | 内容 |
|---|---|
| `mockup` | 手柄 mockup `PadMockup`。Xbox / PlayStation / Switch 各画各的外形，只吃纯数据（`PadState`），不认识手柄服务，也不依赖 padnav |
| `Afterglow` | 手柄快照（`padnav::PadLive`）→ `PadState` 的换算，带松开后的点亮余晖 |
| `bench` | 测试台面板 `bench::render`：状态行 / 设备明细 / 舞台 / 摇杆读数 / 标准按键表 / 扩展键重命名。状态行 `BenchStatus` 可以单独拿出来用 |

## 接入测试台面板

面板不存状态：这一帧要显示的东西由 `BenchProps` 递进来，会改宿主状态的
点击（测试模式开关、重命名的打开 / 保存 / 取消）经 `BenchHooks` 回给宿主。
点亮余晖靠逐帧边沿检测，所以宿主自己持有 `Afterglow`，每帧先喂这一帧的
手柄快照再画。

四个回调的签名与 `Context::listener` 直出的一致，装箱时把事件参数的类型
标出来才推得出事件类型：

```rust,ignore
use gpui_kit::{AnyElement, ClickEvent, Context};
use padnav_gpui::{Afterglow, BenchFocus, BenchHooks, BenchProps, Layout, bench};

/// `glow` 是宿主持有的 `Afterglow`；`focus` 是宿主按自己的导航光标算好的。
fn render_bench(
    glow: &mut Afterglow,
    state: &MyBenchState,
    focus: BenchFocus,
    cx: &mut Context<MyView>,
) -> AnyElement {
    let live = padnav::service().live();
    glow.track(&live);
    bench::render(
        &live,
        glow,
        BenchProps {
            // 用户选的外形；没选就跟随检测到的手柄（认不出的画 Xbox）
            layout: Layout::parse(state.layout_key),
            // 编辑目标：设备硬件 key（"" = 共享默认层）
            target: state.target.clone(),
            testing: state.testing,
            focus,
            // 「手柄外形」选项 chip：宿主按自己的设置项样式建，样式不归这里
            shapes: Vec::new(),
            // 重命名编辑器开着时才给；编辑器的开关和输入框都在宿主
            rename: None,
        },
        BenchHooks {
            toggle: Box::new(cx.listener(|this, _ev: &ClickEvent, _window, cx| {
                this.set_testing(!this.bench.testing, cx);
            })),
            rename: Box::new(cx.listener(|this, control: &String, _window, cx| {
                this.bench.rename_control = Some(control.clone());
                cx.notify();
            })),
            save: Box::new(cx.listener(|this, _ev: &ClickEvent, _window, cx| {
                this.commit_rename(cx);
            })),
            cancel: Box::new(cx.listener(|this, _ev: &ClickEvent, _window, cx| {
                this.bench.rename_control = None;
                cx.notify();
            })),
        },
    )
}
```

## 测试模式

「测试模式」= 手柄按键只点亮测试台、不操作界面。它的进出归宿主，面板只
负责显示横幅和按钮：

1. 进入后宿主停止分发手柄导航，并调 `padnav::set_bench_capture(true)`；
2. 测试期间每帧用 `bench_exit_requested(&live)` 查退出组合——L1 + R1，两颗
   肩键同时按住（测试模式里每颗键都要能单独试，所以退出不能占用任何一颗）；
3. 退出时把上面两样复原。

手柄导航本身也在宿主：把整块测试台登记成页面的最后一站（确认 = 进入
测试模式），光标落点经 `BenchFocus` 告诉面板。焦点高亮的约定见
[`padnav` 的 README](https://github.com/ferrole/padnav/tree/master/crates/padnav/README.md)。

## 只用 mockup

不接手柄服务、只要一只会亮的手柄图（新手引导、按键提示……）时，单拿
`PadMockup` 就够了：

```rust,ignore
use padnav_gpui::mockup::{Layout, PadMockup, PadState};

// 南位键点亮、左扳机行程 0.6、左摇杆推向右上（各 -1..1，上为负）
let state = PadState::default()
    .lit("south", 1.0)
    .analog("lt2", 0.6)
    .sticks((0.6, -0.6), (0.0, 0.0));

// 占满父容器宽度，手柄居中、按可用宽度等比缩放
div().child(PadMockup::new(Layout::Xbox, state).deadzone(0.15));
```

- 外形：`Layout::{Xbox, Ps, Switch}`；`Layout::parse` 认用户设置里存的标识
  （`key()`），也认 `padnav::layout_kind` 的结果，不认识的一律按 Xbox 画。
- 点亮程度是 0..1 的连续量：按住为 1，余晖淡出由调用方算，组件只管按这个
  量插值配色。控件 id 用 padnav 的标准位：`south` / `east` / `west` / `north`、
  `lt` / `rt` / `lt2` / `rt2`、`select` / `start` / `mode`、`lthumb` / `rthumb`、
  `dpad-*`。
- `deadzone` 画在摇杆帽上是一个小环：帽心落在环内 = 读数被当作零。

## 依赖

- `padnav`：手柄快照 `PadLive` 与按钮表；
- `gpui-kit`：GPUI 门面（`gpui_kit::*` 即 GPUI），重命名编辑器用到它的
  `Input` / `Button`；
- [`gpui-theme`](https://github.com/ferrole/gpui-theme)：全部配色与字体的来源。

`padnav` 和 `gpui-theme` 都还没发布到 crates.io，所以 padnav-gpui 现在只能按
path 依赖用，做法见[仓库 README](https://github.com/ferrole/padnav)。

## 测试

```sh
cargo test -p padnav-gpui

# 无头渲染测试：Metal 离屏渲染器把组件画成图并做像素断言，窗口不上屏。
# 对照图落在 target/pad-mockup/（环境变量 PADNAV_SHOTS_DIR 可改）
cargo test -p padnav-gpui --features headless-shots --test pad_mockup_render
```

无头渲染测试由特性 `headless-shots` 门控（它只负责给 GPUI 开 `test-support`，
库代码不引用），按 macOS 写，并且要读 `tests/fixtures/` 里的像素字体——
那个文件不进 crate 包，所以测试只能在源码仓库里跑。

## 许可

MIT OR Apache-2.0，任选其一。
