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
    pub hide: i64,
    pub dark: bool,
    pub ru: bool,
    pub test: bool,
}
pub struct Guard {
    pub id: String,
    child: Child,
}
impl Guard {
    pub fn start(id: String, spec: Spec) -> Result<Self> {
        let child = Command::new(std::env::current_exe()?)
            .arg("--cover")
            .stdin(Stdio::piped())
            .spawn()?;
        let mut g = Self { id, child };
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
    pub fn stopped_early(&mut self) -> bool {
        self.child
            .try_wait()
            .ok()
            .flatten()
            .is_some_and(|s| !s.success())
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
static HEART: AtomicI64 = AtomicI64::new(0);
static DRAW: AtomicI64 = AtomicI64::new(0);
#[no_mangle]
pub extern "C" fn cc_painted() {
    DRAW.store(tick(), SeqCst)
}
extern "C" {
    fn cc_break(end: i64, hide: i64, dark: bool, ru: bool, test: bool);
}
pub fn run() -> Result<()> {
    let mut line = String::new();
    std::io::stdin().read_line(&mut line)?;
    let spec: Spec = serde_json::from_str(&line)?;
    let now = tick();
    ensure!(spec.until > now && spec.until - now <= 7200000, "deadline");
    HEART.store(now, SeqCst);
    cc_painted();
    std::thread::spawn(|| {
        for l in std::io::stdin().lock().lines() {
            if !l.is_ok_and(|l| l == ".") {
                break;
            }
            HEART.store(tick(), SeqCst);
        }
        std::process::exit(3);
    });
    let end = spec.until;
    std::thread::spawn(move || loop {
        let now = tick();
        if now >= end {
            std::process::exit(0)
        }
        if now - HEART.load(SeqCst) > 1800 || now - DRAW.load(SeqCst) > 1800 {
            std::process::exit(3)
        }
        std::thread::sleep(Duration::from_millis(25));
    });
    unsafe { cc_break(end, spec.hide, spec.dark, spec.ru, spec.test) }
    Ok(())
}
