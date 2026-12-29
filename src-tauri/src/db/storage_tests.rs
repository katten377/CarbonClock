use super::*;
use std::time::Instant;

fn fixture(n: usize) -> Backup {
    let sub = id();
    let mut profile = Profile::default();
    profile.subjects.push(Subject {
        id: sub.clone(),
        name: "Synthetic subject".into(),
        ..Default::default()
    });
    let base = chrono::DateTime::parse_from_rfc3339("2018-01-01T10:00:00Z")
        .unwrap()
        .timestamp_millis();
    let sessions = (0..n)
        .map(|i| {
            let start = base + (i / 4) as i64 * 86400000 + (i % 4) as i64 * 3600000;
            let end = start + 45 * MIN;
            let date = chrono::DateTime::from_timestamp_millis(start)
                .unwrap()
                .date_naive()
                .to_string();
            Session {
                id: id(),
                subject: sub.clone(),
                start,
                end,
                recovered: false,
                segments: vec![Segment {
                    id: id(),
                    date,
                    start,
                    end,
                    ms: 45 * MIN,
                    offset: 0,
                    zone: "UTC".into(),
                }],
            }
        })
        .collect();
    Backup {
        schema: 1,
        uuid: id(),
        created: base,
        revision: 123,
        parent: None,
        device: id(),
        profile,
        sessions,
    }
}

// Reproduce the original schema-1 serializer for backward compatibility.
fn legacy(b: &Backup) -> Vec<u8> {
    let sha256 = format!("{:x}", Sha256::digest(serde_json::to_vec(b).unwrap()));
    serde_json::to_vec(&serde_json::json!({"sha256":sha256,"data":b})).unwrap()
}

#[test]
fn local_storage_preserves_original_json_and_checksum() {
    let original = fixture(1024);
    let old = legacy(&original);
    let new = original.bytes().unwrap();
    assert!(old.starts_with(b"{") && new.starts_with(b"{"));
    for bytes in [&old, &new] {
        let restored = Backup::read(bytes).unwrap();
        assert_eq!(hash(&restored).unwrap(), hash(&original).unwrap());
        assert_eq!(restored.sessions.len(), 1024);
    }
    // Existing schema-1 envelopes can be parsed independently of key order.
    let parsed: Envelope = serde_json::from_slice(&new).unwrap();
    assert_eq!(
        parsed.sha256,
        format!(
            "{:x}",
            Sha256::digest(serde_json::to_vec(&parsed.data).unwrap())
        )
    );
}

#[test]
fn local_storage_rejects_truncation_or_invalid_checksum() {
    let b = fixture(8);
    let bytes = b.bytes().unwrap();
    for cut in [1, 2, 8, bytes.len() / 2, bytes.len() - 1] {
        assert!(Backup::read(&bytes[..cut]).is_err());
    }
    let mut bad: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    bad["sha256"] = serde_json::Value::String("invalid".into());
    assert!(Backup::read(&serde_json::to_vec(&bad).unwrap()).is_err());
    let mut wrong = b.clone();
    wrong.schema = 2;
    assert!(Backup::read(&wrong.bytes().unwrap()).is_err());
}

