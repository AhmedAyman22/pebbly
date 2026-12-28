//! GitLab alerts: a review requested from the user, a pipeline of theirs that failed or passed.
//! The pure part, on top of GitHub's (github.rs): what GitLab's answers say and how its alerts
//! read. gitlab_worker.rs signs in and asks.

use serde_json::Value;

use super::github::{message_from, Alert, Host, Outcome, Review, Run};
use super::live::LiveMsg;
use crate::settings::Settings;

/// Who the live set's items belong to.
pub const OWNER: &str = "gitlab";
/// The settings window's GitLab page.
pub const SETTINGS_PAGE: u8 = 25;

const GITLAB: Host = Host {
    owner: OWNER,
    name: "GitLab",
    web: "https://gitlab.com/",
    mark: '!',
    build: "Pipeline",
    reviews: "Merge requests waiting for you",
    reviews_page: "https://gitlab.com/dashboard/merge_requests",
};

fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

/// The to-do items asking for a review; `None` for an answer that isn't a list. The item's id
/// counts, not the merge request's: a review asked for again is a new item.
pub fn parse_reviews(v: &Value) -> Option<Vec<Review>> {
    let one = |i: &Value| {
        let mr = &i["target"];
        if mr["state"] != "opened" || mr["draft"] == true {
            return None;
        }
        Some(Review {
            id: i["id"].as_u64()?,
            number: mr["iid"].as_u64()?,
            title: text(&mr["title"]),
            author: text(&mr["author"]["username"]),
            repo: text(&i["project"]["path_with_namespace"]),
            url: text(&i["target_url"]),
        })
    };
    Some(v.as_array()?.iter().filter_map(one).collect())
}

