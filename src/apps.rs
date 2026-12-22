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
