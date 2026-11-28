//! PadMap：按（主机, 手柄）持久化的按键映射文件——加载、旧格式迁移、重绑与预设。

use super::*;

/// One gamepad control bound to a button on a controller port.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PadBinding {
    /// Control id from `PAD_BUTTONS`.
    pub pad_button: String,
    /// Controller port index (0-based).
    pub player: usize,
    /// Button id from `ConsoleInfo.buttons`.
    pub button: String,
    /// Autofire: while the control is held, the button pulses instead of
    /// staying down (`#[serde(default)]` keeps old config files loading).
    #[serde(default)]
    pub turbo: bool,
}

impl BindingRow for PadBinding {
    fn source(&self) -> &str {
        &self.pad_button
    }
    fn player(&self) -> usize {
        self.player
    }
    fn button(&self) -> &str {
        &self.button
    }
    fn turbo(&self) -> bool {
        self.turbo
    }
    fn set_source(&mut self, source: &str) {
        self.pad_button = source.into();
    }
    fn set_target(&mut self, player: usize, button: &str, turbo: bool) {
        self.player = player;
        self.button = button.into();
        self.turbo = turbo;
    }
}

impl PadMap {
    /// Load the mapping file for (console, device). Missing files seed from
    /// the legacy per-console file's matching layer (one-time migration),
    /// then fall back to the standard preset.
    pub fn load(console: &'static str, device: Option<&str>) -> Self {
        let defaults_bindings = (config().console_spec)(console)
            .map(|spec| preset_bindings(&spec, "standard"))
            .unwrap_or_default();
        let path = storage_path(console, device);
        let mut config = path
            .and_then(|p| bindings::read_json::<PadConfig>(&p))
            .unwrap_or_default();

        if config.bindings.rows.is_empty() {
            // Legacy migration: the old per-console file carried a shared ""
            // layer plus per-device layers. Seed from our layer first, then
            // the shared one, then the legacy top level.
            if let Some(bytes) = storage_path(console, None).and_then(|p| std::fs::read(p).ok())
                && let Ok(legacy) = serde_json::from_slice::<LegacyPadFile>(&bytes)
            {
                let key = device.unwrap_or("");
                let seed = legacy
                    .devices
                    .get(key)
                    .map(|p| p.bindings.clone())
                    .filter(|b| !b.is_empty())
                    .or_else(|| {
                        legacy
                            .devices
                            .get("")
                            .map(|p| p.bindings.clone())
                            .filter(|b| !b.is_empty())
                    })
                    .or_else(|| (!legacy.bindings.is_empty()).then(|| legacy.bindings.clone()));
                if let Some(b) = seed {
                    config.bindings.rows = b;
                }
            }
        }
        if config.bindings.rows.is_empty() {
            config.bindings = defaults_bindings;
        }
        let map = Self {
            config,
            console_id: console,
            device: device.map(str::to_string),
        };
        // Persist immediately so migrated/seeded state is on disk in the new
        // per-(console, device) format.
        map.save();
        map
    }

    /// The hardware key this map is bound to.
    pub fn device(&self) -> Option<&str> {
        self.device.as_deref()
    }

    /// Assemble a map from an in-memory config without touching disk
    /// (host/test assembly; [`PadMap::load`] is the persisted path).
    pub fn from_config(console: &'static str, device: Option<&str>, config: PadConfig) -> Self {
        Self {
            config,
            console_id: console,
            device: device.map(str::to_string),
        }
    }

    /// All console buttons triggered by `pad_button`, across players:
    /// `(player, button, turbo)`.
    pub fn buttons_for(&self, pad_button: &str) -> Vec<(usize, String, bool)> {
        self.config.bindings.buttons_for(pad_button)
    }

    /// The pad control currently bound to a (normal) console button, if any.
    pub fn pad_for(&self, player: usize, button: &str) -> Option<String> {
        self.config
            .bindings
            .source_for(player, button, false)
            .map(str::to_string)
    }

    /// 全量绑定行（UI 展示自定义绑定用）。
    pub fn bindings(&self) -> &[PadBinding] {
        &self.config.bindings.rows
    }

    /// The pad control bound to a button's turbo variant, if any.
    pub fn turbo_pad_for(&self, player: usize, button: &str) -> Option<String> {
        self.config
            .bindings
            .source_for(player, button, true)
            .map(str::to_string)
    }

    /// Bind `pad_button` to (player, button). Turbo bindings are separate
    /// from normal ones; within each kind, one control drives one button and
    /// one button has one control (globally, across players).
    pub fn rebind(&mut self, player: usize, button: &str, pad_button: &str, turbo: bool) {
        self.config
            .bindings
            .rebind(player, button, pad_button, turbo);
        self.save();
    }

    /// Remove the (normal or turbo) binding of a button.
    pub fn unbind(&mut self, player: usize, button: &str, turbo: bool) {
        self.config.bindings.unbind(player, button, turbo);
        self.save();
    }

    pub fn stick_as_dpad(&self) -> bool {
        self.config.stick_as_dpad
    }

    pub fn set_stick_as_dpad(&mut self, on: bool) {
        self.config.stick_as_dpad = on;
        self.save();
    }

    /// Stick axis inversion for this pad (device store).
    pub fn invert(&self) -> AxisInvert {
        device_invert(self.device.as_deref())
    }

    /// Autofire rate in effect (Hz).
    pub fn turbo_rate(&self) -> f32 {
        device_turbo_rate(self.device.as_deref())
    }

    /// Left-stick deadzone in effect.
    pub fn deadzone(&self) -> f32 {
        device_deadzone(self.device.as_deref())
    }

    /// Custom display label for a control, if renamed (device store).
    pub fn label_for(&self, control: &str) -> Option<String> {
        device_label(self.device.as_deref(), control)
    }

