//! 手柄测试台的无头渲染测试：Metal 离屏渲染（窗口 `show: false`，不上屏），
//! 每个主题 × 每种外形画一遍（静止 / 按住 / 测试模式 / 滚动到一半），既做像素
//! 断言，也把对照图落到 `target/pad-mockup/` 供人眼复核：每个主题一张静止、
//! 一张按住、一张测试模式（三种外形竖着排），外加一条状态行四种样子的对照条。
//!
//! 要在主线程上建 macOS 平台（字体、Metal），所以是无 harness 的测试目标（自带
//! main），并且只在 `headless-shots` 特性下构建：
//!
//! ```sh
//! cargo test -p padnav-gpui --features headless-shots --test pad_mockup_render
//! ```

use std::{borrow::Cow, io::BufWriter, path::Path, path::PathBuf, sync::Arc};

use gpui_kit::{
    AppContext, Bounds, Context, HeadlessAppContext, InteractiveElement, IntoElement,
    ParentElement, Render, ScrollHandle, StatefulInteractiveElement, Styled, Window, WindowBounds,
    WindowOptions, base::StyledExt, div, open_window, point, px, rgb, size,
};
use image::RgbaImage;
use padnav_gpui::BenchStatus;
use padnav_gpui::mockup::{self, Layout, PadMockup, PadState, WELL};

/// 无头窗口的尺寸（逻辑 px）：舞台完整可见。
const WINDOW: (f32, f32) = (760.0, 620.0);
/// 装不下舞台的矮窗口（真实页面默认就是这种：测试台在首屏以下）。
const WINDOW_SHORT: (f32, f32) = (760.0, 420.0);
/// 页面滚动量（逻辑 px）：长窗口里把舞台顶部（连同机身肩部）滚出视口。
const SCROLL_TOP: f32 = 150.0;
/// 页面滚动量（逻辑 px）：矮窗口里舞台上下两端同时被裁。
const SCROLL_BOTH: f32 = 96.0;
/// 无头窗口的缩放（等同 Retina）：图里一个逻辑 px 占 2×2。
const SCALE: f32 = 2.0;
/// 摇杆死区（与 `pressed` 里的一致）。
const DEADZONE: f32 = 0.4;

// 页面结构（与应用里手柄设置页的测试台同构，逻辑 px）：滚动区里先是一段别的
// 内容（LEAD），再是测试台面板（内边距 PAD，状态行 + 舞台，行距 GAP），下面的
// 内容（TRAIL）把页面撑到可滚动。
const LEAD: f32 = 40.0;
const PAD: f32 = 12.0;
const GAP: f32 = 10.0;
const ROW_GAP: f32 = 8.0;
const TRAIL: f32 = 400.0;

/// 状态行的四种样子。没接手柄（静止 / 按住 / 滚动那几张图用它）；另外三种
/// 接了一只 Xbox 手柄：平常、导航光标落在测试台上、测试模式中。
#[derive(Clone, Copy)]
enum Look {
    Offline,
    Connected,
    Ready,
    Testing,
}

impl Look {
    fn status(self) -> BenchStatus {
        match self {
            Self::Offline => BenchStatus::new(),
            Self::Connected => BenchStatus::new().connected(1).confirm(Some("A")),
            Self::Ready => BenchStatus::new()
                .connected(1)
                .focused(true)
                .confirm(Some("A")),
            Self::Testing => BenchStatus::new()
                .connected(1)
                .testing(true)
                .focused(true)
                .confirm(Some("A"))
                .on_toggle(|_, _, _| {}),
        }
    }
}

/// 状态行对照条每一条的高度（像素）：容得下最高的那种（测试模式横幅）。
const STATUS_STRIP_PX: u32 = 132;
/// mockup 元素该有的尺寸（逻辑 px）：舞台宽度吃满面板内容区，封顶在组件的上限。
const MOCKUP: (f32, f32) = (
    mockup::STAGE_MAX_W,
    mockup::STAGE_MAX_W * mockup::DH / mockup::DW,
);

