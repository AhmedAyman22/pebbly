//! Jira in the app: the task being worked on (kept over restarts), the card's pages, what is
//! typed into them, and how its changes went.

use super::*;
use crate::activities::jira::{clamp_rows, date, due_text, parse_due, Edit, Issue, Task};
use crate::activities::jira_worker::{Account, Change, JiraBox, JiraMailbox, JiraWorker, Job};
use crate::activities::question::MAX_QUESTION;
use crate::render::card::{JiraAction, JiraBody, JiraCard, JiraRow};

/// Jira is looked at again this often, and when the card opens (not twice in `LOOK_AGAIN_MS`).
const POLL_MS: u64 = 5 * 60_000;
const LOOK_AGAIN_MS: u64 = 10_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Page {
    /// The task being worked on; without one, the list.
    #[default]
    Home,
    Tasks,
    Status,
    Priority,
    Text,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum What {
    Title,
    Description,
    Due,
    Comment,
}

/// Words typed for a task and not saved yet; they outlive the card closing.
struct Draft {
    key: String,
    what: What,
    field: Field,
    /// The text it began as.
    was: String,
}

/// What jira.json keeps.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Kept {
    task: Option<Task>,
}

pub(super) struct Jira {
    worker: JiraWorker,
    mailbox: JiraMailbox,
    seen: JiraBox,
    kept: Kept,
    page: Page,
    scroll: usize,
    draft: Option<Draft>,
    /// The change on its way, by its number.
    sending: Option<u32>,
    sent: u32,
    /// What went wrong last, until the next step.
    wrong: Option<String>,
    polled_ms: Option<u64>,
}

fn kept_path() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join(crate::DIR).join("jira.json")
}

/// Days since 1970, here.
fn today() -> i64 {
    (unix_now() + tz_offset_s()).div_euclid(86_400)
}

impl Jira {
    pub(super) fn start() -> Self {
        let mailbox = JiraMailbox::default();
        let worker = JiraWorker::start(mailbox.clone(), crate::platform::windows::post_jira);
        let kept = std::fs::read(kept_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Jira { worker, mailbox, seen: JiraBox::default(), kept, page: Page::Home, scroll: 0, draft: None, sending: None, sent: 0, wrong: None, polled_ms: None }
    }

    fn keep(&self) {
        let path = kept_path();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Err(e) = serde_json::to_vec(&self.kept).map_err(std::io::Error::other).and_then(|b| std::fs::write(&path, b)) {
            log(&format!("jira: jira.json: {e}"));
        }
    }

    fn work_on(&mut self, task: Option<Task>) {
        if self.kept.task != task {
            self.kept.task = task;
            self.keep();
        }
    }

    /// The details of the task being worked on, once they came.
    fn issue(&self) -> Option<&Issue> {
        let key = &self.kept.task.as_ref()?.key;
        self.seen.issue.as_ref().filter(|i| i.task.key == *key)
    }

    fn look(&mut self, now: u64) {
        self.polled_ms = Some(now);
        self.worker.send(Job::Refresh(self.kept.task.as_ref().map(|t| t.key.clone())));
    }

    fn change(&mut self, key: String, change: Change) {
        self.sent += 1;
        self.sending = Some(self.sent);
        self.wrong = None;
        self.worker.send(Job::Change(self.sent, key, change));
    }

    /// The page on show: the list stands in for a task there isn't.
    fn page(&self) -> Page {
        if self.kept.task.is_none() || self.signed_out() { Page::Tasks } else { self.page }
    }

    fn signed_out(&self) -> bool {
        settings::current().jira_signed_in == 0 || self.seen.account == Account::SignedOut
    }
}

fn jira_on() -> bool {
    let s = settings::current();
    s.enabled && s.jira_on
}

impl App {
    /// The open tasks assigned to the user, the last changed first; `None` while Jira is off,
    /// signed out or hasn't answered yet.
    pub(super) fn jira_tasks(&self) -> Option<&[Task]> {
        let signed_in = jira_on() && !self.jira.signed_out() && self.jira.seen.account == Account::SignedIn;
        self.jira.seen.tasks.as_deref().filter(|_| signed_in)
    }

