//! Ombak — pemutar Spotify desktop NATIVE Rust murni.
//! UI egui di atas wgpu (GPU), tanpa WebView/Tauri/Electron.
//! Liquid glass: panel kaca translusen + tepi terang di atas latar
//! gradasi warna album. Dibuat dari nol; login Spotify OAuth PKCE
//! resmi, pemutaran lewat Spotify Connect, lirik LRCLIB, Discord RPC.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod api;

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

use api::Client;
use egui::{
    Align, Align2, Color32, FontId, Frame, Pos2, Rect, RichText, Rounding, Sense, Stroke,
    TextureHandle, TextureOptions, Vec2,
};
use serde_json::{json, Value};

const TEAL: Color32 = Color32::from_rgb(53, 196, 181);
const TEAL_DARK: Color32 = Color32::from_rgb(6, 35, 31);
const TEXT: Color32 = Color32::from_rgb(242, 244, 245);
const MUTED: Color32 = Color32::from_rgba_premultiplied(168, 168, 172, 200);
const VERSION: &str = "Ombak native v0.2.0";

#[derive(Clone, Default)]
struct Track {
    id: String,
    name: String,
    artists: String,
    first_artist: String,
    album: String,
    duration_ms: u64,
    uri: String,
    image: String,
    spotify_url: String,
}

#[derive(Clone)]
enum Action {
    Playlist(String),
    Album(String),
    Track { uri: String, context: String },
    Demo(usize),
}

#[derive(Clone)]
struct Card {
    title: String,
    sub: String,
    image: String,
    action: Action,
}

#[derive(Clone)]
struct PlaylistItem {
    name: String,
    sub: String,
    image: String,
    action: Action,
}

#[derive(Clone)]
struct Detail {
    kind: String,
    title: String,
    sub: String,
    image: String,
    tracks: Vec<Track>,
    context_uri: String,
}

#[derive(Clone, PartialEq)]
enum View {
    Home,
    Search,
    Library,
    Detail,
    Liked,
    Recents,
    Local,
}

enum Msg {
    Playlists(Vec<PlaylistItem>),
    Sections(View, Vec<(String, Vec<Card>)>),
    SearchTracks(Vec<Track>),
    Detail(Detail),
    Player(Option<(Track, bool, u64, bool, String)>),
    Lyrics { track_id: String, lines: Vec<(u64, String)>, plain: Vec<String>, found: bool },
    LoginDone(Result<(), String>),
    Me(String),
    Image { url: String, bytes: Vec<u8> },
    Devices(Vec<(String, String, String, bool)>),
    Queue(Vec<Track>),
    LikedNow(bool),
    Update(String),
    Toast(String),
}

// ------------------------------------------------------------ data demo

fn demo_playlists() -> Vec<(String, u32, Vec<(&'static str, &'static str, u64)>)> {
    vec![
        ("Vibes 2020 Indo".into(), 10, vec![
            ("Waktu Yang Salah", "Fiersa Besari, Thantri Sundari", 254),
            ("Pura Pura Lupa", "Mahen", 261),
            ("Sisa Rasa", "Mahalini", 242),
            ("Pesan Terakhir", "Lyodra", 246),
            ("Melukis Senja", "Budi Doremi", 231),
        ]),
        ("Hindia Favorit".into(), 8, vec![
            ("Cincin", "Hindia", 274),
            ("Dehidrasi", "Hindia", 239),
            ("Rumah Ke Rumah", "Hindia", 277),
            ("Bayangkan Jika Kita Tidak Menyerah", "Hindia", 194),
            ("kids", "Hindia", 213),
        ]),
        ("Santai Malam".into(), 12, vec![
            ("Sesi Potret", "enau, Ari Lesmana", 228),
            ("Karena Kamu", "Geisha", 253),
            ("Cinderella", "Radja", 271),
        ]),
        ("Lagu Disukai".into(), 42, vec![
            ("Cincin", "Hindia", 274),
            ("Sisa Rasa", "Mahalini", 242),
        ]),
        ("Campuran Harian 01".into(), 30, vec![
            ("Pura Pura Lupa", "Mahen", 261),
            ("Waktu Yang Salah", "Fiersa Besari", 254),
        ]),
        ("Campuran Harian 02".into(), 30, vec![
            ("Dehidrasi", "Hindia", 239),
            ("Pesan Terakhir", "Lyodra", 246),
        ]),
        ("Temukan Mingguan".into(), 30, vec![
            ("kids", "Hindia", 213),
            ("Melukis Senja", "Budi Doremi", 231),
        ]),
    ]
}

fn demo_cards() -> Vec<Card> {
    demo_playlists()
        .iter()
        .enumerate()
        .flat_map(|(i, p)| {
            p.2.iter().map(move |t| Card {
                title: t.0.into(),
                sub: t.1.into(),
                image: String::new(),
                action: Action::Demo(i),
            })
        })
        .collect()
}

// ------------------------------------------------------------ parsing

