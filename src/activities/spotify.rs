//! Spotify's shuffle and repeat, the heart (liked songs) and the queue. The desktop app answers
//! Windows' media-session commands for shuffle and repeat with "ok" and does nothing, and Windows
//! has nothing for the other two, so all of these go through Spotify's Web API instead.
//!
//! The queue can only be read, added to and skipped through: Spotify's API has no call to
//! remove or move an item in it.
//!
//! The user connects once: the first press of either button opens Spotify's login in the
//! browser (PKCE, so the app holds no secret), and the refresh token is kept encrypted for their
//! Windows account (DPAPI). After that the buttons just work. Premium is Spotify's rule for
//! these calls. Everything here blocks (the login waits for the browser): run it on its own
//! thread, with [`run`].

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::media::MediaSnapshot;
use super::music;
use crate::platform::http::request;
use crate::platform::log::log;

/// The client ID of Pebbly's Spotify app (developer.spotify.com/dashboard). It isn't a secret: PKCE
/// needs no client secret, so this may sit in the code. Spotify lets only its owner and five people
/// they add use it, so anyone can put their own in the settings; `PEBBLY_SPOTIFY_CLIENT_ID`
/// overrides both. The app's redirect URI there must be exactly `http://127.0.0.1:20035/callback`.
const CLIENT_ID: &str = "6814067747154022a12fc5d49f080b5b";
const PORT: u16 = 20035;
const SCOPE: &str = "user-read-playback-state user-modify-playback-state user-read-currently-playing user-library-read user-library-modify";
/// What the heart needs. A login from before the heart lacks it: pressing it asks again, once.
const LIBRARY_SCOPE: &str = "user-library-read user-library-modify";
/// What reading the queue needs (adding and skipping need only the playback scopes).
const QUEUE_SCOPE: &str = "user-read-playback-state user-read-currently-playing";
/// How long the login waits for the user in the browser.
const CONNECT_WAIT: Duration = Duration::from_secs(180);

/// How an account Spotify won't serve (HTTP 403) reads in the log; `refused` looks for it.
const REFUSED: &str = "Spotify refuses this account";
/// The same on the card, with what to do about it.
pub const REFUSED_HELP: &str = "Spotify refused this account. It needs Premium, and perhaps your own ID: Settings, Media, Spotify.";

fn client_id() -> String {
    client_id_of(&crate::settings::current())
}

/// The client ID in use with these settings: the environment's, the user's own, else Pebbly's.
pub fn client_id_of(s: &crate::settings::Settings) -> String {
    pick_id(std::env::var("PEBBLY_SPOTIFY_CLIENT_ID").ok().as_deref(), &s.spotify_client_id)
}

fn pick_id(env: Option<&str>, own: &str) -> String {
    [env.unwrap_or_default(), own, CLIENT_ID].into_iter().map(str::trim).find(|id| !id.is_empty()).unwrap_or_default().to_string()
}

/// Drops the login and what it showed: a login belongs to the client ID it was made with.
pub fn forget_login() {
    if let Ok(mut t) = TOKEN.lock() {
        *t = None;
    }
    let _ = std::fs::remove_file(token_path());
    if let Ok(mut p) = PLAYER.lock() {
        *p = None;
    }
    clear_search();
    edit_queue(|q| *q = Queue::default());
    log("spotify: another client ID, the login is forgotten");
}

fn refused(error: &str) -> bool {
    error.starts_with(REFUSED)
}

pub fn redirect() -> String {
    format!("http://127.0.0.1:{PORT}/callback")
}

/// Whether a media session's app is the Spotify desktop app.
pub fn is_spotify(app_id: &str) -> bool {
    app_id.to_ascii_lowercase().contains("spotify")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Repeat {
    Off,
    All,
    One,
}

impl Repeat {
    fn api(self) -> &'static str {
        match self {
            Repeat::Off => "off",
            Repeat::All => "context",
            Repeat::One => "track",
        }
    }

    fn from_api(s: &str) -> Repeat {
        match s {
            "context" => Repeat::All,
            "track" => Repeat::One,
            _ => Repeat::Off,
        }
    }

    /// The button's cycle: off, the list, the track, off.
    fn next(self) -> Repeat {
        match self {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        }
    }
}

/// What Spotify's player is set to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Player {
    pub shuffle: bool,
    pub repeat: Repeat,
    /// The device's volume in percent, as Spotify's own slider shows it; `None` when the device
    /// can't change it.
    pub volume: Option<u8>,
}

/// A track (or podcast episode) as Spotify names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Track {
    pub uri: String,
    pub name: String,
    pub artist: String,
}

/// The song a card shows, as Windows names it (the media session has no Spotify id).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Song {
    pub title: String,
    pub artist: String,
}

impl Song {
    pub fn of(m: &MediaSnapshot) -> Song {
        Song { title: m.title.clone(), artist: m.artist.clone() }
    }

    fn key(&self) -> String {
        music::key(&self.title, &self.artist)
    }

    /// Whether the Web API's track is this one. The API lists every artist, the card may name
    /// only the first; a card with no artist goes by its title.
    fn is(&self, track: &Track) -> bool {
        let tidy = |s: &str| s.trim().to_lowercase();
        let (card, api) = (tidy(&self.artist), tidy(&track.artist));
        let first = api.split(", ").next().unwrap_or_default();
        let same_artist = card.is_empty() || card.strip_prefix(first).is_some_and(|rest| !rest.starts_with(char::is_alphanumeric));
        tidy(&self.title) == tidy(&track.name) && same_artist
    }
}

/// The queue page's list: what plays next, whether it's being read, and a problem to show.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Queue {
    pub items: Vec<Track>,
    pub loading: bool,
    pub note: Option<QueueNote>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueueNote {
    /// Spotify didn't answer; the log says why.
    Failed,
    /// Spotify won't serve this account (no Premium, or not on the app's list).
    Refused,
    /// "Add link" found no Spotify song link on the clipboard.
    NoLink,
}

/// The queue page's search: what was asked, the songs found, whether it's looking, and whether
/// Spotify failed to answer or refused the account.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Search {
    pub query: String,
    pub items: Vec<Track>,
    pub loading: bool,
    pub failed: bool,
    pub refused: bool,
}