    pub(super) fn jira_changed(&mut self, old: &Settings, new: &Settings) {
        if (old.jira_on, old.jira_signed_in) == (new.jira_on, new.jira_signed_in) {
            return;
        }
        // Another account's tasks aren't this one's.
        self.jira.worker.send(Job::Clear);
        self.jira.seen = JiraBox::default();
        self.jira.polled_ms = None;
        self.jira.wrong = None;
        if new.jira_signed_in == 0 {
            self.jira.work_on(None);
            self.jira.draft = None;
        }
    }

    /// Looks at Jira when it's time to: called with every refresh.
    pub(super) fn tick_jira(&mut self, now: u64) {
        if jira_on() && !self.jira.signed_out() && self.jira.polled_ms.is_none_or(|at| now.saturating_sub(at) >= POLL_MS) {
            self.jira.look(now);
        }
    }

    pub(super) fn jira_wake_in(&self, now: u64) -> Option<u64> {
        let at = self.jira.polled_ms.filter(|_| jira_on() && !self.jira.signed_out())?;
        Some((at + POLL_MS).saturating_sub(now) + 5)
    }

    /// The worker's answer.
    pub(super) fn take_jira(&mut self) -> Result<()> {
        let done = match self.jira.mailbox.lock() {
            Ok(mut b) => {
                let done = std::mem::take(&mut b.done);
                self.jira.seen = b.clone();
                done
            }
            Err(_) => return Ok(()),
        };
        for (n, went) in done {
            if self.jira.sending != Some(n) {
                continue;
            }
            self.jira.sending = None;
            match went {
                Ok(()) if self.jira.page == Page::Text => {
                    self.jira.draft = None;
                    self.jira_page(Page::Home);
                }
                Ok(()) => {}
                Err(e) => self.jira.wrong = Some(e.text()),
            }
        }
        // The task's name and status as they are now, from whichever answer has them.
        if let Some(key) = self.jira.kept.task.as_ref().map(|t| t.key.clone()) {
            let fresh = self.jira.issue().map(|i| i.task.clone()).or_else(|| self.jira_tasks().and_then(|t| t.iter().find(|t| t.key == key).cloned()));
            if fresh.is_some() {
                self.jira.work_on(fresh);
            }
        }
        self.refresh()
    }

    // ---- the card -----------------------------------------------------------------------------

    pub(super) fn open_jira(&mut self) -> Result<()> {
        self.toggle_card(OpenCard::Activity(ActivityKind::Jira), false)
    }

    /// The card is about to open: what it shows is looked at again.
    pub(super) fn jira_opening(&mut self) {
        let now = now_ms();
        if jira_on() && !self.jira.signed_out() && self.jira.polled_ms.is_none_or(|at| now.saturating_sub(at) >= LOOK_AGAIN_MS) {
            self.jira.look(now);
        }
    }

    /// Whether the card has the keyboard.
    pub(super) fn jira_typing(&self) -> bool {
        self.jira.page == Page::Text && self.open == Some(OpenCard::Activity(ActivityKind::Jira))
    }

    fn jira_page(&mut self, page: Page) {
        let typing = self.jira.page == Page::Text;
        self.jira.page = page;
        self.jira.scroll = 0;
        if typing != (page == Page::Text) {
            self.ui.card_window.set_focusable(!typing);
            if typing {
                unsafe {
                    let _ = KillTimer(Some(self.main.hwnd), TIMER_CARET);
                }
            } else {
                self.disarm_leave();
                self.jira_caret();
            }
        }
    }

    fn jira_caret(&mut self) {
        self.question_caret = true;
        unsafe { SetTimer(Some(self.main.hwnd), TIMER_CARET, CARET_BLINK_MS, None) };
    }

    /// The card closing: back to its first page; words not saved wait for the same edit.
    pub(super) fn leave_jira(&mut self) {
        self.jira_page(Page::Home);
        self.jira.wrong = None;
    }

