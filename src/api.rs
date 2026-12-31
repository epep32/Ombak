//! Ombak native — Spotify Web API resmi (OAuth PKCE), lirik LRCLIB,
//! Discord Rich Presence lewat IPC lokal. Tanpa client secret,
//! tanpa unduh/bajak audio: pemutaran lewat Spotify Connect.

use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

pub const REDIRECT_PORT: u16 = 47831;
pub const REDIRECT_URI: &str = "http://127.0.0.1:47831/callback";
const SCOPES: &str = "user-read-private user-read-email playlist-read-private \
playlist-read-collaborative user-library-read user-read-recently-played \
user-top-read user-read-playback-state user-modify-playback-state \
user-read-currently-playing streaming";

#[derive(Default, Serialize, Deserialize, Clone)]
pub struct Config {
    pub spotify_client_id: String,
    pub discord_app_id: String,
    pub discord_rpc: bool,
    pub access_token: String,
    pub refresh_token: String,
    pub expires_at: u64,
}

impl Config {
    pub fn logged_in(&self) -> bool {
        !self.refresh_token.is_empty() || !self.access_token.is_empty()
    }
}

#[derive(Clone)]
pub struct Client {
    pub cfg: Arc<Mutex<Config>>,
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn config_file() -> PathBuf {
    let base = if cfg!(windows) {
        std::env::var("APPDATA").unwrap_or_else(|_| ".".into())
    } else if cfg!(target_os = "macos") {
        format!("{}/Library/Application Support", std::env::var("HOME").unwrap_or_default())
    } else {
        std::env::var("XDG_CONFIG_HOME")
            .unwrap_or_else(|_| format!("{}/.config", std::env::var("HOME").unwrap_or_default()))
    };
    let dir = PathBuf::from(base).join("Ombak");
    let _ = fs::create_dir_all(&dir);
    dir.join("config.json")
}

impl Client {
    pub fn load() -> Self {
        let cfg = fs::read_to_string(config_file())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        Self { cfg: Arc::new(Mutex::new(cfg)) }
    }

    pub fn save(&self) {
        let cfg = self.cfg.lock().unwrap().clone();
        let path = config_file();
        let tmp = path.with_extension("json.tmp");
        if fs::write(&tmp, serde_json::to_string_pretty(&cfg).unwrap_or_default()).is_ok() {
            let _ = fs::rename(&tmp, &path);
        }
    }

    fn apply_token(&self, body: &Value) -> Result<(), String> {
        if let Some(err) = body.get("error").and_then(|v| v.as_str()) {
            let desc = body.get("error_description").and_then(|v| v.as_str()).unwrap_or("");
            return Err(format!("Spotify: {err} {desc}"));
        }
        {
            let mut cfg = self.cfg.lock().unwrap();
            if let Some(t) = body.get("access_token").and_then(|v| v.as_str()) {
                cfg.access_token = t.to_string();
            }
            if let Some(t) = body.get("refresh_token").and_then(|v| v.as_str()) {
                cfg.refresh_token = t.to_string();
            }
            let expires_in = body.get("expires_in").and_then(|v| v.as_u64()).unwrap_or(3600);
            cfg.expires_at = now_secs() + expires_in.saturating_sub(60);
        }
        self.save();
        Ok(())
    }

    fn fresh_token(&self) -> Result<String, String> {
        let (token, refresh, client_id, expires_at) = {
            let cfg = self.cfg.lock().unwrap();
            (cfg.access_token.clone(), cfg.refresh_token.clone(),
             cfg.spotify_client_id.clone(), cfg.expires_at)
        };
        if !token.is_empty() && now_secs() < expires_at {
            return Ok(token);
        }
        if refresh.is_empty() {
            return Err("belum login Spotify".into());
        }
        let resp = ureq::post("https://accounts.spotify.com/api/token")
            .send_form(&[
                ("grant_type", "refresh_token"),
                ("refresh_token", refresh.as_str()),
                ("client_id", client_id.as_str()),
            ])
            .map_err(|e| format!("refresh token gagal: {e}"))?;
        let body: Value = resp.into_json().map_err(|e| e.to_string())?;
        self.apply_token(&body)?;
        Ok(self.cfg.lock().unwrap().access_token.clone())
    }

