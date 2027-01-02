use crate::model::{Hotkey, Sample};
use std::{
    path::PathBuf,
    sync::atomic::{AtomicBool, AtomicI32, AtomicI64, Ordering::SeqCst},
};
use tauri::{AppHandle, Manager};

pub static MOVED: AtomicI64 = AtomicI64::new(0);
pub static INTERRUPT: AtomicBool = AtomicBool::new(false);
pub static DISPLAY: AtomicBool = AtomicBool::new(false);
pub static APPEARANCE: AtomicBool = AtomicBool::new(false);
pub static EXIT: AtomicBool = AtomicBool::new(false);
static LOCKED: AtomicI32 = AtomicI32::new(0);
static KEY: AtomicI32 = AtomicI32::new(0);

extern "C" {
    fn cc_time(continuous: bool) -> i64;
    fn cc_idle() -> i64;
    fn cc_lang() -> bool;
    fn cc_dark() -> bool;
    fn cc_events();
    fn cc_key_register(modifiers: u8, key: u8, id: u32) -> bool;
    fn cc_key_unregister(id: u32) -> bool;
    fn cc_autostart(enabled: i32) -> i32;
    fn cc_file(save: bool) -> *mut std::ffi::c_char;
    fn free(p: *mut std::ffi::c_char);
    fn cc_position(read: bool, place: *mut Placement);
    fn cc_pass() -> bool;
}
pub fn tick() -> i64 {
    unsafe { cc_time(false) }
}
pub fn sample() -> Sample {
    unsafe {
        Sample::local(
            tick(),
            cc_time(true),
            cc_idle(),
            LOCKED.load(SeqCst) != 0,
            chrono::Local::now().format("%Z").to_string(),
        )
    }
}
#[no_mangle]
pub extern "C" fn cc_event(event: i32) {
    match event {
        1 | 2 | 4 | 5 | 6 | 7 | 8 | 9 => {
            let (bit, set) = match event { 1|2 => (1,event==1), 4|5 => (2,event==4), 6|7 => (4,event==6), _ => (8,event==8) };
            let old = if set { LOCKED.fetch_or(bit, SeqCst) } else { LOCKED.fetch_and(!bit, SeqCst) };
            if (old & bit != 0) != set { INTERRUPT.store(true, SeqCst); }
        }
        3 => DISPLAY.store(true, SeqCst),
        10 => APPEARANCE.store(true, SeqCst),
        _ => {}
    }
}
pub fn subscribe(_: &AppHandle) {
    unsafe { cc_events() }
}
#[no_mangle]
pub extern "C" fn cc_hotkey(id: i32) {
    KEY.store(id, SeqCst);
}
pub fn register_hotkey(key: Hotkey) -> bool {
    unsafe { cc_key_register(key.modifiers, key.key, key.registration_id() as u32) }
}
pub fn unregister_hotkey(key: Hotkey) -> bool {
    unsafe { cc_key_unregister(key.registration_id() as u32) }
}
pub fn key_pressed(key: Option<Hotkey>) -> bool {
    let id = KEY.swap(0, SeqCst);
    key.is_some_and(|k| k.registration_id() == id)
}
pub fn russian(lang: &str) -> bool {
    lang == "ru" || lang == "auto" && unsafe { cc_lang() }
}
pub fn dark() -> bool {
    unsafe { cc_dark() }
}
pub fn startup(set: Option<bool>) -> Result<bool, ()> {
    match unsafe { cc_autostart(set.map(i32::from).unwrap_or(-1)) } { 0 => Ok(false), 1 => Ok(true), _ => Err(()) }
}
pub fn file(save: bool) -> Option<PathBuf> {
    unsafe {
        let p = cc_file(save);
        if p.is_null() {
            return None;
        }
        use std::os::unix::ffi::OsStrExt;
        let path = Some(PathBuf::from(std::ffi::OsStr::from_bytes(std::ffi::CStr::from_ptr(p).to_bytes())));
        free(p);
        path
    }
}

#[repr(C)]
#[derive(Default, serde::Deserialize, serde::Serialize)]
pub struct Placement {
    x: f64,
    y: f64,
}
pub fn placement(_: &tauri::WebviewWindow) -> Option<Placement> {
    let mut p = Placement::default();
    unsafe { cc_position(true, &mut p) };
    Some(p)
}
pub fn mini_pos(app: &AppHandle, point: Option<Placement>) {
    if app.get_webview_window("mini").is_some() {
        let mut p = point.unwrap_or(Placement {
            x: f64::NAN,
            y: 0.0,
        });
        unsafe { cc_position(false, &mut p) }
    }
}
pub fn click_through(_: &tauri::WebviewWindow) -> Option<bool> {
    Some(unsafe { cc_pass() })
}
