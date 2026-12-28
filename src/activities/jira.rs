//! Jira's side of things without the network: what its answers mean, what an edit sends, the
//! description's text in and out of Jira's own document format. jira_worker.rs asks.

use serde_json::{json, Value};

/// The open tasks assigned to the account, the last changed first.
pub const MY_TASKS_JQL: &str = "assignee = currentUser() AND statusCategory != Done ORDER BY updated DESC";

/// A status' column, whatever the team calls the status itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Category {
    ToDo,
    Doing,
    Done,
}

/// A task in the list, and the one being worked on.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Task {
    /// "PB-12"
    pub key: String,
    pub title: String,
    pub status: String,
    pub category: Category,
    /// Its page in the browser.
    pub url: String,
}

/// Something Jira lets the user pick (a priority, a status to move to), by its id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub id: String,
    pub name: String,
}

/// What can be changed, as Jira says for this task and this account.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Can {
    pub title: bool,
    pub description: bool,
    pub priority: bool,
    pub due: bool,
}

/// A task with its details.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Issue {
    pub task: Task,
    pub priority: Option<Choice>,
    /// "2026-12-31"
    pub due: Option<String>,
    pub description: String,
    /// The description is text alone: saved from here it loses nothing.
    pub plain: bool,
    /// The statuses it can move to now (each a transition's id).
    pub moves: Vec<Choice>,
    pub priorities: Vec<Choice>,
    pub can: Can,
}

/// One change to a task's fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Edit {
    Title(String),
    Description(String),
    Priority(Choice),
    Due(Option<String>),
}

impl Edit {
    /// The body of `PUT issue/{key}`.
    pub fn body(&self) -> Value {
        let fields = match self {
            Edit::Title(t) => json!({ "summary": t }),
            Edit::Description(t) if t.trim().is_empty() => json!({ "description": null }),
            Edit::Description(t) => json!({ "description": document(t) }),
            Edit::Priority(p) => json!({ "priority": { "id": p.id } }),
            Edit::Due(d) => json!({ "duedate": d }),
        };
        json!({ "fields": fields })
    }
}

/// `https://name.atlassian.net` from what people type: the name alone, the address, a task's link.
pub fn site_url(typed: &str) -> Option<String> {
    let t = typed.trim().to_lowercase();
    if t.starts_with("http://") {
        return None;
    }
    let host = t.trim_start_matches("https://").split(['/', '?', '#']).next()?;
    let name = host.strip_suffix(".atlassian.net").unwrap_or(host);
    let ok = !name.is_empty() && !name.starts_with('-') && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    ok.then(|| format!("https://{name}.atlassian.net"))
}

fn text(v: &Value) -> Option<String> {
    v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from)
}

fn category(status: &Value) -> Category {
    match status["statusCategory"]["key"].as_str() {
        Some("done") => Category::Done,
        Some("indeterminate") => Category::Doing,
        _ => Category::ToDo,
    }
}

pub fn parse_task(v: &Value, site: &str) -> Option<Task> {
    let (key, f) = (text(&v["key"])?, &v["fields"]);
    Some(Task {
        title: text(&f["summary"]).unwrap_or_else(|| key.clone()),
        status: text(&f["status"]["name"]).unwrap_or_default(),
        category: category(&f["status"]),
        url: format!("{site}/browse/{key}"),
        key,
    })
}

/// The tasks of a search's answer.
pub fn parse_tasks(v: &Value, site: &str) -> Option<Vec<Task>> {
    Some(v["issues"].as_array()?.iter().filter_map(|i| parse_task(i, site)).collect())
}

fn choice(v: &Value) -> Option<Choice> {
    Some(Choice { id: text(&v["id"])?, name: text(&v["name"])? })
}

