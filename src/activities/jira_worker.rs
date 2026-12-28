//! Jira Cloud on its own thread: the account's open tasks, one task's details, and the changes
//! made from the card.
//!
//! Signing in is by an API token each user makes for themselves. Atlassian's browser login
//! (OAuth 2.0) needs the app's secret for every sign-in, with no PKCE to do without it (their
//! request ECO-283 is still open), and a secret inside a program anyone can download is none. The
//! token is kept encrypted for the Windows account (DPAPI) and goes to the user's own
//! atlassian.net site and api.atlassian.com only.

use std::path::PathBuf;
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use super::jira::{document, error_text, parse_issue, parse_tasks, plain_text, Edit, Issue, Task, MY_TASKS_JQL};
use super::focus::{jira_time, same_time, Spent};
use super::spotify::{protect, unprotect};
use crate::platform::http::request;
use crate::platform::log::log;

/// Where a user makes their token.
pub const TOKEN_PAGE: &str = "https://id.atlassian.com/manage-profile/security/api-tokens";
/// Atlassian's own guide to it.
pub const TOKEN_HELP: &str = "https://support.atlassian.com/atlassian-account/docs/manage-api-tokens-for-your-atlassian-account/";

/// A working sign-in.
#[derive(Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Login {
    /// "https://name.atlassian.net"
    pub site: String,
    pub email: String,
    token: String,
    /// Where its calls go: the site, or Atlassian's gateway for a token made with scopes.
    base: String,
    /// The account's name, for the settings window.
    pub name: String,
}

fn login_path() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join(crate::DIR).join("jira.bin")
}

pub fn load_login() -> Option<Login> {
    serde_json::from_slice(&unprotect(&std::fs::read(login_path()).ok()?)?).ok()
}

pub fn save_login(l: &Login) -> Result<(), String> {
    let path = login_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let sealed = serde_json::to_vec(l).ok().and_then(|b| protect(&b)).ok_or("Windows couldn't encrypt the token")?;
    std::fs::write(&path, sealed).map_err(|e| format!("The sign-in couldn't be saved: {e}"))
}

pub fn forget_login() {
    let _ = std::fs::remove_file(login_path());
}

/// Why a call came to nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fail {
    /// The token ran out, was revoked, or never was right.
    SignIn,
    /// No answer: whether a change was made isn't known.
    Offline,
    /// Jira said no, and why.
    Said(String),
}

impl Fail {
    pub fn text(&self) -> String {
        match self {
            Fail::SignIn => "Jira no longer takes your token: sign in again".into(),
            Fail::Offline => "Couldn't reach Jira".into(),
            Fail::Said(s) => s.clone(),
        }
    }
}

