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
pub enum Payload {
    Json(Value),
    Import(Box<Backup>),
}
pub enum Reply {
    Json(Value),
    Export { backup: Box<Backup>, durable_only: bool },
}
pub struct Request {
    pub op: String,
    pub data: Payload,
    pub reply: Option<mpsc::Sender<Result<Reply, String>>>,
}
pub type Bus = mpsc::Sender<Request>;
pub fn send(app: &AppHandle, op: &str) {
    let _ = app.state::<Bus>().send(Request {
        op: op.into(),
        data: Payload::Json(Value::Null),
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
fn rest_hidden(t: &Timer) -> bool {
    t.rest.as_ref().is_some_and(|r| t.last.tick < r.hide_until)
}
fn rest_end_available(t: &Timer) -> bool {
    t.rest.is_some() && !rest_hidden(t)
}
fn scheduled_pause(t: &Timer, p: &Prefs) -> bool {
    t.blocked && !p.muted && (p.eyes || p.pomo)
}
fn tray_tip(t: &Timer, p: &Prefs, ru: bool, failed: bool) -> String {
    if failed {
        return if ru {
            "Сохранение приостановлено — откройте CarbonClock"
        } else {
            "Saving stopped — open CarbonClock"
        }
        .into();
    }
    if let Some(r) = &t.rest {
        let seconds = ((r.until - t.last.tick).max(0) + 999) / 1000;
        let time = format!("{:02}:{:02}", seconds / 60, seconds % 60);
        let label = match (ru, r.pomo, r.long) {
            (true, true, true) => "Длинный перерыв",
            (true, true, false) => "Перерыв",
            (true, false, _) => "Отдых для глаз",
            (false, true, true) => "Long break",
            (false, true, false) => "Break",
            (false, false, _) => "Eye break",
        };
        return if ru {
            format!("{label} — осталось {time}")
        } else {
            format!("{label} — {time} remaining")
        };
    }
    if scheduled_pause(t, p) {
        return if ru {
            "Без перерывов по расписанию"
        } else {
            "Scheduled exception"
        }
        .into();
    }
    if !p.muted && p.pomo && t.running && (!p.eyes || p.work * MIN - t.work <= t.eye_remaining(p)) {
        let minutes = ((p.work * MIN - t.work).max(0) + MIN - 1) / MIN;
        return if ru { format!("Помодоро — перерыв через {minutes} мин") }
            else { format!("Pomodoro — break in {minutes} min") };
    }
    if p.muted || !p.eyes {
        return if ru {
            "Защита глаз выключена"
        } else {
            "Eye protection off"
        }
        .into();
    }
    let minutes = (t.eye_remaining(p).max(0) + MIN - 1) / MIN;
    if ru {
        format!("Защита глаз включена — отдых через {minutes} мин")
    } else {
        format!("Eye protection on — break in {minutes} min")
    }
}
fn tray(app: &AppHandle, ru: bool, paused: bool, p: &Prefs, end_available: bool, mini: bool) {
    use tauri::menu::{Menu, MenuItem};
    let Some(tray) = app.tray_by_id("clock") else {
        return;
    };
    let off = p.muted || !p.eyes;
    let icon: &[u8] = if paused {
        include_bytes!("../icons/pause.png")
    } else if off {
        include_bytes!("../icons/off.png")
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
    if end_available {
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
    pending: Option<PendingImport>,
    startup: bool,
    dark: bool,
    key: String,
    capture_hotkey_until: i64,
}
impl Runtime {
    pub fn new(db: Store, dir: PathBuf, qa: bool) -> Self {
        let now = os::sample();
        let saved = now.tick;
        let mut t = Timer::new(now);
        t.blocked = db.profile.prefs.suppressed(t.last.wall);
        let startup_state = if qa { Ok(false) } else { os::startup(None) };
        let notice = if db.recovered { "recovered" } else if startup_state.is_err() { "startup" } else { "" }.to_string();
        Self {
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
            startup: startup_state.unwrap_or(false),
            dark: os::dark(),
            key: String::new(),
            capture_hotkey_until: 0,
        }
    }
    fn state(&self) -> Value {
        let p = &self.db.profile.prefs;
        let t = &self.t;
        let next = if self.error || t.blocked || p.muted || t.rest.is_some() {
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
        json!({"profile":self.db.profile,"running":t.running,"current":t.current,"rest":t.rest,
 "through":self.through,"eyeNext":p.eyes&&next==Some(t.eye_remaining(p))&&!(p.pomo&&t.running&&next==Some(p.work*MIN-t.work)),"longNext":(t.cycles+1)%p.cycles==0,"hidden":rest_hidden(t),"remaining":t.rest.as_ref().map(|r|r.until-t.last.tick),"next":next,"blocked":t.blocked,"mini":self.mini,"ver":t.version,"history":self.history,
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
    fn reserve_hotkey(&self, target: &str) -> Result<Option<Hotkey>> {
        if self.qa {
            return Ok(None);
        }
        let target = Hotkey::parse(target).ok_or_else(|| anyhow::anyhow!("hotkey"))?;
        if Hotkey::parse(&self.key) == Some(target) {
            return Ok(None);
        }
        ensure!(os::register_hotkey(target), "hotkey");
        Ok(Some(target))
    }
    fn release_reservation(&mut self, reserved: Option<Hotkey>) {
        if let Some(key) = reserved {
            if !os::unregister_hotkey(key) {
                self.notice = "hotkey".into();
            }
        }
    }
    fn finish_hotkey(&mut self, target: &str, reserved: Option<Hotkey>) {
        if self.qa {
            return;
        }
        let mut released = true;
        if reserved.is_some() {
            if let Some(old) = Hotkey::parse(&self.key) {
                released = os::unregister_hotkey(old);
            }
        }
        self.key = target.into();
        if !released {
            self.notice = "hotkey".into();
        } else if self.notice == "hotkey" {
            self.notice.clear();
        }
    }
    fn replace(&mut self, mut profile: Profile) -> Result<()> {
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
        let requested_hotkey = old.hotkey != profile.prefs.hotkey;
        // The effective legacy chord and explicit spelling are equivalent.
        // Keep canonical backup bytes and revision unchanged for a no-op.
        if Hotkey::parse(&old.hotkey) == Hotkey::parse(&profile.prefs.hotkey) {
            profile.prefs.hotkey.clone_from(&old.hotkey);
        }
        let p = &profile.prefs;
        let reserved = if requested_hotkey {
            self.reserve_hotkey(&p.hotkey)?
        } else {
            None
        };
        if let Err(e) = self.save(None, Some(&profile), None) {
            self.release_reservation(reserved);
            return Err(e);
        }
        if requested_hotkey {
            self.finish_hotkey(&p.hotkey, reserved);
        }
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
                    | "through"
                    | "mini"
                    | "reset"
                    | "export"
                    | "end"
                    | "ack"
                    | "open"
                    | "cancelImport"
                    | "hotkeyCapture"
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
                ensure!(d["history"].as_u64() == Some(self.history), "stale");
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
            "through" => {
                if self.mini && !self.through { ensure!(self.qa || !self.key.is_empty(), "hotkey"); }
                self.through = self.mini && !self.through;
            }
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
                ensure!(!rest_hidden(&self.t), "busy");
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
                ensure!(!self.qa && os::startup(Some(v)) == Ok(v), "startup");
                self.startup = v
            }
            "ack" => self.notice.clear(),
            "hotkeyCapture" => {
                self.capture_hotkey_until = if d["enabled"] == true {
                    self.t.last.tick + 60000
                } else {
                    0
                };
            }
            "restore" => {
                ensure!(self.t.current.is_none() && self.t.rest.is_none(), "busy");
                let token = d["token"].as_str().unwrap_or_default();
                self.pending
                    .as_ref()
                    .ok_or_else(|| anyhow::anyhow!("stale"))?
                    .validate(token, self.db.rev)?;
                let target = self
                    .pending
                    .as_ref()
                    .unwrap()
                    .backup()
                    .profile
                    .prefs
                    .hotkey
                    .clone();
                let reserved = self.reserve_hotkey(&target)?;
                let backup = self.pending.take().unwrap().into_backup();
                if let Err(e) = self.db.restore(backup) {
                    self.release_reservation(reserved);
                    if e.to_string() == "stale" {
                        return Err(e);
                    }
                    return Err(e.context("disk"));
                }
                self.finish_hotkey(&target, reserved);
                self.history += 1;
                let version = self.t.version;
                self.t = Timer::new(os::sample());
                self.t.version = version + 1;
                self.t.blocked = self.db.profile.prefs.suppressed(self.t.last.wall);
                self.notice = "restored".into();
            }
            "cancelImport" => {
                let token = d["token"].as_str().unwrap_or_default();
                if self
                    .pending
                    .as_ref()
                    .is_some_and(|p| p.matches_token(token))
                {
                    self.pending = None;
                }
            }
            "exit" | "force" => {
                self.guard = None;
                if op == "exit" {
                    let before = self.t.clone();
                    let closed = self.t.stop(false);
                    if self.save(closed.as_ref(), None, None).is_err() {
                        self.t = before;
                        self.t.cancel();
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
    fn request(&mut self, app: &AppHandle, op: &str, data: Payload) -> Result<Reply> {
        match (op, data) {
            ("export", Payload::Json(_)) => {
                let durable_only = self.error;
                if !durable_only && self.t.current.is_some() {
                    self.save(None, None, None).map_err(|_| anyhow::anyhow!("disk"))?;
                }
                Ok(Reply::Export { backup: Box::new(self.db.snapshot(String::new(), None)?), durable_only })
            }
            ("preview", Payload::Import(backup)) => {
                ensure!(!self.error, "disk");
                let pending = PendingImport::new(*backup, self.db.rev);
                let backup = pending.backup();
                let meta = json!({"date":backup.created,"count":backup.sessions.len(),"subjects":backup.profile.subjects.len(),"token":pending.token()});
                self.pending = Some(pending);
                Ok(Reply::Json(meta))
            }
            ("preview", _) | (_, Payload::Import(_)) => anyhow::bail!("invalid"),
            (_, Payload::Json(value)) => self.command(app, op, value).map(Reply::Json),
        }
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
        if os::APPEARANCE.swap(false, SeqCst) { self.dark = os::dark(); }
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
            && !self.guard.as_mut().is_some_and(Guard::confirmed_complete)
        {
            if self.guard.as_mut().is_none_or(Guard::failed) { self.notice = "cover".into(); }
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
        if self.error {
            self.guard = None;
            self.t.cancel();
            return;
        }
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
                eye: r.eye,
                accent: match (if p.theme == "system" { self.dark } else { p.theme == "dark" }, p.accent.as_str()) {
                    (true,"mist") => 0xb89ae7, (true,"steel") => 0x8dbce9, (true,"brick") => 0xf0a08d, (true,"mint") => 0x9ad5cc,
                    (false,"mist") => 0x644e7a, (false,"steel") => 0x315c7e, (false,"brick") => 0x8d3f37, (false,"mint") => 0x28665e,
                    (true,_) => 0xf5e44c, (false,_) => 0x74561d,
                },
            };
            self.guard = Guard::start(r.id.clone(), spec).ok()
        }
        if !self.guard.as_mut().is_some_and(Guard::ping) {
            if self.guard.as_mut().is_none_or(Guard::failed) { self.notice = "cover".into(); }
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
            if Hotkey::parse(key).is_some_and(os::register_hotkey) {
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
                let closed = self.t.stop(false);
                let _ = self.save(closed.as_ref(), None, None);
                app.exit(0);
                break;
            }
            let keypress = os::key_pressed(Hotkey::parse(&self.key));
            if keypress {
                let capturing = self.capture_hotkey_until > self.t.last.tick
                    && app
                        .get_webview_window("main")
                        .is_some_and(|w| w.is_focused().unwrap_or(false));
                if capturing {
                    let _ = app.emit_to("main", "hotkey-captured", &self.key);
                } else {
                    self.capture_hotkey_until = 0;
                    let _ = self.command(&app, "through", Value::Null);
                }
            }
            let changed = req.is_some() || keypress;
            if let Some(req) = req {
                let result = self.request(&app, &req.op, req.data).map_err(|e| {
                    match e.to_string().as_str() {
                        "busy" | "stale" | "startup" | "hotkey" | "disk" => e.to_string(),
                        _ => "invalid".into(),
                    }
                });
                if let Some(reply) = req.reply {
                    let _ = reply.send(result);
                }
            }
            self.cover();
            let p = &self.db.profile.prefs;
            let ru = os::russian(&p.lang);
            let showing = self.mini && self.t.rest.is_none();
            if visible != showing {
                let result = if showing { mini.show() } else { mini.hide() };
                if result.is_ok() { visible = showing; }
            }
            if visible && os::click_through(&mini) != Some(self.through) {
                if mini.set_ignore_cursor_events(self.through).is_err() {
                    self.through = os::click_through(&mini).unwrap_or(false);
                    self.notice = "mini".into();
                }
            }
            let paused = self.error || self.notice == "cover" || self.t.rest.is_some() || scheduled_pause(&self.t, p);
            let end_available = rest_end_available(&self.t);
            let menu = (ru, paused, p.eyes, p.muted, end_available, self.mini);
            if Some(menu) != old_menu {
                tray(&app, ru, paused, p, end_available, self.mini);
                old_menu = Some(menu)
            }
            if changed || previous != self.t.version || self.t.last.tick - last_emit >= 1000 {
                let tip = if self.notice == "cover" && !self.error { if ru { "Сбой окна отдыха — откройте CarbonClock".into() } else { "Break window failed — open CarbonClock".into() } } else { tray_tip(&self.t, p, ru, self.error) };
                if tip != old_tip {
                    if let Some(tray) = app.tray_by_id("clock") {
                        if tray.set_tooltip(Some(&tip)).is_ok() { old_tip = tip; }
                    }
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

#[cfg(test)]
mod tray_tests {
    use super::*;
    fn timer() -> Timer {
        Timer::new(Sample {
            tick: 1000,
            elapsed: 1000,
            wall: chrono::DateTime::parse_from_rfc3339("2026-01-01T10:00:00+00:00").unwrap(),
            idle: 0,
            asleep: false,
            zone: "test".into(),
        })
    }

    fn rest(t: &mut Timer, pomo: bool, long: bool, hidden: bool) {
        t.rest = Some(Rest {
            id: id(),
            eye: !pomo,
            pomo,
            long,
            until: t.last.tick + 20000,
            eye_until: if pomo { 0 } else { t.last.tick + 20000 },
            pomo_until: if pomo { t.last.tick + 20000 } else { 0 },
            hide_until: if hidden { t.last.tick + 5000 } else { 0 },
            from_work: false,
        });
    }

    #[test]
    fn tray_describes_current_rest_in_both_languages() {
        let mut t = timer();
        let p = Prefs::default();
        assert_eq!(
            tray_tip(&t, &p, false, false),
            "Eye protection on — break in 20 min"
        );
        rest(&mut t, false, false, false);
        assert_eq!(
            tray_tip(&t, &p, true, false),
            "Отдых для глаз — осталось 00:20"
        );
        assert_eq!(
            tray_tip(&t, &p, false, false),
            "Eye break — 00:20 remaining"
        );
        let p = Prefs { eyes: false, ..p };
        rest(&mut t, true, false, false);
        assert_eq!(tray_tip(&t, &p, false, false), "Break — 00:20 remaining");
        rest(&mut t, true, true, false);
        assert_eq!(
            tray_tip(&t, &p, true, false),
            "Длинный перерыв — осталось 00:20"
        );
        t.last.tick += 19501;
        assert_eq!(
            tray_tip(&t, &p, false, false),
            "Long break — 00:01 remaining"
        );
    }

    #[test]
    fn tray_failure_precedes_rest_and_off_and_uses_localized_status() {
        let mut t = timer();
        let p = Prefs::default();
        t.blocked = true;
        assert_eq!(tray_tip(&t, &p, false, false), "Scheduled exception");
        let p = Prefs { muted: true, ..p };
        assert_eq!(tray_tip(&t, &p, true, false), "Защита глаз выключена");
        rest(&mut t, false, false, false);
        assert_eq!(
            tray_tip(&t, &p, false, true),
            "Saving stopped — open CarbonClock"
        );
        assert_eq!(
            tray_tip(&t, &p, true, true),
            "Сохранение приостановлено — откройте CarbonClock"
        );
    }

    #[test]
    fn scheduled_status_requires_an_enabled_reminder() {
        let mut t = timer();
        t.blocked = true;
        let mut p = Prefs {
            eyes: false,
            ..Prefs::default()
        };
        assert!(!scheduled_pause(&t, &p));
        assert_eq!(tray_tip(&t, &p, false, false), "Eye protection off");
        p.pomo = true;
        assert!(scheduled_pause(&t, &p));
        assert_eq!(tray_tip(&t, &p, false, false), "Scheduled exception");
        p.muted = true;
        assert!(!scheduled_pause(&t, &p));
        assert_eq!(tray_tip(&t, &p, false, false), "Eye protection off");
    }

    #[test]
    fn hidden_rest_gates_manual_finish_until_deadline() {
        let mut t = timer();
        assert!(!rest_hidden(&t));
        assert!(!rest_end_available(&t));
        rest(&mut t, false, false, true);
        assert!(rest_hidden(&t));
        assert!(!rest_end_available(&t));
        t.last.tick += 4999;
        assert!(rest_hidden(&t));
        assert!(!rest_end_available(&t));
        t.last.tick += 1;
        assert!(!rest_hidden(&t));
        assert!(rest_end_available(&t));
        t.cancel();
        assert!(!rest_end_available(&t));
        rest(&mut t, true, false, false);
        assert!(rest_end_available(&t));
    }
}
