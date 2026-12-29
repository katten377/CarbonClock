use super::*;

#[test]
fn failed_safety_backup_keeps_only_verified_previous_copy() {
    // Same SQLite backup API returns SQLITE_BUSY when the source has an
    // uncommitted write transaction (representative early backup failure).
    // Only synthetic fixture DB and unique test dir are touched.
    let dir = std::env::temp_dir().join(format!("storage-safety-fail-{}",id()));
    let db=Store::open(&dir).unwrap();
    safety(&db.conn,&dir).unwrap();
    let valid=fs::read_dir(&dir).unwrap().flatten()
        .find(|f| f.file_name().to_string_lossy().starts_with("before-")).unwrap().path();
    let prior=fs::read(&valid).unwrap();
    verify(&Connection::open(&valid).unwrap()).unwrap();
    assert!(!prior.is_empty());
    db.conn.execute_batch("BEGIN IMMEDIATE; UPDATE profile SET rev=rev+1;").unwrap();
    let result=safety(&db.conn,&dir);
    db.conn.execute_batch("ROLLBACK;").unwrap();
    assert!(result.is_err(), "expected SQLite backup failure");
    let artifacts:Vec<_>=fs::read_dir(&dir).unwrap().flatten()
        .filter(|f| f.file_name().to_string_lossy().starts_with("before-")).collect();
    println!("failed safety backup: error={}, remaining verified copies={:?}",result.unwrap_err(),artifacts.iter().map(|f|(f.file_name(),f.metadata().unwrap().len())).collect::<Vec<_>>());
    let count=artifacts.len();
    assert_eq!(fs::read(&valid).unwrap(),prior);
    verify(&Connection::open(&valid).unwrap()).unwrap();
    drop(db); fs::remove_dir_all(dir).unwrap();
    assert_eq!(count,1,"failed safety backup leaves only the previous verified recovery copy");
}

#[test]
fn manual_export_checkpoint_captures_visible_work() {
    let dir=std::env::temp_dir().join(format!("storage-active-export-{}",id()));
    let mut db=Store::open(&dir).unwrap();
    let mut p=db.profile.clone();
    p.subjects.push(Subject{id:id(),name:"Fixture".into(),..Default::default()});
    let start=Sample::local(0,0,0,false,"test".into());
    let mut t=Timer::new(start.clone());t.start(p.subjects[0].id.clone());
    db.save(&t,None,Some(&p),None).unwrap();
    // Exactly as Runtime::advance at <3s with unchanged timer version.
    let mut sample=start.clone();sample.tick=2500;sample.elapsed=2500;sample.wall=start.wall+chrono::Duration::milliseconds(2500);
    t.advance(sample,&p.prefs,false);
    let elapsed=t.current.as_ref().unwrap().total();
    let prior=db.rev;
    assert_eq!(db.snapshot(String::new(),None).unwrap().sessions[0].total(),0);
    // Exact proposed Runtime export checkpoint, when active and healthy.
    db.save(&t,None,None,None).unwrap();
    assert_eq!(db.rev,prior+1);
    let b=db.snapshot(String::new(),None).unwrap();
    let archived=b.sessions[0].total();
    println!("manual snapshot before periodic checkpoint: visible={}ms, exported={}ms",elapsed,archived);
    let saved=db.rev;
    db.save(&t,None,None,None).unwrap();
    assert_eq!(db.rev,saved); // subsequent export of unchanged timer is no-op
    drop(db);fs::remove_dir_all(dir).unwrap();
    assert_eq!(elapsed,2500);
    assert_eq!(archived,elapsed,"manual export must include currently visible active work");
}
