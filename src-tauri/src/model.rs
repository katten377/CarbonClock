use anyhow::{ensure, Result};
use chrono::{DateTime, Datelike, FixedOffset, Local, NaiveDate, Timelike};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use uuid::Uuid;
pub fn id() -> String {
    Uuid::new_v4().to_string()
}
pub const MIN: i64 = 60000;
#[derive(Clone, Serialize, Deserialize, Debug, Default)]
pub struct Subject {
    pub id: String,
    pub name: String,
    pub color: String,
    pub daily: i64,
    pub weekly: i64,
    pub archived: bool,
}
#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Rule {
    pub id: String,
    pub name: String,
    pub days: Vec<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date: Option<NaiveDate>,
    pub start: i64,
    pub end: i64,
    pub enabled: bool,
}
// Preserve the original single-letter value in schema-1 backups. Interpret
// it as Ctrl+Alt+letter without rewriting/checksumming it during deserialization.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Hotkey {
    pub modifiers: u8,
    pub key: u8,
}
impl Hotkey {
    pub const CTRL: u8 = 1;
    pub const ALT: u8 = 2;
    pub const SHIFT: u8 = 4;
    pub fn parse(raw: &str) -> Option<Self> {
        if raw.len() == 1 && raw.as_bytes()[0].is_ascii_uppercase() {
            return Some(Self {
                modifiers: Self::CTRL | Self::ALT,
                key: raw.as_bytes()[0],
            });
        }
        let (prefix, letter) = raw.rsplit_once('+')?;
        let modifiers = match prefix {
            "Ctrl" => Self::CTRL,
            "Alt" => Self::ALT,
            "Shift" => Self::SHIFT,
            "Ctrl+Alt" => Self::CTRL | Self::ALT,
            "Ctrl+Shift" => Self::CTRL | Self::SHIFT,
            "Alt+Shift" => Self::ALT | Self::SHIFT,
            "Ctrl+Alt+Shift" => Self::CTRL | Self::ALT | Self::SHIFT,
            _ => return None,
        };
        let key = if letter.len() == 1
            && (letter.as_bytes()[0].is_ascii_uppercase() || letter.as_bytes()[0].is_ascii_digit())
        {
            letter.as_bytes()[0]
        } else {
            // Stable virtual-key values shared by the Windows and Carbon adapters.
            match letter {
                "Backspace" => 0x08,
                "Enter" => 0x0d,
                "Space" => 0x20,
                "PageUp" => 0x21,
                "PageDown" => 0x22,
                "End" => 0x23,
                "Home" => 0x24,
                "Left" => 0x25,
                "Up" => 0x26,
                "Right" => 0x27,
                "Down" => 0x28,
                "Insert" => 0x2d,
                "Delete" => 0x2e,
                "F1" => 0x70,
                "F2" => 0x71,
                "F3" => 0x72,
                "F4" => 0x73,
                "F5" => 0x74,
                "F6" => 0x75,
                "F7" => 0x76,
                "F8" => 0x77,
                "F9" => 0x78,
                "F10" => 0x79,
                "F11" => 0x7a,
                _ => return None,
            }
        };
        // Shift alone is safe only with function keys (not ordinary typing or
        // text selection). Never capture system-close/system-menu/SAS chords.
        if modifiers == Self::SHIFT && !(0x70..=0x7a).contains(&key)
            || modifiers & Self::ALT != 0 && matches!(key, 0x73 | 0x20)
            || modifiers & (Self::CTRL | Self::ALT) == (Self::CTRL | Self::ALT) && key == 0x2e
        {
            return None;
        }
        Some(Self { modifiers, key })
    }
    pub fn registration_id(self) -> i32 {
        0x1000 + ((self.modifiers as i32) << 8) + self.key as i32
    }
}
#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct Prefs {
    pub theme: String,
    pub accent: String,
    pub lang: String,
    pub pomo: bool,
    // Omit the default to preserve the checksum of pre-0.3 backups.
    #[serde(skip_serializing_if = "enabled")]
    pub sync_breaks: bool,
    pub work: i64,
    pub short: i64,
    pub long: i64,
    pub cycles: i64,
    pub auto_resume: bool,
    pub eyes: bool,
    pub interval: i64,
    pub seconds: i64,
    pub show_end: bool,
    pub muted: bool,
    pub rules: Vec<Rule>,
    pub opacity: u8,
    pub title: bool,
    pub through: bool,
    pub hotkey: String,
    pub remember: bool,
    pub period: String,
    pub filter: Option<Vec<String>>,
    pub selected: String,
}
fn enabled(value: &bool) -> bool {
    *value
}
impl Default for Prefs {
    fn default() -> Self {
        Self {
            theme: "system".into(),
            accent: "amber".into(),
            lang: "auto".into(),
            pomo: false,
            sync_breaks: true,
            work: 25,
            short: 5,
            long: 15,
            cycles: 4,
            auto_resume: false,
            eyes: true,
            interval: 20,
            seconds: 20,
            show_end: true,
            muted: false,
            rules: vec![],
            opacity: 90,
            title: true,
            through: false,
            hotkey: "M".into(),
            remember: false,
            period: "week".into(),
            filter: None,
            selected: String::new(),
        }
    }
}
#[derive(Clone, Serialize, Deserialize, Default, Debug)]
pub struct Profile {
    pub subjects: Vec<Subject>,
    pub prefs: Prefs,
}
pub(crate) fn valid_id(x: &str) -> bool {
    Uuid::parse_str(x).is_ok()
}
pub(crate) fn valid_timestamp(ms: i64) -> bool {
    DateTime::from_timestamp_millis(ms).is_some_and(|t| (1..=9999).contains(&t.year()))
}
impl Profile {
    pub fn validate(&self) -> Result<()> {
        let p = &self.prefs;
        ensure!(
            ["light", "dark", "system"].contains(&p.theme.as_str())
                && ["amber", "mist", "brick", "steel", "mint"].contains(&p.accent.as_str())
                && ["auto", "ru", "en"].contains(&p.lang.as_str()),
            "invalid"
        );
        ensure!(
            (1..=240).contains(&p.interval)
                && (5..=600).contains(&p.seconds)
                && (1..=240).contains(&p.work)
                && (1..=120).contains(&p.short)
                && (1..=120).contains(&p.long)
                && (1..=20).contains(&p.cycles)
                && p.opacity <= 100,
            "invalid"
        );
        ensure!(
            Hotkey::parse(&p.hotkey).is_some()
                && ["day", "week", "month", "year", "range"].contains(&p.period.as_str()),
            "invalid"
        );
        let mut ids = HashSet::new();
        for s in &self.subjects {
            ensure!(
                valid_id(&s.id)
                    && ids.insert(&s.id)
                    && !s.name.trim().is_empty()
                    && s.name.chars().count() <= 120
                    && (0..=1440).contains(&s.daily)
                    && (0..=10080).contains(&s.weekly),
                "invalid"
            );
            ensure!(
                s.color.is_empty()
                    || (s.color.starts_with('#')
                        && s.color.len() == 7
                        && s.color[1..].bytes().all(|v| v.is_ascii_hexdigit())),
                "invalid"
            );
        }
        for r in &p.rules {
            ensure!(
                valid_id(&r.id)
                    && ids.insert(&r.id)
                    && (r.date.is_some() == r.days.is_empty())
                    && r.date.is_none_or(|d| (1..=9999).contains(&d.year()))
                    && r.days.iter().all(|d| *d < 7)
                    && r.start != r.end
                    && (0..1440).contains(&r.start)
                    && (0..1440).contains(&r.end)
                    && r.name.chars().count() <= 120,
                "invalid"
            )
        }
        Ok(())
    }
}
impl Prefs {
    #[cfg(test)]
    pub fn blocked(&self, day: u32, m: i64) -> bool {
        self.blocked_on(day, m, None)
    }
    fn blocked_on(&self, day: u32, m: i64, date: Option<NaiveDate>) -> bool {
        self.rules.iter().filter(|r| r.enabled).any(|r| {
            let (today, yesterday) = match r.date {
                Some(target) => (
                    date == Some(target),
                    date.and_then(|d| d.pred_opt()) == Some(target),
                ),
                None => (r.days.contains(&day), r.days.contains(&((day + 6) % 7))),
            };
            if r.start < r.end {
                today && m >= r.start && m < r.end
            } else {
                (today && m >= r.start) || (yesterday && m < r.end)
            }
        })
    }
    pub fn cover_limit(&self, t: DateTime<FixedOffset>, max_ms: i64) -> i64 {
        if self.rules.is_empty() {
            return max_ms;
        }
        if self.suppressed(t) {
            return 0;
        }
        let mut d = MIN - t.timestamp_millis().rem_euclid(MIN);
        while d <= max_ms {
            let local = (t + chrono::Duration::milliseconds(d))
                .with_timezone(&Local)
                .fixed_offset();
            if self.suppressed(local) {
                return d;
            }
            d += MIN;
        }
        max_ms
    }
    pub fn suppressed(&self, t: DateTime<FixedOffset>) -> bool {
        self.blocked_on(
            t.weekday().num_days_from_monday(),
            (t.hour() * 60 + t.minute()) as i64,
            Some(t.date_naive()),
        )
    }
}
#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Segment {
    pub id: String,
    pub date: String,
    pub start: i64,
    pub end: i64,
    pub ms: i64,
    pub offset: i32,
    pub zone: String,
}
#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Session {
    pub id: String,
    pub subject: String,
    pub start: i64,
    pub end: i64,
    pub recovered: bool,
    pub segments: Vec<Segment>,
}
impl Session {
    pub fn new(subject: String, now: i64) -> Self {
        Self {
            id: id(),
            subject,
            start: now,
            end: now,
            recovered: false,
            segments: vec![],
        }
    }
    pub fn total(&self) -> i64 {
        self.segments.iter().map(|s| s.ms).sum()
    }
    pub fn validate(&self, subjects: &HashSet<&str>, ids: &mut HashSet<String>) -> Result<()> {
        ensure!(
            subjects.contains(self.subject.as_str())
                && valid_id(&self.id)
                && ids.insert(self.id.clone())
                && valid_timestamp(self.start)
                && valid_timestamp(self.end),
            "invalid"
        );
        for s in &self.segments {
            let off = FixedOffset::east_opt(s.offset).ok_or_else(|| anyhow::anyhow!("invalid"))?;
            let date = NaiveDate::parse_from_str(&s.date, "%Y-%m-%d")?;
            ensure!(
                valid_id(&s.id)
                    && (1..=9999).contains(&date.year())
                    && s.date == date.format("%Y-%m-%d").to_string()
                    && ids.insert(s.id.clone())
                    && (1..=86400000).contains(&s.ms)
                    && s.end.checked_sub(s.start) == Some(s.ms)
                    && s.zone.len() <= 256,
                "invalid"
            );
            for t in [s.start, s.end - 1] {
                ensure!(
                    DateTime::from_timestamp_millis(t).map(|t| t.with_timezone(&off).date_naive())
                        == Some(date),
                    "invalid"
                )
            }
        }
        Ok(())
    }
    // The monotonic delta owns duration. UTC and offset only place it on the calendar.
    fn append(&mut self, mut t: DateTime<FixedOffset>, mut delta: i64, join: bool, zone: &str) {
        while delta > 0 {
            let ms = delta.min(
                86400000
                    - i64::from(t.time().num_seconds_from_midnight()) * 1000
                    - i64::from(t.timestamp_subsec_millis()),
            );
            let date = t.date_naive().to_string();
            let start = t.timestamp_millis();
            let offset = t.offset().local_minus_utc();
            let last = self.segments.last_mut().filter(|s| {
                join && s.date == date && s.offset == offset && s.zone == zone && s.end == start
            });
            if let Some(s) = last {
                s.ms += ms;
                s.end += ms
            } else {
                self.segments.push(Segment {
                    id: id(),
                    start,
                    end: start + ms,
                    ms,
                    date,
                    offset,
                    zone: zone.to_string(),
                })
            }
            self.end = start + ms;
            t += chrono::Duration::milliseconds(ms);
            delta -= ms;
        }
    }
}
#[derive(Clone, Debug, Serialize)]
pub struct Rest {
    pub id: String,
    pub eye: bool,
    pub pomo: bool,
    pub long: bool,
    pub until: i64,
    pub eye_until: i64,
    pub pomo_until: i64,
    pub hide_until: i64,
    pub from_work: bool,
}
#[derive(Clone, Debug)]
pub struct Sample {
    pub tick: i64,
    pub elapsed: i64,
    pub wall: DateTime<FixedOffset>,
    pub idle: i64,
    pub asleep: bool,
    pub zone: String,
}
impl Sample {
    pub fn local(tick: i64, elapsed: i64, idle: i64, asleep: bool, zone: String) -> Self {
        Self {
            tick,
            elapsed,
            wall: Local::now().fixed_offset(),
            idle,
            asleep,
            zone,
        }
    }
}
#[derive(Clone)]
pub struct Timer {
    pub current: Option<Session>,
    pub running: bool,
    pub rest: Option<Rest>,
    pub work: i64,
    pub eye: i64,
    pub cycles: i64,
    pub blocked: bool,
    pub last: Sample,
    pub retry_at: i64,
    pending: Option<Rest>,
    eye_at_rest: i64,
    failures: u32,
    pub version: u64,
    join: bool,
    anchor: DateTime<FixedOffset>,
}
impl Timer {
    pub fn new(s: Sample) -> Self {
        Self {
            current: None,
            running: false,
            rest: None,
            work: 0,
            eye: 0,
            cycles: 0,
            blocked: false,
            retry_at: 0,
            pending: None,
            eye_at_rest: 0,
            failures: 0,
            version: 0,
            join: false,
            anchor: s.wall,
            last: s,
        }
    }
    pub fn start(&mut self, subject: String) {
        self.current = Some(Session::new(subject, self.last.wall.timestamp_millis()));
        self.resume()
    }
    pub fn resume(&mut self) {
        if self.current.is_some() && self.rest.is_none() {
            self.running = true;
            self.anchor = self.last.wall;
            self.join = false;
            self.version += 1
        }
    }
    pub fn pause(&mut self) {
        self.running = false;
        if let Some(r) = self.pending.as_mut() { r.from_work = false; }
        self.join = false;
        self.version += 1
    }
    pub fn stop(&mut self, switching: bool) -> Option<Session> {
        self.pause();
        if !switching {
            self.work = 0;
            self.cycles = 0;
            if let Some(r) = self.pending.as_mut() { r.pomo = false; }
            if self.pending.as_ref().is_some_and(|r| !r.eye) {
                self.pending = None;
                self.retry_at = 0;
                self.failures = 0;
            }
        }
        self.current.take()
    }
    pub fn cancel(&mut self) {
        self.pending = None;
        self.retry_at = 0;
        self.failures = 0;
        self.eye_at_rest = 0;
        if self.rest.take().is_some() { self.pause() }
    }
    // A native cover request is not evidence that a rest happened.
    pub fn abort_rest(&mut self, now: i64) {
        if let Some(r) = self.rest.take() {
            self.eye = self.eye.max(self.eye_at_rest);
            self.pause();
            self.pending = Some(r);
            self.failures = self.failures.saturating_add(1);
            let delay = 30_000_i64 * (1_i64 << (self.failures - 1).min(4));
            self.retry_at = now.saturating_add(delay.min(300_000));
        }
    }
    pub fn retry_remaining(&self) -> Option<(i64, bool)> {
        self.pending.as_ref().map(|r| ((self.retry_at - self.last.tick).max(0), !r.pomo))
    }
    pub fn reset(&mut self) {
        self.cancel();
        self.work = 0;
        self.eye = 0
    }
    pub fn prefs_changed(&mut self, old: &Prefs, p: &Prefs) {
        if p.muted != old.muted {
            self.reset();
            self.cycles = 0
        }
        if p.pomo != old.pomo || p.work != old.work || p.cycles != old.cycles {
            self.work = 0;
            self.cycles = 0
        }
        if p.eyes != old.eyes || p.interval != old.interval {
            self.eye = 0;
            self.eye_at_rest = 0;
            if let Some(r) = self.pending.as_mut() { r.eye = false; }
        }
        if p.pomo != old.pomo || p.work != old.work || p.cycles != old.cycles {
            if let Some(r) = self.pending.as_mut() { r.pomo = false; }
        }
        if self.pending.as_ref().is_some_and(|r| !r.eye && !r.pomo) {
            self.pending = None;
            self.retry_at = 0;
            self.failures = 0;
        }
        if let Some(r) = self.rest.as_mut() {
            let old_cover = (r.eye, r.pomo, r.hide_until, r.until);
            if !p.pomo {
                r.pomo = false
            }
            if !p.eyes {
                r.eye = false;
            }
            r.hide_until = if r.eye && !p.show_end { r.eye_until } else { 0 };
            let deadline =
                (if r.eye { r.eye_until } else { 0 }).max(if r.pomo { r.pomo_until } else { 0 });
            if deadline != r.until {
                r.until = deadline;
                r.from_work = false;
            }
            if old_cover != (r.eye, r.pomo, r.hide_until, r.until) {
                r.id = id();
            }
            if !r.pomo && !r.eye {
                self.cancel()
            }
        }
        self.apply_rule(p);
    }
    fn apply_rule(&mut self, p: &Prefs) {
        let b = p.suppressed(self.last.wall);
        if b != self.blocked {
            self.reset();
            self.blocked = b;
            self.version += 1
        }
    }
    // Lack of keyboard/mouse input does not imply lack of screen exposure.
    // OS sleep, lock or display-off still resets both clocks.
    pub fn eye_counting(&self) -> bool { !self.last.asleep }

