//! Google Drive sync: the same notebooks, folders and pictures on every device signed in to the
//! same Google account. Everything is kept in a "Pen Notes" folder in the person's Drive. The app
//! asks only for the `drive.file` permission, so it can see the files it made itself and never
//! the person's other Drive files. (Google's "sign in on another device" flow doesn't allow the
//! hidden appDataFolder permission, `drive.appdata`.)
//!
//! Sign-in depends on the kind of key (OAuth client) the app has:
//! - "Desktop app" (the one built into the app): the browser opens Google's page, the person
//!   chooses their account and allows access, and Google sends the answer back to the app through
//!   a one-off address on this device (http://127.0.0.1:port). Nothing to type or paste.
//! - "TVs and Limited Input devices": Google's "sign in on another device" flow. The app shows a
//!   short code, copies it and opens google.com/device, where the person pastes it (or types it
//!   on any other phone or computer).
//!
//! The app finds out which kind it has by asking for a code first: Google refuses that to a
//! "Desktop app" key, and the app then uses the browser.
//!
//! Merging: every notebook and folder has an id and the time it was last changed; for each one the
//! newest version wins. Deletions are remembered (with their time) so they reach other devices too.
//!
//! Checking often is cheap: the sign-in token and the folder are kept between syncs, and when
//! nothing changed here and Drive's copy is the one this device last saw, a sync is one small
//! request (the list of files) and downloads nothing.

use crate::model::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const SCOPE: &str = "https://www.googleapis.com/auth/drive.file";
const FOLDER_NAME: &str = "Pen Notes";
const FOLDER_MIME: &str = "application/vnd.google-apps.folder";
const LIBRARY_FILE: &str = "pen-notes-library.json";
const PICTURE_PREFIX: &str = "pic-";

/// The client id and secret in a key file from Google: the JSON that Google Cloud's "Download
/// JSON" gives ({"installed": {"client_id": …, "client_secret": …}}), or a flat
/// {"client_id": …, "client_secret": …}.
pub fn parse_key(text: &str) -> Option<(String, String)> {
    let v: Value = serde_json::from_str(text).ok()?;
    let find = |key: &str| -> Option<String> {
        if let Some(s) = v.get(key).and_then(|s| s.as_str()) {
            return Some(s.trim().to_owned());
        }
        v.as_object()?.values().find_map(|inner| inner.get(key).and_then(|s| s.as_str())).map(|s| s.trim().to_owned())
    };
    let (id, secret) = (find("client_id")?, find("client_secret")?);
    (id.ends_with(".apps.googleusercontent.com") && !secret.is_empty()).then_some((id, secret))
}

/// Where a key file downloaded from Google would be.
fn key_folders() -> Vec<PathBuf> {
    #[cfg(target_os = "android")]
    {
        crate::android_files::pdf_folders()
    }
    #[cfg(not(target_os = "android"))]
    {
        [dirs::download_dir(), dirs::desktop_dir(), dirs::document_dir()].into_iter().flatten().collect()
    }
}

/// The newest key file from Google in the usual download folders ("client_secret_….json", or a
/// "google-client.json"), with its client id and secret.
pub fn find_key_file() -> Option<(PathBuf, String, String)> {
    let mut found: Vec<(std::time::SystemTime, PathBuf, String, String)> = Vec::new();
    for dir in key_folders() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_lowercase();
            if !(name == "google-client.json" || (name.starts_with("client_secret") && name.ends_with(".json"))) {
                continue;
            }
            let Ok(meta) = e.metadata() else { continue };
            if meta.len() > 64 * 1024 {
                continue;
            }
            let Some((id, secret)) = std::fs::read_to_string(e.path()).ok().and_then(|t| parse_key(&t)) else { continue };
            found.push((meta.modified().unwrap_or(std::time::UNIX_EPOCH), e.path(), id, secret));
        }
    }
    found.sort_by_key(|f| f.0);
    found.pop().map(|(_, p, id, secret)| (p, id, secret))
}