    /// Replace the player-1 bindings with a built-in preset and persist.
    /// Player-2 bindings are kept.
    pub fn apply_preset(&mut self, preset: &str) {
        let Some(spec) = (config().console_spec)(self.console_id) else {
            return;
        };
        self.config.bindings.rows.retain(|b| b.player != 0);
        self.config
            .bindings
            .rows
            .extend(preset_bindings(&spec, preset).rows);
        self.save();
    }

    /// Restore the standard preset and default stick behaviour, persist.
    pub fn reset_defaults(&mut self) {
        let Some(spec) = (config().console_spec)(self.console_id) else {
            return;
        };
        self.config = PadConfig {
            bindings: preset_bindings(&spec, "standard"),
            stick_as_dpad: true,
        };
        self.save();
    }

    /// Write this map's OWN file — exclusive ownership, nothing to merge.
    pub fn save(&self) {
        let Some(path) = storage_path(self.console_id, self.device.as_deref()) else {
            return;
        };
        bindings::write_json(&path, &self.config, "手柄设置");
    }
}

/// Per-(console, pad) mapping file: identified by the console id and the
/// pad's hardware key (usb-VID:PID / uuid) — one file owns one identity, so
/// saves never collide and nothing can overwrite another pad's mappings.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PadConfig {
    #[serde(default)]
    pub bindings: BindingTable<PadBinding>,
    /// Drive the console d-pad from the left stick (with a deadzone).
    #[serde(default = "default_true")]
    pub stick_as_dpad: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone)]
pub struct PadMap {
    config: PadConfig,
    console_id: &'static str,
    /// Hardware key this file belongs to (`None` = the console's default
    /// file, used when no pad is assigned).
    device: Option<String>,
}

/// Legacy on-disk format (per-console file with per-device layers); read
/// once for migration into per-(console, device) files.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct LegacyPadFile {
    #[serde(default)]
    bindings: Vec<PadBinding>,
    #[serde(default)]
    devices: BTreeMap<String, LegacyProfile>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct LegacyProfile {
    #[serde(default)]
    bindings: Vec<PadBinding>,
}

/// Face-button assignment per preset: console button → physical position.
fn face_map(preset: &str) -> [(&'static str, &'static str); 4] {
    match preset {
        // Printed-label mapping for Xbox-layout pads (Xbox A = 下键).
        "xbox" => [("a", "south"), ("b", "east"), ("x", "west"), ("y", "north")],
        // Position mapping: right/bottom/left/top, like the SNES layout.
        _ => [("a", "east"), ("b", "south"), ("x", "north"), ("y", "west")],
    }
}

/// Default P1 bindings for a console under a preset. Only player 0 — extra
/// pads can be bound to player 2 from the settings UI. Public: hosts reuse
/// it to build their own binding tables.
pub fn preset_bindings(info: &ConsoleSpec, preset: &str) -> BindingTable<PadBinding> {
    let face = face_map(preset);
    BindingTable {
        rows: info
            .buttons
            .iter()
            .filter_map(|(id, _)| {
                let pad_button = match *id {
                    // PICO-8：O = 主按键（南/下键），X = 次按键（东/右键）；
                    // 两个预设都是位置语义，south/east 通用。
                    // Pause 手柄侧用 Start（对齐 pico-ios 的虚拟手柄 Start）
                    "o" if info.id == "pico8" => "south",
                    "x" if info.id == "pico8" => "east",
                    // ferrole：A = 南位主键（core 的 input descriptors 即
                    // JOYPAD_B 报 "A (primary)"），X/Y 分居西/北——两个预设
                    // 同表，A/B 是 ferrole 自己的印字语义而非 Xbox/Nintendo。
                    "a" if info.id == "ferrole" => "south",
                    "b" if info.id == "ferrole" => "east",
                    "x" if info.id == "ferrole" => "west",
                    "y" if info.id == "ferrole" => "north",
                    "pause" => "start",
                    // Flash：摇杆是虚拟鼠标，点击位（south）给左键；Z/X
                    // 分居东/西（动作键），空格北位，C 在左扳机。
                    "lclick" if info.id == "flash" => "south",
                    "rclick" if info.id == "flash" => "rt",
                    // NDS/3DS：摇杆驱动触摸光标，R2 扳机 = 光标处触摸点击
                    //（面键/肩键已是游戏按键，L2/R2 保留给 ZL/ZR/吹麦）。
                    "tclick" if info.id == "nds" || info.id == "3ds" => "rt2",
                    "z" if info.id == "flash" => "east",
                    "x" if info.id == "flash" => "west",
                    "space" if info.id == "flash" => "north",
                    "enter" if info.id == "flash" => "start",
                    "shift" if info.id == "flash" => "select",
                    "c" if info.id == "flash" => "lt",
                    "a" | "b" | "x" | "y" => face.iter().find(|(b, _)| b == id)?.1,
                    "l" => "lt",
                    "r" => "rt",
                    "select" => "select",
                    "start" => "start",
                    "up" => "dpad-up",
                    "down" => "dpad-down",
                    "left" => "dpad-left",
                    "right" => "dpad-right",
                    _ => return None,
                };
                Some(PadBinding {
                    pad_button: pad_button.into(),
                    player: 0,
                    button: (*id).into(),
                    turbo: false,
                })
            })
            .collect(),
    }
}

fn storage_path(console_id: &str, device: Option<&str>) -> Option<PathBuf> {
    let file = match device {
        Some(key) => format!("{console_id}-gamepad-{key}.json"),
        None => format!("{console_id}-gamepad.json"),
    };
    bindings::keys_dir_path(&file)
}
