use crate::{db::*, model::*};
use chrono::{DateTime, Duration};
fn at(t: i64) -> Sample {
    Sample {
        tick: t,
        elapsed: t,
        wall: DateTime::parse_from_rfc3339("2026-12-31T23:50:00+03:00").unwrap()
            + Duration::milliseconds(t),
        asleep: false,
        idle: 0,
        zone: "test".into(),
    }
}
fn go(t: &mut Timer, p: &Prefs, d: i64) {
    let target = t.last.tick + d;
    while t.last.tick < target {
        t.advance(at(target.min(t.last.tick + 10000)), p, false)
    }
}
fn plain() -> Prefs {
    Prefs {
        eyes: false,
        ..Prefs::default()
    }
}
#[test]
fn midnight() {
    let mut t = Timer::new(at(0));
    t.start(id());
    go(&mut t, &plain(), 30 * MIN);
    let s = t.current.unwrap();
    assert_eq!(s.total(), 30 * MIN);
    assert_eq!(
        s.segments.iter().map(|s| s.ms).collect::<Vec<_>>(),
        [10 * MIN, 20 * MIN]
    );
    assert_eq!(s.segments[1].date, "2027-01-01")
}
#[test]
fn pause_midnight() {
    let mut t = Timer::new(at(0));
    t.start(id());
    go(&mut t, &plain(), 5 * MIN);
    t.pause();
    go(&mut t, &plain(), 10 * MIN);
    t.resume();
    go(&mut t, &plain(), 15 * MIN);
    assert_eq!(
        t.current
            .unwrap()
            .segments
            .iter()
            .map(|s| s.ms)
            .collect::<Vec<_>>(),
        [5 * MIN, 15 * MIN]
    );
}
#[test]
fn gap_no_phantom() {
    let mut t = Timer::new(at(0));
    t.start(id());
    t.advance(at(3000), &plain(), false);
    t.advance(at(800000), &plain(), false);
    assert!(!t.running);
    assert_eq!(t.current.unwrap().total(), 3000)
}
#[test]
fn four_cycles() {
    let mut t = Timer::new(at(0));
    let p = Prefs {
        pomo: true,
        work: 1,
        ..plain()
    };
    t.start(id());
    for i in 1..=4 {
        go(&mut t, &p, 59000);
        t.pause();
        go(&mut t, &p, 3000);
        assert!(t.rest.is_none());
        t.resume();
        go(&mut t, &p, 1000);
        let r = t.rest.as_ref().unwrap();
        assert_eq!(r.long, i == 4);
        assert_eq!(t.cycles, i);
        let len = r.until - t.last.tick;
        assert_eq!(len, if i == 4 { 15 * MIN } else { 5 * MIN });
        go(&mut t, &p, len);
        assert!(!t.running);
        t.resume();
    }
    assert_eq!(t.current.unwrap().total(), 4 * MIN)
}
#[test]
fn mixed_and_hidden() {
    let mut t = Timer::new(at(0));
    let p = Prefs {
        pomo: true,
        work: 1,
        interval: 1,
        show_end: false,
        ..Prefs::default()
    };
    t.start(id());
    go(&mut t, &p, MIN);
    let r = t.rest.unwrap();
    assert!(r.eye && r.pomo);
    assert_eq!(r.hide_until, 80000);
    assert_eq!(r.until - r.hide_until, 280000)
}
#[test]
fn idle_eye() {
    let mut t = Timer::new(at(0));
    let p = Prefs::default();
    go(&mut t, &p, 20 * MIN);
    assert!(t.rest.is_some());
    assert!(t.current.is_none());
    go(&mut t, &p, 20000);
    assert!(!t.running && t.current.is_none())
}
#[test]
fn midnight_rule() {
    let p = Prefs {
        rules: vec![Rule {
            date: None,
            id: id(),
            enabled: true,
            days: vec![3],
            start: 1439,
            end: 2,
            name: "".into(),
        }],
        ..Prefs::default()
    };
    assert!(p.blocked(3, 1439) && p.blocked(4, 1) && !p.blocked(4, 2));
    let mut t = Timer::new(at(0));
    t.start(id());
    go(&mut t, &p, 12 * MIN);
    assert!(t.running && !t.blocked);
    assert_eq!(t.eye, 0);
    assert_eq!(t.current.unwrap().total(), 12 * MIN)
}
#[test]
fn recovery_and_import() {
    let dir = std::env::temp_dir().join(format!("carbon-test-{}", id()));
    let mut db = Store::open(&dir).unwrap();
    let mut t = Timer::new(at(0));
    let sub = id();
    let mut profile = Profile::default();
    profile.subjects.push(Subject {
        id: sub.clone(),
        name: "A".into(),
        ..Subject::default()
    });
    t.start(sub.clone());
    go(&mut t, &plain(), 95 * MIN);
    db.save(&t, None, Some(&profile), None).unwrap();
    go(&mut t, &plain(), 2000);
    drop(db);
    let db = Store::open(&dir).unwrap();
    assert!(db.recovered);
    drop(db);
    let mut db = Store::open(&dir).unwrap();
    assert!(!db.recovered);
    let history = db.history(false).unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].total(), 95 * MIN);
    let b = db.snapshot(id(), None).unwrap();
    let mut bytes = b.bytes().unwrap();
    for _ in 0..2 {
        db.restore(Backup::read(&bytes).unwrap()).unwrap();
        assert_eq!(db.history(false).unwrap()[0].total(), 95 * MIN);
    }
    assert_eq!(
        dir.read_dir()
            .unwrap()
            .flatten()
            .filter(|f| f.file_name().to_string_lossy().starts_with("before-"))
            .count(),
        2
    );
    assert_eq!(db.history(true).unwrap().len(), 1);
    bytes[4] = 0;
    assert!(Backup::read(&bytes).is_err());
    drop(db);
    std::fs::remove_dir_all(dir).unwrap()
}
#[test]
fn repeated_and_overlapping_blocks() {
    let mut p = plain();
    for (start, end, days) in [(1380, 60, vec![6]), (30, 90, vec![0]), (90, 105, vec![0])] {
        p.rules.push(Rule {
            date: None,
            id: id(),
            name: String::new(),
            enabled: true,
            start,
            end,
            days,
        })
    }
    assert!(!p.blocked(6, 1379));
    assert!(p.blocked(6, 1380));
    assert!((0..105).all(|m| p.blocked(0, m)));
    assert!(!p.blocked(0, 105))
}
#[test]
fn rule_cancels_live_break_and_resets_deadline() {
    let p = Prefs {
        interval: 1,
        seconds: 120,
        rules: vec![Rule {
            date: None,
            id: id(),
            name: String::new(),
            enabled: true,
            start: 1432,
            end: 1434,
            days: vec![3],
        }],
        ..Prefs::default()
    };
    let mut t = Timer::new(at(0));
    t.start(id());
    go(&mut t, &p, MIN);
    assert!(t.rest.is_some());
    go(&mut t, &p, MIN);
    assert!(t.blocked && !t.running && t.rest.is_none());
    t.resume();
    go(&mut t, &p, 2 * MIN);
    assert!(t.running && !t.blocked && t.rest.is_none());
    assert_eq!(t.current.as_ref().unwrap().total(), 3 * MIN);
    go(&mut t, &p, MIN - 1);
    assert!(t.rest.is_none());
    go(&mut t, &p, 1);
    assert!(t.rest.is_some())
}
#[test]
fn no_break_on_exact_exception_boundary() {
    let p = Prefs {
        pomo: true,
        work: 1,
        interval: 1,
        rules: vec![Rule {
            date: None,
            id: id(),
            name: String::new(),
            enabled: true,
            start: 1431,
            end: 1433,
            days: vec![3],
        }],
        ..Prefs::default()
    };
    let mut t = Timer::new(at(0));
    t.start(id());
    go(&mut t, &p, MIN);
    assert!(t.running && t.blocked && t.rest.is_none());
    assert_eq!(t.cycles, 1)
}
#[test]
fn suspend_missed_even_if_monotonic_is_normal() {
    let mut t = Timer::new(at(0));
    t.start(id());
    go(&mut t, &plain(), 3000);
    let mut x = at(3200);
    x.elapsed += 3600000;
    t.advance(x, &plain(), false);
    assert!(!t.running);
    assert_eq!(t.current.unwrap().total(), 3000)
}
#[test]
fn backwards_clock_does_not_move_history() {
    let mut t = Timer::new(at(0));
    t.start(id());
    go(&mut t, &plain(), 7000);
    for ms in [8000, 9000] {
        let mut x = at(ms);
        x.wall -= Duration::days(1);
        t.advance(x, &plain(), false)
    }
    let s = t.current.unwrap();
    assert_eq!(s.total(), 9000);
    assert_eq!(s.segments.len(), 2);
    assert_eq!(s.segments[0].date, "2026-12-31");
    assert_eq!(s.segments[1].date, "2026-12-30")
}
#[test]
fn atomic_switch_and_disk_revision() {
    let dir = std::env::temp_dir().join(format!("carbon-test-{}", id()));
    let mut db = Store::open(&dir).unwrap();
    let mut p = Profile::default();
    for name in ["A", "B"] {
        p.subjects.push(Subject {
            id: id(),
            name: name.into(),
            ..Default::default()
        })
    }
    let mut t = Timer::new(at(0));
    t.start(p.subjects[0].id.clone());
    go(&mut t, &plain(), 1000);
    db.save(&t, None, Some(&p), None).unwrap();
    let closed = t.stop(true);
    t.start(p.subjects[1].id.clone());
    db.rev -= 1;
    assert!(db.save(&t, closed.as_ref(), None, None).is_err());
    assert!(db.history(true).is_err()); // stale cached revision is not a coherent snapshot
    db.rev += 1;
    assert_eq!(db.history(true).unwrap().len(), 1);
    assert!(db.history(false).unwrap().is_empty());
    db.save(&t, closed.as_ref(), None, None).unwrap();
    assert_eq!(db.history(false).unwrap().len(), 1);
    assert_eq!(db.history(true).unwrap().len(), 2);
    drop(db);
    std::fs::remove_dir_all(dir).unwrap()
}
#[test]
fn short_and_long_local_days() {
    let hour = 60 * MIN;
    for (start, after, hours) in [
        ("2026-03-29T00:00:00+01:00", 7200, 23),
        ("2026-10-25T00:00:00+02:00", 3600, 25),
    ] {
        let zero = DateTime::parse_from_rfc3339(start).unwrap();
        let sample = |ms| {
            let mut s = at(ms);
            s.wall = zero + Duration::milliseconds(ms);
            if ms >= (if hours == 23 { 2 } else { 3 }) * hour {
                s.wall = s
                    .wall
                    .with_timezone(&chrono::FixedOffset::east_opt(after).unwrap());
            }
            s
        };
        let mut t = Timer::new(sample(0));
        t.start(id());
        let p = plain();
        for ms in (10000..=hours * hour + 10000).step_by(10000) {
            t.advance(sample(ms), &p, false);
        }
        let s = t.current.unwrap();
        assert_eq!(s.total(), hours * hour + 10000);
        assert_eq!(s.segments.len(), 3);
        assert_eq!(s.segments[0].date, s.segments[1].date);
        assert_ne!(s.segments[1].date, s.segments[2].date);
        assert_eq!(s.segments[2].ms, 10000);
        s.validate(&[s.subject.as_str()].into(), &mut Default::default())
            .unwrap();
    }
}