/// A Google sign-in key built into the app (from google-client.json at build time), if any.
pub fn built_in_client() -> Option<(String, String)> {
    match (option_env!("PEN_NOTES_GOOGLE_CLIENT_ID"), option_env!("PEN_NOTES_GOOGLE_CLIENT_SECRET")) {
        (Some(id), Some(secret)) if !id.trim().is_empty() => Some((id.trim().to_owned(), secret.trim().to_owned())),
        _ => None,
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct SyncConfig {
    pub client_id: String,
    pub client_secret: String,
    pub refresh_token: Option<String>,
    #[serde(default)]
    pub last_sync: i64,
}

/// What travels through Drive.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct SyncDoc {
    pub notebooks: Vec<Notebook>,
    pub folders: Vec<Folder>,
    pub deleted: Vec<Deleted>,
    /// The person's own symbols (Σ, α, …), the same on every device.
    #[serde(default)]
    pub symbols: Vec<Symbol>,
}

impl SyncDoc {
    pub fn of(lib: &Library) -> Self {
        Self { notebooks: lib.notebooks.clone(), folders: lib.folders.clone(), deleted: lib.deleted.clone(), symbols: lib.symbols.clone() }
    }

    fn picture_ids(&self) -> HashSet<String> {
        self.notebooks
            .iter()
            .flat_map(|n| n.pages.iter())
            .flat_map(|p| p.all_pictures())
            .filter(|p| p.is_image())
            .map(|p| p.id.clone())
            .collect()
    }
}

/// Merge `other` into `base`: newest version of each notebook and folder wins, deletions win over
/// older versions. `base` keeps its order; new things from `other` go at the end.
pub fn merge_docs(base: &mut SyncDoc, other: &SyncDoc) {
    let mut deleted: HashMap<String, i64> = HashMap::new();
    for d in base.deleted.iter().chain(other.deleted.iter()) {
        let e = deleted.entry(d.id.clone()).or_insert(d.at);
        *e = (*e).max(d.at);
    }
    for nb in &other.notebooks {
        match base.notebooks.iter_mut().find(|b| b.id == nb.id) {
            Some(b) => {
                if nb.modified > b.modified {
                    *b = nb.clone();
                }
            }
            None => base.notebooks.push(nb.clone()),
        }
    }
    for f in &other.folders {
        match base.folders.iter_mut().find(|b| b.id == f.id) {
            Some(b) => {
                if f.modified > b.modified {
                    *b = f.clone();
                }
            }
            None => base.folders.push(f.clone()),
        }
    }
    for sym in &other.symbols {
        match base.symbols.iter_mut().find(|b| b.id == sym.id) {
            Some(b) => {
                if sym.modified > b.modified {
                    *b = sym.clone();
                }
            }
            None => base.symbols.push(sym.clone()),
        }
    }
    base.symbols.retain(|s| deleted.get(&s.id).is_none_or(|&at| at < s.modified));
    base.notebooks.retain(|n| deleted.get(&n.id).is_none_or(|&at| at < n.modified));
    base.folders.retain(|f| deleted.get(&f.id).is_none_or(|&at| at < f.modified));
    let mut list: Vec<Deleted> = deleted.into_iter().map(|(id, at)| Deleted { id, at }).collect();
    list.sort_by(|a, b| a.id.cmp(&b.id));
    base.deleted = list;
}

/// Merge a synced document into the open library, keeping this device's settings and the open
/// notebook. Returns true when the open notebook's content changed.
pub fn merge_into(lib: &mut Library, other: &SyncDoc) -> bool {
    let current = lib.notebooks.get(lib.current).map(|n| (n.id.clone(), n.modified));
    let mut doc = SyncDoc::of(lib);
    merge_docs(&mut doc, other);
    lib.notebooks = doc.notebooks;
    lib.folders = doc.folders;
    lib.deleted = doc.deleted;
    lib.symbols = doc.symbols;
    let mut changed = false;
    if let Some((id, modified)) = current {
        match lib.notebooks.iter().position(|n| n.id == id) {
            Some(i) => {
                lib.current = i;
                changed = lib.notebooks[i].modified != modified;
            }
            None => changed = true,
        }
    }
    lib.tidy();
    changed
}

// ------------------------------------------------------------------------- background work

/// What the background work tells the window.
#[derive(Default)]
pub struct Shared {
    pub busy: bool,
    pub status: String,
    pub error: Option<String>,
    /// While signing in: the code to type and the page to type it on.
    pub code: Option<(String, String)>,
    /// While signing in in the browser: Google's page where the person chooses their account.
    pub browser: Option<String>,
    pub cancel: bool,
    new_refresh_token: Option<String>,
    lost_access: bool,
    result: Option<SyncDoc>,
    finished_at: Option<i64>,
}

/// What the window picks up each frame.
#[derive(Default)]
pub struct Taken {
    pub result: Option<SyncDoc>,
    pub just_connected: bool,
    /// Google ended the sign-in: the person has to connect again.
    pub lost_access: bool,
}

/// What one sync leaves for the next, while the app runs.
#[derive(Default)]
struct Cache {
    /// Google's short-lived access token and when it runs out.
    token: Option<(String, std::time::Instant)>,
    /// The "Pen Notes" folder's id.
    folder: Option<String>,
    /// When Drive's copy of the notes was last changed, as this device last saw it (after a
    /// complete sync). None: the next sync goes through everything.
    seen: Option<String>,
}

pub struct Sync {
    pub cfg: SyncConfig,
    path: PathBuf,
    pub shared: Arc<Mutex<Shared>>,
    cache: Arc<Mutex<Cache>>,
}

impl Sync {
    pub fn load(dir: &Path) -> Self {
        let path = dir.join("sync.json");
        let mut cfg: SyncConfig = std::fs::read_to_string(&path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        // The key built into the app, unless this device is connected with another one (a
        // sign-in belongs to the key it was made with).
        if cfg.refresh_token.is_none() {
            if let Some((id, secret)) = built_in_client() {
                cfg.client_id = id;
                cfg.client_secret = secret;
            }
        }
        Self { cfg, path, shared: Arc::new(Mutex::new(Shared::default())), cache: Arc::new(Mutex::new(Cache::default())) }
    }

    /// Use this sign-in key (from a key file or typed in).
    pub fn set_key(&mut self, id: &str, secret: &str) {
        self.cfg.client_id = id.trim().to_owned();
        self.cfg.client_secret = secret.trim().to_owned();
        self.save();
    }

    pub fn save(&self) {
        if let Ok(t) = serde_json::to_string_pretty(&self.cfg) {
            let _ = std::fs::write(&self.path, t);
        }
    }

    pub fn has_key(&self) -> bool {
        !self.cfg.client_id.trim().is_empty() && !self.cfg.client_secret.trim().is_empty()
    }
    pub fn connected(&self) -> bool {
        self.cfg.refresh_token.is_some()
    }
    pub fn busy(&self) -> bool {
        self.shared.lock().map(|s| s.busy).unwrap_or(false)
    }

    pub fn disconnect(&mut self) {
        self.cfg.refresh_token = None;
        // Connecting again uses the app's own key, if it has one.
        if let Some((id, secret)) = built_in_client() {
            self.cfg.client_id = id;
            self.cfg.client_secret = secret;
        }
        self.save();
        if let Ok(mut c) = self.cache.lock() {
            *c = Cache::default();
        }
        if let Ok(mut s) = self.shared.lock() {
            s.status.clear();
            s.error = None;
        }
    }

    pub fn cancel_sign_in(&self) {
        if let Ok(mut s) = self.shared.lock() {
            s.cancel = true;
        }
    }

    /// Pick up finished work.
    pub fn take(&mut self) -> Taken {
        let mut out = Taken::default();
        let (token, lost, result, finished) = {
            let Ok(mut s) = self.shared.lock() else { return out };
            (s.new_refresh_token.take(), std::mem::take(&mut s.lost_access), s.result.take(), s.finished_at.take())
        };
        if let Some(t) = token {
            self.cfg.refresh_token = Some(t);
            self.save();
            out.just_connected = true;
        }
        if lost {
            self.cfg.refresh_token = None;
            self.save();
            out.lost_access = true;
        }
        if let Some(at) = finished {
            self.cfg.last_sync = at;
            self.save();
        }
        out.result = result;
        out
    }

    pub fn sign_in(&self) {
        let (id, secret) = (self.cfg.client_id.trim().to_owned(), self.cfg.client_secret.trim().to_owned());
        let shared = self.shared.clone();
        {
            let Ok(mut s) = shared.lock() else { return };
            if s.busy {
                return;
            }
            s.busy = true;
            s.cancel = false;
            s.error = None;
            s.code = None;
            s.browser = None;
            s.status = "Connecting to Google…".into();
        }
        std::thread::spawn(move || {
            let r = sign_in_flow(&id, &secret, &shared);
            if let Ok(mut s) = shared.lock() {
                s.busy = false;
                s.code = None;
                s.browser = None;
                match r {
                    Ok(token) => {
                        s.new_refresh_token = Some(token);
                        s.status = "Connected to Google Drive.".into();
                    }
                    Err(e) => {
                        s.status.clear();
                        s.error = Some(e);
                    }
                }
            }
        });
    }

    /// Sync in the background. `changed_here`: something changed on this device since the last
    /// sync (if not, and Drive has nothing new either, nothing is downloaded or sent).
    pub fn sync(&self, local: SyncDoc, pictures: PathBuf, changed_here: bool) {
        let Some(refresh) = self.cfg.refresh_token.clone() else { return };
        let (id, secret) = (self.cfg.client_id.trim().to_owned(), self.cfg.client_secret.trim().to_owned());
        let shared = self.shared.clone();
        let cache = self.cache.clone();
        {
            let Ok(mut s) = shared.lock() else { return };
            if s.busy {
                return;
            }
            s.busy = true;
            s.error = None;
            s.status = "Syncing…".into();
        }
        std::thread::spawn(move || {
            let r = sync_flow(&id, &secret, &refresh, local, &pictures, changed_here, &cache, &shared);
            if r.is_err() {
                // Start afresh next time (a new token, the folder looked up, everything compared).
                if let Ok(mut c) = cache.lock() {
                    *c = Cache::default();
                }
            }
            if let Ok(mut s) = shared.lock() {
                s.busy = false;
                match r {
                    Ok(doc) => {
                        s.result = doc;
                        s.finished_at = Some(now_ms());
                        s.status = "Synced".into();
                    }
                    Err(Failure::LostAccess(e)) => {
                        s.lost_access = true;
                        s.status.clear();
                        s.error = Some(e);
                    }
                    Err(Failure::Other(e)) => {
                        s.status.clear();
                        s.error = Some(e);
                    }
                }
            }
        });
    }
}

// ------------------------------------------------------------------------- talking to Google

enum Failure {
    LostAccess(String),
    Other(String),
}

impl From<String> for Failure {
    fn from(e: String) -> Self {
        Failure::Other(e)
    }
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(90)))
        .build()
        .into()
}