fn img_of(o: &Value) -> String {
    o.pointer("/images/0/url")
        .or_else(|| o.pointer("/album/images/0/url"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

fn artists_of(t: &Value) -> String {
    t.get("artists")
        .and_then(|a| a.as_array())
        .map(|a| a.iter().filter_map(|x| x.get("name").and_then(|n| n.as_str())).collect::<Vec<_>>().join(", "))
        .unwrap_or_default()
}

fn parse_track(t: &Value) -> Track {
    Track {
        id: t.get("id").and_then(|v| v.as_str()).unwrap_or("").into(),
        name: t.get("name").and_then(|v| v.as_str()).unwrap_or("").into(),
        artists: artists_of(t),
        first_artist: t.pointer("/artists/0/name").and_then(|v| v.as_str()).unwrap_or("").into(),
        album: t.pointer("/album/name").and_then(|v| v.as_str()).unwrap_or("").into(),
        duration_ms: t.get("duration_ms").and_then(|v| v.as_u64()).unwrap_or(0),
        uri: t.get("uri").and_then(|v| v.as_str()).unwrap_or("").into(),
        image: img_of(t),
        spotify_url: t.pointer("/external_urls/spotify").and_then(|v| v.as_str()).unwrap_or("").into(),
    }
}

fn playlist_card(p: &Value) -> Card {
    Card {
        title: p.get("name").and_then(|v| v.as_str()).unwrap_or("").into(),
        sub: format!("{} lagu", p.pointer("/tracks/total").and_then(|v| v.as_u64()).unwrap_or(0)),
        image: img_of(p),
        action: Action::Playlist(p.get("id").and_then(|v| v.as_str()).unwrap_or("").into()),
    }
}

fn track_card(t: &Value) -> Card {
    let tr = parse_track(t);
    Card {
        title: tr.name.clone(),
        sub: tr.artists.clone(),
        image: tr.image.clone(),
        action: Action::Track { uri: tr.uri.clone(), context: String::new() },
    }
}

fn fmt_ms(ms: u64) -> String {
    let s = ms / 1000;
    format!("{}:{:02}", s / 60, s % 60)
}

fn fit(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(max.saturating_sub(1)).collect::<String>())
    }
}

// ------------------------------------------------------------ app

struct App {
    ctx: egui::Context,
    client: Client,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    view: View,
    search: String,
    search_at: Option<Instant>,
    playlists: Vec<PlaylistItem>,
    sections: Vec<(String, Vec<Card>)>,
    search_tracks: Vec<Track>,
    detail: Option<Detail>,
    loading: bool,
    user_label: String,
    // player
    now: Option<Track>,
    playing: bool,
    progress_ms: u64,
    progress_stamp: Instant,
    shuffle: bool,
    repeat: String,
    volume: f32,
    seek_drag: Option<f32>,
    last_poll: Instant,
    // lirik
    lyrics_open: bool,
    lyric_lines: Vec<(u64, String)>,
    lyric_plain: Vec<String>,
    lyric_track_id: String,
    lyric_status: String,
    last_lyric_idx: i64,
    // pengaturan
    settings_open: bool,
    liked_now: bool,
    devices_open: bool,
    devices: Vec<(String, String, String, bool)>,
    queue_open: bool,
    queue: Vec<Track>,
    cover_open: bool,
    update_label: String,
    cfg_client: String,
    cfg_discord: String,
    cfg_rpc: bool,
    toast: Option<(String, Instant)>,
    // gambar + warna album
    textures: HashMap<String, TextureHandle>,
    img_pending: HashSet<String>,
    album_colors: [Color32; 3],
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let client = Client::load();
        let (tx, rx) = channel();
        let (cfg_client, cfg_discord, cfg_rpc, logged_in) = {
            let c = client.cfg.lock().unwrap();
            (c.spotify_client_id.clone(), c.discord_app_id.clone(), c.discord_rpc, c.logged_in())
        };
        let mut app = Self {
            ctx: cc.egui_ctx.clone(),
            client,
            tx,
            rx,
            view: View::Home,
            search: String::new(),
            search_at: None,
            playlists: Vec::new(),
            sections: Vec::new(),
            search_tracks: Vec::new(),
            detail: None,
            loading: false,
            user_label: "Mode demo — login Spotify buat data asli.".into(),
            now: None,
            playing: false,
            progress_ms: 0,
            progress_stamp: Instant::now(),
            shuffle: false,
            repeat: "off".into(),
            volume: 70.0,
            seek_drag: None,
            last_poll: Instant::now() - Duration::from_secs(10),
            lyrics_open: false,
            lyric_lines: Vec::new(),
            lyric_plain: Vec::new(),
            lyric_track_id: String::new(),
            lyric_status: "Putar lagu, liriknya muncul di sini.".into(),
            last_lyric_idx: -1,
            settings_open: false,
            liked_now: false,
            devices_open: false,
            devices: Vec::new(),
            queue_open: false,
            queue: Vec::new(),
            cover_open: false,
            update_label: String::new(),
            cfg_client,
            cfg_discord,
            cfg_rpc,
            toast: None,
            textures: HashMap::new(),
            img_pending: HashSet::new(),
            album_colors: [
                Color32::from_rgb(46, 30, 34),
                Color32::from_rgb(26, 26, 30),
                Color32::from_rgb(20, 20, 24),
            ],
        };
        app.refresh_sidebar();
        app.show_home();
        match std::env::var("OMBAK_START").unwrap_or_default().as_str() {
            "library" => app.show_library(),
            "liked" => app.show_liked(),
            "local" => app.show_local(),
            _ => {}
        }
        app.check_update();
        if logged_in {
            app.after_login();
        }
        app
    }

    fn logged_in(&self) -> bool {
        self.client.cfg.lock().unwrap().logged_in()
    }

    fn spawn<F>(&self, f: F)
    where
        F: FnOnce(Client, Sender<Msg>) + Send + 'static,
    {
        let client = self.client.clone();
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            f(client, tx);
            ctx.request_repaint();
        });
    }

    fn toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now()));
    }

    fn api_toast(tx: &Sender<Msg>, status: u16) {
        match status {
            401 => { let _ = tx.send(Msg::Toast("Sesi Spotify habis, login lagi wok".into())); }
            403 => { let _ = tx.send(Msg::Toast("Spotify nolak: perintah ini butuh Premium / perangkat aktif".into())); }
            404 => { let _ = tx.send(Msg::Toast("Tidak ada perangkat Spotify aktif. Buka Spotify di HP/PC dulu".into())); }
            _ => {}
        }
    }

    // ------------------------------------------------ fetch

    fn refresh_sidebar(&mut self) {
        if !self.logged_in() {
            self.playlists = demo_playlists()
                .iter()
                .enumerate()
                .map(|(i, p)| PlaylistItem {
                    name: p.0.clone(),
                    sub: format!("Playlist · {} lagu", p.1),
                    image: String::new(),
                    action: Action::Demo(i),
                })
                .collect();
            return;
        }
        self.spawn(|client, tx| {
            if let Ok((status, body)) = client.request("GET", "/v1/me/playlists?limit=50", None) {
                Self::api_toast(&tx, status);
                let items = body.get("items").and_then(|v| v.as_array()).cloned().unwrap_or_default();
                let list = items.iter().filter(|p| !p.is_null()).map(|p| PlaylistItem {
                    name: p.get("name").and_then(|v| v.as_str()).unwrap_or("").into(),
                    sub: format!("Playlist · {} lagu", p.pointer("/tracks/total").and_then(|v| v.as_u64()).unwrap_or(0)),
                    image: img_of(p),
                    action: Action::Playlist(p.get("id").and_then(|v| v.as_str()).unwrap_or("").into()),
                }).collect();
                let _ = tx.send(Msg::Playlists(list));
            }
        });
    }

    fn show_home(&mut self) {
        self.view = View::Home;
        if !self.logged_in() {
            let pls: Vec<Card> = demo_playlists().iter().enumerate().map(|(i, p)| Card {
                title: p.0.clone(), sub: format!("{} lagu", p.1), image: String::new(), action: Action::Demo(i),
            }).collect();
            self.sections = vec![
                ("Dibuat untukmu".into(), demo_cards().into_iter().take(8).collect()),
                ("Dibuat untukmu".into(), pls.clone()),
                ("Baru diputar".into(), demo_cards().into_iter().skip(3).take(7).collect()),
                ("Campuran teratasmu".into(), pls),
            ];
            return;
        }
        self.loading = true;
        self.spawn(|client, tx| {
            let mut sections: Vec<(String, Vec<Card>)> = Vec::new();
            if let Ok((s, body)) = client.request("GET", "/v1/me/player/recently-played?limit=12", None) {
                Self::api_toast(&tx, s);
                let mut seen = HashSet::new();
                let mut cards = Vec::new();
                for it in body.get("items").and_then(|v| v.as_array()).cloned().unwrap_or_default() {
                    if let Some(t) = it.get("track") {
                        let id = t.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string();
                        if seen.insert(id) { cards.push(track_card(t)); }
                    }
                }
                if !cards.is_empty() { sections.push(("Baru diputar".into(), cards)); }
            }
            if let Ok((_, body)) = client.request("GET", "/v1/me/top/tracks?limit=12", None) {
                let cards: Vec<Card> = body.get("items").and_then(|v| v.as_array()).cloned().unwrap_or_default()
                    .iter().map(track_card).collect();
                if !cards.is_empty() { sections.push(("Lagu teratasmu".into(), cards)); }
            }
            if let Ok((_, body)) = client.request("GET", "/v1/me/playlists?limit=12", None) {
                let cards: Vec<Card> = body.get("items").and_then(|v| v.as_array()).cloned().unwrap_or_default()
                    .iter().filter(|p| !p.is_null()).map(playlist_card).collect();
                if !cards.is_empty() { sections.push(("Playlistmu".into(), cards)); }
            }
            let _ = tx.send(Msg::Sections(View::Home, sections));
        });
    }

    fn show_library(&mut self) {
        self.view = View::Library;
        if !self.logged_in() {
            self.sections = vec![("Playlist demo".into(), demo_playlists().iter().enumerate().map(|(i, p)| Card {
                title: p.0.clone(), sub: format!("{} lagu", p.1), image: String::new(), action: Action::Demo(i),
            }).collect())];
            return;
        }
        self.loading = true;
        self.spawn(|client, tx| {
            let mut sections = Vec::new();
            if let Ok((s, body)) = client.request("GET", "/v1/me/playlists?limit=50", None) {
                Self::api_toast(&tx, s);
                let cards: Vec<Card> = body.get("items").and_then(|v| v.as_array()).cloned().unwrap_or_default()
                    .iter().filter(|p| !p.is_null()).map(playlist_card).collect();
                sections.push(("Playlist".into(), cards));
            }
            if let Ok((_, body)) = client.request("GET", "/v1/me/albums?limit=24", None) {
                let cards: Vec<Card> = body.get("items").and_then(|v| v.as_array()).cloned().unwrap_or_default()
                    .iter().filter_map(|x| x.get("album")).map(|a| Card {
                        title: a.get("name").and_then(|v| v.as_str()).unwrap_or("").into(),
                        sub: artists_of(a),
                        image: img_of(a),
                        action: Action::Album(a.get("id").and_then(|v| v.as_str()).unwrap_or("").into()),
                    }).collect();
                sections.push(("Album tersimpan".into(), cards));
            }
            let _ = tx.send(Msg::Sections(View::Library, sections));
        });
    }

    fn show_search(&mut self, q: String) {
        self.view = View::Search;
        self.search_tracks.clear();
        if q.is_empty() {
            self.sections = vec![("Ketik di kotak pencarian di atas.".into(), Vec::new())];
            return;
        }
        if !self.logged_in() {
            let ql = q.to_lowercase();
            let hits: Vec<Card> = demo_cards().into_iter()
                .filter(|c| format!("{} {}", c.title, c.sub).to_lowercase().contains(&ql))
                .collect();
            self.sections = vec![(format!("Hasil demo: {q}"), hits)];
            return;
        }
        self.loading = true;
        self.spawn(move |client, tx| {
            let path = format!("/v1/search?q={}&type=track,album,playlist&limit=12", api::url_encode(&q));
            if let Ok((s, body)) = client.request("GET", &path, None) {
                Self::api_toast(&tx, s);
                let tracks: Vec<Track> = body.pointer("/tracks/items").and_then(|v| v.as_array()).cloned().unwrap_or_default()
                    .iter().map(parse_track).collect();
                let _ = tx.send(Msg::SearchTracks(tracks));
                let mut sections = Vec::new();
                let albums: Vec<Card> = body.pointer("/albums/items").and_then(|v| v.as_array()).cloned().unwrap_or_default()
                    .iter().map(|a| Card {
                        title: a.get("name").and_then(|v| v.as_str()).unwrap_or("").into(),
                        sub: artists_of(a),
                        image: img_of(a),
                        action: Action::Album(a.get("id").and_then(|v| v.as_str()).unwrap_or("").into()),
                    }).collect();
                if !albums.is_empty() { sections.push(("Album".into(), albums)); }
                let pls: Vec<Card> = body.pointer("/playlists/items").and_then(|v| v.as_array()).cloned().unwrap_or_default()
                    .iter().filter(|p| !p.is_null()).map(playlist_card).collect();
                if !pls.is_empty() { sections.push(("Playlist".into(), pls)); }
                let _ = tx.send(Msg::Sections(View::Search, sections));
            }
        });
    }

    fn open_action(&mut self, action: Action) {
        match action {
            Action::Demo(i) => {
                let demos = demo_playlists();
                if let Some(p) = demos.get(i) {
                    self.detail = Some(Detail {
                        kind: "Playlist demo".into(),
                        title: p.0.clone(),
                        sub: format!("{} lagu · login buat putar beneran", p.1),
                        image: String::new(),
                        tracks: p.2.iter().enumerate().map(|(j, t)| Track {
                            id: format!("demo{i}-{j}"),
                            name: t.0.into(),
                            artists: t.1.into(),
                            first_artist: t.1.into(),
                            album: p.0.clone(),
                            duration_ms: t.2 * 1000,
                            ..Default::default()
                        }).collect(),
                        context_uri: String::new(),
                    });
                    self.view = View::Detail;
                }
            }
            Action::Track { uri, context } => self.play_track(uri, context),
            Action::Playlist(id) => {
                self.loading = true;
                self.view = View::Detail;
                self.spawn(move |client, tx| {
                    if let Ok((s, body)) = client.request("GET", &format!("/v1/playlists/{id}"), None) {
                        Self::api_toast(&tx, s);
                        if body.get("id").is_some() {
                            let tracks = body.pointer("/tracks/items").and_then(|v| v.as_array()).cloned().unwrap_or_default()
                                .iter().filter_map(|x| x.get("track")).filter(|t| !t.is_null())
                                .map(parse_track).collect();
                            let _ = tx.send(Msg::Detail(Detail {
                                kind: "Playlist".into(),
                                title: body.get("name").and_then(|v| v.as_str()).unwrap_or("").into(),
                                sub: format!("{} · {} lagu",
                                    body.pointer("/owner/display_name").and_then(|v| v.as_str()).unwrap_or(""),
                                    body.pointer("/tracks/total").and_then(|v| v.as_u64()).unwrap_or(0)),
                                image: img_of(&body),
                                tracks,
                                context_uri: body.get("uri").and_then(|v| v.as_str()).unwrap_or("").into(),
                            }));
                        }
                    }
                });
            }
            Action::Album(id) => {
                self.loading = true;
                self.view = View::Detail;
                self.spawn(move |client, tx| {
                    if let Ok((s, body)) = client.request("GET", &format!("/v1/albums/{id}"), None) {
                        Self::api_toast(&tx, s);
                        if body.get("id").is_some() {
                            let album_name = body.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
                            let image = img_of(&body);
                            let tracks = body.pointer("/tracks/items").and_then(|v| v.as_array()).cloned().unwrap_or_default()
                                .iter().map(|t| {
                                    let mut tr = parse_track(t);
                                    tr.album = album_name.clone();
                                    tr.image = image.clone();
                                    tr
                                }).collect();
                            let _ = tx.send(Msg::Detail(Detail {
                                kind: "Album".into(),
                                title: album_name,
                                sub: format!("{} · {}", artists_of(&body),
                                    body.get("release_date").and_then(|v| v.as_str()).unwrap_or("")),
                                image,
                                tracks,
                                context_uri: body.get("uri").and_then(|v| v.as_str()).unwrap_or("").into(),
                            }));
                        }
                    }
                });
            }
        }
    }

    // ------------------------------------------------ playback

    fn player_cmd(&mut self, method: &'static str, path: String, body: Option<Value>) {
        if !self.logged_in() {
            self.toast("Login Spotify dulu wok, ini masih demo");
            return;
        }
        self.spawn(move |client, tx| {
            match client.request(method, &path, body) {
                Ok((status, _)) => Self::api_toast(&tx, status),
                Err(e) => { let _ = tx.send(Msg::Toast(e)); }
            }
        });
        self.last_poll = Instant::now() - Duration::from_secs(4);
    }

    fn play_track(&mut self, uri: String, context: String) {
        if uri.is_empty() {
            self.toast("Login Spotify dulu wok, ini masih demo");
            return;
        }
        let body = if context.is_empty() {
            json!({ "uris": [uri] })
        } else {
            json!({ "context_uri": context, "offset": { "uri": uri } })
        };
        self.player_cmd("PUT", "/v1/me/player/play".into(), Some(body));
    }

    fn poll_player(&mut self) {
        if !self.logged_in() { return; }
        self.last_poll = Instant::now();
        self.spawn(|client, tx| {
            if let Ok((status, body)) = client.request("GET", "/v1/me/player", None) {
                if status == 204 || body.get("item").map(|v| v.is_null()).unwrap_or(true) {
                    let _ = tx.send(Msg::Player(None));
                    return;
                }
                let track = parse_track(body.get("item").unwrap());
                let _ = tx.send(Msg::Player(Some((
                    track,
                    body.get("is_playing").and_then(|v| v.as_bool()).unwrap_or(false),
                    body.get("progress_ms").and_then(|v| v.as_u64()).unwrap_or(0),
                    body.get("shuffle_state").and_then(|v| v.as_bool()).unwrap_or(false),
                    body.get("repeat_state").and_then(|v| v.as_str()).unwrap_or("off").into(),
                ))));
            }
        });
    }

    fn progress_now(&self) -> u64 {
        let dur = self.now.as_ref().map(|t| t.duration_ms).unwrap_or(0);
        let extra = if self.playing { self.progress_stamp.elapsed().as_millis() as u64 } else { 0 };
        (self.progress_ms + extra).min(dur.max(self.progress_ms))
    }

    fn on_track_changed(&mut self, track: &Track) {
        self.liked_now = false;
        if self.logged_in() && !track.id.is_empty() {
            let id = track.id.clone();
            self.spawn(move |client, tx| {
                if let Ok((_, body)) = client.request("GET", &format!("/v1/me/tracks/contains?ids={id}"), None) {
                    let v = body.as_array().and_then(|a| a.first())
                        .and_then(|x| x.as_bool()).unwrap_or(false);
                    let _ = tx.send(Msg::LikedNow(v));
                }
            });
        }
        self.load_lyrics(track.clone());
        let rpc = self.client.cfg.lock().unwrap().discord_rpc;
        if rpc {
            let start = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0)
                .saturating_sub(self.progress_now());
            let (title, artist, album, dur, url) = (
                track.name.clone(), track.artists.clone(), track.album.clone(),
                track.duration_ms, track.spotify_url.clone(),
            );
            self.spawn(move |client, tx| {
                if let Err(e) = client.discord_set(&title, &artist, &album, start, start + dur, &url) {
                    let _ = tx.send(Msg::Toast(format!("Discord RPC: {e}")));
                }
            });
        }
    }

    fn load_lyrics(&mut self, track: Track) {
        if self.lyric_track_id == track.id && !track.id.is_empty() { return; }
        self.lyric_track_id = track.id.clone();
        self.lyric_lines.clear();
        self.lyric_plain.clear();
        self.lyric_status = "Nyari lirik…".into();
        self.last_lyric_idx = -1;
        self.spawn(move |client, tx| {
            match client.lyrics(&track.name, &track.first_artist, &track.album, track.duration_ms / 1000) {
                Ok(body) => {
                    let found = body.get("found").and_then(|v| v.as_bool()).unwrap_or(false);
                    let mut lines = Vec::new();
                    if let Some(synced) = body.get("synced").and_then(|v| v.as_str()) {
                        for line in synced.lines() {
                            if let Some(rest) = line.strip_prefix('[') {
                                if let Some((stamp, text)) = rest.split_once(']') {
                                    let mut it = stamp.split(':');
                                    if let (Some(m), Some(s)) = (it.next(), it.next()) {
                                        if let (Ok(m), Ok(s)) = (m.parse::<u64>(), s.parse::<f64>()) {
                                            lines.push(((m * 60) * 1000 + (s * 1000.0) as u64, text.trim().to_string()));
                                        }
                                    }
                                }
                            }
                        }
                    }
                    let plain = body.get("plain").and_then(|v| v.as_str())
                        .map(|p| p.lines().map(|l| l.to_string()).collect())
                        .unwrap_or_default();
                    let _ = tx.send(Msg::Lyrics { track_id: track.id.clone(), lines, plain, found });
                }
                Err(e) => { let _ = tx.send(Msg::Toast(format!("Lirik gagal dimuat: {e}"))); }
            }
        });
    }


    fn show_track_list(&mut self, view: View, kind: &str, title: &str, path: &str) {
        self.view = view;
        if !self.logged_in() {
            let tracks = demo_cards().into_iter().take(12).enumerate().map(|(j, c)| Track {
                id: format!("demo-list-{j}"), name: c.title, artists: c.sub.clone(),
                first_artist: c.sub, album: title.into(), duration_ms: 240_000,
                ..Default::default()
            }).collect();
            self.detail = Some(Detail { kind: kind.into(), title: title.into(),
                sub: "Mode demo — login buat data aslimu".into(), image: String::new(),
                tracks, context_uri: String::new() });
            return;
        }
        self.loading = true;
        let (kind, title, path) = (kind.to_string(), title.to_string(), path.to_string());
        self.spawn(move |client, tx| {
            if let Ok((st, body)) = client.request("GET", &path, None) {
                Self::api_toast(&tx, st);
                let mut seen = HashSet::new();
                let mut tracks = Vec::new();
                for it in body.get("items").and_then(|v| v.as_array()).cloned().unwrap_or_default() {
                    let t = it.get("track").cloned().unwrap_or(it);
                    if t.is_null() { continue; }
                    let tr = parse_track(&t);
                    if seen.insert(tr.id.clone()) { tracks.push(tr); }
                }
                let sub = format!("{} lagu", tracks.len());
                let _ = tx.send(Msg::Detail(Detail { kind, title, sub,
                    image: tracks.first().map(|t| t.image.clone()).unwrap_or_default(),
                    tracks, context_uri: String::new() }));
            }
        });
    }

    fn show_liked(&mut self) {
        self.show_track_list(View::Liked, "Playlist", "Liked Songs", "/v1/me/tracks?limit=50");
    }
    fn show_recents(&mut self) {
        self.show_track_list(View::Recents, "Riwayat", "Recents", "/v1/me/player/recently-played?limit=50");
    }
    fn show_local(&mut self) {
        self.view = View::Local;
        let home = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")).unwrap_or_default();
        let root = std::path::Path::new(&home).join("Music");
        let mut tracks = Vec::new();
        fn walk(dir: &std::path::Path, depth: u32, out: &mut Vec<Track>) {
            if depth > 3 || out.len() >= 200 { return; }
            if let Ok(entries) = std::fs::read_dir(dir) {
                for e in entries.flatten() {
                    let path = e.path();
                    if path.is_dir() { walk(&path, depth + 1, out); continue; }
                    let ext = path.extension().and_then(|x| x.to_str()).unwrap_or("").to_lowercase();
                    if ["mp3", "flac", "ogg", "wav", "m4a"].contains(&ext.as_str()) {
                        out.push(Track {
                            id: path.to_string_lossy().into(),
                            name: path.file_stem().and_then(|x| x.to_str()).unwrap_or("").into(),
                            artists: path.parent().and_then(|x| x.file_name())
                                .and_then(|x| x.to_str()).unwrap_or("File lokal").into(),
                            album: "Local Files".into(),
                            uri: path.to_string_lossy().into(),
                            ..Default::default()
                        });
                    }
                }
            }
        }
        walk(&root, 0, &mut tracks);
        let sub = if tracks.is_empty() {
            format!("Tidak ada file audio di {}", root.display())
        } else {
            format!("{} file di {} · klik buat buka di pemutar bawaan", tracks.len(), root.display())
        };
        self.detail = Some(Detail { kind: "Local Files".into(), title: "Local Files".into(),
            sub, image: String::new(), tracks, context_uri: String::new() });
    }

    fn toggle_like(&mut self) {
        let Some(t) = self.now.clone() else { self.toast("Belum ada lagu wok"); return; };
        if t.id.is_empty() || !self.logged_in() { self.toast("Login Spotify dulu wok"); return; }
        let method = if self.liked_now { "DELETE" } else { "PUT" };
        self.liked_now = !self.liked_now;
        self.player_cmd(method, format!("/v1/me/tracks?ids={}", t.id), None);
    }

    fn load_devices(&mut self) {
        if !self.logged_in() { self.toast("Login Spotify dulu wok"); return; }
        self.spawn(|client, tx| {
            if let Ok((st, body)) = client.request("GET", "/v1/me/player/devices", None) {
                Self::api_toast(&tx, st);
                let list = body.get("devices").and_then(|v| v.as_array()).cloned().unwrap_or_default()
                    .iter().map(|d| (
                        d.get("id").and_then(|v| v.as_str()).unwrap_or("").into(),
                        d.get("name").and_then(|v| v.as_str()).unwrap_or("").into(),
                        d.get("type").and_then(|v| v.as_str()).unwrap_or("").into(),
                        d.get("is_active").and_then(|v| v.as_bool()).unwrap_or(false),
                    )).collect();
                let _ = tx.send(Msg::Devices(list));
            }
        });
    }

    fn load_queue(&mut self) {
        if !self.logged_in() { self.toast("Login Spotify dulu wok"); return; }
        self.spawn(|client, tx| {
            if let Ok((st, body)) = client.request("GET", "/v1/me/player/queue", None) {
                Self::api_toast(&tx, st);
                let list = body.get("queue").and_then(|v| v.as_array()).cloned().unwrap_or_default()
                    .iter().map(parse_track).collect();
                let _ = tx.send(Msg::Queue(list));
            }
        });
    }

    fn check_update(&mut self) {
        self.spawn(|_client, tx| {
            let url = "https://api.github.com/repos/epep32/Ombak/releases/latest";
            if let Ok(resp) = ureq::get(url).set("User-Agent", "ombak").call() {
                if let Ok(body) = resp.into_json::<Value>() {
                    if let Some(tag) = body.get("tag_name").and_then(|v| v.as_str()) {
                        let build: u64 = tag.rsplit('-').next()
                            .and_then(|n| n.parse().ok()).unwrap_or(0);
                        if build > 3 {
                            let _ = tx.send(Msg::Update(format!(
                                "Pembaruan tersedia: {tag} — github.com/epep32/Ombak/releases/latest")));
                        }
                    }
                }
            }
        });
    }

    fn after_login(&mut self) {
        self.refresh_sidebar();
        self.show_home();
        self.poll_player();
        self.spawn(|client, tx| {
            if let Ok((_, body)) = client.request("GET", "/v1/me", None) {
                if let Some(name) = body.get("display_name").and_then(|v| v.as_str()) {
                    let product = body.get("product").and_then(|v| v.as_str()).unwrap_or("");
                    let label = if product == "premium" {
                        format!("Login sebagai {name} · Premium")
                    } else {
                        format!("Login sebagai {name} · Free (play butuh Premium)")
                    };
                    let _ = tx.send(Msg::Me(label));
                }
            }
        });
    }

    fn save_settings(&mut self) {
        {
            let mut cfg = self.client.cfg.lock().unwrap();
            cfg.spotify_client_id = self.cfg_client.trim().to_string();
            cfg.discord_app_id = self.cfg_discord.trim().to_string();
            cfg.discord_rpc = self.cfg_rpc;
        }
        self.client.save();
    }

    fn do_login(&mut self) {
        self.save_settings();
        if self.cfg_client.trim().is_empty() {
            self.toast("Isi Spotify Client ID dulu wok");
            self.settings_open = true;
            return;
        }
        self.toast("Browser kebuka, login Spotify di sana…");
        self.spawn(|client, tx| {
            let _ = tx.send(Msg::LoginDone(client.login()));
        });
    }

    fn request_image(&mut self, url: &str) {
        if url.is_empty() || self.textures.contains_key(url) || self.img_pending.contains(url) {
            return;
        }
        self.img_pending.insert(url.to_string());
        let url = url.to_string();
        self.spawn(move |_client, tx| {
            if let Ok(resp) = ureq::get(&url).call() {
                let mut bytes = Vec::new();
                use std::io::Read as _;
                if resp.into_reader().take(4_000_000).read_to_end(&mut bytes).is_ok() {
                    let _ = tx.send(Msg::Image { url, bytes });
                }
            }
        });
    }

    fn handle_msgs(&mut self) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Playlists(list) => self.playlists = list,
                Msg::Sections(view, sections) => {
                    if self.view == view {
                        self.sections = sections;
                        self.loading = false;
                    }
                }
                Msg::SearchTracks(tracks) => self.search_tracks = tracks,
                Msg::Detail(detail) => {
                    self.loading = false;
                    if !detail.image.is_empty() {
                        self.request_image(&detail.image.clone());
                    }
                    self.detail = Some(detail);
                }
                Msg::Player(state) => {
                    if let Some((track, playing, progress, shuffle, repeat)) = state {
                        let changed = self.now.as_ref().map(|t| t.id != track.id).unwrap_or(true);
                        self.now = Some(track.clone());
                        self.playing = playing;
                        self.progress_ms = progress;
                        self.progress_stamp = Instant::now();
                        self.shuffle = shuffle;
                        self.repeat = repeat;
                        if changed {
                            self.request_image(&track.image.clone());
                            self.on_track_changed(&track);
                        }
                    }
                }
                Msg::Lyrics { track_id, lines, plain, found } => {
                    if track_id == self.lyric_track_id {
                        self.lyric_lines = lines;
                        self.lyric_plain = plain;
                        self.lyric_status = if found {
                            String::new()
                        } else {
                            "Lirik tidak ketemu di LRCLIB.".into()
                        };
                    }
                }
                Msg::LoginDone(result) => match result {
                    Ok(()) => {
                        self.settings_open = false;
                        self.toast("Login Spotify berhasil");
                        self.after_login();
                    }
                    Err(e) => self.toast(e),
                },
                Msg::Me(label) => self.user_label = label,
                Msg::Image { url, bytes } => {
                    self.img_pending.remove(&url);
                    if let Ok(img) = image::load_from_memory(&bytes) {
                        let rgba = img.to_rgba8();
                        // warna album dari cover lagu yang lagi jalan
                        if self.now.as_ref().map(|t| t.image == url).unwrap_or(false) {
                            self.album_colors = dominant_colors(&rgba);
                        }
                        let size = [rgba.width() as usize, rgba.height() as usize];
                        let color_image = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
                        let tex = self.ctx.load_texture(&url, color_image, TextureOptions::LINEAR);
                        self.textures.insert(url, tex);
                    }
                }
                Msg::Devices(list) => self.devices = list,
                Msg::Queue(list) => self.queue = list,
                Msg::LikedNow(v) => self.liked_now = v,
                Msg::Update(label) => { self.update_label = label.clone(); self.toast(label); }
                Msg::Toast(m) => self.toast(m),
            }
        }
    }
}