    fn jira_write(&mut self, what: What) {
        let Some(key) = self.jira.kept.task.as_ref().map(|t| t.key.clone()) else { return };
        let was = match (what, self.jira.issue()) {
            (What::Comment, _) => String::new(),
            (_, None) => return,
            (What::Title, Some(i)) => i.task.title.clone(),
            (What::Description, Some(i)) => i.description.clone(),
            (What::Due, Some(i)) => i.due.clone().unwrap_or_default(),
        };
        // Words left behind come back, unless the task moved on under them.
        if !self.jira.draft.as_ref().is_some_and(|d| (&d.key, d.what, &d.was) == (&key, what, &was)) {
            let mut field = Field::default();
            field.text.clone_from(&was);
            self.jira.draft = Some(Draft { key, what, field, was });
        }
        self.jira_page(Page::Text);
    }

    fn jira_save(&mut self) {
        let Some(d) = self.jira.draft.as_ref().filter(|_| self.jira.sending.is_none()) else { return };
        let text = d.field.text.trim_end().to_string();
        let change = match d.what {
            _ if text == d.was => None,
            What::Title if text.trim().is_empty() => {
                self.jira.wrong = Some("A task needs a title".into());
                return;
            }
            What::Title => Some(Change::Edit(Edit::Title(text.trim().into()), Some(d.was.clone()))),
            What::Description => Some(Change::Edit(Edit::Description(text), Some(d.was.clone()))),
            What::Comment => Some(Change::Comment(text)),
            What::Due => match parse_due(&text, today()) {
                Ok(due) if due.as_deref().unwrap_or_default() == d.was => None,
                Ok(due) => Some(Change::Edit(Edit::Due(due), None)),
                Err(()) => {
                    self.jira.wrong = Some("Type a date like 2026-12-31, or \"friday\"".into());
                    return;
                }
            },
        };
        match change {
            Some(c) => {
                let key = d.key.clone();
                self.jira.change(key, c);
            }
            // Nothing new to say.
            None => {
                self.jira.draft = None;
                self.jira_page(Page::Home);
            }
        }
    }

    /// A character typed into the card's text: Enter saves (in a longer text, Shift or Ctrl and
    /// Enter start a line), Esc goes back.
    pub(super) fn jira_key(&mut self, unit: u16) -> Result<()> {
        if self.jira.sending.is_some() {
            return Ok(());
        }
        let Some(d) = self.jira.draft.as_mut() else { return Ok(()) };
        let long = matches!(d.what, What::Description | What::Comment);
        let shift = unsafe { GetAsyncKeyState(windows::Win32::UI::Input::KeyboardAndMouse::VK_SHIFT.0 as i32) } as u16 & 0x8000 != 0;
        if long && (unit == 0x0A || unit == 0x0D && shift) {
            if d.field.text.chars().count() < MAX_QUESTION {
                d.field.text.push('\n');
            }
        } else {
            match d.field.key(unit) {
                FieldEdit::Changed => {}
                FieldEdit::Submit => {
                    self.jira_save();
                    return self.refresh();
                }
                FieldEdit::Close => return self.act_jira(JiraAction::Back),
                FieldEdit::Paste => {
                    if let Some(text) = crate::platform::clipboard::get_text(self.main.hwnd) {
                        // A longer text keeps its lines.
                        for (i, line) in text.lines().enumerate() {
                            if i > 0 && long && d.field.text.chars().count() < MAX_QUESTION {
                                d.field.text.push('\n');
                            } else if i > 0 {
                                d.field.insert(" ");
                            }
                            d.field.insert(line);
                        }
                    }
                }
                FieldEdit::None => return Ok(()),
            }
        }
        self.jira.wrong = None;
        self.jira_caret();
        self.refresh()
    }

