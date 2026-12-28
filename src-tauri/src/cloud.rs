use crate::{
    db::{Backup, Store},
    model::id,
};
use anyhow::{ensure, Context, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    io::{BufRead, Write},
    net::TcpListener,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering::SeqCst},
        mpsc, Arc,
    },
    time::{Duration, Instant},
};
use ureq::{
    tls::{RootCerts, TlsConfig, TlsProvider},
    Agent,
};
use url::Url;
#[cfg(windows)]
use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::*};

#[cfg(test)]
mod tests;
const FILES: &str = "https://www.googleapis.com/drive/v3/files";
const UPLOAD: &str = "https://www.googleapis.com/upload/drive/v3/files";
const SCOPE: &str = "https://www.googleapis.com/auth/drive.appdata";

#[derive(Deserialize)]
struct Client {
    client_id: String,
    #[serde(default)]
    client_secret: String,
}
#[derive(Clone, Default, Serialize, Deserialize)]
struct Link {
    refresh: String,
    account: String,
    device: String,
    known: Vec<String>,
    head: Option<String>,
    last: i64,
    revision: i64,
}
#[derive(Clone, Serialize, Deserialize)]
struct File {
    id: String,
    created: i64,
    size: i64,
    uuid: String,
}
#[cfg(target_os = "macos")]
const SERVICE: &str = "dev.katten377.carbonclock.drive";
#[cfg(target_os = "macos")]
fn protect(bytes: &[u8], encode: bool) -> Result<Vec<u8>> {
    use security_framework::passwords::{get_generic_password, set_generic_password};
    let mut link: Link = serde_json::from_slice(bytes)?;
    if encode {
        set_generic_password(SERVICE, &link.account, link.refresh.as_bytes())?;
        link.refresh.clear();
    } else {
        link.refresh = String::from_utf8(get_generic_password(SERVICE, &link.account)?)?;
    }
    Ok(serde_json::to_vec(&link)?)
}
#[cfg(windows)]
fn protect(bytes: &[u8], encode: bool) -> Result<Vec<u8>> {
    unsafe {
        let src = CRYPT_INTEGER_BLOB {
            cbData: bytes.len().try_into()?,
            pbData: bytes.as_ptr() as _,
        };
        let mut dst = CRYPT_INTEGER_BLOB::default();
        use std::ptr::null;
        let empty = std::ptr::null_mut();
        let ok = if encode {
            CryptProtectData(
                &src,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut dst,
            )
        } else {
            CryptUnprotectData(
                &src,
                empty,
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut dst,
            )
        };
        ensure!(ok != 0, "DPAPI");
        let v = std::slice::from_raw_parts(dst.pbData, dst.cbData as usize).to_vec();
        LocalFree(dst.pbData.cast());
        Ok(v)
    }
}
fn agent() -> Agent {
    Agent::config_builder()
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(35)))
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .build()
        .into()
}
fn field(v: &Value, key: &str) -> Result<String> {
    Ok(v[key]
        .as_str()
        .filter(|x| !x.is_empty())
        .context("response")?
        .to_owned())
}
fn token(http: &Agent, endpoint: &str, c: &Client, params: &[(&str, &str)]) -> Result<Value> {
    let mut form = params.to_vec();
    form.push(("client_id", &c.client_id));
    if !c.client_secret.is_empty() {
        form.push(("client_secret", &c.client_secret))
    }
    Ok(http
        .post(endpoint)
        .send_form(form)?
        .body_mut()
        .read_json()?)
}
fn login(http: &Agent, c: &Client, cancel: &AtomicBool) -> Result<Value> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    listener.set_nonblocking(true)?;
    let redirect = format!("http://{}/", listener.local_addr()?);
    let verifier = format!("{}{}", id(), id());
    let state = id();
    let mut url = Url::parse("https://accounts.google.com/o/oauth2/v2/auth")?;
    url.query_pairs_mut().extend_pairs([
        ("client_id", c.client_id.as_str()),
        ("scope", SCOPE),
        ("redirect_uri", &redirect),
        ("response_type", "code"),
        ("prompt", "consent"),
        ("access_type", "offline"),
        ("state", &state),
        ("code_challenge_method", "S256"),
        (
            "code_challenge",
            &URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes())),
        ),
    ]);
    open::that(url.as_str())?;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(150) && !cancel.load(SeqCst) {
        if let Ok((mut stream, _)) = listener.accept() {
            stream.set_read_timeout(Some(Duration::from_secs(2)))?;
            let mut line = String::new();
            std::io::BufReader::new(&stream).read_line(&mut line)?;
            let Some(path) = line
                .strip_prefix("GET ")
                .and_then(|s| s.split_whitespace().next())
            else {
                continue;
            };
            if !path.starts_with("/?") {
                continue;
            }
            let u = Url::parse(&format!("http://localhost{path}"))?;
            let get = |name: &str| {
                u.query_pairs()
                    .find(|p| p.0 == name)
                    .map(|p| p.1.into_owned())
            };
            if get("state").as_deref() != Some(&state) {
                continue;
            }
            let _=stream.write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: text/plain\r\n\r\nCarbonClock - You can close this tab.");
            let code = get("code").context("cancelled")?;
            return token(
                http,
                "https://oauth2.googleapis.com/token",
                c,
                &[
                    ("grant_type", "authorization_code"),
                    ("code", &code),
                    ("code_verifier", &verifier),
                    ("redirect_uri", &redirect),
                ],
            );
        }
        std::thread::sleep(Duration::from_millis(100))
    }
    anyhow::bail!("cancelled")
}
fn list(http: &Agent, endpoint: &str, auth: &str) -> Result<Vec<File>> {
    let mut files = vec![];
    let mut page = String::new();
    loop {
        let mut req = http
            .get(endpoint)
            .header("Authorization", auth)
            .query("spaces", "appDataFolder")
            .query("q", "trashed = false")
            .query("fields", "nextPageToken,files(id,size,appProperties)")
            .query("pageSize", "1000");
        if !page.is_empty() {
            req = req.query("pageToken", &page)
        }
        let data: Value = req.call()?.body_mut().read_json()?;
        for f in data["files"].as_array().context("files")? {
            let props = &f["appProperties"];
            if props["app"] != "carbonclock" {
                continue;
            }
            let id = field(f, "id")?;
            ensure!(
                id.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'),
                "id"
            );
            files.push(File {
                id,
                uuid: field(props, "uuid")?,
                created: field(props, "created")?.parse()?,
                size: field(f, "size")?.parse()?,
            });
        }
        let Some(next) = data["nextPageToken"].as_str() else {
            break;
        };
        page = next.into()
    }
    files.sort_by_key(|x| std::cmp::Reverse(x.created));
    Ok(files)
}
fn upload(http: &Agent, endpoint: &str, auth: &str, b: &Backup) -> Result<File> {
    let bytes = b.bytes()?;
    let boundary = id();
    let meta = json!({"name":format!("CarbonClock-{}.json",b.uuid),"parents":["appDataFolder"],"appProperties":{"app":"carbonclock","uuid":b.uuid,"created":b.created.to_string()}});
    let mut body=format!("--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{meta}\r\n--{boundary}\r\nContent-Type: application/json\r\n\r\n").into_bytes();
    body.extend_from_slice(&bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    let res: Value = http
        .post(endpoint)
        .header("Authorization", auth)
        .query("uploadType", "multipart")
        .query("fields", "id,size")
        .header(
            "Content-Type",
            format!("multipart/related; boundary={boundary}"),
        )
        .send(&body)?
        .body_mut()
        .read_json()?;
    let size = field(&res, "size")?.parse()?;
    ensure!(size == bytes.len() as i64, "size");
    Ok(File {
        id: field(&res, "id")?,
        uuid: b.uuid.clone(),
        created: b.created,
        size,
    })
}
struct Response {
    link: Link,
    files: Vec<File>,
    restore: Option<Backup>,
    conflict: bool,
}
fn changed(link: &Link, files: &[File]) -> bool {
    files.iter().any(|f| !link.known.contains(&f.uuid))
}
fn request(
    dir: PathBuf,
    mut link: Link,
    action: String,
    selected: String,
    snapshot: Option<Backup>,
    cancel: Arc<AtomicBool>,
) -> Result<Response> {
    let cfg: Value = serde_json::from_slice(&std::fs::read(dir.join("oauth.json"))?)?;
    let c: Client = serde_json::from_value(cfg["installed"].clone())?;
    let http = agent();
    let tokens = if action == "login" {
        login(&http, &c, &cancel)?
    } else {
        token(
            &http,
            "https://oauth2.googleapis.com/token",
            &c,
            &[
                ("refresh_token", &link.refresh),
                ("grant_type", "refresh_token"),
            ],
        )?
    };
    let auth = format!("Bearer {}", field(&tokens, "access_token")?);
    let about: Value = http
        .get("https://www.googleapis.com/drive/v3/about")
        .query("fields", "user(permissionId)")
        .header("Authorization", &auth)
        .call()?
        .body_mut()
        .read_json()?;
    let account = field(&about["user"], "permissionId")?;
    if action == "login" {
        link = Link {
            refresh: field(&tokens, "refresh_token")?,
            account,
            device: id(),
            revision: -1,
            ..Default::default()
        }
    } else {
        ensure!(link.account == account, "account")
    }
    let mut files = list(&http, FILES, &auth)?;
    let mut conflict = changed(&link, &files);
    let mut restore = None;
    ensure!(!cancel.load(SeqCst), "cancelled");
    if action == "delete" || action == "restore" {
        let file = files.iter().find(|f| f.id == selected).context("missing")?;
        let url = format!("{FILES}/{}", file.id);
        if action == "delete" {
            http.delete(url).header("Authorization", &auth).call()?;
            files.retain(|x| x.id != selected);
            conflict = changed(&link, &files)
        } else {
            let bytes = http
                .get(url)
                .query("alt", "media")
                .header("Authorization", &auth)
                .call()?
                .body_mut()
                .with_config()
                .limit(128 * 1024 * 1024)
                .read_to_vec()?;
            let backup = Backup::read(&bytes)?;
            ensure!(file.uuid == backup.uuid, "revision");
            link.head = Some(backup.uuid.clone());
            link.last = backup.created;
            restore = Some(backup);
            conflict = false;
        }
    } else if let Some(b) = snapshot {
        if !conflict || action == "separate" {
            let f = upload(&http, UPLOAD, &auth, &b)?;
            link.last = f.created;
            link.head = Some(f.uuid.clone());
            link.revision = b.revision;
            files.insert(0, f);
            conflict = false;
        }
    }
    if !conflict {
        link.known = files.iter().map(|x| x.uuid.clone()).collect()
    }
    Ok(Response {
        link,
        files,
        restore,
        conflict,
    })
}
pub struct Cloud {
    dir: PathBuf,
    configured: bool,
    link: Link,
    files: Vec<File>,
    conflict: bool,
    error: bool,
    pending: Option<mpsc::Receiver<Result<Response>>>,
    cancel: Arc<AtomicBool>,
    due: i64,
    first: i64,
    seen: i64,
    retries: u32,
}
impl Cloud {
    pub fn new(dir: PathBuf, qa: bool) -> Self {
        let configured = !qa && dir.join("oauth.json").is_file();
        let link = if configured {
            std::fs::read(dir.join("drive.bin"))
                .ok()
                .and_then(|b| protect(&b, false).ok())
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or_default()
        } else {
            Link::default()
        };
        Self {
            dir,
            configured,
            link,
            files: vec![],
            conflict: false,
            error: false,
            pending: None,
            cancel: Arc::default(),
            due: 0,
            first: 0,
            seen: -1,
            retries: 0,
        }
    }
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }
    pub fn state(&self) -> Value {
        json!({"configured":self.configured,"connected":!self.link.refresh.is_empty(),"busy":self.busy(),"conflict":self.conflict,"error":self.error,"last":self.link.last,"files":self.files})
    }
    pub fn action(&mut self, db: &Store, action: &str, file: &str) -> Result<()> {
        ensure!(self.configured, "invalid");
        if action == "logout" {
            self.cancel.store(true, SeqCst);
            #[cfg(target_os = "macos")]
            if !self.link.account.is_empty() {
                security_framework::passwords::delete_generic_password(
                    SERVICE,
                    &self.link.account,
                )?;
            }
            let path = self.dir.join("drive.bin");
            if path.exists() {
                std::fs::remove_file(path)?
            }
            *self = Self::new(self.dir.clone(), false);
            return Ok(());
        }
        ensure!(
            !self.busy()
                && ["upload", "login", "list", "separate", "delete", "restore"].contains(&action),
            "busy"
        );
        ensure!(
            (action == "login") == self.link.refresh.is_empty(),
            "invalid"
        );
        let snapshot = if action == "upload" || action == "separate" {
            Some(db.snapshot(
                self.link.device.clone(),
                if action == "separate" {
                    None
                } else {
                    self.link.head.clone()
                },
            )?)
        } else {
            None
        };

        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        self.error = false;
        let link = self.link.clone();
        let dir = self.dir.clone();
        let cancel = self.cancel.clone();
        let action = action.to_string();
        let file = file.to_owned();
        std::thread::spawn(move || {
            let _ = tx.send(request(dir, link, action, file, snapshot, cancel));
        });
        Ok(())
    }
    fn finish(&mut self, mut r: Response, db: &mut Store, can_restore: bool) -> Result<bool> {
        let restore = r.restore.is_some();
        if let Some(b) = r.restore {
            ensure!(can_restore, "busy");
            db.restore(b)?;
            r.link.revision = db.rev
        }
        let data = protect(&serde_json::to_vec(&r.link)?, true)?;
        let temp = self.dir.join("drive.tmp");
        std::fs::write(&temp, data)?;
        std::fs::rename(temp, self.dir.join("drive.bin"))?;
        self.link = r.link;
        self.files = r.files;
        self.conflict = r.conflict;
        self.first = 0;
        self.due = 0;
        self.retries = 0;
        self.seen = -1;
        Ok(restore)
    }
    pub fn poll(&mut self, db: &mut Store, can_restore: bool, now: i64) -> bool {
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return false,
                result => {
                    self.pending = None;
                    if let Some(ok) = result
                        .ok()
                        .and_then(|r| r.ok())
                        .and_then(|r| self.finish(r, db, can_restore).ok())
                    {
                        return ok;
                    }
                    self.error = true;
                    self.retries = (self.retries + 1).min(6);
                    self.due = now + (1 << self.retries) * 30000;
                    return false;
                }
            }
        }
        if !self.link.refresh.is_empty() && !self.conflict && self.link.revision != db.rev {
            if self.seen != db.rev && self.retries == 0 {
                self.seen = db.rev;
                if self.first == 0 {
                    self.first = now
                }
                self.due = (now + 60000).min(self.first + 900000)
            }
            if now >= self.due && self.action(db, "upload", "").is_err() {
                self.error = true;
                self.due = now + 60000
            }
        }
        false
    }
}