fn dominant_colors(rgba: &image::RgbaImage) -> [Color32; 3] {
    let mut buckets: HashMap<(u8, u8, u8), (u64, u64, u64, u64)> = HashMap::new();
    for p in rgba.pixels().step_by(37) {
        let (r, g, b) = (p[0] as u64, p[1] as u64, p[2] as u64);
        let mx = r.max(g).max(b);
        let mn = r.min(g).min(b);
        if mx < 36 || mx - mn < 28 { continue; }
        let e = buckets.entry(((r >> 5) as u8, (g >> 5) as u8, (b >> 5) as u8)).or_default();
        e.0 += r; e.1 += g; e.2 += b; e.3 += 1;
    }
    let mut top: Vec<(u64, Color32)> = buckets.values().map(|&(r, g, b, n)| {
        let (r, g, b) = (r / n.max(1), g / n.max(1), b / n.max(1));
        let gray = (r + g + b) / 3;
        let mix = |v: u64| (((v * 45 + gray * 55) / 100) as f32 * 0.55).min(120.0) as u8;
        (n, Color32::from_rgb(mix(r), mix(g), mix(b)))
    }).collect();
    top.sort_by_key(|x| std::cmp::Reverse(x.0));
    if top.is_empty() {
        return [Color32::from_rgb(46, 30, 34), Color32::from_rgb(26, 26, 30), Color32::from_rgb(20, 20, 24)];
    }
    [
        top[0].1,
        top.get(1).map(|x| x.1).unwrap_or(top[0].1),
        top.get(2).map(|x| x.1).unwrap_or(top[0].1),
    ]
}

