#![windows_subsystem = "windows"]
#[cfg(windows)]
mod cover;
#[cfg(target_os = "macos")]
#[path = "mac_cover.rs"]
mod cover;
mod db;
mod file_op;
mod model;
mod paint_watch;
#[cfg(test)]
mod path_audit;
#[cfg(windows)]
mod platform;
#[cfg(target_os = "macos")]
#[path = "mac_platform.rs"]
mod platform;
mod runtime;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod timer_ultra_tests;
use runtime::*;
use serde_json::Value;
use std::{
    path::PathBuf,
    sync::{atomic::AtomicBool, mpsc},
};
use tauri::{
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, WindowEvent,
};

static FILE_OP_ACTIVE: AtomicBool = AtomicBool::new(false);

fn request(app: &AppHandle, op: String, data: Payload) -> Result<Reply, String> {
    let (tx, rx) = mpsc::channel();
    app.state::<Bus>()
        .send(Request {
            op,
            data,
            reply: Some(tx),
        })
        .map_err(|_| "stopped")?;
    rx.recv().map_err(|_| "stopped")?
}
fn call(app: &AppHandle, op: String, data: Value) -> Result<Value, String> {
    match request(app, op, Payload::Json(data))? {
        Reply::Json(v) => Ok(v),
        _ => Err("invalid".into()),
    }
}
#[tauri::command]
async fn dispatch(
    app: AppHandle,
    window: tauri::WebviewWindow,
    op: String,
    data: Value,
) -> Result<Value, String> {
    if window.label() != "main"
        && !matches!(
            op.as_str(),
            "get" | "open" | "start" | "stop" | "through" | "pause" | "resume" | "mini"
        )
    {
        return Err("invalid".into());
    }
    let from_mini = window.label() == "mini";
    let relay = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let _file = if matches!(op.as_str(), "export" | "import") {
            Some(file_op::FileOpGuard::acquire(&FILE_OP_ACTIVE)?)
        } else {
            None
        };
        if op == "export" {
            let Some(path) = platform::file(true) else {
                return Ok(Value::Null);
            };
            let Reply::Export { backup, durable_only } = request(&app, op, Payload::Json(data))? else {
                return Err("invalid".into());
            };
            backup.write_file(&path).map_err(|e| {
                if matches!(e.to_string().as_str(), "invalid" | "size") {
                    "invalid"
                } else {
                    "disk"
                }
            })?;
            return Ok(serde_json::json!({"durableOnly": durable_only}));
        }
        if op == "import" {
            let Some(path) = platform::file(false) else {
                return Ok(Value::Null);
            };
            let b = db::Backup::read_file(&path).map_err(|_| "invalid")?;
            return match request(&app, "preview".into(), Payload::Import(Box::new(b)))? {
                Reply::Json(value) => Ok(value),
                _ => Err("invalid".into()),
            };
        }
        if op == "preview" {
            return Err("invalid".into());
        }
        call(&app, op, data)
    })
    .await
    .map_err(|_| "invalid")?;
    if from_mini {
        if let Err(code) = &result {
            if code != "stale" {
                let _ = relay.emit_to("main", "command-error", code);
            }
        }
    }
    result
}
fn main() {
    if std::env::args().nth(1).as_deref() == Some("--cover") {
        std::process::exit(if cover::run().is_ok() { 0 } else { 5 });
    }
    let qa = std::env::args().any(|s| s == "--qa");
    let dir = if qa {
        std::env::temp_dir().join("CarbonClock-QA")
    } else {
        #[cfg(windows)]
        let base = PathBuf::from(std::env::var_os("LOCALAPPDATA").expect("LocalAppData"));
        #[cfg(target_os = "macos")]
        let base = PathBuf::from(std::env::var_os("HOME").expect("Home"))
            .join("Library/Application Support");
        base.join("CarbonClock")
    };

    let (tx, rx) = mpsc::channel();
    let mut context = tauri::generate_context!();
    if qa {
        context.config_mut().identifier.push_str(".qa");
        for w in &mut context.config_mut().app.windows {
            w.title.push_str(" QA");
        }
    }
    let result = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| show(app)))
        .manage(tx as Bus)
        .invoke_handler(tauri::generate_handler![dispatch])
        .on_window_event(move |w, ev| match ev {
            WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                if w.label() == "mini" {
                    send(w.app_handle(), "mini")
                } else {
                    let _ = w.hide();
                }
            }
            WindowEvent::Moved(_) if w.label() == "mini" => {
                platform::MOVED.store(platform::tick(), std::sync::atomic::Ordering::Relaxed);
            }
            _ => {}
        })
        .setup(move |app| {
            let db = db::Store::open(&dir)?;
            let runtime = Runtime::new(db, dir, qa);
            let handle = app.handle().clone();
            platform::subscribe(&handle);
            TrayIconBuilder::with_id("clock")
                .icon(app.default_window_icon().unwrap().clone())
                .show_menu_on_left_click(cfg!(target_os = "macos"))
                .on_tray_icon_event(|tray, event| {
                    if cfg!(target_os = "macos") {
                        return;
                    }
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        show(tray.app_handle())
                    }
                })
                .on_menu_event(|app, e| send(app, e.id().as_ref()))
                .build(app)?;
            std::thread::spawn(move || runtime.run(handle, rx));
            if !std::env::args().any(|s| s == "--tray") {
                show(app.handle())
            }
            Ok(())
        })
        .build(context);
    if let Ok(app) = result {
        app.run(|handle, event| {
            if let tauri::RunEvent::ExitRequested { code: None, api, .. } = event {
                if handle.state::<Bus>().send(Request { op: "exit".into(), data: Payload::Json(Value::Null), reply: None }).is_ok() {
                    api.prevent_exit();
                }
            }
        });
        return;
    }
    if let Err(e) = result {
        #[cfg(target_os = "macos")]
        eprintln!("CarbonClock: {e}");
        #[cfg(windows)]
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::MessageBoxW(
                std::ptr::null_mut(),
                platform::wide(&format!("CarbonClock · {e}")).as_ptr(),
                platform::wide("CarbonClock").as_ptr(),
                16,
            );
        }
        std::process::exit(1);
    }
}