    pub(super) fn act_jira(&mut self, action: JiraAction) -> Result<()> {
        self.jira.wrong = None;
        match action {
            JiraAction::Back => {
                let page = if self.jira.page() == Page::Home { Page::Tasks } else { Page::Home };
                if self.jira.page == Page::Text {
                    self.jira.draft = None;
                    // (Its answer no longer has a page to close.)
                    self.jira.sending = None;
                }
                self.jira_page(page);
            }
            JiraAction::Pick(i) => {
                if let Some(task) = self.jira_tasks().and_then(|t| t.get(i)).cloned() {
                    self.jira.worker.send(Job::Open(task.key.clone()));
                    self.jira.work_on(Some(task));
                    self.jira_page(Page::Home);
                }
            }
            JiraAction::PutDown => {
                self.jira.work_on(None);
                self.jira_page(Page::Home);
            }
            JiraAction::Status => self.jira_page(Page::Status),
            JiraAction::Priority => self.jira_page(Page::Priority),
            JiraAction::Title => self.jira_write(What::Title),
            JiraAction::Due => self.jira_write(What::Due),
            JiraAction::Comment => self.jira_write(What::Comment),
            JiraAction::Description if self.jira.issue().is_some_and(|i| i.plain) => self.jira_write(What::Description),
            // With formatting (or too long) it would come back damaged: Jira's own editor.
            JiraAction::Description | JiraAction::Browse => {
                if let Some(t) = &self.jira.kept.task {
                    open_url(&t.url);
                }
                return self.close_card();
            }
            JiraAction::Choose(i) => {
                let picked = self.jira.issue().and_then(|issue| {
                    let change = match self.jira.page {
                        Page::Status => Change::Move(issue.moves.get(i)?.id.clone()),
                        _ => Change::Edit(Edit::Priority(issue.priorities.get(i)?.clone()), None),
                    };
                    Some((issue.task.key.clone(), change))
                });
                if let (Some((key, change)), None) = (picked, self.jira.sending) {
                    self.jira.change(key, change);
                }
                self.jira_page(Page::Home);
            }
            JiraAction::DueIn(days) => {
                if let Some(d) = self.jira.draft.as_mut().filter(|_| self.jira.sending.is_none()) {
                    d.field.text = days.map(|n| date(today() + n)).unwrap_or_default();
                    self.jira_save();
                }
            }
            JiraAction::Save => self.jira_save(),
            JiraAction::Settings => {
                open_settings_at(Some(crate::activities::settings_page_for(ActivityKind::Jira)));
                return self.close_card();
            }
        }
        self.refresh()
    }

    /// The wheel over the card scrolls a list; a page that is being typed on or chosen from stays.
    /// `false`: the wheel goes on to the next activity.
    pub(super) fn jira_wheel(&mut self, notches: i32) -> bool {
        let rows = match self.jira.page() {
            Page::Home => return false,
            Page::Tasks => self.jira_tasks().map_or(0, <[_]>::len),
            Page::Status => self.jira.issue().map_or(0, |i| i.moves.len()),
            Page::Priority => self.jira.issue().map_or(0, |i| i.priorities.len()),
            Page::Text => 0,
        };
        self.jira.scroll = clamp_rows(self.jira.scroll as i32 - notches, rows);
        true
    }

    // ---- what shows ---------------------------------------------------------------------------

    pub(super) fn jira_presence(&self) -> Option<Presence> {
        let shows = jira_on() && settings::current().jira_pill && !self.jira.signed_out() && (self.jira.kept.task.is_some() || self.jira_tasks().is_some_and(|t| !t.is_empty()));
        shows.then_some(Presence { kind: ActivityKind::Jira, state: PresenceState::Resting, changed_ms: 0 })
    }

    pub(super) fn jira_pill(&self) -> PillContent {
        match &self.jira.kept.task {
            Some(t) => PillContent::Jira { head: t.key.clone(), detail: t.title.clone() },
            None => PillContent::Jira { head: "Jira".into(), detail: "pick a task".into() },
        }
    }