// ------------------------------------------------------------ liquid glass UI
// Layout/visual mengikuti acuan video Rustify (rail ikon ramping, search
// pill tengah, greeting + filter pill, quick-pick chips, kartu cover
// tanpa kotak, player bar bawah, lirik full-area). Kode & isi tulisan
// sendiri, tanpa aset/kode Rustify.

fn glass(alpha: u8) -> Frame {
    Frame::none()
        .fill(Color32::from_rgba_unmultiplied(16, 16, 19, alpha))
        .stroke(Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 30)))
        .rounding(Rounding::same(14.0))
        .inner_margin(egui::Margin::same(12.0))
        .shadow(egui::epaint::Shadow {
            offset: Vec2::new(0.0, 6.0),
            blur: 18.0,
            spread: 0.0,
            color: Color32::from_black_alpha(90),
        })
}

fn pill(ui: &mut egui::Ui, label: &str, primary: bool) -> bool {
    let text = RichText::new(label).size(13.5).strong()
        .color(if primary { TEAL_DARK } else { TEXT });
    let btn = egui::Button::new(text)
        .fill(if primary { TEAL } else { Color32::from_rgba_unmultiplied(255, 255, 255, 30) })
        .stroke(Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 52)))
        .rounding(Rounding::same(999.0))
        .min_size(Vec2::new(0.0, 32.0));
    ui.add(btn).clicked()
}

fn greeting() -> &'static str {
    // jam lokal kasar dari UTC+7 (WIB), cukup buat sapaan
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let hour = ((secs / 3600) + 7) % 24;
    match hour {
        4..=10 => "Selamat pagi",
        11..=14 => "Selamat siang",
        15..=18 => "Selamat sore",
        _ => "Selamat malam",
    }
}

