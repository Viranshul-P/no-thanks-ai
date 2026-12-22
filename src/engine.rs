//! Reads, changes and restores settings. Every old value is saved before it is changed.

use crate::apps::{App, Setting, Switch};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io;
use winreg::{enums::*, RegKey, RegValue, HKCU, HKLM};

pub type Res<T> = Result<T, String>;

const BACKUP: &str = "SOFTWARE\\NoThanksAI\\Backup";

/// Where changes go. A sandbox sends whole-PC settings to a private key of the current user instead.
#[derive(Clone, Default)]
pub struct Engine {
    pub sandbox: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    On,
    /// Turned off by this app, so it can be undone.
    Off,
    /// Already off before this app touched it.
    OffElsewhere,
    /// This app turned it off and something turned it back on.
    CameBack,
}

/// One changed value, as saved for undo.
#[derive(Serialize, Deserialize)]
struct Saved {
    registry: Option<String>,
    file: Option<String>,
    name: String,
    new: Value,
    old: Old,
    /// The topmost registry key that did not exist before.
    first_new_key: Option<String>,
}

#[derive(Serialize, Deserialize)]
enum Old {
    Missing,
    Registry { kind: u32, bytes: Vec<u8> },
}

impl Engine {
    pub fn state(&self, app: &App, sw: &Switch) -> Res<State> {
        let mut off = true;
        for s in &sw.set {
            off &= self.is_set(s.registry.as_deref(), &s.name, &s.value)?;
        }
        Ok(match (off, self.load(app, sw)?.is_some()) {
            (true, true) => State::Off,
            (true, false) => State::OffElsewhere,
            (false, true) => State::CameBack,
            (false, false) => State::On,
        })
    }

    pub fn turn_off(&self, app: &App, sw: &Switch) -> Res<()> {
        if matches!(self.state(app, sw)?, State::Off | State::OffElsewhere) {
            return Ok(());
        }
        // Keep the first saved value: after an update resets a setting, undo must still go back to the original.
        let mut saved = self.load(app, sw)?.unwrap_or_default();
        for s in &sw.set {
            if !saved.iter().any(|o| o.registry == s.registry && o.file == s.file && o.name == s.name) {
                saved.push(self.read_old(s)?);
            }
        }
        self.save(app, sw, Some(&saved))?;
        for s in &sw.set {
            if let Err(e) = self.write(s) {
                self.undo(app, sw)?;
                return Err(e);
            }
        }
        Ok(())
    }

    pub fn undo(&self, app: &App, sw: &Switch) -> Res<()> {
        for s in self.load(app, sw)?.unwrap_or_default() {
            // Leave a value alone when someone else changed it after us.
            if self.is_set(s.registry.as_deref(), &s.name, &s.new)? {
                self.restore(&s)?;
            }
            if let (Some(reg), Some(first)) = (&s.registry, &s.first_new_key) {
                self.remove_empty_keys(reg, first)?;
            }
        }
        self.save(app, sw, None)
    }

    fn is_set(&self, registry: Option<&str>, name: &str, want: &Value) -> Res<bool> {
        if let Some(reg) = registry {
            let (root, path) = self.locate(reg);
            let Some(key) = found(root.open_subkey(path), reg)? else { return Ok(false) };
            return Ok(match want {
                Value::String(s) => key.get_value::<String, _>(name).is_ok_and(|v| v == *s),
                _ => key.get_value::<u32, _>(name).is_ok_and(|v| Some(v as u64) == want.as_u64()),
            });
        }
        Err("Settings files cannot be changed yet".into())
    }

    fn read_old(&self, s: &Setting) -> Res<Saved> {
        let mut saved = Saved {
            registry: s.registry.clone(),
            file: s.file.clone(),
            name: s.name.clone(),
            new: s.value.clone(),
            old: Old::Missing,
            first_new_key: None,
        };
        if let Some(reg) = &s.registry {
            let (root, path) = self.locate(reg);
            match found(root.open_subkey(&path), reg)? {
                Some(key) => {
                    if let Some(v) = found(key.get_raw_value(&s.name), reg)? {
                        saved.old = Old::Registry { kind: v.vtype as u32, bytes: v.bytes.to_vec() };
                    }
                }
                None => {
                    let ends = reg.match_indices('\\').map(|(i, _)| i).skip(1).chain([reg.len()]);
                    for end in ends {
                        let (root, path) = self.locate(&reg[..end]);
                        if found(root.open_subkey(path), reg)?.is_none() {
                            saved.first_new_key = Some(reg[..end].into());
                            break;
                        }
                    }
                }
            }
        }
        Ok(saved)
    }

