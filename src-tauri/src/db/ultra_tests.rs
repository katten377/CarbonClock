use super::*;

#[test]
fn snapshot_never_combines_cached_profile_and_live_data_from_other_revision() {
    let dir = std::env::temp_dir().join(format!("storage-mixed-revision-{}", id()));
    let mut store = Store::open(&dir).unwrap();
    let mut profile = store.profile.clone();
    profile.subjects.push(Subject {
        id: id(),
        name: "Before".into(),
        ..Default::default()
    });
    let start = Sample::local(0, 0, 0, false, "test".into());
    let mut timer = Timer::new(start.clone());
    store.save(&timer, None, Some(&profile), None).unwrap();
    let prior = store.rev;
    let mut other = Store::open(&dir).unwrap();
    profile.subjects[0].name = "After".into();
    timer.start(profile.subjects[0].id.clone());
    let mut sample = start.clone();
    sample.tick = 3000;
    sample.elapsed = 3000;
    sample.wall += chrono::Duration::milliseconds(3000);
    timer.advance(sample, &profile.prefs, false);
    let closed = timer.stop(false).unwrap();
    other
        .save(&timer, Some(&closed), Some(&profile), None)
        .unwrap();
    assert_eq!(other.rev, prior + 1);
    let fresh = other.snapshot(String::new(), None).unwrap();
    assert_eq!(fresh.profile.subjects[0].name, "After");
    assert_eq!(fresh.sessions.len(), 1);
    let result = store.snapshot(String::new(), None);
    if let Ok(ref mixed) = result {
        println!("stale snapshot revision {} (durable {}), name {:?} (durable {:?}), sessions {} (durable {})",mixed.revision,fresh.revision,mixed.profile.subjects[0].name,fresh.profile.subjects[0].name,mixed.sessions.len(),fresh.sessions.len());
        assert!(
            Backup::read(&mixed.bytes().unwrap()).is_ok(),
            "mixed snapshot passes checksum and validation"
        );
    }
    assert_eq!(store.rev, prior);
    assert_eq!(store.profile.subjects[0].name, "Before");
    assert!(store.history(false).is_err());
    drop(other);
    drop(store);
    fs::remove_dir_all(dir).unwrap();
    assert!(result.is_err(), "must reject mixed-revision backup");
}

