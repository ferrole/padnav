//! press 全路径集成测试：HUB 归零 + mock sink，覆盖捕获消费、
//! 接管吞键、mode 呼出、倒带按住的端到端行为。全局进程级状态，
//! 用例用 TEST_LOCK 串行（同 gpui-theme 的测试约定）。

use super::*;
use std::sync::Mutex;

static TEST_LOCK: Mutex<()> = Mutex::new(());

/// 记录 sink 被调用的动作序列（"方法:参数…"），断言落点行为。
struct MockSink {
    log: Mutex<Vec<String>>,
    actions: Vec<String>,
    paused: std::sync::atomic::AtomicBool,
    game_present: bool,
}

impl MockSink {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            log: Mutex::new(Vec::new()),
            actions: Vec::new(),
            paused: std::sync::atomic::AtomicBool::new(false),
            game_present: true,
        })
    }

    fn with_actions(actions: &[&str]) -> Arc<Self> {
        Arc::new(Self {
            log: Mutex::new(Vec::new()),
            actions: actions.iter().map(|s| s.to_string()).collect(),
            paused: std::sync::atomic::AtomicBool::new(false),
            game_present: true,
        })
    }

    fn called(&self, prefix: &str) -> bool {
        self.log
            .lock()
            .unwrap()
            .iter()
            .any(|l| l.starts_with(prefix))
    }
}

impl PadSink for MockSink {
    fn game_present(&self) -> bool {
        self.game_present
    }
    fn paused(&self) -> bool {
        self.paused.load(std::sync::atomic::Ordering::Relaxed)
    }
    fn pause_for_menu(&self) {
        self.log.lock().unwrap().push("pause_for_menu".into());
    }
    fn run_actions(&self, actions: &[String]) {
        self.log
            .lock()
            .unwrap()
            .push(format!("run_actions:{actions:?}"));
    }
    fn actions_for(&self, _device: Option<&str>, _control: &str) -> Vec<String> {
        self.actions.clone()
    }
    fn capture_binding(&self, player: usize, button: &str, control: &str, turbo: bool) {
        self.log.lock().unwrap().push(format!(
            "capture_binding:{player}:{button}:{control}:{turbo}"
        ));
    }
    fn apply_control(&self, control: &str, pressed: bool, assigned: &[usize]) {
        self.log
            .lock()
            .unwrap()
            .push(format!("apply_control:{control}:{pressed}:{assigned:?}"));
    }
    fn apply_stick(&self, x: f32, y: f32, _assigned: &[usize], _held: &mut [bool; 4]) {
        self.log
            .lock()
            .unwrap()
            .push(format!("apply_stick:{x}:{y}"));
    }
    fn invert(&self) -> AxisInvert {
        AxisInvert::default()
    }
    fn sync_device_profile(&self, _device: Option<&str>) -> bool {
        false
    }
    fn set_hold_action(&self, action: &str, pressed: bool) {
        self.log
            .lock()
            .unwrap()
            .push(format!("set_hold:{action}:{pressed}"));
    }
}

/// 捕获命中：按键写进目标映射、捕获清空（UI 的 pending 检测依赖）。
#[test]
fn capture_binding_consumed_on_press() {
    let _g = TEST_LOCK.lock().unwrap();
    reset_hub();
    let sink = MockSink::new();
    set_target(Arc::clone(&sink) as Arc<dyn PadSink>);
    begin_capture(PadCapture::Button {
        player: 0,
        button: "south".into(),
        turbo: true,
    });
    press("north", true, &[0], "dev");
    assert!(
        sink.called("capture_binding:0:south:north:true"),
        "捕获应写进目标按钮"
    );
    assert!(!sink.called("apply_control"), "捕获期间不得落到游戏键");
    assert_eq!(pending_capture(), None, "捕获消费后必须清空");
}

/// 无落点（未进游戏）捕获照样消费——「无 ROM 也能改键」的契约。
#[test]
fn capture_consumed_without_target() {
    let _g = TEST_LOCK.lock().unwrap();
    reset_hub();
    begin_capture(PadCapture::Button {
        player: 1,
        button: "east".into(),
        turbo: false,
    });
    press("west", true, &[1], "dev");
    assert_eq!(pending_capture(), None);
}

/// UI 接管（modal 打开）：导航控件吞掉，不落游戏。
#[test]
fn takeover_swallows_nav_press() {
    let _g = TEST_LOCK.lock().unwrap();
    reset_hub();
    let sink = MockSink::new();
    set_target(Arc::clone(&sink) as Arc<dyn PadSink>);
    set_ui_takeover(true);
    press("dpad-down", true, &[0], "dev");
    assert!(!sink.called("apply_control"), "接管期间导航键不得落游戏");
}

/// mode 键：游戏进行中按下呼出暂停菜单，不落游戏键。
#[test]
fn mode_key_opens_pause_menu() {
    let _g = TEST_LOCK.lock().unwrap();
    reset_hub();
    let sink = MockSink::new();
    set_target(Arc::clone(&sink) as Arc<dyn PadSink>);
    press("mode", true, &[0], "dev");
    assert!(sink.called("pause_for_menu"));
    assert!(!sink.called("apply_control"));
}

/// 测试台测试模式：按键只给测试台看——连平时「压倒一切」的按住型动作
/// 都不触发，按下与松开都不落任何落点。
#[test]
fn bench_capture_blocks_everything() {
    let _g = TEST_LOCK.lock().unwrap();
    reset_hub();
    let sink = MockSink::with_actions(&["rewind"]);
    set_target(Arc::clone(&sink) as Arc<dyn PadSink>);
    set_bench_capture(true);
    press("lb", true, &[0], "dev");
    press("lthumb", true, &[0], "dev");
    press("mode", true, &[0], "dev");
    press("lb", false, &[0], "dev");
    assert!(!sink.called("set_hold"), "测试模式不得启动按住型动作");
    assert!(!sink.called("run_actions"));
    assert!(!sink.called("apply_control"));
    assert!(!sink.called("pause_for_menu"));
    // 关掉后恢复常态：同一颗键照常启动倒带。
    set_bench_capture(false);
    press("lb", true, &[0], "dev");
    assert!(sink.called("set_hold:rewind:true"));
}

/// 倒带：按下开始、松开结束，两端都消费（不落游戏键、不进
/// run_actions 开关语义）。
#[test]
fn rewind_hold_consumes_press_and_release() {
    let _g = TEST_LOCK.lock().unwrap();
    reset_hub();
    let sink = MockSink::with_actions(&["rewind"]);
    set_target(Arc::clone(&sink) as Arc<dyn PadSink>);
    press("lb", true, &[0], "dev");
    press("lb", false, &[0], "dev");
    assert!(sink.called("set_hold:rewind:true"));
    assert!(sink.called("set_hold:rewind:false"));
    assert!(!sink.called("apply_control"));
    assert!(!sink.called("run_actions"));
}
