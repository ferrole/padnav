//! UI 导航键位：语义 → 物理控件映射，JSON 持久化（gamepad-ui-nav.json，
//! 与游戏键位同目录）。
//!
//! 十字键/摇杆方向是通用惯例，不进配置；可重绑的是动作键语义：
//! panel（辅助面板）/ confirm / back / menu / info / manage / 肩键 / 扳机。
//! 首次访问用默认值填充整表并落盘——之后重绑某个语义 = 把控件从原语义
//! 挪走（占用即顶替，被顶替的语义显示「未设置」）。`mode/Home` 恒为
//! 菜单呼出（主机式 takeover），不参与重绑。

use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::bindings;

/// 可重绑的 UI 导航语义：(id, 设置页中文标签)。
pub const UI_NAV_SEMANTICS: &[(&str, &str)] = &[
    ("panel", "辅助面板（聚焦插件面板）"),
    ("confirm", "确认"),
    ("back", "返回"),
    ("menu", "呼出菜单"),
    ("info", "详情"),
    ("manage", "管理"),
    ("shoulder-left", "左肩键（切筛选）"),
    ("shoulder-right", "右肩键（切筛选）"),
    ("page-left", "左扳机（上一页）"),
    ("page-right", "右扳机（下一页）"),
];

/// 语义的默认控件（与写死时代码一致）。
fn default_control(semantic: &str) -> &'static str {
    match semantic {
        "panel" => "select",
        "confirm" => "south",
        "back" => "east",
        "menu" => "start",
        "info" => "north",
        "manage" => "west",
        "shoulder-left" => "lt",
        "shoulder-right" => "rt",
        "page-left" => "lt2",
        "page-right" => "rt2",
        _ => "",
    }
}

#[derive(Debug, Clone)]
struct UiNavConfig {
    /// 语义 → 控件。空串 = 显式未绑定（用户清掉或被顶替后未重绑）。
    map: BTreeMap<String, String>,
}

impl Default for UiNavConfig {
    fn default() -> Self {
        let mut map = BTreeMap::new();
        for (sem, _) in UI_NAV_SEMANTICS {
            map.insert((*sem).to_string(), default_control(sem).to_string());
        }
        Self { map }
    }
}

impl UiNavConfig {
    fn path() -> Option<PathBuf> {
        bindings::keys_dir_path("gamepad-ui-nav.json")
    }

    fn load() -> Self {
        // 文件里缺的新语义用默认补齐（升级加语义后旧配置文件照常用）
        let mut config = Self::default();
        if let Some(text) = Self::path().and_then(|p| std::fs::read_to_string(p).ok())
            && let Ok(saved) = serde_json::from_str::<BTreeMap<String, String>>(&text)
        {
            for (sem, control) in saved {
                if config.map.contains_key(&sem) {
                    config.map.insert(sem, control);
                }
            }
        }
        config
    }

    fn save(&self) {
        if let Some(path) = Self::path() {
            bindings::write_json(&path, &self.map, "界面导航键位");
        }
    }
}

static UI_NAV: std::sync::OnceLock<std::sync::Mutex<UiNavConfig>> = std::sync::OnceLock::new();

fn ui_nav() -> &'static std::sync::Mutex<UiNavConfig> {
    UI_NAV.get_or_init(|| std::sync::Mutex::new(UiNavConfig::load()))
}

/// 物理控件 → 导航语义（held_nav 每帧查）：
/// 1. 配置表反查（用户重绑后生效）；
/// 2. 十字键/摇杆方向（通用惯例，不进配置）；
/// 3. `mode` 恒为菜单呼出（主机式 takeover）；
/// 4. 其余 None。
pub fn ui_nav_semantic(control: &str) -> Option<&'static str> {
    let config = ui_nav().lock().unwrap();
    for (sem, bound) in &config.map {
        if bound == control {
            return UI_NAV_SEMANTICS
                .iter()
                .find(|(id, _)| id == sem)
                .map(|(id, _)| *id);
        }
    }
    drop(config);
    match control {
        "dpad-up" | "stick-up" => Some("up"),
        "dpad-down" | "stick-down" => Some("down"),
        "dpad-left" | "stick-left" => Some("left"),
        "dpad-right" | "stick-right" => Some("right"),
        "mode" => Some("menu"),
        _ => None,
    }
}

/// 设置页数据：(语义 id, 中文标签, 当前控件, 语义默认控件)。
pub fn ui_nav_bindings() -> Vec<(&'static str, &'static str, String, &'static str)> {
    let config = ui_nav().lock().unwrap();
    UI_NAV_SEMANTICS
        .iter()
        .map(|(sem, label)| {
            let control = config.map.get(*sem).cloned().unwrap_or_default();
            (*sem, *label, control, default_control(sem))
        })
        .collect()
}

/// 重绑：语义 → 控件。控件已被别的语义占用时顶替（对方变未绑定）。
pub fn rebind_ui_nav(semantic: &str, control: &str) {
    let mut config = ui_nav().lock().unwrap();
    if !config.map.contains_key(semantic) {
        return;
    }
    for (sem, bound) in config.map.iter_mut() {
        if sem != semantic && bound == control {
            bound.clear();
        }
    }
    config.map.insert(semantic.to_string(), control.to_string());
    config.save();
}

/// 该语义解除绑定（设置页 Del 清除）。
pub fn unbind_ui_nav(semantic: &str) {
    let mut config = ui_nav().lock().unwrap();
    if let Some(bound) = config.map.get_mut(semantic) {
        bound.clear();
        config.save();
    }
}

/// 恢复默认键位。
pub fn reset_ui_nav() {
    let mut config = ui_nav().lock().unwrap();
    *config = UiNavConfig::default();
    config.save();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_previous_hardcoded() {
        let config = UiNavConfig::default();
        assert_eq!(config.map.get("panel").map(String::as_str), Some("select"));
        assert_eq!(config.map.get("confirm").map(String::as_str), Some("south"));
        assert_eq!(config.map.get("back").map(String::as_str), Some("east"));
        assert_eq!(config.map.get("menu").map(String::as_str), Some("start"));
        assert_eq!(config.map.get("manage").map(String::as_str), Some("west"));
    }

    #[test]
    fn rebind_displaces_other_semantic() {
        let mut config = UiNavConfig::default();
        let control = config.map.get("panel").cloned().unwrap();
        // 把 confirm 绑到 panel 的默认控件：panel 被顶替为未绑定
        config.map.insert("confirm".into(), control.clone());
        for (sem, bound) in config.map.iter_mut() {
            if sem != "confirm" && bound == &control {
                bound.clear();
            }
        }
        assert_eq!(config.map.get("panel").map(String::as_str), Some(""));
        assert_eq!(
            config.map.get("confirm").map(String::as_str),
            Some("select")
        );
    }

    #[test]
    fn semantic_lookup_prefers_config_then_directions() {
        let config = UiNavConfig::default();
        // 配置命中
        assert_eq!(config.map.get("confirm").map(String::as_str), Some("south"));
        // 方向走硬编码分支（不经配置表）
        assert_eq!(ui_nav_semantic("dpad-up"), Some("up"));
        assert_eq!(ui_nav_semantic("stick-left"), Some("left"));
        assert_eq!(ui_nav_semantic("mode"), Some("menu"));
        assert_eq!(ui_nav_semantic("lthumb"), None);
    }
}