/// The last state seen or set, for the card's two buttons (the media session doesn't tell).
static PLAYER: Mutex<Option<Player>> = Mutex::new(None);
/// What Pebbly learned of the user's Spotify, kept across restarts in spotify-state.json: each
/// song's heart (by title and artist) and the last volume, shown while Spotify is idle and its
/// Web API knows nothing. Files up to 0.7.1 kept hearts by title alone, under "liked": which
/// song those meant can't be told, so they are left behind and Spotify is asked again.
#[derive(Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Remembered {
    // ponytail: grows by one entry per song seen; prune when the file gets big.
    hearts: std::collections::HashMap<String, bool>,
    volume: Option<u8>,
}

impl Remembered {
    fn heart(&self, song: &Song) -> Option<bool> {
        self.hearts.get(&song.key()).copied()
    }

    fn set_heart(&mut self, song: &Song, on: bool) {
        self.hearts.insert(song.key(), on);
    }
}

static REMEMBERED: Mutex<Option<Remembered>> = Mutex::new(None);

fn state_path() -> PathBuf {
    token_path().with_file_name("spotify-state.json")
}

/// Reads or changes what's remembered (loaded the first time); a change is written at once.
fn remembered<R>(change: bool, f: impl FnOnce(&mut Remembered) -> R) -> Option<R> {
    let mut slot = REMEMBERED.lock().ok()?;
    let r = slot.get_or_insert_with(|| std::fs::read(state_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default());
    let out = f(r);
    if change {
        let _ = std::fs::write(state_path(), serde_json::to_vec(r).unwrap_or_default());
    }
    Some(out)
}

/// The last volume Spotify reported or the slider set (percent).
pub fn last_volume() -> Option<u8> {
    remembered(false, |r| r.volume).flatten()
}

fn remember_volume(percent: u8) {
    if last_volume() != Some(percent) {
        remembered(true, |r| r.volume = Some(percent));
    }
}
static QUEUE: Mutex<Queue> = Mutex::new(Queue { items: Vec::new(), loading: false, note: None });
static SEARCH: Mutex<Search> = Mutex::new(Search { query: String::new(), items: Vec::new(), loading: false, failed: false, refused: false });
/// The access token, when it runs out, and the scopes it was given.
static TOKEN: Mutex<Option<(String, Instant, String)>> = Mutex::new(None);
/// Held while refreshing: Spotify may replace the refresh token, and a second refresh with the old
/// one would be rejected as if the login were gone.
static REFRESHING: Mutex<()> = Mutex::new(());
static CONNECTING: AtomicBool = AtomicBool::new(false);

pub fn player() -> Option<Player> {
    PLAYER.lock().ok().and_then(|p| *p)
}

/// Whether `song` is in the user's liked songs; `None` when not known.
pub fn liked(song: &Song) -> Option<bool> {
    remembered(false, |r| r.heart(song)).flatten()
}

fn set_liked(song: &Song, on: bool) {
    if liked(song) != Some(on) {
        remembered(true, |r| r.set_heart(song, on));
    }
}

pub fn queue() -> Queue {
    QUEUE.lock().map(|q| q.clone()).unwrap_or_default()
}

fn edit_queue(f: impl FnOnce(&mut Queue)) {
    if let Ok(mut q) = QUEUE.lock() {
        f(&mut q);
    }
    crate::platform::windows::post_media();
}

/// Says on the queue page that the clipboard held no Spotify link.
pub fn note_no_link() {
    edit_queue(|q| q.note = Some(QueueNote::NoLink));
}

/// Runs `job` on its own thread, logs how it went and wakes the UI.
pub fn run(job: impl FnOnce() -> Result<(), String> + Send + 'static) {
    std::thread::spawn(move || {
        if let Err(e) = job() {
            log(&format!("spotify: {e}"));
        }
        crate::platform::windows::post_media();
    });
}

/// The heart. `song` is the card's: the heart turns at once and turns back if Spotify says no.
pub fn toggle_like(song: Song) -> Result<(), String> {
    let shown = liked(&song);
    if let Some(on) = shown {
        set_liked(&song, !on);
        crate::platform::windows::post_media();
    }
    let done = (|| {
        let token = access_token(true, LIBRARY_SCOPE)?;
        let (_, track) = active_player(&token)?.ok_or("Spotify has nothing playing")?;
        let track = track.ok_or("Spotify's player has no track")?;
        let saved = is_saved(&token, &track.uri)?;
        call(if saved { "DELETE" } else { "PUT" }, &token, &format!("/v1/me/library?uris={}", pct(&track.uri)))?;
        set_liked(&song, !saved);
        Ok(())
    })();
    if done.is_err() {
        if let Some(on) = shown {
            set_liked(&song, on);
        }
    }
    done
}

/// Reads what plays next, for the queue page.
pub fn load_queue() -> Result<(), String> {
    edit_queue(|q| {
        q.loading = true;
        q.note = None;
    });
    let got = (|| {
        let token = access_token(true, QUEUE_SCOPE)?;
        let (status, body) = get(&token, "/v1/me/player/queue")?;
        match status {
            200 => parse_queue(&body).ok_or_else(|| "queue unreadable".to_string()),
            s => Err(api_error(s, &body)),
        }
    })();
    edit_queue(|q| {
        q.loading = false;
        match &got {
            Ok(items) => q.items = items.clone(),
            Err(e) => q.note = Some(if refused(e) { QueueNote::Refused } else { QueueNote::Failed }),
        }
    });
    got.map(|_| ())
}

/// Plays the queue's item `index` now: Spotify can't jump in the queue, so this skips to it (the
/// items before it go, as they do when you pick one in Spotify's own queue).
pub fn play_queued(index: usize) -> Result<(), String> {
    let token = access_token(true, "")?;
    edit_queue(|q| {
        q.items.drain(..(index + 1).min(q.items.len()));
    });
    for i in 0..=index {
        if i > 0 {
            // ponytail: fixed pause so Spotify takes each skip; ~6 s at the queue's 20 items.
            std::thread::sleep(Duration::from_millis(300));
        }
        call("POST", &token, "/v1/me/player/next")?;
    }
    load_queue()
}

/// Puts a track or episode (`spotify:track:…`) at the end of the user's queue.
pub fn add_to_queue(uri: String) -> Result<(), String> {
    let token = access_token(true, "")?;
    call("POST", &token, &format!("/v1/me/player/queue?uri={}", pct(&uri)))?;
    load_queue()
}

pub fn search_results() -> Search {
    SEARCH.lock().map(|s| s.clone()).unwrap_or_default()
}

/// Forgets the last search, for a fresh search box.
pub fn clear_search() {
    if let Ok(mut s) = SEARCH.lock() {
        *s = Search::default();
    }
}

/// Searches Spotify's songs for `query`. An answer to an older query than the last is dropped.
pub fn search(query: String) -> Result<(), String> {
    let edit = |f: &dyn Fn(&mut Search)| {
        if let Ok(mut s) = SEARCH.lock() {
            f(&mut s);
        }
        crate::platform::windows::post_media();
    };
    edit(&|s| *s = Search { query: query.clone(), loading: true, ..Search::default() });
    let got = (|| {
        let token = access_token(true, "")?;
        // Apps in Spotify's development mode get 10 results at most.
        let (status, body) = get(&token, &format!("/v1/search?type=track&limit=10&q={}", pct(&query)))?;
        match status {
            200 => parse_search(&body).ok_or_else(|| "search unreadable".to_string()),
            s => Err(api_error(s, &body)),
        }
    })();
    edit(&|s| {
        if s.query == query {
            s.loading = false;
            match &got {
                Ok(items) => s.items = items.clone(),
                Err(e) => {
                    s.failed = true;
                    s.refused = refused(e);
                }
            }
        }
    });
    got.map(|_| ())
}

/// The Spotify URI in a copied song link (Spotify's Share → Copy link) or URI; `None` otherwise.
pub fn uri_from_link(text: &str) -> Option<String> {
    let text = text.trim();
    let (kind, id) = if let Some(rest) = text.strip_prefix("spotify:") {
        rest.split_once(':')?
    } else {
        let path = text.split_once("open.spotify.com/")?.1;
        let mut parts = path.split(['/', '?', '#']).filter(|p| !p.is_empty() && !p.starts_with("intl-"));
        (parts.next()?, parts.next()?)
    };
    let ok = matches!(kind, "track" | "episode") && !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric());
    ok.then(|| format!("spotify:{kind}:{id}"))
}

