//! padnav-gpui：padnav 的 GPUI 组件层——手柄测试台。
//!
//! padnav 只算不画（框架无关）；这里放它配套的 GPUI 组件。配色与字体全部取自
//! `gpui-theme` 的 token，换主题 / 深浅 / 硬边主题自动跟随。
//!
//! 三层，各取所需：
//!
//! - [`mockup`]：手柄 mockup [`PadMockup`]。Xbox / PlayStation / Switch 各画各的
//!   外形，只吃纯数据（[`PadState`]），不认识手柄服务。
//! - [`Afterglow`]：手柄快照（[`padnav::PadLive`]）→ [`PadState`] 的换算，带
//!   松开后的点亮余晖。
//! - `bench`：测试台面板 [`bench::render`]——状态行 / 设备明细 / 舞台 / 摇杆
//!   读数 / 标准按键表 / 扩展键重命名，读 `PadLive` 直接出图；会改宿主状态的
//!   点击（测试模式开关、重命名的打开 / 保存 / 取消）经 [`bench::BenchHooks`]
//!   回给宿主。状态行 [`BenchStatus`] 可以单独拿出来用。
//!
//! ```ignore
//! use padnav_gpui::{Afterglow, BenchFocus, BenchHooks, BenchProps, Layout, bench};
//!
//! // 宿主持有，建一次。
//! let mut glow = Afterglow::default();
//! // 每帧（测试台可见时）：
//! let live = padnav::service().live();
//! glow.track(&live);
//! let panel = bench::render(
//!     &live,
//!     &glow,
//!     BenchProps {
//!         layout: Layout::parse("xbox"),
//!         target: String::new(),
//!         testing: false,
//!         focus: BenchFocus::default(),
//!         shapes: Vec::new(),
//!         rename: None,
//!     },
//!     BenchHooks {
//!         toggle: Box::new(cx.listener(|this, _ev, _window, cx| { /* 进出测试模式 */ })),
//!         rename: Box::new(cx.listener(|this, control: &String, _window, cx| { /* 打开编辑器 */ })),
//!         save: Box::new(cx.listener(|this, _ev, _window, cx| { /* 写回名字 */ })),
//!         cancel: Box::new(cx.listener(|this, _ev, _window, cx| { /* 关编辑器 */ })),
//!     },
//! );
//! ```
//!
//! **测试模式**（手柄按键只点亮测试台、不操作界面）的进出归宿主：进入后宿主
//! 停止分发手柄导航并调 `padnav::set_bench_capture(true)`，每帧用
//! [`bench_exit_requested`] 查退出组合（L1 + R1），退出时两者复原。参考宿主：
//! anyemu（`crates/anyemu/src/ui/pad_debug.rs`）。
//!
//! 手柄导航（把测试台登记成页面的最后一站、光标高亮）同样归宿主，做法见
//! padnav 的 README「接入约定」。

mod afterglow;
pub mod bench;
pub mod mockup;

pub use afterglow::Afterglow;
pub use bench::{
    BenchFocus, BenchHooks, BenchProps, BenchStatus, OnClick, OnRename, RenameEdit,
    bench_exit_requested,
};
pub use mockup::{Layout, PadMockup, PadState};