impl App {
    fn paint_background(&self, painter: &egui::Painter, rect: Rect) {
        // latar full-bleed warna album, gelap di bawah (kayak acuan)
        painter.rect_filled(rect, Rounding::ZERO, Color32::from_rgb(12, 12, 14));
        let blobs = [
            (Pos2::new(rect.left() + rect.width() * 0.30, rect.top() - rect.height() * 0.10), rect.width() * 0.62, self.album_colors[0]),
            (Pos2::new(rect.right() - rect.width() * 0.08, rect.top() + rect.height() * 0.16), rect.width() * 0.44, self.album_colors[2]),
            (Pos2::new(rect.left() + rect.width() * 0.55, rect.bottom() + rect.height() * 0.12), rect.width() * 0.55, self.album_colors[1]),
        ];
        for (center, radius, color) in blobs {
            // radial gradient mesh: tengah berwarna, tepi transparan
            let mut mesh = egui::Mesh::default();
            let center_color = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 150);
            let edge_color = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 0);
            mesh.colored_vertex(center, center_color);
            let segments = 56;
            for i in 0..=segments {
                let a = i as f32 / segments as f32 * std::f32::consts::TAU;
                mesh.colored_vertex(
                    Pos2::new(center.x + a.cos() * radius, center.y + a.sin() * radius),
                    edge_color);
            }
            for i in 0..segments {
                mesh.add_triangle(0, i + 1, i + 2);
            }
            painter.add(egui::Shape::mesh(mesh));
        }
        // gelapkan bawah biar player bar & teks kebaca
        for i in 0..24 {
            let t = i as f32 / 24.0;
            let y = rect.top() + rect.height() * (0.45 + 0.55 * t);
            painter.rect_filled(
                Rect::from_min_max(Pos2::new(rect.left(), y),
                    Pos2::new(rect.right(), y + rect.height() * 0.55 / 24.0 + 1.0)),
                Rounding::ZERO,
                Color32::from_black_alpha((t * 120.0) as u8));
        }

    }

    fn cover(&mut self, ui: &mut egui::Ui, rect: Rect, url: &str, rounding: f32) {
        self.request_image(url);
        if let Some(tex) = self.textures.get(url) {
            ui.put(rect, egui::Image::new((tex.id(), rect.size())).rounding(rounding));
        } else {
            let p = ui.painter();
            let tones = [
                Color32::from_rgb(52, 44, 58), Color32::from_rgb(58, 46, 40),
                Color32::from_rgb(40, 52, 54), Color32::from_rgb(56, 40, 46),
                Color32::from_rgb(44, 48, 62), Color32::from_rgb(50, 54, 42),
                Color32::from_rgb(62, 52, 44),
            ];
            let seed = url.bytes().fold((rect.min.x as usize) * 31 + (rect.min.y as usize) * 57,
                |a, b| a + b as usize);
            p.rect_filled(rect, Rounding::same(rounding), tones[seed % tones.len()]);
            p.text(rect.center(), Align2::CENTER_CENTER, "♪",
                FontId::proportional((rect.height() * 0.34).clamp(13.0, 44.0)),
                Color32::from_rgba_unmultiplied(255, 255, 255, 120));
        }
    }

    /// Rail ikon ramping kiri (kayak acuan): logo, nav ikon, cover
    /// playlist bulat, pengaturan di bawah.
    fn rail(&mut self, ui: &mut egui::Ui) {
        ui.vertical_centered(|ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::new(30.0, 26.0), Sense::hover());
            let heights = [10.0, 18.0, 24.0, 14.0, 20.0];
            for (i, h) in heights.iter().enumerate() {
                let x = rect.left() + i as f32 * 6.0;
                ui.painter().rect_filled(
                    Rect::from_min_max(
                        Pos2::new(x, rect.center().y - h / 2.0),
                        Pos2::new(x + 4.0, rect.center().y + h / 2.0)),
                    Rounding::same(2.0), TEAL);
            }
            ui.add_space(16.0);
            let nav = [
                (View::Home, 0, "Beranda"),
                (View::Search, 1, "Cari"),
                (View::Library, 2, "Pustaka"),
            ];
            let mut go: Option<View> = None;
            for (view, icon, tip) in nav {
                let active = self.view == view;
                let (rect, resp) = ui.allocate_exact_size(Vec2::splat(42.0), Sense::click());
                if active || resp.hovered() {
                    ui.painter().rect_filled(rect, Rounding::same(13.0),
                        Color32::from_rgba_unmultiplied(255, 255, 255, if active { 52 } else { 26 }));
                    ui.painter().rect_stroke(rect, Rounding::same(13.0),
                        Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 60)));
                }
                draw_nav_icon(ui.painter(), rect.center(), icon,
                    if active { TEXT } else { MUTED });
                if resp.on_hover_text(tip).clicked() {
                    go = Some(view);
                }
                ui.add_space(6.0);
            }
            if let Some(view) = go {
                match view {
                    View::Home => self.show_home(),
                    View::Library => self.show_library(),
                    View::Search => { let q = self.search.clone(); self.show_search(q); }
                    _ => {}
                }
            }
            // lagu disukai -> pustaka (hati kayak acuan)
            let (rect, resp) = ui.allocate_exact_size(Vec2::splat(42.0), Sense::click());
            if resp.hovered() {
                ui.painter().rect_filled(rect, Rounding::same(13.0),
                    Color32::from_rgba_unmultiplied(255, 255, 255, 26));
            }
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, "♥",
                FontId::proportional(17.0), Color32::from_rgb(240, 110, 140));
            if resp.on_hover_text("Liked Songs").clicked() {
                self.show_liked();
            }
            ui.add_space(12.0);
            ui.separator();
            ui.add_space(10.0);
            // cover playlist bulat
            let playlists = self.playlists.clone();
            let mut clicked: Option<Action> = None;
            let avail_h = (ui.available_height() - 58.0).max(50.0);
            egui::ScrollArea::vertical().id_salt("rail-playlists")
                .max_height(avail_h).show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        for item in &playlists {
                            let (rect, resp) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::click());
                            self.cover(ui, rect, &item.image, 22.0);
                            if resp.hovered() {
                                ui.painter().circle_stroke(rect.center(), 22.0,
                                    Stroke::new(2.0, TEAL));
                            }
                            if resp.on_hover_text(&item.name).clicked() {
                                clicked = Some(item.action.clone());
                            }
                            ui.add_space(8.0);
                        }
                    });
                });
            if let Some(action) = clicked {
                self.open_action(action);
            }
            ui.add_space(6.0);
            let (rect, resp) = ui.allocate_exact_size(Vec2::splat(42.0), Sense::click());
            if resp.hovered() {
                ui.painter().rect_filled(rect, Rounding::same(13.0),
                    Color32::from_rgba_unmultiplied(255, 255, 255, 26));
            }
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, "⚙",
                FontId::proportional(19.0), MUTED);
            if resp.on_hover_text("Pengaturan").clicked() {
                self.settings_open = true;
            }
        });
    }


    /// Sidebar pustaka berlabel (kayak acuan pas Library kebuka):
    /// nav berlabel, daftar tersimpan, pengaturan di bawah.
    fn sidebar(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new("Library").size(15.0).strong().color(TEXT));
        ui.add_space(10.0);
        let mut go: Option<View> = None;
        let mut toast: Option<&str> = None;
        for (view, icon, label) in [
            (Some(View::Home), 0, "Home"),
            (Some(View::Search), 1, "Search"),
            (Some(View::Library), 2, "Your Library"),
            (Some(View::Liked), 3, "Liked Songs"),
            (Some(View::Recents), 4, "Recents"),
            (Some(View::Local), 5, "Local Files"),
        ] {
            let active = view.as_ref() == Some(&self.view);
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), Sense::click());
            if active || resp.hovered() {
                ui.painter().rect_filled(rect, Rounding::same(7.0),
                    Color32::from_rgba_unmultiplied(255, 255, 255, if active { 36 } else { 18 }));
            }
            let c = Pos2::new(rect.left() + 14.0, rect.center().y);
            if icon == 3 {
                ui.painter().text(c, Align2::CENTER_CENTER, "♥", FontId::proportional(13.0),
                    Color32::from_rgb(240, 110, 140));
            } else if icon >= 4 {
                ui.painter().circle_stroke(c, 6.5, Stroke::new(1.6, MUTED));
                if icon == 4 {
                    ui.painter().line_segment([c, Pos2::new(c.x, c.y - 4.5)], Stroke::new(1.6, MUTED));
                    ui.painter().line_segment([c, Pos2::new(c.x + 3.5, c.y)], Stroke::new(1.6, MUTED));
                }
            } else {
                draw_nav_icon(ui.painter(), c, icon, if active { TEXT } else { MUTED });
            }
            ui.painter().text(Pos2::new(rect.left() + 32.0, rect.center().y), Align2::LEFT_CENTER,
                label, FontId::proportional(13.0), if active { TEXT } else { MUTED });
            if resp.clicked() {
                match view {
                    Some(v) => go = Some(v),
                    None => toast = Some("File lokal belum ada di Ombak wok"),
                }
            }
        }
        if let Some(m) = toast { self.toast(m); }
        if let Some(view) = go {
            match view {
                View::Home => self.show_home(),
                View::Library => self.show_library(),
                View::Search => { let q = self.search.clone(); self.show_search(q); }
                View::Liked => self.show_liked(),
                View::Recents => self.show_recents(),
                View::Local => self.show_local(),
                View::Detail => {}
            }
        }
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("SAVED").size(10.5).strong().color(MUTED));
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new("+").size(15.0).color(MUTED));
            });
        });
        ui.add_space(6.0);
        let playlists = self.playlists.clone();
        let mut clicked: Option<Action> = None;
        let avail_h = (ui.available_height() - 46.0).max(60.0);
        egui::ScrollArea::vertical().id_salt("sidebar-saved").max_height(avail_h).show(ui, |ui| {
            for item in &playlists {
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::click());
                if resp.hovered() {
                    ui.painter().rect_filled(rect, Rounding::same(7.0),
                        Color32::from_rgba_unmultiplied(255, 255, 255, 18));
                }
                let cover_rect = Rect::from_min_size(Pos2::new(rect.left() + 2.0, rect.top() + 4.0), Vec2::splat(26.0));
                self.cover(ui, cover_rect, &item.image, 13.0);
                ui.painter().text(Pos2::new(rect.left() + 38.0, rect.center().y), Align2::LEFT_CENTER,
                    fit(&item.name, 22), FontId::proportional(12.5), TEXT);
                if resp.clicked() { clicked = Some(item.action.clone()); }
            }
        });
        if let Some(action) = clicked { self.open_action(action); }
        ui.add_space(6.0);
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(rect, Rounding::same(7.0),
                Color32::from_rgba_unmultiplied(255, 255, 255, 18));
        }
        ui.painter().text(Pos2::new(rect.left() + 14.0, rect.center().y), Align2::CENTER_CENTER,
            "⚙", FontId::proportional(14.0), MUTED);
        ui.painter().text(Pos2::new(rect.left() + 32.0, rect.center().y), Align2::LEFT_CENTER,
            "Settings", FontId::proportional(13.0), MUTED);
        if resp.clicked() { self.settings_open = true; }
    }

    /// Quick-pick chips lebar (kayak acuan): cover kiri, judul/sub,
    /// tombol putar lingkaran kanan.
    fn quick_chips(&mut self, ui: &mut egui::Ui, cards: &[Card]) {
        let cols = if ui.available_width() > 980.0 { 4 } else if ui.available_width() > 680.0 { 3 } else { 2 };
        let gap = 12.0;
        let chip_w = (ui.available_width() - gap * (cols as f32 - 1.0)) / cols as f32;
        let mut clicked: Option<Action> = None;
        for row in cards.iter().take(8).collect::<Vec<_>>().chunks(cols) {
            ui.horizontal(|ui| {
                for card in row {
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(chip_w, 48.0), Sense::click());
                    let hover = resp.hovered();
                    ui.painter().rect_filled(rect, Rounding::same(8.0),
                        if hover { Color32::from_rgb(52, 50, 54) } else { Color32::from_rgb(36, 34, 38) });
                    let cover_rect = Rect::from_min_size(rect.min, Vec2::splat(48.0));
                    self.cover(ui, cover_rect, &card.image, 8.0);
                    let tx = rect.left() + 58.0;
                    let tw = ((chip_w - 104.0) / 6.8) as usize;
                    ui.painter().text(Pos2::new(tx, rect.top() + 8.0), Align2::LEFT_TOP,
                        fit(&card.title, tw.max(8)), FontId::proportional(12.5), TEXT);
                    ui.painter().text(Pos2::new(tx, rect.top() + 26.0), Align2::LEFT_TOP,
                        fit(&card.sub, tw.max(8)), FontId::proportional(11.0), MUTED);
                    let fab = Pos2::new(rect.right() - 22.0, rect.center().y);
                    ui.painter().circle_filled(fab, 13.0,
                        Color32::from_rgba_unmultiplied(255, 255, 255, if hover { 235 } else { 190 }));
                    ui.painter().add(egui::Shape::convex_polygon(
                        vec![
                            Pos2::new(fab.x - 4.0, fab.y - 7.0),
                            Pos2::new(fab.x - 4.0, fab.y + 7.0),
                            Pos2::new(fab.x + 8.0, fab.y),
                        ],
                        Color32::BLACK, Stroke::NONE));
                    if resp.clicked() {
                        clicked = Some(card.action.clone());
                    }
                    ui.add_space(gap - 8.0);
                }
            });
            ui.add_space(8.0);
        }
        if let Some(action) = clicked {
            self.open_action(action);
        }
    }

    /// Kartu cover tanpa kotak (kayak acuan): cover besar membulat,
    /// judul/sub di bawahnya.
    fn card_grid(&mut self, ui: &mut egui::Ui, cards: &[Card]) {
        if cards.is_empty() {
            ui.label(RichText::new("Kosong di sini.").color(MUTED));
            return;
        }
        let cols = if ui.available_width() > 900.0 { 7 } else if ui.available_width() > 640.0 { 5 } else { 3 };
        let card_w = (ui.available_width() - 14.0 * (cols as f32 - 1.0)) / cols as f32;
        let mut clicked: Option<Action> = None;
        for row in cards.chunks(cols) {
            ui.horizontal(|ui| {
                for card in row {
                    let (rect, resp) = ui.allocate_exact_size(
                        Vec2::new(card_w, card_w + 42.0), Sense::click());
                    let hover = resp.hovered();
                    let cover_rect = Rect::from_min_size(rect.min, Vec2::splat(card_w));
                    self.cover(ui, cover_rect, &card.image, 8.0);
                    if hover {
                        ui.painter().rect_stroke(cover_rect, Rounding::same(8.0),
                            Stroke::new(1.5, Color32::from_rgba_unmultiplied(255, 255, 255, 120)));
                        let fab = Pos2::new(rect.right() - 24.0, rect.top() + card_w - 24.0);
                        ui.painter().circle_filled(fab, 16.0, Color32::WHITE);
                        ui.painter().add(egui::Shape::convex_polygon(
                            vec![
                                Pos2::new(fab.x - 6.0, fab.y - 9.0),
                                Pos2::new(fab.x - 6.0, fab.y + 9.0),
                                Pos2::new(fab.x + 10.0, fab.y),
                            ],
                            Color32::BLACK, Stroke::NONE));
                    }
                    let tw = ((card_w - 4.0) / 6.4) as usize;
                    ui.painter().text(Pos2::new(rect.left() + 1.0, rect.top() + card_w + 6.0),
                        Align2::LEFT_TOP, fit(&card.title, tw.max(8)), FontId::proportional(12.5), TEXT);
                    ui.painter().text(Pos2::new(rect.left() + 1.0, rect.top() + card_w + 23.0),
                        Align2::LEFT_TOP, fit(&card.sub, tw.max(8)), FontId::proportional(11.0), MUTED);
                    if resp.clicked() {
                        clicked = Some(card.action.clone());
                    }
                    ui.add_space(6.0);
                }
            });
            ui.add_space(10.0);
        }
        if let Some(action) = clicked {
            self.open_action(action);
        }
    }

    fn track_rows(&mut self, ui: &mut egui::Ui, tracks: &[Track], context: &str) {
        let mut clicked: Option<Track> = None;
        for (i, t) in tracks.iter().enumerate() {
            let (rect, resp) = ui.allocate_exact_size(
                Vec2::new(ui.available_width(), 54.0), Sense::click());
            let is_now = self.now.as_ref().map(|n| n.id == t.id && !t.id.is_empty()).unwrap_or(false);
            if resp.hovered() {
                ui.painter().rect_filled(rect, Rounding::same(10.0),
                    Color32::from_rgba_unmultiplied(255, 255, 255, 20));
            }
            ui.painter().text(Pos2::new(rect.left() + 16.0, rect.center().y), Align2::CENTER_CENTER,
                if is_now && self.playing { "▶".to_string() } else { format!("{}", i + 1) },
                FontId::proportional(13.0), if is_now { TEAL } else { MUTED });
            let cover_rect = Rect::from_min_size(
                Pos2::new(rect.left() + 34.0, rect.top() + 6.0), Vec2::splat(42.0));
            self.cover(ui, cover_rect, &t.image, 7.0);
            let title_w = ((rect.width() * 0.42) / 8.0) as usize;
            ui.painter().text(Pos2::new(rect.left() + 88.0, rect.top() + 8.0), Align2::LEFT_TOP,
                fit(&t.name, title_w.max(10)), FontId::proportional(14.5),
                if is_now { TEAL } else { TEXT });
            ui.painter().text(Pos2::new(rect.left() + 88.0, rect.top() + 29.0), Align2::LEFT_TOP,
                fit(&t.artists, title_w.max(10)), FontId::proportional(12.5), MUTED);
            if rect.width() > 640.0 {
                ui.painter().text(Pos2::new(rect.left() + rect.width() * 0.58, rect.center().y),
                    Align2::LEFT_CENTER, fit(&t.album, 30), FontId::proportional(12.5), MUTED);
            }
            ui.painter().text(Pos2::new(rect.right() - 34.0, rect.center().y), Align2::RIGHT_CENTER,
                fmt_ms(t.duration_ms), FontId::proportional(12.5), MUTED);
            ui.painter().text(Pos2::new(rect.right() - 12.0, rect.center().y), Align2::CENTER_CENTER,
                "♥", FontId::proportional(13.0),
                if is_now { Color32::from_rgb(240, 110, 140) } else { MUTED });
            if resp.clicked() {
                clicked = Some(t.clone());
            }
        }
        if let Some(t) = clicked {
            if t.uri.contains("://") || t.uri.is_empty() || !std::path::Path::new(&t.uri).exists() {
                self.play_track(t.uri.clone(), context.to_string());
            } else {
                #[cfg(windows)]
                let _ = std::process::Command::new("cmd").args(["/C", "start", "", &t.uri]).spawn();
                #[cfg(not(windows))]
                let _ = std::process::Command::new("xdg-open").arg(&t.uri).spawn();
                self.toast("Dibuka di pemutar bawaan wok");
            }
        }
    }

    fn main_panel(&mut self, ui: &mut egui::Ui) {
        if self.cover_open {
            if let Some(t) = self.now.clone() {
                ui.vertical_centered(|ui| {
                    let size = (ui.available_height() - 90.0).clamp(220.0, 560.0);
                    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
                    self.cover(ui, rect, &t.image, 12.0);
                    if resp.clicked() { self.cover_open = false; }
                    ui.add_space(14.0);
                    ui.label(RichText::new(fit(&t.name, 50)).size(20.0).strong().color(TEXT));
                    ui.label(RichText::new(fit(&t.artists, 60)).size(14.0).color(MUTED));
                });
                return;
            }
            self.cover_open = false;
        }
        if self.lyrics_open {
            self.lyrics_full(ui);
            return;
        }
        // topbar: back/forward pill, search tengah, login kanan
        ui.horizontal(|ui| {
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(72.0, 34.0), Sense::click());
            ui.painter().rect_filled(rect, Rounding::same(999.0),
                Color32::from_rgba_unmultiplied(8, 12, 16, 90));
            ui.painter().rect_stroke(rect, Rounding::same(999.0),
                Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 48)));
            ui.painter().text(Pos2::new(rect.left() + 20.0, rect.center().y),
                Align2::CENTER_CENTER, "‹", FontId::proportional(20.0), TEXT);
            ui.painter().text(Pos2::new(rect.right() - 20.0, rect.center().y),
                Align2::CENTER_CENTER, "›", FontId::proportional(20.0), MUTED);
            if resp.clicked() {
                self.show_home();
            }
            let avail = ui.available_width();
            let search_w = (avail * 0.40).clamp(240.0, 500.0);
            ui.add_space(((avail - search_w - 130.0) / 2.0).max(8.0));
            let frame = Frame::none()
                .fill(Color32::from_rgba_unmultiplied(8, 12, 16, 90))
                .stroke(Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 56)))
                .rounding(Rounding::same(999.0))
                .inner_margin(egui::Margin::symmetric(16.0, 7.0));
            frame.show(ui, |ui| {
                ui.horizontal(|ui| {
                    { let r = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover()).0; draw_nav_icon(ui.painter(), r.center(), 1, MUTED); }
                    let edit = egui::TextEdit::singleline(&mut self.search)
                        .hint_text("Search songs, artists, podcasts or paste a link")
                        .desired_width(search_w - 64.0)
                        .frame(false)
                        .text_color(TEXT);
                    if ui.add(edit).changed() {
                        self.search_at = Some(Instant::now());
                    }
                });
            });
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                let (rect, resp) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::click());
                ui.painter().circle_filled(rect.center(), 16.0,
                    Color32::from_rgba_unmultiplied(255, 255, 255, if resp.hovered() { 52 } else { 34 }));
                ui.painter().circle_stroke(rect.center(), 16.0,
                    Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 60)));
                let initial = if self.logged_in() {
                    self.user_label.chars().nth(14).unwrap_or('O').to_uppercase().to_string()
                } else { "O".to_string() };
                ui.painter().text(rect.center(), Align2::CENTER_CENTER, initial,
                    FontId::proportional(13.0), TEXT);
                let tip = if self.logged_in() { self.user_label.clone() } else { "Login Spotify".to_string() };
                if resp.on_hover_text(tip).clicked() {
                    if self.logged_in() || self.cfg_client.trim().is_empty() {
                        self.settings_open = true;
                    } else {
                        self.do_login();
                    }
                }
            });
        });
        ui.add_space(14.0);

        if let Some(at) = self.search_at {
            if at.elapsed() > Duration::from_millis(450) {
                self.search_at = None;
                let q = self.search.trim().to_string();
                self.show_search(q);
            }
        }

        let view = self.view.clone();
        egui::ScrollArea::vertical().id_salt("main-content").show(ui, |ui| {
            match view {
                View::Home => {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(greeting()).size(22.0).strong().color(TEXT));
                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                            for (label, active) in [("Audiobooks", false), ("Podcasts", false), ("Music", false), ("All", true)] {
                                let btn = egui::Button::new(RichText::new(label).size(12.0).strong()
                                    .color(if active { Color32::BLACK } else { TEXT }))
                                    .fill(if active { Color32::WHITE } else {
                                        Color32::from_rgba_unmultiplied(8, 12, 16, 90)
                                    })
                                    .stroke(Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 50)))
                                    .rounding(Rounding::same(999.0))
                                    .min_size(Vec2::new(0.0, 26.0));
                                if ui.add(btn).clicked() && !active {
                                    self.toast("Filter itu belum ada isinya wok, yang jalan baru Musik");
                                }
                                ui.add_space(6.0);
                            }
                        });
                    });