#[test]
fn zone_change_keeps_previous_day() {
    let mut t = Timer::new(at(0));
    t.start(id());
    for ms in [1000, 2000] {
        let mut x = at(ms);
        x.zone = "east".into();
        x.wall = x
            .wall
            .with_timezone(&chrono::FixedOffset::east_opt(9 * 3600).unwrap());
        t.advance(x, &plain(), false);
    }
    let s = t.current.unwrap();
    assert_eq!(s.total(), 2000);
    assert_eq!(s.segments[0].date, "2026-12-31");
    assert_eq!(s.segments[1].date, "2027-01-01");
    assert_eq!(s.segments[1].zone, "east");
}
#[test]
fn synchronized_break_preserves_work_and_eye_duration() {
    let p = Prefs {
        pomo: true,
        show_end: false,
        ..Prefs::default()
    };
    let mut t = Timer::new(at(0));
    t.start(id());
    go(&mut t, &p, 20 * MIN);
    assert_eq!(t.eye_remaining(&p), 5 * MIN);
    assert!(t.running && t.rest.is_none());
    go(&mut t, &p, 5 * MIN);
    let r = t.rest.as_ref().unwrap();
    assert!(r.eye && r.pomo);
    assert_eq!(r.hide_until - t.last.tick, 20000);
    assert_eq!(r.until - t.last.tick, 5 * MIN);
    assert_eq!(t.cycles, 1);
    assert_eq!(t.current.unwrap().total(), 25 * MIN);
}

