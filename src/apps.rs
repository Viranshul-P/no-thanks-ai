//! The app files in `apps/`. One JSON file describes one app.

use include_dir::{include_dir, Dir};
use serde::Deserialize;
use serde_json::Value;

static FILES: Dir = include_dir!("$CARGO_MANIFEST_DIR/apps");

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct App {
    /// The file name without `.json`.
    #[serde(skip)]
    pub id: String,
    pub name: String,
    pub about: String,
    /// `file:<path>`, `package:<Store package name>`, `windows` or `web`. Any match is enough.
    pub found_by: Vec<String>,
    #[serde(default)]
    pub switches: Vec<Switch>,
    /// What to do by hand, for AI that a program cannot turn off.
    #[serde(default)]
    pub steps: Vec<String>,
    /// What stays on, in plain words.
    pub limits: Option<String>,
    /// How the change takes effect, such as "Close and reopen Chrome."
    pub then: Option<String>,
    /// The maker's own page.
    pub source: String,
    /// The day someone last compared this file with `source`.
    pub checked: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Switch {
    pub id: String,
    pub name: String,
    pub set: Vec<Setting>,
    /// What the app deletes when this is turned off. Undo cannot bring it back, so it is never part of "turn off everything".
    pub deletes: Option<String>,
    /// The maker does not list Windows Home as supported.
    #[serde(default)]
    pub not_on_home: bool,
}

/// One value in the registry (`registry`) or in a JSON settings file (`file`).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Setting {
    pub registry: Option<String>,
    pub file: Option<String>,
    pub name: String,
    pub value: Value,
}

impl Switch {
    /// Settings for the whole PC need administrator rights.
    pub fn needs_admin(&self) -> bool {
        self.set.iter().any(|s| s.registry.as_deref().is_some_and(|r| r.starts_with("HKLM\\")))
    }
}

pub fn load() -> Vec<App> {
    let mut apps: Vec<App> = FILES
        .files()
        .map(|f| parse(&f.path().to_string_lossy(), f.contents_utf8().unwrap_or_default()).expect("checked by tests"))
        .collect();
    apps.sort_by_key(|a| a.name.to_lowercase());
    apps
}

fn parse(file: &str, text: &str) -> Result<App, String> {
    let mut app: App = serde_json::from_str(text).map_err(|e| format!("apps/{file}: {e}"))?;
    app.id = file.trim_end_matches(".json").into();
    Ok(app)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is_slug(s: &str) -> bool {
        !s.is_empty() && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    }

    fn problems(app: &App) -> Vec<String> {
        let mut out = vec![];
        let mut need = |ok: bool, msg: String| {
            if !ok {
                out.push(format!("apps/{}.json: {msg}", app.id));
            }
        };
        need(is_slug(&app.id), "file name: use only a-z, 0-9 and -".into());
        need(!app.found_by.is_empty(), "found_by: add at least one way to find the app".into());
        for f in &app.found_by {
            let ok = f == "windows" || f == "web" || f.starts_with("file:%") || f.starts_with("package:");
            need(ok, format!("found_by: \"{f}\" must be windows, web, file:%...% or package:..."));
        }
        need(!app.switches.is_empty() || !app.steps.is_empty(), "add switches or steps".into());
        need(app.source.starts_with("https://"), "source: link to the maker's own page".into());
        let date = app.checked.as_bytes();
        let ok = date.len() == 10
            && date.iter().enumerate().all(|(i, b)| if i == 4 || i == 7 { *b == b'-' } else { b.is_ascii_digit() });
        need(ok, "checked: write the date as YYYY-MM-DD".into());
        for (i, s) in app.switches.iter().enumerate() {
            need(is_slug(&s.id), format!("switch id \"{}\": use only a-z, 0-9 and -", s.id));
            need(!app.switches[..i].iter().any(|o| o.id == s.id), format!("switch id \"{}\" is used twice", s.id));
            need(!s.set.is_empty(), format!("switch \"{}\": set is empty", s.id));
            for v in &s.set {
                match (&v.registry, &v.file) {
                    (Some(r), None) => {
                        // Keeps every app file inside the settings area made for this. It can never touch anything else.
                        let ok = r.starts_with("HKLM\\SOFTWARE\\Policies\\")
                            || r.starts_with("HKLM\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Policies\\");
                        need(ok, format!("switch \"{}\": {r} is not a policy path", s.id));
                        let ok = v.value.is_string() || v.value.as_u64().is_some_and(|n| n <= u32::MAX as u64);
                        need(ok, format!("switch \"{}\": registry values must be a whole number or text", s.id));
                    }
                    (None, Some(f)) => {
                        let ok = f.starts_with("%APPDATA%\\") && f.ends_with(".json") && !f.contains("..");
                        need(ok, format!("switch \"{}\": file must look like %APPDATA%\\...\\settings.json", s.id));
                    }
                    _ => need(false, format!("switch \"{}\": give either registry or file", s.id)),
                }
            }
            let admin = s.set.iter().filter(|v| v.registry.is_some()).count();
            need(
                admin == 0 || admin == s.set.len(),
                format!("switch \"{}\": split registry and file settings into two switches", s.id),
            );
        }
        out
    }

    #[test]
    fn every_app_file_is_valid() {
        let mut out = vec![];
        for f in FILES.files() {
            match parse(&f.path().to_string_lossy(), f.contents_utf8().unwrap_or_default()) {
                Ok(app) => out.extend(problems(&app)),
                Err(e) => out.push(e),
            }
        }
        assert!(out.is_empty(), "\n\nFix these app files:\n  {}\n", out.join("\n  "));
        assert!(!load().is_empty());
    }

    #[test]
    fn refuses_settings_outside_policies() {
        let text = r#"{"name":"x","about":"x","found_by":["windows"],"source":"https://x","checked":"2026-12-22",
            "switches":[{"id":"x","name":"x","set":[{"registry":"HKLM\\SYSTEM\\CurrentControlSet","name":"a","value":1}]}]}"#;
        assert_eq!(problems(&parse("x.json", text).unwrap()).len(), 1);
    }
}
