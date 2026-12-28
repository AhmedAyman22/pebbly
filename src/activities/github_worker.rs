//! Asks GitHub for the review requests and the builds, once a minute, and signs the user in.
//!
//! The sign-in is GitHub's device flow: Pebbly shows a short code, the user types it on GitHub's
//! own page. It needs no client secret, so it works in an app everyone can read. Pebbly is a
//! GitHub App with read access to pull requests and Actions only, and only in the repositories
//! the user picks. The login is kept encrypted for their Windows account (github.bin); the
//! settings window writes it on signing in, and only the worker renews it.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::github::{iso, new_reviews, parse_repos, parse_reviews, parse_runs, wanted, Alert, Builds, GithubState};
use super::spotify::{form, open_browser, pct, protect, unprotect};
use crate::platform::http::request;
use crate::platform::log::{log, log_path};
use crate::settings;

/// Pebbly's GitHub App (github.com/settings/apps), with "Enable Device Flow" ticked. The ID isn't
/// a secret; `PEBBLY_GITHUB_CLIENT_ID` overrides it. Empty: nobody can sign in, and the settings
/// say so.
const CLIENT_ID: &str = "Iv23liKuFjiYpGnmXn9R";
/// Its name in links: where the user picks the repositories.
const APP_SLUG: &str = "pebbly-alerts";

const API: &str = "https://api.github.com";
const WEB: &str = "https://github.com";
const EVERY: Duration = Duration::from_secs(60);
/// GitHub said "too many requests": leave it alone this long.
const BACK_OFF: Duration = Duration::from_secs(600);
/// How often the login and the switches are looked at (no request).
const LOOK: Duration = Duration::from_secs(3);
const REPOS_EVERY: Duration = Duration::from_secs(300);
/// Builds are followed in the repositories pushed to last: one request each a minute, of the
/// 5000 an hour GitHub allows.
const REPOS_MAX: usize = 10;

pub type GithubMailbox = Arc<Mutex<Vec<Alert>>>;

pub fn client_id() -> String {
    std::env::var("PEBBLY_GITHUB_CLIENT_ID").ok().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| CLIENT_ID.to_string())
}

/// GitHub's page to pick the repositories Pebbly may see.
pub fn open_repositories() {
    open_browser(&format!("{WEB}/apps/{APP_SLUG}/installations/new"));
}

/// The login, as kept (GitLab's too). A token without `refresh` doesn't run out.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Login {
    pub access: String,
    pub refresh: Option<String>,
    /// Unix seconds.
    pub until: i64,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Fail {
    /// The host doesn't take the login any more.
    SignedOut,
    Busy,
    Other(String),
}

impl From<String> for Fail {
    fn from(e: String) -> Fail {
        Fail::Other(e)
    }
}

pub(super) fn unix_now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

fn login_path() -> PathBuf {
    log_path().with_file_name("github.bin")
}

fn state_path() -> PathBuf {
    log_path().with_file_name("github.json")
}

pub(super) fn load(path: &Path) -> Option<Login> {
    serde_json::from_slice(&unprotect(&std::fs::read(path).ok()?)?).ok()
}

pub(super) fn save(path: &Path, l: &Login) -> Result<(), String> {
    let sealed = serde_json::to_vec(l).ok().and_then(|b| protect(&b)).ok_or("couldn't encrypt the login")?;
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, sealed).and_then(|_| std::fs::rename(&tmp, path)).map_err(|e| format!("couldn't keep the login: {e}"))
}

pub fn signed_in() -> bool {
    login_path().exists()
}