#[test]
fn separate_eye_break_during_long_work_or_opt_out() {
    for (work, sync_breaks) in [(50, true), (25, false)] {
        let p = Prefs {
            pomo: true,
            work,
            sync_breaks,
            ..Prefs::default()
        };
        let mut t = Timer::new(at(0));
        t.start(id());
        go(&mut t, &p, 20 * MIN);
        assert!(t.rest.as_ref().unwrap().eye && !t.rest.unwrap().pomo);
        assert_eq!(t.work, 20 * MIN);
        assert_eq!(t.cycles, 0);
    }
}

#[test]
fn legacy_prefs_and_full_opacity_range() {
    let mut profile = Profile::default();
    for opacity in [0, 1, 74, 100, 101] {
        profile.prefs.opacity = opacity;
        assert_eq!(profile.validate().is_ok(), opacity <= 100)
    }
    let old = serde_json::to_value(Prefs::default()).unwrap();
    assert!(old.get("sync_breaks").is_none());
    let prefs: Prefs = serde_json::from_value(old.clone()).unwrap();
    assert!(prefs.sync_breaks);
    assert_eq!(serde_json::to_value(prefs).unwrap(), old);
}
#[test]
fn dated_intervals_do_not_repeat_and_span_new_year() {
    let mut profile = Profile::default();
    for (start, end) in [(600, 630), (1380, 90)] {
        profile.prefs.rules.push(Rule {
            id: id(),
            date: Some(at(0).wall.date_naive()),
            days: vec![],
            enabled: true,
            start,
            end,
            name: String::new(),
        });
    }
    profile.validate().unwrap();
    let p = &profile.prefs;
    for (minutes, expected) in [
        (-831, false),
        (-830, true),
        (-800, false),
        (-50, true),
        (99, true),
        (100, false),
        (7 * 1440, false),
    ] {
        assert_eq!(p.suppressed(at(minutes * MIN).wall), expected)
    }
    let mut t = Timer::new(at(0));
    t.start(id());
    go(&mut t, p, 30 * MIN);
    assert!(t.running && t.blocked && t.rest.is_none());
    profile.prefs.rules[0].days.push(2);
    assert!(profile.validate().is_err());
}