ui.add_space(12.0);
                    if self.loading {
                        ui.label(RichText::new("Memuat…").color(MUTED));
                    }
                    let sections = self.sections.clone();
                    for (i, (heading, cards)) in sections.iter().enumerate() {
                        if i == 0 {
                            self.quick_chips(ui, cards);
                        } else {
                            ui.add_space(14.0);
                            ui.label(RichText::new(heading).size(16.0).strong().color(TEXT));
                            ui.add_space(10.0);
                            self.card_grid(ui, cards);
                        }
                    }
                }
                View::Library | View::Search => {
                    ui.label(RichText::new(if view == View::Library { "Pustaka Kamu" } else { "Cari" })
                        .size(20.0).strong().color(TEXT));
                    if self.loading {
                        ui.add_space(12.0);
                        ui.label(RichText::new("Memuat…").color(MUTED));
                    }
                    if view == View::Search && !self.search_tracks.is_empty() {
                        ui.add_space(16.0);
                        ui.label(RichText::new("Lagu").size(16.0).strong().color(TEXT));
                        ui.add_space(8.0);
                        let tracks = self.search_tracks.clone();
                        self.track_rows(ui, &tracks, "");
                    }
                    let sections = self.sections.clone();
                    for (heading, cards) in &sections {
                        ui.add_space(20.0);
                        ui.label(RichText::new(heading).size(16.0).strong().color(TEXT));
                        ui.add_space(12.0);
                        self.card_grid(ui, cards);
                    }
                }
                View::Detail | View::Liked | View::Recents | View::Local => {
                    if self.loading {
                        ui.label(RichText::new("Memuat…").color(MUTED));
                    }
                    if let Some(detail) = self.detail.clone() {
                        ui.horizontal(|ui| {
                            let (rect, _) = ui.allocate_exact_size(Vec2::splat(176.0), Sense::hover());
                            self.cover(ui, rect, &detail.image, 16.0);
                            ui.add_space(20.0);
                            ui.vertical(|ui| {
                                ui.add_space(48.0);
                                ui.label(RichText::new(detail.kind.to_uppercase()).size(12.0).strong().color(MUTED));
                                ui.label(RichText::new(fit(&detail.title, 34)).size(40.0).strong().color(TEXT));
                                ui.label(RichText::new(&detail.sub).size(14.0).color(MUTED));
                            });
                        });
                        ui.add_space(16.0);
                        let (rect, resp) = ui.allocate_exact_size(Vec2::splat(56.0), Sense::click());
                        ui.painter().circle_filled(rect.center(), 28.0, Color32::WHITE);
                        ui.painter().add(egui::Shape::convex_polygon(
                            vec![
                                Pos2::new(rect.center().x - 8.0, rect.center().y - 12.0),
                                Pos2::new(rect.center().x - 8.0, rect.center().y + 12.0),
                                Pos2::new(rect.center().x + 14.0, rect.center().y),
                            ],
                            Color32::BLACK, Stroke::NONE));
                        if resp.clicked() {
                            if detail.context_uri.is_empty() {
                                self.toast("Login Spotify dulu wok, ini masih demo");
                            } else {
                                let uri = detail.context_uri.clone();
                                self.player_cmd("PUT", "/v1/me/player/play".into(),
                                    Some(json!({ "context_uri": uri })));
                            }
                        }
                        ui.add_space(10.0);
                        self.track_rows(ui, &detail.tracks, &detail.context_uri);
                    }
                }
            }
        });
    }

    /// Lirik full-area tengah (kayak acuan): baris aktif putih besar,
    /// tetangganya memudar.
    fn lyrics_full(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if pill(ui, "‹ Kembali", false) {
                self.lyrics_open = false;
            }
            ui.add_space(10.0);
            let title = self.now.as_ref().map(|t| format!("{} — {}", t.name, t.artists))
                .unwrap_or("Lirik".into());
            ui.label(RichText::new(fit(&title, 60)).size(15.0).strong().color(TEXT));
            ui.label(RichText::new("· sumber LRCLIB").size(12.0).color(MUTED));
        });
        ui.add_space(18.0);
        if !self.lyric_status.is_empty() {
            ui.vertical_centered(|ui| {
                ui.add_space(80.0);
                ui.label(RichText::new(&self.lyric_status).size(17.0).color(MUTED));
            });
            return;
        }
        let progress = self.progress_now();
        let mut idx: i64 = -1;
        for (i, (at, _)) in self.lyric_lines.iter().enumerate() {
            if progress >= *at { idx = i as i64; }
        }
        let changed = idx != self.last_lyric_idx;
        self.last_lyric_idx = idx;
        egui::ScrollArea::vertical().id_salt("lyrics-full").show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(30.0);
                if !self.lyric_lines.is_empty() {
                    for (i, (_, text)) in self.lyric_lines.iter().enumerate() {
                        let dist = (i as i64 - idx).abs();
                        let (size, color) = match dist {
                            0 => (27.0, Color32::WHITE),
                            1 => (23.0, Color32::from_rgba_unmultiplied(255, 255, 255, 165)),
                            2 => (21.0, Color32::from_rgba_unmultiplied(255, 255, 255, 105)),
                            _ => (20.0, Color32::from_rgba_unmultiplied(255, 255, 255, 62)),
                        };
                        let label = ui.label(RichText::new(if text.is_empty() { "♪" } else { text })
                            .size(size).strong().color(color));
                        if changed && i as i64 == idx {
                            label.scroll_to_me(Some(Align::Center));
                        }
                        ui.add_space(14.0);
                    }
                } else {
                    for line in &self.lyric_plain {
                        ui.label(RichText::new(line).size(21.0).strong()
                            .color(Color32::from_rgba_unmultiplied(255, 255, 255, 190)));
                        ui.add_space(12.0);
                    }
                }
                ui.add_space(60.0);
            });
        });
    }

    fn player_bar(&mut self, ui: &mut egui::Ui) {
        let full = ui.available_rect_before_wrap();
        let third = full.width() / 3.0;
        let left = Rect::from_min_size(full.min, Vec2::new(third, full.height()));
        ui.allocate_ui_at_rect(left, |ui| {
            ui.horizontal_centered(|ui| {
                let (rect, resp) = ui.allocate_exact_size(Vec2::splat(42.0), Sense::click());
                let image = self.now.as_ref().map(|t| t.image.clone()).unwrap_or_default();
                self.cover(ui, rect, &image, 6.0);
                if resp.on_hover_text("Cover besar").clicked() && self.now.is_some() {
                    self.cover_open = !self.cover_open;
                    self.lyrics_open = false;
                }
                ui.add_space(11.0);
                ui.vertical(|ui| {
                    ui.add_space(5.0);
                    let title = self.now.as_ref().map(|t| t.name.clone()).unwrap_or("Belum ada lagu".into());
                    let artist = self.now.as_ref().map(|t| t.artists.clone()).unwrap_or("Siap diputar".into());
                    ui.label(RichText::new(fit(&title, 30)).size(13.0).strong().color(TEXT));
                    ui.label(RichText::new(fit(&artist, 34)).size(11.5).color(MUTED));
                });
                ui.add_space(8.0);
                let (rect, resp) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
                ui.painter().text(rect.center(), Align2::CENTER_CENTER, "♥",
                    FontId::proportional(15.0),
                    if self.liked_now { Color32::from_rgb(240, 110, 140) } else { MUTED });
                if resp.on_hover_text("Suka").clicked() {
                    self.toggle_like();
                }
            });
        });
        let center = Rect::from_min_size(
            Pos2::new(full.left() + third, full.top()), Vec2::new(third, full.height()));
        ui.allocate_ui_at_rect(center, |ui| {
            ui.vertical_centered(|ui| {
                ui.horizontal(|ui| {
                    let total_w = 232.0;
                    ui.add_space(((ui.available_width() - total_w) / 2.0).max(0.0));
                    if icon_toggle(ui, 0, self.shuffle, "Acak") {
                        let state = !self.shuffle;
                        self.player_cmd("PUT", format!("/v1/me/player/shuffle?state={state}"), None);
                    }
                    ui.add_space(12.0);
                    if skip_button(ui, false) {
                        self.player_cmd("POST", "/v1/me/player/previous".into(), None);
                    }
                    ui.add_space(12.0);
                    if play_button(ui, self.playing) {
                        let path = if self.playing { "/v1/me/player/pause" } else { "/v1/me/player/play" };
                        self.player_cmd("PUT", path.into(), None);
                    }
                    ui.add_space(12.0);
                    if skip_button(ui, true) {
                        self.player_cmd("POST", "/v1/me/player/next".into(), None);
                    }
                    ui.add_space(12.0);
                    if icon_toggle(ui, 1, self.repeat != "off", "Ulang") {
                        let state = if self.repeat == "off" { "context" } else { "off" };
                        self.player_cmd("PUT", format!("/v1/me/player/repeat?state={state}"), None);
                    }
                });
                ui.add_space(3.0);
                let dur = self.now.as_ref().map(|t| t.duration_ms).unwrap_or(0);
                let frac = self.seek_drag.unwrap_or_else(|| {
                    if dur > 0 { self.progress_now() as f32 / dur as f32 } else { 0.0 }
                });
                ui.horizontal(|ui| {
                    ui.label(RichText::new(fmt_ms((frac * dur as f32) as u64)).size(11.5).color(MUTED));
                    let bar_w = (ui.available_width() - 92.0).max(80.0);
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(bar_w, 18.0), Sense::click_and_drag());
                    let track = Rect::from_min_max(
                        Pos2::new(rect.left(), rect.center().y - 2.0),
                        Pos2::new(rect.right(), rect.center().y + 2.0));
                    ui.painter().rect_filled(track, Rounding::same(2.0),
                        Color32::from_rgba_unmultiplied(255, 255, 255, 66));
                    let fill = Rect::from_min_max(track.min,
                        Pos2::new(track.left() + track.width() * frac.clamp(0.0, 1.0), track.bottom()));
                    ui.painter().rect_filled(fill, Rounding::same(2.0), Color32::WHITE);
                    ui.painter().circle_filled(Pos2::new(fill.right(), rect.center().y), 6.0, Color32::WHITE);
                    if resp.dragged() || resp.clicked() {
                        if let Some(pos) = resp.interact_pointer_pos() {
                            self.seek_drag = Some(((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0));
                        }
                    }
                    if resp.drag_stopped() || (resp.clicked() && !resp.dragged()) {
                        if let Some(f) = self.seek_drag.take() {
                            if dur > 0 {
                                let ms = (f * dur as f32) as u64;
                                self.progress_ms = ms;
                                self.progress_stamp = Instant::now();
                                self.player_cmd("PUT", format!("/v1/me/player/seek?position_ms={ms}"), None);
                            }
                        }
                    }
                    ui.label(RichText::new(fmt_ms(dur)).size(11.5).color(MUTED));
                });
            });
        });
        let right = Rect::from_min_size(
            Pos2::new(full.left() + third * 2.0, full.top()), Vec2::new(third, full.height()));
        ui.allocate_ui_at_rect(right, |ui| {
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                let vol = egui::Slider::new(&mut self.volume, 0.0..=100.0).show_value(false);
                if ui.add_sized(Vec2::new(92.0, 20.0), vol).drag_stopped() {
                    let v = self.volume as u32;
                    self.player_cmd("PUT", format!("/v1/me/player/volume?volume_percent={v}"), None);
                }
                { let r = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover()).0; draw_volume_icon(ui.painter(), r.center()); }
                ui.add_space(8.0);
                if icon_toggle(ui, 4, self.devices_open, "Perangkat Connect") {
                    self.devices_open = !self.devices_open;
                    self.queue_open = false;
                    if self.devices_open { self.load_devices(); }
                }
                if icon_toggle(ui, 3, self.queue_open, "Antrean") {
                    self.queue_open = !self.queue_open;
                    self.devices_open = false;
                    if self.queue_open { self.load_queue(); }
                }
                if icon_toggle(ui, 2, self.lyrics_open, "Lirik") {
                    self.lyrics_open = !self.lyrics_open;
                    if self.lyrics_open {
                        if let Some(t) = self.now.clone() {
                            self.lyric_track_id.clear();
                            self.load_lyrics(t);
                        }
                    }
                }

            });
        });
    }


    fn side_panels(&mut self, ctx: &egui::Context) {
        if self.devices_open {
            let devices = self.devices.clone();
            let mut transfer: Option<String> = None;
            egui::Window::new("Perangkat Connect")
                .collapsible(false).resizable(false)
                .anchor(Align2::RIGHT_BOTTOM, Vec2::new(-16.0, -84.0))
                .frame(glass(225))
                .show(ctx, |ui| {
                    ui.set_width(280.0);
                    if devices.is_empty() {
                        ui.label(RichText::new("Tidak ada perangkat. Buka Spotify di HP/PC/TV dulu.")
                            .size(13.0).color(MUTED));
                    }
                    for (id, name, kind, active) in &devices {
                        let label = format!("{}{} · {}", if *active { "● " } else { "" }, name, kind);
                        if ui.selectable_label(*active, RichText::new(label).size(13.5)
                            .color(if *active { TEAL } else { TEXT })).clicked() && !id.is_empty() {
                            transfer = Some(id.clone());
                        }
                    }
                });
            if let Some(id) = transfer {
                self.player_cmd("PUT", "/v1/me/player".into(),
                    Some(json!({ "device_ids": [id], "play": true })));
                self.devices_open = false;
            }
        }
        if self.queue_open {
            let queue = self.queue.clone();
            let mut play: Option<String> = None;
            egui::Window::new("Antrean")
                .collapsible(false).resizable(false)
                .anchor(Align2::RIGHT_BOTTOM, Vec2::new(-16.0, -84.0))
                .frame(glass(225))
                .show(ctx, |ui| {
                    ui.set_width(320.0);
                    if queue.is_empty() {
                        ui.label(RichText::new("Antrean kosong / belum ada lagu jalan.")
                            .size(13.0).color(MUTED));
                    }
                    egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                        for t in queue.iter().take(30) {
                            let label = format!("{} — {}", fit(&t.name, 30), fit(&t.artists, 24));
                            if ui.selectable_label(false, RichText::new(label).size(13.0).color(TEXT)).clicked() {
                                play = Some(t.uri.clone());
                            }
                        }
                    });
                });
            if let Some(uri) = play {
                self.play_track(uri, String::new());
                self.queue_open = false;
            }
        }
    }

    fn settings_window(&mut self, ctx: &egui::Context) {
        if !self.settings_open { return; }
        let mut open = true;
        egui::Window::new("Pengaturan Ombak")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(glass(215))
            .show(ctx, |ui| {
                ui.set_width(480.0);
                ui.label(RichText::new(
                    "Login memakai Spotify Web API resmi (OAuth PKCE). Bikin aplikasi gratis di \
                     developer.spotify.com/dashboard, tambahkan Redirect URI persis ini:")
                    .size(13.5).color(MUTED));
                ui.add_space(6.0);
                ui.label(RichText::new(api::REDIRECT_URI).monospace().size(13.0).color(TEAL));
                ui.add_space(6.0);
                ui.label(RichText::new(
                    "Pemutaran berjalan lewat Spotify Connect di perangkatmu (HP/PC/TV yang lagi \
                     buka Spotify) dan perintah play butuh akun Premium. Ombak tidak mengunduh audio.")
                    .size(13.5).color(MUTED));
                ui.add_space(14.0);
                ui.label(RichText::new("Spotify Client ID").size(13.0).strong().color(TEXT));
                ui.add(egui::TextEdit::singleline(&mut self.cfg_client)
                    .hint_text("contoh: 0123456789abcdef0123456789abcdef")
                    .desired_width(f32::INFINITY));
                ui.add_space(12.0);
                ui.label(RichText::new("Discord Application ID (buat Rich Presence)").size(13.0).strong().color(TEXT));
                ui.add(egui::TextEdit::singleline(&mut self.cfg_discord)
                    .hint_text("dari discord.com/developers/applications")
                    .desired_width(f32::INFINITY));
                ui.label(RichText::new(
                    "Upload gambar bernama \"ombak\" di Rich Presence > Art Assets biar ikonnya tampil. \
                     RPC jalan kalau aplikasi Discord di PC lagi kebuka.")
                    .size(12.5).color(MUTED));
                ui.add_space(10.0);
                ui.checkbox(&mut self.cfg_rpc, "Discord Rich Presence (tampilkan lagu yang diputar)");
                ui.add_space(16.0);
                ui.horizontal(|ui| {
                    if pill(ui, "Simpan", true) {
                        self.save_settings();
                        self.toast("Pengaturan kesimpan");
                        self.settings_open = false;
                    }
                    if pill(ui, "Simpan & Login Spotify", false) {
                        self.do_login();
                    }
                    if pill(ui, "Logout", false) {
                        self.client.logout();
                        self.spawn(|client, _tx| { let _ = client.discord_clear(); });
                        self.user_label = "Mode demo — login Spotify buat data asli.".into();
                        self.now = None;
                        self.toast("Logout beres");
                        self.settings_open = false;
                        self.refresh_sidebar();
                        self.show_home();
                    }
                    if pill(ui, "Tutup", false) {
                        self.settings_open = false;
                    }
                });
                ui.add_space(10.0);
                ui.label(RichText::new(VERSION).size(11.0).color(MUTED));
                if !self.update_label.is_empty() {
                    ui.label(RichText::new(&self.update_label).size(12.0).color(TEAL));
                }
                ui.label(RichText::new(
                    "Equalizer & efek audio tidak ada di Ombak: pemutaran berjalan di perangkat                      Spotify Connect, jadi Ombak tidak memegang audionya. EQ di aplikasi lain                      bekerja karena mereka memutar audio sendiri lewat jalur tidak resmi.")
                    .size(12.0).color(MUTED));
            });
        if !open {
            self.settings_open = false;
        }
    }
}