/// 舞台视图：照搬应用里测试台所在的页面结构。mockup 不是直接摆在窗口里，而是
/// 「滚动区 → 面板 → 舞台」的深处，高度全靠内容撑开。
///
/// 第一版把它直接摆在窗口根上：那里的父容器高度恰好是定的，把一个 aspect_ratio
/// 传反的 bug 完全遮住——无头里一切正常，真应用里组件却量到自己有一千多像素高，
/// 把机身「垂直居中」到了舞台外面。
struct Stage {
    mockup: PadMockup,
    look: Look,
    scroll: ScrollHandle,
}

impl Render for Stage {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let radius = px(10.0);
        let testing = matches!(self.look, Look::Testing);
        let status = self.look.status();
        div().size_full().bg(rgb(gpui_theme::bg())).v_flex().child(
            div()
                .id("bench-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&self.scroll)
                .v_flex()
                .gap(px(ROW_GAP))
                .child(div().h(px(LEAD)))
                .child(
                    div()
                        .v_flex()
                        .gap(px(GAP))
                        .p(px(PAD))
                        .rounded(radius)
                        .border_1()
                        .border_color(rgb(gpui_theme::border()))
                        .bg(rgb(gpui_theme::surface()))
                        .child(status)
                        .child(
                            // 与应用里测试台的舞台同款：测试模式下描一圈强调色。
                            div()
                                .relative()
                                .rounded(radius)
                                .bg(rgb(gpui_theme::sunken()))
                                .flex()
                                .justify_center()
                                .child(self.mockup.clone())
                                .children(testing.then(|| {
                                    div()
                                        .absolute()
                                        .inset_0()
                                        .rounded(radius)
                                        .border_1()
                                        .border_color(rgb(gpui_theme::accent()))
                                })),
                        )
                        .child(div().h(px(TRAIL))),
                ),
        )
    }
}

type Assertion = Result<(), String>;

