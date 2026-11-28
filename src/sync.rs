//! Google Drive sync: the same notebooks, folders and pictures on every device signed in to the
//! same Google account. Everything is kept in a "Pen Notes" folder in the person's Drive. The app
//! asks only for the `drive.file` permission, so it can see the files it made itself and never
//! the person's other Drive files. (Google's "sign in on another device" flow doesn't allow the
//! hidden appDataFolder permission, `drive.appdata`.)
//!
//! Sign-in uses Google's "sign in on another device" flow: the app shows a short code, copies it
//! and opens google.com/device in the browser, where the person pastes it (or types it on any other
//! phone or computer). No browser is needed inside the app.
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
        if cfg.client_id.trim().is_empty() {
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
            s.status = "Asking Google for a sign-in code…".into();
        }
        std::thread::spawn(move || {
            let r = sign_in_flow(&id, &secret, &shared);
            if let Ok(mut s) = shared.lock() {
                s.busy = false;
                s.code = None;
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
            return Err("This sign-in key is of the wrong kind. In Google Cloud make an OAuth client ID of type \"TVs and Limited Input devices\" and use that one.".into());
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
}