fn net_err(e: ureq::Error) -> String {
    format!("Couldn't reach Google ({e}). Check the internet connection.")
}

fn read_json(mut r: ureq::http::Response<ureq::Body>) -> Result<(u16, Value), String> {
    let status = r.status().as_u16();
    let text = r.body_mut().with_config().limit(256 * 1024 * 1024).read_to_string().map_err(net_err)?;
    Ok((status, serde_json::from_str(&text).unwrap_or(Value::Null)))
}

fn describe(v: &Value) -> String {
    if let Some(d) = v.get("error_description").and_then(|d| d.as_str()) {
        return d.to_owned();
    }
    if let Some(m) = v.get("error").and_then(|e| e.get("message")).and_then(|m| m.as_str()) {
        return m.to_owned();
    }
    v.get("error").and_then(|e| e.as_str()).unwrap_or("Google said no").to_owned()
}

fn sign_in_flow(id: &str, secret: &str, shared: &Arc<Mutex<Shared>>) -> Result<String, String> {
    let a = agent();
    let r = a
        .post("https://oauth2.googleapis.com/device/code")
        .send_form([("client_id", id), ("scope", SCOPE)])
        .map_err(net_err)?;
    let (status, v) = read_json(r)?;
    if status != 200 {
        let why = describe(&v);
        if why.to_lowercase().contains("client type") || v["error"].as_str() == Some("unauthorized_client") {
            // A "Desktop app" key: no codes for it, the browser instead.
            return browser_sign_in(&a, id, secret, shared);
        }
        return Err(format!("Google refused the sign-in key: {why}"));
    }
    let device_code = v["device_code"].as_str().unwrap_or_default().to_owned();
    let user_code = v["user_code"].as_str().unwrap_or_default().to_owned();
    let url = v["verification_url"].as_str().or(v["verification_uri"].as_str()).unwrap_or("https://www.google.com/device").to_owned();
    let mut interval = v["interval"].as_u64().unwrap_or(5).max(1);
    let expires = std::time::Instant::now() + Duration::from_secs(v["expires_in"].as_u64().unwrap_or(1800));
    if let Ok(mut s) = shared.lock() {
        s.code = Some((user_code, url));
        s.status = "Waiting for you to approve on Google's page…".into();
    }
    loop {
        for _ in 0..(interval * 4) {
            std::thread::sleep(Duration::from_millis(250));
            if shared.lock().map(|s| s.cancel).unwrap_or(true) {
                return Err("Sign-in cancelled.".into());
            }
        }
        if std::time::Instant::now() > expires {
            return Err("The code expired. Try connecting again.".into());
        }
        let r = a
            .post("https://oauth2.googleapis.com/token")
            .send_form([
                ("client_id", id),
                ("client_secret", secret),
                ("device_code", device_code.as_str()),
                ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ])
            .map_err(net_err)?;
        let (status, v) = read_json(r)?;
        if status == 200 {
            return v["refresh_token"].as_str().map(|t| t.to_owned()).ok_or_else(|| "Google didn't give a lasting sign-in.".to_owned());
        }
        match v["error"].as_str().unwrap_or_default() {
            "authorization_pending" => {}
            "slow_down" => interval += 5,
            "access_denied" => return Err("Access was not allowed on Google's page.".into()),
            "expired_token" => return Err("The code expired. Try connecting again.".into()),
            _ => return Err(format!("Google sign-in failed: {}", describe(&v))),
        }
    }
}