#[test]
fn db_storage_noop_checks_never_advance_revision_or_wal() {
    let dir = std::env::temp_dir().join(format!("storage-noop-{}", id()));
    let mut db = Store::open(&dir).unwrap();
    let mut t = Timer::new(Sample::local(0, 0, 0, false, "test".into()));
    let mut profile = db.profile.clone();
    profile.subjects.push(Subject {
        id: id(),
        name: "Fixture".into(),
        ..Default::default()
    });
    db.save(&t, None, Some(&profile), None).unwrap();
    let prior = db.rev;
    let wal = dir.join("clock.sqlite-wal");
    let bytes = std::fs::metadata(&wal).unwrap().len();
    let start = Instant::now();
    for _ in 0..1000 {
        db.save(&t, None, None, None).unwrap();
        db.save(&t, None, Some(&profile), None).unwrap();
        db.save(&t, None, None, Some("no-such-subject")).unwrap();
    }
    println!(
        "3000 no-op commits: elapsed {:?}, WAL bytes {} -> {}, revision {} -> {}",
        start.elapsed(),
        bytes,
        std::fs::metadata(&wal).unwrap().len(),
        prior,
        db.rev
    );
    assert_eq!(db.rev, prior);
    assert_eq!(std::fs::metadata(&wal).unwrap().len(), bytes);
    assert!(db.history(true).unwrap().is_empty());
    t.start(profile.subjects[0].id.clone());
    db.save(&t, None, None, None).unwrap();
    assert_eq!(db.rev, prior + 1);
    db.save(&t, None, None, None).unwrap(); // same session checkpoint
    assert_eq!(db.rev, prior + 1);
    t.pause();
    db.save(&t, None, None, None).unwrap(); // preserve active/running transition
    assert_eq!(db.rev, prior + 2);
    let closed = t.stop(false).unwrap();
    db.save(&t, Some(&closed), None, None).unwrap();
    assert_eq!(db.rev, prior + 3);
    assert_eq!(db.history(false).unwrap().len(), 1);
    db.save(&t, None, None, Some(&closed.subject)).unwrap();
    assert_eq!(db.rev, prior + 4);
    assert!(db.history(true).unwrap().is_empty());
    drop(db);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn db_storage_actual_checkpoints_keep_recoverable_history() {
    let dir = std::env::temp_dir().join(format!("storage-checkpoint-{}", id()));
    let mut db = Store::open(&dir).unwrap();
    let mut profile = db.profile.clone();
    profile.subjects.push(Subject {
        id: id(),
        name: "Fixture".into(),
        ..Default::default()
    });
    let start = Sample::local(0, 0, 0, false, "test".into());
    let mut timer = Timer::new(start.clone());
    timer.start(profile.subjects[0].id.clone());
    db.save(&timer, None, Some(&profile), None).unwrap();
    let prior = db.rev;
    for ms in [3000, 6000, 9000] {
        let mut sample = start.clone();
        sample.tick = ms;
        sample.elapsed = ms;
        sample.wall = start.wall + chrono::Duration::milliseconds(ms);
        timer.advance(sample, &profile.prefs, false);
        db.save(&timer, None, None, None).unwrap();
    }
    assert_eq!(db.rev, prior + 3);
    drop(db);
    let db = Store::open(&dir).unwrap();
    assert_eq!(db.history(false).unwrap()[0].total(), 9000);
    assert!(db.recovered);
    assert_eq!(db.rev, prior + 4);
    drop(db);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
#[ignore = "synthetic release benchmark; not a wall-clock acceptance test"]
fn storage_benchmark() {
    for n in [500, 10000, 50000] {
        let b = fixture(n);
        let at = Instant::now();
        let old = legacy(&b);
        let baseline = at.elapsed();
        let at = Instant::now();
        let bytes = b.bytes().unwrap();
        let current = at.elapsed();
        let at = Instant::now();
        let restored = Backup::read(&bytes).unwrap();
        let read = at.elapsed();
        assert_eq!(hash(&restored).unwrap(), hash(&b).unwrap());
        println!(
            "{n} sessions: baseline JSON {} bytes {:?}, current JSON {} bytes {:?}, restore {:?}",
            old.len(),
            baseline,
            bytes.len(),
            current,
            read
        );
    }
}

#[test]
fn rejects_checksum_valid_corrupt_backup_metadata_and_dates() {
    let b = fixture(1);
    let mut invalid = b.clone();
    invalid.uuid = "not-a-uuid".into();
    assert!(Backup::read(&invalid.bytes().unwrap()).is_err());
    invalid = b.clone();
    invalid.created = i64::MAX;
    assert!(Backup::read(&invalid.bytes().unwrap()).is_err());
    invalid = b.clone();
    invalid.revision = -1;
    assert!(Backup::read(&invalid.bytes().unwrap()).is_err());
    invalid = b.clone();
    invalid.sessions[0].segments[0].date = "2018-1-1".into();
    assert!(Backup::read(&invalid.bytes().unwrap()).is_err());
}

#[test]
fn rejects_corrupt_history_metadata_without_deleting_the_database() {
    let dir = std::env::temp_dir().join(format!("storage-corrupt-history-{}", id()));
    let mut db = Store::open(&dir).unwrap();
    let b = fixture(1);
    db.restore(b).unwrap();
    db.conn.execute("UPDATE sessions SET start=start+1", []).unwrap();
    assert!(db.history(true).is_err());
    drop(db);
    assert!(Store::open(&dir).is_err());
    let conn = Connection::open(dir.join("clock.sqlite")).unwrap();
    assert_eq!(conn.query_row("SELECT COUNT(*) FROM sessions", [], |r|r.get::<_,i64>(0)).unwrap(),1);
    drop(conn);
    fs::remove_dir_all(dir).unwrap();
}
