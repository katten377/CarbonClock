use crate::model::*;
use chrono::{DateTime, Duration};
fn sample(t: i64, drift: i64) -> Sample {
    Sample {
        tick: t,
        elapsed: t,
        wall: DateTime::parse_from_rfc3339("2026-12-31T23:59:54+03:00").unwrap()
            + Duration::milliseconds(t + drift),
        idle: 0,
        asleep: false,
        zone: "test".into(),
    }
}
#[test]
fn gradual_wall_clock_corrections_should_not_poison_calendar_anchor() {
    let p = Prefs {
        eyes: false,
        ..Default::default()
    };
    let mut t = Timer::new(sample(0, 0));
    t.start(id());
    for i in 1..=5 {
        t.advance(sample(i * 1000, i * 500), &p, false);
    }
    let s = t.current.as_ref().unwrap();
    assert_eq!(s.total(), 5000);
    assert_eq!(
        s.segments.last().unwrap().date,
        "2027-01-01",
        "wall has passed midnight by 1500 ms, but cumulative drift was ignored: {:?}",
        s.segments
    );
    s.validate(&[s.subject.as_str()].into(), &mut Default::default())
        .unwrap();
}
#[test]
fn disabling_eye_in_combined_break_invalidates_stale_native_cover() {
    let p = Prefs {
        pomo: true,
        work: 1,
        interval: 1,
        show_end: false,
        ..Default::default()
    };
    let mut t = Timer::new(sample(0, 0));
    t.start(id());
    for i in 1..=6 {
        t.advance(sample(i * 10000, 0), &p, false);
    }
    let old = t.rest.clone().unwrap();
    assert!(old.eye && old.pomo && old.hide_until > t.last.tick);
    let next = Prefs {
        eyes: false,
        ..p.clone()
    };
    t.prefs_changed(&p, &next);
    let new = t.rest.as_ref().unwrap();
    assert!(!new.eye && new.pomo);
    assert_eq!(new.hide_until, 0);
    assert_eq!(new.until, old.until);
    assert_ne!(
        new.id, old.id,
        "native guard recreation keys off changed id only"
    );
}
#[test]
fn wall_clock_jump_at_pomodoro_deadline_does_not_consume_break() {
    let p = Prefs {
        eyes: false,
        pomo: true,
        work: 1,
        short: 1,
        ..Default::default()
    };
    let mut t = Timer::new(sample(0, 0));
    t.start(id());
    for i in 1..=5 {
        t.advance(sample(i * 10000, 0), &p, false);
    }
    t.advance(sample(60000, 3600000), &p, false);
    // A cover may not open on the clock jump itself, but a full work interval is not discarded.
    t.advance(sample(60200, 3600000), &p, false);
    let r = t
        .rest
        .as_ref()
        .expect("completed monotonic work must produce a break after a stable sample");
    assert!(r.pomo && !t.running);
    assert_eq!(t.cycles, 1);
    assert_eq!(t.current.as_ref().unwrap().total(), 60200);
}
#[test]
fn changing_show_end_updates_current_eye_cover() {
    let p = Prefs {
        interval: 1,
        show_end: false,
        ..Default::default()
    };
    let mut t = Timer::new(sample(0, 0));
    for i in 1..=6 {
        t.advance(sample(i * 10000, 0), &p, false);
    }
    let old = t.rest.clone().unwrap();
    assert!(old.eye && old.hide_until > t.last.tick);
    let next = Prefs {
        show_end: true,
        ..p.clone()
    };
    t.prefs_changed(&p, &next);
    let new = t.rest.as_ref().unwrap();
    assert_eq!(new.hide_until, 0);
    assert_ne!(new.id, old.id);
    assert_eq!(new.until, old.until);
}
#[test]
fn wall_jump_at_deadline_honors_manual_pause_and_scheduled_exception() {
    for manual in [true, false] {
        let p = Prefs {
            eyes: false,
            pomo: true,
            work: 1,
            short: 1,
            rules: if manual {
                vec![]
            } else {
                vec![Rule {
                    id: id(),
                    name: String::new(),
                    days: vec![4],
                    date: None,
                    start: 60,
                    end: 120,
                    enabled: true,
                }]
            },
            ..Default::default()
        };
        let mut t = Timer::new(sample(0, 0));
        t.start(id());
        for i in 1..=5 {
            t.advance(sample(i * 10000, 0), &p, false);
        }
        t.advance(sample(60000, 3600000), &p, manual);
        if manual {
            t.pause();
        }
        assert_eq!(t.work, if manual { MIN } else { 0 });
        assert_eq!(t.cycles, if manual { 0 } else { 1 });
        assert_eq!(t.blocked, !manual);
        assert!(t.rest.is_none());
        t.advance(sample(60200, 3600000), &p, false);
        assert!(t.rest.is_none());
    }
}

#[test]
fn automatic_resume_only_after_full_break_and_present_user() {
    for (idle, completed) in [
        (0, true),
        (59999, true),
        (60000, true),
        (-1, true),
        (0, false),
    ] {
        let p = Prefs {
            eyes: false,
            pomo: true,
            work: 1,
            short: 1,
            auto_resume: true,
            ..Default::default()
        };
        let mut t = Timer::new(sample(0, 0));
        t.start(id());
        for i in 1..=6 {
            t.advance(sample(i * 10000, 0), &p, false);
        }
        let r = t.rest.clone().unwrap();
        assert_eq!(r.until, 120000);
        assert!(!t.running);
        if completed {
            for i in 7..=12 {
                let mut s = sample(i * 10000, 0);
                s.idle = idle;
                t.advance(s, &p, false);
            }
            assert_eq!(t.running, (0..60000).contains(&idle));
        } else {
            t.cancel();
            t.advance(sample(70000, 0), &p, false);
            assert!(!t.running);
        }
        assert!(t.rest.is_none());
        assert_eq!(t.current.as_ref().unwrap().total(), 60000);
    }
}