#[test]
fn audit_local_import_consent_is_bound_to_preview_and_revision() {
    let dir = std::env::temp_dir().join(format!("carbon-audit-local-{}", id()));
    let mut db = Store::open(&dir).unwrap();
    let timer = Timer::new(at(0));
    let original = db.snapshot(id(), None).unwrap();
    let first = PendingImport::new(original.clone(), db.rev);
    let second = PendingImport::new(original, db.rev);
    assert!(first.validate(first.token(), db.rev).is_ok());
    assert!(!second.matches_token(first.token()));
    assert!(second.validate(first.token(), db.rev).is_err());
    assert!(second.validate("", db.rev).is_err());
    let mut local = db.profile.clone();
    local.subjects.push(Subject {
        id: id(),
        name: "New local work".into(),
        ..Default::default()
    });
    db.save(&timer, None, Some(&local), None).unwrap();
    assert!(first.validate(first.token(), db.rev).is_err());
    assert!(second.validate(second.token(), db.rev).is_err());
    let fresh = PendingImport::new(db.snapshot(id(), None).unwrap(), db.rev);
    assert_eq!(fresh.backup().profile.subjects[0].name, "New local work");
    assert!(fresh.validate(fresh.token(), db.rev).is_ok());
    let snapshot = fresh.into_backup();
    assert_eq!(snapshot.profile.subjects[0].name, "New local work");
    drop(db);
    std::fs::remove_dir_all(dir).unwrap();
}

fn go_idle(t: &mut Timer, p: &Prefs, d: i64, last_input: i64) {
    let target = t.last.tick + d;
    while t.last.tick < target {
        let mut sample = at(target.min(t.last.tick + 1000));
        sample.idle = sample.tick - last_input;
        t.advance(sample, p, false);
    }
}

#[test]
fn audit_pomodoro_deadline_during_passive_reading() {
    let p = Prefs {
        pomo: true,
        work: 2,
        short: 1,
        long: 3,
        cycles: 2,
        ..plain()
    };
    let mut t = Timer::new(at(0));
    t.start(id());
    go_idle(&mut t, &p, 2 * MIN, 0);
    assert_eq!(t.current.as_ref().unwrap().total(), 2 * MIN);
    assert_eq!(t.cycles, 1);
    let rest = t
        .rest
        .as_ref()
        .expect("running Pomodoro must not silently skip its due rest during passive reading");
    assert!(rest.pomo && !rest.eye && !rest.long);
    assert_eq!(rest.until, 3 * MIN);
    assert!(!t.running);
    go_idle(&mut t, &p, MIN, 0);
    assert!(t.rest.is_none() && !t.running);
    assert_eq!(t.current.as_ref().unwrap().total(), 2 * MIN);
    t.resume();
    go_idle(&mut t, &p, 2 * MIN, 0);
    let rest = t
        .rest
        .as_ref()
        .expect("second passive-reading interval must enter long break");
    assert!(rest.pomo && rest.long && !rest.eye);
    assert_eq!(rest.until - t.last.tick, 3 * MIN);
    assert_eq!(t.current.as_ref().unwrap().total(), 4 * MIN);
}

