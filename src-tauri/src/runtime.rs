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
    sync::{atomic::Ordering::SeqCst, mpsc, Arc, Mutex},
    time::Duration,
};
use tauri::{menu::MenuItem, AppHandle, Emitter, Manager};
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
// Source of truth for both the frontend and tray. The bool marks an eye-only
// deadline; a tie goes to Pomodoro, just as when the timer opens the break.
fn next_break(t: &Timer, p: &Prefs) -> Option<(i64, bool)> {
    if t.last.asleep || t.blocked || p.muted || t.rest.is_some() {
        return None;
    }
    if let Some(retry) = t.retry_remaining() { return Some(retry); }
    let eye = (p.eyes && t.eye_counting()).then(|| t.eye_remaining(p));
    let pomo = (p.pomo && t.running).then(|| p.work * MIN - t.work);
    match (eye, pomo) {
        (Some(e), Some(w)) if e < w => Some((e, true)),
        (_, Some(w)) => Some((w, false)),
        (Some(e), None) => Some((e, true)),
        (None, None) => None,
    }
}
fn tray_time(ms: i64) -> String {
    let seconds = (ms.max(0) + 999) / 1000;
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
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
        let time = tray_time(r.until - t.last.tick);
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
    if !t.last.asleep && !t.blocked && !p.muted {
        if let Some((ms, _)) = t.retry_remaining() {
            let time = tray_time(ms);
            return if ru { format!("Повтор перерыва через {time}") }
                else { format!("Retry break in {time}") };
        }
    }
    if let Some((ms, eye)) = next_break(t, p) {
        let time = tray_time(ms);
        return match (ru, eye) {
            (true, true) => format!("Защита глаз — отдых через {time}"),
            (true, false) => format!("Помодоро — перерыв через {time}"),
            (false, true) => format!("Eye protection — break in {time}"),
            (false, false) => format!("Pomodoro — break in {time}"),
        };
    }
    if p.muted {
        return if ru { "Перерывы выключены" } else { "Breaks disabled" }.into();
    }
    if !p.eyes && p.pomo {
        return match (ru, t.current.is_some()) {
            (true, true) => "Помодоро — на паузе",
            (true, false) => "Помодоро — ожидание занятия",
            (false, true) => "Pomodoro — paused",
            (false, false) => "Pomodoro — waiting for activity",
        }.into();
    }
    if !p.eyes {
        return if ru {
            "Защита глаз выключена"
        } else {
            "Eye protection off"
        }
        .into();
    }
    if ru {
        "Защита глаз — экран недоступен".into()
    } else {
        "Eye protection - screen unavailable".into()
    }
}
type TrayMenu = (bool, bool, bool, bool, bool, bool);
fn tray(
    app: &AppHandle,
    (ru, paused, eyes, muted, end_available, mini): TrayMenu,
    tip: &str,
) -> Option<MenuItem<tauri::Wry>> {
    use tauri::menu::Menu;
    let tray = app.tray_by_id("clock")?;
    let off = muted || !eyes;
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
    let m = Menu::new(app).ok()?;
    // Keep a handle to this informational item and update only its text,
    // without replacing the icon/menu while the countdown ticks.
    let status = MenuItem::with_id(app, "break-status", tip, false, None::<&str>).ok()?;
    m.append(&status).ok()?;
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
    if muted {
        add("mute", "Включить перерывы", "Enable breaks")
    } else {
        add("mute", "Отключить перерывы", "Disable breaks")
    }
    add("exit", "Выход", "Exit");
    tray.set_menu(Some(m)).ok()?;
    Some(status)
}
// All Tauri tray/menu setters and visibility queries are synchronous with
// the GUI thread. Do not let its modal native menu stall the monotonic timer.
// The next GUI callback takes the latest frame; no queue of stale countdowns.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct MiniRequest {
    generation: u64,
    showing: bool,
    through: bool,
}
impl MiniRequest {
    fn set(&mut self, showing: bool, through: bool) -> bool {
        if (self.showing, self.through) == (showing, through) {
            false
        } else {
            self.generation = self.generation.wrapping_add(1);
            self.showing = showing;
            self.through = through;
            true
        }
    }
}
struct MiniFeedback {
    request: MiniRequest,
    visible: bool,
    failed_through: Option<bool>,
    position: Option<(i64, Vec<u8>)>,
}
impl MiniFeedback {
    fn correction(&self, request: MiniRequest) -> Option<bool> {
        (self.request == request).then_some(self.failed_through).flatten()
    }
}
// MOVED is cleared when a drag snapshot is requested; that does not make
// the position durable. Retain the newest unsaved token until a successful
// write, including if the user exits before the GUI callback runs.
#[derive(Default)]
struct PositionTracker {
    floor: i64,
    saved: i64,
    pending: Option<i64>,
}
impl PositionTracker {
    fn accepts(&self, moved: i64) -> bool {
        moved >= self.floor && moved > self.saved
    }
    fn request(&mut self, moved: i64) -> bool {
        if self.accepts(moved) && self.pending.is_none_or(|old| moved > old) {
            self.pending = Some(moved);
            true
        } else {
            false
        }
    }
    fn invalidate_before(&mut self, floor: i64) {
        self.floor = self.floor.max(floor);
        self.pending = self.pending.filter(|moved| *moved >= self.floor);
    }
    fn mark_saved(&mut self, moved: i64) {
        if self.accepts(moved) {
            self.saved = moved;
            self.pending = self.pending.filter(|token| *token > moved);
        }
    }
}
struct TrayFrame {
    menu: TrayMenu,
    mini: MiniRequest,
    capture_position: Option<i64>,
    tip: String,
    state: Value,
    force_emit: bool,
}
#[derive(Default)]
struct TrayFrames {
    latest: Option<TrayFrame>,
    scheduled: bool,
}
impl TrayFrames {
    fn offer(&mut self, mut frame: TrayFrame) -> bool {
        if let Some(previous) = &self.latest {
            frame.force_emit |= previous.force_emit;
            frame.capture_position = frame.capture_position.max(previous.capture_position);
        }
        self.latest = Some(frame);
        if self.scheduled {
            false
        } else {
            self.scheduled = true;
            true
        }
    }
    fn take(&mut self) -> Option<TrayFrame> {
        self.scheduled = false;
        self.latest.take()
    }
}
#[derive(Default)]
struct TrayView {
    menu: Option<TrayMenu>,
    status: Option<MenuItem<tauri::Wry>>,
    tip: String,
    status_text: String,
    mini_visible: bool,
}
impl TrayView {
    fn update_mini(&mut self, app: &AppHandle, request: MiniRequest, capture_position: Option<i64>) -> MiniFeedback {
        let mut failed_through = None;
        let mut position = None;
        if let Some(mini) = app.get_webview_window("mini") {
            if let Some(moved) = capture_position {
                position = os::placement(&mini)
                    .and_then(|p| serde_json::to_vec(&p).ok())
                    .map(|bytes| (moved, bytes));
            }
            self.mini_visible = mini.is_visible().unwrap_or(self.mini_visible);
            if self.mini_visible != request.showing {
                let changed = if request.showing { mini.show() } else { mini.hide() };
                if changed.is_ok() {
                    self.mini_visible = mini.is_visible().unwrap_or(request.showing);
                }
            }
            if self.mini_visible && request.showing && os::click_through(&mini) != Some(request.through) {
                let changed = mini.set_ignore_cursor_events(request.through);
                // The native setter may report successful dispatch even when
                // the OS rejected the change. Verify the actual window style.
                let actual = os::click_through(&mini);
                if changed.is_err() || actual != Some(request.through) {
                    failed_through = Some(actual.unwrap_or(false));
                }
            }
        }
        MiniFeedback { request, visible: self.mini_visible, failed_through, position }
    }

