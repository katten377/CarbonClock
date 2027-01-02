use crate::paint_watch::PaintWatch;
use crate::platform::tick;
use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};
use std::{
    io::{BufRead, Write},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicI64, Ordering::SeqCst},
    time::Duration,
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
}
impl Guard {
    pub fn start(id: String, spec: Spec) -> Result<Self> {
        let child = Command::new(std::env::current_exe()?)
            .arg("--cover")
            .stdin(Stdio::piped())
            .spawn()?;
        let mut g = Self { id, until: spec.until, child };
        writeln!(
            g.child.stdin.as_mut().unwrap(),
            "{}",
            serde_json::to_string(&spec)?
        )?;
        Ok(g)
    }
    pub fn ping(&mut self) -> bool {
        self.child.try_wait().is_ok_and(|s| s.is_none())
            && self
                .child
                .stdin
                .as_mut()
                .is_some_and(|p| p.write_all(b".\n").is_ok())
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

}
impl Drop for Guard {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
static HEART: AtomicI64 = AtomicI64::new(0);
static PAINT: PaintWatch = PaintWatch::new();
#[no_mangle]
pub extern "C" fn cc_painted(window: usize) { PAINT.painted(window, tick()); }
#[no_mangle]
pub extern "C" fn cc_expected(count: usize) { PAINT.expected(count); }
extern "C" {
    fn cc_break(end: i64, hide: i64, dark: bool, ru: bool, test: bool, eye: bool, accent: u32);
}
pub fn run() -> Result<()> {
    let mut line = String::new();
    std::io::stdin().read_line(&mut line)?;
    let spec: Spec = serde_json::from_str(&line)?;
    let now = tick();
    ensure!(spec.until > now && spec.until - now <= 7200000, "deadline");
    HEART.store(now, SeqCst);
    std::thread::spawn(|| {
        for l in std::io::stdin().lock().lines() {
            if !l.is_ok_and(|l| l == ".") {
                break;
            }
            HEART.store(tick(), SeqCst);
        }
        std::process::exit(5);
    });
    let end = spec.until;
    let duration = if spec.duration_ms > 0 { spec.duration_ms } else { (end-now).max(0) };
    let began = now;
    std::thread::spawn(move || loop {
        let now = tick();
        if now - HEART.load(SeqCst) > 1800 || !PAINT.healthy(now, began) {
            std::process::exit(5)
        }
        if now >= end {
            std::process::exit(if PAINT.complete(now, end, duration) { 0 } else { 5 })
        }
        std::thread::sleep(Duration::from_millis(25));
    });
    unsafe { cc_break(end, spec.hide, spec.dark, spec.ru, spec.test, spec.eye, spec.accent) }
    anyhow::bail!("cover ended early")
}