fn base64(data: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            out.push(if i <= c.len() { ABC[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' });
        }
    }
    out
}

impl Login {
    fn call(&self, method: &str, path: &str, body: Option<&Value>) -> Result<Value, Fail> {
        let auth = format!("Basic {}", base64(format!("{}:{}", self.email, self.token).as_bytes()));
        let headers = [("Authorization", auth.as_str()), ("Accept", "application/json"), ("Content-Type", "application/json")];
        let body = body.map(|b| b.to_string()).unwrap_or_default();
        let (status, answer) = request(method, &format!("{}/rest/api/3/{path}", self.base), &headers, body.as_bytes()).map_err(|e| {
            log(&format!("jira: {method}: {e}"));
            Fail::Offline
        })?;
        let v: Value = serde_json::from_slice(&answer).unwrap_or_default();
        if (200..300).contains(&status) {
            return Ok(v);
        }
        // Jira's words may quote the task: they stay out of the log.
        log(&format!("jira: {method}: HTTP {status}"));
        Err(match status {
            401 => Fail::SignIn,
            403 => Fail::Said(error_text(&v).unwrap_or_else(|| "Your account may not do that in Jira".into())),
            404 => Fail::Said("Jira has no such task, or your account can't see it".into()),
            429 => Fail::Said("Jira asks for a pause: try again in a minute".into()),
            500.. => Fail::Said("Jira has a problem right now: try again later".into()),
            s => Fail::Said(error_text(&v).unwrap_or_else(|| format!("Jira said no (HTTP {s})"))),
        })
    }

    /// Whether the token still works. Asked before the list: Jira answers a search with a dead
    /// token as it would a stranger's, with no tasks and no error.
    fn check(&self) -> Result<String, Fail> {
        let v = self.call("GET", "myself", None)?;
        Ok(v["displayName"].as_str().unwrap_or(&self.email).to_string())
    }

    fn tasks(&self) -> Result<Vec<Task>, Fail> {
        self.check()?;
        let v = self.call("POST", "search/jql", Some(&json!({ "jql": MY_TASKS_JQL, "maxResults": 50, "fields": ["summary", "status"] })))?;
        parse_tasks(&v, &self.site).ok_or_else(unreadable)
    }

    fn issue(&self, key: &str) -> Result<Issue, Fail> {
        let v = self.call("GET", &format!("issue/{key}?fields=summary,status,priority,duedate,description&expand=transitions,editmeta"), None)?;
        parse_issue(&v, &self.site).ok_or_else(unreadable)
    }

    fn edit(&self, key: &str, edit: &Edit, was: Option<&str>) -> Result<(), Fail> {
        // Someone else's words aren't written over unseen.
        if let Some(was) = was {
            let field = if matches!(edit, Edit::Title(_)) { "summary" } else { "description" };
            let v = self.call("GET", &format!("issue/{key}?fields={field}"), None)?;
            let v = &v["fields"][field];
            let (now, plain) = match v {
                Value::String(s) => (s.trim().to_string(), true),
                v => plain_text(v),
            };
            if now != was || !plain {
                return Err(Fail::Said("Someone changed this in Jira meanwhile: go back to see it".into()));
            }
        }
        self.call("PUT", &format!("issue/{key}"), Some(&edit.body())).map(|_| ())
    }

    /// Logs the time once: an earlier try whose answer got lost may have made it.
    fn log_time(&self, spent: &Spent) -> Result<(), Fail> {
        if !spent.task.url.starts_with(&format!("{}/", self.site)) {
            return Err(Fail::Said("This time is for a task in another Jira".into()));
        }
        let path = format!("issue/{}/worklog", spent.task.key);
        let seconds = spent.minutes * 60;
        let ms = spent.started * 1000;
        let there = self.call("GET", &format!("{path}?startedAfter={}&startedBefore={}", ms - 1000, ms + 1000), None)?;
        let ours = |w: &Value| w["timeSpentSeconds"] == seconds && w["started"].as_str().is_some_and(|t| same_time(t, spent.started));
        if there["worklogs"].as_array().is_some_and(|l| l.iter().any(ours)) {
            return Ok(());
        }
        self.call("POST", &path, Some(&json!({ "started": jira_time(spent.started), "timeSpentSeconds": seconds }))).map(|_| ())
    }
}

fn unreadable() -> Fail {
    Fail::Said("Jira's answer made no sense to Pebbly".into())
}

/// Signs in with what the user typed: tries the site itself, then Atlassian's gateway, where
/// tokens made with scopes work. Blocks; the login isn't saved yet.
pub fn sign_in(site: &str, email: &str, token: &str) -> Result<Login, String> {
    let site = super::jira::site_url(site).ok_or("Type your Jira Cloud address: yourteam.atlassian.net")?;
    sign_in_at(site, "https://api.atlassian.com", email, token)
}

fn sign_in_at(site: String, gateway: &str, email: &str, token: &str) -> Result<Login, String> {
    let (email, token) = (email.trim(), token.trim());
    // (Neither may smuggle anything into a header; base64 sees to the rest.)
    if !email.contains('@') || token.is_empty() {
        return Err("Fill in your Atlassian email and the token".into());
    }
    let mut login = Login { base: site.clone(), site, email: email.into(), token: token.into(), name: String::new() };
    let first = login.check();
    if first == Err(Fail::Offline) {
        return Err(Fail::Offline.text());
    }
    if let Ok(name) = first {
        login.name = name;
        return Ok(login);
    }
    let (status, body) = request("GET", &format!("{}/_edge/tenant_info", login.site), &[], &[]).map_err(|_| Fail::Offline.text())?;
    let info: Value = serde_json::from_slice(&body).unwrap_or_default();
    let id = info["cloudId"].as_str().filter(|id| status == 200 && !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'));
    let id = id.ok_or_else(|| format!("There is no Jira at {}", login.site.trim_start_matches("https://")))?;
    login.base = format!("{gateway}/ex/jira/{id}");
    match login.check() {
        Ok(name) => {
            login.name = name;
            Ok(login)
        }
        Err(Fail::SignIn | Fail::Said(_)) => Err("Jira didn't take that email and token".into()),
        Err(Fail::Offline) => Err(Fail::Offline.text()),
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Account {
    /// Not asked yet.
    #[default]
    Unknown,
    SignedOut,
    /// There is a sign-in, and Jira refuses it.
    Expired,
    SignedIn,
}

/// What the app asks for.
#[derive(Clone, Debug)]
pub enum Job {
    /// The list, and the details of the task being worked on.
    Refresh(Option<String>),
    /// One task's details.
    Open(String),
    /// A change, its number (told back with how it went), and the task.
    Change(u32, String, Change),
    /// Jira was turned off: what is held goes.
    Clear,
}

#[derive(Clone, Debug)]
pub enum Change {
    /// A transition's id.
    Move(String),
    /// The edit, and the text it was made from.
    Edit(Edit, Option<String>),
    Comment(String),
    /// Time worked, into the task's work log.
    Log(Spent),
}

/// What is known of Jira now; the card and the pill read it.
#[derive(Clone, Debug, Default)]
pub struct JiraBox {
    pub account: Account,
    /// `None` until the list came once.
    pub tasks: Option<Vec<Task>>,
    /// The task opened last, or worked on.
    pub issue: Option<Issue>,
    /// The last look's problem, until one goes well.
    pub problem: Option<Fail>,
    /// Changes answered since the app last took them.
    pub done: Vec<(u32, Result<(), Fail>)>,
}

pub type JiraMailbox = Arc<Mutex<JiraBox>>;

pub struct JiraWorker {
    tx: Sender<Job>,
}

impl JiraWorker {
    /// `post` runs on the worker thread each time the mailbox has something new.
    pub fn start(mailbox: JiraMailbox, post: impl Fn() + Send + 'static) -> Self {
        let (tx, rx) = channel::<Job>();
        std::thread::Builder::new()
            .name("jira".into())
            .spawn(move || {
                for job in rx {
                    run(&job, load_login(), &mailbox);
                    post();
                }
            })
            .expect("spawn jira thread");
        JiraWorker { tx }
    }

    pub fn send(&self, job: Job) {
        let _ = self.tx.send(job);
    }
}

fn run(job: &Job, login: Option<Login>, mailbox: &JiraMailbox) {
    let edit = |f: &mut dyn FnMut(&mut JiraBox)| {
        if let Ok(mut b) = mailbox.lock() {
            f(&mut b);
        }
    };
    let Some(login) = login.filter(|_| !matches!(job, Job::Clear)) else {
        return edit(&mut |b| {
            let answered = std::mem::take(&mut b.done);
            *b = JiraBox { account: Account::SignedOut, done: answered, ..Default::default() };
            if let Job::Change(n, ..) = job {
                b.done.push((*n, Err(Fail::SignIn)));
            }
        });
    };
    // How a look went: signed in as long as Jira says anything but "who are you?".
    let looked = |problem: Option<Fail>| {
        edit(&mut |b| {
            match &problem {
                Some(Fail::SignIn) => b.account = Account::Expired,
                Some(Fail::Offline) if b.account == Account::Unknown => b.account = Account::SignedIn,
                Some(Fail::Offline) => {}
                _ => b.account = Account::SignedIn,
            }
            b.problem = problem.clone();
        })
    };
    let open = |key: &str| {
        login.issue(key).map(|i| {
            edit(&mut |b| {
                if let Some(t) = b.tasks.as_mut().and_then(|t| t.iter_mut().find(|t| t.key == i.task.key)) {
                    *t = i.task.clone();
                }
                b.issue = Some(i.clone());
            })
        })
    };
    match job {
        Job::Clear => {}
        Job::Refresh(current) => {
            let mut went = login.tasks().map(|t| edit(&mut |b| b.tasks = Some(t.clone())));
            if let (Ok(()), Some(key)) = (&went, current) {
                went = open(key);
            }
            looked(went.err());
        }
        Job::Open(key) => looked(open(key).err()),
        Job::Change(n, key, change) => {
            let went = match change {
                Change::Move(id) => login.call("POST", &format!("issue/{key}/transitions"), Some(&json!({ "transition": { "id": id } }))).map(|_| ()),
                Change::Edit(e, was) => login.edit(key, e, was.as_deref()),
                Change::Comment(text) => login.call("POST", &format!("issue/{key}/comment"), Some(&json!({ "body": document(text) }))).map(|_| ()),
                Change::Log(spent) => login.log_time(spent),
            };
            if went.is_ok() && !matches!(change, Change::Log(_)) {
                looked(open(key).err());
            } else if went == Err(Fail::SignIn) {
                looked(Some(Fail::SignIn));
            }
            edit(&mut |b| b.done.push((*n, went.clone())));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activities::jira::{Category, Choice};
    use std::io::{Read, Write};
    use std::net::TcpListener;

    /// A Jira with one task, on this PC: keeps what it's told, as the real one's answers read.
    struct Mock {
        port: u16,
        /// "METHOD path body" of every call.
        seen: Arc<Mutex<Vec<String>>>,
        state: Arc<Mutex<Value>>,
    }

    fn mock(token: &'static str) -> Mock {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen: Arc<Mutex<Vec<String>>> = Arc::default();
        let state = Arc::new(Mutex::new(json!({ "summary": "Fix login", "status": { "name": "To Do", "statusCategory": { "key": "new" } }, "duedate": null, "description": document("It fails.") })));
        let (log, held) = (seen.clone(), state.clone());
        std::thread::spawn(move || {
            for mut s in listener.incoming().flatten() {
                let (mut buf, mut chunk) = (Vec::new(), [0u8; 4096]);
                let (head, body) = loop {
                    let n = s.read(&mut chunk).unwrap_or(0);
                    if n == 0 {
                        break (String::new(), String::new());
                    }
                    buf.extend_from_slice(&chunk[..n]);
                    let all = String::from_utf8_lossy(&buf).to_string();
                    if let Some((head, body)) = all.split_once("\r\n\r\n") {
                        let length = head.lines().find_map(|l| l.to_lowercase().strip_prefix("content-length:").and_then(|v| v.trim().parse::<usize>().ok())).unwrap_or(0);
                        if body.len() >= length {
                            break (head.to_string(), body.to_string());
                        }
                    }
                };
                let line = head.lines().next().unwrap_or_default();
                let mut words = line.split(' ');
                let (method, path) = (words.next().unwrap_or_default(), words.next().unwrap_or_default());
                log.lock().unwrap().push(format!("{method} {path} {body}"));
                let known = head.contains(&format!("Basic {}", base64(format!("me@example.com:{token}").as_bytes())));
                let mut f = held.lock().unwrap();
                let sent: Value = serde_json::from_str(&body).unwrap_or_default();
                let issue = |f: &Value| json!({ "key": "PB-12", "fields": f, "transitions": [{ "id": "21", "name": "Start", "to": { "name": "In Progress" } }], "editmeta": { "fields": { "summary": {}, "description": {} } } });
                // A token with scopes works at the gateway only.
                let rest = path.strip_prefix("/ex/jira/cloud-1").or((!token.starts_with("scoped")).then_some(path)).unwrap_or("");
                let (status, answer) = match (method, rest) {
                    _ if path == "/_edge/tenant_info" => (200, json!({ "cloudId": "cloud-1" })),
                    (_, "/rest/api/3/search/jql") if !known => (200, json!({ "issues": [] })),
                    _ if !known || rest.is_empty() => (401, json!({ "message": "Unauthorized" })),
                    ("GET", "/rest/api/3/myself") => (200, json!({ "displayName": "Test User" })),
                    ("POST", "/rest/api/3/search/jql") => (200, json!({ "issues": [issue(&f)], "isLast": true })),
                    ("GET", p) if p.starts_with("/rest/api/3/issue/PB-12?") => (200, issue(&f)),
                    ("PUT", "/rest/api/3/issue/PB-12") => {
                        if sent["fields"]["summary"] == "bad" {
                            (400, json!({ "errorMessages": [], "errors": { "summary": "Not that." } }))
                        } else {
                            for (k, v) in sent["fields"].as_object().unwrap() {
                                f[k] = v.clone();
                            }
                            (204, Value::Null)
                        }
                    }
                    ("POST", "/rest/api/3/issue/PB-12/transitions") => {
                        f["status"] = json!({ "name": "In Progress", "statusCategory": { "key": "indeterminate" } });
                        (204, Value::Null)
                    }
                    ("GET", p) if p.starts_with("/rest/api/3/issue/PB-12/worklog?") => (200, json!({ "worklogs": f["log"].as_array().cloned().unwrap_or_default() })),
                    ("POST", "/rest/api/3/issue/PB-12/worklog") => {
                        // Told back in the account's own zone.
                        let mut kept = sent.clone();
                        kept["started"] = json!("2026-12-28T10:04:58.000+0200");
                        f["log"] = json!([kept]);
                        (201, json!({ "id": "7" }))
                    }
                    ("POST", "/rest/api/3/issue/PB-12/comment") => (201, json!({ "id": "1" })),
                    _ => (404, json!({ "errorMessages": ["Issue does not exist"] })),
                };
                let answer = if status == 204 { String::new() } else { answer.to_string() };
                let _ = write!(s, "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}", answer.len());
            }
        });
        Mock { port, seen, state }
    }

    impl Mock {
        fn sign_in(&self, token: &str) -> Result<Login, String> {
            let at = format!("http://127.0.0.1:{}", self.port);
            sign_in_at(at.clone(), &at, "me@example.com", token)
        }
    }

    #[test]
    fn base64_as_the_rfc_has_it() {
        for (plain, coded) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foobar", "Zm9vYmFy")] {
            assert_eq!(base64(plain.as_bytes()), coded);
        }
    }

    #[test]
    fn either_kind_of_token_signs_in() {
        let m = mock("plain-token");
        let l = m.sign_in(" plain-token ").unwrap();
        assert_eq!((l.name.as_str(), l.base == l.site), ("Test User", true));
        assert_eq!(m.sign_in("wrong").err().unwrap(), "Jira didn't take that email and token");
        let m = mock("scoped-token");
        let l = m.sign_in("scoped-token").unwrap();
        assert!(l.base.ends_with("/ex/jira/cloud-1"), "{}", l.base);
        assert_eq!(l.tasks().unwrap().len(), 1);
        assert!(sign_in("jira.example.com", "me@example.com", "t").is_err(), "nothing is sent anywhere else");
    }

    #[test]
    fn the_worker_reads_and_changes_a_task() {
        let m = mock("t");
        let login = m.sign_in("t").unwrap();
        let mailbox = JiraMailbox::default();
        let go = |job: Job| {
            run(&job, Some(login.clone()), &mailbox);
            let mut b = mailbox.lock().unwrap();
            let done = std::mem::take(&mut b.done);
            (b.clone(), done)
        };
        let change = |n, c| Job::Change(n, "PB-12".into(), c);
        let (b, _) = go(Job::Refresh(Some("PB-12".into())));
        assert_eq!((b.account, b.tasks.unwrap().len(), b.problem), (Account::SignedIn, 1, None));
        assert_eq!(b.issue.unwrap().moves, [Choice { id: "21".into(), name: "In Progress".into() }]);

        let (b, done) = go(change(1, Change::Move("21".into())));
        assert_eq!(done, [(1, Ok(()))]);
        assert_eq!((b.issue.unwrap().task.category, b.tasks.unwrap()[0].status.as_str()), (Category::Doing, "In Progress"), "the list follows");

        let (b, done) = go(change(2, Change::Edit(Edit::Description("It fails.\nOn Safari.".into()), Some("It fails.".into()))));
        assert_eq!((done, b.issue.unwrap().description.as_str()), (vec![(2, Ok(()))], "It fails.\nOn Safari."));

        // Changed in Jira since the card read it: left alone.
        m.state.lock().unwrap()["description"] = document("Someone else's words");
        let (_, done) = go(change(3, Change::Edit(Edit::Description("Mine".into()), Some("It fails.\nOn Safari.".into()))));
        assert!(matches!(&done[..], [(3, Err(Fail::Said(_)))]), "{done:?}");
        assert_eq!(plain_text(&m.state.lock().unwrap()["description"]).0, "Someone else's words");

        let (_, done) = go(change(4, Change::Edit(Edit::Title("bad".into()), Some("Fix login".into()))));
        assert_eq!(done, [(4, Err(Fail::Said("Not that.".into())))]);
        let (_, done) = go(change(5, Change::Comment("Done, please check".into())));
        assert_eq!(done, [(5, Ok(()))]);
        assert!(m.seen.lock().unwrap().iter().any(|l| l.starts_with("POST /rest/api/3/issue/PB-12/comment") && l.contains("Done, please check")));

        // A revoked token reads as signed out, never as "no tasks".
        run(&Job::Refresh(None), Some(Login { token: "old".into(), ..login.clone() }), &mailbox);
        let b = mailbox.lock().unwrap().clone();
        assert_eq!((b.account, b.tasks.map(|t| t.len())), (Account::Expired, Some(1)));
        run(&Job::Clear, Some(login), &mailbox);
        assert_eq!(mailbox.lock().unwrap().tasks, None);
    }

    #[test]
    fn time_is_logged_once() {
        let m = mock("t");
        let login = m.sign_in("t").unwrap();
        let task = login.tasks().unwrap().remove(0);
        let spent = Spent { task: task.clone(), started: 1_798_445_098, minutes: 25 };
        let posts = || m.seen.lock().unwrap().iter().filter(|l| l.starts_with("POST") && l.contains("/worklog")).cloned().collect::<Vec<_>>();
        let mailbox = JiraMailbox::default();
        for n in 1..3 {
            run(&Job::Change(n, "PB-12".into(), Change::Log(spent.clone())), Some(login.clone()), &mailbox);
        }
        assert_eq!(mailbox.lock().unwrap().done, [(1, Ok(())), (2, Ok(()))]);
        assert_eq!(posts().len(), 1, "a second try finds the first");
        assert!(posts()[0].contains(r#""started":"2026-12-28T08:04:58.000+0000""#) && posts()[0].contains(r#""timeSpentSeconds":1500"#), "{:?}", posts());
        assert_eq!(login.log_time(&Spent { minutes: 5, ..spent.clone() }), Ok(()));
        assert_eq!(posts().len(), 2, "other work is its own");
        let elsewhere = Spent { task: Task { url: "https://other.atlassian.net/browse/PB-12".into(), ..task }, ..spent };
        assert!(matches!(login.log_time(&elsewhere), Err(Fail::Said(_))));
        assert_eq!(posts().len(), 2);
    }

    #[test]
    fn no_network_is_no_sign_out() {
        let gone = Login { site: String::new(), email: "a@b".into(), token: "t".into(), base: "http://127.0.0.1:9".into(), name: String::new() };
        let mailbox = JiraMailbox::default();
        run(&Job::Refresh(None), Some(gone), &mailbox);
        let b = mailbox.lock().unwrap().clone();
        assert_eq!((b.account, b.problem, b.tasks), (Account::SignedIn, Some(Fail::Offline), None));
    }
}
