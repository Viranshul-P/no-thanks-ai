//! Finds which apps are on this PC and what state their AI is in.

use crate::{
    apps::App,
    engine::{expand, Engine, State},
};
use serde::Serialize;
use std::path::Path;
use winreg::{HKCU, HKLM};

#[derive(Serialize)]
pub struct AppView<'a> {
    id: &'a str,
    name: &'a str,
    about: &'a str,
    web: bool,
    switches: Vec<SwitchView<'a>>,
    steps: &'a [String],
    limits: Option<&'a str>,
    then: Option<&'a str>,
    checked: &'a str,
}

#[derive(Serialize)]
struct SwitchView<'a> {
    id: String,
    name: &'a str,
    state: Option<State>,
    error: Option<String>,
    home_warning: bool,
    deletes: Option<&'a str>,
}

pub fn scan<'a>(engine: &Engine, apps: &'a [App]) -> Vec<AppView<'a>> {
    let packages = store_packages();
    let home = is_home();
    apps.iter()
        .filter(|a| a.found_by.iter().any(|f| is_found(f, &packages)))
        .map(|a| AppView {
            id: &a.id,
            name: &a.name,
            about: &a.about,
            web: a.found_by.iter().any(|f| f == "web"),
            switches: a
                .switches
                .iter()
                .map(|s| {
                    let state = engine.state(a, s);
                    SwitchView {
                        id: format!("{}/{}", a.id, s.id),
                        name: &s.name,
                        home_warning: home && s.not_on_home,
                        deletes: s.deletes.as_deref(),
                        error: state.as_ref().err().cloned(),
                        state: state.ok(),
                    }
                })
                .collect(),
            steps: &a.steps,
            limits: a.limits.as_deref(),
            then: a.then.as_deref(),
            checked: &a.checked,
        })
        .collect()
}

fn is_found(rule: &str, packages: &[String]) -> bool {
    match rule.split_once(':') {
        Some(("file", path)) => expand(path).is_some_and(|p| Path::new(&p).exists()),
        Some(("package", name)) => {
            packages.iter().any(|p| p.split('_').next().is_some_and(|n| n.eq_ignore_ascii_case(name)))
        }
        _ => true, // "windows" and "web"
    }
}

/// Full names of the Microsoft Store apps this user has, such as `Microsoft.Paint_11.2_x64__8wekyb3d8bbwe`.
fn store_packages() -> Vec<String> {
    HKCU.open_subkey("Software\\Classes\\Local Settings\\Software\\Microsoft\\Windows\\CurrentVersion\\AppModel\\Repository\\Packages")
        .map(|k| k.enum_keys().flatten().collect())
        .unwrap_or_default()
}

fn is_home() -> bool {
    HKLM.open_subkey("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion")
        .and_then(|k| k.get_value::<String, _>("EditionID"))
        .is_ok_and(|e| e.starts_with("Core"))
}