/// The shuffle button.
pub fn toggle_shuffle() -> Result<(), String> {
    let token = access_token(true, "")?;
    let now = target(&token)?;
    let want = !now.player.shuffle;
    put(&token, &format!("/v1/me/player/shuffle?state={want}"), &now.device)?;
    set_player(Player { shuffle: want, ..now.player });
    Ok(())
}

/// The repeat button.
pub fn cycle_repeat() -> Result<(), String> {
    let token = access_token(true, "")?;
    let now = target(&token)?;
    let want = now.player.repeat.next();
    put(&token, &format!("/v1/me/player/repeat?state={}", want.api()), &now.device)?;
    set_player(Player { repeat: want, ..now.player });
    Ok(())
}

/// The volume the slider wants next, while one is on its way to Spotify.
static VOLUME_WANT: Mutex<Option<u8>> = Mutex::new(None);
static VOLUME_SENDING: AtomicBool = AtomicBool::new(false);

/// The volume slider, called as it moves: shows `percent` at once and tells Spotify. One request
/// is out at a time; values that come in meanwhile replace each other and only the last is sent.
pub fn change_volume(percent: u8) {
    let percent = percent.min(100);
    if let Ok(mut slot) = PLAYER.lock() {
        if let Some(p) = slot.as_mut() {
            p.volume = Some(percent);
        }
    }
    remember_volume(percent);
    if let Ok(mut want) = VOLUME_WANT.lock() {
        *want = Some(percent);
    }
    if VOLUME_SENDING.swap(true, Ordering::AcqRel) {
        return;
    }
    run(|| {
        let connect = || {
            let token = access_token(true, "")?;
            let device = target(&token)?.device;
            Ok((token, device))
        };
        send_wanted(&VOLUME_WANT, &VOLUME_SENDING, connect, |(token, device), p| put(token, &format!("/v1/me/player/volume?volume_percent={p}"), device))
    });
}

/// Connects, then sends what's in `want` until nothing is left. `sending` is the caller's, already
/// set: it's cleared on every way out, or the slider would never send again.
fn send_wanted<T>(want: &Mutex<Option<u8>>, sending: &AtomicBool, connect: impl FnOnce() -> Result<T, String>, send: impl Fn(&T, u8) -> Result<(), String>) -> Result<(), String> {
    let done = connect().and_then(|to| loop {
        match want.lock().ok().and_then(|mut w| w.take()) {
            Some(p) => send(&to, p)?,
            None => {
                sending.store(false, Ordering::Release);
                // A value that came in just now, with no one left to send it.
                let waiting = want.lock().is_ok_and(|w| w.is_some());
                if !waiting || sending.swap(true, Ordering::AcqRel) {
                    return Ok(());
                }
            }
        }
    });
    if done.is_err() {
        sending.store(false, Ordering::Release);
    }
    done
}

/// Reads the player's state and the heart for the card showing `song`, if the user has connected
/// already (never opens the browser) and Spotify has a player going.
pub fn sync(song: Song) -> Result<(), String> {
    if load_refresh().is_none() {
        return Ok(());
    }
    let token = access_token(false, "")?;
    // Windows names a new song a moment before the Web API does: wait for the API to name the
    // card's song, so the heart isn't the previous one's. After that, trust what it says.
    for attempt in 0..5 {
        let Some((now, track)) = active_player(&token)? else { return Ok(()) };
        set_player(now);
        let Some(t) = track else { return Ok(()) };
        if !song.is(&t) && attempt < 4 {
            std::thread::sleep(Duration::from_millis(600));
            continue;
        }
        // A login from before the heart can't read it: the heart shows empty until it's pressed.
        if granted(LIBRARY_SCOPE) {
            set_liked(&song, is_saved(&token, &t.uri)?);
        }
        break;
    }
    Ok(())
}

fn is_saved(token: &str, uri: &str) -> Result<bool, String> {
    let (status, body) = get(token, &format!("/v1/me/library/contains?uris={}", pct(uri)))?;
    if status != 200 {
        return Err(api_error(status, &body));
    }
    let v: serde_json::Value = serde_json::from_slice(&body).map_err(|e| format!("library answer unreadable: {e}"))?;
    v[0].as_bool().ok_or_else(|| "library answer unreadable".into())
}

/// Where a command goes: the state to start from, and the device to name when none is active.
struct Target {
    player: Player,
    device: Option<String>,
}

fn set_player(p: Player) {
    if let Some(v) = p.volume {
        remember_volume(v);
    }
    if let Ok(mut slot) = PLAYER.lock() {
        *slot = Some(p);
    }
}

fn get(token: &str, path: &str) -> Result<(u32, Vec<u8>), String> {
    request("GET", &format!("https://api.spotify.com{path}"), &[("Authorization", &format!("Bearer {token}"))], &[])
}

