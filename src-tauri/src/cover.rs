use crate::paint_watch::PaintWatch;
use crate::platform::{tick, wide};
use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};
use std::{
    io::{BufRead, Write},
    process::{Child, Command, Stdio},
    ptr::{null, null_mut},
    sync::{
        atomic::{AtomicI64, Ordering::*},
        OnceLock,
    },
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::{JobObjects::*, LibraryLoader::GetModuleHandleW},
    UI::{HiDpi::*, WindowsAndMessaging::*},
};

#[derive(Serialize, Deserialize)]
pub struct Spec {
    pub until: i64,
    #[serde(default)]
    pub duration_ms: i64,
    pub hide: i64,
    pub dark: bool,
    pub ru: bool,
    pub test: bool,
    #[serde(default)]
    pub eye: bool,
    #[serde(default)]
    pub accent: u32,
}
pub struct Guard {
    pub id: String,
    pub until: i64,
    child: Child,
    job: usize,
}
impl Guard {
    pub fn start(id: String, spec: Spec) -> Result<Self> {
        let mut child = Command::new(std::env::current_exe()?)
            .arg("--cover")
            .stdin(Stdio::piped())
            .spawn()?;
        use std::os::windows::io::AsRawHandle;
        let job = unsafe {
            let h = CreateJobObjectW(null(), null());
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if h.is_null()
                || SetInformationJobObject(
                    h,
                    JobObjectExtendedLimitInformation,
                    (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                    std::mem::size_of_val(&info) as _,
                ) == 0
                || AssignProcessToJobObject(h, child.as_raw_handle()) == 0
            {
                let _ = child.kill();
                let _ = child.wait();
                if !h.is_null() {
                    CloseHandle(h);
                }
                anyhow::bail!("guard")
            }
            h as usize
        };
        let mut guard = Self { id, until: spec.until, child, job };
        writeln!(
            guard.child.stdin.as_mut().unwrap(),
            "{}",
            serde_json::to_string(&spec)?
        )?;
        Ok(guard)
    }
    pub fn confirmed_complete(&mut self) -> bool {
        let deadline = std::time::Instant::now() + Duration::from_millis(150);
        loop {
            match self.child.try_wait() {
                Ok(Some(status)) => return status.success(),
                Err(_) => return false,
                Ok(None) if std::time::Instant::now() >= deadline => return false,
                Ok(None) => std::thread::sleep(Duration::from_millis(15)),
            }
        }
    }
    pub fn exit_code(&mut self) -> Option<i32> {
        match self.child.try_wait() {
            Ok(Some(status)) => Some(status.code().unwrap_or(5)),
            Ok(None) => None,
            Err(_) => Some(5),
        }
    }
    pub fn ping(&mut self) -> bool {
        self.child.try_wait().is_ok_and(|status| status.is_none())
            && self
                .child
                .stdin
                .as_mut()
                .is_some_and(|i| i.write_all(b".\n").is_ok())
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.job as _);
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
static SPEC: OnceLock<Spec> = OnceLock::new();
static HEART: AtomicI64 = AtomicI64::new(0);
static PAINT: PaintWatch = PaintWatch::new();
const HOLD_MS: i64 = 3000;
static PRESSED: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
static ESC: AtomicI64 = AtomicI64::new(0);
unsafe extern "system" fn monitor(_: HMONITOR, _: HDC, r: *mut RECT, p: isize) -> i32 {
    (*(p as *mut Vec<RECT>)).push(*r);
    1
}
fn remaining() -> i64 {
    (SPEC.get().unwrap().until - tick() + 999).max(0) / 1000
}
unsafe fn button(h: HWND) -> RECT {
    let mut r = RECT::default();
    GetClientRect(h, &mut r);
    let x = r.right / 2;
    let y = r.bottom / 2;
    let d = GetDpiForWindow(h) as i32;
    RECT {
        left: x - 106 * d / 96,
        right: x + 106 * d / 96,
        top: y + 96 * d / 96,
        bottom: y + 136 * d / 96,
    }
}
unsafe fn paint(h: HWND) {
    let spec = SPEC.get().unwrap();
    let mut ps = PAINTSTRUCT::default();
    let dc = BeginPaint(h, &mut ps);
    let mut r = RECT::default();
    GetClientRect(h, &mut r);
    if dc.is_null() || r.right <= 0 || r.bottom <= 0 {
        std::process::exit(2)
    }
    let mem = CreateCompatibleDC(dc);
    let bitmap = CreateCompatibleBitmap(dc, r.right, r.bottom);
    let original = SelectObject(mem, bitmap);
    let bg = if spec.dark { 0x131110 } else { 0xedefee };
    let fg = if spec.dark { 0xdedad8 } else { 0x292723 };
    let brush = CreateSolidBrush(bg);
    FillRect(mem, &r, brush);
    DeleteObject(brush);
    SetBkMode(mem, TRANSPARENT as i32);
    let dpi = GetDpiForWindow(h) as i32;
    let draw = |txt: &str, dy: i32, size: i32, num: bool, color: u32| {
        let face = wide(if num { "Consolas" } else { "Segoe UI" });
        let f = CreateFontW(
            -size * dpi / 96,
            0,
            0,
            0,
            if num { 600 } else { 400 },
            0,
            0,
            0,
            1,
            0,
            0,
            5,
            0,
            face.as_ptr(),
        );
        let old = SelectObject(mem, f);
        SetTextColor(mem, color);
        let mut rect = r;
        rect.top = dy * dpi / 96;
        rect.bottom += rect.top;
        let ok = DrawTextW(
            mem,
            wide(txt).as_ptr(),
            -1,
            &mut rect,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
        SelectObject(mem, old);
        DeleteObject(f);
        if ok == 0 {
            std::process::exit(2)
        }
    };
    let secs = remaining();
    draw(
        match (spec.eye, spec.ru) {
            (true, true) => "Отдохни от экрана",
            (true, false) => "Rest your eyes",
            (false, true) => "Перерыв",
            (false, false) => "Take a break",
        },
        -71,
        22,
        false,
        fg,
    );
    draw(
        &format!("{:02}:{:02}", secs / 60, secs % 60),
        0,
        72,
        true,
        fg,
    );
    let esc = ESC.load(SeqCst);
    if esc == 0 {
        draw(
            if spec.ru {
                "Для выхода удерживайте Esc 3 с"
            } else {
                "Hold Esc for 3 seconds to exit"
            },
            65,
            14,
            false,
            fg,
        );
    } else {
        let held = (tick() - esc).clamp(0, HOLD_MS);
        let tenths = (HOLD_MS - held + 99) / 100;
        let hint = if spec.ru {
            format!("До выхода  {},{} с", tenths / 10, tenths % 10)
        } else {
            format!("Exiting in {}.{} s", tenths / 10, tenths % 10)
        };
        draw(&hint, 60, 14, false, fg);
        let mut bar = button(h);
        bar.top = r.bottom / 2 + 78 * dpi / 96;
        bar.bottom = bar.top + (4 * dpi / 96).max(2);
        let track = CreateSolidBrush(if spec.dark { 0x383330 } else { 0xcbd0cb });
        FillRect(mem, &bar, track);
        DeleteObject(track);
        bar.right = bar.left + ((bar.right - bar.left) as i64 * held / HOLD_MS) as i32;
        let rgb = if spec.accent == 0 { if spec.dark {0xf5e44c} else {0x74561d} } else { spec.accent };
        let fill = CreateSolidBrush(((rgb & 0xff) << 16) | (rgb & 0xff00) | ((rgb >> 16) & 0xff));
        FillRect(mem, &bar, fill);
        DeleteObject(fill);
    }
    if tick() >= spec.hide {
        let brush = CreateSolidBrush(if spec.dark { 0x282320 } else { 0xdfe4e1 });
        FillRect(mem, &button(h), brush);
        DeleteObject(brush);
        draw(
            if spec.ru {
                "Закончить отдых"
            } else {
                "End break"
            },
            116,
            16,
            false,
            fg,
        );
    }
    if BitBlt(dc, 0, 0, r.right, r.bottom, mem, 0, 0, SRCCOPY) == 0 {
        std::process::exit(2)
    }
    SelectObject(mem, original);
    DeleteObject(bitmap);
    DeleteDC(mem);
    EndPaint(h, &ps);
    PAINT.painted(h as usize, tick());
}
unsafe extern "system" fn procedure(h: HWND, m: u32, w: usize, l: isize) -> isize {
    match m {
        WM_PAINT => {
            paint(h);
            0
        }
        WM_ERASEBKGND => 1,
        WM_CLOSE => std::process::exit(3),
        WM_DISPLAYCHANGE | WM_TIMECHANGE | WM_DPICHANGED => std::process::exit(4),
        WM_ENDSESSION if w != 0 => std::process::exit(4),
        WM_POWERBROADCAST if w as u32 == PBT_APMSUSPEND => std::process::exit(4),
        WM_LBUTTONDOWN | WM_LBUTTONUP => {
            let r = button(h);
            let x = l as i16 as i32;
            let y = (l >> 16) as i16 as i32;
            let inside = tick() >= SPEC.get().unwrap().hide
                && x >= r.left
                && x < r.right
                && y >= r.top
                && y < r.bottom;
            if m == WM_LBUTTONDOWN {
                PRESSED.store(if inside { h as isize } else { 0 }, SeqCst);
            } else if PRESSED.swap(0, SeqCst) == h as isize && inside {
                std::process::exit(3)
            }
            0
        }
        WM_KEYDOWN if w == 27 => {
            // Previous-key-state bit: a repeat must not start a hold after
            // canceled input/focus loss (or an already held key at startup).
            if l & (1isize << 30) == 0 {
                let _ = ESC.compare_exchange(0, tick(), SeqCst, SeqCst);
            }
            0
        }
        // The window can appear midway through a word. Never treat typing as consent to skip.
        WM_KEYDOWN if w == 13 || w == 32 => 0,
        WM_KEYUP | WM_SYSKEYUP if w == 27 => {
            ESC.store(0, SeqCst);
            if m == WM_SYSKEYUP { DefWindowProcW(h, m, w, l) } else { 0 }
        }
        // Interrupted input is never consent to end the break. Cancellation
        // or deactivation may precede a missing button/key release.
        WM_KILLFOCUS | WM_CANCELMODE => {
            PRESSED.store(0, SeqCst);
            ESC.store(0, SeqCst);
            DefWindowProcW(h, m, w, l)
        }
        WM_ACTIVATEAPP if w == 0 => {
            PRESSED.store(0, SeqCst);
            ESC.store(0, SeqCst);
            DefWindowProcW(h, m, w, l)
        }
        _ => DefWindowProcW(h, m, w, l),
    }
}
pub fn run() -> Result<()> {
    let mut line = String::new();
    std::io::stdin().read_line(&mut line)?;
    let spec: Spec = serde_json::from_str(&line)?;
    ensure!(
        spec.until > tick() && spec.until - tick() <= 7200000,
        "deadline"
    );
    let until = spec.until;
    let test = spec.test;
    let duration = if spec.duration_ms > 0 { spec.duration_ms } else { (until-tick()).max(0) };
    let _ = SPEC.set(spec);
    let began = tick();
    HEART.store(began, SeqCst);
    std::thread::spawn(|| {
        for line in std::io::stdin().lock().lines() {
            if !line.is_ok_and(|x| x == ".") {
                break;
            }
            HEART.store(tick(), SeqCst)
        }
        std::process::exit(5)
    });
    std::thread::spawn(move || loop {
        let now = tick();
        if now - HEART.load(SeqCst) > 1800 || !PAINT.healthy(now, began) {
            std::process::exit(5)
        }
        if now >= until {
            std::process::exit(if PAINT.complete(now, until, duration) { 0 } else { 5 })
        }
        std::thread::sleep(Duration::from_millis(25));
    });
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let cls = wide("CarbonClockBreak");
        let instance = GetModuleHandleW(null());
        let wc = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: instance,
            lpszClassName: cls.as_ptr(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..Default::default()
        };
        ensure!(RegisterClassW(&wc) != 0, "register");
        let mut monitors = Vec::<RECT>::new();
        if test {
            monitors.push(RECT {
                left: 50,
                top: 50,
                right: 810,
                bottom: 530,
            })
        } else {
            EnumDisplayMonitors(
                null_mut(),
                null(),
                Some(monitor),
                (&mut monitors as *mut Vec<RECT>) as isize,
            );
        }
        ensure!(!monitors.is_empty(), "monitor");
        PAINT.expected(monitors.len());
        let mut windows = vec![];
        for r in monitors {
            let h = CreateWindowExW(
                if test {
                    0
                } else {
                    WS_EX_TOPMOST | WS_EX_TOOLWINDOW
                },
                cls.as_ptr(),
                wide("CarbonClock Break").as_ptr(),
                WS_POPUP,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            ensure!(!h.is_null(), "window");
            windows.push(h);
        }
        for &h in &windows {
            ShowWindow(h, if test { SW_SHOWNOACTIVATE } else { SW_SHOW });
            UpdateWindow(h);
        }
        let mut msg = MSG::default();
        let mut prev = (-1, false, -1);
        while tick() < until {
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            let esc = ESC.load(SeqCst);
            if esc != 0 && tick() - esc >= HOLD_MS {
                std::process::exit(3)
            }
            let current = (
                remaining(),
                tick() >= SPEC.get().unwrap().hide,
                if esc == 0 { -1 } else { (tick() - esc) / 40 },
            );
            if prev != current {
                for &h in &windows {
                    InvalidateRect(h, null(), 0);
                    UpdateWindow(h);
                }
                prev = current;
            }
            std::thread::sleep(Duration::from_millis(25))
        }
    }
    ensure!(PAINT.complete(tick(), until, duration) && tick()-HEART.load(SeqCst) <= 1800, "cover health");
    Ok(())
}
