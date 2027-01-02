#![windows_subsystem = "windows"]

use no_thanks_ai::{
    apps::{self, App, Switch},
    engine::{Engine, State},
    scan::scan,
};
use serde_json::{json, Value};
use std::{ffi::OsStr, os::windows::ffi::OsStrExt, ptr::null};
use windows_sys::Win32::{
    Foundation::{CloseHandle, GetLastError, ERROR_CANCELLED},
    System::Threading::{WaitForSingleObject, INFINITE},
    UI::{
        Shell::{ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW},
        WindowsAndMessaging::{SW_HIDE, SW_SHOWNORMAL},
    },
};

struct Data {
    apps: Vec<App>,
    engine: Engine,
}

impl Data {
    /// Only switches from the built-in app files can be named, also by the administrator process.
    fn pick(&self, ids: &[String]) -> Vec<(&App, &Switch)> {
        self.apps
            .iter()
            .flat_map(|a| a.switches.iter().map(move |s| (a, s)))
            .filter(|(a, s)| ids.iter().any(|i| *i == format!("{}/{}", a.id, s.id)))
            .collect()
    }

    fn came_back(&self) -> bool {
        let mut switches = self.apps.iter().flat_map(|a| a.switches.iter().map(move |s| (a, s)));
        switches.any(|(a, s)| matches!(self.engine.state(a, s), Ok(State::CameBack)))
    }

    fn apply(&self, app: &App, sw: &Switch, off: bool) -> Result<(), String> {
        if off {
            self.engine.turn_off(app, sw)
        } else {
            self.engine.undo(app, sw)
        }
    }
}

#[tauri::command(async)]
fn list(data: tauri::State<Data>) -> Value {
    let reminder = data.engine.reminder().unwrap_or(false);
    json!({ "practice": data.engine.sandbox.is_some(), "reminder": reminder, "apps": scan(&data.engine, &data.apps) })
}

/// Turns switches off, or undoes that. Returns what went wrong, in plain words.
#[tauri::command(async)]
fn change(ids: Vec<String>, off: bool, data: tauri::State<Data>) -> Vec<String> {
    let mut problems = vec![];
    let (admin, own): (Vec<_>, Vec<_>) =
        data.pick(&ids).into_iter().partition(|(_, s)| s.needs_admin() && data.engine.sandbox.is_none());
    for (a, s) in own {
        if let Err(e) = data.apply(a, s, off) {
            problems.push(format!("{}: {e}", a.name));
        }
    }
    if admin.is_empty() {
        return problems;
    }
    let args: Vec<String> = admin.iter().map(|(a, s)| format!("{}/{}", a.id, s.id)).collect();
    let me = std::env::current_exe().unwrap_or_default();
    if let Err(e) =
        shell("runas", me.as_os_str(), &format!("{} {}", if off { "--off" } else { "--undo" }, args.join(" ")))
    {
        problems.push(e);
        return problems;
    }
    // Look at the real settings instead of trusting the other process.
    for (a, s) in admin {
        let done = match data.engine.state(a, s) {
            Ok(State::Off) => off,
            Ok(State::OffElsewhere) => true,
            Ok(State::On) => !off,
            _ => false,
        };
        if !done {
            problems.push(format!("{}: Windows did not accept the change to \"{}\".", a.name, s.name));
        }
    }
    problems
}

#[tauri::command(async)]
fn set_reminder(on: bool, data: tauri::State<Data>) -> Result<(), String> {
    data.engine.set_reminder(on, &my_path())
}

fn my_path() -> String {
    std::env::current_exe().unwrap_or_default().to_string_lossy().into()
}

#[tauri::command(async)]
fn open_source(app: String, data: tauri::State<Data>) -> Result<(), String> {
    let app = data.apps.iter().find(|a| a.id == app).ok_or("Unknown app")?;
    shell("open", OsStr::new(&app.source), "")
}

#[tauri::command]
fn open_project() -> Result<(), String> {
    shell("open", OsStr::new("https://github.com/Viranshul-P/no-thanks-ai"), "")
}

/// Starts a program or opens a link. "runas" shows the Windows permission prompt and waits for the result.
fn shell(verb: &str, file: &OsStr, args: &str) -> Result<(), String> {
    let wide = |s: &OsStr| s.encode_wide().chain([0]).collect::<Vec<u16>>();
    let (verb_w, file_w, args_w) = (wide(verb.as_ref()), wide(file), wide(args.as_ref()));
    let admin = verb == "runas";
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC | if admin { SEE_MASK_NOCLOSEPROCESS } else { 0 },
        lpVerb: verb_w.as_ptr(),
        lpFile: file_w.as_ptr(),
        lpParameters: if args.is_empty() { null() } else { args_w.as_ptr() },
        nShow: if admin { SW_HIDE } else { SW_SHOWNORMAL },
        ..Default::default()
    };
    // SAFETY: the strings end in 0 and outlive the call, and the handle is closed once.
    unsafe {
        if ShellExecuteExW(&mut info) == 0 {
            return Err(match GetLastError() {
                ERROR_CANCELLED => {
                    "Windows asked for permission and the answer was no, so nothing was changed there.".into()
                }
                e => format!("Windows could not start this (error {e})."),
            });
        }
        if !info.hProcess.is_null() {
            WaitForSingleObject(info.hProcess, INFINITE);
            CloseHandle(info.hProcess);
        }
    }
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut data = Data { apps: apps::load(), engine: Engine::default() };
    match args.first().map(String::as_str) {
        // Started with administrator rights by `change`.
        Some(mode @ ("--off" | "--undo")) => {
            let failed =
                data.pick(&args[1..]).into_iter().filter(|(a, s)| data.apply(a, s, mode == "--off").is_err()).count();
            std::process::exit(failed as i32);
        }
        // For contributors: everything works, but only on copies of the settings.
        Some("--practice") => {
            data.engine.sandbox = Some("Software\\NoThanksAI-Practice".into());
            std::env::set_var("APPDATA", std::env::temp_dir().join("no-thanks-ai-practice"));
        }
        _ => {}
    }
    // Windows starts the app like this at sign-in. Stay out of sight unless there is something to say.
    if args.iter().any(|a| a == "--check") && !data.came_back() {
        return;
    }
    // Keeps the reminder working after the app was moved to another folder.
    if data.engine.reminder() == Ok(true) {
        let _ = data.engine.set_reminder(true, &my_path());
    }
    tauri::Builder::default()
        .manage(data)
        .invoke_handler(tauri::generate_handler![list, change, set_reminder, open_source, open_project])
        .run(tauri::generate_context!())
        .expect("the window could not open");
}
