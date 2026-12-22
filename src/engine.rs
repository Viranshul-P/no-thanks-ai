//! Reads, changes and restores settings. Every old value is saved before it is changed.

use crate::apps::{App, Setting, Switch};
use jsonc_parser::cst::{CstInputValue, CstObject, CstRootNode};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{fs, io, path::Path};
use winreg::{enums::*, RegKey, RegValue, HKCU, HKLM};

pub type Res<T> = Result<T, String>;

const BACKUP: &str = "SOFTWARE\\NoThanksAI\\Backup";
/// Windows starts everything listed here when this user signs in.
const SIGN_IN: &str = "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const REMINDER: &str = "NoThanksAI";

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
    Json(Value),
}

impl Engine {
    pub fn state(&self, app: &App, sw: &Switch) -> Res<State> {
        let mut off = true;
        for s in &sw.set {
            off &= self.is_set(s.registry.as_deref(), s.file.as_deref(), &s.name, &s.value)?;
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
                let mut old = self.read_old(s)?;
                old.first_new_key = self.made_by_us(sw, s.registry.as_deref(), old.first_new_key)?;
                saved.push(old);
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
            if self.is_set(s.registry.as_deref(), s.file.as_deref(), &s.name, &s.new)? {
                self.restore(&s)?;
            }
            if let (Some(reg), Some(first)) = (&s.registry, &s.first_new_key) {
                self.remove_empty_keys(reg, first)?;
            }
        }
        self.save(app, sw, None)
    }