/// Random letters and digits from the ones allowed in web addresses, for one-off secrets.
fn random_text(len: usize) -> Result<String, String> {
    use ring::rand::SecureRandom;
    const CHARS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut bytes = vec![0u8; len];
    ring::rand::SystemRandom::new().fill(&mut bytes).map_err(|_| "This device couldn't make a secure sign-in.".to_owned())?;
    Ok(bytes.iter().map(|b| CHARS[(*b % 64) as usize] as char).collect())
}

/// The PKCE "challenge" for a one-off secret: Google later checks that the app that asked is the
/// one that finishes the sign-in.
fn pkce_challenge(verifier: &str) -> String {
    use base64::Engine;
    let hash = ring::digest::digest(&ring::digest::SHA256, verifier.as_bytes());
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(hash.as_ref())
}

/// A value from a web address ("a%2Fb+c" → "a/b c").
fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => {
                match u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("zz"), 16) {
                    Ok(v) => {
                        out.push(v);
                        i += 2;
                    }
                    Err(_) => out.push(b'%'),
                }
            }
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The page the browser shows once Google has answered.
fn answer_page(ok: bool, detail: &str) -> String {
    let (title, text) = if ok {
        ("\u{2714} Pen Notes is connected to Google Drive", "You can close this page and go back to Pen Notes.")
    } else {
        ("Pen Notes isn't connected", detail)
    };
    let text = text.replace('&', "&amp;").replace('<', "&lt;");
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
         <title>Pen Notes</title><style>body{{margin:0;min-height:100vh;display:flex;align-items:center;justify-content:center;\
         font:17px/1.5 -apple-system,BlinkMacSystemFont,'Segoe UI',Roboto,sans-serif;background:#f6f7f9;color:#1c1f24;padding:16px;box-sizing:border-box}}\
         @media (prefers-color-scheme:dark){{body{{background:#15171b;color:#e9ebef}}}}main{{max-width:460px;text-align:center}}\
         h1{{font-size:1.4rem;color:{}}}</style></head><body><main><h1>{title}</h1><p>{text}</p></main></body></html>",
        if ok { "#2ba855" } else { "#e5484d" }
    )
}

fn reply(stream: &mut std::net::TcpStream, status: &str, body: &str) {
    use std::io::Write;
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body.as_bytes());
    let _ = stream.flush();
}

/// The query of the first line of a web request ("GET /?code=…&state=… HTTP/1.1"), as pairs.
fn read_request(stream: &mut std::net::TcpStream) -> Option<HashMap<String, String>> {
    use std::io::Read;
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut buf = Vec::new();
    let mut chunk = [0u8; 2048];
    while !buf.windows(4).any(|w| w == b"\r\n\r\n") && buf.len() < 32 * 1024 {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
        }
    }
    let text = String::from_utf8_lossy(&buf);
    let target = text.lines().next()?.split(' ').nth(1)?;
    let query = target.split_once('?').map(|q| q.1).unwrap_or("");
    Some(query.split('&').filter_map(|kv| kv.split_once('=')).map(|(k, v)| (decode(k), decode(v))).collect())
}

/// Sign-in with a "Desktop app" key: Google's page in the browser, the answer back through
/// http://127.0.0.1 on this device.
fn browser_sign_in(a: &ureq::Agent, id: &str, secret: &str, shared: &Arc<Mutex<Shared>>) -> Result<String, String> {
    let ready_err = |e: std::io::Error| format!("Pen Notes couldn't get ready for Google's answer ({e}).");
    // Only this device can reach it.
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).map_err(ready_err)?;
    listener.set_nonblocking(true).map_err(ready_err)?;
    let port = listener.local_addr().map_err(ready_err)?.port();
    let redirect = format!("http://127.0.0.1:{port}");
    let verifier = random_text(64)?;
    let state = random_text(24)?;
    let url = format!(
        "https://accounts.google.com/o/oauth2/v2/auth?client_id={}&redirect_uri={}&response_type=code&scope={}&code_challenge={}&code_challenge_method=S256&state={state}&access_type=offline&prompt={}",
        encode(id),
        encode(&redirect),
        encode(SCOPE),
        pkce_challenge(&verifier),
        encode("select_account consent"),
    );
    if let Ok(mut s) = shared.lock() {
        s.browser = Some(url);
        s.status = "Waiting for Google…".into();
    }
    let deadline = std::time::Instant::now() + Duration::from_secs(15 * 60);
    loop {
        if shared.lock().map(|s| s.cancel).unwrap_or(true) {
            return Err("Sign-in cancelled.".into());
        }
        if std::time::Instant::now() > deadline {
            return Err("Google's page wasn't answered in time. Try connecting again.".into());
        }
        let mut stream = match listener.accept() {
            Ok((stream, _)) => stream,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(200));
                continue;
            }
            Err(e) => return Err(ready_err(e)),
        };
        let Some(q) = read_request(&mut stream) else { continue };
        // Anything else the browser asks for (an icon, say), or an old page: not Google's answer.
        if q.get("state") != Some(&state) || !(q.contains_key("code") || q.contains_key("error")) {
            reply(&mut stream, "404 Not Found", "");
            continue;
        }
        if let Some(e) = q.get("error") {
            let why = if e == "access_denied" { "Access was not allowed on Google's page.".to_owned() } else { format!("Google sign-in failed: {e}") };
            reply(&mut stream, "200 OK", &answer_page(false, &format!("{why} Go back to Pen Notes to try again.")));
            return Err(why);
        }
        let code = q.get("code").cloned().unwrap_or_default();
        if let Ok(mut s) = shared.lock() {
            s.status = "Finishing the sign-in…".into();
        }
        let result = a
            .post("https://oauth2.googleapis.com/token")
            .send_form([
                ("code", code.as_str()),
                ("client_id", id),
                ("client_secret", secret),
                ("redirect_uri", redirect.as_str()),
                ("grant_type", "authorization_code"),
                ("code_verifier", verifier.as_str()),
            ])
            .map_err(net_err)
            .and_then(read_json)
            .and_then(|(status, v)| {
                if status != 200 {
                    return Err(format!("Google sign-in failed: {}", describe(&v)));
                }
                v["refresh_token"].as_str().map(|t| t.to_owned()).ok_or_else(|| "Google didn't give a lasting sign-in.".to_owned())
            });
        match &result {
            Ok(_) => reply(&mut stream, "200 OK", &answer_page(true, "")),
            Err(e) => reply(&mut stream, "200 OK", &answer_page(false, &format!("{e} Go back to Pen Notes to try again."))),
        }
        return result;
    }
}

