use crate::{db::*, model::*};
use anyhow::Result;
use std::path::{Path, PathBuf};

fn temp_dir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("audit-local-path-{}", id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}
fn backup() -> Backup {
    Backup {
        schema: 1,
        uuid: id(),
        created: 1000,
        revision: 0,
        parent: None,
        device: String::new(),
        profile: Default::default(),
        sessions: vec![],
    }
}
fn profile(name: &str) -> Profile {
    let mut p = Profile::default();
    p.subjects.push(Subject {
        id: id(),
        name: name.into(),
        ..Subject::default()
    });
    p
}
fn timer() -> Timer {
    Timer::new(Sample::local(0, 0, 0, false, "test".into()))
}

// Production helper in the optimizer's isolated green snapshot.
fn selected_export(b: &Backup, path: &Path) -> Result<()> {
    b.write_file(path)
}
#[test]
fn export_cannot_replace_synthetic_database_or_sqlite_safety_copy() {
    let d = temp_dir();
    let db = Store::open(&d).unwrap();
    drop(db);
    let path = d.join("clock.sqlite");
    let original = std::fs::read(&path).unwrap();
    let exported = selected_export(&backup(), &path);
    assert!(
        exported.is_err(),
        "non-JSON destination allowed replacement of synthetic SQLite file"
    );
    assert_eq!(std::fs::read(&path).unwrap(), original);
    let safety = d.join("before-synthetic.sqlite");
    std::fs::write(&safety, &original).unwrap();
    assert!(selected_export(&backup(), &safety).is_err());
    assert_eq!(std::fs::read(&safety).unwrap(), original);
}
#[test]
fn export_wrong_extension_never_replaces_unrelated_synthetic_file() {
    let d = temp_dir();
    let path = d.join("unrelated.txt");
    std::fs::write(&path, b"manual synthetic text").unwrap();
    assert!(selected_export(&backup(), &path).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), b"manual synthetic text");
}
#[test]
fn explicit_regular_json_overwrite_remains_readable() {
    let d = temp_dir();
    let path = d.join("manual backup.JSON");
    let old = backup();
    std::fs::write(&path, old.bytes().unwrap()).unwrap();
    let next = backup();
    selected_export(&next, &path).unwrap();
    let decoded = Backup::read_file(&path).unwrap();
    assert_eq!(decoded.uuid, next.uuid);
    assert_ne!(decoded.uuid, old.uuid);
}
#[test]
fn failed_export_to_directory_does_not_leave_private_partial_temp() {
    let d = temp_dir();
    let path = d.join("target.json");
    std::fs::create_dir(&path).unwrap();
    assert!(selected_export(&backup(), &path).is_err());
    assert!(path.is_dir());
    assert_eq!(
        d.read_dir().unwrap().count(),
        1,
        "orphan sibling temporary file"
    );
}
#[test]
fn stale_durable_revision_cannot_be_destroyed_by_local_restore() {
    let d = temp_dir();
    let mut db = Store::open(&d).unwrap();
    let t = timer();
    let old = profile("before");
    db.save(&t, None, Some(&old), None).unwrap();
    let restore = db.snapshot(String::new(), None).unwrap();
    let pending = PendingImport::new(restore.clone(), db.rev);
    // Another real SQLite connection commits a newer profile after preview.
    let mut other = Store::open(&d).unwrap();
    let new = profile("newer confirmed local data");
    let t2 = timer();
    other.save(&t2, None, Some(&new), None).unwrap();
    assert!(other.rev > db.rev);
    // In-memory consent can only see its own revision. Durable guard must
    // catch the newer commit and refuse before destructive SQL.
    assert!(pending.validate(pending.token(), db.rev).is_ok());
    let result = db.restore(restore);
    assert!(
        result.is_err(),
        "restore overwrote a newer durable revision"
    );
    drop(other);
    drop(db);
    let reopened = Store::open(&d).unwrap();
    assert_eq!(
        reopened.profile.subjects[0].name,
        "newer confirmed local data"
    );
}
#[test]
fn pending_import_token_cannot_confirm_replaced_preview_or_current_revision() {
    let a = PendingImport::new(backup(), 7);
    let b = PendingImport::new(backup(), 7);
    assert!(a.validate(a.token(), 7).is_ok());
    assert!(a.validate(a.token(), 8).is_err());
    assert!(b.validate(a.token(), 7).is_err());
}

#[test]
fn older_plain_json_and_invalid_json_imports_stay_local() {
    let dir = temp_dir();
    let valid = dir.join("old manual backup.json");
    let b = backup();
    std::fs::write(&valid, b.bytes().unwrap()).unwrap();
    let decoded = Backup::read_file(&valid).unwrap();
    assert_eq!(decoded.uuid, b.uuid);
    let corrupt = dir.join("corrupt.json");
    std::fs::write(&corrupt, br#"{"sha256":0}"#).unwrap();
    assert!(Backup::read_file(&corrupt).is_err());
    let folder = dir.join("folder.json");
    std::fs::create_dir(&folder).unwrap();
    assert!(Backup::read_file(&folder).is_err());
    assert_eq!(Backup::read_file(&valid).unwrap().uuid, b.uuid);
}
#[cfg(windows)]
#[test]
fn alternate_data_stream_and_sqlite_sidecars_are_not_export_targets() {
    let dir = temp_dir();
    let main = dir.join("clock.sqlite");
    std::fs::write(&main, b"synthetic database").unwrap();
    for file in [
        "clock.sqlite-wal",
        "clock.sqlite-shm",
        "clock.sqlite:backup.json",
    ] {
        let path = dir.join(file);
        assert!(backup().write_file(&path).is_err());
    }
    assert_eq!(std::fs::read(&main).unwrap(), b"synthetic database");
    assert_eq!(dir.read_dir().unwrap().count(), 1);
}
#[test]
fn failed_backup_preserves_other_manual_json_in_same_directory() {
    let dir = temp_dir();
    let existing = dir.join("manual-other.json");
    let b = backup();
    b.write_file(&existing).unwrap();
    let blocked = dir.join("blocked.json");
    std::fs::create_dir(&blocked).unwrap();
    assert!(backup().write_file(&blocked).is_err());
    assert_eq!(Backup::read_file(&existing).unwrap().uuid, b.uuid);
    assert_eq!(dir.read_dir().unwrap().count(), 2);
}