#[test]
fn background_and_activity_both_protect_eyes() {
    let p = Prefs { pomo: true, work: 2, interval: 1, seconds: 20,
        show_end: false, ..Prefs::default() };
    let mut t = Timer::new(at(0));
    go_idle(&mut t, &p, MIN, 0);
    assert!(t.rest.as_ref().is_some_and(|r| r.eye && !r.pomo));
    go_idle(&mut t, &p, 20_000, 0);
    assert!(t.rest.is_none());
    t.start(id());
    go_idle(&mut t, &p, 2 * MIN, 0);
    let rest = t.rest.as_ref().unwrap();
    assert!(rest.pomo && rest.eye);
    assert_eq!(rest.hide_until - t.last.tick, p.seconds * 1000);
}

#[test]
fn passive_activity_eye_deadline_and_second_interval_after_manual_end() {
    let p = Prefs { interval: 1, seconds: 40, ..Prefs::default() };
    let mut t = Timer::new(at(0));
    t.start(id());
    go_idle(&mut t, &p, MIN - 1, 0);
    assert!(t.running && t.rest.is_none());
    assert_eq!(t.eye, MIN - 1);
    go_idle(&mut t, &p, 1, 0);
    let r = t.rest.as_ref().expect("input inactivity cannot erase tracked work");
    assert!(r.eye && !r.pomo);
    assert_eq!(r.until - t.last.tick, 40_000);
    assert_eq!(t.eye, 0);
    assert_eq!(t.current.as_ref().unwrap().total(), MIN);
    go_idle(&mut t, &p, 5_000, 0);
    t.cancel(); // early end through tray / UI
    t.resume();
    go_idle(&mut t, &p, MIN - 1, 0);
    assert!(t.running && t.rest.is_none());
    go_idle(&mut t, &p, 1, 0);
    assert!(t.rest.as_ref().is_some_and(|r| r.eye && !r.pomo));
    assert_eq!(t.current.as_ref().unwrap().total(), 2 * MIN);
}

#[test]
fn background_eye_deadline_identical_for_all_idle_states() {
    let p = Prefs { interval: 1, seconds: 40, ..Prefs::default() };
    for idle in [-1, 0, MIN, 2*60*MIN] {
        for paused in [false, true] {
            let mut t = Timer::new(at(0));
            if paused { t.start(id()); t.pause(); }
            for i in 1..=5 {
                let mut s = at(i*10_000); s.idle=idle;
                t.advance(s, &p, false);
            }
            assert!(t.eye_counting());
            assert_eq!(t.eye,50_000);
            let mut s=at(MIN); s.idle=idle; t.advance(s,&p,false);
            assert!(t.rest.as_ref().is_some_and(|r|r.eye && !r.from_work));
            go_idle(&mut t,&p,40_000+MIN,0);
            assert!(t.rest.as_ref().is_some_and(|r|r.eye));
            assert!(!t.running);
            if paused { assert_eq!(t.current.as_ref().unwrap().total(),0); }
        }
    }
}

#[test]
fn awake_worker_gap_preserves_eye_deadline_without_phantom_study() {
    let p=Prefs { interval:1, seconds:20, ..Prefs::default() };
    let mut t=Timer::new(at(0));
    t.start(id());
    go(&mut t,&p,50_000);
    let mut s=at(61_000); s.idle=-1;
    t.advance(s,&p,false);
    assert!(t.rest.as_ref().is_some_and(|r|r.eye));
    assert_eq!(t.current.as_ref().unwrap().total(),50_000);
    assert!(!t.running);
}