fn main() {
    let mut cx = HeadlessAppContext::with_platform(
        gpui_kit::platform::current_platform(true).text_system(),
        Arc::new(gpui_kit::assets::AllAssets),
        gpui_kit::platform::current_headless_renderer,
    );
    // 像素字体与参考宿主 anyemu 内嵌的同款（fusion-pixel 12px，OFL，见
    // tests/fixtures/）：印字层靠它。
    cx.update(|app| {
        let font: Vec<u8> = include_bytes_zstd::include_bytes_zstd!(
            "tests/fixtures/fusion-pixel-12px-monospaced-zh_hans.ttf",
            19
        );
        app.text_system()
            .add_fonts(vec![Cow::Owned(font)])
            .expect("注册像素字体");
        gpui_theme::register_font("fusion-pixel-mono", "Fusion Pixel 12px Mono zh-Hans");
    });
    // 窗口只开一次，之后每张图换掉舞台上的组件、滚动量再重画。
    let (window, stage) = open_stage(&mut cx, WINDOW);
    let (short_window, short_stage) = open_stage(&mut cx, WINDOW_SHORT);

    let out = shots_dir();
    std::fs::create_dir_all(&out).expect("建输出目录");
    let mut failures: Vec<String> = Vec::new();
    for theme in gpui_theme::ThemeId::all() {
        gpui_theme::set(theme);
        let bg = gpui_theme::sunken();
        let (mut idle_sheet, mut active_sheet, mut testing_sheet) =
            (Vec::new(), Vec::new(), Vec::new());
        for layout in Layout::ALL {
            let idle = shoot(
                &mut cx,
                window,
                &stage,
                layout,
                PadState::default(),
                Look::Offline,
                0.0,
            );
            let active = shoot(
                &mut cx,
                window,
                &stage,
                layout,
                pressed(),
                Look::Offline,
                0.0,
            );
            let testing = shoot(
                &mut cx,
                window,
                &stage,
                layout,
                pressed(),
                Look::Testing,
                0.0,
            );
            let mut assert = |what: &str, result: Assertion| {
                if let Err(why) = result {
                    failures.push(format!("{} {layout:?} {what}：{why}", theme.as_str()));
                }
            };
            // 舞台位置从静止图里实测，按住图与它同构。
            let at = stage_at(&idle);
            assert("舞台尺寸", stage_is_sized(&at));
            assert("机身左右对称", body_is_symmetric(&at, &idle));
            assert("机身与舞台底色拉得开", body_stands_out(&at, &idle, bg));
            assert(
                "部件都坐在机身上",
                parts_sit_on_body(&at, &idle, layout, bg),
            );
            assert("没有画到舞台外", nothing_escapes_the_stage(&at, &idle));
            assert(
                "面键按下点亮",
                lit_key_lights_up(&at, &idle, &active, layout),
            );
            assert(
                "扳机模拟量填充",
                trigger_fill_reaches_meniscus(&at, &active, layout),
            );
            assert(
                "测试模式横幅高亮",
                testing_banner_lights_up(&idle, &testing),
            );
            // 滚动 / 视口裁切：机身的明暗钉在机身上，不随「看得见的区域」变。
            // 断言不过时把两张原图留下来（PNG，只在失败时写）供人对照。
            for (what, cropped, scroll) in [
                (
                    "滚到顶部被裁时机身不变样",
                    shoot(
                        &mut cx,
                        window,
                        &stage,
                        layout,
                        PadState::default(),
                        Look::Offline,
                        SCROLL_TOP,
                    ),
                    SCROLL_TOP,
                ),
                (
                    "视口装不下时机身不变样",
                    shoot(
                        &mut cx,
                        short_window,
                        &short_stage,
                        layout,
                        PadState::default(),
                        Look::Offline,
                        0.0,
                    ),
                    0.0,
                ),
                (
                    "上下同时被裁时机身不变样",
                    shoot(
                        &mut cx,
                        short_window,
                        &short_stage,
                        layout,
                        PadState::default(),
                        Look::Offline,
                        SCROLL_BOTH,
                    ),
                    SCROLL_BOTH,
                ),
            ] {
                if let Err(why) = body_stays_put(&at, &idle, &cropped, scroll) {
                    let stem = format!("fail-{}-{layout:?}-{what}", theme.as_str());
                    save_png(&out, &format!("{stem}-reference.png"), &idle);
                    save_png(&out, &format!("{stem}-cropped.png"), &cropped);
                    assert(what, Err(why));
                }
            }
            idle_sheet.push(idle);
            active_sheet.push(active);
            testing_sheet.push(testing);
        }
        save(
            &out,
            &format!("{}.jpg", theme.as_str()),
            &stack(&idle_sheet),
        );
        save(
            &out,
            &format!("{}-active.jpg", theme.as_str()),
            &stack(&active_sheet),
        );
        save(
            &out,
            &format!("{}-testing.jpg", theme.as_str()),
            &stack(&testing_sheet),
        );
        // 状态行对照条：四种样子各取面板顶部那一条（只看状态行，下面的 mockup
        // 无关）。
        let strips = [Look::Offline, Look::Connected, Look::Ready, Look::Testing].map(|look| {
            let img = shoot(
                &mut cx,
                window,
                &stage,
                Layout::Xbox,
                PadState::default(),
                look,
                0.0,
            );
            image::imageops::crop_imm(&img, 0, 0, img.width(), STATUS_STRIP_PX).to_image()
        });
        save(
            &out,
            &format!("{}-status.jpg", theme.as_str()),
            &stack(&strips),
        );
    }
    println!("图已落到 {}", out.display());
    for failure in &failures {
        eprintln!("FAIL {failure}");
    }
    if !failures.is_empty() {
        std::process::exit(1);
    }
}