    /// Login: browser sistem -> accounts.spotify.com -> loopback PKCE.
    /// Blocking; panggil dari thread latar.
    pub fn login(&self) -> Result<(), String> {
        let client_id = self.cfg.lock().unwrap().spotify_client_id.clone();
        if client_id.is_empty() {
            return Err("isi Spotify Client ID dulu di pengaturan".into());
        }
        let verifier = random_token(48);
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        let csrf = random_token(16);
        let auth_url = format!(
            "https://accounts.spotify.com/authorize?response_type=code&client_id={}&scope={}\
             &redirect_uri={}&state={}&code_challenge_method=S256&code_challenge={}",
            url_encode(&client_id), url_encode(SCOPES), url_encode(REDIRECT_URI),
            url_encode(&csrf), url_encode(&challenge),
        );
        let listener = TcpListener::bind(("127.0.0.1", REDIRECT_PORT))
            .map_err(|e| format!("port {REDIRECT_PORT} tidak bisa dipakai buat login: {e}"))?;
        listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        open_browser(&auth_url)?;
        let code = wait_code(listener, &csrf)?;
        let resp = ureq::post("https://accounts.spotify.com/api/token")
            .send_form(&[
                ("grant_type", "authorization_code"),
                ("code", code.as_str()),
                ("redirect_uri", REDIRECT_URI),
                ("client_id", client_id.as_str()),
                ("code_verifier", verifier.as_str()),
            ])
            .map_err(|e| format!("tukar token gagal: {e}"))?;
        let body: Value = resp.into_json().map_err(|e| format!("respons token tidak kebaca: {e}"))?;
        self.apply_token(&body)
    }

    pub fn logout(&self) {
        {
            let mut cfg = self.cfg.lock().unwrap();
            cfg.access_token.clear();
            cfg.refresh_token.clear();
            cfg.expires_at = 0;
        }
        self.save();
    }

    /// Proxy sempit ke Spotify Web API. Balikin (status, body).
    pub fn request(&self, method: &str, path: &str, body: Option<Value>) -> Result<(u16, Value), String> {
        if !path.starts_with("/v1/") || path.contains("..") {
            return Err("path Spotify tidak diizinkan".into());
        }
        let token = self.fresh_token()?;
        let url = format!("https://api.spotify.com{path}");
        let req = ureq::request(method, &url).set("Authorization", &format!("Bearer {token}"));
        let result = match body {
            Some(b) => req.send_json(b),
            None => req.call(),
        };
        match result {
            Ok(resp) => {
                let status = resp.status();
                let text = resp.into_string().unwrap_or_default();
                Ok((status, serde_json::from_str(&text).unwrap_or(Value::Null)))
            }
            Err(ureq::Error::Status(status, resp)) => {
                let text = resp.into_string().unwrap_or_default();
                Ok((status, serde_json::from_str(&text).unwrap_or(Value::Null)))
            }
            Err(e) => Err(format!("Spotify API gagal: {e}")),
        }
    }

    pub fn lyrics(&self, track: &str, artist: &str, album: &str, duration_s: u64) -> Result<Value, String> {
        let url = format!(
            "https://lrclib.net/api/get?track_name={}&artist_name={}&album_name={}&duration={}",
            url_encode(track), url_encode(artist), url_encode(album), duration_s
        );
        match ureq::get(&url).set("User-Agent", "Ombak/0.2.0 (native desktop player)").call() {
            Ok(resp) => {
                let body: Value = resp.into_json().map_err(|e| e.to_string())?;
                Ok(json!({
                    "found": true,
                    "synced": body.get("syncedLyrics").cloned().unwrap_or(Value::Null),
                    "plain": body.get("plainLyrics").cloned().unwrap_or(Value::Null),
                }))
            }
            Err(ureq::Error::Status(404, _)) => Ok(json!({ "found": false })),
            Err(e) => Err(format!("LRCLIB gagal: {e}")),
        }
    }

    pub fn discord_set(&self, title: &str, artist: &str, album: &str, start_ms: u64, end_ms: u64, spotify_url: &str) -> Result<(), String> {
        let (app_id, enabled) = {
            let cfg = self.cfg.lock().unwrap();
            (cfg.discord_app_id.clone(), cfg.discord_rpc)
        };
        if !enabled { return Ok(()); }
        if app_id.is_empty() { return Err("isi Discord Application ID dulu di pengaturan".into()); }
        let mut activity = json!({
            "details": title,
            "state": format!("oleh {artist}"),
            "assets": { "large_image": "ombak", "large_text": album },
            "timestamps": { "start": start_ms / 1000, "end": end_ms / 1000 },
            "instance": false
        });
        if spotify_url.starts_with("https://open.spotify.com/") {
            activity["buttons"] = json!([{ "label": "Dengar di Spotify", "url": spotify_url }]);
        }
        discord_send(&app_id, Some(activity))
    }

