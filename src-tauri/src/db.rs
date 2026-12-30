use crate::model::*;
use anyhow::{ensure, Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{BufWriter, Read, Write},
    path::{Path, PathBuf},
};

pub struct Store {
    conn: Connection,
    dir: PathBuf,
    pub rev: i64,
    pub profile: Profile,
    pub recovered: bool,
}
#[derive(Serialize, Deserialize, Clone)]
pub struct Backup {
    pub schema: u8,
    pub uuid: String,
    pub created: i64,
    pub revision: i64,
    pub parent: Option<String>,
    pub device: String,
    pub profile: Profile,
    pub sessions: Vec<Session>,
}
// An import confirmation identifies exactly the displayed backup and local revision.
pub struct PendingImport {
    backup: Backup,
    token: String,
    revision: i64,
}
impl PendingImport {
    pub fn new(backup: Backup, revision: i64) -> Self {
        Self {
            backup,
            token: id(),
            revision,
        }
    }
    pub fn token(&self) -> &str {
        &self.token
    }
    pub fn backup(&self) -> &Backup {
        &self.backup
    }
    pub fn matches_token(&self, token: &str) -> bool {
        self.token == token
    }
    pub fn validate(&self, token: &str, revision: i64) -> Result<()> {
        ensure!(
            self.matches_token(token) && self.revision == revision,
            "stale"
        );
        Ok(())
    }
    pub fn into_backup(self) -> Backup {
        self.backup
    }
}
#[derive(Serialize, Deserialize)]
struct Envelope {
    sha256: String,
    data: Backup,
}
const MAX_BACKUP_SIZE: usize = 128 * 1024 * 1024;

// Hash the canonical struct serialization used by existing schema-1 backups
// directly, without allocating a second copy of the full history.
struct HashWriter(Sha256);
impl Write for HashWriter {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        self.0.update(data);
        Ok(data.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
fn hash(b: &Backup) -> Result<String> {
    let mut writer = HashWriter(Sha256::new());
    serde_json::to_writer(&mut writer, b)?;
    Ok(format!("{:x}", writer.0.finalize()))
}

#[derive(Serialize)]
struct EnvelopeRef<'a> {
    sha256: String,
    data: &'a Backup,
}

fn is_json(path: &Path) -> bool {
    // Do not write to Windows alternate data streams (including our temp file).
    #[cfg(windows)]
    if path
        .file_name()
        .is_none_or(|name| name.to_string_lossy().contains(':'))
    {
        return false;
    }
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
}

fn read_limited(reader: impl Read, limit: usize) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    reader.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= limit, "size");
    Ok(bytes)
}

// Write only to our unique same-directory temporary file, and never replace
// the existing selected backup until the complete new content is durable.
fn atomic_json_file(path: &Path, write: impl FnOnce(&mut File) -> Result<()>) -> Result<()> {
    ensure!(is_json(path), "invalid");
    match fs::symlink_metadata(path) {
        Ok(meta) => ensure!(meta.file_type().is_file(), "invalid"),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    let tmp = path.with_extension(format!("{}.tmp", id()));
    // A create_new failure did not create this path; never remove a preexisting file.
    let mut file = File::create_new(&tmp)?;
    let result = write(&mut file).and_then(|_| Ok(file.sync_all()?));
    drop(file);
    let result = result.and_then(|_| Ok(fs::rename(&tmp, path)?));
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

struct LimitedWriter<W> {
    inner: W,
    remaining: usize,
    exceeded: bool,
}
impl<W: Write> Write for LimitedWriter<W> {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        if data.len() > self.remaining {
            self.exceeded = true;
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "size"));
        }
        let n = self.inner.write(data)?;
        self.remaining -= n;
        Ok(n)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}