/// The state of Spotify's active player; `None` when nothing is active (Spotify forgets its
/// device after a while paused).
fn active_player(token: &str) -> Result<Option<(Player, Option<Track>)>, String> {
    let (status, body) = get(token, "/v1/me/player")?;
    match status {
        200 => {
            let v: serde_json::Value = serde_json::from_slice(&body).map_err(|e| format!("player state unreadable: {e}"))?;
            // What Spotify won't allow right now (a track played without a list can't shuffle).
            let off: Vec<&str> = v["actions"]["disallows"].as_object().map(|o| o.iter().filter(|(_, b)| b.as_bool() == Some(true)).map(|(k, _)| k.as_str()).collect()).unwrap_or_default();
            if !off.is_empty() {
                log(&format!("spotify: Spotify disallows right now: {}", off.join(", ")));
            }
            let player = parse_player(&body).ok_or("player state unreadable")?;
            Ok(Some((player, parse_track(&v["item"]))))
        }
        204 => Ok(None),
        s => Err(api_error(s, &body)),
    }
}

/// The player to act on: the active one, or, with none, the desktop app's own device (named in
/// the command, which Spotify takes for an inactive device too).
fn target(token: &str) -> Result<Target, String> {
    if let Some((player, _)) = active_player(token)? {
        return Ok(Target { player, device: None });
    }
    let (status, body) = get(token, "/v1/me/player/devices")?;
    if status != 200 {
        return Err(api_error(status, &body));
    }
    let v: serde_json::Value = serde_json::from_slice(&body).map_err(|e| format!("devices unreadable: {e}"))?;
    let devices = v["devices"].as_array().map(Vec::as_slice).unwrap_or_default();
    let pick = devices.iter().find(|d| d["is_active"].as_bool() == Some(true)).or_else(|| devices.iter().find(|d| d["type"].as_str() == Some("Computer"))).or_else(|| devices.first());
    let device = pick.ok_or("Spotify shows no device: open the Spotify app and play something once")?;
    log(&format!("spotify: no active player, using {} ({})", device["name"].as_str().unwrap_or("?"), device["type"].as_str().unwrap_or("?")));
    let id = device["id"].as_str().ok_or("that Spotify device has no id (it can't be controlled)")?.to_string();
    Ok(Target { player: player().unwrap_or(Player { shuffle: false, repeat: Repeat::Off, volume: None }), device: Some(id) })
}

fn put(token: &str, path: &str, device: &Option<String>) -> Result<(), String> {
    let path = match device {
        Some(id) => format!("{path}&device_id={}", pct(id)),
        None => path.to_string(),
    };
    let (status, body) = request("PUT", &format!("https://api.spotify.com{path}"), &[("Authorization", &format!("Bearer {token}")), ("Content-Length", "0")], &[])?;
    match status {
        200 | 202 | 204 => Ok(()),
        s => Err(api_error(s, &body)),
    }
}

/// A command with no body (save, remove, skip, add to queue).
fn call(method: &str, token: &str, path: &str) -> Result<(), String> {
    let (status, body) = request(method, &format!("https://api.spotify.com{path}"), &[("Authorization", &format!("Bearer {token}")), ("Content-Length", "0")], &[])?;
    match status {
        200..=204 => Ok(()),
        s => Err(api_error(s, &body)),
    }
}

fn api_error(status: u32, body: &[u8]) -> String {
    let v: serde_json::Value = serde_json::from_slice(body).unwrap_or_default();
    let said = v["error"]["message"].as_str().unwrap_or_default();
    let reason = v["error"]["reason"].as_str().unwrap_or_default();
    match status {
        403 => format!("{REFUSED} (HTTP 403 {reason}: {said}). Premium is needed, and this account on the app's allow-list"),
        404 => format!("Spotify has no device to run it on (HTTP 404 {reason}: {said}). Play something in the Spotify app"),
        s => format!("HTTP {s} {reason} {said}"),
    }
}

fn parse_player(body: &[u8]) -> Option<Player> {
    let v: serde_json::Value = serde_json::from_slice(body).ok()?;
    let device = &v["device"];
    let volume = device["volume_percent"].as_u64().filter(|_| device["supports_volume"].as_bool() != Some(false)).map(|p| p.min(100) as u8);
    Some(Player { shuffle: v["shuffle_state"].as_bool()?, repeat: Repeat::from_api(v["repeat_state"].as_str().unwrap_or("off")), volume })
}

/// A track or episode object; the artist of an episode is its show.
fn parse_track(item: &serde_json::Value) -> Option<Track> {
    let artists: Vec<&str> = item["artists"].as_array().map(|a| a.iter().filter_map(|x| x["name"].as_str()).collect()).unwrap_or_default();
    let artist = if artists.is_empty() { item["show"]["name"].as_str().unwrap_or_default().to_string() } else { artists.join(", ") };
    Some(Track { uri: item["uri"].as_str()?.to_string(), name: item["name"].as_str()?.to_string(), artist })
}

fn parse_queue(body: &[u8]) -> Option<Vec<Track>> {
    let v: serde_json::Value = serde_json::from_slice(body).ok()?;
    Some(v["queue"].as_array()?.iter().filter_map(parse_track).collect())
}

fn parse_search(body: &[u8]) -> Option<Vec<Track>> {
    let v: serde_json::Value = serde_json::from_slice(body).ok()?;
    Some(v["tracks"]["items"].as_array()?.iter().filter_map(parse_track).collect())
}

// ---- Login ----

/// Whether every scope in `need` (space-separated) is in `scope`.
fn has_scopes(scope: &str, need: &str) -> bool {
    need.split_whitespace().all(|n| scope.split_whitespace().any(|s| s == n))
}

/// Whether the current access token was given `need`.
fn granted(need: &str) -> bool {
    TOKEN.lock().ok().and_then(|t| t.clone()).is_some_and(|(_, _, scope)| has_scopes(&scope, need))
}