#[test]
fn aborted_combined_rest_retries_without_double_credit_and_resets_after_success() {
    let p=Prefs { interval:1, seconds:20, pomo:true, work:1, short:1, ..Prefs::default() };
    let mut t=Timer::new(at(0)); t.start(id());
    go(&mut t,&p,MIN);
    assert_eq!(t.cycles,1);
    let first=t.rest.as_ref().unwrap().id.clone();
    t.abort_rest(MIN);
    assert!(t.rest.is_none() && !t.running);
    assert_eq!(t.retry_remaining(),Some((30_000,false)));
    go_idle(&mut t,&p,29_999,0);
    assert!(t.rest.is_none());
    go_idle(&mut t,&p,1,0);
    assert!(t.rest.as_ref().is_some_and(|r|r.eye && r.pomo && r.id!=first));
    assert_eq!(t.cycles,1);
    t.abort_rest(t.last.tick);
    assert_eq!(t.retry_remaining(),Some((60_000,false)));
    go_idle(&mut t,&p,60_000,0);
    assert_eq!(t.cycles,1);
    assert!(t.rest.is_some());
    go(&mut t,&p,MIN);
    assert!(t.rest.is_none() && t.retry_remaining().is_none());
    assert_eq!(t.eye,0);
}

#[test]
fn failed_eye_cover_then_sleep_or_mute_cancels_pending() {
    let p=Prefs { interval:1, seconds:20, ..Prefs::default() };
    for sleep in [true,false] {
        let mut t=Timer::new(at(0)); go(&mut t,&p,MIN); t.abort_rest(MIN);
        if sleep { let mut s=at(MIN+1); s.asleep=true; t.advance(s,&p,false); }
        else { let q=Prefs { muted:true, ..p.clone() }; t.prefs_changed(&p,&q); }
        assert!(t.retry_remaining().is_none());
        assert_eq!(t.eye,0);
    }
}

#[test]
fn rejected_pause_at_pomodoro_deadline_does_not_consume_cycle() {
    let p=Prefs { pomo:true,work:1, ..plain() };
    let mut t=Timer::new(at(0)); t.start(id());
    go(&mut t,&p,MIN-1); t.advance(at(MIN),&p,true);
    assert!(t.running && t.rest.is_none()); assert_eq!(t.cycles,0);
    t.advance(at(MIN+1),&p,false);
    assert!(t.rest.as_ref().is_some_and(|r|r.pomo)); assert_eq!(t.cycles,1);
}

#[test]
fn sleep_and_resume_reset_passive_eye_interval() {
    let p = Prefs { interval: 1, seconds: 40, ..Prefs::default() };
    let mut t = Timer::new(at(0));
    t.start(id());
    go_idle(&mut t, &p, 30_000, 0);
    let mut sleeping = at(31_000);
    sleeping.asleep = true;
    sleeping.idle = sleeping.tick;
    t.advance(sleeping, &p, false);
    assert!(!t.running && t.rest.is_none() && !t.eye_counting());
    assert_eq!(t.eye, 0);
    assert_eq!(t.current.as_ref().unwrap().total(), 30_000);
    let mut awake = at(31_001);
    awake.elapsed += 3 * MIN;
    awake.idle = MIN;
    t.advance(awake, &p, false);
    assert!(!t.running && t.rest.is_none());
    assert_eq!(t.eye, 0);
    // Keep elapsed time including sleep, unbiased monotonic time only advances
    // for the active post-resume interval.
    t.resume();
    for dt in [10_000; 6] {
        let mut s = at(t.last.tick + dt);
        s.elapsed += 3 * MIN;
        s.idle = MIN;
        t.advance(s, &p, false);
    }
    assert!(t.rest.as_ref().is_some_and(|r| r.eye));
    assert_eq!(t.current.as_ref().unwrap().total(), 30_000 + MIN);
}

#[test]
fn passive_eye_respects_mute_and_scheduled_exceptions() {
    let mut p = Prefs { interval: 1, muted: true, ..Prefs::default() };
    let mut t = Timer::new(at(0));
    t.start(id());
    go_idle(&mut t, &p, 2 * MIN, 0);
    assert!(t.running && t.rest.is_none());
    assert_eq!(t.eye, 0);
    let old = p.clone();
    p.muted = false;
    p.rules.push(Rule {
        id: id(), name: "lecture".into(), days: vec![3], date: None,
        start: 1430, end: 1434, enabled: true,
    });
    t.prefs_changed(&old, &p);
    go_idle(&mut t, &p, 2 * MIN, 0);
    assert!(!t.blocked && t.running && t.rest.is_none());
    assert_eq!(t.eye, 0);
    go_idle(&mut t, &p, MIN, 0);
    assert!(t.rest.as_ref().is_some_and(|r| r.eye));
}

