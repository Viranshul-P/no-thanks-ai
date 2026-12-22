#![windows_subsystem = "windows"]

use no_thanks_ai::{
    apps::{self, App, Switch},
    engine::Engine,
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
    /// Only switches from the built-in app files can be named.
    fn pick(&self, ids: &[String]) -> Vec<(&App, &Switch)> {
        self.apps
            .iter()
            .flat_map(|a| a.switches.iter().map(move |s| (a, s)))
            .filter(|(a, s)| ids.iter().any(|i| *i == format!("{}/{}", a.id, s.id)))
            .collect()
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
    json!({ "apps": scan(&data.engine, &data.apps) })
}

/// Turns switches off, or undoes that. Returns what went wrong, in plain words.
#[tauri::command(async)]
fn change(ids: Vec<String>, off: bool, data: tauri::State<Data>) -> Vec<String> {
    let mut problems = vec![];
    for (a, s) in data.pick(&ids) {
        if let Err(e) = data.apply(a, s, off) {
            problems.push(format!("{}: {e}", a.name));
        }
    }
    problems
}

#[tauri::command(async)]
fn open_source(app: String, data: tauri::State<Data>) -> Result<(), String> {
    let app = data.apps.iter().find(|a| a.id == app).ok_or("Unknown app")?;
    shell("open", OsStr::new(&app.source), "")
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
    let data = Data { apps: apps::load(), engine: Engine::default() };
    tauri::Builder::default()
        .manage(data)
        .invoke_handler(tauri::generate_handler![list, change, open_source])
        .run(tauri::generate_context!())
        .expect("the window could not open");
}