struct Drive {
    a: ureq::Agent,
    auth: String,
    /// Id of the "Pen Notes" folder that holds everything.
    folder: String,
}

fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

impl Drive {
    /// Signed in to Drive, reusing the last sync's token and folder while they're good.
    fn connect(id: &str, secret: &str, refresh: &str, cache: &Mutex<Cache>) -> Result<Self, Failure> {
        let a = agent();
        let (token, folder) = cache.lock().map(|c| (c.token.clone(), c.folder.clone())).unwrap_or_default();
        if let (Some((token, until)), Some(folder)) = (token, folder) {
            if until > std::time::Instant::now() + Duration::from_secs(60) {
                return Ok(Self { a, auth: format!("Bearer {token}"), folder });
            }
        }
        let r = a
            .post("https://oauth2.googleapis.com/token")
            .send_form([("client_id", id), ("client_secret", secret), ("refresh_token", refresh), ("grant_type", "refresh_token")])
            .map_err(net_err)?;
        let (status, v) = read_json(r)?;
        if status != 200 {
            if v["error"].as_str() == Some("invalid_grant") {
                return Err(Failure::LostAccess(
                    "Google ended the sign-in: connect Google Drive again. If it happens every week, the Google Cloud project is still in \"Testing\": press \"Publish app\" under Audience in its sign-in screen settings.".into(),
                ));
            }
            return Err(Failure::Other(format!("Google sign-in failed: {}", describe(&v))));
        }
        let token = v["access_token"].as_str().unwrap_or_default().to_owned();
        let lasts = Duration::from_secs(v["expires_in"].as_u64().unwrap_or(3600));
        let mut drive = Self { a, auth: format!("Bearer {token}"), folder: String::new() };
        drive.folder = drive.find_or_make_folder()?;
        if let Ok(mut c) = cache.lock() {
            c.token = Some((token, std::time::Instant::now() + lasts));
            c.folder = Some(drive.folder.clone());
        }
        Ok(drive)
    }

