use crate::{
    cover::{Guard, Spec},
    db::*,
    model::*,
    platform as os,
};
use anyhow::{ensure, Result};
use serde_json::{json, Value};
use std::{
    path::PathBuf,
    sync::{atomic::Ordering::SeqCst, mpsc},
    time::Duration,
};
use tauri::{AppHandle, Emitter, Manager};
pub struct Request {
    pub op: String,
    pub data: Value,
    pub reply: Option<mpsc::Sender<Result<Value, String>>>,
}
pub type Bus = mpsc::Sender<Request>;
pub fn send(app: &AppHandle, op: &str) {
    let _ = app.state::<Bus>().send(Request {
        op: op.into(),
        data: Value::Null,
        reply: None,
    });
}
pub fn show(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}
fn tray(app: &AppHandle, ru: bool, blocked: bool, p: &Prefs, rest: bool, mini: bool) {
    use tauri::menu::{Menu, MenuItem};
    let Some(tray) = app.tray_by_id("clock") else {
        return;
    };
    let off = p.muted || !p.eyes;
    let icon: &[u8] = if off {
        include_bytes!("../icons/off.png")
    } else if blocked {
        include_bytes!("../icons/pause.png")
    } else {
        include_bytes!("../icons/eye.png")
    };
    if let Ok(img) = tauri::image::Image::from_bytes(icon) {
        let _ = tray.set_icon(Some(img));
    }
    let Ok(m) = Menu::new(app) else { return };
    let add = |key: &str, a: &str, b: &str| {
        if let Ok(item) = MenuItem::with_id(app, key, if ru { a } else { b }, true, None::<&str>) {
            let _ = m.append(&item);
        }
    };
    add("open", "Открыть CarbonClock", "Open CarbonClock");
    if rest {
        add("end", "Закончить отдых", "End break")
    }
    if mini {
        add("mini", "Скрыть мини-режим", "Hide mini timer")
    } else {
        add("mini", "Мини-режим", "Mini timer")
    }
    add("settings", "Расписание", "Schedule");
    if p.muted {
        add("mute", "Включить перерывы", "Enable breaks")
    } else {
        add("mute", "Отключить перерывы", "Disable breaks")
    }
    add("exit", "Выход", "Exit");
    let _ = tray.set_menu(Some(m));
}
pub struct Runtime {
    cloud: crate::cloud::Cloud,
    pub db: Store,
    pub dir: PathBuf,
    pub qa: bool,
    t: Timer,
    mini: bool,
    through: bool,
    guard: Option<Guard>,
    history: u64,
    saved: i64,
    saved_ms: i64,
    error: bool,
    notice: String,
    pending: Option<Backup>,
    startup: bool,
    dark: bool,
    key: String,
}
impl Runtime {
    pub fn new(db: Store, dir: PathBuf, qa: bool) -> Self {
        let now = os::sample();
        let saved = now.tick;
        let mut t = Timer::new(now);
        t.blocked = db.profile.prefs.suppressed(t.last.wall);
        let notice = if db.recovered { "recovered" } else { "" }.to_string();
        Self {
            cloud: crate::cloud::Cloud::new(dir.clone(), qa),
            db,
            dir,
            qa,
            t,
            mini: false,
            through: false,
            guard: None,
            history: 0,
            saved,
            saved_ms: 0,
            error: false,
            notice,
            pending: None,
            startup: !qa && os::startup(None),
            dark: os::dark(),
            key: String::new(),
        }
    }
    fn state(&self) -> Value {
        let p = &self.db.profile.prefs;
        let t = &self.t;
        let next = if t.blocked || p.muted || t.rest.is_some() {
            None
        } else {
            [
                if p.eyes {
                    Some(t.eye_remaining(p))
                } else {
                    None
                },
                if p.pomo && t.running {
                    Some(p.work * MIN - t.work)
                } else {
                    None
                },
            ]
            .into_iter()
            .flatten()
            .min()
        };
        json!({"cloud":self.cloud.state(),"profile":self.db.profile,"running":t.running,"current":t.current,"rest":t.rest,
 "through":self.through,"eyeNext":p.eyes&&next==Some(t.eye_remaining(p))&&!(p.pomo&&t.running&&next==Some(p.work*MIN-t.work)),"longNext":(t.cycles+1)%p.cycles==0,"hidden":t.rest.as_ref().is_some_and(|r|t.last.tick<r.hide_until),"remaining":t.rest.as_ref().map(|r|r.until-t.last.tick),"next":next,"blocked":t.blocked,"mini":self.mini,"ver":t.version,"history":self.history,
 "notice":self.notice,"failed":self.error,"saved":self.saved_ms,"dark":self.dark,"ru":os::russian(&p.lang),"startup":self.startup,"qa":self.qa})
    }
    fn save(
        &mut self,
        closed: Option<&Session>,
        profile: Option<&Profile>,
        delete: Option<&str>,
    ) -> Result<()> {
        if let Err(e) = self.db.save(&self.t, closed, profile, delete) {
            self.guard = None;
            self.t.cancel();
            self.t.pause();
            self.error = true;
            return Err(e);
        }
        self.saved = self.t.last.tick;
        self.saved_ms = self.t.current.as_ref().map_or(0, Session::total);
        self.error = false;
        Ok(())
    }
    fn replace(&mut self, profile: Profile) -> Result<()> {
        profile.validate()?;
        if let Some(c) = &self.t.current {
            ensure!(
                profile
                    .subjects
                    .iter()
                    .any(|s| s.id == c.subject && !s.archived),
                "busy"
            )
        }
        let old = self.db.profile.prefs.clone();
        let p = &profile.prefs;
        if !self.qa && old.hotkey != p.hotkey {
            ensure!(os::hotkey(&self.key, &p.hotkey), "hotkey");
            self.key = p.hotkey.clone();
        }
        self.save(None, Some(&profile), None)?;
        self.t.prefs_changed(&old, p);
        self.t.version += 1;
        Ok(())
    }
    fn command(&mut self, app: &AppHandle, op: &str, d: Value) -> Result<Value> {
        let mut profile = self.db.profile.clone();
        let subject = d["id"].as_str().unwrap_or_default();
        if let Some(version) = d["ver"].as_u64() {
            ensure!(version == self.t.version, "stale")
        }
        if self.error
            && !matches!(
                op,
                "retry"
                    | "exit"
                    | "force"
                    | "get"
                    | "history"
                    | "export"
                    | "end"
                    | "mini"
                    | "reset"
                    | "ack"
            )
        {
            anyhow::bail!("disk")
        }
        match op {
            "get" => return Ok(self.state()),
            "history" => return Ok(json!(self.db.history(false)?)),
            "start" | "switch" | "pause" | "resume" | "stop" => {
                ensure!(self.t.rest.is_none() && !self.t.last.asleep, "busy");
                let before = self.t.clone();
                let mut closed = None;
                match op {
                    "start" | "switch" => {
                        ensure!(
                            self.t.current.is_some() == (op == "switch")
                                && profile
                                    .subjects
                                    .iter()
                                    .any(|s| s.id == subject && !s.archived)
                                && !self
                                    .t
                                    .current
                                    .as_ref()
                                    .is_some_and(|s| s.subject == subject),
                            "invalid"
                        );
                        if op == "switch" {
                            closed = self.t.stop(true)
                        }
                        profile.prefs.selected = subject.to_string();
                        self.t.start(subject.into());
                    }
                    "pause" => {
                        ensure!(self.t.running, "busy");
                        self.t.pause()
                    }
                    "resume" => {
                        ensure!(self.t.current.is_some() && !self.t.running, "busy");
                        self.t.resume()
                    }
                    _ => {
                        ensure!(self.t.current.is_some(), "busy");
                        closed = self.t.stop(false)
                    }
                }
                if self.save(closed.as_ref(), Some(&profile), None).is_err() {
                    self.t = before;
                    self.t.pause();
                    anyhow::bail!("disk")
                }
                if closed.is_some() {
                    self.history += 1
                }
            }
            "profile" => {
                let value: Profile = serde_json::from_value(d["value"].clone())?;
                ensure!(
                    profile
                        .subjects
                        .iter()
                        .all(|s| value.subjects.iter().any(|x| x.id == s.id)),
                    "invalid"
                );
                self.replace(value)?
            }
            "delete" => {
                ensure!(
                    profile
                        .subjects
                        .iter()
                        .any(|s| s.id == subject && s.archived),
                    "invalid"
                );
                self.save(None, None, Some(subject))?;
                self.history += 1
            }
            "mute" => {
                profile.prefs.muted = !profile.prefs.muted;
                self.replace(profile)?
            }
            "through" => self.through = self.mini && !self.through,
            "mini" => {
                self.mini = !self.mini;
                self.through = false;
            }
            "reset" => {
                self.through = false;
                os::mini_pos(app, None);
                self.mini = true
            }
            "open" => show(app),
            "settings" => {
                show(app);
                let _ = app.emit_to("main", "schedule", ());
            }
            "end" => {
                self.guard = None;
                self.t.cancel();
                self.save(None, None, None)?
            }
            "retry" => {
                self.save(None, None, None)?;
                self.t.last = os::sample();
                self.saved = self.t.last.tick;
            }
            "startup" => {
                let v = d["enabled"] == true;
                ensure!(!self.qa && os::startup(Some(v)) == v, "startup");
                self.startup = v
            }
            "ack" => self.notice.clear(),
            "export" => {
                return Ok(serde_json::to_value(
                    self.db.snapshot(String::new(), None)?,
                )?)
            }
            "preview" => {
                let backup: Backup = serde_json::from_value(d)?;
                let meta = json!({"date":backup.created,"count":backup.sessions.len(),"subjects":backup.profile.subjects.len()});
                self.pending = Some(backup);
                return Ok(meta);
            }
            "cloud" => {
                let action = d["action"].as_str().unwrap_or_default();
                if action == "restore" {
                    ensure!(self.t.current.is_none() && self.t.rest.is_none(), "busy")
                }
                self.cloud
                    .action(&self.db, action, d["id"].as_str().unwrap_or_default())?
            }
            "restore" => {
                ensure!(!self.cloud.busy(), "busy");
                ensure!(self.t.current.is_none() && self.t.rest.is_none(), "busy");
                let b = self
                    .pending
                    .take()
                    .ok_or_else(|| anyhow::anyhow!("invalid"))?;
                self.db.restore(b)?;
                self.history += 1;
                let version = self.t.version;
                self.t = Timer::new(os::sample());
                self.t.version = version + 1;
                self.t.blocked = self.db.profile.prefs.suppressed(self.t.last.wall);
                self.notice = "restored".into();
            }
            "cancelImport" => self.pending = None,
            "exit" | "force" => {
                self.guard = None;
                if op == "exit" {
                    let before = self.t.clone();
                    let closed = self.t.stop(false);
                    if self.save(closed.as_ref(), None, None).is_err() {
                        self.t = before;
                        self.t.pause();
                        show(app);
                        anyhow::bail!("disk")
                    }
                }
                app.exit(0);
            }
            _ => anyhow::bail!("invalid"),
        }
        Ok(Value::Null)
    }
    fn advance(&mut self, app: &AppHandle, op: &str) {
        let prev = self.t.version;
        let mut s = os::sample();
        if os::INTERRUPT.swap(false, SeqCst) {
            if self.t.running && s.tick - self.t.last.tick <= 5000 {
                s.asleep = false;
                self.t.advance(s.clone(), &self.db.profile.prefs, true);
            }
            s.asleep = true;
        }
        if os::DISPLAY.swap(false, SeqCst) {
            self.t.cancel();
            self.dark = os::dark();
            let pos = std::fs::read(self.dir.join("position.json"))
                .ok()
                .and_then(|v| serde_json::from_slice(&v).ok());
            os::mini_pos(app, pos);
        }
        let now = s.tick;
        let p = &self.db.profile.prefs;
        if self.t.running
            && now - self.saved > 5000
            && now - self.t.last.tick <= 10000
            && !s.asleep
            && s.elapsed - self.t.last.elapsed - (now - self.t.last.tick) <= 1000
        {
            self.error = true;
            self.t.pause()
        }
        if self.error {
            s.asleep = true
        }
        if self.t.rest.as_ref().is_some_and(|r| now >= r.until)
            && self.guard.as_mut().is_some_and(|g| g.stopped_early())
        {
            self.t.cancel()
        }
        self.t
            .advance(s, p, matches!(op, "pause" | "stop" | "exit"));
        if self.t.rest.is_none() {
            self.guard = None
        }
        if !self.error && (prev != self.t.version || self.t.running && now - self.saved >= 3000) {
            let _ = self.save(None, None, None);
        }
    }
    fn cover(&mut self) {
        let Some(r) = self.t.rest.as_ref() else {
            self.guard = None;
            return;
        };
        let p = &self.db.profile.prefs;
        if self.guard.as_ref().is_none_or(|g| g.id != r.id) {
            let now = os::sample();
            let until = now.tick + p.cover_limit(now.wall, r.until - now.tick);
            if until <= now.tick || now.asleep {
                self.t.cancel();
                return;
            }
            let spec = Spec {
                until,
                hide: r.hide_until,
                dark: if p.theme == "system" {
                    self.dark
                } else {
                    p.theme == "dark"
                },
                ru: os::russian(&p.lang),
                test: self.qa,
            };
            self.guard = Guard::start(r.id.clone(), spec).ok()
        }
        if !self.guard.as_mut().is_some_and(Guard::ping) {
            self.t.cancel();
            self.guard = None;
            let _ = self.save(None, None, None);
        }
    }
    pub fn run(mut self, app: AppHandle, rx: mpsc::Receiver<Request>) {
        let mini = app.get_webview_window("mini").unwrap();
        let pos = std::fs::read(self.dir.join("position.json"))
            .ok()
            .and_then(|v| serde_json::from_slice(&v).ok());
        os::mini_pos(&app, pos);
        if !self.qa {
            let key = &self.db.profile.prefs.hotkey;
            if os::hotkey("", key) {
                self.key = key.clone()
            } else {
                self.notice = "hotkey".into()
            }
        }
        let mut old_menu = None;
        let mut visible = false;

        let mut last_emit = 0;
        let mut old_tip = String::new();
        loop {
            let req = rx.recv_timeout(Duration::from_millis(200)).ok();
            let op = req.as_ref().map_or("", |r| &r.op);
            let previous = self.t.version;
            self.advance(&app, op);
            let moved = os::MOVED.load(SeqCst);
            if visible
                && moved > 0
                && (self.t.last.tick - moved > 350 || matches!(op, "mini" | "exit" | "force"))
            {
                os::MOVED.store(0, SeqCst);
                if let Some(place) = os::placement(&mini) {
                    if let Ok(bytes) = serde_json::to_vec(&place) {
                        let _ = std::fs::write(self.dir.join("position.json"), bytes);
                    }
                }
            }
            if os::EXIT.load(SeqCst) {
                self.guard = None;
                let _ = self.save(None, None, None);
                app.exit(0);
                break;
            }
            let keypress = os::key_pressed();
            if keypress {
                let _ = self.command(&app, "through", Value::Null);
            }
            let changed = req.is_some() || keypress;
            if let Some(req) = req {
                let result = self.command(&app, &req.op, req.data).map_err(|e| {
                    match e.to_string().as_str() {
                        "busy" | "stale" | "startup" | "hotkey" | "disk" => e.to_string(),
                        _ => "invalid".into(),
                    }
                });
                if let Some(reply) = req.reply {
                    let _ = reply.send(result);
                }
            }
            if self.cloud.poll(
                &mut self.db,
                self.t.current.is_none() && self.t.rest.is_none() && !self.error,
                self.t.last.tick,
            ) {
                self.history += 1;
                let version = self.t.version;
                self.t = Timer::new(os::sample());
                self.t.version = version + 1;
                self.t.blocked = self.db.profile.prefs.suppressed(self.t.last.wall);
                self.notice = "restored".into()
            }
            if self.notice == "restored" && !self.qa && self.key != self.db.profile.prefs.hotkey {
                let target = &self.db.profile.prefs.hotkey;
                if os::hotkey(&self.key, target) {
                    self.key = target.clone()
                } else {
                    self.notice = "hotkey".into()
                }
            }
            self.cover();
            let p = &self.db.profile.prefs;
            let ru = os::russian(&p.lang);
            let showing = self.mini && self.t.rest.is_none();
            if visible != showing {
                if showing {
                    let _ = mini.show();
                } else {
                    let _ = mini.hide();
                }
                visible = showing;
            }
            if visible && os::click_through(&mini) != Some(self.through) {
                let _ = mini.set_ignore_cursor_events(self.through);
            }
            let menu = (
                ru,
                self.t.blocked,
                p.eyes,
                p.muted,
                self.t.rest.is_some(),
                self.mini,
            );
            if Some(menu) != old_menu {
                tray(
                    &app,
                    ru,
                    self.t.blocked,
                    p,
                    self.t.rest.is_some(),
                    self.mini,
                );
                old_menu = Some(menu)
            }
            if changed || previous != self.t.version || self.t.last.tick - last_emit >= 1000 {
                let minutes = (self.t.eye_remaining(p) + MIN - 1) / MIN;
                let tip = if p.muted || !p.eyes {
                    if ru {
                        "Защита глаз выключена"
                    } else {
                        "Eye protection off"
                    }
                    .into()
                } else if self.t.blocked {
                    if ru {
                        "Без перерывов по расписанию"
                    } else {
                        "Scheduled exception"
                    }
                    .into()
                } else if ru {
                    format!("Защита глаз включена · отдых через {minutes} мин")
                } else {
                    format!("Eye protection on · break in {minutes} min")
                };
                if tip != old_tip {
                    if let Some(tray) = app.tray_by_id("clock") {
                        let _ = tray.set_tooltip(Some(&tip));
                    }
                    old_tip = tip;
                }
                if changed
                    || previous != self.t.version
                    || visible
                    || app
                        .get_webview_window("main")
                        .is_some_and(|w| w.is_visible().unwrap_or(false))
                {
                    let _ = app.emit("clock", self.state());
                }
                last_emit = self.t.last.tick;
            }
        }
    }
}