impl Backup {
    // Keep the manual JSON format and canonical checksum, but stream the file
    // instead of allocating the entire serialized history before writing.
    pub fn write_file(&self, path: &Path) -> Result<()> {
        self.write_file_with_limit(path, MAX_BACKUP_SIZE)
    }
    fn write_file_with_limit(&self, path: &Path, limit: usize) -> Result<()> {
        atomic_json_file(path, |file| {
            let envelope = EnvelopeRef {
                sha256: hash(self)?,
                data: self,
            };
            let mut writer = LimitedWriter {
                inner: BufWriter::with_capacity(64 * 1024, file),
                remaining: limit,
                exceeded: false,
            };
            let written = serde_json::to_writer(&mut writer, &envelope);
            ensure!(!writer.exceeded, "size");
            written?;
            writer.flush()?;
            Ok(())
        })
    }
    pub fn read_file(path: &Path) -> Result<Self> {
        ensure!(is_json(path) && fs::metadata(path)?.is_file(), "invalid");
        let file = File::open(path)?;
        let metadata = file.metadata()?;
        ensure!(
            metadata.is_file() && metadata.len() <= MAX_BACKUP_SIZE as u64,
            "size"
        );
        Self::read(&read_limited(file, MAX_BACKUP_SIZE)?)
    }

