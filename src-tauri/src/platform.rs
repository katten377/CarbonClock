use crate::model::{Hotkey, Sample};
use std::{
    path::PathBuf,
    ptr::{null, null_mut},
    sync::atomic::{AtomicBool, AtomicIsize, Ordering},
};
use tauri::{AppHandle, Manager};
use windows_sys::Win32::{
    Foundation::*,
    Globalization::{GetUserDefaultUILanguage, CompareStringOrdinal},
    Graphics::Gdi::*,
    System::{
        Power::{RegisterPowerSettingNotification, UnregisterPowerSettingNotification, POWERBROADCAST_SETTING},
        Registry::*, RemoteDesktop::*, SystemInformation::GetTickCount64,
        SystemServices::GUID_SESSION_DISPLAY_STATUS, Time::*,
        WindowsProgramming::QueryUnbiasedInterruptTimePrecise,
    },
    UI::{Controls::Dialogs::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
};
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub static MOVED: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
static LOCK: AtomicBool = AtomicBool::new(false);
static DISCONNECTED: AtomicBool = AtomicBool::new(false);
static SLEEP: AtomicBool = AtomicBool::new(false);
static SCREEN_OFF: AtomicBool = AtomicBool::new(false);
static DISPLAY_NOTIFICATION: AtomicIsize = AtomicIsize::new(0);
pub static INTERRUPT: AtomicBool = AtomicBool::new(false);
pub static DISPLAY: AtomicBool = AtomicBool::new(false);
pub static APPEARANCE: AtomicBool = AtomicBool::new(false);
pub static EXIT: AtomicBool = AtomicBool::new(false);

pub fn tick() -> i64 {
    unsafe {
        let mut ms = 0;
        QueryUnbiasedInterruptTimePrecise(&mut ms);
        (ms / 10000) as i64
    }
}
pub fn russian(lang: &str) -> bool {
    lang == "ru" || lang == "auto" && unsafe { GetUserDefaultUILanguage() & 0x3ff == 25 }
}
pub fn sample() -> Sample {
    unsafe {
        let mut last = LASTINPUTINFO {
            cbSize: std::mem::size_of::<LASTINPUTINFO>() as _,
            dwTime: 0,
        };
        let idle = if GetLastInputInfo(&mut last) != 0 {
            (GetTickCount64() as u32).wrapping_sub(last.dwTime) as i64
        } else {
            -1
        };
        let mut z = DYNAMIC_TIME_ZONE_INFORMATION::default();
        GetDynamicTimeZoneInformation(&mut z);
        let zone = String::from_utf16_lossy(&z.TimeZoneKeyName)
            .trim_end_matches('\0')
            .to_string();
        Sample::local(
            tick(),
            GetTickCount64() as i64,
            idle,
            LOCK.load(Ordering::SeqCst) || DISCONNECTED.load(Ordering::SeqCst)
                || SLEEP.load(Ordering::SeqCst) || SCREEN_OFF.load(Ordering::SeqCst),
            zone,
        )
    }
}
// Microsoft recommends GUID_SESSION_DISPLAY_STATUS for interactive apps
// (rather than the global console display status used by session 0).
// Only the documented DWORD payload is accepted: off, on or dimmed.
unsafe fn session_display_off(l: isize) -> Option<bool> {
    if l == 0 { return None; }
    let packet = l as *const POWERBROADCAST_SETTING;
    let guid = std::ptr::addr_of!((*packet).PowerSetting).read_unaligned();
    let expected = GUID_SESSION_DISPLAY_STATUS;
    if (guid.data1, guid.data2, guid.data3, guid.data4)
        != (expected.data1, expected.data2, expected.data3, expected.data4)
        || std::ptr::addr_of!((*packet).DataLength).read_unaligned() != 4
    {
        return None;
    }
    let value = std::ptr::addr_of!((*packet).Data).cast::<u32>().read_unaligned();
    match value {
        0 => Some(true),
        1 | 2 => Some(false),
        _ => None,
    }
}
fn apply_display_state(off: bool, screen_off: &AtomicBool, interrupt: &AtomicBool) {
    if screen_off.swap(off, Ordering::SeqCst) != off {
        interrupt.store(true, Ordering::SeqCst);
    }
}
fn session_event(kind:u32, lock:&AtomicBool, disconnected:&AtomicBool, interrupt:&AtomicBool) {
    match kind {
        WTS_SESSION_LOCK => apply_display_state(true, lock, interrupt),
        WTS_SESSION_UNLOCK => apply_display_state(false, lock, interrupt),
        WTS_REMOTE_DISCONNECT | WTS_CONSOLE_DISCONNECT => apply_display_state(true, disconnected, interrupt),
        WTS_REMOTE_CONNECT | WTS_CONSOLE_CONNECT => apply_display_state(false, disconnected, interrupt),
        _ => {}
    }
}
fn power_event(kind:u32, sleep:&AtomicBool, interrupt:&AtomicBool) {
    match kind {
        PBT_APMSUSPEND => apply_display_state(true,sleep,interrupt),
        PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND => apply_display_state(false,sleep,interrupt),
        _ => {}
    }
}
unsafe extern "system" fn events(h: HWND, m: u32, w: usize, l: isize, _: usize, _: usize) -> isize {
    match m {
        WM_WTSSESSION_CHANGE => session_event(w as u32, &LOCK, &DISCONNECTED, &INTERRUPT),
        WM_POWERBROADCAST => match w as u32 {
            PBT_APMSUSPEND | PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND => power_event(w as u32,&SLEEP,&INTERRUPT),
            PBT_POWERSETTINGCHANGE => {
                if let Some(off) = session_display_off(l) {
                    apply_display_state(off, &SCREEN_OFF, &INTERRUPT);
                }
            }
            _ => {}
        },
        WM_SETTINGCHANGE => APPEARANCE.store(true, Ordering::SeqCst),
        WM_DISPLAYCHANGE | WM_TIMECHANGE => {
            DISPLAY.store(true, Ordering::SeqCst)
        }
        WM_ENDSESSION if w != 0 => EXIT.store(true, Ordering::SeqCst),
        WM_NCDESTROY => {
            let notification = DISPLAY_NOTIFICATION.swap(0, Ordering::SeqCst);
            if notification != 0 {
                UnregisterPowerSettingNotification(notification);
            }
            WTSUnRegisterSessionNotification(h);
            RemoveWindowSubclass(h, Some(events), 1);
        }

        _ => {}
    }
    DefSubclassProc(h, m, w, l)
}
pub fn subscribe(app: &AppHandle) {
    let h = app.get_webview_window("main").unwrap().hwnd().unwrap().0 as HWND;
    unsafe {
        if SetWindowSubclass(h, Some(events), 1, 0) != 0 {
            WTSRegisterSessionNotification(h, 0);
            let notification = RegisterPowerSettingNotification(
                h, &GUID_SESSION_DISPLAY_STATUS, DEVICE_NOTIFY_WINDOW_HANDLE,
            );
            DISPLAY_NOTIFICATION.store(notification, Ordering::SeqCst);
        }
    }
}
#[cfg(test)]
mod display_power_tests {
    use super::*;
    #[repr(C)]
    struct DisplayPacket {
        guid: windows_sys::core::GUID,
        length: u32,
        value: u32,
    }

    #[test]
    fn only_valid_session_display_payload_changes_state() {
        let mut packet = DisplayPacket { guid: GUID_SESSION_DISPLAY_STATUS, length: 4, value: 0 };
        assert_eq!(std::mem::offset_of!(DisplayPacket, value),
                   std::mem::offset_of!(POWERBROADCAST_SETTING, Data));
        fn decode(p: &DisplayPacket) -> Option<bool> {
            unsafe { session_display_off(p as *const DisplayPacket as isize) }
        }
        assert_eq!(decode(&packet), Some(true));
        packet.value = 1;
        assert_eq!(decode(&packet), Some(false));
        packet.value = 2;
        assert_eq!(decode(&packet), Some(false));
        packet.value = 3;
        assert_eq!(decode(&packet), None);
        packet.value = 0;
        packet.length = 1;
        assert_eq!(decode(&packet), None);
        packet.length = 4;
        packet.guid = windows_sys::core::GUID::default();
        assert_eq!(decode(&packet), None);
        assert_eq!(unsafe { session_display_off(0) }, None);
    }

    #[test]
    fn unrelated_and_duplicate_session_power_events_do_not_reset_clock() {
        let lock=AtomicBool::new(false);let disconnected=AtomicBool::new(false);
        let sleep=AtomicBool::new(false);let int=AtomicBool::new(false);
        session_event(u32::MAX,&lock,&disconnected,&int);
        assert!(!int.swap(false,Ordering::SeqCst));
        session_event(WTS_SESSION_LOCK,&lock,&disconnected,&int);
        assert!(int.swap(false,Ordering::SeqCst));
        session_event(WTS_SESSION_LOCK,&lock,&disconnected,&int);
        assert!(!int.swap(false,Ordering::SeqCst));
        session_event(WTS_REMOTE_DISCONNECT,&lock,&disconnected,&int);
        assert!(int.swap(false,Ordering::SeqCst));
        session_event(WTS_SESSION_UNLOCK,&lock,&disconnected,&int);
        assert!(int.swap(false,Ordering::SeqCst));
        assert!(disconnected.load(Ordering::SeqCst));
        session_event(WTS_CONSOLE_CONNECT,&lock,&disconnected,&int);
        assert!(int.swap(false,Ordering::SeqCst));
        power_event(PBT_APMSUSPEND,&sleep,&int);
        assert!(int.swap(false,Ordering::SeqCst));
        power_event(PBT_APMRESUMEAUTOMATIC,&sleep,&int);
        assert!(int.swap(false,Ordering::SeqCst));
        power_event(PBT_APMRESUMESUSPEND,&sleep,&int);
        assert!(!int.swap(false,Ordering::SeqCst));
    }
    #[test]
    fn display_off_and_wake_signal_only_real_transitions() {
        let off = AtomicBool::new(false);
        let interrupt = AtomicBool::new(false);
        apply_display_state(false, &off, &interrupt);
        assert!(!off.load(Ordering::SeqCst));
        assert!(!interrupt.swap(false, Ordering::SeqCst));
        apply_display_state(true, &off, &interrupt);
        assert!(off.load(Ordering::SeqCst));
        assert!(interrupt.swap(false, Ordering::SeqCst));
        apply_display_state(true, &off, &interrupt);
        assert!(!interrupt.swap(false, Ordering::SeqCst));
        apply_display_state(false, &off, &interrupt);
        assert!(!off.load(Ordering::SeqCst));
        assert!(interrupt.swap(false, Ordering::SeqCst));
    }
}
pub fn register_hotkey(key: Hotkey) -> bool {
    let mods = (if key.modifiers & Hotkey::CTRL != 0 {
        MOD_CONTROL
    } else {
        0
    }) | (if key.modifiers & Hotkey::ALT != 0 {
        MOD_ALT
    } else {
        0
    }) | (if key.modifiers & Hotkey::SHIFT != 0 {
        MOD_SHIFT
    } else {
        0
    });
    unsafe {
        RegisterHotKey(
            null_mut(),
            key.registration_id(),
            mods | MOD_NOREPEAT,
            key.key as u32,
        ) != 0
    }
}
pub fn unregister_hotkey(key: Hotkey) -> bool {
    unsafe { UnregisterHotKey(null_mut(), key.registration_id()) != 0 }
}
pub fn key_pressed(key: Option<Hotkey>) -> bool {
    let mut matched = false;
    unsafe {
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, null_mut(), WM_HOTKEY, WM_HOTKEY, PM_REMOVE) != 0 {
            matched |= key.is_some_and(|k| k.registration_id() as usize == msg.wParam);
        }
    }
    matched
}
pub fn file(save: bool) -> Option<PathBuf> {
    unsafe {
        let mut name = [0u16; 32768];
        let initial = wide("CarbonClock.json");
        if save {
            name[..initial.len()].copy_from_slice(&initial)
        }
        let filter = wide("CarbonClock (*.json)\0*.json\0");
        let ext = wide("json");
        let mut o = OPENFILENAMEW::default();
        o.lStructSize = std::mem::size_of_val(&o) as _;
        o.lpstrFile = name.as_mut_ptr();
        o.nMaxFile = name.len() as _;
        o.lpstrFilter = filter.as_ptr();
        o.lpstrDefExt = ext.as_ptr();
        o.Flags = OFN_NOCHANGEDIR
            | OFN_PATHMUSTEXIST
            | if save {
                OFN_OVERWRITEPROMPT
            } else {
                OFN_FILEMUSTEXIST
            };
        let ok = if save {
            GetSaveFileNameW(&mut o)
        } else {
            GetOpenFileNameW(&mut o)
        };
        if ok == 0 {
            return None;
        }
        use std::os::windows::ffi::OsStringExt;
        let path = PathBuf::from(std::ffi::OsString::from_wide(
            &name[..name.iter().position(|v| *v == 0)?],
        ));
        path.extension()?
            .eq_ignore_ascii_case("json")
            .then_some(path)
    }
}
pub fn startup(set: Option<bool>) -> Result<bool, ()> {
    unsafe {
        let key = wide(r"Software\Microsoft\Windows\CurrentVersion\Run");
        let label = wide("CarbonClock");
        let exe = std::env::current_exe().map_err(|_| ())?;
        let expected = wide(&format!(r#""{}" --tray"#, exe.display()));
        let mut h = null_mut();
        let status = RegOpenKeyExW(HKEY_CURRENT_USER, key.as_ptr(), 0,
            KEY_QUERY_VALUE | if set.is_some() { KEY_SET_VALUE } else { 0 }, &mut h);
        if status != ERROR_SUCCESS {
            return if status == ERROR_FILE_NOT_FOUND && set != Some(true) { Ok(false) } else { Err(()) };
        }
        let result = (|| {
            if let Some(enabled) = set {
                let status = if enabled {
                    RegSetValueExW(h, label.as_ptr(), 0, REG_SZ, expected.as_ptr().cast(), (expected.len()*2) as u32)
                } else { RegDeleteValueW(h, label.as_ptr()) };
                if status != ERROR_SUCCESS && !(status == ERROR_FILE_NOT_FOUND && !enabled) { return Err(()); }
            }
            let mut kind = 0;
            let mut len = 0;
            let status = RegQueryValueExW(h, label.as_ptr(), null(), &mut kind, null_mut(), &mut len);
            if status == ERROR_FILE_NOT_FOUND { return if set == Some(true) { Err(()) } else { Ok(false) }; }
            if status != ERROR_SUCCESS || set == Some(false) { return Err(()); }
            if kind != REG_SZ || len%2 != 0 || len > 65536 { return Err(()); }
            let mut value = vec![0u16; len as usize/2];
            if RegQueryValueExW(h,label.as_ptr(),null(),&mut kind,value.as_mut_ptr().cast(),&mut len) != ERROR_SUCCESS { return Err(()); }
            value.truncate(len as usize/2);
            let actual = String::from_utf16(&value).map_err(|_| ())?;
            let actual = actual.trim_end_matches('\0');
            let expected = String::from_utf16_lossy(&expected);
            let expected = expected.trim_end_matches('\0');
            let a = wide(actual);
            let b = wide(expected);
            let enabled = actual.ends_with(" --tray") &&
                CompareStringOrdinal(a.as_ptr(), -1, b.as_ptr(), -1, 1) == 2;
            if !enabled { Err(()) } else { Ok(true) }
        })();
        RegCloseKey(h);
        result
    }
}
pub fn dark() -> bool {
    unsafe {
        let mut v = 0u32;
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize").as_ptr(),
            wide("AppsUseLightTheme").as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&mut v as *mut u32).cast(),
            &mut 4,
        );
        v == 0
    }
}
#[derive(serde::Deserialize, serde::Serialize)]
pub struct Placement {
    x: i32,
    y: i32,
    dx: f64,
    dy: f64,
    right: bool,
    bottom: bool,
}
fn work_area(x: i32, y: i32) -> Option<RECT> {
    unsafe {
        let mon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO::default();
        info.cbSize = std::mem::size_of_val(&info) as _;
        (GetMonitorInfoW(mon, &mut info) != 0).then_some(info.rcWork)
    }
}
pub fn placement(window: &tauri::WebviewWindow) -> Option<Placement> {
    let pos = window.outer_position().ok()?;
    let size = window.outer_size().ok()?;
    let (x, y) = (pos.x, pos.y);
    let r = work_area(x, y)?;
    let left = x - r.left;
    let top = y - r.top;
    let right = r.right - x - size.width as i32;
    let bottom = r.bottom - y - size.height as i32;
    let k = window.scale_factor().ok()?;
    Some(Placement {
        x,
        y,
        dx: left.min(right).max(0) as f64 / k,
        dy: top.min(bottom).max(0) as f64 / k,
        right: right < left,
        bottom: bottom < top,
    })
}
pub fn mini_pos(app: &AppHandle, point: Option<Placement>) {
    let Some(window) = app.get_webview_window("mini") else {
        return;
    };
    let Ok(size) = window.outer_size() else {
        return;
    };
    // Older builds persisted the initial top-right position as if it were a drag.
    let p = point
        .filter(|p| !(p.right && !p.bottom && (p.dx - 16.).abs() < 0.6 && (p.dy - 16.).abs() < 0.6))
        .unwrap_or(Placement {
            x: 0,
            y: 0,
            right: false,
            bottom: false,
            dx: 16.,
            dy: 16.,
        });
    let Some(r) = work_area(p.x, p.y) else { return };
    let k = window.scale_factor().unwrap_or(1.);
    let dx = (p.dx * k).round() as i32;
    let dy = (p.dy * k).round() as i32;
    let x = if p.right {
        r.right - size.width as i32 - dx
    } else {
        r.left + dx
    };
    let y = if p.bottom {
        r.bottom - size.height as i32 - dy
    } else {
        r.top + dy
    };
    let _ = window.set_position(tauri::PhysicalPosition::new(
        x.min(r.right - size.width as i32).max(r.left),
        y.min(r.bottom - size.height as i32).max(r.top),
    ));
}
pub fn click_through(window: &tauri::WebviewWindow) -> Option<bool> {
    let h = window.hwnd().ok()?.0 as HWND;
    let style = unsafe { GetWindowLongW(h, GWL_EXSTYLE) } as u32;
    Some(style & WS_EX_TRANSPARENT != 0)
}