    // Align the deadlines without crediting unfinished work to a Pomodoro cycle.
    pub fn eye_remaining(&self, p: &Prefs) -> i64 {
        let eye = p.interval * MIN - self.eye;
        if self.pending.is_some() { return (self.retry_at - self.last.tick).max(0); }
        let work = p.work * MIN - self.work;
        if self.running && p.pomo && p.sync_breaks && work <= eye + 5 * MIN {
            work
        } else {
            eye
        }
    }
    pub fn confirm_rest(&mut self, s: Sample, p: &Prefs) {
        let Some(r) = self.rest.as_ref() else { return; };
        if s.tick < r.until { return; }
        let dt = s.tick - self.last.tick;
        let elapsed = s.elapsed - self.last.elapsed;
        if s.asleep || self.last.asleep || dt < 0 || elapsed < 0 || (elapsed-dt).abs() > 1000 {
            self.advance(s, p, false);
            return;
        }
        let after = s.tick-r.until;
        let auto = r.from_work && p.auto_resume && dt <= 10000 && (0..MIN).contains(&s.idle)
            && !p.muted && !p.suppressed(s.wall);
        self.last = s;
        self.anchor = self.last.wall;
        self.cancel();
        self.apply_rule(p);
        if p.eyes && !self.blocked && !p.muted {
            self.eye = self.eye.saturating_add(after).min(p.interval*MIN);
        }
        if auto { self.resume(); }
    }
    pub fn advance(&mut self, s: Sample, p: &Prefs, command_pause: bool) {
        let dt = s.tick - self.last.tick;
        let elapsed = s.elapsed - self.last.elapsed;
        let discontinuity = dt < 0 || elapsed < 0 || (elapsed - dt).abs() > 1000
            || s.asleep || self.last.asleep;
        let awake_gap = !discontinuity && dt > 10000;
        let jump = (s.wall.timestamp_millis() - self.anchor.timestamp_millis() - dt).abs() > 1000
            || s.wall.offset() != self.last.wall.offset()
            || s.zone != self.last.zone;
        if discontinuity {
            if self.running || self.rest.is_some() {
                self.pause()
            }
            self.reset();
            self.anchor = s.wall;
            self.last = s;
            self.apply_rule(p);
            return;
        }
        // Do not add unsampled time to study history, but retain awake eye time.
        if awake_gap {
            if self.rest.is_some() { self.abort_rest(s.tick); }
            if self.running { self.pause(); }
            self.anchor = self.last.wall;
            self.join = false;
        }
        let working = self.running;
        let suppressed = self.blocked || p.muted;
        if working && dt > 0 {
            self.current
                .as_mut()
                .unwrap()
                .append(self.anchor, dt, self.join, &self.last.zone);
            self.join = true;
            if !suppressed && p.pomo && !self.pending.as_ref().is_some_and(|r| r.pomo) {
                self.work = self.work.saturating_add(dt).min(p.work*MIN)
            }
        }
        self.anchor += chrono::Duration::milliseconds(dt);
        if jump {
            self.anchor = s.wall;
            self.join = false;
            self.abort_rest(s.tick);
        }
        self.last = s;
        let finished = self.work >= p.work * MIN && p.pomo && !suppressed && working && self.pending.is_none();
        if finished {
            // A wall-clock correction must not consume a completed monotonic interval
            // without its break. Defer until a stable sample unless the user pauses
            // or enters a scheduled exception.
            if (jump || command_pause) && !p.suppressed(self.last.wall) {
                self.work = p.work * MIN;
            } else {
                self.cycles += 1;
                self.work = 0;
            }
        }
        self.apply_rule(p);
        if self.blocked || p.muted || suppressed { return; }
        if jump {
            if p.eyes && self.rest.is_none() && self.pending.is_none() {
                self.eye = self.eye.saturating_add(dt).min(p.interval * MIN);
            }
            return;
        }
        let idle = self.last.idle;
        if let Some(r) = &self.rest {
            if self.last.tick >= r.until {
                let auto = r.from_work && p.auto_resume && (0..MIN).contains(&idle);
                self.cancel();
                if auto {
                    self.resume()
                }
            }
            return;
        }
        if p.eyes && self.eye_counting() {
            self.eye = self.eye.saturating_add(dt).min(p.interval * MIN + 5 * MIN);
        }
        if let Some(retry) = self.pending.clone() {
            if command_pause || self.last.tick < self.retry_at { return; }
            self.pending = None;
            self.retry_at = 0;
            let eye = p.eyes && (retry.eye || self.eye >= p.interval * MIN || retry.pomo && p.sync_breaks);
            let new_pomo = !retry.pomo && p.pomo && working && self.work >= p.work*MIN;
            let pomo = p.pomo && (retry.pomo || new_pomo);
            let long = if new_pomo {
                self.cycles += 1;
                self.work = 0;
                self.cycles % p.cycles == 0
            } else { retry.long };
            if eye || pomo {
                self.begin_rest(p, eye, pomo, long, retry.from_work || working);
                return;
            }
            self.failures = 0;
        }
        let pomo = finished && !command_pause;
        let eye_counting = self.eye_counting();
        // A pause/stop/exit command at the exact eye deadline must still
        // succeed. Do not start a cover until that command has been applied;
        // keep the accumulated eye time for the next sample outside the activity.
        if command_pause {
            return;
        }
        let eye = p.eyes
            && eye_counting
            && ((pomo && p.sync_breaks)
                || (self.eye >= p.interval * MIN && self.eye_remaining(p) <= 0));
        if !eye && !pomo {
            return;
        }
        let long = pomo && self.cycles % p.cycles == 0;
        self.begin_rest(p, eye, pomo, long, working && !command_pause);
    }

    fn begin_rest(&mut self, p: &Prefs, eye: bool, pomo: bool, long: bool, from_work: bool) {
        let length = if pomo {
            if long {
                p.long
            } else {
                p.short
            }
        } else {
            0
        } * MIN;
        let eye_ms = if eye { p.seconds * 1000 } else { 0 };
        self.eye_at_rest = self.eye;
        if length >= p.seconds * 1000 || eye {
            self.eye = 0
        }
        self.pause();
        self.rest = Some(Rest {
            id: id(),
            eye,
            pomo,
            long,
            until: self.last.tick + length.max(eye_ms),
            eye_until: self.last.tick + eye_ms,
            pomo_until: self.last.tick + length,
            hide_until: if eye && !p.show_end {
                self.last.tick + eye_ms
            } else {
                0
            },
            from_work,
        });
    }
}