fn toggle_text(ui: &mut egui::Ui, label: &str, on: bool) -> bool {
    let btn = egui::Button::new(RichText::new(label).size(12.5).strong()
        .color(if on { TEAL } else { MUTED }))
        .fill(if on {
            Color32::from_rgba_unmultiplied(53, 196, 181, 55)
        } else {
            Color32::from_rgba_unmultiplied(255, 255, 255, 22)
        })
        .stroke(Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 45)))
        .rounding(Rounding::same(999.0))
        .min_size(Vec2::new(0.0, 30.0));
    ui.add(btn).clicked()
}

fn play_button(ui: &mut egui::Ui, playing: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(38.0), Sense::click());
    let c = rect.center();
    ui.painter().circle_filled(c, 18.0, Color32::WHITE);
    if playing {
        for dx in [-6.0, 2.5] {
            ui.painter().rect_filled(
                Rect::from_min_size(Pos2::new(c.x + dx, c.y - 7.5), Vec2::new(4.0, 15.0)),
                Rounding::same(1.5), Color32::BLACK);
        }
    } else {
        ui.painter().add(egui::Shape::convex_polygon(
            vec![
                Pos2::new(c.x - 5.0, c.y - 8.5),
                Pos2::new(c.x - 5.0, c.y + 8.5),
                Pos2::new(c.x + 9.5, c.y),
            ],
            Color32::BLACK, Stroke::NONE));
    }
    resp.clicked()
}