#[test]
fn sleep_and_clock_discontinuity_never_credit_sleep_or_resume_a_cancelled_rest() {
    for during_rest in [false, true] {
        for kind in 0..4 {
            let p = Prefs {
                eyes: false,
                pomo: true,
                work: 1,
                short: 1,
                auto_resume: true,
                ..Default::default()
            };
            let mut t = Timer::new(sample(0, 0));
            t.start(id());
            let work = if during_rest { 60000 } else { 20000 };
            for i in 1..=work / 10000 {
                t.advance(sample(i * 10000, 0), &p, false);
            }
            assert_eq!(t.rest.is_some(), during_rest);
            let mut s = sample(work + 200, 0);
            match kind {
                0 => s.asleep = true,
                1 => s.elapsed += 3600000,
                2 => {
                    s.tick += 20000;
                    s.elapsed += 20000;
                    s.wall += Duration::milliseconds(20000)
                }
                _ => {
                    s.tick -= 5000;
                    s.elapsed -= 5000;
                    s.wall -= Duration::milliseconds(5000)
                }
            }
            t.advance(s.clone(), &p, false);
            assert!(!t.running && t.rest.is_none());
            assert_eq!(t.current.as_ref().unwrap().total(), work);
            s.tick += 1000;
            s.elapsed += 1000;
            s.wall += Duration::milliseconds(1000);
            s.asleep = false;
            t.advance(s, &p, false);
            assert!(!t.running && t.rest.is_none());
            assert_eq!(t.current.as_ref().unwrap().total(), work);
        }
    }
}

#[test]
fn deterministic_timer_invariant_stress() {
    let mut random = 0xfedcba9876543210_u64;
    let mut rng = || {
        random ^= random << 13;
        random ^= random >> 7;
        random ^= random << 17;
        random
    };
    let mut p = Prefs {
        pomo: true,
        work: 1,
        short: 1,
        long: 2,
        interval: 1,
        seconds: 5,
        auto_resume: true,
        ..Default::default()
    };
    let mut t = Timer::new(sample(0, 0));
    let mut closes = 0;
    for _ in 0..150000 {
        let v = rng();
        let rest_none = t.rest.is_none();
        if rest_none && !t.last.asleep {
            match v % 27 {
                0 if t.current.is_none() => t.start(id()),
                1 if t.current.is_some() && !t.running => t.resume(),
                2 if t.running => t.pause(),
                3 if t.current.is_some() => {
                    let s = t.stop(false).unwrap();
                    s.validate(&[s.subject.as_str()].into(), &mut Default::default())
                        .unwrap();
                    closes += 1;
                }
                4 if t.current.is_some() => {
                    let s = t.stop(true).unwrap();
                    s.validate(&[s.subject.as_str()].into(), &mut Default::default())
                        .unwrap();
                    closes += 1;
                    t.start(id());
                }
                _ => (),
            }
        }
        if v % 127 == 0 {
            t.cancel();
        }
        if v % 61 == 0 {
            let prev = p.clone();
            match v % 7 {
                0 => p.eyes = !p.eyes,
                1 => p.pomo = !p.pomo,
                2 => p.show_end = !p.show_end,
                3 => p.muted = !p.muted,
                4 => p.sync_breaks = !p.sync_breaks,
                5 => p.work = 1 + (rng() % 240) as i64,
                _ => p.interval = 1 + (rng() % 240) as i64,
            };
            t.prefs_changed(&prev, &p);
        }
        let dt = (v % 10001) as i64;
        let mut s = t.last.clone();
        s.tick += dt;
        s.elapsed += dt;
        s.wall += Duration::milliseconds(dt);
        s.asleep = v % 499 == 0;
        s.idle = if v % 3 == 0 {
            ((v >> 16) % 120000) as i64
        } else {
            0
        };
        if v % 997 == 0 {
            s.elapsed += 3600000;
        }
        if v % 751 == 0 {
            s.wall -= Duration::hours(1);
        }
        if v % 101 == 0 {
            s.wall += Duration::milliseconds(499);
        }
        if v % 701 == 0 {
            s.zone = format!("zone-{}", v % 5);
            s.wall = s
                .wall
                .with_timezone(&chrono::FixedOffset::east_opt(18000).unwrap());
        }
        let before = t.current.as_ref().map(Session::total);
        let working = t.running;
        let discontinuity = s.asleep || t.last.asleep || s.elapsed - t.last.elapsed - dt > 1000;
        t.advance(s, &p, false);
        assert!(!(t.running && t.rest.is_some()));
        assert!(!t.running || t.current.is_some());
        assert!(t.work >= 0 && t.eye >= 0);
        if let Some(old) = before {
            assert_eq!(
                t.current.as_ref().unwrap().total(),
                old + if working && !discontinuity { dt } else { 0 }
            );
        }
        if let Some(r) = &t.rest {
            assert!(r.eye || r.pomo);
            assert!(r.until > t.last.tick);
            assert!(r.hide_until <= r.until);
        }
    }
    assert!(closes > 1000);
}