/// `GET issue/{key}?expand=transitions,editmeta`'s answer.
pub fn parse_issue(v: &Value, site: &str) -> Option<Issue> {
    let (task, f, meta) = (parse_task(v, site)?, &v["fields"], &v["editmeta"]["fields"]);
    let settable = |name: &str| {
        let field = &meta[name];
        field.is_object() && field["operations"].as_array().is_none_or(|o| o.iter().any(|x| x == "set"))
    };
    let (description, plain) = plain_text(&f["description"]);
    let moves = v["transitions"].as_array().map(Vec::as_slice).unwrap_or_default().iter().filter_map(|t| {
        let (id, own) = (text(&t["id"])?, text(&t["name"])?);
        // The status it leads to; two ways to the same one are told apart by their own names.
        Some(Choice { id, name: text(&t["to"]["name"]).unwrap_or(own) })
    });
    let mut moves: Vec<Choice> = moves.collect();
    let names: Vec<String> = moves.iter().map(|m| m.name.clone()).collect();
    for m in moves.iter_mut().filter(|m| names.iter().filter(|n| **n == m.name).count() > 1) {
        let own = v["transitions"].as_array().and_then(|t| t.iter().find(|t| t["id"] == m.id.as_str())).and_then(|t| text(&t["name"]));
        if let Some(own) = own.filter(|own| *own != m.name) {
            m.name = format!("{} ({own})", m.name);
        }
    }
    Some(Issue {
        task,
        priority: choice(&f["priority"]),
        due: text(&f["duedate"]),
        // Longer than the card's field holds: it would be saved cut.
        plain: plain && description.chars().count() <= super::question::MAX_QUESTION,
        description,
        moves,
        priorities: meta["priority"]["allowedValues"].as_array().map(Vec::as_slice).unwrap_or_default().iter().filter_map(choice).collect(),
        can: Can { title: settable("summary"), description: settable("description"), priority: settable("priority"), due: settable("duedate") },
    })
}

/// Lines of text as an Atlassian document, a paragraph each.
pub fn document(text: &str) -> Value {
    let paragraph = |line: &str| match line {
        "" => json!({ "type": "paragraph" }),
        l => json!({ "type": "paragraph", "content": [{ "type": "text", "text": l }] }),
    };
    json!({ "type": "doc", "version": 1, "content": text.trim_end().lines().map(paragraph).collect::<Vec<_>>() })
}

/// An Atlassian document's text, and whether text is all it has (no formatting, lists, mentions,
/// pictures).
pub fn plain_text(doc: &Value) -> (String, bool) {
    if doc.is_null() {
        return (String::new(), true);
    }
    let (mut out, mut plain) = (String::new(), doc["type"] == "doc");
    for (i, block) in doc["content"].as_array().map(Vec::as_slice).unwrap_or_default().iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        plain &= block["type"] == "paragraph" && block["marks"].is_null();
        inline(block, &mut out, &mut plain);
    }
    (out.trim_end().to_string(), plain)
}

fn inline(node: &Value, out: &mut String, plain: &mut bool) {
    for n in node["content"].as_array().map(Vec::as_slice).unwrap_or_default() {
        match n["type"].as_str() {
            Some("text") => {
                *plain &= n["marks"].as_array().is_none_or(Vec::is_empty);
                out.push_str(n["text"].as_str().unwrap_or_default());
            }
            Some("hardBreak") => out.push('\n'),
            kind => {
                *plain = false;
                match kind {
                    Some("mention" | "emoji" | "status") => out.push_str(n["attrs"]["text"].as_str().unwrap_or_default()),
                    Some("inlineCard") => out.push_str(n["attrs"]["url"].as_str().unwrap_or_default()),
                    _ => {
                        if !out.is_empty() && !out.ends_with('\n') {
                            out.push('\n');
                        }
                        inline(n, out, plain);
                    }
                }
            }
        }
    }
}

/// What Jira says went wrong, in its own words.
pub fn error_text(v: &Value) -> Option<String> {
    let general = v["errorMessages"].as_array().map(Vec::as_slice).unwrap_or_default().iter().filter_map(text);
    let fields = v["errors"].as_object().into_iter().flat_map(|o| o.values()).filter_map(text);
    let all: Vec<String> = general.chain(fields).collect();
    if all.is_empty() { text(&v["message"]) } else { Some(all.join(" ")) }
}

