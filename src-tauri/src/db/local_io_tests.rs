use super::*;

fn fixture() -> Backup {
    let dir = std::env::temp_dir().join(format!("local-fixture-{}", id()));
    let mut store = Store::open(&dir).unwrap();
    let mut profile = store.profile.clone();
    profile.subjects.push(Subject {id:id(),name:"Before".into(),..Default::default()});
    let mut timer = Timer::new(Sample::local(0,0,0,false,"test".into()));
    timer.start(profile.subjects[0].id.clone());
    store.save(&timer,None,Some(&profile),None).unwrap();
    let backup=store.snapshot(String::new(),None).unwrap();
    drop(store);
    std::fs::remove_dir_all(dir).unwrap();
    backup
}

#[test]
fn local_io_streams_legacy_json_and_overwrites_only_confirmed_regular_file() {
    let dir=std::env::temp_dir().join(format!("local-json-{}",id()));
    fs::create_dir(&dir).unwrap();
    let target=dir.join("Backup.JSON");
    let b=fixture();
    b.write_file(&target).unwrap();
    let bytes=fs::read(&target).unwrap();
    assert_eq!(bytes,b.bytes().unwrap());
    assert_eq!(Backup::read_file(&target).unwrap().uuid,b.uuid);
    let mut next=b.clone();next.profile.subjects[0].name="After".into();
    next.write_file(&target).unwrap();
    assert_eq!(Backup::read_file(&target).unwrap().profile.subjects[0].name,"After");
    assert_eq!(fs::read_dir(&dir).unwrap().count(),1);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn local_io_invalid_path_and_write_failure_leave_original_and_no_temp() {
    let dir=std::env::temp_dir().join(format!("local-write-fail-{}",id()));
    fs::create_dir(&dir).unwrap();
    let target=dir.join("good.json");
    let unrelated=dir.join("clock.sqlite");
    fs::write(&unrelated,b"unchanged").unwrap();
    fs::write(&target,b"previous").unwrap();
    let b=fixture();
    assert!(b.write_file(&unrelated).is_err());
    assert_eq!(fs::read(&unrelated).unwrap(),b"unchanged");
    assert!(b.write_file_with_limit(&target,64).is_err());
    assert_eq!(fs::read(&target).unwrap(),b"previous");
    assert!(atomic_json_file(&target,|file| {
        file.write_all(b"partial")?;
        anyhow::bail!("synthetic write failure")
    }).is_err());
    assert_eq!(fs::read(&target).unwrap(),b"previous");
    assert_eq!(fs::read_dir(&dir).unwrap().count(),2);
    // Simulate target becoming nonregular after preflight, before rename.
    let raced=dir.join("blocked.json");
    assert!(atomic_json_file(&raced,|file| {
        file.write_all(b"payload")?;
        fs::create_dir(&raced)?;
        Ok(())
    }).is_err());
    assert!(raced.is_dir());
    assert_eq!(fs::read_dir(&dir).unwrap().count(),3);
    assert!(b.write_file(&raced).is_err());
    assert_eq!(fs::read_dir(&dir).unwrap().count(),3);
    #[cfg(windows)]
    {
        assert!(b.write_file(&dir.join("clock.sqlite:other.json")).is_err());
        assert_eq!(fs::read(&unrelated).unwrap(),b"unchanged");
        assert!(!dir.join("clock.sqlite:other.json").exists());
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn local_io_caps_stream_even_if_metadata_was_stale() {
    struct Infinite { consumed:usize }
    impl Read for Infinite {
        fn read(&mut self, data:&mut [u8])->std::io::Result<usize> {
            data.fill(b'x');
            self.consumed+=data.len();
            Ok(data.len())
        }
    }
    // Read::take must bound an endless stream, independently of any metadata.
    let mut r=Infinite {consumed:0};
    assert!(read_limited(&mut r,1024).is_err());
    assert_eq!(r.consumed,1025);
    assert_eq!(read_limited(&[b'x';1024][..],1024).unwrap().len(),1024);
    assert!(read_limited(&[b'x';1025][..],1024).is_err());
}

#[test]
fn local_io_restore_rejects_stale_durable_revision() {
    let dir=std::env::temp_dir().join(format!("local-stale-{}",id()));
    let mut db=Store::open(&dir).unwrap();
    let b=fixture();
    let mut live=db.profile.clone();
    live.subjects.push(Subject{id:id(),name:"Local".into(),..Default::default()});
    let t=Timer::new(Sample::local(0,0,0,false,"test".into()));
    db.save(&t,None,Some(&live),None).unwrap();
    let approved_rev=db.rev;
    let pending=PendingImport::new(b,approved_rev);
    pending.validate(pending.token(),db.rev).unwrap();
    let other=Connection::open(dir.join("clock.sqlite")).unwrap();
    live.subjects[0].name="External update".into();
    other.execute("UPDATE profile SET body=?,rev=rev+1",[serde_json::to_string(&live).unwrap()]).unwrap();
    let error=db.restore(pending.into_backup()).unwrap_err();
    assert_eq!(error.to_string(),"stale");
    let (body,rev):(String,i64)=other.query_row("SELECT body,rev FROM profile WHERE id=1",[],|r|Ok((r.get(0)?,r.get(1)?))).unwrap();
    assert_eq!(rev,approved_rev+1);
    assert_eq!(serde_json::from_str::<Profile>(&body).unwrap().subjects[0].name,"External update");
    assert_eq!(db.rev,approved_rev);
    assert!(!fs::read_dir(&dir).unwrap().flatten().any(|f| f.file_name().to_string_lossy().starts_with("before-")));
    drop(other);drop(db);fs::remove_dir_all(dir).unwrap();
}

#[test]
fn local_io_restore_transaction_rolls_back_after_update() {
    let dir=std::env::temp_dir().join(format!("local-rollback-{}",id()));
    let mut db=Store::open(&dir).unwrap();
    let mut b=fixture();
    // Existing history and profile must remain even if newest restoration fails.
    db.restore(b.clone()).unwrap();
    let prior=db.rev;
    let old=db.profile.subjects[0].name.clone();
    let other=Connection::open(dir.join("clock.sqlite")).unwrap();
    other.execute_batch("CREATE TRIGGER reject_restore BEFORE INSERT ON sessions BEGIN SELECT RAISE(ABORT,'synthetic'); END;").unwrap();
    b.profile.subjects[0].name="Changed".into();
    assert!(db.restore(b).is_err());
    assert_eq!(db.profile.subjects[0].name,old);
    assert_eq!(db.rev,prior);
    assert_eq!(db.history(false).unwrap().len(),1);
    let actual:(String,i64)=other.query_row("SELECT body,rev FROM profile WHERE id=1",[],|r|Ok((r.get(0)?,r.get(1)?))).unwrap();
    assert_eq!(actual.1,prior);
    assert_eq!(serde_json::from_str::<Profile>(&actual.0).unwrap().subjects[0].name,old);
    drop(other);drop(db);fs::remove_dir_all(dir).unwrap();
}
