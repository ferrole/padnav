//! Shared logic for input binding maps (keyboard / gamepad [`crate::service::PadMap`])
//! and for the JSON settings files under `<data_dir>/keys/`.
//!
//! Every binding map is a flat set of rows with the same shape — one physical
//! source (a keyboard key or a pad control) bound to one console button on one
//! controller port, with an optional turbo flag — and enforces the same
//! invariants: within one turbo class, one source drives exactly one button
//! and one button has exactly one source (globally, across players).

use std::path::Path;

use serde::{Deserialize, Serialize, de::DeserializeOwned};

/// A row of any binding table. Implementors are the serde record types that
/// define the on-disk field names (`key` for keyboard rows, `pad_button` for
/// pad rows).
pub trait BindingRow: Default {
    /// The physical source id: keyboard key name or pad control id.
    fn source(&self) -> &str;
    /// Controller port index (0-based).
    fn player(&self) -> usize;
    /// Button id from `ConsoleInfo.buttons`.
    fn button(&self) -> &str;
    /// Autofire variant of the binding.
    fn turbo(&self) -> bool;
    fn set_source(&mut self, source: &str);
    /// Fill everything except the source (used by preset/default builders).
    fn set_target(&mut self, player: usize, button: &str, turbo: bool);
}

/// The shared binding-table logic. Serializes as a plain JSON array of rows,
/// matching the historical per-map file formats exactly.
#[derive(Debug, Clone, Default)]
pub struct BindingTable<R> {
    pub rows: Vec<R>,
}

impl<R: BindingRow> BindingTable<R> {
    /// All buttons triggered by `source`, across all players:
    /// `(player, button, turbo)`.
    pub fn buttons_for(&self, source: &str) -> Vec<(usize, String, bool)> {
        self.rows
            .iter()
            .filter(|row| row.source() == source)
            .map(|row| (row.player(), row.button().to_string(), row.turbo()))
            .collect()
    }

    /// The source bound to a button in the given turbo class, if any.
    pub fn source_for(&self, player: usize, button: &str, turbo: bool) -> Option<&str> {
        self.rows
            .iter()
            .find(|row| row.player() == player && row.button() == button && row.turbo() == turbo)
            .map(|row| row.source())
    }

    /// Bind `source` to `(player, button)` in the given turbo class. Rebinding
    /// moves the source: the old binding of this button and the old binding of
    /// this source (in the same class) are both removed first.
    pub fn rebind(&mut self, player: usize, button: &str, source: &str, turbo: bool) {
        self.rows.retain(|row| {
            !(row.turbo() == turbo && row.player() == player && row.button() == button)
        });
        self.rows
            .retain(|row| !(row.turbo() == turbo && row.source() == source));
        self.push_new(player, button, source, turbo);
    }

    /// Remove the (normal or turbo) binding of a button.
    pub fn unbind(&mut self, player: usize, button: &str, turbo: bool) {
        self.rows.retain(|row| {
            !(row.turbo() == turbo && row.player() == player && row.button() == button)
        });
    }

    /// Add one row (used by preset/default builders).
    pub fn push_new(&mut self, player: usize, button: &str, source: &str, turbo: bool) {
        let mut row = R::default();
        row.set_target(player, button, turbo);
        row.set_source(source);
        self.rows.push(row);
    }
}

impl<R: Serialize> Serialize for BindingTable<R> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.rows.serialize(serializer)
    }
}

impl<'de, R: Deserialize<'de>> Deserialize<'de> for BindingTable<R> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self {
            rows: Vec::deserialize(deserializer)?,
        })
    }
}

/// Path under the configured data dir: `<data_dir>/keys/<name>`.
/// `None` = 宿主未配置存储目录（绑定不落盘）。
pub fn keys_dir_path(name: &str) -> Option<std::path::PathBuf> {
    crate::config()
        .data_dir
        .as_ref()
        .map(|dir| dir.join("keys").join(name))
}

/// Read a JSON settings file; `None` on any error (missing file, bad JSON —
/// callers then fall back to defaults).
pub fn read_json<T: DeserializeOwned>(path: &Path) -> Option<T> {
    let bytes = std::fs::read(path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// Write a JSON settings file prettily, creating parent dirs; failures are
/// logged to stderr with a short label (these writes are best-effort).
pub fn write_json<T: Serialize>(path: &Path, value: &T, what: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).ok();
    }
    match serde_json::to_vec_pretty(value) {
        Ok(bytes) => {
            if let Err(e) = std::fs::write(path, bytes) {
                eprintln!("保存{what}失败: {e}");
            }
        }
        Err(e) => eprintln!("序列化{what}失败: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
    struct TestRow {
        key: String,
        player: usize,
        button: String,
        #[serde(default)]
        turbo: bool,
    }

    impl BindingRow for TestRow {
        fn source(&self) -> &str {
            &self.key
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
            self.key = source.into();
        }
        fn set_target(&mut self, player: usize, button: &str, turbo: bool) {
            self.player = player;
            self.button = button.into();
            self.turbo = turbo;
        }
    }

    type Table = BindingTable<TestRow>;

    fn table(rows: &[(&str, usize, &str, bool)]) -> Table {
        let mut t = Table::default();
        for (key, player, button, turbo) in rows {
            t.push_new(*player, button, key, *turbo);
        }
        t
    }

    #[test]
    fn rebind_moves_both_button_and_source() {
        let mut t = table(&[("x", 0, "a", false), ("z", 0, "b", false)]);
        // Rebind x to b: a loses its binding, b moves to x.
        t.rebind(0, "b", "x", false);
        assert_eq!(t.source_for(0, "b", false), Some("x"));
        assert_eq!(t.source_for(0, "a", false), None);
        assert_eq!(t.buttons_for("x"), vec![(0, "b".to_string(), false)]);
        assert!(t.buttons_for("z").is_empty());
    }

    #[test]
    fn turbo_classes_are_independent() {
        let mut t = table(&[("x", 0, "a", false)]);
        t.rebind(0, "a", "c", true);
        assert_eq!(t.source_for(0, "a", false), Some("x"));
        assert_eq!(t.source_for(0, "a", true), Some("c"));
        t.unbind(0, "a", true);
        assert_eq!(t.source_for(0, "a", true), None);
        assert_eq!(t.source_for(0, "a", false), Some("x"));
    }

    #[test]
    fn serde_round_trips_as_plain_array() {
        let t = table(&[("x", 1, "a", true)]);
        let json = serde_json::to_string(&t).unwrap();
        assert_eq!(
            json,
            r#"[{"key":"x","player":1,"button":"a","turbo":true}]"#
        );
        let back: Table = serde_json::from_str(&json).unwrap();
        assert_eq!(back.rows, t.rows);
    }
}