#[test]
fn manual_pause_or_stop_at_eye_deadline_completes_before_background_cover() {
    for stop in [false, true] {
        let p = Prefs { interval: 1, seconds: 40, auto_resume: true, ..Prefs::default() };
        let mut t = Timer::new(at(0));
        t.start(id());
        go(&mut t, &p, MIN - 1);
        let before = t.version;
        t.advance(at(MIN), &p, true);
        assert!(t.running && t.rest.is_none());
        assert_eq!(t.version, before, "the current command revision remains valid");
        assert_eq!(t.eye, MIN);
        if stop {
            let session = t.stop(false).expect("stop must not be rejected by the new cover");
            assert_eq!(session.total(), MIN);
        } else {
            t.pause();
        }
        t.advance(at(MIN + 1), &p, false);
        let r = t.rest.as_ref().expect("still show the due eye break with recent input");
        assert!(r.eye && !r.from_work);
        go(&mut t, &p, 40_000);
        assert!(t.rest.is_none() && !t.running, "manual pause/stop must not auto-resume");
        assert_eq!(t.current.is_none(), stop);
    }
}

#[test]
fn passive_eye_auto_resume_requires_recent_input_and_repeats() {
    for recent in [true, false] {
        let p = Prefs { interval: 1, seconds: 40, auto_resume: true, ..Prefs::default() };
        let mut t = Timer::new(at(0));
        t.start(id());
        go_idle(&mut t, &p, MIN, 0);
        assert!(t.rest.as_ref().is_some_and(|r| r.eye && r.from_work));
        go_idle(&mut t, &p, 39_999, 0);
        let mut expiry = at(MIN + 40_000);
        expiry.idle = if recent { 0 } else { expiry.tick };
        t.advance(expiry, &p, false);
        assert_eq!(t.running, recent);
        assert!(t.rest.is_none());
        assert_eq!(t.current.as_ref().unwrap().total(), MIN);
        if !recent {
            t.resume();
        }
        go_idle(&mut t, &p, MIN, 0);
        assert!(t.rest.as_ref().is_some_and(|r| r.eye));
        assert_eq!(t.current.as_ref().unwrap().total(), 2 * MIN);
    }
}

#[test]
fn passive_eye_settings_reset_only_the_reminder_not_activity() {
    let mut p = Prefs { interval: 2, seconds: 40, ..Prefs::default() };
    let mut t = Timer::new(at(0));
    t.start(id());
    go_idle(&mut t, &p, MIN, 0);
    assert_eq!(t.eye, MIN);
    let old = p.clone();
    p.interval = 1;
    t.prefs_changed(&old, &p);
    assert!(t.running && t.rest.is_none());
    assert_eq!(t.eye, 0);
    assert_eq!(t.current.as_ref().unwrap().total(), MIN);
    go_idle(&mut t, &p, 30_000, 0);
    let old = p.clone();
    p.eyes = false;
    t.prefs_changed(&old, &p);
    assert_eq!(t.eye, 0);
    go_idle(&mut t, &p, MIN, 0);
    assert!(t.running && t.rest.is_none());
    let old = p.clone();
    p.eyes = true;
    t.prefs_changed(&old, &p);
    go_idle(&mut t, &p, 30_000, 0);
    assert_eq!(t.eye, 30_000);
    let old = p.clone();
    p.muted = true;
    t.prefs_changed(&old, &p);
    assert_eq!(t.eye, 0);
    go_idle(&mut t, &p, MIN, 0);
    let old = p.clone();
    p.muted = false;
    t.prefs_changed(&old, &p);
    assert_eq!(t.current.as_ref().unwrap().total(), 4 * MIN);
    go_idle(&mut t, &p, MIN - 1, 0);
    assert!(t.running && t.rest.is_none());
    go_idle(&mut t, &p, 1, 0);
    assert!(t.rest.as_ref().is_some_and(|r| r.eye));
    assert_eq!(t.current.as_ref().unwrap().total(), 5 * MIN);
}

#[test]
fn audit_idle_pomodoro_exact_manual_pause_still_has_no_cover() {
    let p = Prefs {
        pomo: true,
        work: 2,
        ..plain()
    };
    let mut t = Timer::new(at(0));
    t.start(id());
    go_idle(&mut t, &p, 2 * MIN - 1000, 0);
    let mut sample = at(2 * MIN);
    sample.idle = 2 * MIN;
    t.advance(sample, &p, true);
    t.pause();
    assert!(t.rest.is_none());
    assert!(!t.running);
    assert_eq!(t.current.as_ref().unwrap().total(), 2 * MIN);
}