    fn write(&self, s: &Setting) -> Res<()> {
        let Some(reg) = &s.registry else {
            return Err("Settings files cannot be changed yet".into());
        };
        let (root, path) = self.locate(reg);
        let (key, _) = root.create_subkey(path).map_err(|e| why(reg, e))?;
        match &s.value {
            Value::String(v) => key.set_value(&s.name, v),
            v => key.set_value(&s.name, &(v.as_u64().unwrap_or_default() as u32)),
        }
        .map_err(|e| why(reg, e))
    }

    fn restore(&self, s: &Saved) -> Res<()> {
        let Some(reg) = &s.registry else {
            return Err("Settings files cannot be changed yet".into());
        };
        let (root, path) = self.locate(reg);
        let key = root.open_subkey_with_flags(path, KEY_READ | KEY_WRITE).map_err(|e| why(reg, e))?;
        match &s.old {
            Old::Registry { kind, bytes } => {
                let vtype = kind_of(*kind).ok_or_else(|| format!("{reg}: unknown value type {kind}"))?;
                key.set_raw_value(&s.name, &RegValue { bytes: bytes.into(), vtype })
            }
            _ => key.delete_value(&s.name),
        }
        .map_err(|e| why(reg, e))
    }

    fn remove_empty_keys(&self, reg: &str, first: &str) -> Res<()> {
        let mut path = reg;
        while path.len() >= first.len() {
            let (root, sub) = self.locate(path);
            if let Some(key) = found(root.open_subkey(&sub), path)? {
                let info = key.query_info().map_err(|e| why(path, e))?;
                if info.sub_keys > 0 || info.values > 0 {
                    break;
                }
                root.delete_subkey(&sub).map_err(|e| why(path, e))?;
            }
            path = &path[..path.rfind('\\').unwrap_or(0)];
        }
        Ok(())
    }

    /// Splits `HKLM\...` or `HKCU\...`, redirected when in a sandbox.
    fn locate(&self, reg: &str) -> (&'static RegKey, String) {
        let (hive, path) = reg.split_once('\\').unwrap_or((reg, ""));
        match (&self.sandbox, hive) {
            (Some(s), _) => (HKCU, format!("{s}\\{reg}")),
            (None, "HKLM") => (HKLM, path.into()),
            (None, _) => (HKCU, path.into()),
        }
    }

    /// Whole-PC backups live where only administrators can write, so nothing else can alter what undo restores.
    fn backup_key(&self, sw: &Switch) -> String {
        format!("{}\\{BACKUP}", if sw.needs_admin() { "HKLM" } else { "HKCU" })
    }

    fn load(&self, app: &App, sw: &Switch) -> Res<Option<Vec<Saved>>> {
        let reg = self.backup_key(sw);
        let (root, path) = self.locate(&reg);
        let Some(key) = found(root.open_subkey(path), &reg)? else { return Ok(None) };
        let Some(text) = found(key.get_value::<String, _>(format!("{}/{}", app.id, sw.id)), &reg)? else {
            return Ok(None);
        };
        serde_json::from_str(&text)
            .map(Some)
            .map_err(|e| format!("The saved settings for {} are damaged: {e}", app.name))
    }

    fn save(&self, app: &App, sw: &Switch, saved: Option<&[Saved]>) -> Res<()> {
        let reg = self.backup_key(sw);
        let (root, path) = self.locate(&reg);
        let name = format!("{}/{}", app.id, sw.id);
        match saved {
            Some(s) => {
                let text = serde_json::to_string(s).map_err(|e| e.to_string())?;
                let (key, _) = root.create_subkey(path).map_err(|e| why(&reg, e))?;
                key.set_value(name, &text).map_err(|e| why(&reg, e))
            }
            None => {
                let Some(key) = found(root.open_subkey_with_flags(path, KEY_READ | KEY_WRITE), &reg)? else {
                    return Ok(());
                };
                found(key.delete_value(name), &reg).map(|_| ())
            }
        }
    }
}

fn why(what: &str, e: io::Error) -> String {
    format!("{what}: {e}")
}