/// The projects of the user's latest pushes, each once, the last pushed first.
pub fn parse_pushed(v: &Value) -> Option<Vec<u64>> {
    let mut ids = Vec::new();
    for id in v.as_array()?.iter().filter_map(|e| e["project_id"].as_u64()) {
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    Some(ids)
}

/// A project's pipelines; `None` for an answer that isn't a list. The list has no commit titles.
pub fn parse_pipelines(v: &Value) -> Option<Vec<Run>> {
    let one = |p: &Value| {
        let outcome = match p["status"].as_str()? {
            "success" => Outcome::Passed,
            "failed" => Outcome::Failed,
            // Waiting for someone's click, or ended without a result.
            "canceling" | "canceled" | "skipped" | "manual" | "scheduled" => Outcome::Other,
            _ => Outcome::Running,
        };
        let branch = text(&p["ref"]);
        // A merge request's own pipeline runs on "refs/merge-requests/12/head".
        let mr = branch.strip_prefix("refs/merge-requests/").and_then(|r| r.split('/').next()).map(|n| format!("!{n}"));
        Some(Run {
            id: p["id"].as_u64()?,
            // Retried, it keeps its id: one that failed may still pass.
            attempt: if outcome == Outcome::Passed { 2 } else { 1 },
            workflow: String::new(),
            title: String::new(),
            branch: mr.unwrap_or(branch),
            sha: text(&p["sha"]),
            outcome,
            updated: seconds(p["updated_at"].as_str().unwrap_or_default()),
            url: text(&p["web_url"]),
        })
    };
    Some(v.as_array()?.iter().filter_map(one).collect())
}

/// "2026-12-28T10:00:00.123Z" without the fraction, as `github::iso` writes a time.
fn seconds(t: &str) -> String {
    t.split_once('.').map_or_else(|| t.to_string(), |(t, _)| format!("{t}Z"))
}

/// "acme/app" of a pipeline's page.
pub fn project_of(url: &str) -> String {
    url.strip_prefix(GITLAB.web).and_then(|u| u.split_once("/-/")).map_or_else(String::new, |(p, _)| p.to_string())
}

/// The jobs that made a pipeline fail, by name.
pub fn parse_failed_jobs(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().filter(|j| j["allow_failure"] != true).filter_map(|j| j["name"].as_str().map(String::from)).take(3).collect()
}

/// Whether the settings let `a` show.
pub fn wanted(a: &Alert, s: &Settings) -> bool {
    s.gitlab_on
        && match a {
            Alert::Review(_) | Alert::Reviews(_) => s.gitlab_reviews,
            Alert::Build { ok, .. } => s.gitlab_builds && (!ok || s.gitlab_passed),
        }
}

pub fn message(a: &Alert) -> LiveMsg {
    message_from(a, &GITLAB)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activities::github::Builds;
    use serde_json::json;

    fn todo(id: u64, state: &str, draft: bool) -> Value {
        json!({"id": id, "project": {"path_with_namespace": "acme/web/app"}, "author": {"username": "mona"}, "target_url": "https://gitlab.com/acme/web/app/-/merge_requests/12",
            "target": {"iid": 12, "title": "Fix login", "state": state, "draft": draft, "author": {"username": "omar"}}})
    }

    fn pipeline(id: u64, status: &str, at: &str) -> Value {
        json!({"id": id, "status": status, "ref": "main", "sha": "a", "web_url": format!("https://gitlab.com/acme/app/-/pipelines/{id}"), "updated_at": at})
    }

    #[test]
    fn reviews_are_read_from_the_to_do_list() {
        let open = parse_reviews(&json!([todo(1, "opened", false), todo(2, "merged", false), todo(3, "opened", true), {"id": 4}])).unwrap();
        assert_eq!(open.iter().map(|r| r.id).collect::<Vec<_>>(), [1], "merged and draft ones wait for nobody");
        let m = message(&Alert::Review(open[0].clone()));
        assert_eq!((m.id.as_str(), m.title.as_str(), m.text.as_str()), ("app:gitlab:r1", "Review requested", "Fix login · !12 by omar"));
        let app = m.app.unwrap();
        assert_eq!((app.sender().as_str(), app.buttons[0].uri.as_deref()), ("GitLab · app", Some("https://gitlab.com/acme/web/app/-/merge_requests/12")));
        assert_eq!(parse_reviews(&json!({"message": "401 Unauthorized"})), None);
    }

    #[test]
    fn pushes_give_their_projects_once() {
        assert_eq!(parse_pushed(&json!([{"project_id": 5}, {"project_id": 7}, {"project_id": 5}, {}])), Some(vec![5, 7]));
        assert_eq!(parse_pushed(&json!({"error": "x"})), None);
    }

    #[test]
    fn pipelines_are_read() {
        let of = |status: &str| parse_pipelines(&json!([pipeline(1, status, "t")])).unwrap()[0].outcome;
        for s in ["created", "waiting_for_resource", "preparing", "waiting_for_callback", "pending", "running"] {
            assert_eq!(of(s), Outcome::Running, "{s}");
        }
        for s in ["canceling", "canceled", "skipped", "manual", "scheduled"] {
            assert_eq!(of(s), Outcome::Other, "{s}");
        }
        assert_eq!((of("success"), of("failed")), (Outcome::Passed, Outcome::Failed));
        let mr = json!([{"id": 1, "status": "failed", "ref": "refs/merge-requests/12/head", "sha": "a", "updated_at": "2026-12-28T10:00:00.169Z"}]);
        let run = parse_pipelines(&mr).unwrap().remove(0);
        assert_eq!((run.branch.as_str(), run.updated.as_str()), ("!12", "2026-12-28T10:00:00Z"));
        assert_eq!(project_of("https://gitlab.com/acme/web/app/-/pipelines/1"), "acme/web/app");
        assert_eq!(project_of("https://elsewhere.com/a/-/b"), "");
    }

    #[test]
    fn a_retried_pipeline_is_news_again() {
        let mut b = Builds::default();
        b.since = "2026-12-28T09:00:00Z".into();
        let mut news = |status: &str| {
            let runs = parse_pipelines(&json!([pipeline(1, status, "2026-12-28T10:00:00.1Z")])).unwrap();
            b.news("", &runs).iter().map(|a| matches!(a, Alert::Build { ok: true, .. })).collect::<Vec<_>>()
        };
        assert_eq!(news("failed"), [false]);
        assert!(news("failed").is_empty(), "told once");
        assert_eq!(news("success"), [true], "retried between two looks");
        assert!(news("success").is_empty());
        assert!(news("running").is_empty());
        assert_eq!(news("success"), [true], "and once more");
    }

    #[test]
    fn a_failed_pipeline_names_its_jobs() {
        let jobs = parse_failed_jobs(&json!([{"name": "test"}, {"name": "flaky", "allow_failure": true}, {"name": "lint", "allow_failure": false}]));
        assert_eq!(jobs, ["test", "lint"]);
        let mut a = Alert::Build { ok: false, id: 1, repo: "acme/app".into(), workflows: jobs, title: "Fix login".into(), branch: "main".into(), url: "https://gitlab.com/acme/app/-/pipelines/1".into() };
        let m = message(&a);
        assert_eq!((m.title.as_str(), m.text.as_str()), ("Pipeline failed", "test, lint · Fix login · main"));
        if let Alert::Build { workflows, title, url, .. } = &mut a {
            (*workflows, *title, *url) = (vec![], String::new(), "https://gitlab.com.evil.example/x".into());
        }
        let m = message(&a);
        assert_eq!(m.text, "main", "what GitLab didn't say leaves no gap");
        assert!(m.app.unwrap().buttons.is_empty(), "only GitLab's pages open");
    }

    #[test]
    fn the_switches_decide_what_shows() {
        let all = Settings::default();
        let passed = Alert::Build { ok: true, id: 1, repo: String::new(), workflows: vec![], title: String::new(), branch: String::new(), url: String::new() };
        assert!(wanted(&passed, &all) && wanted(&Alert::Reviews(3), &all));
        assert!(!wanted(&passed, &Settings { gitlab_passed: false, ..all.clone() }));
        assert!(!wanted(&Alert::Reviews(3), &Settings { gitlab_reviews: false, ..all.clone() }));
        assert!(!wanted(&Alert::Reviews(3), &Settings { gitlab_on: false, ..all.clone() }));
        assert!(wanted(&passed, &Settings { github_on: false, ..all }), "GitHub's switch is its own");
    }
}