/// What the worker last found (the settings window's row).
pub fn state() -> GithubState {
    std::fs::read(state_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn keep(state: &GithubState) {
    let _ = std::fs::write(state_path(), serde_json::to_vec(state).unwrap_or_default());
}

/// Forgets the login on this PC.
pub fn sign_out() {
    cancel_sign_in();
    let _ = std::fs::remove_file(login_path());
    let _ = std::fs::remove_file(state_path());
}

// ---- Signing in (the settings window) ----

/// The sign-in under way; a newer one, or a cancel, ends the one before.
static SIGN_IN: AtomicU64 = AtomicU64::new(0);

pub fn cancel_sign_in() {
    SIGN_IN.fetch_add(1, Ordering::AcqRel);
}

/// GitHub's page to type the code on.
pub fn open_code_page() {
    open_browser(&format!("{WEB}/login/device"));
}

/// Signs in, waiting for the user (blocking: off the UI thread). `code` gets the code to type on
/// GitHub's page. `Ok(false)`: cancelled.
pub fn sign_in(code: impl Fn(String)) -> Result<bool, String> {
    let mine = SIGN_IN.fetch_add(1, Ordering::AcqRel) + 1;
    let got = device_flow(&auth(WEB), &client_id(), code, || SIGN_IN.load(Ordering::Acquire) == mine)?;
    let Some(login) = got else { return Ok(false) };
    // Another account's review requests say nothing about this one's.
    let _ = std::fs::remove_file(state_path());
    save(&login_path(), &login)?;
    log("github: signed in");
    Ok(true)
}

/// Where a host's device flow is asked, and what for.
pub(super) struct Auth {
    pub host: &'static str,
    pub code_url: String,
    pub token_url: String,
    /// Empty: what the app was registered with.
    pub scope: &'static str,
    /// The error that says a refresh token is no longer good.
    pub refused: &'static str,
}

fn auth(web: &str) -> Auth {
    Auth { host: "GitHub", code_url: format!("{web}/login/device/code"), token_url: format!("{web}/login/oauth/access_token"), scope: "", refused: "bad_refresh_token" }
}

pub(super) fn device_flow(at: &Auth, id: &str, show: impl Fn(String), go_on: impl Fn() -> bool) -> Result<Option<Login>, String> {
    let mut ask = vec![("client_id", id)];
    if !at.scope.is_empty() {
        ask.push(("scope", at.scope));
    }
    let v = post(&at.code_url, &ask)?;
    let (Some(device), Some(user)) = (v["device_code"].as_str(), v["user_code"].as_str()) else {
        return Err(format!("{} gave no code: {}", at.host, said(&v)));
    };
    let mut every = v["interval"].as_u64().unwrap_or(5);
    let until = Instant::now() + Duration::from_secs(v["expires_in"].as_u64().unwrap_or(900));
    show(user.to_string());
    loop {
        let next = Instant::now() + Duration::from_secs(every);
        while Instant::now() < next {
            if !go_on() {
                return Ok(None);
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        if Instant::now() > until {
            return Err("The code ran out".into());
        }
        let asked = post(&at.token_url, &[("client_id", id), ("device_code", device), ("grant_type", "urn:ietf:params:oauth:grant-type:device_code")]);
        // The network gone for a moment doesn't end the sign-in; the code's time does.
        let Ok(v) = asked else { continue };
        if let Some(login) = parse_login(&v, unix_now()) {
            return Ok(go_on().then_some(login));
        }
        match v["error"].as_str() {
            Some("authorization_pending") => {}
            Some("slow_down") => every = v["interval"].as_u64().unwrap_or(every + 5),
            Some("expired_token") => return Err("The code ran out".into()),
            Some("access_denied") => return Err(format!("Cancelled on {}", at.host)),
            _ => return Err(format!("{} said no: {}", at.host, said(&v))),
        }
    }
}

pub(super) fn said(v: &Value) -> &str {
    v["error_description"].as_str().or(v["error"].as_str()).or(v["message"].as_str()).unwrap_or("no reason given")
}

/// A form to a host's login pages; they answer refusals with JSON too.
pub(super) fn post(url: &str, pairs: &[(&str, &str)]) -> Result<Value, String> {
    let (status, body) = request("POST", url, &[("Accept", "application/json"), ("Content-Type", "application/x-www-form-urlencoded")], form(pairs).as_bytes())?;
    serde_json::from_slice(&body).map_err(|_| format!("HTTP {status}"))
}

fn parse_login(v: &Value, now: i64) -> Option<Login> {
    Some(Login {
        access: v["access_token"].as_str()?.to_string(),
        refresh: v["refresh_token"].as_str().map(String::from),
        until: v["expires_in"].as_i64().map_or(i64::MAX, |s| now + s),
    })
}

/// A new login for one that ran out. No answer isn't a no: the login is kept.
pub(super) fn renew(at: &Auth, id: &str, old: &Login) -> Result<Login, Fail> {
    let refresh = old.refresh.as_deref().ok_or(Fail::SignedOut)?;
    let v = post(&at.token_url, &[("client_id", id), ("grant_type", "refresh_token"), ("refresh_token", refresh)])?;
    match (parse_login(&v, unix_now()), v["error"].as_str()) {
        (Some(login), _) => Ok(login),
        (None, Some(e)) if e == at.refused => Err(Fail::SignedOut),
        (None, _) => Err(Fail::Other(format!("renewing the login: {}", said(&v)))),
    }
}

// ---- Asking (Pebbly) ----

struct Client {
    api: String,
    token: String,
}

impl Client {
    fn get(&self, path: &str) -> Result<Value, Fail> {
        let bearer = format!("Bearer {}", self.token);
        let headers = [("Authorization", bearer.as_str()), ("Accept", "application/vnd.github+json"), ("X-GitHub-Api-Version", "2022-11-28")];
        let (status, body) = request("GET", &format!("{}{path}", self.api), &headers, &[])?;
        let v: Value = serde_json::from_slice(&body).unwrap_or_default();
        match status {
            200 => Ok(v),
            401 => Err(Fail::SignedOut),
            429 => Err(Fail::Busy),
            403 if said(&v).contains("rate limit") => Err(Fail::Busy),
            s => Err(Fail::Other(format!("HTTP {s} for {}: {}", path.split('?').next().unwrap_or(path), said(&v)))),
        }
    }
}

/// What the worker carries from one look to the next.
#[derive(Default)]
struct Watch {
    builds: Builds,
    /// The repositories to follow, the last pushed first, and when they were asked for.
    repos: Vec<String>,
    repos_at: Option<Instant>,
}

impl Watch {
    /// Every repository the user let Pebbly see.
    fn find_repos(&mut self, c: &Client, state: &mut GithubState) -> Result<(), Fail> {
        let mut all: Vec<(String, String)> = Vec::new();
        let mut count = 0;
        let installs = c.get("/user/installations?per_page=100")?;
        for id in installs["installations"].as_array().into_iter().flatten().filter_map(|i| i["id"].as_u64()) {
            for page in 1.. {
                let v = c.get(&format!("/user/installations/{id}/repositories?per_page=100&page={page}"))?;
                let listed = v["repositories"].as_array().map_or(0, Vec::len);
                all.extend(parse_repos(&v).unwrap_or_default());
                count += listed;
                if listed < 100 {
                    break;
                }
            }
        }
        all.sort_by(|a, b| b.1.cmp(&a.1));
        self.repos = all.into_iter().take(REPOS_MAX).map(|(name, _)| name).collect();
        self.repos_at = Some(Instant::now());
        state.repos = Some(count);
        Ok(())
    }

    /// One round of questions. `state` and the watch move on with each answer, so a round cut
    /// short loses nothing: what it didn't get to is still news in the next.
    fn ask(&mut self, c: &Client, state: &mut GithubState, reviews: bool, builds: bool, out: &mut Vec<Alert>) -> Result<(), Fail> {
        if state.login.is_empty() {
            state.login = c.get("/user")?["login"].as_str().ok_or_else(|| "GitHub didn't say who this is".to_string())?.to_string();
        }
        // None picked yet: looked for each time, so the first pick shows up soon.
        if self.repos.is_empty() || self.repos_at.is_none_or(|at| at.elapsed() >= REPOS_EVERY) {
            self.find_repos(c, state)?;
        }
        if reviews {
            let q = pct("is:pr is:open draft:false archived:false user-review-requested:@me");
            let open = parse_reviews(&c.get(&format!("/search/issues?per_page=100&q={q}"))?).ok_or_else(|| "reviews unreadable".to_string())?;
            let (alerts, told) = new_reviews(open, &state.reviews);
            state.reviews = told;
            out.extend(alerts);
        }
        if builds {
            for repo in &self.repos {
                match c.get(&format!("/repos/{repo}/actions/runs?per_page=30&actor={}", pct(&state.login))) {
                    Ok(v) => out.extend(self.builds.news(repo, &parse_runs(&v).unwrap_or_default())),
                    // Gone, or with Actions off: the others still count.
                    Err(Fail::Other(e)) => log(&format!("github: {e}")),
                    Err(e) => return Err(e),
                }
            }
        }
        Ok(())
    }
}

/// The thread that asks while Pebbly and the alerts are on and the user has signed in; with
/// either missing, it connects nowhere.
pub fn start(mailbox: GithubMailbox, post_news: impl Fn() + Send + 'static) {
    let spawned = std::thread::Builder::new().name("github".into()).spawn(move || {
        let mut watch = Watch::default();
        let mut login: Option<Login> = None;
        let mut next = Instant::now();
        let mut trouble = String::new();
        loop {
            std::thread::sleep(LOOK);
            let s = settings::current();
            let reviews = s.github_reviews;
            let builds = s.github_builds;
            let on = s.enabled && s.github_on && (reviews || builds);
            let kept = if on { load(&login_path()) } else { None };
            // Signed in, out, or as someone else: start over, at once.
            if kept != login {
                watch = Watch::default();
                login = kept;
                next = Instant::now();
            }
            // While they're off, builds go by untold.
            if login.is_none() || !builds || watch.builds.since.is_empty() {
                watch.builds.since = iso(unix_now());
            }
            let Some(now) = login.clone().filter(|_| Instant::now() >= next) else { continue };
            next = Instant::now() + EVERY;
            let (mut state, mut alerts) = (state(), Vec::new());
            let before = state.clone();
            let mut ask = |l: Login| {
                login = Some(l.clone());
                watch.ask(&Client { api: API.into(), token: l.access }, &mut state, reviews, builds, &mut alerts)
            };
            let mut asked = fresh(&now, false).and_then(&mut ask);
            // Refused before its time (this PC's clock is off): renewed once before giving up.
            if asked == Err(Fail::SignedOut) && now.refresh.is_some() {
                asked = fresh(&now, true).and_then(&mut ask);
            }
            // Signed out meanwhile: this answer is nobody's.
            if load(&login_path()) != login {
                continue;
            }
            if state != before {
                keep(&state);
            }
            let why = match asked {
                Ok(()) => String::new(),
                Err(Fail::SignedOut) => {
                    sign_out();
                    "GitHub no longer takes the login, signed out".into()
                }
                Err(Fail::Busy) => {
                    next = Instant::now() + BACK_OFF;
                    "too many requests, waiting".into()
                }
                Err(Fail::Other(e)) => e,
            };
            // Offline for an hour is one line, not sixty.
            if why != trouble && !why.is_empty() {
                log(&format!("github: {why}"));
            }
            trouble = why;
            alerts.retain(|a| wanted(a, &settings::current()));
            if !alerts.is_empty() {
                if let Ok(mut m) = mailbox.lock() {
                    m.extend(alerts);
                }
                post_news();
            }
        }
    });
    if let Err(e) = spawned {
        log(&format!("github: no thread: {e}"));
    }
}

/// `login`, renewed (and kept) when it's about to run out, or `anyway`.
fn fresh(login: &Login, anyway: bool) -> Result<Login, Fail> {
    if !anyway && unix_now() + 120 < login.until {
        return Ok(login.clone());
    }
    let new = renew(&auth(WEB), &client_id(), login)?;
    // The user signed out, or in again, while GitHub answered: theirs stands.
    if load(&login_path()).as_ref() == Some(login) {
        save(&login_path(), &new)?;
    }
    Ok(new)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    /// A stand-in GitHub (or GitLab) on this machine: `answer` gets each request's first line and body.
    pub fn github(answer: impl Fn(&str, &str) -> (u16, String) + Send + 'static) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let (mut got, mut buf) = (Vec::new(), [0u8; 4096]);
                let (head, body) = loop {
                    let n = stream.read(&mut buf).unwrap_or(0);
                    got.extend_from_slice(&buf[..n]);
                    let text = String::from_utf8_lossy(&got).into_owned();
                    let Some((head, body)) = text.split_once("\r\n\r\n") else {
                        if n == 0 { break (text, String::new()) } else { continue }
                    };
                    let want = head.lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").and_then(|v| v.trim().parse::<usize>().ok())).unwrap_or(0);
                    if body.len() >= want || n == 0 {
                        break (head.to_string(), body.to_string());
                    }
                };
                let (status, text) = answer(head.lines().next().unwrap_or(""), &body);
                let _ = stream.write_all(format!("HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}", text.len()).as_bytes());
            }
        });
        at
    }

    #[test]
    fn the_sign_in_waits_for_the_user() {
        let polls = Arc::new(AtomicU64::new(0));
        let n = polls.clone();
        let at = github(move |line, body| {
            assert!(body.contains("client_id=abc"), "{body}");
            let text = if line.contains("/login/device/code") {
                r#"{"device_code":"dev","user_code":"WDJB-MJHT","expires_in":900,"interval":0}"#.into()
            } else {
                assert!(body.contains("device_code=dev") && body.contains("grant_type=urn%3Aietf%3Aparams%3Aoauth%3Agrant-type%3Adevice_code"), "{body}");
                match n.fetch_add(1, Ordering::AcqRel) {
                    0 => r#"{"error":"authorization_pending"}"#.into(),
                    _ => r#"{"access_token":"ghu_1","refresh_token":"ghr_1","expires_in":28800,"token_type":"bearer"}"#.into(),
                }
            };
            (200, text)
        });
        let shown = Mutex::new(String::new());
        let login = device_flow(&auth(&at), "abc", |code| *shown.lock().unwrap() = code, || true).unwrap().unwrap();
        assert_eq!((login.access.as_str(), login.refresh.as_deref()), ("ghu_1", Some("ghr_1")));
        assert_eq!((shown.lock().unwrap().as_str(), polls.load(Ordering::Acquire)), ("WDJB-MJHT", 2));
    }

    #[test]
    fn a_login_is_renewed_and_only_a_no_ends_it() {
        let old = Login { access: "a".into(), refresh: Some("r".into()), until: 0 };
        let at = github(|_, body| (200, if body.contains("refresh_token=r&") || body.ends_with("refresh_token=r") { r#"{"access_token":"b","refresh_token":"s","expires_in":28800}"# } else { r#"{"error":"bad_refresh_token"}"# }.into()));
        let new = renew(&auth(&at), "abc", &old).unwrap();
        assert_eq!((new.access.as_str(), new.refresh.as_deref()), ("b", Some("s")));
        assert!(new.until > unix_now());
        assert_eq!(renew(&auth(&at), "abc", &Login { refresh: Some("gone".into()), ..old.clone() }), Err(Fail::SignedOut));
        let down = github(|_, _| (502, "<html>".into()));
        assert!(matches!(renew(&auth(&down), "abc", &old), Err(Fail::Other(_))), "GitHub down: still signed in");
    }

    #[test]
    fn a_round_asks_for_reviews_and_builds() {
        let api = github(|line, _| {
            let text = if line.starts_with("GET /user ") {
                r#"{"login":"ahmed"}"#
            } else if line.contains("/user/installations?") {
                r#"{"installations":[{"id":9}]}"#
            } else if line.contains("/user/installations/9/repositories") {
                r#"{"repositories":[{"full_name":"a/off","pushed_at":"2026-01-01"},{"full_name":"a/b","pushed_at":"2026-02-01"}]}"#
            } else if line.contains("/search/issues") {
                assert!(line.contains("user-review-requested%3A%40me"), "{line}");
                r#"{"items":[{"id":1,"number":2,"title":"T","user":{"login":"omar"},"html_url":"https://github.com/a/b/pull/2","repository_url":"https://api.github.com/repos/a/b"}]}"#
            } else if line.contains("/repos/a/b/actions/runs") {
                assert!(line.contains("actor=ahmed"), "{line}");
                r#"{"workflow_runs":[{"id":5,"run_attempt":1,"name":"Tests","display_title":"T","head_branch":"main","head_sha":"x","status":"completed","conclusion":"failure","updated_at":"2026-02-02","html_url":"https://github.com/a/b/actions/runs/5"}]}"#
            } else {
                return (404, r#"{"message":"Not Found"}"#.into());
            };
            (200, text.into())
        });
        let c = Client { api, token: "t".into() };
        let (mut watch, mut state, mut out) = (Watch::default(), GithubState::default(), Vec::new());
        watch.ask(&c, &mut state, true, true, &mut out).unwrap();
        assert_eq!((state.login.as_str(), state.repos, state.reviews.as_slice()), ("ahmed", Some(2), &[1][..]));
        assert_eq!(watch.repos, ["a/b", "a/off"], "the last pushed first");
        assert!(matches!(&out[..], [Alert::Review(_), Alert::Build { ok: false, .. }]), "{out:?}");
        out.clear();
        watch.ask(&c, &mut state, true, true, &mut out).unwrap();
        assert!(out.is_empty(), "told once: {out:?}");
    }

    #[test]
    fn refusals_are_told_apart() {
        let ask = |status, body: &'static str| Client { api: github(move |_, _| (status, body.into())), token: "t".into() }.get("/x").unwrap_err();
        assert_eq!(ask(401, r#"{"message":"Bad credentials"}"#), Fail::SignedOut);
        assert_eq!(ask(403, r#"{"message":"API rate limit exceeded for user ID 1."}"#), Fail::Busy);
        assert!(matches!(ask(403, r#"{"message":"Resource not accessible by integration"}"#), Fail::Other(_)));
    }

    #[test]
    fn the_login_is_kept_encrypted() {
        let path = std::env::temp_dir().join(format!("pebbly-github-{}.bin", std::process::id()));
        let login = Login { access: "ghu_secret".into(), refresh: None, until: i64::MAX };
        save(&path, &login).unwrap();
        assert!(!String::from_utf8_lossy(&std::fs::read(&path).unwrap()).contains("ghu_secret"));
        assert_eq!(load(&path), Some(login));
        let _ = std::fs::remove_file(&path);
    }
}