/// A day as Jira writes it, `days` since 1970.
pub fn date(days: i64) -> String {
    let (y, m, d) = super::football::civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotADate;

/// A due date as typed: "2026-12-31", "today", "tomorrow", a weekday (the next one), or
/// nothing for none. `today`: days since 1970.
pub fn parse_due(typed: &str, today: i64) -> Result<Option<String>, NotADate> {
    let t = typed.trim().to_lowercase();
    match t.as_str() {
        "" => return Ok(None),
        "today" => return Ok(Some(date(today))),
        "tomorrow" => return Ok(Some(date(today + 1))),
        _ => {}
    }
    // 1970-01-01 was a Thursday.
    const DAYS: [&str; 7] = ["thursday", "friday", "saturday", "sunday", "monday", "tuesday", "wednesday"];
    if let Some(i) = DAYS.iter().position(|d| t.len() >= 3 && d.starts_with(&t)) {
        let ahead = (i as i64 - today).rem_euclid(7);
        return Ok(Some(date(today + if ahead == 0 { 7 } else { ahead })));
    }
    let parts: Vec<i64> = t.split('-').map(str::parse).collect::<Result<_, _>>().map_err(|_| NotADate)?;
    let [y, m, d] = parts[..] else { return Err(NotADate) };
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let last = match m {
        2 => 28 + leap as i64,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return Err(NotADate),
    };
    if !(1970..=9999).contains(&y) || !(1..=last).contains(&d) {
        return Err(NotADate);
    }
    Ok(Some(format!("{y:04}-{m:02}-{d:02}")))
}

/// "2026-12-31" as the card says it: "Today", "31 Dec", "31 Dec 2027", and whether it's past.
pub fn due_text(due: &str, today: i64) -> (String, bool) {
    let late = due < date(today).as_str();
    let parts: Vec<&str> = due.split('-').collect();
    let words = match parts[..] {
        _ if due == date(today) => "Today".to_string(),
        _ if due == date(today + 1) => "Tomorrow".to_string(),
        _ if due == date(today - 1) => "Yesterday".to_string(),
        [y, m, d] => {
            const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
            let month = m.parse::<usize>().ok().and_then(|m| MONTHS.get(m.wrapping_sub(1))).copied().unwrap_or(m);
            let day = d.trim_start_matches('0');
            if date(today).starts_with(y) { format!("{day} {month}") } else { format!("{day} {month} {y}") }
        }
        _ => due.to_string(),
    };
    (words, late)
}

/// Lists show this many rows at once.
pub const VISIBLE_ROWS: usize = 5;

pub fn clamp_rows(scroll: i32, rows: usize) -> usize {
    scroll.clamp(0, rows.saturating_sub(VISIBLE_ROWS) as i32) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    const SITE: &str = "https://pebbly.atlassian.net";
    /// 2026-12-28, a Monday.
    const TODAY: i64 = 20_815;

    #[test]
    fn a_site_is_read_from_what_people_type() {
        for typed in ["pebbly", " Pebbly.atlassian.net ", "https://pebbly.atlassian.net/", "https://pebbly.atlassian.net/browse/PB-12?x=1"] {
            assert_eq!(site_url(typed).as_deref(), Some(SITE), "{typed}");
        }
        for typed in ["", "http://pebbly.atlassian.net", "jira.example.com", "https://evil.com/pebbly.atlassian.net", "a@evil.com", "pebbly.atlassian.net.evil.com"] {
            assert_eq!(site_url(typed), None, "{typed}: the token goes to Atlassian alone");
        }
    }

    fn issue_json() -> Value {
        json!({
            "key": "PB-12",
            "fields": {
                "summary": "Fix login",
                "status": { "name": "In Review", "statusCategory": { "key": "indeterminate" } },
                "priority": { "id": "2", "name": "High" },
                "duedate": "2026-12-31",
                "description": { "type": "doc", "version": 1, "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "It fails." }] }] }
            },
            "transitions": [
                { "id": "11", "name": "Reject", "to": { "name": "To Do" } },
                { "id": "21", "name": "Ship", "to": { "name": "Done" } },
                { "id": "31", "name": "Won't do", "to": { "name": "Done" } }
            ],
            "editmeta": { "fields": {
                "summary": { "operations": ["set"] },
                "description": { "operations": ["set"] },
                "priority": { "operations": ["set"], "allowedValues": [{ "id": "1", "name": "Highest" }, { "id": "2", "name": "High" }] },
                "labels": { "operations": ["add", "set", "remove"] }
            } }
        })
    }

    #[test]
    fn a_task_comes_with_what_can_change() {
        let i = parse_issue(&issue_json(), SITE).unwrap();
        assert_eq!((i.task.key.as_str(), i.task.title.as_str(), i.task.category), ("PB-12", "Fix login", Category::Doing));
        assert_eq!(i.task.url, "https://pebbly.atlassian.net/browse/PB-12");
        assert_eq!((i.description.as_str(), i.plain, i.due.as_deref()), ("It fails.", true, Some("2026-12-31")));
        assert_eq!(i.moves.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["To Do", "Done (Ship)", "Done (Won't do)"], "two ways to Done are told apart");
        assert_eq!(i.priorities.len(), 2);
        assert_eq!(i.can, Can { title: true, description: true, priority: true, due: false }, "this screen has no due date");
        let mut long = issue_json();
        long["fields"]["description"] = document(&"x".repeat(5000));
        assert!(!parse_issue(&long, SITE).unwrap().plain, "too long for the field: never saved cut");
    }

    #[test]
    fn a_list_skips_what_it_cannot_read() {
        let v = json!({ "issues": [issue_json(), {}, { "key": "PB-3", "fields": {} }] });
        let tasks = parse_tasks(&v, SITE).unwrap();
        assert_eq!(tasks.iter().map(|t| (t.key.as_str(), t.title.as_str())).collect::<Vec<_>>(), [("PB-12", "Fix login"), ("PB-3", "PB-3")]);
        assert_eq!(parse_tasks(&json!({}), SITE), None);
    }

    #[test]
    fn plain_text_goes_there_and_back() {
        for t in ["one", "one\ntwo", "one\n\nthree  spaced", "\nafter an empty line"] {
            assert_eq!(plain_text(&document(t)), (t.to_string(), true), "{t:?}");
        }
        assert_eq!(plain_text(&Value::Null), (String::new(), true));
    }

    #[test]
    fn formatting_is_noticed() {
        let doc = |content: Value| json!({ "type": "doc", "version": 1, "content": content });
        let bold = doc(json!([{ "type": "paragraph", "content": [{ "type": "text", "text": "a" }, { "type": "text", "text": "b", "marks": [{ "type": "strong" }] }] }]));
        assert_eq!(plain_text(&bold), ("ab".into(), false));
        let item = |t: &str| json!({ "type": "listItem", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": t }] }] });
        let list = doc(json!([{ "type": "bulletList", "content": [item("one"), item("two")] }]));
        assert_eq!(plain_text(&list), ("one\ntwo".into(), false));
        let mention = doc(json!([{ "type": "paragraph", "content": [{ "type": "mention", "attrs": { "text": "@Omar" } }] }]));
        assert_eq!(plain_text(&mention), ("@Omar".into(), false));
        let picture = doc(json!([{ "type": "mediaSingle", "content": [{ "type": "media" }] }]));
        assert!(!plain_text(&picture).1);
        let broken = doc(json!([{ "type": "paragraph", "content": [{ "type": "text", "text": "a" }, { "type": "hardBreak" }, { "type": "text", "text": "b" }] }]));
        assert_eq!(plain_text(&broken), ("a\nb".into(), true));
    }

    #[test]
    fn an_edit_names_its_field_alone() {
        assert_eq!(Edit::Title("New".into()).body(), json!({ "fields": { "summary": "New" } }));
        assert_eq!(Edit::Due(None).body(), json!({ "fields": { "duedate": null } }));
        assert_eq!(Edit::Priority(Choice { id: "2".into(), name: "High".into() }).body(), json!({ "fields": { "priority": { "id": "2" } } }));
        assert_eq!(Edit::Description(" ".into()).body(), json!({ "fields": { "description": null } }));
    }

    #[test]
    fn due_dates_as_typed_and_as_said() {
        assert_eq!(date(TODAY), "2026-12-28");
        let due = |t: &str| parse_due(t, TODAY).map(|d| d.unwrap_or_default());
        assert_eq!(due("2027-1-5"), Ok("2027-01-05".into()));
        assert_eq!((due("today"), due(" Tomorrow ")), (Ok("2026-12-28".into()), Ok("2026-12-29".into())));
        assert_eq!((due("thu"), due("monday")), (Ok("2026-12-31".into()), Ok("2027-01-04".into())), "a weekday is the next one");
        assert_eq!(due(""), Ok(String::new()));
        for wrong in ["2026-02-29", "2026-13-01", "31", "soon", "1-2-3-4"] {
            assert_eq!(due(wrong), Err(NotADate), "{wrong}");
        }
        assert_eq!(due("2028-02-29"), Ok("2028-02-29".into()));
        assert_eq!(due_text("2026-12-28", TODAY), ("Today".into(), false));
        assert_eq!(due_text("2026-12-05", TODAY), ("5 Dec".into(), true));
        assert_eq!(due_text("2027-01-05", TODAY), ("5 Jan 2027".into(), false));
    }

    #[test]
    fn jira_explains_itself() {
        assert_eq!(error_text(&json!({ "errorMessages": [], "errors": { "duedate": "Not a date." } })).as_deref(), Some("Not a date."));
        assert_eq!(error_text(&json!({ "errorMessages": ["No."], "errors": {} })).as_deref(), Some("No."));
        assert_eq!(error_text(&json!({ "code": 401, "message": "Unauthorized; scope does not match" })).as_deref(), Some("Unauthorized; scope does not match"));
        assert_eq!(error_text(&Value::Null), None);
    }
}