/// 一个「正在玩」的状态：几颗键按住、两颗半亮（余晖中）、右扳机拉了一多半、
/// 左摇杆按下并推向右上、右摇杆推向左下。
fn pressed() -> PadState {
    PadState::default()
        .lit("south", 1.0)
        .lit("north", 0.55)
        .lit("lt", 1.0)
        .lit("select", 1.0)
        .lit("mode", 1.0)
        .lit("dpad-left", 1.0)
        .lit("dpad-up", 0.3)
        .lit("lthumb", 1.0)
        .analog("rt2", 0.62)
        .sticks((0.6, -0.35), (-0.25, 0.7))
}

/// 开一个无头窗口，里面是照搬真实页面结构的舞台。
fn open_stage(
    cx: &mut HeadlessAppContext,
    dims: (f32, f32),
) -> (gpui_kit::AnyWindowHandle, gpui_kit::Entity<Stage>) {
    cx.update(|app| {
        open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: point(px(0.0), px(0.0)),
                    size: size(px(dims.0), px(dims.1)),
                })),
                focus: false,
                show: false,
                ..Default::default()
            },
            app,
            |_, cx| {
                cx.new(|_| Stage {
                    mockup: PadMockup::new(Layout::Xbox, PadState::default()),
                    look: Look::Offline,
                    scroll: ScrollHandle::new(),
                })
            },
        )
    })
    .expect("开无头窗口")
}

/// 离屏渲染一张舞台，页面事先滚动 `scroll` 逻辑 px。
fn shoot(
    cx: &mut HeadlessAppContext,
    window: gpui_kit::AnyWindowHandle,
    stage: &gpui_kit::Entity<Stage>,
    layout: Layout,
    state: PadState,
    look: Look,
    scroll: f32,
) -> RgbaImage {
    let applied = cx
        .update_window(window, |_, window, app| {
            stage.update(app, |stage, cx| {
                stage.mockup = PadMockup::new(layout, state).deadzone(DEADZONE);
                stage.look = look;
                // 滚动偏移是非正数（内容往上走）。
                stage.scroll.set_offset(point(px(0.0), px(-scroll)));
                cx.notify();
            });
            window.draw(app).clear(app);
            stage.read(app).scroll.offset().y
        })
        .expect("绘制");
    assert_eq!(
        applied,
        px(-scroll),
        "页面没有滚动到 {scroll}px（内容不够高，或者滚动没生效）"
    );
    cx.capture_screenshot(window).expect("离屏渲染")
}

fn shots_dir() -> PathBuf {
    std::env::var_os("PADNAV_SHOTS_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/pad-mockup")
        })
}

/// JPEG：渐变里有抖动噪声，PNG 一张就要 3MB。
fn save(dir: &Path, name: &str, img: &RgbaImage) {
    let file = BufWriter::new(std::fs::File::create(dir.join(name)).expect("建图片文件"));
    let rgb = image::DynamicImage::ImageRgba8(img.clone()).to_rgb8();
    rgb.write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(file, 92))
        .expect("写 JPEG");
}

fn save_png(dir: &Path, name: &str, img: &RgbaImage) {
    img.save(dir.join(name)).expect("写 PNG");
}

/// 几张同宽的图竖着拼成一张对照图。
fn stack(rows: &[RgbaImage]) -> RgbaImage {
    let width = rows[0].width();
    let mut out = RgbaImage::new(width, rows.iter().map(|row| row.height()).sum());
    let mut top = 0;
    for row in rows {
        image::imageops::overlay(&mut out, row, 0, top);
        top += row.height() as i64;
    }
    out
}

/// 舞台在图里的位置（像素）：舞台顶边起的那些行。舞台在窗口里水平居中，顶边取
/// 窗口中线上第一颗舞台底色像素——从图里实测，不靠手算页面布局。
struct StageAt {
    top: u32,
    height: u32,
}