    /// The "Pen Notes" folder this app made earlier (on any device), or a new one. With the
    /// `drive.file` permission only folders made by this app show up here. If two devices ever
    /// made one each, the oldest is used by all of them.
    fn find_or_make_folder(&self) -> Result<String, String> {
        let q = format!("mimeType='{FOLDER_MIME}' and name='{FOLDER_NAME}' and trashed=false");
        let url = format!(
            "https://www.googleapis.com/drive/v3/files?q={}&spaces=drive&orderBy=createdTime&pageSize=10&fields=files(id)",
            encode(&q)
        );
        let r = self.a.get(&url).header("Authorization", &self.auth).call().map_err(net_err)?;
        let (status, v) = read_json(r)?;
        Self::check(status, &v)?;
        if let Some(id) = v["files"].as_array().and_then(|f| f.first()).and_then(|f| f["id"].as_str()) {
            return Ok(id.to_owned());
        }
        let meta = serde_json::json!({ "name": FOLDER_NAME, "mimeType": FOLDER_MIME }).to_string();
        let r = self
            .a
            .post("https://www.googleapis.com/drive/v3/files?fields=id")
            .header("Authorization", &self.auth)
            .content_type("application/json; charset=UTF-8")
            .send(meta.as_bytes())
            .map_err(net_err)?;
        let (status, v) = read_json(r)?;
        Self::check(status, &v)?;
        v["id"].as_str().map(|s| s.to_owned()).ok_or_else(|| "Google Drive didn't make the Pen Notes folder.".to_owned())
    }

    fn check(status: u16, v: &Value) -> Result<(), String> {
        if (200..300).contains(&status) {
            Ok(())
        } else {
            Err(format!("Google Drive: {}", describe(v)))
        }
    }

    /// name → (file id, when it was last changed), for every file in the app's Drive folder.
    fn list(&self) -> Result<HashMap<String, (String, String)>, String> {
        let mut out = HashMap::new();
        let mut page: Option<String> = None;
        loop {
            let q = format!("'{}' in parents and trashed=false", self.folder);
            let mut url = format!(
                "https://www.googleapis.com/drive/v3/files?q={}&spaces=drive&pageSize=1000&fields=nextPageToken%2Cfiles(id%2Cname%2CmodifiedTime)&orderBy=modifiedTime",
                encode(&q)
            );
            if let Some(p) = &page {
                url.push_str("&pageToken=");
                url.push_str(&encode(p));
            }
            let r = self.a.get(&url).header("Authorization", &self.auth).call().map_err(net_err)?;
            let (status, v) = read_json(r)?;
            Self::check(status, &v)?;
            for f in v["files"].as_array().into_iter().flatten() {
                if let (Some(name), Some(id)) = (f["name"].as_str(), f["id"].as_str()) {
                    out.insert(name.to_owned(), (id.to_owned(), f["modifiedTime"].as_str().unwrap_or_default().to_owned()));
                }
            }
            match v["nextPageToken"].as_str() {
                Some(p) => page = Some(p.to_owned()),
                None => return Ok(out),
            }
        }
    }

    fn download(&self, id: &str) -> Result<Vec<u8>, String> {
        let url = format!("https://www.googleapis.com/drive/v3/files/{}?alt=media", encode(id));
        let mut r = self.a.get(&url).header("Authorization", &self.auth).call().map_err(net_err)?;
        let status = r.status().as_u16();
        let bytes = r.body_mut().with_config().limit(512 * 1024 * 1024).read_to_vec().map_err(net_err)?;
        if !(200..300).contains(&status) {
            let v = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
            return Err(format!("Google Drive: {}", describe(&v)));
        }
        Ok(bytes)
    }