    pub fn discord_clear(&self) -> Result<(), String> {
        let (app_id, enabled) = {
            let cfg = self.cfg.lock().unwrap();
            (cfg.discord_app_id.clone(), cfg.discord_rpc)
        };
        if !enabled || app_id.is_empty() { return Ok(()); }
        discord_send(&app_id, None)
    }
}

fn wait_code(listener: TcpListener, csrf: &str) -> Result<String, String> {
    let deadline = Instant::now() + Duration::from_secs(5 * 60);
    loop {
        if Instant::now() > deadline {
            return Err("login timeout 5 menit, coba lagi".into());
        }
        match listener.accept() {
            Ok((mut stream, _)) => {
                let mut buf = [0u8; 8192];
                let n = stream.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).into_owned();
                let path = req.split_whitespace().nth(1).unwrap_or("");
                let query = path.split('?').nth(1).unwrap_or("");
                let (mut code, mut state, mut error) = (String::new(), String::new(), String::new());
                for pair in query.split('&') {
                    let mut it = pair.splitn(2, '=');
                    let (k, v) = (it.next().unwrap_or(""), it.next().unwrap_or(""));
                    match k {
                        "code" => code = url_decode(v),
                        "state" => state = url_decode(v),
                        "error" => error = url_decode(v),
                        _ => {}
                    }
                }
                let page = if error.is_empty() {
                    "<h2>Login Ombak berhasil</h2><p>Tutup tab ini, balik ke aplikasi.</p>"
                } else {
                    "<h2>Login dibatalkan</h2><p>Tutup tab ini, balik ke aplikasi.</p>"
                };
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    page.len(), page
                );
                let _ = stream.write_all(resp.as_bytes());
                if !error.is_empty() { return Err(format!("login Spotify ditolak: {error}")); }
                if state != csrf { return Err("state login tidak cocok, coba lagi".into()); }
                if code.is_empty() { return Err("kode login tidak diterima".into()); }
                return Ok(code);
            }
            Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(150));
            }
            Err(e) => return Err(format!("listener login error: {e}")),
        }
    }
}

fn open_browser(url: &str) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    let mut cmd = { let mut c = std::process::Command::new("cmd"); c.args(["/C", "start", "", url]); c };
    #[cfg(target_os = "macos")]
    let mut cmd = { let mut c = std::process::Command::new("open"); c.arg(url); c };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut cmd = { let mut c = std::process::Command::new("xdg-open"); c.arg(url); c };
    cmd.spawn().map(|_| ()).map_err(|e| format!("gagal membuka browser: {e}"))
}

pub fn random_token(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    rand::thread_rng().fill_bytes(&mut buf);
    URL_SAFE_NO_PAD.encode(buf)
}

pub fn url_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn url_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
                out.push(u8::from_str_radix(hex, 16).unwrap_or(b'%'));
                i += 3;
            }
            b'+' => { out.push(b' '); i += 1; }
            b => { out.push(b); i += 1; }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

// ------------------------------------------------------- Discord RPC (IPC)

fn discord_frame(opcode: u32, payload: &Value) -> Vec<u8> {
    let data = payload.to_string().into_bytes();
    let mut frame = Vec::with_capacity(8 + data.len());
    frame.extend_from_slice(&opcode.to_le_bytes());
    frame.extend_from_slice(&(data.len() as u32).to_le_bytes());
    frame.extend_from_slice(&data);
    frame
}

#[cfg(windows)]
fn discord_connect() -> Result<std::fs::File, String> {
    for i in 0..10 {
        if let Ok(f) = fs::OpenOptions::new().read(true).write(true)
            .open(format!(r"\\.\pipe\discord-ipc-{i}")) {
            return Ok(f);
        }
    }
    Err("Discord tidak ketemu (aplikasi Discord belum jalan?)".into())
}

#[cfg(unix)]
fn discord_connect() -> Result<std::os::unix::net::UnixStream, String> {
    let bases = [
        std::env::var("XDG_RUNTIME_DIR").unwrap_or_default(),
        std::env::var("TMPDIR").unwrap_or_default(),
        "/tmp".to_string(),
    ];
    for base in bases.iter().filter(|b| !b.is_empty()) {
        for i in 0..10 {
            if let Ok(s) = std::os::unix::net::UnixStream::connect(format!("{base}/discord-ipc-{i}")) {
                return Ok(s);
            }
        }
    }
    Err("Discord tidak ketemu (aplikasi Discord belum jalan?)".into())
}

fn discord_send(app_id: &str, activity: Option<Value>) -> Result<(), String> {
    let mut stream = discord_connect()?;
    stream.write_all(&discord_frame(0, &json!({ "v": 1, "client_id": app_id })))
        .map_err(|e| format!("handshake Discord gagal: {e}"))?;
    let mut buf = [0u8; 4096];
    let _ = stream.read(&mut buf);
    let payload = json!({
        "cmd": "SET_ACTIVITY",
        "args": { "pid": std::process::id(), "activity": activity },
        "nonce": random_token(12)
    });
    stream.write_all(&discord_frame(1, &payload))
        .map_err(|e| format!("kirim RPC gagal: {e}"))?;
    let _ = stream.read(&mut buf);
    Ok(())
}