fn stage_at(img: &RgbaImage) -> StageAt {
    let height = img.height();
    let x = img.width() / 2;
    let column = |y: u32| at_px(img, x, y);
    let near = |a: [u8; 3], b: [u8; 3], tolerance: i32| distance(a, b) <= tolerance;
    let (sunken, surface) = (rgb_of(gpui_theme::sunken()), rgb_of(gpui_theme::surface()));
    // 舞台顶边 = 窗口中线上「上一行还是面板底色、这一行是舞台底色」的那一行。
    // 页面底色（磷光这类主题）与舞台底色只差一两个色阶，单看颜色分不出来。
    let is_stage = |y: u32| near(column(y), sunken, 1);
    let top = (1..height)
        .find(|&y| is_stage(y) && near(column(y - 1), surface, 3))
        .expect("窗口中线上找得到舞台");
    let bottom = (top..height)
        .rev()
        .find(|&y| is_stage(y))
        .expect("舞台有底边")
        + 1;
    StageAt {
        top,
        height: bottom - top,
    }
}

/// 设计坐标 → 图里的像素。mockup 在窗口里水平居中，竖直方向与舞台等高。
fn at(stage: &StageAt, img: &RgbaImage, q: (f32, f32)) -> [u8; 3] {
    let (k, ox, oy) = mockup::fit(MOCKUP.0, MOCKUP.1);
    let left = (img.width() as f32 - MOCKUP.0 * SCALE) / 2.0;
    at_px(
        img,
        (left + (ox + q.0 * k) * SCALE) as u32,
        stage.top + ((oy + q.1 * k) * SCALE) as u32,
    )
}

fn at_px(img: &RgbaImage, x: u32, y: u32) -> [u8; 3] {
    let px = img.get_pixel(x.min(img.width() - 1), y.min(img.height() - 1));
    [px.0[0], px.0[1], px.0[2]]
}

fn rgb_of(hex: u32) -> [u8; 3] {
    [(hex >> 16) as u8, (hex >> 8) as u8, hex as u8]
}

/// 各通道差的最大值。
fn distance(a: [u8; 3], b: [u8; 3]) -> i32 {
    (0..3)
        .map(|i| (a[i] as i32 - b[i] as i32).abs())
        .max()
        .unwrap_or(0)
}

/// 舞台高度 = 组件该有的高度（宽高比对、整个在窗口里）。组件把自己量高了，
/// 机身就会被画到舞台外面去。
fn stage_is_sized(stage: &StageAt) -> Assertion {
    let (want, got) = (MOCKUP.1 * SCALE, stage.height as f32);
    if (got - want).abs() > 2.0 {
        return Err(format!("舞台高 {got}px，应该是 {want}px"));
    }
    Ok(())
}

/// 机身左右对称：翼部和握把里左右镜像的点必须同色（三种外形下都避开部件）。
fn body_is_symmetric(stage: &StageAt, img: &RgbaImage) -> Assertion {
    for (left, right) in [
        ((80.0, 215.0), (560.0, 215.0)),
        ((120.0, 300.0), (520.0, 300.0)),
    ] {
        let (a, b) = (at(stage, img, left), at(stage, img, right));
        if distance(a, b) > 3 {
            return Err(format!("机身左右不对称：{left:?}={a:?} 对 {right:?}={b:?}"));
        }
    }
    Ok(())
}

/// 机身得从舞台底色里立出来（翼部一处与底色的差要够大）。
fn body_stands_out(stage: &StageAt, img: &RgbaImage, bg: u32) -> Assertion {
    let (body, bg) = (at(stage, img, (80.0, 215.0)), rgb_of(bg));
    if distance(body, bg) < 12 {
        return Err(format!("机身 {body:?} 与舞台底色 {bg:?} 几乎分不开"));
    }
    Ok(())
}