    fn is_set(&self, registry: Option<&str>, file: Option<&str>, name: &str, want: &Value) -> Res<bool> {
        if let Some(reg) = registry {
            let (root, path) = self.locate(reg);
            let Some(key) = found(root.open_subkey(path), reg)? else { return Ok(false) };
            return Ok(match want {
                Value::String(s) => key.get_value::<String, _>(name).is_ok_and(|v| v == *s),
                _ => key.get_value::<u32, _>(name).is_ok_and(|v| Some(v as u64) == want.as_u64()),
            });
        }
        Ok(read_json(file.unwrap_or_default())?.1.and_then(|o| json_get(&o, name)).as_ref() == Some(want))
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
        } else if let Some(v) = read_json(s.file.as_deref().unwrap_or_default())?.1.and_then(|o| json_get(&o, &s.name))
        {
            saved.old = Old::Json(v);
        }
        Ok(saved)
    }

    /// The topmost key above `registry` that this app created, also for another switch. Whichever is undone last
    /// must remove it.
    fn made_by_us(&self, sw: &Switch, registry: Option<&str>, own: Option<String>) -> Res<Option<String>> {
        let reg = self.backup_key(sw);
        let (root, path) = self.locate(&reg);
        let (Some(target), Some(key)) = (registry, found(root.open_subkey(path), &reg)?) else { return Ok(own) };
        let mut top = own;
        for name in key.enum_values().flatten().map(|(name, _)| name) {
            let text: String = key.get_value(&name).map_err(|e| why(&reg, e))?;
            let saved: Vec<Saved> = serde_json::from_str(&text).unwrap_or_default();
            for k in saved.into_iter().filter_map(|s| s.first_new_key) {
                if format!("{target}\\").starts_with(&format!("{k}\\"))
                    && top.as_ref().is_none_or(|t| k.len() < t.len())
                {
                    top = Some(k);
                }
            }
        }
        Ok(top)
    }

    fn write(&self, s: &Setting) -> Res<()> {
        let Some(reg) = &s.registry else {
            return write_json(s.file.as_deref().unwrap_or_default(), &s.name, Some(&s.value));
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
            let old = if let Old::Json(v) = &s.old { Some(v) } else { None };
            return write_json(s.file.as_deref().unwrap_or_default(), &s.name, old);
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

    pub fn reminder(&self) -> Res<bool> {
        let (root, path) = self.locate(SIGN_IN);
        let Some(key) = found(root.open_subkey(path), SIGN_IN)? else { return Ok(false) };
        Ok(found(key.get_raw_value(REMINDER), SIGN_IN)?.is_some())
    }

    /// Checks at every sign-in whether something came back on. `program` is this app's own path.
    pub fn set_reminder(&self, on: bool, program: &str) -> Res<()> {
        let (root, path) = self.locate(SIGN_IN);
        let (key, _) = root.create_subkey(path).map_err(|e| why(SIGN_IN, e))?;
        if on {
            key.set_value(REMINDER, &format!("\"{program}\" --check")).map_err(|e| why(SIGN_IN, e))
        } else {
            found(key.delete_value(REMINDER), SIGN_IN).map(|_| ())
        }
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

/// Settings files may hold comments, so they are edited in place instead of rewritten.
fn read_json(file: &str) -> Res<(CstRootNode, Option<CstObject>)> {
    let path = expand(file).ok_or_else(|| format!("{file}: unknown folder"))?;
    let text = found(fs::read_to_string(&path), &path)?.unwrap_or_default();
    let root =
        CstRootNode::parse(&text, &Default::default()).map_err(|e| format!("{path} has a mistake in it: {e}"))?;
    let object = root.object_value();
    if object.is_none() && root.value().is_some() {
        return Err(format!("{path} is not a settings file"));
    }
    Ok((root, object))
}

fn json_get(o: &CstObject, name: &str) -> Option<Value> {
    o.get(name)?.value()?.to_serde_value()
}

fn write_json(file: &str, name: &str, value: Option<&Value>) -> Res<()> {
    let (root, _) = read_json(file)?;
    let object = root.object_value_or_set();
    match (object.get(name), value) {
        (Some(p), Some(v)) => p.set_value(input(v)),
        (None, Some(v)) => {
            object.append(name, input(v));
        }
        (Some(p), None) => p.remove(),
        (None, None) => return Ok(()),
    }
    let path = expand(file).ok_or_else(|| format!("{file}: unknown folder"))?;
    // Write beside the real file and swap, so a crash cannot leave half a file.
    let real = fs::canonicalize(&path).unwrap_or_else(|_| Path::new(&path).into());
    let temp = real.with_extension("json.no-thanks-ai");
    fs::create_dir_all(real.parent().unwrap_or(&real)).map_err(|e| why(&path, e))?;
    fs::write(&temp, root.to_string()).and_then(|_| fs::rename(&temp, &real)).map_err(|e| why(&path, e))
}

fn input(v: &Value) -> CstInputValue {
    match v {
        Value::Null => CstInputValue::Null,
        Value::Bool(b) => CstInputValue::Bool(*b),
        Value::Number(n) => CstInputValue::Number(n.to_string()),
        Value::String(s) => CstInputValue::String(s.clone()),
        Value::Array(a) => CstInputValue::Array(a.iter().map(input).collect()),
        Value::Object(o) => CstInputValue::Object(o.iter().map(|(k, v)| (k.clone(), input(v))).collect()),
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
    fn switches_that_share_a_key_leave_no_trace_in_any_order() {
        let mut apps = [KEY, KEY, "HKLM\\SOFTWARE\\Policies\\Maker\\Other"]
            .map(|key| app(json!([{"registry": key, "name": "Chat", "value": 0}])));
        apps[1].switches[0].set[0].name = "Mode".into();
        apps[1].id = "two".into();
        apps[2].id = "three".into();
        for order in [[0, 1, 2], [2, 1, 0], [1, 0, 2], [0, 2, 1]] {
            let b = Box::new(&format!("share-{order:?}"));
            b.make("HKLM\\SOFTWARE\\Policies");
            for a in &apps {
                b.0.turn_off(a, &a.switches[0]).unwrap();
            }
            for a in order.map(|i| &apps[i]) {
                b.0.undo(a, &a.switches[0]).unwrap();
            }
            assert!(b.key("HKLM\\SOFTWARE\\Policies\\Maker").is_err());
            assert!(b.key("HKLM\\SOFTWARE\\Policies").is_ok());
        }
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
    fn reminder_can_be_set_and_removed() {
        let b = Box::new("reminder");
        assert!(!b.0.reminder().unwrap());
        b.0.set_reminder(true, "C:\\My Apps\\no-thanks-ai.exe").unwrap();
        let command: String = b.key(SIGN_IN).unwrap().get_value(REMINDER).unwrap();
        assert_eq!(command, "\"C:\\My Apps\\no-thanks-ai.exe\" --check");
        assert!(b.0.reminder().unwrap());
        b.0.set_reminder(false, "").unwrap();
        b.0.set_reminder(false, "").unwrap();
        assert!(!b.0.reminder().unwrap());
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

    #[test]
    fn a_failed_change_is_rolled_back() {
        let bad = "%NO_SUCH_VARIABLE%\\settings.json";
        let good = std::env::temp_dir().join(format!("no-thanks-ai-roll-{}.json", std::process::id()));
        fs::write(&good, "{}").unwrap();
        let locked = std::env::temp_dir().join(format!("no-thanks-ai-ro-{}.json", std::process::id()));
        fs::write(&locked, "{}").unwrap();
        let mut p = fs::metadata(&locked).unwrap().permissions();
        p.set_readonly(true);
        fs::set_permissions(&locked, p.clone()).unwrap();
        let b = Box::new("roll");
        let a =
            app(json!([{"file": good, "name": "ai", "value": false}, {"file": locked, "name": "ai", "value": false}]));
        let result = b.0.turn_off(&a, &a.switches[0]);
        #[allow(clippy::permissions_set_readonly_false)]
        p.set_readonly(false);
        fs::set_permissions(&locked, p).unwrap();
        assert!(result.is_err());
        assert_eq!(b.0.state(&a, &a.switches[0]).unwrap(), State::On);
        assert_eq!(fs::read_to_string(&good).unwrap().split_whitespace().collect::<String>(), "{}");
        let a = app(json!([{"file": bad, "name": "ai", "value": false}]));
        assert!(b.0.turn_off(&a, &a.switches[0]).is_err());
        for f in [good, locked] {
            let _ = fs::remove_file(f);
        }
    }

    #[test]
    fn settings_file_keeps_comments_and_undo_is_exact() {
        let file = std::env::temp_dir().join(format!("no-thanks-ai-{}.json", std::process::id()));
        let before = "{\n    // my font\n    \"editor.fontSize\": 14,\n    \"list\": [1, 2], // two\n}\n";
        fs::write(&file, before).unwrap();
        let (b, a) = (Box::new("file"), app(json!([{"file": file, "name": "chat.disableAIFeatures", "value": true}])));
        let (e, s) = (&b.0, &a.switches[0]);
        e.turn_off(&a, s).unwrap();
        let after = fs::read_to_string(&file).unwrap();
        assert!(after.contains("// my font") && after.contains("\"chat.disableAIFeatures\": true"), "{after}");
        assert_eq!(e.state(&a, s).unwrap(), State::Off);
        e.undo(&a, s).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), before);

        fs::write(&file, "{ broken").unwrap();
        assert!(e.turn_off(&a, s).is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), "{ broken", "a broken file must not be overwritten");
        let _ = fs::remove_file(file);
    }
}