    pub(super) fn jira_card(&self) -> Option<JiraCard> {
        if !jira_on() {
            return None;
        }
        let j = &self.jira;
        let problem = j.wrong.clone().or_else(|| j.seen.problem.as_ref().map(|p| p.text())).filter(|_| !j.signed_out());
        let (sub, wrong) = match problem {
            _ if j.sending.is_some() => ("Saving…".to_string(), false),
            Some(p) => (p, true),
            None => (String::new(), false),
        };
        let or = |usual: &str| if sub.is_empty() { usual.to_string() } else { sub.clone() };
        let task = j.kept.task.as_ref();
        let page = j.page();
        let card = |title: &str, usual: &str, body| Some(JiraCard { title: title.into(), sub: or(usual), wrong, back: page != Page::Tasks || task.is_some() && !j.signed_out(), body });
        let key = task.map_or("", |t| t.key.as_str());
        match (page, task, j.issue()) {
            (Page::Status, _, Some(i)) => {
                let rows = i.moves.iter().map(|m| (m.name.clone(), false)).collect();
                card("Move to", &format!("{key} · now {}", i.task.status), JiraBody::Choices { rows, scroll: j.scroll, note: "Jira offers no other status from here.".into() })
            }
            (Page::Priority, _, Some(i)) => {
                let rows = i.priorities.iter().map(|p| (p.name.clone(), i.priority.as_ref() == Some(p))).collect();
                card("Priority", key, JiraBody::Choices { rows, scroll: j.scroll, note: "Jira offers no priorities for this task.".into() })
            }
            (Page::Text, _, _) if j.draft.is_some() => {
                let d = j.draft.as_ref()?;
                let (title, placeholder) = match d.what {
                    What::Title => ("Title", "What is to be done"),
                    What::Description => ("Description", "Describe the task…"),
                    What::Due => ("Due date", "2026-12-31, or friday"),
                    What::Comment => ("Comment", "Say something to the team…"),
                };
                let long = matches!(d.what, What::Description | What::Comment);
                let hint = if long { " · Shift+Enter for a new line" } else { " · Enter to save" };
                let chips = match d.what {
                    What::Due => vec![("Today", JiraAction::DueIn(Some(0))), ("Tomorrow", JiraAction::DueIn(Some(1))), ("None", JiraAction::DueIn(None))],
                    _ => Vec::new(),
                };
                let body = JiraBody::Text {
                    text: d.field.text.clone(),
                    placeholder,
                    caret: self.question_caret && j.sending.is_none(),
                    // A little short, so the box is rather too tall than cut.
                    lines: long.then(|| lines_estimate(&d.field.text, 42)),
                    chips,
                    busy: j.sending.is_some(),
                };
                card(title, &format!("{}{hint}", d.key), body)
            }
            (Page::Tasks, ..) | (_, None, _) => {
                let rows: Vec<JiraRow> = self
                    .jira_tasks()
                    .unwrap_or_default()
                    .iter()
                    .map(|t| JiraRow { key: t.key.clone(), title: t.title.clone(), status: t.status.clone(), category: t.category, current: t.key == key })
                    .collect();
                let (settings, note) = match j.seen.account {
                    _ if j.signed_out() => (true, "Sign in to Jira in Pebbly's settings to see your tasks."),
                    Account::Expired => (true, "Your Jira token ran out or was revoked. Sign in again in Pebbly's settings."),
                    _ if j.seen.tasks.is_some() => (false, "No open tasks are assigned to you."),
                    _ if j.seen.problem.is_some() => (false, "Pebbly tries again by itself."),
                    _ => (false, "Asking Jira…"),
                };
                let usual = if rows.is_empty() { "Jira" } else { "Pick the one you're working on" };
                card("My tasks", usual, JiraBody::Tasks { rows, scroll: j.scroll, note: note.into(), settings })
            }
            (_, Some(t), issue) => {
                let first = |s: &str| s.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default().to_string();
                let or_none = |s: String| if s.is_empty() { "None".to_string() } else { s };
                let mut rows = vec![
                    ("Title", t.title.clone(), issue.filter(|i| i.can.title).map(|_| JiraAction::Title)),
                    ("Status", t.status.clone(), issue.map(|_| JiraAction::Status)),
                ];
                if let Some(i) = issue {
                    let due = i.due.as_deref().map(|d| due_text(d, today())).map(|(d, late)| if late { format!("{d} · overdue") } else { d });
                    rows.push(("Priority", or_none(i.priority.as_ref().map(|p| p.name.clone()).unwrap_or_default()), i.can.priority.then_some(JiraAction::Priority)));
                    rows.push(("Due date", or_none(due.unwrap_or_default()), i.can.due.then_some(JiraAction::Due)));
                    rows.push(("Description", or_none(first(&i.description)), i.can.description.then_some(JiraAction::Description)));
                }
                card(&t.key, if issue.is_some() { "Working on this" } else { "Asking Jira…" }, JiraBody::Task { rows })
            }
        }
    }
}