fn skip_button(ui: &mut egui::Ui, next: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::click());
    let c = rect.center();
    let color = if resp.hovered() { TEXT } else { MUTED };
    let dir = if next { 1.0 } else { -1.0 };
    ui.painter().add(egui::Shape::convex_polygon(
        vec![
            Pos2::new(c.x - 9.0 * dir, c.y - 10.0),
            Pos2::new(c.x - 9.0 * dir, c.y + 10.0),
            Pos2::new(c.x + 7.0 * dir, c.y),
        ],
        color, Stroke::NONE));
    ui.painter().rect_filled(
        Rect::from_min_size(Pos2::new(c.x + 8.0 * dir - 1.5, c.y - 10.0), Vec2::new(3.0, 20.0)),
        Rounding::same(1.0), color);
    resp.clicked()
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.handle_msgs();
        if self.logged_in() && self.last_poll.elapsed() > Duration::from_secs(4) {
            self.poll_player();
        }
        ctx.request_repaint_after(Duration::from_millis(500));

        egui::CentralPanel::default()
            .frame(Frame::none())
            .show(ctx, |ui| {
                let full = ui.max_rect();
                self.paint_background(ui.painter(), full);
                let margin = 10.0;
                let player_h = 64.0;
                let top_h = full.height() - player_h - margin * 3.0;
                let expanded = self.view != View::Home;
                let side_w = if expanded { 204.0 } else { 60.0 };
                let rail_rect = Rect::from_min_size(
                    Pos2::new(full.left() + margin, full.top() + margin),
                    Vec2::new(side_w, top_h));
                let main_rect = Rect::from_min_size(
                    Pos2::new(full.left() + margin * 2.0 + side_w, full.top() + margin),
                    Vec2::new(full.width() - margin * 3.0 - side_w, top_h));
                let player_rect = Rect::from_min_size(
                    Pos2::new(full.left() + margin, full.bottom() - margin - player_h),
                    Vec2::new(full.width() - margin * 2.0, player_h));

                ui.allocate_ui_at_rect(rail_rect, |ui| {
                    glass(150).show(ui, |ui| {
                        ui.set_min_size(Vec2::new(side_w - 24.0, top_h - 24.0));
                        if expanded { self.sidebar(ui); } else { self.rail(ui); }
                    });
                });
                ui.allocate_ui_at_rect(main_rect, |ui| {
                    ui.set_min_size(Vec2::new(main_rect.width(), top_h));
                    self.main_panel(ui);
                });
                ui.allocate_ui_at_rect(player_rect, |ui| {
                    glass(175).show(ui, |ui| {
                        ui.set_min_size(Vec2::new(player_rect.width() - 24.0, player_h - 24.0));
                        self.player_bar(ui);
                    });
                });
            });

        self.settings_window(ctx);
        self.side_panels(ctx);

        if let Some((msg, at)) = &self.toast {
            if at.elapsed() < Duration::from_millis(3600) {
                let msg = msg.clone();
                egui::Area::new(egui::Id::new("toast"))
                    .anchor(Align2::CENTER_BOTTOM, Vec2::new(0.0, -88.0))
                    .show(ctx, |ui| {
                        Frame::none()
                            .fill(Color32::from_rgba_unmultiplied(28, 28, 32, 235))
                            .stroke(Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 70)))
                            .rounding(Rounding::same(10.0))
                            .inner_margin(egui::Margin::symmetric(16.0, 9.0))
                            .show(ui, |ui| {
                                ui.label(RichText::new(msg).size(13.0).color(TEXT));
                            });
                    });
            } else {
                self.toast = None;
            }
        }
    }
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Ombak")
            .with_inner_size([1400.0, 900.0])
            .with_min_inner_size([980.0, 640.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Ombak",
        options,
        Box::new(|cc| {
            let mut visuals = egui::Visuals::dark();
            visuals.override_text_color = Some(TEXT);
            visuals.widgets.inactive.bg_fill = Color32::from_rgba_unmultiplied(255, 255, 255, 28);
            visuals.widgets.hovered.bg_fill = Color32::from_rgba_unmultiplied(255, 255, 255, 44);
            visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(53, 196, 181, 90);
            cc.egui_ctx.set_visuals(visuals);
            Ok(Box::new(App::new(cc)))
        }),
    )
}


fn draw_nav_icon(p: &egui::Painter, c: Pos2, kind: i32, color: Color32) {
    let stroke = Stroke::new(2.0, color);
    match kind {
        0 => {
            // rumah
            p.add(egui::Shape::convex_polygon(
                vec![
                    Pos2::new(c.x - 9.0, c.y - 1.0),
                    Pos2::new(c.x, c.y - 10.0),
                    Pos2::new(c.x + 9.0, c.y - 1.0),
                ],
                color, Stroke::NONE));
            p.rect_filled(
                Rect::from_min_max(Pos2::new(c.x - 6.5, c.y - 1.0), Pos2::new(c.x + 6.5, c.y + 9.0)),
                Rounding::ZERO, color);
        }
        1 => {
            // kaca pembesar
            p.circle_stroke(Pos2::new(c.x - 2.0, c.y - 2.0), 7.0, stroke);
            p.line_segment(
                [Pos2::new(c.x + 3.5, c.y + 3.5), Pos2::new(c.x + 9.0, c.y + 9.0)], stroke);
        }
        _ => {
            // pustaka: tiga bar vertikal
            for dx in [-8.0, -2.5, 3.0] {
                p.rect_filled(
                    Rect::from_min_max(Pos2::new(c.x + dx, c.y - 9.0), Pos2::new(c.x + dx + 3.5, c.y + 9.0)),
                    Rounding::same(1.5), color);
            }
            p.line_segment(
                [Pos2::new(c.x + 8.0, c.y - 8.0), Pos2::new(c.x + 10.5, c.y + 9.0)],
                Stroke::new(3.5, color));
        }
    }
}

fn icon_toggle(ui: &mut egui::Ui, kind: i32, on: bool, tip: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::click());
    let c = rect.center();
    let color = if on { TEAL } else if resp.hovered() { TEXT } else { MUTED };
    let stroke = Stroke::new(1.8, color);
    match kind {
        0 => { // acak: dua panah silang
            ui.painter().line_segment([Pos2::new(c.x - 8.0, c.y - 5.0), Pos2::new(c.x + 5.0, c.y + 5.0)], stroke);
            ui.painter().line_segment([Pos2::new(c.x - 8.0, c.y + 5.0), Pos2::new(c.x + 5.0, c.y - 5.0)], stroke);
            for dy in [-5.0, 5.0] {
                ui.painter().add(egui::Shape::convex_polygon(vec![
                    Pos2::new(c.x + 4.0, c.y + dy - 3.5),
                    Pos2::new(c.x + 4.0, c.y + dy + 3.5),
                    Pos2::new(c.x + 10.0, c.y + dy)], color, Stroke::NONE));
            }
        }
        1 => { // ulang: panah melingkar
            ui.painter().circle_stroke(c, 7.5, stroke);
            ui.painter().add(egui::Shape::convex_polygon(vec![
                Pos2::new(c.x + 4.0, c.y - 11.0),
                Pos2::new(c.x + 11.0, c.y - 6.0),
                Pos2::new(c.x + 3.0, c.y - 3.5)], color, Stroke::NONE));
        }
        3 => { // antrean: daftar
            for dy in [-7.0, 0.0, 7.0] {
                ui.painter().circle_filled(Pos2::new(c.x - 8.0, c.y + dy), 1.6, color);
                ui.painter().line_segment([Pos2::new(c.x - 3.0, c.y + dy), Pos2::new(c.x + 9.0, c.y + dy)], stroke);
            }
        }
        4 => { // perangkat: speaker/layar
            ui.painter().rect_stroke(
                Rect::from_min_max(Pos2::new(c.x - 9.0, c.y - 7.0), Pos2::new(c.x + 9.0, c.y + 5.0)),
                Rounding::same(2.0), stroke);
            ui.painter().line_segment([Pos2::new(c.x - 4.0, c.y + 9.0), Pos2::new(c.x + 4.0, c.y + 9.0)], stroke);
        }
        _ => { // lirik: mic
            ui.painter().rect_stroke(
                Rect::from_min_max(Pos2::new(c.x - 3.5, c.y - 10.0), Pos2::new(c.x + 3.5, c.y + 2.0)),
                Rounding::same(3.5), stroke);
            ui.painter().line_segment([Pos2::new(c.x, c.y + 2.0), Pos2::new(c.x, c.y + 8.0)], stroke);
            ui.painter().line_segment([Pos2::new(c.x - 5.0, c.y + 8.0), Pos2::new(c.x + 5.0, c.y + 8.0)], stroke);
        }
    }
    if on {
        ui.painter().circle_filled(Pos2::new(c.x, rect.bottom() - 2.0), 1.8, TEAL);
    }
    resp.on_hover_text(tip).clicked()
}

fn draw_volume_icon(p: &egui::Painter, c: Pos2) {
    p.add(egui::Shape::convex_polygon(vec![
        Pos2::new(c.x - 8.0, c.y - 3.0), Pos2::new(c.x - 4.0, c.y - 3.0),
        Pos2::new(c.x + 1.0, c.y - 8.0), Pos2::new(c.x + 1.0, c.y + 8.0),
        Pos2::new(c.x - 4.0, c.y + 3.0), Pos2::new(c.x - 8.0, c.y + 3.0)], MUTED, Stroke::NONE));
    p.line_segment([Pos2::new(c.x + 4.5, c.y - 4.0), Pos2::new(c.x + 7.0, c.y)], Stroke::new(1.6, MUTED));
    p.line_segment([Pos2::new(c.x + 7.0, c.y), Pos2::new(c.x + 4.5, c.y + 4.0)], Stroke::new(1.6, MUTED));
}