/// 部件都坐在机身上：每颗按键、每个摇杆井的四周，紧挨着外侧那一圈必须是机身色，
/// 不能还是舞台底色（部件挪出了轮廓就会在这里被抓住）。
fn parts_sit_on_body(stage: &StageAt, img: &RgbaImage, layout: Layout, bg: u32) -> Assertion {
    let model = layout.model();
    let (body, bg) = (at(stage, img, (80.0, 215.0)), rgb_of(bg));
    let ring = |c: (f32, f32), reach: f32| {
        [(0.0, -reach), (0.0, reach), (-reach, 0.0), (reach, 0.0)]
            .map(|(dx, dy)| (c.0 + dx, c.1 + dy))
    };
    let outside = model
        .keys
        .iter()
        .flat_map(|key| ring(key.c, key.r + 5.0))
        .chain(model.sticks.into_iter().flat_map(|c| ring(c, WELL + 4.0)));
    for q in outside {
        let got = at(stage, img, q);
        // 紧挨着的那一圈可能是机身、邻件的落影或描边，都会比机身暗一些；只要求它
        // 明显离开了底色（伸出轮廓的部件在这里透出的就是底色本身）。
        if distance(got, bg) * 3 < distance(body, bg) {
            return Err(format!(
                "部件外侧 {q:?} 是 {got:?}，几乎是舞台底色 {bg:?}，这个部件伸出了机身"
            ));
        }
    }
    Ok(())
}

/// 机身与投影都得收在舞台里：舞台上下紧挨着的那两道面板空隙必须还是面板底色。
fn nothing_escapes_the_stage(stage: &StageAt, img: &RgbaImage) -> Assertion {
    let want = rgb_of(gpui_theme::surface());
    let gaps = [
        stage.top as f32 - GAP * SCALE / 2.0,
        (stage.top + stage.height) as f32 + GAP * SCALE / 2.0,
    ]
    .into_iter()
    .flat_map(|y| (2..img.width() - 2).step_by(3).map(move |x| (x, y as u32)));
    match gaps
        .map(|(x, y)| (x, y, at_px(img, x, y)))
        .find(|(_, _, got)| distance(*got, want) > 3)
    {
        Some((x, y, got)) => Err(format!("舞台外的面板空隙 ({x}, {y}) 被画上了 {got:?}")),
        None => Ok(()),
    }
}

/// 页面滚动、视口变矮之后，看得见的那部分画面必须和舞台完整可见时一样：真实页面
/// 默认就是滚着看测试台的，裁剪（滚动区、窗口底边）不该让任何东西挪位、消失或
/// 变色。拿舞台完整可见的那张图当基准，和另一张图里还看得见的那一段按 8×8 小块
/// 比平均色。
///
/// 两个已知的天花板：渲染器给渐变加了逐像素抖动（±2 级），滚动后噪声相位就变了，
/// 所以不能逐点比，块均值里噪声最多约 0.9 级；渐变错位一类的细微问题如果只改变了
/// 机身边缘几像素宽的斜面，块均值同样看不出来——这条断言抓的是「明显走样」。
fn body_stays_put(
    stage: &StageAt,
    reference: &RgbaImage,
    cropped: &RgbaImage,
    scroll: f32,
) -> Assertion {
    const BLOCK: u32 = 8;
    // 小块必须整块落在图里（调用方保证），两张图比的就是同样大的区域。
    fn mean(img: &RgbaImage, x: u32, y: u32) -> [f32; 3] {
        let mut sum = [0u32; 3];
        for row in 0..BLOCK {
            for col in 0..BLOCK {
                for (i, channel) in img
                    .get_pixel(x + col, y + row)
                    .0
                    .into_iter()
                    .take(3)
                    .enumerate()
                {
                    sum[i] += u32::from(channel);
                }
            }
        }
        sum.map(|total| total as f32 / (BLOCK * BLOCK) as f32)
    }
    let shift = (scroll * SCALE).round() as u32;
    let left = (cropped.width() as f32 - MOCKUP.0 * SCALE) / 2.0;
    let right = left + MOCKUP.0 * SCALE;
    let top = stage.top.saturating_sub(shift);
    let bottom = (stage.top + stage.height - shift).min(cropped.height());
    // 只比整块：贴着视口边缘的半块在另一张图里没有同样大的对手。
    let (mut blocks, mut off) = (0usize, 0usize);
    let (mut worst, mut worst_at) = (0.0f32, (0u32, 0u32));
    for y in (top..bottom.saturating_sub(BLOCK - 1)).step_by(BLOCK as usize) {
        for x in (left as u32..right as u32 - (BLOCK - 1)).step_by(BLOCK as usize) {
            let (want, got) = (mean(reference, x, y + shift), mean(cropped, x, y));
            let gap = (0..3).map(|i| (want[i] - got[i]).abs()).fold(0.0, f32::max);
            blocks += 1;
            if gap > worst {
                worst = gap;
                worst_at = (x, y);
            }
            if gap > 1.5 {
                off += 1;
            }
        }
    }
    if off * 200 > blocks {
        return Err(format!(
            "滚动了 {scroll}px 后 {off}/{blocks} 个小块的平均色变了（差得最多的一块在 {worst_at:?}，差 {worst:.1} 级）"
        ));
    }
    Ok(())
}