    /// Returns when Drive says the new file was last changed.
    fn create(&self, name: &str, mime: &str, data: &[u8]) -> Result<String, String> {
        let boundary = "pen-notes-boundary-7f3a9c";
        let meta = serde_json::json!({ "name": name, "parents": [self.folder] }).to_string();
        let mut body = Vec::with_capacity(data.len() + 512);
        body.extend_from_slice(format!("--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{meta}\r\n").as_bytes());
        body.extend_from_slice(format!("--{boundary}\r\nContent-Type: {mime}\r\n\r\n").as_bytes());
        body.extend_from_slice(data);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        let r = self
            .a
            .post("https://www.googleapis.com/upload/drive/v3/files?uploadType=multipart&fields=id%2CmodifiedTime")
            .header("Authorization", &self.auth)
            .content_type(format!("multipart/related; boundary={boundary}"))
            .send(&body[..])
            .map_err(net_err)?;
        let (status, v) = read_json(r)?;
        Self::check(status, &v)?;
        Ok(v["modifiedTime"].as_str().unwrap_or_default().to_owned())
    }

    /// Returns when Drive says the file was last changed.
    fn update(&self, id: &str, mime: &str, data: &[u8]) -> Result<String, String> {
        let url = format!("https://www.googleapis.com/upload/drive/v3/files/{}?uploadType=media&fields=id%2CmodifiedTime", encode(id));
        let r = self.a.patch(&url).header("Authorization", &self.auth).content_type(mime).send(data).map_err(net_err)?;
        let (status, v) = read_json(r)?;
        Self::check(status, &v)?;
        Ok(v["modifiedTime"].as_str().unwrap_or_default().to_owned())
    }
}

fn set_status(shared: &Arc<Mutex<Shared>>, text: String) {
    if let Ok(mut s) = shared.lock() {
        s.status = text;
    }
}

