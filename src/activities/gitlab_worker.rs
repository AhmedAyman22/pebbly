//! Asks gitlab.com for the review requests and the pipelines, once a minute, and signs the user in.
//!
//! The sign-in is the device flow, as GitHub's (github_worker.rs): the user types a short code on
//! GitLab's own page, and no client secret is needed. Pebbly may only read (`read_api`, and
//! `read_user` for the list of pushes). The login is kept encrypted for their Windows account
//! (gitlab.bin); the settings window writes it on signing in, and only the worker renews it.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use serde_json::Value;

use super::github::{iso, new_reviews, Alert, Builds, GithubState};
use super::github_worker::{device_flow, load, renew, said, save, unix_now, Auth, Fail, GithubMailbox, Login};
use super::gitlab::{parse_failed_jobs, parse_pipelines, parse_pushed, parse_reviews, project_of, wanted};
use super::spotify::{open_browser, pct};
use crate::platform::http::request;
use crate::platform::log::{log, log_path};
use crate::settings;

/// Pebbly's application on gitlab.com (Preferences > Applications), not "Confidential". The ID
/// isn't a secret; `PEBBLY_GITLAB_CLIENT_ID` overrides it. Empty: nobody can sign in, and the
/// settings say so.
const CLIENT_ID: &str = "9ea77731648dd13b13e6c4bfc34c7ea56c5d0d8abc5d8d016cbe98e2be641580";

const WEB: &str = "https://gitlab.com";
const EVERY: Duration = Duration::from_secs(60);
/// GitLab said "too many requests": leave it alone this long.
const BACK_OFF: Duration = Duration::from_secs(600);
/// How often the login and the switches are looked at (no request).
const LOOK: Duration = Duration::from_secs(3);
/// Pipelines are followed in the projects the user pushed to last: one request each a minute.
const PROJECTS_MAX: usize = 10;

pub fn client_id() -> String {
    std::env::var("PEBBLY_GITLAB_CLIENT_ID").ok().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| CLIENT_ID.to_string())
}

fn auth(web: &str) -> Auth {
    Auth { host: "GitLab", code_url: format!("{web}/oauth/authorize_device"), token_url: format!("{web}/oauth/token"), scope: "read_api read_user", refused: "invalid_grant" }
}

fn login_path() -> PathBuf {
    log_path().with_file_name("gitlab.bin")
}

fn state_path() -> PathBuf {
    log_path().with_file_name("gitlab.json")
}

pub fn signed_in() -> bool {
    login_path().exists()
}

