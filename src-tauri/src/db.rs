use crate::model::*;
use anyhow::{ensure, Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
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
#[derive(Serialize, Deserialize)]
struct Envelope {
    sha256: String,
    data: Backup,
}
fn hash(b: &Backup) -> Result<String> {
    Ok(format!("{:x}", Sha256::digest(serde_json::to_vec(b)?)))
}
impl Backup {
    pub fn bytes(&self) -> Result<Vec<u8>> {
        Ok(serde_json::to_vec(
            &serde_json::json!({"sha256":hash(self)?,"data":self}),
        )?)
    }
    pub fn read(data: &[u8]) -> Result<Self> {
        ensure!(data.len() <= 128 * 1024 * 1024, "size");
        let e: Envelope = serde_json::from_slice(data)?;
        let b = e.data;
        ensure!(b.schema == 1 && hash(&b)? == e.sha256, "checksum");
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
    let dest = dir.join(format!("before-{}.sqlite", id()));
    db.backup("main", &dest, None)?;
    verify(&Connection::open(dest)?)
}
fn write_session(c: &Connection, s: &Session, active: bool, running: bool) -> Result<()> {
    c.execute("INSERT INTO sessions VALUES(?1,?2,?3,?4,?5,?6)
 ON CONFLICT(id) DO UPDATE SET body=excluded.body, active=excluded.active, running=excluded.running",
 params![s.id,s.subject,s.start,serde_json::to_string(s)?,active,running])?;
    Ok(())
}
impl Store {
    pub fn open(dir: &Path) -> Result<Self> {
        std::fs::create_dir_all(dir)?;
        let mut conn = Connection::open(dir.join("clock.sqlite"))?;
        conn.busy_timeout(std::time::Duration::from_millis(800))?;
        let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        ensure!(version <= 1, "future schema");
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;PRAGMA synchronous=FULL;PRAGMA foreign_keys=ON;",
        )?;
        if version == 0 {
            ensure!(
                conn.query_row(
                    "SELECT count(*) FROM sqlite_master WHERE type='table'",
                    [],
                    |r| r.get::<_, i64>(0)
                )? == 0,
                "unknown database"
            );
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
        let tx = self.conn.transaction()?;
        if let Some(s) = closed {
            write_session(&tx, s, false, false)?
        }
        if let Some(s) = &t.current {
            write_session(&tx, s, true, t.running)?
        }
        if let Some(sub) = delete {
            tx.execute("DELETE FROM sessions WHERE subject=? AND active=0", [sub])?;
        }
        if let Some(p) = profile {
            p.validate()?;
            tx.execute("UPDATE profile SET body=?", [serde_json::to_string(p)?])?;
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
            if actual != self.rev + 1 {
                return Err(error.into());
            }
        }
        self.rev += 1;
        if let Some(p) = profile {
            self.profile = p.clone()
        }
        Ok(())
    }
    pub fn history(&self, all: bool) -> Result<Vec<Session>> {
        let mut stmt = self
            .conn
            .prepare("SELECT body FROM sessions WHERE active=0 OR ? ORDER BY start DESC,id")?;
        let rows = stmt.query_map([all], |r| r.get::<_, String>(0))?;
        rows.map(|r| Ok(serde_json::from_str(&r?)?)).collect()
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
        safety(&self.conn, &self.dir).context("safety")?;
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM sessions", [])?;
        for s in &b.sessions {
            write_session(&tx, s, false, false)?
        }
        tx.execute(
            "UPDATE profile SET body=?,rev=rev+1",
            [serde_json::to_string(&b.profile)?],
        )?;
        verify(&tx)?;
        tx.commit()?;
        self.rev += 1;
        self.profile = b.profile;
        Ok(())
    }
}