/// "Not found" is an answer, not an error.
fn found<T>(r: io::Result<T>, what: &str) -> Res<Option<T>> {
    match r {
        Ok(v) => Ok(Some(v)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(why(what, e)),
    }
}

fn kind_of(n: u32) -> Option<RegType> {
    [
        REG_NONE,
        REG_SZ,
        REG_EXPAND_SZ,
        REG_BINARY,
        REG_DWORD,
        REG_DWORD_BIG_ENDIAN,
        REG_LINK,
        REG_MULTI_SZ,
        REG_RESOURCE_LIST,
        REG_FULL_RESOURCE_DESCRIPTOR,
        REG_RESOURCE_REQUIREMENTS_LIST,
        REG_QWORD,
    ]
    .into_iter()
    .nth(n as usize)
}

/// Replaces a leading `%NAME%` with that environment variable.
pub fn expand(path: &str) -> Option<String> {
    match path.strip_prefix('%').and_then(|p| p.split_once('%')) {
        Some((var, rest)) => Some(std::env::var(var).ok()? + rest),
        None => Some(path.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A private registry area that is removed afterwards. Real settings are never touched.
    struct Box(Engine);
    impl Box {
        fn new(name: &str) -> Self {
            let path = format!("Software\\NoThanksAI-Test\\{name}-{}", std::process::id());
            let _ = HKCU.delete_subkey_all(&path);
            Box(Engine { sandbox: Some(path) })
        }
        fn key(&self, reg: &str) -> io::Result<RegKey> {
            HKCU.open_subkey_with_flags(format!("{}\\{reg}", self.0.sandbox.as_ref().unwrap()), KEY_ALL_ACCESS)
        }
        fn make(&self, reg: &str) -> RegKey {
            HKCU.create_subkey(format!("{}\\{reg}", self.0.sandbox.as_ref().unwrap())).unwrap().0
        }
    }
    impl Drop for Box {
        fn drop(&mut self) {
            let _ = HKCU.delete_subkey_all(self.0.sandbox.as_ref().unwrap());
        }
    }

    fn app(set: Value) -> App {
        serde_json::from_value(
            json!({"name": "Test", "about": "", "found_by": ["windows"], "source": "", "checked": "",
            "switches": [{"id": "ai", "name": "AI", "set": set}]}),
        )
        .unwrap()
    }

    const KEY: &str = "HKLM\\SOFTWARE\\Policies\\Maker\\App\\AI";

    #[test]
    fn off_then_undo_leaves_no_trace() {
        let (b, a) = (
            Box::new("clean"),
            app(
                json!([{"registry": KEY, "name": "Chat", "value": 0}, {"registry": KEY, "name": "Mode", "value": "blocked"}]),
            ),
        );
        let (e, s) = (&b.0, &a.switches[0]);
        b.make("HKLM\\SOFTWARE\\Policies");
        assert_eq!(e.state(&a, s).unwrap(), State::On);
        e.turn_off(&a, s).unwrap();
        assert_eq!(e.state(&a, s).unwrap(), State::Off);
        e.undo(&a, s).unwrap();
        assert_eq!(e.state(&a, s).unwrap(), State::On);
        assert!(b.key("HKLM\\SOFTWARE\\Policies\\Maker").is_err(), "empty keys must be removed");
        assert!(b.key("HKLM\\SOFTWARE\\Policies").is_ok(), "keys that existed before must stay");
    }

    #[test]
    fn undo_restores_the_original_even_after_an_update_reset_it() {
        let (b, a) = (Box::new("reset"), app(json!([{"registry": KEY, "name": "Chat", "value": 0}])));
        let (e, s) = (&b.0, &a.switches[0]);
        let key = b.make(KEY);
        key.set_value("Chat", &7u32).unwrap();
        key.set_value("Other", &"keep").unwrap();
        e.turn_off(&a, s).unwrap();
        key.set_value("Chat", &1u32).unwrap();
        assert_eq!(e.state(&a, s).unwrap(), State::CameBack);
        e.turn_off(&a, s).unwrap();
        e.undo(&a, s).unwrap();
        assert_eq!(key.get_value::<u32, _>("Chat").unwrap(), 7);
        assert_eq!(key.get_value::<String, _>("Other").unwrap(), "keep");
    }

    #[test]
    fn undo_keeps_a_value_someone_else_changed() {
        let (b, a) = (Box::new("other"), app(json!([{"registry": KEY, "name": "Chat", "value": 0}])));
        let (e, s) = (&b.0, &a.switches[0]);
        e.turn_off(&a, s).unwrap();
        b.key(KEY).unwrap().set_value("Chat", &5u32).unwrap();
        e.undo(&a, s).unwrap();
        assert_eq!(b.key(KEY).unwrap().get_value::<u32, _>("Chat").unwrap(), 5);
    }

    #[test]
    fn already_off_is_left_alone() {
        let (b, a) = (Box::new("already"), app(json!([{"registry": KEY, "name": "Chat", "value": 0}])));
        let (e, s) = (&b.0, &a.switches[0]);
        b.make(KEY).set_value("Chat", &0u32).unwrap();
        e.turn_off(&a, s).unwrap();
        e.undo(&a, s).unwrap();
        assert_eq!(e.state(&a, s).unwrap(), State::OffElsewhere);
    }
}