/// 测试模式得一眼看得出：状态行变成横幅、染上强调色。舞台上方原本几乎没有
/// 强调色，数一数测试模式图里「新出现的、接近强调色」的采样点。
fn testing_banner_lights_up(idle: &RgbaImage, testing: &RgbaImage) -> Assertion {
    // 只看静止图舞台顶边以上：测试模式的横幅更高，舞台整体下移，那一带在
    // 两张图里都是「状态行 + 面板空隙」。
    let bottom = stage_at(idle).top.saturating_sub(4);
    let on = rgb_of(gpui_theme::accent());
    let near = |img: &RgbaImage, x, y| distance(at_px(img, x, y), on) < 40;
    let lit = (2..bottom)
        .step_by(2)
        .flat_map(|y| (2..idle.width() - 2).step_by(2).map(move |x| (x, y)))
        .filter(|&(x, y)| near(testing, x, y) && !near(idle, x, y))
        .count();
    if lit < 150 {
        return Err(format!(
            "测试模式的状态行只有 {lit} 个采样点染上强调色，看不出在测试"
        ));
    }
    Ok(())
}

/// 按下的面键要点亮成它的品牌色（Switch 没有品牌色，跟主题强调色）。
fn lit_key_lights_up(
    stage: &StageAt,
    idle: &RgbaImage,
    active: &RgbaImage,
    layout: Layout,
) -> Assertion {
    let model = layout.model();
    let south = model
        .keys
        .iter()
        .find(|k| k.id == "south")
        .expect("有南位面键");
    let face = (south.c.0 + south.r * 0.55, south.c.1);
    let want = rgb_of(south.color.unwrap_or(gpui_theme::accent()));
    let (before, after) = (at(stage, idle, face), at(stage, active, face));
    if distance(before, after) < 12 {
        return Err(format!("面键按下后没变化：{face:?} 前后都是 {before:?}"));
    }
    if distance(after, want) > 28 {
        return Err(format!(
            "面键按下后 {face:?} 是 {after:?}，离品牌色 {want:?} 太远"
        ));
    }
    Ok(())
}

/// 扳机的模拟量填充：液面以下点亮、以上还是底色。
fn trigger_fill_reaches_meniscus(stage: &StageAt, active: &RgbaImage, layout: Layout) -> Assertion {
    let trigger = layout
        .model()
        .triggers
        .into_iter()
        .find(|b| b.id == "rt2")
        .expect("有右扳机");
    // 扳机只露出顶部 `visible` 那一截，行程 0.62 的液面（设计 px）。取样点避开
    // 中间的印字与两端的圆角。
    let top = trigger.c.1 - trigger.h / 2.0;
    let meniscus = top + trigger.h * trigger.visible * (1.0 - 0.62);
    let on = rgb_of(gpui_theme::accent());
    let x = trigger.c.0 - 16.0;
    let below = at(stage, active, (x, meniscus + 4.0));
    let above = at(stage, active, (x, meniscus - 5.0));
    if distance(below, on) > 28 {
        return Err(format!("扳机液面以下是 {below:?}，没点亮成 {on:?}"));
    }
    if distance(above, on) < 12 {
        return Err(format!("扳机液面以上是 {above:?}，不该点亮"));
    }
    Ok(())
}