/// One sync. None when there was nothing new on either side.
#[allow(clippy::too_many_arguments)]
fn sync_flow(
    id: &str,
    secret: &str,
    refresh: &str,
    local: SyncDoc,
    pictures: &Path,
    changed_here: bool,
    cache: &Mutex<Cache>,
    shared: &Arc<Mutex<Shared>>,
) -> Result<Option<SyncDoc>, Failure> {
    let drive = Drive::connect(id, secret, refresh, cache)?;
    let files = drive.list()?;
    let remote_stamp = files.get(LIBRARY_FILE).map(|f| f.1.clone());
    let seen = cache.lock().ok().and_then(|c| c.seen.clone());
    if !changed_here && remote_stamp.is_some() && remote_stamp == seen {
        return Ok(None);
    }
    let mut merged = local;
    let remote_text = match files.get(LIBRARY_FILE).map(|f| &f.0) {
        Some(fid) => {
            set_status(shared, "Downloading notes…".into());
            let bytes = drive.download(fid)?;
            let remote: SyncDoc = serde_json::from_slice(&bytes).map_err(|e| format!("The notes on Google Drive couldn't be read ({e})."))?;
            merge_docs(&mut merged, &remote);
            Some(bytes)
        }
        None => None,
    };
    let text = serde_json::to_vec(&merged).map_err(|e| e.to_string())?;
    let mut stamp = remote_stamp;
    if remote_text.as_deref() != Some(&text[..]) {
        set_status(shared, "Uploading notes…".into());
        stamp = Some(match files.get(LIBRARY_FILE) {
            Some((fid, _)) => drive.update(fid, "application/json", &text)?,
            None => drive.create(LIBRARY_FILE, "application/json", &text)?,
        });
    }
    // Pictures: send the ones Drive lacks, fetch the ones this device lacks.
    let _ = std::fs::create_dir_all(pictures);
    let wanted = merged.picture_ids();
    let total = wanted.len();
    for (n, pid) in wanted.iter().enumerate() {
        let name = format!("{PICTURE_PREFIX}{pid}.png");
        let path = pictures.join(format!("{pid}.png"));
        let here = path.exists();
        match (files.get(&name).map(|f| &f.0), here) {
            (None, true) => {
                set_status(shared, format!("Uploading pictures… {}/{}", n + 1, total));
                if let Ok(bytes) = std::fs::read(&path) {
                    drive.create(&name, "image/png", &bytes)?;
                }
            }
            (Some(fid), false) => {
                set_status(shared, format!("Downloading pictures… {}/{}", n + 1, total));
                let bytes = drive.download(fid)?;
                let tmp = pictures.join(format!("{pid}.png.part"));
                if std::fs::write(&tmp, &bytes).is_ok() {
                    let _ = std::fs::rename(&tmp, &path);
                }
            }
            _ => {}
        }
    }
    if let Ok(mut c) = cache.lock() {
        c.seen = stamp.filter(|s| !s.is_empty());
    }
    Ok(Some(merged))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nb(id: &str, name: &str, modified: i64) -> Notebook {
        let mut n = Notebook::new(name);
        n.id = id.into();
        n.modified = modified;
        n
    }

    #[test]
    fn key_files_from_google_are_read() {
        let google = r#"{"installed":{"client_id":"123-abc.apps.googleusercontent.com","project_id":"pen-notes","auth_uri":"https://accounts.google.com/o/oauth2/auth","client_secret":"GOCSPX-xyz"}}"#;
        assert_eq!(parse_key(google), Some(("123-abc.apps.googleusercontent.com".into(), "GOCSPX-xyz".into())));
        let flat = r#"{"client_id":" 9.apps.googleusercontent.com ","client_secret":"s"}"#;
        assert_eq!(parse_key(flat), Some(("9.apps.googleusercontent.com".into(), "s".into())));
        assert_eq!(parse_key(r#"{"client_id":"not-google","client_secret":"s"}"#), None);
        assert_eq!(parse_key(r#"{"installed":{"client_id":"1.apps.googleusercontent.com"}}"#), None);
        assert_eq!(parse_key("not json"), None);
    }

    #[test]
    fn browser_sign_in_pieces() {
        // The example from RFC 7636 (PKCE), appendix B.
        assert_eq!(pkce_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
        assert_eq!(decode("4%2F0Ab+c%3D%zz%"), "4/0Ab c=%zz%");
        let r = random_text(64).unwrap();
        assert_eq!(r.len(), 64);
        assert!(r.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'));
        assert_ne!(r, random_text(64).unwrap());
    }

    #[test]
    fn newest_wins_and_deletions_travel() {
        let mut a = SyncDoc { notebooks: vec![nb("1", "Maths", 10), nb("2", "Old", 10)], ..Default::default() };
        let b = SyncDoc {
            notebooks: vec![nb("1", "Maths (tablet)", 20), nb("3", "New on tablet", 5)],
            deleted: vec![Deleted { id: "2".into(), at: 15 }],
            ..Default::default()
        };
        merge_docs(&mut a, &b);
        let names: Vec<&str> = a.notebooks.iter().map(|n| n.name.as_str()).collect();
        assert_eq!(names, ["Maths (tablet)", "New on tablet"]);
        // Edited after the deletion: kept.
        let mut c = SyncDoc { notebooks: vec![nb("2", "Edited later", 30)], ..Default::default() };
        merge_docs(&mut c, &b);
        assert!(c.notebooks.iter().any(|n| n.id == "2"));
    }

    /// A device whose library couldn't be read starts again from an empty notebook: the others lose
    /// nothing, and it gets their notebooks back.
    #[test]
    fn starting_again_takes_nothing_from_the_other_devices() {
        let mut theirs = Library::sample();
        theirs.deleted = vec![Deleted { id: "gone".into(), at: 15 }];
        let theirs = SyncDoc::of(&theirs);
        let mut lib = Library::first();
        let mut sent = SyncDoc::of(&lib);
        merge_docs(&mut sent, &theirs);
        merge_into(&mut lib, &sent);
        for doc in [&sent, &SyncDoc::of(&lib)] {
            for nb in &theirs.notebooks {
                let text = serde_json::to_string(nb).unwrap();
                assert!(doc.notebooks.iter().any(|n| serde_json::to_string(n).unwrap() == text), "{}", nb.name);
            }
            assert_eq!(doc.notebooks.len(), theirs.notebooks.len() + 1);
            assert_eq!(doc.folders.len(), theirs.folders.len());
            assert!(doc.deleted.iter().any(|d| d.id == "gone"));
        }
    }

    /// Version 1.4.2 reads this file, and each device sends it again when its text differs: a field
    /// that 1.4.2 doesn't know would be dropped there and come back from here, for ever.
    #[test]
    fn the_synced_file_has_the_fields_1_4_2_knows() {
        let keys = |v: &serde_json::Value| {
            let mut k: Vec<String> = v.as_object().unwrap().keys().cloned().collect();
            k.sort();
            k.join(" ")
        };
        let mut n = nb("1", "Maths", 10);
        n.folder = Some("f".into());
        let picture = crate::model::Picture::image("p".into(), 0.0, 0.0, 10.0, 10.0);
        let t = crate::templates::Template { kind: crate::templates::Kind::Cornell, tint: 0, date: None };
        n.pages[0].pictures.push(picture.clone());
        n.pages[0].background = Some(picture);
        n.pages[0].template = Some(t);
        n.pages[0].flagged = true;
        let line = Stroke { brush: Brush::Felt, color: [0, 0, 0, 255], width: 2.0, points: vec![InkPoint { x: 1.0, y: 1.0, w: 1.0 }, InkPoint { x: 9.0, y: 9.0, w: 1.0 }] };
        n.pages[0].strokes.push(line.clone());
        let doc = SyncDoc {
            notebooks: vec![n],
            folders: vec![Folder { id: "f".into(), name: "School".into(), parent: Some("g".into()), modified: 1 }],
            deleted: vec![Deleted { id: "2".into(), at: 15 }],
            symbols: vec![Symbol::from_strokes("Sigma", &[line]).unwrap()],
        };
        let v = serde_json::to_value(&doc).unwrap();
        assert_eq!(keys(&v), "deleted folders notebooks symbols");
        assert_eq!(keys(&v["notebooks"][0]), "folder id modified name page_color pages pattern");
        assert_eq!(keys(&v["notebooks"][0]["pages"][0]), "background flagged pictures strokes template");
        assert_eq!(keys(&v["folders"][0]), "id modified name parent");
        assert_eq!(keys(&v["deleted"][0]), "at id");
        assert_eq!(keys(&v["symbols"][0]), "h id modified name strokes w");
        for (name, p) in [("Blank", Pattern::Blank), ("Lines", Pattern::Lines), ("Grid", Pattern::Grid), ("Dots", Pattern::Dots)] {
            assert_eq!(serde_json::to_value(p).unwrap(), name);
        }
    }
}