    #[cfg(test)]
    pub fn bytes(&self) -> Result<Vec<u8>> {
        Ok(serde_json::to_vec(&EnvelopeRef {
            sha256: hash(self)?,
            data: self,
        })?)
    }
    pub fn read(data: &[u8]) -> Result<Self> {
        ensure!(data.len() <= MAX_BACKUP_SIZE, "size");
        let e: Envelope = serde_json::from_slice(data)?;
        let b = e.data;
        ensure!(b.schema == 1 && hash(&b)? == e.sha256, "checksum");
        ensure!(valid_id(&b.uuid) && valid_timestamp(b.created) && b.revision >= 0, "invalid");
        b.profile.validate()?;
        let subjects = b.profile.subjects.iter().map(|s| s.id.as_str()).collect();
        let mut ids = HashSet::new();
        for s in &b.sessions {
            s.validate(&subjects, &mut ids)?
        }
        Ok(b)
    }
}
fn verify(db: &Connection) -> Result<()> {
    let s: String = db.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
    ensure!(
        s == "ok" && !db.prepare("PRAGMA foreign_key_check")?.exists([])?,
        "integrity"
    );
    Ok(())
}
fn safety(db: &Connection, dir: &Path) -> Result<()> {
    let stem = format!("before-{}.sqlite", id());
    let dest = dir.join(&stem);
    let temp = dir.join(format!("{stem}.tmp"));
    // Reserve our own unique temporary file. Only a complete, verified
    // SQLite snapshot earns the visible before-*.sqlite recovery name.
    drop(File::create_new(&temp)?);
    let sidecars: Vec<PathBuf> = ["-journal", "-wal", "-shm"]
        .iter()
        .map(|suffix| {
            let mut path = temp.as_os_str().to_os_string();
            path.push(suffix);
            PathBuf::from(path)
        })
        .collect();
    let result = (|| -> Result<()> {
        db.backup("main", &temp, None)?;
        verify(&Connection::open(&temp)?)?;
        // Never publish a main file that still depends on a temp sidecar.
        ensure!(sidecars.iter().all(|p| !p.exists()) && !dest.exists(), "safety");
        fs::rename(&temp, &dest)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
        for path in sidecars {
            let _ = fs::remove_file(path);
        }
    }
    result
}
fn write_session(c: &Connection, s: &Session, active: bool, running: bool) -> Result<bool> {
    let changed = c.execute(
        "INSERT INTO sessions VALUES(?1,?2,?3,?4,?5,?6)
 ON CONFLICT(id) DO UPDATE SET body=excluded.body, active=excluded.active, running=excluded.running
 WHERE body<>excluded.body OR active<>excluded.active OR running<>excluded.running",
        params![
            s.id,
            s.subject,
            s.start,
            serde_json::to_string(s)?,
            active,
            running
        ],
    )?;
    Ok(changed != 0)
}
fn validate_history(conn: &Connection, profile: &Profile, all: bool, collect: bool) -> Result<Vec<Session>> {
    let subjects = profile.subjects.iter().map(|s| s.id.as_str()).collect();
    let mut ids = HashSet::new();
    let mut sessions = Vec::new();
    let mut saw_active = false;
    let mut stmt = conn.prepare("SELECT id,subject,start,body,active,running FROM sessions WHERE active=0 OR ? ORDER BY start DESC,id")?;
    let mut rows = stmt.query([all])?;
    while let Some(row) = rows.next()? {
        let session: Session = serde_json::from_str(&row.get::<_, String>(3)?)?;
        let active: i64 = row.get(4)?;
        let running: i64 = row.get(5)?;
        ensure!(row.get::<_, String>(0)? == session.id && row.get::<_, String>(1)? == session.subject &&
            row.get::<_, i64>(2)? == session.start && (0..=1).contains(&active) &&
            (0..=active).contains(&running) && (active == 0 || !saw_active), "invalid history");
        saw_active |= active == 1;
        session.validate(&subjects, &mut ids)?;
        if collect { sessions.push(session); }
    }
    Ok(sessions)
}
impl Store {
    pub fn open(dir: &Path) -> Result<Self> {
        std::fs::create_dir_all(dir)?;
        let mut conn = Connection::open(dir.join("clock.sqlite"))?;
        conn.busy_timeout(std::time::Duration::from_millis(800))?;
        let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        ensure!(version >= 0, "unknown database");
        ensure!(version <= 1, "future schema");
        // Reject unrelated schema-0 databases, including view-only schemas,
        // before changing their persistent journal mode.
        if version == 0 {
            ensure!(
                conn.query_row(
                    "SELECT count(*) FROM sqlite_master",
                    [],
                    |r| r.get::<_, i64>(0)
                )? == 0,
                "unknown database"
            );
        }
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;PRAGMA synchronous=FULL;PRAGMA foreign_keys=ON;",
        )?;
        if version == 0 {
            conn.execute_batch("BEGIN;
 CREATE TABLE profile (id INTEGER PRIMARY KEY CHECK(id=1), body TEXT NOT NULL,rev INTEGER NOT NULL);
 CREATE TABLE sessions (id TEXT PRIMARY KEY,subject TEXT NOT NULL,start INTEGER NOT NULL,body TEXT NOT NULL,active INTEGER NOT NULL,running INTEGER NOT NULL CHECK(running<=active));
 CREATE UNIQUE INDEX single_session ON sessions(active) WHERE active=1;
 CREATE UNIQUE INDEX single_running ON sessions(running) WHERE running=1;
 CREATE INDEX by_start ON sessions(start);
 INSERT INTO profile VALUES(1,'{}',0);
 PRAGMA user_version=1;COMMIT;")?;
        }
        verify(&conn)?;
        let (body, mut rev): (String, i64) =
            conn.query_row("SELECT body,rev FROM profile WHERE id=1", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?;
        let profile = if body == "{}" {
            Profile::default()
        } else {
            serde_json::from_str(&body)?
        };
        profile.validate()?;
        ensure!(rev >= 0 && rev < i64::MAX, "revision");
        validate_history(&conn, &profile, true, false)?;
        let tx = conn.transaction()?;
        let old: Option<String> = tx
            .query_row("SELECT body FROM sessions WHERE active=1", [], |r| r.get(0))
            .optional()?;
        let recovered = old.is_some();
        if let Some(raw) = old {
            let mut s: Session = serde_json::from_str(&raw)?;
            s.recovered = true;
            write_session(&tx, &s, false, false)?;
            tx.execute("UPDATE profile SET rev=rev+1", [])?;
            rev += 1;
        }
        tx.commit()?;
        Ok(Self {
            conn,
            profile,
            dir: dir.to_owned(),
            rev,
            recovered,
        })
    }
    pub fn save(
        &mut self,
        t: &Timer,
        closed: Option<&Session>,
        profile: Option<&Profile>,
        delete: Option<&str>,
    ) -> Result<()> {
        let next = self.rev.checked_add(1).context("revision")?;
        let tx = self.conn.transaction()?;
        let mut changed = false;
        if let Some(s) = closed {
            changed |= write_session(&tx, s, false, false)?;
        }
        if let Some(s) = &t.current {
            changed |= write_session(&tx, s, true, t.running)?;
        }
        if let Some(sub) = delete {
            changed |= tx.execute("DELETE FROM sessions WHERE subject=? AND active=0", [sub])? != 0;
        }
        if let Some(p) = profile {
            p.validate()?;
            let body = serde_json::to_string(p)?;
            changed |= tx.execute("UPDATE profile SET body=?1 WHERE body<>?1", [&body])? != 0;
        }
        // Eye-care break/reset or repeating an unchanged setting should not
        // advance the durable revision or write unchanged data.
        if !changed {
            ensure!(
                tx.query_row("SELECT rev FROM profile WHERE id=1", [], |r| r
                    .get::<_, i64>(0))?
                    == self.rev,
                "revision"
            );
            return Ok(());
        }
        ensure!(
            tx.execute("UPDATE profile SET rev=rev+1 WHERE rev=?", [self.rev])? == 1,
            "revision"
        );
        if let Err(error) = tx.commit() {
            // Resolve a lost commit acknowledgement using the single writer's durable revision.
            let actual: i64 =
                self.conn
                    .query_row("SELECT rev FROM profile WHERE id=1", [], |r| r.get(0))?;
            if actual != next {
                return Err(error.into());
            }
        }
        self.rev = next;
        if let Some(p) = profile {
            self.profile = p.clone()
        }
        Ok(())
    }
    pub fn history(&self, all: bool) -> Result<Vec<Session>> {
        // Read revision and rows in one SQLite snapshot. Otherwise a competing
        // writer can mix new history with this Store's cached profile/revision.
        let tx = self.conn.unchecked_transaction()?;
        ensure!(
            tx.query_row("SELECT rev FROM profile WHERE id=1", [], |r| r.get::<_, i64>(0))? == self.rev,
            "stale"
        );
        let sessions = validate_history(&tx, &self.profile, all, true)?;
        tx.commit()?;
        Ok(sessions)
    }
    pub fn snapshot(&self, device: String, parent: Option<String>) -> Result<Backup> {
        Ok(Backup {
            schema: 1,
            uuid: id(),
            created: chrono::Utc::now().timestamp_millis(),
            revision: self.rev,
            parent,
            device,
            profile: self.profile.clone(),
            sessions: self.history(true)?,
        })
    }
    pub fn restore(&mut self, b: Backup) -> Result<()> {
        // The confirmation refers to the durable local revision, not just
        // this process's cached copy. Fail on a competing writer before making
        // a safety backup and again inside the replacement transaction.
        ensure!(
            self.conn
                .query_row("SELECT rev FROM profile WHERE id=1", [], |r| r
                    .get::<_, i64>(0))?
                == self.rev,
            "stale"
        );
        let next = self.rev.checked_add(1).context("revision")?;
        safety(&self.conn, &self.dir).context("safety")?;
        let tx = self.conn.transaction()?;
        ensure!(
            tx.execute(
                "UPDATE profile SET body=?1,rev=?2 WHERE rev=?3",
                params![serde_json::to_string(&b.profile)?, next, self.rev],
            )? == 1,
            "stale"
        );
        tx.execute("DELETE FROM sessions", [])?;
        for s in &b.sessions {
            write_session(&tx, s, false, false)?;
        }
        verify(&tx)?;
        if let Err(error) = tx.commit() {
            let actual: i64 = self.conn.query_row("SELECT rev FROM profile WHERE id=1", [], |r| r.get(0))?;
            if actual != next { return Err(error.into()); }
        }
        self.rev = next;
        self.profile = b.profile;
        Ok(())
    }
}

#[cfg(test)]
mod storage_tests;

#[cfg(test)]
mod local_io_tests;

#[cfg(test)]
mod rereview_tests;

#[cfg(test)]
mod ultra_tests;