/// What the worker last found (the settings window's row).
pub fn state() -> GithubState {
    std::fs::read(state_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// Forgets the login on this PC.
pub fn sign_out() {
    cancel_sign_in();
    let _ = std::fs::remove_file(login_path());
    let _ = std::fs::remove_file(state_path());
}

/// The sign-in under way; a newer one, or a cancel, ends the one before.
static SIGN_IN: AtomicU64 = AtomicU64::new(0);

pub fn cancel_sign_in() {
    SIGN_IN.fetch_add(1, Ordering::AcqRel);
}

/// GitLab's page to type the code on.
pub fn open_code_page() {
    open_browser(&format!("{WEB}/oauth/device"));
}

/// Signs in, waiting for the user (blocking: off the UI thread). `code` gets the code to type on
/// GitLab's page. `Ok(false)`: cancelled.
pub fn sign_in(code: impl Fn(String)) -> Result<bool, String> {
    let mine = SIGN_IN.fetch_add(1, Ordering::AcqRel) + 1;
    let got = device_flow(&auth(WEB), &client_id(), code, || SIGN_IN.load(Ordering::Acquire) == mine)?;
    let Some(login) = got else { return Ok(false) };
    // Another account's review requests say nothing about this one's.
    let _ = std::fs::remove_file(state_path());
    save(&login_path(), &login)?;
    log("gitlab: signed in");
    Ok(true)
}

struct Client {
    api: String,
    token: String,
}

impl Client {
    fn get(&self, path: &str) -> Result<Value, Fail> {
        let bearer = format!("Bearer {}", self.token);
        let (status, body) = request("GET", &format!("{}{path}", self.api), &[("Authorization", bearer.as_str()), ("Accept", "application/json")], &[])?;
        let v: Value = serde_json::from_slice(&body).unwrap_or_default();
        match status {
            200 => Ok(v),
            401 => Err(Fail::SignedOut),
            429 => Err(Fail::Busy),
            s => Err(Fail::Other(format!("HTTP {s} for {}: {}", path.split('?').next().unwrap_or(path), said(&v)))),
        }
    }
}

/// What the worker carries from one look to the next.
#[derive(Default)]
struct Watch {
    builds: Builds,
    /// Projects whose pipelines can't be read (CI off, access lost): noted once in the log.
    closed: HashSet<u64>,
}

impl Watch {
    /// One round of questions. `state` and the watch move on with each answer, so a round cut
    /// short loses nothing: what it didn't get to is still news in the next.
    fn ask(&mut self, c: &Client, state: &mut GithubState, reviews: bool, builds: bool, out: &mut Vec<Alert>) -> Result<(), Fail> {
        if state.login.is_empty() {
            state.login = c.get("/user")?["username"].as_str().ok_or_else(|| "GitLab didn't say who this is".to_string())?.to_string();
        }
        if reviews {
            let v = c.get("/todos?action=review_requested&type=MergeRequest&state=pending&per_page=100")?;
            let (alerts, told) = new_reviews(parse_reviews(&v).ok_or_else(|| "reviews unreadable".to_string())?, &state.reviews);
            state.reviews = told;
            out.extend(alerts);
        }
        if builds {
            let pushed = parse_pushed(&c.get("/events?action=pushed&per_page=100")?).ok_or_else(|| "pushes unreadable".to_string())?;
            for project in pushed.into_iter().take(PROJECTS_MAX) {
                let runs = match c.get(&format!("/projects/{project}/pipelines?per_page=30&username={}", pct(&state.login))) {
                    Ok(v) => parse_pipelines(&v).unwrap_or_default(),
                    Err(Fail::Other(e)) => {
                        if self.closed.insert(project) {
                            log(&format!("gitlab: {e}"));
                        }
                        continue;
                    }
                    Err(e) => return Err(e),
                };
                for mut alert in self.builds.news("", &runs) {
                    fill(c, project, &runs, &mut alert);
                    out.push(alert);
                }
            }
        }
        Ok(())
    }
}

/// What the list of pipelines leaves out: the project's name, the commit's title and the jobs
/// that failed. One that can't be had is left out of the alert, which still shows.
fn fill(c: &Client, project: u64, runs: &[super::github::Run], alert: &mut Alert) {
    let Alert::Build { ok, id, repo, workflows, title, url, .. } = alert else { return };
    *repo = project_of(url);
    if let Some(run) = runs.iter().find(|r| r.id == *id) {
        if let Ok(v) = c.get(&format!("/projects/{project}/repository/commits/{}", pct(&run.sha))) {
            *title = v["title"].as_str().unwrap_or_default().to_string();
        }
    }
    workflows.clear();
    if !*ok {
        if let Ok(v) = c.get(&format!("/projects/{project}/pipelines/{id}/jobs?scope[]=failed&per_page=100")) {
            *workflows = parse_failed_jobs(&v);
        }
    }
}

/// The thread that asks while Pebbly and the alerts are on and the user has signed in; with
/// either missing, it connects nowhere.
pub fn start(mailbox: GithubMailbox, post_news: impl Fn() + Send + 'static) {
    let spawned = std::thread::Builder::new().name("gitlab".into()).spawn(move || {
        let mut watch = Watch::default();
        let mut login: Option<Login> = None;
        let mut next = Instant::now();
        let mut trouble = String::new();
        loop {
            std::thread::sleep(LOOK);
            let s = settings::current();
            let (reviews, builds) = (s.gitlab_reviews, s.gitlab_builds);
            let on = s.enabled && s.gitlab_on && (reviews || builds);
            let kept = if on { load(&login_path()) } else { None };
            // Signed in, out, or as someone else: start over, at once.
            if kept != login {
                watch = Watch::default();
                login = kept;
                next = Instant::now();
            }
            // While they're off, pipelines go by untold.
            if login.is_none() || !builds || watch.builds.since.is_empty() {
                watch.builds.since = iso(unix_now());
            }
            let Some(now) = login.clone().filter(|_| Instant::now() >= next) else { continue };
            next = Instant::now() + EVERY;
            let (mut state, mut alerts) = (state(), Vec::new());
            let before = state.clone();
            let mut ask = |l: Login| {
                login = Some(l.clone());
                watch.ask(&Client { api: format!("{WEB}/api/v4"), token: l.access }, &mut state, reviews, builds, &mut alerts)
            };
            let mut asked = fresh(&now, false).and_then(&mut ask);
            // Refused before its time (this PC's clock is off): renewed once before giving up.
            if asked == Err(Fail::SignedOut) && now.refresh.is_some() {
                asked = load(&login_path()).ok_or(Fail::SignedOut).and_then(|l| fresh(&l, true)).and_then(&mut ask);
            }
            // Signed out meanwhile: this answer is nobody's.
            if load(&login_path()) != login {
                continue;
            }
            if state != before {
                let _ = std::fs::write(state_path(), serde_json::to_vec(&state).unwrap_or_default());
            }
            let why = match asked {
                Ok(()) => String::new(),
                Err(Fail::SignedOut) => {
                    sign_out();
                    "GitLab no longer takes the login, signed out".into()
                }
                Err(Fail::Busy) => {
                    next = Instant::now() + BACK_OFF;
                    "too many requests, waiting".into()
                }
                Err(Fail::Other(e)) => e,
            };
            // Offline for an hour is one line, not sixty.
            if why != trouble && !why.is_empty() {
                log(&format!("gitlab: {why}"));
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
        log(&format!("gitlab: no thread: {e}"));
    }
}

/// `login`, renewed (and kept) when it's about to run out, or `anyway`. GitLab's last two hours,
/// and each refresh token works once.
fn fresh(login: &Login, anyway: bool) -> Result<Login, Fail> {
    if !anyway && unix_now() + 120 < login.until {
        return Ok(login.clone());
    }
    let new = renew(&auth(WEB), &client_id(), login)?;
    // The user signed out, or in again, while GitLab answered: theirs stands.
    if load(&login_path()).as_ref() == Some(login) {
        save(&login_path(), &new)?;
    }
    Ok(new)
}

#[cfg(test)]
mod tests {
    use super::super::github_worker::tests::github as stand_in;
    use super::*;

    #[test]
    fn the_sign_in_asks_to_read_only() {
        let at = stand_in(|line, body| {
            if line.contains("/oauth/authorize_device") {
                assert!(body.contains("client_id=abc") && body.contains("scope=read_api%20read_user"), "{body}");
                return (200, r#"{"device_code":"dev","user_code":"0A44L90H","expires_in":300,"interval":0}"#.into());
            }
            assert!(line.contains("/oauth/token") && body.contains("device_code=dev"), "{line} {body}");
            (200, r#"{"access_token":"a","refresh_token":"r","expires_in":7200}"#.into())
        });
        let login = device_flow(&auth(&at), "abc", |code| assert_eq!(code, "0A44L90H"), || true).unwrap().unwrap();
        assert_eq!((login.access.as_str(), login.refresh.as_deref()), ("a", Some("r")));
        // GitLab's errors come with a 400.
        let no = stand_in(|_, _| (400, r#"{"error":"invalid_grant","error_description":"The grant is invalid"}"#.into()));
        assert_eq!(renew(&auth(&no), "abc", &login), Err(Fail::SignedOut));
        let denied = stand_in(|line, _| if line.contains("device") { (200, r#"{"device_code":"d","user_code":"u","interval":0}"#.into()) } else { (400, r#"{"error":"access_denied"}"#.into()) });
        assert_eq!(device_flow(&auth(&denied), "abc", |_| {}, || true), Err("Cancelled on GitLab".into()));
    }

    #[test]
    fn a_round_asks_for_reviews_and_pipelines() {
        let api = stand_in(|line, _| {
            let text = if line.starts_with("GET /user ") {
                r#"{"username":"ahmed"}"#
            } else if line.contains("/todos?") {
                assert!(line.contains("action=review_requested") && line.contains("state=pending"), "{line}");
                r#"[{"id":1,"project":{"path_with_namespace":"a/b"},"target_url":"https://gitlab.com/a/b/-/merge_requests/2","target":{"iid":2,"title":"T","state":"opened","draft":false,"author":{"username":"omar"}}}]"#
            } else if line.contains("/events?action=pushed") {
                r#"[{"project_id":9},{"project_id":8}]"#
            } else if line.contains("/projects/8/pipelines?") {
                assert!(line.contains("username=ahmed"), "{line}");
                r#"[{"id":5,"sha":"abc","ref":"main","status":"failed","updated_at":"2026-02-02T00:00:00.000Z","web_url":"https://gitlab.com/a/b/-/pipelines/5"}]"#
            } else if line.contains("/projects/8/repository/commits/abc") {
                r#"{"title":"Fix login"}"#
            } else if line.contains("/projects/8/pipelines/5/jobs") {
                r#"[{"name":"test","allow_failure":false}]"#
            } else {
                return (403, r#"{"message":"403 Forbidden"}"#.into());
            };
            (200, text.into())
        });
        let c = Client { api, token: "t".into() };
        let (mut watch, mut state, mut out) = (Watch::default(), GithubState::default(), Vec::new());
        watch.ask(&c, &mut state, true, true, &mut out).unwrap();
        assert_eq!((state.login.as_str(), state.reviews.as_slice()), ("ahmed", &[1][..]));
        assert!(watch.closed.contains(&9), "one closed project doesn't stop the others");
        let failed = Alert::Build { ok: false, id: 5, repo: "a/b".into(), workflows: vec!["test".into()], title: "Fix login".into(), branch: "main".into(), url: "https://gitlab.com/a/b/-/pipelines/5".into() };
        assert!(matches!(&out[..], [Alert::Review(_), b] if *b == failed), "{out:?}");
        out.clear();
        watch.ask(&c, &mut state, true, true, &mut out).unwrap();
        assert!(out.is_empty(), "told once: {out:?}");
    }

    #[test]
    fn refusals_are_told_apart() {
        let ask = |status, body: &'static str| Client { api: stand_in(move |_, _| (status, body.into())), token: "t".into() }.get("/x").unwrap_err();
        assert_eq!(ask(401, r#"{"error":"invalid_token"}"#), Fail::SignedOut);
        assert_eq!(ask(429, "Retry later"), Fail::Busy);
        assert!(matches!(ask(403, r#"{"error":"insufficient_scope"}"#), Fail::Other(_)));
    }
}
