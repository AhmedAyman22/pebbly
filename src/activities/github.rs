//! GitHub alerts: a review requested from the user, a build of theirs that failed or finished.
//! The pure part: what GitHub's answers say, which of it is news, and how it reads in the pill.
//! github_worker.rs signs in and asks. GitLab's alerts (gitlab.rs) are made of the same parts.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::activities::api::Button;
use crate::activities::live::{AppIcon, AppMeta, LiveMsg, LiveState};
use crate::render::icons::{glyph, Icon};
use crate::settings::Settings;

/// Who the live set's items belong to (an app's own key always has a `|`, so none can be this).
pub const OWNER: &str = "github";
/// The settings window's GitHub page.
pub const SETTINGS_PAGE: u8 = 15;
/// An alert stays this long, as an app's notification with a button does.
const ALERT_MS: u64 = 60_000;
/// More new reviews than this at once are one alert, not a row of them.
const REVIEWS_EACH: usize = 2;

/// How a code host's alerts read, and where they lead.
pub struct Host {
    pub owner: &'static str,
    pub name: &'static str,
    /// Its own pages start with this; only they are opened.
    pub web: &'static str,
    /// What a pull request's number starts with.
    pub mark: char,
    pub build: &'static str,
    pub reviews: &'static str,
    pub reviews_page: &'static str,
}

const GITHUB: Host = Host {
    owner: OWNER,
    name: "GitHub",
    web: "https://github.com/",
    mark: '#',
    build: "Build",
    reviews: "Pull requests waiting for you",
    reviews_page: "https://github.com/pulls/review-requested",
};

/// What the worker keeps in github.json, for itself and the settings window.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GithubState {
    pub login: String,
    /// The repositories the user let Pebbly see; `None` until asked.
    pub repos: Option<usize>,
    /// The open review requests already told about.
    pub reviews: Vec<u64>,
}

/// A pull request waiting for the user's review.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Review {
    pub id: u64,
    pub number: u64,
    pub title: String,
    pub author: String,
    /// "owner/name".
    pub repo: String,
    pub url: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Queued or running.
    Running,
    Passed,
    Failed,
    /// Cancelled, skipped, neutral: nothing to tell.
    Other,
}