    fn update(&mut self, app: &AppHandle, menu: TrayMenu, tip: String) {
        if self.menu != Some(menu) {
            if let Some(status) = tray(app, menu, &tip) {
                self.status = Some(status);
                self.status_text.clone_from(&tip);
                self.menu = Some(menu);
            }
        }
        if self.tip != tip {
            if app.tray_by_id("clock").is_some_and(|tray| tray.set_tooltip(Some(&tip)).is_ok()) {
                self.tip.clone_from(&tip);
            }
        }
        if self.status_text != tip {
            if self.status.as_ref().is_some_and(|status| status.set_text(&tip).is_ok()) {
                self.status_text = tip;
            }
        }
    }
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
        let next = if self.error { None } else { next_break(t, p) };
        json!({"profile":self.db.profile,"running":t.running,"current":t.current,"rest":t.rest,
 "through":self.through,"eyeNext":next.is_some_and(|(_,eye)|eye),"longNext":(t.cycles+1)%p.cycles==0,"hidden":rest_hidden(t),"remaining":t.rest.as_ref().map(|r|r.until-t.last.tick),"next":next.map(|(ms,_)|ms),"blocked":t.blocked,"screenPaused":t.last.asleep,"retrying":t.retry_remaining().is_some(),"mini":self.mini,"ver":t.version,"history":self.history,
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
            // Recover an unavailable startup chord opportunistically without
            // blocking unrelated settings (including disabling breaks).
            self.reserve_hotkey(&p.hotkey).ok().flatten()
        };
        if let Err(e) = self.save(None, Some(&profile), None) {
            self.release_reservation(reserved);
            return Err(e);
        }
        if requested_hotkey || reserved.is_some() {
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
                ensure!(rest_end_available(&self.t), "busy");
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
            "ack" => { if d["notice"].as_str() == Some(self.notice.as_str()) { self.notice.clear(); } },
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
        let display_changed = os::DISPLAY.swap(false, SeqCst);
        let now = s.tick;
        let p = &self.db.profile.prefs;
        if self.error {
            s.asleep = true
        }
        if let Some(r) = self.t.rest.as_ref() {
            let matched = self.guard.as_ref().is_some_and(|g| g.id == r.id);
            let dismissed = matched && self.guard.as_mut().and_then(Guard::exit_code) == Some(3);
            if dismissed {
                self.t.cancel();
            } else if now >= r.until {
                let completed = matched && self.guard.as_mut().is_some_and(|g| g.until >= r.until && g.confirmed_complete());
                if completed {
                    if self.notice == "cover" { self.notice.clear(); }
                    self.t.confirm_rest(s.clone(), p);
                } else if matched && self.guard.as_mut().and_then(Guard::exit_code) == Some(3) {
                    self.t.cancel();
                } else {
                    self.notice = "cover".into();
                    self.t.abort_rest(now);
                }
            } else if display_changed {
                self.t.abort_rest(now);
            }
        }
        if display_changed {
            let pos = std::fs::read(self.dir.join("position.json")).ok()
                .and_then(|v| serde_json::from_slice(&v).ok());
            let app2 = app.clone();
            let _ = app.run_on_main_thread(move || os::mini_pos(&app2, pos));
        }
        self.t
            .advance(s, p, matches!(op, "pause" | "stop" | "exit"));
        if self.t.rest.is_none() {
            self.guard = None;
            if self.notice == "cover" && self.t.retry_remaining().is_none() {
                self.notice.clear();
            }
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
                self.t.abort_rest(now.tick);
                self.guard = None;
                return;
            }
            let spec = Spec {
                until,
                duration_ms: (until - self.t.last.tick).max(0),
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
            // A successful exit can race the sample taken before this call.
            match self.guard.as_mut().and_then(Guard::exit_code) {
                Some(0) if self.guard.as_ref().is_some_and(|g| g.until >= r.until) => return,
                Some(3) => self.t.cancel(),
                _ => {
                    self.notice = "cover".into();
                    self.t.abort_rest(os::tick());
                }
            }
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
        let mut requested_menu = None;
        let tray_view = Arc::new(Mutex::new(TrayView::default()));
        let tray_frames = Arc::new(Mutex::new(TrayFrames::default()));
        let (mini_tx, mini_rx) = mpsc::channel::<MiniFeedback>();
        let mut mini_request = MiniRequest::default();
        let mut position = PositionTracker::default();
        let mut visible = false;

        let mut last_emit = 0;
        loop {
            let req = rx.recv_timeout(Duration::from_millis(200)).ok();
            let op = req.as_ref().map_or("", |r| &r.op);
            let previous = self.t.version;
            // Do not save an older drag snapshot after an explicit reset or
            // repositioning the window for a display change.
            if op == "reset" || os::DISPLAY.load(SeqCst) {
                position.invalidate_before(os::tick());
            }
            self.advance(&app, op);
            let mut mini_changed = mini_request.set(self.mini && self.t.rest.is_none(), self.through);
            while let Ok(feedback) = mini_rx.try_recv() {
                // Even an older completed GUI operation reports actual
                // visibility, but a stale failure must not undo new intent.
                if visible != feedback.visible {
                    visible = feedback.visible;
                    mini_changed = true;
                }
                if let Some(actual) = feedback.correction(mini_request) {
                    mini_changed |= self.through != actual || self.notice != "mini";
                    self.through = actual;
                    self.notice = "mini".into();
                    mini_changed |= mini_request.set(self.mini && self.t.rest.is_none(), self.through);
                }
                if let Some((moved, bytes)) = feedback.position {
                    if position.accepts(moved)
                        && std::fs::write(self.dir.join("position.json"), bytes).is_ok()
                    {
                        position.mark_saved(moved);
                    }
                }
            }
            let moved = os::MOVED.load(SeqCst);
            let exiting = matches!(op, "exit" | "force");
            let mut new_position = false;
            if (visible || exiting) && moved > 0
                && (exiting || self.t.last.tick - moved > 350 || op == "mini")
                && os::MOVED.compare_exchange(moved, 0, SeqCst, SeqCst).is_ok()
            {
                new_position = position.request(moved);
            }
            if exiting {
                if let Some(token) = position.pending {
                    // A final explicit exit cannot wait for an asynchronous
                    // frame. The tray command has already closed its menu.
                    if let Some(place) = os::placement(&mini) {
                        if let Ok(bytes) = serde_json::to_vec(&place) {
                            if std::fs::write(self.dir.join("position.json"), bytes).is_ok() {
                                position.mark_saved(token);
                            }
                        }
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
            // The mini window's native visibility and click-through getters
            // also wait for GUI dispatch. Keep them out of the timer loop.
            mini_changed |= mini_request.set(self.mini && self.t.rest.is_none(), self.through);
            let paused = self.error || self.notice == "cover" || self.t.rest.is_some() || scheduled_pause(&self.t, p);
            let end_available = rest_end_available(&self.t);
            let tip = if self.notice == "cover" && !self.error {
                if let Some((ms, _)) = self.t.retry_remaining() {
                    let time = tray_time(ms);
                    if ru { format!("Сбой окна — повтор через {time}") }
                    else { format!("Break window failed - retry in {time}") }
                } else { tray_tip(&self.t, p, ru, self.error) }
            } else {
                tray_tip(&self.t, p, ru, self.error)
            };
            let menu = (ru, paused, p.eyes, p.muted, end_available, self.mini);
            let force_emit = changed || mini_changed || previous != self.t.version || visible;
            if changed || mini_changed || previous != self.t.version || self.t.last.tick - last_emit >= 1000
                || requested_menu != Some(menu) || new_position
            {
                let frame = TrayFrame { menu, mini: mini_request, capture_position: position.pending, tip, state: self.state(), force_emit };
                let should_schedule = tray_frames.lock()
                    .is_ok_and(|mut frames| frames.offer(frame));
                requested_menu = Some(menu);
                last_emit = self.t.last.tick;
                if should_schedule {
                    let updates = Arc::clone(&tray_frames);
                    let tray_view = Arc::clone(&tray_view);
                    let handle = app.clone();
                    let mini_feedback = mini_tx.clone();
                    if app.run_on_main_thread(move || {
                        // Release the small data lock before the OS calls, so
                        // the timer can publish another frame without waiting.
                        let frame = updates.lock().ok().and_then(|mut frames| frames.take());
                        if let Some(frame) = frame {
                            if let Ok(mut view) = tray_view.lock() {
                                let _ = mini_feedback.send(view.update_mini(&handle, frame.mini, frame.capture_position));
                                view.update(&handle, frame.menu, frame.tip);
                            }
                            if frame.force_emit || handle.get_webview_window("main")
                                .is_some_and(|w| w.is_visible().unwrap_or(false))
                            {
                                let _ = handle.emit("clock", frame.state);
                            }
                        }
                    }).is_err() {
                        if let Ok(mut frames) = tray_frames.lock() {
                            frames.scheduled = false;
                        }
                    }
                }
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
            "Eye protection — break in 20:00"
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
    fn tray_countdown_matches_shared_deadline_and_activity() {
        let mut t = timer();
        let mut p = Prefs::default();
        t.eye = 41_999;
        assert_eq!(next_break(&t, &p), Some((1_158_001, true)));
        assert_eq!(tray_tip(&t, &p, true, false), "Защита глаз — отдых через 19:19");
        t.eye = 1_199_999;
        assert_eq!(tray_tip(&t, &p, false, false), "Eye protection — break in 00:01");
        t.last.idle = MIN;
        assert_eq!(next_break(&t, &p), Some((1,true)));
        t.last.idle = -1;
        assert_eq!(next_break(&t, &p), Some((1,true)));
        t.start(id());
        assert_eq!(next_break(&t, &p), Some((1, true)));
        p.pomo = true;
        t.work = 1_499_999;
        assert_eq!(next_break(&t, &p), Some((1, false)));
        assert_eq!(tray_tip(&t, &p, true, false), "Помодоро — перерыв через 00:01");
        assert_eq!(tray_tip(&t, &p, false, false), "Pomodoro — break in 00:01");
        p.sync_breaks = false;
        t.work = 1_499_000;
        assert_eq!(next_break(&t, &p), Some((1, true)));
        t.last.asleep = true;
        assert_eq!(next_break(&t, &p), None);
    }

    #[test]
    fn stalled_gui_keeps_one_latest_frame_and_preserves_a_forced_event() {
        let mut frames = TrayFrames::default();
        for i in 0..100 {
            let frame = TrayFrame {
                menu: (true, false, true, false, false, i % 2 == 0),
                mini: MiniRequest { generation: i, showing: i % 2 == 0, through: false },
                capture_position: [15, 72].contains(&i).then_some(i as i64),
                tip: format!("countdown {i}"),
                state: json!({"ver":i}),
                force_emit: i == 42,
            };
            assert_eq!(frames.offer(frame), i == 0, "one pending callback only");
        }
        let newest = frames.take().unwrap();
        assert_eq!(newest.tip, "countdown 99");
        assert_eq!(newest.state["ver"], 99);
        assert!(newest.force_emit);
        assert!(!newest.menu.5);
        assert!(!newest.mini.showing);
        assert_eq!(newest.mini.generation, 99);
        assert_eq!(newest.capture_position, Some(72));
        assert!(frames.take().is_none());
        assert!(frames.offer(TrayFrame {
            menu: (false, true, false, true, false, true),
            mini: MiniRequest { generation: 100, showing: true, through: true },
            capture_position: None,
            tip: "off".into(),
            state: json!({"ver":100}),
            force_emit: false,
        }));
        let next = frames.take().unwrap();
        assert!(!next.force_emit);
        assert_eq!(next.state["ver"], 100);
        assert_eq!(next.tip, "off");
    }

    #[test]
    fn pending_drag_remains_available_to_explicit_exit_and_ignores_stale_snapshot() {
        let mut tracker = PositionTracker::default();
        assert!(tracker.request(100));
        // MOVED has now been consumed for GUI dispatch. No feedback yet:
        // exit must still make a final synchronous snapshot of token 100.
        assert_eq!(tracker.pending, Some(100));
        tracker.mark_saved(100);
        assert!(tracker.pending.is_none());
        assert!(!tracker.request(100));

        assert!(tracker.request(120));
        assert!(tracker.request(150));
        tracker.mark_saved(120);
        assert_eq!(tracker.pending, Some(150));
        tracker.invalidate_before(160);
        assert!(tracker.pending.is_none());
        assert!(!tracker.accepts(150));
        tracker.mark_saved(150);
        assert_eq!(tracker.saved, 120);
        assert!(tracker.request(170));
        assert_eq!(tracker.pending, Some(170));
        tracker.mark_saved(170);
        assert!(tracker.pending.is_none());
    }

    #[test]
    fn stale_mini_readback_cannot_undo_rapid_toggle_or_rest_return() {
        let mut request = MiniRequest::default();
        assert!(request.set(true, true));
        let stale = MiniFeedback { request, visible: true, failed_through: Some(false), position: None };
        assert_eq!(stale.correction(request), Some(false));
        // Toggle through twice; the desired booleans are again identical,
        // but the old generation cannot revoke the newer user's request.
        assert!(request.set(true, false));
        assert!(request.set(true, true));
        assert_eq!(stale.correction(request), None);
        let before_rest = MiniFeedback { request, visible: true, failed_through: Some(false), position: None };
        assert!(request.set(false, true));
        assert!(request.set(true, true));
        assert_eq!(before_rest.correction(request), None);
        let current = MiniFeedback { request, visible: true, failed_through: Some(false), position: None };
        assert_eq!(current.correction(request), Some(false));
    }

    #[test]
    fn tray_text_remains_short_enough_for_windows_notifyicon() {
        let t = timer();
        let p = Prefs { interval: 240, ..Prefs::default() };
        assert_eq!(tray_time(240 * MIN), "240:00");
        assert_eq!(tray_time(-1), "00:00");
        for ru in [true, false] {
            for failed in [true, false] {
                assert!(tray_tip(&t, &p, ru, failed).encode_utf16().count() < 128);
            }
        }
    }

    #[test]
    fn tray_failure_precedes_rest_and_off_and_uses_localized_status() {
        let mut t = timer();
        let p = Prefs::default();
        t.blocked = true;
        assert_eq!(tray_tip(&t, &p, false, false), "Scheduled exception");
        let p = Prefs { muted: true, ..p };
        assert_eq!(tray_tip(&t, &p, true, false), "Перерывы выключены");
        assert_eq!(tray_tip(&t, &p, false, false), "Breaks disabled");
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
        assert_eq!(tray_tip(&t, &p, false, false), "Breaks disabled");
    }

    #[test]
    fn pomodoro_without_eye_protection_reports_waiting_or_paused() {
        let mut t = timer();
        let p = Prefs { eyes: false, pomo: true, ..Prefs::default() };
        assert_eq!(tray_tip(&t, &p, true, false), "Помодоро — ожидание занятия");
        assert_eq!(tray_tip(&t, &p, false, false), "Pomodoro — waiting for activity");
        t.start(id());
        t.pause();
        assert_eq!(tray_tip(&t, &p, true, false), "Помодоро — на паузе");
        assert_eq!(tray_tip(&t, &p, false, false), "Pomodoro — paused");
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