#[test]
fn read_transaction_pins_revision_profile_and_history_under_wal() {
    let dir = std::env::temp_dir().join(format!("storage-wal-read-{}", id()));
    let mut first = Store::open(&dir).unwrap();
    let mut profile = first.profile.clone();
    profile.subjects.push(Subject {
        id: id(),
        name: "Before".into(),
        ..Default::default()
    });
    let start = Sample::local(0, 0, 0, false, "test".into());
    let mut timer = Timer::new(start);
    first.save(&timer, None, Some(&profile), None).unwrap();
    let mut writer = Store::open(&dir).unwrap();
    let read = first.conn.unchecked_transaction().unwrap();
    let rev: i64 = read
        .query_row("SELECT rev FROM profile WHERE id=1", [], |r| r.get(0))
        .unwrap();
    assert_eq!(rev, first.rev);
    profile.subjects[0].name = "After".into();
    timer.start(profile.subjects[0].id.clone());
    let closed = timer.stop(false).unwrap();
    writer
        .save(&timer, Some(&closed), Some(&profile), None)
        .unwrap();
    assert_eq!(writer.rev, rev + 1);
    assert_eq!(
        read.query_row("SELECT rev FROM profile WHERE id=1", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        rev
    );
    assert!(validate_history(&read, &first.profile, true, true)
        .unwrap()
        .is_empty());
    read.commit().unwrap();
    assert_eq!(writer.history(true).unwrap().len(), 1);
    drop(first);
    drop(writer);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn rejected_unknown_schema_is_left_byte_for_byte_unchanged() {
    let mut violations = vec![];
    for (label, sql) in [
        (
            "foreign table",
            "CREATE TABLE external(label TEXT); INSERT INTO external VALUES('keep');",
        ),
        (
            "foreign view",
            "CREATE VIEW external AS SELECT 'keep' AS label;",
        ),
        (
            "future schema",
            "PRAGMA user_version=2; CREATE TABLE external(label TEXT);",
        ),
    ] {
        let dir = std::env::temp_dir().join(format!("storage-foreign-schema-{}", id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("clock.sqlite");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(sql).unwrap();
            assert_eq!(
                conn.query_row("PRAGMA journal_mode", [], |r| r.get::<_, String>(0))
                    .unwrap(),
                "delete"
            );
        }
        let prior = fs::read(&path).unwrap();
        let result = Store::open(&dir);
        let accepted = result.is_ok();
        drop(result);
        let unchanged = fs::read(&path).unwrap() == prior;
        let conn = Connection::open(&path).unwrap();
        let mode: String = conn
            .query_row("PRAGMA journal_mode", [], |r| r.get(0))
            .unwrap();
        println!("{label}: accepted={accepted}, unchanged={unchanged}, journal_mode={mode}");
        if accepted || !unchanged || mode != "delete" {
            violations.push((label, accepted, unchanged, mode));
        }
        drop(conn);
        fs::remove_dir_all(dir).unwrap();
    }
    assert!(violations.is_empty(), "{violations:?}");
}

#[test]
fn invalid_negative_schema_is_rejected_without_modification() {
    let dir = std::env::temp_dir().join(format!("storage-negative-schema-{}", id()));
    let db = Store::open(&dir).unwrap();
    drop(db);
    let path = dir.join("clock.sqlite");
    {
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch("PRAGMA user_version=-1;").unwrap();
        assert_eq!(
            conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            -1
        );
    }
    let prior = fs::read(&path).unwrap();
    let result = Store::open(&dir);
    let accepted = result.is_ok();
    drop(result);
    let unchanged = fs::read(&path).unwrap() == prior;
    fs::remove_dir_all(dir).unwrap();
    assert!(
        !accepted && unchanged,
        "negative schema accepted={accepted}, unchanged={unchanged}"
    );
}

#[test]
fn restore_keeps_all_separate_pre_restore_safety_snapshots() {
    let dir = std::env::temp_dir().join(format!("storage-retention-{}", id()));
    let mut db = Store::open(&dir).unwrap();
    let mut profile = db.profile.clone();
    profile.subjects.push(Subject {
        id: id(),
        name: "Before".into(),
        ..Default::default()
    });
    let start = Sample::local(0, 0, 0, false, "test".into());
    let mut timer = Timer::new(start.clone());
    timer.start(profile.subjects[0].id.clone());
    let mut sample = start.clone();
    sample.tick = 3000;
    sample.elapsed = 3000;
    sample.wall += chrono::Duration::milliseconds(3000);
    timer.advance(sample, &profile.prefs, false);
    let closed = timer.stop(false).unwrap();
    db.save(&timer, Some(&closed), Some(&profile), None)
        .unwrap();
    let mut expected = std::collections::BTreeMap::new();
    for next in ["Restore1", "Restore2", "Restore3"] {
        let prior = db.snapshot(String::new(), None).unwrap();
        expected.insert(
            prior.revision,
            (
                prior.profile.subjects[0].name.clone(),
                prior.sessions[0].total(),
            ),
        );
        let mut b = prior.clone();
        b.profile.subjects[0].name = next.into();
        let verified = Backup::read(&b.bytes().unwrap()).unwrap();
        db.restore(verified).unwrap();
    }
    let mut actual = std::collections::BTreeMap::new();
    for path in fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("before-")
        })
    {
        assert_eq!(path.extension().unwrap(), "sqlite");
        let copy = Connection::open(&path).unwrap();
        verify(&copy).unwrap();
        let (body, rev): (String, i64) = copy
            .query_row("SELECT body,rev FROM profile WHERE id=1", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        let p: Profile = serde_json::from_str(&body).unwrap();
        let sessions = validate_history(&copy, &p, true, true).unwrap();
        assert!(actual
            .insert(rev, (p.subjects[0].name.clone(), sessions[0].total()))
            .is_none());
    }
    assert_eq!(actual, expected);
    drop(db);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn duplicate_active_rows_in_corrupt_legacy_index_are_rejected_without_recovery_write() {
    let dir = std::env::temp_dir().join(format!("storage-double-active-{}", id()));
    let mut db = Store::open(&dir).unwrap();
    let mut profile = db.profile.clone();
    profile.subjects.push(Subject {
        id: id(),
        name: "Fixture".into(),
        ..Default::default()
    });
    let mut timer = Timer::new(Sample::local(0, 0, 0, false, "test".into()));
    timer.start(profile.subjects[0].id.clone());
    db.save(&timer, None, Some(&profile), None).unwrap();
    let mut second = timer.current.as_ref().unwrap().clone();
    second.id = id();
    db.conn
        .execute_batch("DROP INDEX single_session; DROP INDEX single_running;")
        .unwrap();
    write_session(&db.conn, &second, true, true).unwrap();
    let rev = db.rev;
    drop(db);
    let result = Store::open(&dir);
    let opened = result.is_ok();
    drop(result);
    let conn = Connection::open(dir.join("clock.sqlite")).unwrap();
    let actual_rev: i64 = conn
        .query_row("SELECT rev FROM profile", [], |r| r.get(0))
        .unwrap();
    let active: i64 = conn
        .query_row("SELECT COUNT(*) FROM sessions WHERE active=1", [], |r| {
            r.get(0)
        })
        .unwrap();
    println!("duplicate active: opened={opened}, rev {rev}->{actual_rev}, active {active}");
    drop(conn);
    fs::remove_dir_all(dir).unwrap();
    assert!(
        !opened && actual_rev == rev && active == 2,
        "corrupted active session state should fail closed"
    );
}