/// A valid access token with the scopes in `need`: the cached one, a refreshed one, or (with
/// `connect`) one from a fresh login in the browser. A login that predates a scope is asked again;
/// one that can't be refreshed right now (offline, Spotify down) is kept for the next try.
fn access_token(connect: bool, need: &str) -> Result<String, String> {
    let refreshing = REFRESHING.lock();
    if let Some((token, until, scope)) = TOKEN.lock().ok().and_then(|t| t.clone()) {
        if Instant::now() < until && has_scopes(&scope, need) {
            return Ok(token);
        }
    }
    if let Some(refresh) = load_refresh() {
        let body = form(&[("grant_type", "refresh_token"), ("refresh_token", &refresh), ("client_id", &client_id())]);
        match token_call(&body) {
            Ok((access, new_refresh, life, scope)) => {
                remember(&access, new_refresh, life, &scope);
                if has_scopes(&scope, need) {
                    return Ok(access);
                }
                log(&format!("spotify: the login predates \"{need}\", asking again"));
            }
            Err(TokenError::Rejected(e)) => {
                // Revoked or expired for good: forget it, and ask again if we may.
                log(&format!("spotify: the login is no longer valid ({e})"));
                let _ = std::fs::remove_file(token_path());
            }
            Err(TokenError::Failed(e)) => return Err(format!("refresh failed, keeping the login ({e})")),
        }
    }
    // Not while the browser login waits for the user.
    drop(refreshing);
    if !connect {
        return Err("not connected".into());
    }
    connect_in_browser()
}

fn remember(access: &str, refresh: Option<String>, life_s: u64, scope: &str) {
    if let Ok(mut slot) = TOKEN.lock() {
        *slot = Some((access.to_string(), Instant::now() + Duration::from_secs(life_s.saturating_sub(60)), scope.to_string()));
    }
    if let Some(r) = refresh {
        save_refresh(&r);
    }
}

/// The access token, a new refresh token if Spotify sent one, the seconds it lasts, its scopes.
type Tokens = (String, Option<String>, u64, String);

/// Why Spotify gave no token.
#[derive(Debug, PartialEq, Eq)]
enum TokenError {
    /// The refresh token (or login code) is expired, revoked or not valid: trying again won't help.
    Rejected(String),
    /// Anything else: offline, Spotify busy or down. The login may still be good.
    Failed(String),
}

impl From<TokenError> for String {
    fn from(e: TokenError) -> String {
        match e {
            TokenError::Rejected(e) | TokenError::Failed(e) => e,
        }
    }
}

fn token_call(body: &str) -> Result<Tokens, TokenError> {
    let (status, resp) = request("POST", "https://accounts.spotify.com/api/token", &[("Content-Type", "application/x-www-form-urlencoded")], body.as_bytes()).map_err(TokenError::Failed)?;
    parse_tokens(status, &resp)
}

fn parse_tokens(status: u32, body: &[u8]) -> Result<Tokens, TokenError> {
    let v: serde_json::Value = serde_json::from_slice(body).map_err(|e| TokenError::Failed(format!("HTTP {status}, token reply unreadable: {e}")))?;
    if status != 200 {
        let why = format!("HTTP {status} {}", v["error_description"].as_str().or(v["error"].as_str()).unwrap_or(""));
        // Spotify's one answer for a login that's gone; it says to keep the login on all others.
        return Err(if status == 400 && v["error"].as_str() == Some("invalid_grant") { TokenError::Rejected(why) } else { TokenError::Failed(why) });
    }
    let access = v["access_token"].as_str().ok_or_else(|| TokenError::Failed("no access token in the reply".into()))?.to_string();
    Ok((access, v["refresh_token"].as_str().map(String::from), v["expires_in"].as_u64().unwrap_or(3600), v["scope"].as_str().unwrap_or_default().to_string()))
}

/// The browser login: Spotify's page, then back to a one-shot listener on this machine.
fn connect_in_browser() -> Result<String, String> {
    let id = client_id();
    if id.is_empty() {
        return Err("no Spotify client ID (see CLIENT_ID in src/activities/spotify.rs)".into());
    }
    if CONNECTING.swap(true, Ordering::AcqRel) {
        return Err("already waiting for the browser login".into());
    }
    let done = login(&id);
    CONNECTING.store(false, Ordering::Release);
    done
}