#[test]
fn audit_idle_pomodoro_schedule_exception_still_suppresses_break() {
    let mut p = Prefs {
        pomo: true,
        work: 1,
        ..plain()
    };
    p.rules.push(Rule {
        id: id(),
        name: "lecture".into(),
        days: vec![3],
        date: None,
        start: 1430,
        end: 1439,
        enabled: true,
    });
    let mut t = Timer::new(at(0));
    t.blocked = p.suppressed(t.last.wall);
    t.start(id());
    go_idle(&mut t, &p, 3 * MIN, 0);
    assert!(t.rest.is_none() && t.running && t.blocked);
    assert_eq!(t.cycles, 0);
    assert_eq!(t.current.as_ref().unwrap().total(), 3 * MIN);
}

#[test]
fn hotkey_parser_preserves_legacy_and_requires_safe_canonical_chords() {
    assert_eq!(Hotkey::parse("M"), Hotkey::parse("Ctrl+Alt+M"));
    assert_eq!(Hotkey::parse("Z"), Hotkey::parse("Ctrl+Alt+Z"));
    let ids = [
        "Ctrl+M",
        "Alt+M",
        "Ctrl+Alt+M",
        "Ctrl+Shift+M",
        "Alt+Shift+M",
        "Ctrl+Alt+Shift+M",
        "Shift+F9",
        "Ctrl+PageDown",
        "Ctrl+Alt+Shift+Up",
        "Alt+Shift+7",
        "Ctrl+Delete",
        "Alt+Enter",
    ]
    .map(|s| Hotkey::parse(s).unwrap().registration_id());
    assert_eq!(
        ids.iter()
            .copied()
            .collect::<std::collections::HashSet<_>>()
            .len(),
        ids.len()
    );
    for bad in [
        "",
        "m",
        "7",
        "F12",
        "Ctrl",
        "Ctrl+Ctrl+M",
        "Alt+Ctrl+M",
        "Shift+K",
        "Shift+F",
        "Ctrl+F12",
        "Ctrl+Alt+Delete",
        "Alt+F4",
        "Ctrl+Alt+Space",
        "Ctrl+Escape",
        "Alt+Tab",
        "Win+M",
        "Ctrl+Shift+M+N",
        "Ctrl++M",
    ] {
        assert!(Hotkey::parse(bad).is_none(), "{bad}");
        let mut profile = Profile::default();
        profile.prefs.hotkey = bad.to_owned();
        assert!(profile.validate().is_err(), "{bad}");
    }
    let mut profile = Profile::default();
    profile.prefs.hotkey = "Ctrl+Alt+Shift+F11".into();
    profile.validate().unwrap();
    let raw = serde_json::to_string(&Profile::default()).unwrap();
    assert!(raw.contains("\"hotkey\":\"M\""));
}

#[test]
fn stopped_pomodoro_retry_preserves_only_eye_obligation() {
    for eyes in [false,true] {
        let p=Prefs { eyes, pomo:true, work:1, interval:1, ..Prefs::default() };
        let mut t=Timer::new(at(0)); t.start(id()); go(&mut t,&p,MIN);
        t.abort_rest(MIN); t.stop(false);
        go(&mut t,&p,30_000);
        if eyes { assert!(t.rest.as_ref().is_some_and(|r|r.eye && !r.pomo)); }
        else { assert!(t.rest.is_none() && t.retry_remaining().is_none()); }
        assert_eq!(t.cycles,0);
    }
}

#[test]
fn confirmed_cover_after_awake_gap_not_retried() {
    let p=Prefs { interval:1,seconds:20, ..Prefs::default() };
    let mut t=Timer::new(at(0)); go(&mut t,&p,MIN);
    t.confirm_rest(at(MIN+30_000),&p);
    assert!(t.rest.is_none() && t.retry_remaining().is_none());
    assert_eq!(t.eye,10_000);
}

#[test]
fn eye_only_retry_does_not_lose_pomodoro_work_after_manual_resume() {
    let p=Prefs { interval:1,pomo:true,work:25,sync_breaks:false, ..Prefs::default() };
    let mut t=Timer::new(at(0));t.start(id());go(&mut t,&p,MIN);
    assert!(t.rest.as_ref().is_some_and(|r|r.eye && !r.pomo));assert_eq!(t.work,MIN);
    t.abort_rest(MIN);t.resume();go(&mut t,&p,10_000);
    assert_eq!(t.work,MIN+10_000);
    assert_eq!(t.current.as_ref().unwrap().total(),MIN+10_000);
}
