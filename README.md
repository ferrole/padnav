# padnav

手柄（主机式）UI 导航与输入映射：应用进程全程用手柄就能操作，不碰键盘也能
完成全部 UI 流程。最初长在模拟器前端 anyemu 里，2026 年 11 月拆成独立项目。

| crate | 内容 |
|---|---|
| [`padnav`](crates/padnav/README.md) | 核心服务：手柄输入服务、绑定表、UI 导航原语、手柄虚拟键盘。**只算不画**，不依赖任何 UI 框架 |
| [`padnav-gpui`](crates/padnav-gpui/README.md) | 配套的 GPUI 组件：手柄测试台（mockup / 状态行 / 面板） |

## 它解决什么

客厅里的大屏应用——模拟器前端、媒体中心……——用户手里只有一只手柄。
padnav 把「手柄 → 界面」这条链上每个应用都要重写一遍的部分收拢起来：

- **输入服务**（`service`）：gilrs 手柄服务。Xbox / PlayStation / Switch 三种
  布局归一到标准位（`south` / `east` / `lt` …），边沿检测、按键捕获
  （「按任意键…」）、动作热键分发，以及 mode / Home 键呼出暂停菜单的接管策略。
- **绑定表**（`bindings`）：键盘 / 手柄共用，一控件 ↔ 一按键，连发（turbo）
  独立成行，键位全局唯一，JSON 持久化。
- **导航**（`nav` / `driver`）：光标步进、环绕、渲染期命令表等原语，键盘、
  手柄、鼠标三方共用一套光标数学；轮询驱动器把每帧的手柄快照翻译成导航
  事件（长按重复、界面切换时重建边沿基线）。
- **手柄虚拟键盘**（`text`）：ABC / abc / 123 三页，纯手柄也能填密码、地址、
  搜索词。

`padnav-gpui` 在这之上提供手柄测试台：按下即点亮的手柄 mockup、状态行、
摇杆读数和按键表，用来确认「手柄接上了、每颗键都认得」。

## 接入约定：焦点高亮

**padnav 只提供光标，不渲染 UI。** 光标可落位的元素，宿主必须画出可见的
焦点高亮（描边 / 反色 / 焦点环）——没有可见焦点，手柄用户无从知道「确认」
会落在哪里。宿主接入的三步（注册运行环境 → 实现 `PadSink` → 每帧轮询导航
事件）和参考实现见 [`padnav` 的 README](crates/padnav/README.md)。

## 怎么用

三个 crate 都发布在 crates.io 上：

```toml
[dependencies]
padnav = "0.1"          # 核心（框架无关）
padnav-gpui = "0.1"     # GPUI 组件：手柄测试台
```

只用核心的话，依赖只有 `gilrs` / `serde` / `serde_json`。`padnav-gpui` 的配色
与字体取自 [`gpui-theme`](https://github.com/ferrole/gpui-theme)，会作为它的
依赖一起带进来；要自己取主题 token 时再直接依赖 `gpui-theme = "0.1"`。

要用未发布的修订版：核心可以按 git 依赖
（`padnav = { git = "https://github.com/ferrole/padnav" }`）；`padnav-gpui` 在
仓库里对 `padnav`、`gpui-theme` 用的是 path + version（`gpui-theme` 指向与
本仓库并排的 checkout），所以只能 clone 下来按 path 用：

```sh
git clone git@github.com:ferrole/gpui-theme.git
git clone git@github.com:ferrole/padnav.git
```

```
工作目录/
├── gpui-theme/        # 必须与 padnav 并排
└── padnav/
    └── crates/padnav-gpui/
```

```toml
[dependencies]
padnav-gpui = { path = "../padnav/crates/padnav-gpui" }
```

## 开发

```sh
cargo test -p padnav            # 核心的单测
cargo test -p padnav-gpui       # 组件的单测
cargo clippy --workspace --all-targets

# 无头渲染测试：Metal 离屏渲染器把手柄 mockup 画成图并做像素断言，窗口不上屏。
# 对照图落在 target/pad-mockup/（环境变量 PADNAV_SHOTS_DIR 可改）
cargo test -p padnav-gpui --features headless-shots --test pad_mockup_render
```

无头渲染测试按 macOS 写（字体、Metal 平台要在主线程上建），并且要读
`crates/padnav-gpui/tests/fixtures/` 里的像素字体——那个文件不进 crate 包，
所以测试只能在源码仓库里跑。

## 最低 Rust 版本

三个 crate 的 `rust-version` 统一是 **1.98**。`padnav` 和 `gpui-theme` 自己用
更老的编译器也能编，取这么高是因为 `padnav-gpui` 依赖的 GPUI 那一组
（gpui-kit / gpui-pre）不声明最低版本、每周发版；1.98 是实测 `padnav-gpui`
能编过的最低版本（1.97 不行）。升级 gpui-kit 之后要重测：

```sh
cargo +1.98.0 check -p padnav-gpui --all-targets
```

## 许可

MIT OR Apache-2.0，任选其一：[LICENSE-MIT](LICENSE-MIT)、[LICENSE-APACHE](LICENSE-APACHE)。