/// The page the browser lands on after Spotify's login: a card saying how it went (the login's
/// error, if any). Its script takes the one-time code out of the address bar.
fn callback_page(error: Option<&str>) -> String {
    const CROSS: &str = "M8 8l8 8M16 8l-8 8";
    let (mark, colour, title, text) = match error {
        None => ("M7 12.5l3.2 3.2L17 9", "#1ED760", "Connected to Spotify", "Pebbly can now like songs and change your queue. You can close this tab."),
        Some(e) if refused(e) => (CROSS, "#F15E5E", "Spotify refused this account", "A Spotify app like Pebbly's works only for its owner and up to five people they add, and the owner needs Premium. To use your own, open Pebbly's settings, then Media, and fill in Your own Spotify ID."),
        Some(_) => (CROSS, "#F15E5E", "Couldn't connect to Spotify", "Close this tab and try again from Pebbly."),
    };
    format!(
        r##"<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>Pebbly · Spotify</title>
<style>
:root{{color-scheme:dark;--bg:#151413;--card:#201E1C;--line:#2E2B28;--text:#F5F2EE;--dim:#A39E98}}
@media (prefers-color-scheme:light){{:root{{color-scheme:light;--bg:#F4F2EF;--card:#FFF;--line:#E6E2DD;--text:#1C1A18;--dim:#6E6A65}}}}
*{{box-sizing:border-box;margin:0}}
body{{min-height:100vh;display:grid;place-items:center;padding:24px;background:var(--bg);color:var(--text);font:15px/1.5 "Segoe UI Variable Text","Segoe UI",system-ui,sans-serif}}
main{{width:min(400px,100%);padding:40px 32px 32px;text-align:center;background:var(--card);border:1px solid var(--line);border-radius:28px;box-shadow:0 24px 60px rgb(0 0 0/.25)}}
svg{{width:64px;height:64px;margin-bottom:20px}}
h1{{font:600 22px/1.3 "Segoe UI Variable Display","Segoe UI",system-ui,sans-serif;margin-bottom:8px}}
p{{color:var(--dim)}}
small{{display:block;margin-top:28px;color:var(--dim);font-size:12px;letter-spacing:.04em}}
</style>
<main>
<svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="12" cy="12" r="12" fill="{colour}"/><path d="{mark}" fill="none" stroke="#000" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/></svg>
<h1>{title}</h1>
<p>{text}</p>
<small>PEBBLY</small>
</main>
<script>history.replaceState(null,"","/")</script>
</html>"##
    )
}

fn login(id: &str) -> Result<String, String> {
    let verifier = b64url(&random(64)?);
    let challenge = b64url(&sha256(verifier.as_bytes())?);
    let state = b64url(&random(16)?);
    // Listening before the browser opens, so a quick approval can't beat us to it.
    let listener = TcpListener::bind(("127.0.0.1", PORT)).map_err(|e| format!("port {PORT} is taken: {e}"))?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    open_browser(&authorize_url(id, &challenge, &state));
    log("spotify: waiting for the browser login");
    let deadline = Instant::now() + CONNECT_WAIT;
    loop {
        // Another ID in the settings meanwhile: this login is no use, and the next needs the port.
        if client_id() != id {
            return Err("the client ID changed during the login".into());
        }
        match listener.accept() {
            Ok((mut stream, _)) => {
                let _ = stream.set_nonblocking(false);
                let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let head = String::from_utf8_lossy(&buf[..n]).into_owned();
                if !head.starts_with("GET /callback") {
                    // The browser's favicon and the like.
                    let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                    continue;
                }
                let got = code_from_request(&head, &state).and_then(|code| finish_login(id, &code, &verifier));
                let html = callback_page(got.as_ref().err().map(String::as_str));
                let _ = stream.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{html}", html.len()).as_bytes());
                return got;
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                if Instant::now() > deadline {
                    return Err("the browser login timed out".into());
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(e) => return Err(format!("login listener: {e}")),
        }
    }
}

/// Trades the login's code for the tokens and keeps them, unless Spotify won't serve the account:
/// it lets anyone log in and refuses only the calls after it.
fn finish_login(id: &str, code: &str, verifier: &str) -> Result<String, String> {
    let body = form(&[("grant_type", "authorization_code"), ("code", code), ("redirect_uri", &redirect()), ("client_id", id), ("code_verifier", verifier)]);
    let (access, refresh, life, scope) = token_call(&body)?;
    if let Ok((403, body)) = get(&access, "/v1/me/player") {
        return Err(api_error(403, &body));
    }
    remember(&access, refresh, life, &scope);
    log("spotify: connected");
    Ok(access)
}

fn authorize_url(client_id: &str, challenge: &str, state: &str) -> String {
    format!(
        "https://accounts.spotify.com/authorize?{}",
        form(&[
            ("client_id", client_id),
            ("response_type", "code"),
            ("redirect_uri", &redirect()),
            ("code_challenge_method", "S256"),
            ("code_challenge", challenge),
            ("state", state),
            ("scope", SCOPE),
        ])
    )
}

/// The `code` in the browser's request to our listener, if its `state` is ours.
fn code_from_request(head: &str, state: &str) -> Result<String, String> {
    let line = head.lines().next().unwrap_or("");
    let query = line.split_whitespace().nth(1).and_then(|target| target.split_once('?')).map_or("", |(_, q)| q);
    let get = |key: &str| query.split('&').filter_map(|kv| kv.split_once('=')).find(|(k, _)| *k == key).map(|(_, v)| unpct(v));
    if let Some(error) = get("error") {
        return Err(format!("Spotify said: {error}"));
    }
    if get("state").as_deref() != Some(state) {
        return Err("the login's state didn't match".into());
    }
    get("code").filter(|c| !c.is_empty()).ok_or_else(|| "no code in the login's reply".into())
}

pub(crate) fn open_browser(url: &str) {
    unsafe {
        windows::Win32::UI::Shell::ShellExecuteW(None, windows::core::w!("open"), &windows::core::HSTRING::from(url), None, None, windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL);
    }
}

// ---- Small encoders ----

/// `key=value&…`, percent-encoded.
pub(crate) fn form(pairs: &[(&str, &str)]) -> String {
    pairs.iter().map(|(k, v)| format!("{}={}", pct(k), pct(v))).collect::<Vec<_>>().join("&")
}

pub(crate) fn pct(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn unpct(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        match (b[i], b.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok())) {
            (b'%', Some(v)) => {
                out.push(v);
                i += 3;
            }
            (b'+', _) => {
                out.push(b' ');
                i += 1;
            }
            (c, _) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Base64 without padding, URL-safe alphabet (RFC 4648 §5): what PKCE wants.
fn b64url(bytes: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().enumerate().fold(0u32, |n, (i, b)| n | (*b as u32) << (16 - 8 * i));
        for i in 0..=chunk.len() {
            out.push(A[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

// ---- Windows' crypto: random bytes, SHA-256, and DPAPI for the refresh token ----

fn random(n: usize) -> Result<Vec<u8>, String> {
    use windows::Win32::Security::Cryptography::{BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG};
    let mut buf = vec![0u8; n];
    unsafe { BCryptGenRandom(None, &mut buf, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }.ok().map_err(|e| format!("random: {e:?}"))?;
    Ok(buf)
}

fn sha256(data: &[u8]) -> Result<[u8; 32], String> {
    use windows::Win32::Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE};
    let mut out = [0u8; 32];
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut out) }.ok().map_err(|e| format!("sha256: {e:?}"))?;
    Ok(out)
}

fn token_path() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("Pebbly").join("spotify.bin")
}

fn save_refresh(refresh: &str) {
    match protect(refresh.as_bytes()) {
        Some(sealed) => {
            let path = token_path();
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if let Err(e) = std::fs::write(&path, sealed) {
                log(&format!("spotify: could not keep the login: {e}"));
            }
        }
        None => log("spotify: could not encrypt the login, not kept"),
    }
}

fn load_refresh() -> Option<String> {
    let sealed = std::fs::read(token_path()).ok()?;
    String::from_utf8(unprotect(&sealed)?).ok()
}

/// Whether a login is kept.
pub fn signed_in() -> bool {
    token_path().exists()
}

/// Signs out: deletes the login and what was learned of the user's Spotify, here and on disk.
pub fn sign_out() {
    for path in [token_path(), state_path()] {
        if let Err(e) = std::fs::remove_file(&path) {
            if e.kind() != std::io::ErrorKind::NotFound {
                log(&format!("spotify: could not delete {}: {e}", path.display()));
            }
        }
    }
    if let Ok(mut t) = TOKEN.lock() {
        *t = None;
    }
    if let Ok(mut p) = PLAYER.lock() {
        *p = None;
    }
    if let Ok(mut r) = REMEMBERED.lock() {
        *r = None;
    }
    if let Ok(mut q) = QUEUE.lock() {
        *q = Queue::default();
    }
    clear_search();
    log("spotify: signed out");
}

/// Encrypts for this Windows account (DPAPI): the file is useless on another account or machine.
pub(crate) fn protect(data: &[u8]) -> Option<Vec<u8>> {
    use windows::Win32::Security::Cryptography::{CryptProtectData, CRYPT_INTEGER_BLOB};
    let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
    let mut out = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptProtectData(&input, windows::core::w!("Pebbly Spotify"), None, None, None, 0, &mut out).ok()?;
        Some(take_blob(out))
    }
}

pub(crate) fn unprotect(data: &[u8]) -> Option<Vec<u8>> {
    use windows::Win32::Security::Cryptography::{CryptUnprotectData, CRYPT_INTEGER_BLOB};
    let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
    let mut out = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptUnprotectData(&input, None, None, None, None, 0, &mut out).ok()?;
        Some(take_blob(out))
    }
}

/// Copies a DPAPI output blob and frees it.
unsafe fn take_blob(blob: windows::Win32::Security::Cryptography::CRYPT_INTEGER_BLOB) -> Vec<u8> {
    let bytes = std::slice::from_raw_parts(blob.pbData, blob.cbData as usize).to_vec();
    let _ = windows::Win32::Foundation::LocalFree(Some(windows::Win32::Foundation::HLOCAL(blob.pbData as *mut _)));
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_challenge_matches_the_rfc_example() {
        // RFC 7636, appendix B.
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(b64url(&sha256(verifier.as_bytes()).unwrap()), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }

    #[test]
    fn the_environments_id_comes_first_then_the_users_own() {
        assert_eq!(pick_id(Some("env"), "own"), "env");
        assert_eq!(pick_id(Some("  "), "own"), "own");
        assert_eq!(pick_id(None, "own"), "own");
        assert_eq!(pick_id(None, ""), CLIENT_ID);
    }

    #[test]
    fn base64url_has_no_padding() {
        assert_eq!(b64url(b""), "");
        assert_eq!(b64url(b"f"), "Zg");
        assert_eq!(b64url(b"fo"), "Zm8");
        assert_eq!(b64url(b"foo"), "Zm9v");
        assert_eq!(b64url(&[0xfb, 0xff]), "-_8");
    }

    #[test]
    fn a_verifier_is_long_enough_and_url_safe() {
        let v = b64url(&random(64).unwrap());
        assert!((43..=128).contains(&v.len()), "{}", v.len());
        assert!(v.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'));
        assert_ne!(v, b64url(&random(64).unwrap()));
    }

    #[test]
    fn the_token_survives_dpapi_and_is_not_plain_in_the_file() {
        let sealed = protect(b"refresh-token-123").unwrap();
        assert!(!String::from_utf8_lossy(&sealed).contains("refresh-token-123"));
        assert_eq!(unprotect(&sealed).unwrap(), b"refresh-token-123");
    }

    #[test]
    fn the_login_url_asks_for_pkce_and_the_scopes() {
        let url = authorize_url("abc", "chal", "st");
        assert!(url.starts_with("https://accounts.spotify.com/authorize?client_id=abc&response_type=code"));
        assert!(url.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A20035%2Fcallback"));
        assert!(url.contains("code_challenge_method=S256&code_challenge=chal&state=st"));
        assert!(url.contains("scope=user-read-playback-state%20user-modify-playback-state%20user-read-currently-playing%20user-library-read%20user-library-modify"));
        assert!(has_scopes(SCOPE, LIBRARY_SCOPE) && has_scopes(SCOPE, QUEUE_SCOPE), "the login asks for what the calls need");
    }

    #[test]
    fn an_old_login_lacks_the_hearts_scopes() {
        let old = "user-modify-playback-state user-read-playback-state";
        assert!(has_scopes(old, ""));
        assert!(has_scopes(old, "user-read-playback-state"));
        assert!(!has_scopes(old, LIBRARY_SCOPE));
        assert!(!has_scopes("", LIBRARY_SCOPE), "a reply without scopes");
    }

    #[test]
    fn only_a_rejected_login_is_given_up() {
        let gone = parse_tokens(400, br#"{"error":"invalid_grant","error_description":"Refresh token revoked"}"#);
        assert_eq!(gone, Err(TokenError::Rejected("HTTP 400 Refresh token revoked".into())));
        let kept: [(u32, &[u8]); 7] = [
            (400, br#"{"error":"invalid_request"}"#),
            (400, br#"{"error":"invalid_client","error_description":"Invalid client"}"#),
            (429, br#"{"error":"too_many_requests"}"#),
            (500, br#"{"error":"server_error"}"#),
            (503, b"<html>Service Unavailable</html>"),
            (200, b"<html>hotel wifi login</html>"),
            (200, b"{}"),
        ];
        for (status, body) in kept {
            assert!(matches!(parse_tokens(status, body), Err(TokenError::Failed(_))), "HTTP {status} {}", String::from_utf8_lossy(body));
        }
        let ok = parse_tokens(200, br#"{"access_token":"a","refresh_token":"r","expires_in":60,"scope":"s"}"#);
        assert_eq!(ok, Ok(("a".into(), Some("r".into()), 60, "s".into())));
    }

    #[test]
    fn the_volume_sends_again_after_a_failure() {
        let (want, sending) = (Mutex::new(Some(30)), AtomicBool::new(true));
        let sent = Mutex::new(Vec::new());
        let send = |_: &(), p: u8| {
            sent.lock().unwrap().push(p);
            if p == 40 { Err("no device".to_string()) } else { Ok(()) }
        };
        assert!(send_wanted(&want, &sending, || Err::<(), _>("offline".into()), send).is_err());
        assert!(!sending.swap(true, Ordering::AcqRel), "the login or device lookup failed: the next change may send");
        *want.lock().unwrap() = Some(40);
        assert!(send_wanted(&want, &sending, || Ok(()), send).is_err());
        assert!(!sending.swap(true, Ordering::AcqRel), "the send failed: the next change may send");
        *want.lock().unwrap() = Some(50);
        assert_eq!(send_wanted(&want, &sending, || Ok(()), send), Ok(()));
        assert!(!sending.load(Ordering::Acquire));
        assert_eq!(*sent.lock().unwrap(), [40, 50]);
    }

    #[test]
    fn copied_links_become_uris() {
        assert_eq!(uri_from_link("https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC?si=abc123").as_deref(), Some("spotify:track:4uLU6hMCjMI75M1A2tKUQC"));
        assert_eq!(uri_from_link("  https://open.spotify.com/intl-tr/track/4uLU6hMCjMI75M1A2tKUQC\r\n").as_deref(), Some("spotify:track:4uLU6hMCjMI75M1A2tKUQC"));
        assert_eq!(uri_from_link("https://open.spotify.com/episode/512ojhOuo1ktJprKbVcKyQ").as_deref(), Some("spotify:episode:512ojhOuo1ktJprKbVcKyQ"));
        assert_eq!(uri_from_link("spotify:track:4uLU6hMCjMI75M1A2tKUQC").as_deref(), Some("spotify:track:4uLU6hMCjMI75M1A2tKUQC"));
        assert_eq!(uri_from_link("https://open.spotify.com/album/1DFixLWuPkv3KT3TnV35m3"), None, "an album can't be queued");
        assert_eq!(uri_from_link("https://open.spotify.com/track/"), None);
        assert_eq!(uri_from_link("spotify:track:bad&id=1"), None);
        assert_eq!(uri_from_link("hello"), None);
    }

    #[test]
    fn the_queue_reads_tracks_and_episodes() {
        let body = br#"{"currently_playing":{"uri":"spotify:track:now","name":"Now","artists":[]},"queue":[
            {"uri":"spotify:track:a","name":"Song A","artists":[{"name":"X"},{"name":"Y"}]},
            {"uri":"spotify:episode:b","name":"Episode B","show":{"name":"The Show"}},
            {"name":"no uri"}
        ]}"#;
        let q = parse_queue(body).unwrap();
        assert_eq!(q, vec![
            Track { uri: "spotify:track:a".into(), name: "Song A".into(), artist: "X, Y".into() },
            Track { uri: "spotify:episode:b".into(), name: "Episode B".into(), artist: "The Show".into() },
        ]);
        assert!(parse_queue(b"{}").is_none());
    }

    fn song(title: &str, artist: &str) -> Song {
        Song { title: title.into(), artist: artist.into() }
    }

    #[test]
    fn a_card_is_its_track_whatever_the_case_and_spaces() {
        let track = Track { uri: "spotify:track:a".into(), name: "Midnight City".into(), artist: "M83, Guest".into() };
        assert!(song(" midnight city ", "m83 ").is(&track), "the first artist alone");
        assert!(song("Midnight City", "M83, Guest").is(&track));
        assert!(song("Midnight City", "").is(&track), "no artist on the card");
        assert!(!song("Midnight Train", "M83").is(&track));
        assert!(!song("Midnight City", "Someone").is(&track), "another song of that name");
        assert!(!song("Midnight City", "M83000").is(&track));
        let comma = Track { artist: "Tyler, The Creator".into(), ..track };
        assert!(song("Midnight City", "Tyler, The Creator").is(&comma));
    }

    #[test]
    fn songs_of_one_name_keep_their_own_hearts() {
        let (adele, lionel) = (song("Hello", "Adele"), song("Hello", "Lionel Richie"));
        let mut r = Remembered::default();
        r.set_heart(&adele, true);
        assert_eq!(r.heart(&lionel), None, "not the other's");
        r.set_heart(&lionel, false);
        let r: Remembered = serde_json::from_slice(&serde_json::to_vec(&r).unwrap()).unwrap();
        assert_eq!((r.heart(&adele), r.heart(&lionel)), (Some(true), Some(false)), "after a restart too");
    }

    #[test]
    fn a_file_with_hearts_by_title_keeps_only_its_volume() {
        let r: Remembered = serde_json::from_slice(br#"{"liked":{"Hello":true},"volume":64}"#).unwrap();
        assert_eq!(r.volume, Some(64));
        assert_eq!(r.heart(&song("Hello", "Adele")), None);
    }

    #[test]
    fn the_callback_page_says_how_it_went() {
        let ok = callback_page(None);
        assert!(ok.starts_with("<!doctype html>") && ok.contains("<h1>Connected to Spotify</h1>") && ok.contains("#1ED760"));
        assert!(callback_page(Some("HTTP 400")).contains("<h1>Couldn't connect to Spotify</h1>"));
        let no = callback_page(Some(&api_error(403, b"the user may not be registered")));
        assert!(no.contains("<h1>Spotify refused this account</h1>") && no.contains("Your own Spotify ID"));
        assert!(!refused(&api_error(500, b"")));
        assert!(ok.contains("history.replaceState"), "the one-time code leaves the address bar");
    }

    #[test]
    fn search_answers_read_their_tracks() {
        let body = br#"{"tracks":{"items":[{"uri":"spotify:track:c","name":"Song C","artists":[{"name":"Z"}]}],"total":1}}"#;
        assert_eq!(parse_search(body), Some(vec![Track { uri: "spotify:track:c".into(), name: "Song C".into(), artist: "Z".into() }]));
        assert_eq!(parse_search(br#"{"tracks":{"items":[]}}"#), Some(vec![]));
        assert!(parse_search(b"{}").is_none());
    }

    #[test]
    fn the_callback_gives_its_code_only_for_our_state() {
        let ok = "GET /callback?code=AQD%2Fxyz&state=st HTTP/1.1\r\nHost: 127.0.0.1:20035\r\n\r\n";
        assert_eq!(code_from_request(ok, "st"), Ok("AQD/xyz".into()));
        assert!(code_from_request(ok, "other").is_err(), "someone else's login");
        assert!(code_from_request("GET /callback?error=access_denied&state=st HTTP/1.1\r\n\r\n", "st").unwrap_err().contains("access_denied"));
        assert!(code_from_request("GET /callback?state=st HTTP/1.1\r\n\r\n", "st").is_err());
    }

    #[test]
    fn the_player_state_and_the_repeat_cycle() {
        let p = parse_player(br#"{"shuffle_state":true,"repeat_state":"track","is_playing":true}"#).unwrap();
        assert_eq!(p, Player { shuffle: true, repeat: Repeat::One, volume: None });
        let with = br#"{"shuffle_state":false,"repeat_state":"off","device":{"volume_percent":64,"supports_volume":true}}"#;
        assert_eq!(parse_player(with).unwrap().volume, Some(64));
        let fixed = br#"{"shuffle_state":false,"repeat_state":"off","device":{"volume_percent":100,"supports_volume":false}}"#;
        assert_eq!(parse_player(fixed).unwrap().volume, None);
        assert_eq!(parse_player(br#"{"shuffle_state":false,"repeat_state":"context"}"#).unwrap().repeat, Repeat::All);
        assert_eq!(Repeat::Off.next(), Repeat::All);
        assert_eq!(Repeat::All.next(), Repeat::One);
        assert_eq!(Repeat::One.next(), Repeat::Off);
        assert_eq!(Repeat::from_api(Repeat::One.api()), Repeat::One);
        assert!(parse_player(b"{}").is_none());
    }

    #[test]
    fn only_the_desktop_app_is_spotify() {
        assert!(is_spotify("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"));
        assert!(is_spotify("Spotify.exe"));
        assert!(!is_spotify("Chrome"));
    }
}
