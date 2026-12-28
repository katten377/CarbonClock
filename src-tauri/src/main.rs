#![windows_subsystem = "windows"]
mod cloud;
#[cfg(windows)]
mod cover;
#[cfg(target_os = "macos")]
#[path = "mac_cover.rs"]
mod cover;
mod db;
mod model;
#[cfg(windows)]
mod platform;
#[cfg(target_os = "macos")]
#[path = "mac_platform.rs"]
mod platform;
mod runtime;
#[cfg(test)]
mod tests;
use runtime::*;
use serde_json::Value;
use std::{path::PathBuf, sync::mpsc};
use tauri::{
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager, WindowEvent,
};

fn call(app: &AppHandle, op: String, data: Value) -> Result<Value, String> {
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
    tauri::async_runtime::spawn_blocking(move || {
        if op == "export" {
            let Some(path) = platform::file(true) else {
                return Ok(Value::Null);
            };
            let b: db::Backup =
                serde_json::from_value(call(&app, op, data)?).map_err(|_| "invalid")?;
            let tmp = path.with_extension(format!("{}.tmp", model::id()));
            use std::io::Write;
            let mut f = std::fs::File::create_new(&tmp).map_err(|_| "disk")?;
            f.write_all(&b.bytes().map_err(|_| "invalid")?)
                .and_then(|_| f.sync_all())
                .map_err(|_| "disk")?;
            drop(f);
            std::fs::rename(tmp, path).map_err(|_| "disk")?;
            return Ok(Value::Bool(true));
        }
        if op == "import" {
            let Some(path) = platform::file(false) else {
                return Ok(Value::Null);
            };
            if path.metadata().map_err(|_| "invalid")?.len() > 128 * 1024 * 1024 {
                return Err("invalid".into());
            }
            let b = db::Backup::read(&std::fs::read(path).map_err(|_| "invalid")?)
                .map_err(|_| "invalid")?;
            return call(
                &app,
                "preview".into(),
                serde_json::to_value(b).map_err(|_| "invalid")?,
            );
        }
        if op == "preview" {
            return Err("invalid".into());
        }
        call(&app, op, data)
    })
    .await
    .map_err(|_| "invalid")?
}
fn main() {
    if std::env::args().nth(1).as_deref() == Some("--cover") {
        let _ = cover::run();
        return;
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
        .run(context);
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
    }
}