/// One run of a GitHub Actions workflow.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub id: u64,
    pub attempt: u64,
    pub workflow: String,
    /// The commit's or the pull request's title.
    pub title: String,
    pub branch: String,
    pub sha: String,
    pub outcome: Outcome,
    /// ISO 8601 in UTC, so later ones sort later.
    pub updated: String,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Alert {
    Review(Review),
    Reviews(usize),
    /// A commit's builds that failed (their workflows), or that have all passed.
    Build { ok: bool, id: u64, repo: String, workflows: Vec<String>, title: String, branch: String, url: String },
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

/// The search's pull requests; `None` for an answer that isn't one.
pub fn parse_reviews(v: &Value) -> Option<Vec<Review>> {
    let one = |i: &Value| {
        Some(Review {
            id: i["id"].as_u64()?,
            number: i["number"].as_u64()?,
            title: text(&i["title"]),
            author: text(&i["user"]["login"]),
            repo: i["repository_url"].as_str()?.split_once("/repos/")?.1.to_string(),
            url: text(&i["html_url"]),
        })
    };
    Some(v["items"].as_array()?.iter().filter_map(one).collect())
}

/// A repository's workflow runs; `None` for an answer that isn't one.
pub fn parse_runs(v: &Value) -> Option<Vec<Run>> {
    let one = |r: &Value| {
        let outcome = match (r["status"].as_str()?, r["conclusion"].as_str()) {
            ("completed", Some("success")) => Outcome::Passed,
            ("completed", Some("failure" | "timed_out" | "startup_failure")) => Outcome::Failed,
            ("completed", _) => Outcome::Other,
            _ => Outcome::Running,
        };
        Some(Run {
            id: r["id"].as_u64()?,
            attempt: r["run_attempt"].as_u64().unwrap_or(1),
            workflow: text(&r["name"]),
            title: text(&r["display_title"]),
            branch: text(&r["head_branch"]),
            sha: text(&r["head_sha"]),
            outcome,
            updated: text(&r["updated_at"]),
            url: text(&r["html_url"]),
        })
    };
    Some(v["workflow_runs"].as_array()?.iter().filter_map(one).collect())
}

/// Repositories as (name, last push); one without a push has no builds.
pub fn parse_repos(v: &Value) -> Option<Vec<(String, String)>> {
    let one = |r: &Value| Some((r["full_name"].as_str()?.to_string(), r["pushed_at"].as_str()?.to_string()));
    Some(v["repositories"].as_array()?.iter().filter_map(one).collect())
}

/// The review requests not told about yet, and the ones open now to remember: one that goes and
/// comes back (asked for again) is news again.
pub fn new_reviews(open: Vec<Review>, told: &[u64]) -> (Vec<Alert>, Vec<u64>) {
    let ids = open.iter().map(|r| r.id).collect();
    let new: Vec<Review> = open.into_iter().filter(|r| !told.contains(&r.id)).collect();
    let alerts = if new.len() > REVIEWS_EACH { vec![Alert::Reviews(new.len())] } else { new.into_iter().map(Alert::Review).collect() };
    (alerts, ids)
}

/// Which builds were told about.
#[derive(Debug, Default)]
pub struct Builds {
    /// A run that ended before this (ISO 8601) is old news.
    pub since: String,
    /// (run, attempt). It grows by one per build, until Pebbly restarts.
    told: HashSet<(u64, u64)>,
}

impl Builds {
    /// A repository's latest runs: a commit's failures at once, and one "passed" when all of its
    /// builds are over and none failed.
    pub fn news(&mut self, repo: &str, runs: &[Run]) -> Vec<Alert> {
        let mut order: Vec<&str> = Vec::new();
        let mut commits: HashMap<&str, Vec<&Run>> = HashMap::new();
        for r in runs {
            // GitLab runs a pipeline again under the same id: how it ends this time is news.
            if r.outcome == Outcome::Running {
                self.told.retain(|(id, _)| *id != r.id);
            }
            commits.entry(&r.sha).or_insert_with(|| {
                order.push(&r.sha);
                Vec::new()
            }).push(r);
        }
        let mut alerts = Vec::new();
        for sha in order {
            let all = &commits[sha];
            let any = |o: Outcome| all.iter().any(|r| r.outcome == o);
            let want = if any(Outcome::Failed) {
                Outcome::Failed
            } else if any(Outcome::Running) {
                continue;
            } else {
                Outcome::Passed
            };
            let new: Vec<&Run> = all.iter().filter(|r| r.outcome == want && r.updated >= self.since && !self.told.contains(&(r.id, r.attempt))).copied().collect();
            let Some(first) = new.first() else { continue };
            self.told.extend(new.iter().map(|r| (r.id, r.attempt)));
            alerts.push(Alert::Build {
                ok: want == Outcome::Passed,
                id: first.id,
                repo: repo.to_string(),
                workflows: new.iter().map(|r| r.workflow.clone()).collect(),
                title: first.title.clone(),
                branch: first.branch.clone(),
                url: first.url.clone(),
            });
        }
        alerts
    }
}

/// Unix seconds as GitHub writes a time ("2026-12-28T08:06:26Z").
pub fn iso(unix: i64) -> String {
    let (days, s) = (unix.div_euclid(86_400), unix.rem_euclid(86_400));
    // Howard Hinnant's civil_from_days: years start in March, so the leap day comes last.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", s / 3600, s % 3600 / 60, s % 60)
}

/// Whether the settings let `a` show.
pub fn wanted(a: &Alert, s: &Settings) -> bool {
    s.github_on
        && match a {
            Alert::Review(_) | Alert::Reviews(_) => s.github_reviews,
            Alert::Build { ok, .. } => s.github_builds && (!ok || s.github_passed),
        }
}

/// The alert as an item of the live set: an app's notification, sent by Pebbly itself.
pub fn message(a: &Alert) -> LiveMsg {
    message_from(a, &GITHUB)
}

pub fn message_from(a: &Alert, host: &Host) -> LiveMsg {
    const PURPLE: (u8, u8, u8) = (0x89, 0x57, 0xE5);
    const RED: (u8, u8, u8) = (0xDA, 0x36, 0x33);
    const GREEN: (u8, u8, u8) = (0x23, 0x86, 0x36);
    let (id, title, text, repo, url, icon, accent) = match a {
        Alert::Review(r) => {
            let by = if r.author.is_empty() { String::new() } else { format!(" by {}", r.author) };
            (format!("r{}", r.id), "Review requested".to_string(), format!("{} · {}{}{by}", r.title, host.mark, r.number), r.repo.as_str(), r.url.as_str(), Icon::People, PURPLE)
        }
        Alert::Reviews(n) => ("reviews".into(), format!("{n} reviews requested"), host.reviews.into(), host.web.trim_start_matches("https://").trim_end_matches('/'), host.reviews_page, Icon::People, PURPLE),
        Alert::Build { ok, id, repo, workflows, title, branch, url } => {
            let failed = if *ok { String::new() } else { workflows.join(", ") };
            let text = [failed.as_str(), title, branch].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · ");
            let (end, icon, accent) = if *ok { ("passed", Icon::Check, GREEN) } else { ("failed", Icon::Close, RED) };
            (format!("b{id}"), format!("{} {end}", host.build), text, repo.as_str(), url.as_str(), icon, accent)
        }
    };
    // Only the host's own pages are opened.
    let open = url.starts_with(host.web).then(|| Button { id: "open".into(), label: "Open".into(), uri: Some(url.to_string()) });
    let app = AppMeta {
        owner: host.owner.into(),
        name: host.name.into(),
        // The card says "GitHub · pebbly": the repository, where an app has its exe.
        exe: repo.to_string(),
        client_id: id.clone(),
        icon: Some(AppIcon::Glyph(glyph(icon))),
        accent: Some(accent),
        buttons: open.into_iter().collect(),
        prompt: false,
        life_ms: Some(ALERT_MS),
    };
    LiveMsg { id: format!("app:{}:{id}", host.owner), title, text, progress: None, state: LiveState::Wait, claude: None, app: Some(Box::new(app)) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activities::live::{live_key, push_id_ok, LiveSet};
    use serde_json::json;

    fn review(id: u64) -> Review {
        Review { id, number: 12, title: "Fix login".into(), author: "omar".into(), repo: "acme/app".into(), url: "https://github.com/acme/app/pull/12".into() }
    }

    fn run(id: u64, sha: &str, outcome: Outcome) -> Run {
        Run {
            id,
            attempt: 1,
            workflow: format!("W{id}"),
            title: "Fix login".into(),
            branch: "main".into(),
            sha: sha.into(),
            outcome,
            updated: "2026-12-28T10:00:00Z".into(),
            url: format!("https://github.com/acme/app/actions/runs/{id}"),
        }
    }

    fn builds() -> Builds {
        Builds { since: "2026-12-28T09:00:00Z".into(), ..Builds::default() }
    }

    /// (passed, workflows) of each alert.
    fn said(a: &[Alert]) -> Vec<(bool, Vec<String>)> {
        a.iter().filter_map(|a| if let Alert::Build { ok, workflows, .. } = a { Some((*ok, workflows.clone())) } else { None }).collect()
    }

    #[test]
    fn answers_are_read() {
        let v = json!({"items": [{"id": 7, "number": 12, "title": "Fix login", "user": {"login": "omar"}, "html_url": "https://github.com/acme/app/pull/12", "repository_url": "https://api.github.com/repos/acme/app"}, {"title": "no id"}]});
        assert_eq!(parse_reviews(&v), Some(vec![review(7)]));
        assert_eq!(parse_reviews(&json!({"message": "Bad credentials"})), None);
        let one = |status: &str, conclusion: Value| {
            let v = json!({"workflow_runs": [{"id": 1, "run_attempt": 2, "name": "W1", "display_title": "Fix login", "head_branch": null, "head_sha": "a", "status": status, "conclusion": conclusion, "updated_at": "t", "html_url": "u"}]});
            let r = parse_runs(&v).unwrap().remove(0);
            assert_eq!((r.attempt, r.branch.as_str()), (2, ""), "a run may have no branch");
            r.outcome
        };
        assert_eq!(one("in_progress", Value::Null), Outcome::Running);
        assert_eq!(one("completed", json!("success")), Outcome::Passed);
        assert_eq!(one("completed", json!("timed_out")), Outcome::Failed);
        assert_eq!(one("completed", json!("cancelled")), Outcome::Other);
        assert_eq!(parse_repos(&json!({"repositories": [{"full_name": "a/b", "pushed_at": "t"}, {"full_name": "a/empty", "pushed_at": null}]})), Some(vec![("a/b".into(), "t".into())]));
    }

    #[test]
    fn a_review_is_told_once_until_asked_again() {
        let (a, told) = new_reviews(vec![review(1)], &[]);
        assert_eq!(a, vec![Alert::Review(review(1))]);
        assert_eq!(new_reviews(vec![review(1)], &told).0, vec![]);
        let (_, told) = new_reviews(vec![], &told);
        assert_eq!(new_reviews(vec![review(1)], &told).0.len(), 1, "reviewed, then asked for again");
        assert_eq!(new_reviews((1..=5).map(review).collect(), &[1]).0, vec![Alert::Reviews(4)], "many at once are one alert");
    }

    #[test]
    fn a_failure_is_told_at_once_and_a_pass_when_all_are_over() {
        let mut b = builds();
        assert!(b.news("acme/app", &[run(1, "a", Outcome::Passed), run(2, "a", Outcome::Running)]).is_empty(), "one still runs");
        let over = [run(1, "a", Outcome::Passed), run(2, "a", Outcome::Passed), run(3, "a", Outcome::Other)];
        assert_eq!(said(&b.news("acme/app", &over)), vec![(true, vec!["W1".into(), "W2".into()])], "one alert for the commit");
        assert!(b.news("acme/app", &over).is_empty(), "told");
        let failed = [run(4, "b", Outcome::Failed), run(5, "b", Outcome::Running), run(6, "b", Outcome::Passed)];
        assert_eq!(said(&b.news("acme/app", &failed)), vec![(false, vec!["W4".into()])]);
        assert!(b.news("acme/app", &failed).is_empty());
        let again = Run { attempt: 2, ..run(4, "b", Outcome::Passed) };
        assert_eq!(said(&b.news("acme/app", &[again, run(6, "b", Outcome::Passed)])), vec![(true, vec!["W4".into(), "W6".into()])], "run again, and fixed");
    }

    #[test]
    fn builds_from_before_are_old_news() {
        let mut b = Builds { since: "2026-12-28T10:00:01Z".into(), ..Builds::default() };
        assert!(b.news("acme/app", &[run(1, "a", Outcome::Failed), run(2, "b", Outcome::Passed)]).is_empty());
    }

    #[test]
    fn times_are_written_as_github_does() {
        assert_eq!(iso(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso(1_709_210_096), "2024-02-29T12:34:56Z");
        assert_eq!(iso(1_798_761_599), "2026-12-31T23:59:59Z");
    }

    #[test]
    fn the_switches_decide_what_shows() {
        let (all, passed) = (Settings::default(), Alert::Build { ok: true, id: 1, repo: String::new(), workflows: vec![], title: String::new(), branch: String::new(), url: String::new() });
        assert!(wanted(&passed, &all) && wanted(&Alert::Reviews(3), &all));
        assert!(!wanted(&passed, &Settings { github_passed: false, ..all.clone() }));
        assert!(!wanted(&Alert::Reviews(3), &Settings { github_reviews: false, ..all.clone() }));
        assert!(!wanted(&Alert::Reviews(3), &Settings { github_on: false, ..all }));
    }

    #[test]
    fn an_alert_is_a_notification_with_a_way_in() {
        let m = message(&Alert::Review(review(7)));
        assert_eq!((m.title.as_str(), m.text.as_str()), ("Review requested", "Fix login · #12 by omar"));
        assert!(!push_id_ok(&m.id), "no script can take its place");
        let mut live = LiveSet::default();
        let key = live_key(&m.id);
        live.apply(m, 1_000);
        let app = live.get(key).and_then(|i| i.app.clone()).unwrap();
        assert_eq!(app.sender(), "GitHub · app");
        assert_eq!(app.buttons[0].uri.as_deref(), Some("https://github.com/acme/app/pull/12"));
        assert!(live.expire(1_000 + ALERT_MS, None), "gone after its time");
        let odd = Review { url: "file:///c:/x.exe".into(), ..review(8) };
        assert!(message(&Alert::Review(odd)).app.unwrap().buttons.is_empty(), "only GitHub's pages open");
        let failed = Alert::Build { ok: false, id: 1, repo: "acme/app".into(), workflows: vec!["Tests".into(), "Lint".into()], title: "Fix login".into(), branch: "main".into(), url: "https://github.com/x".into() };
        assert_eq!(message(&failed).text, "Tests, Lint · Fix login · main");
    }
}
