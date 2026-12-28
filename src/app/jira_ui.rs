//! Jira in the app: the task being worked on (kept over restarts), the card's pages, what is
//! typed into them, how its changes went, and the focus session.

use super::*;
use crate::activities::brief::tasks_row;
use crate::activities::focus::{minutes_text, Focus, Spent, FOCUS_MOMENT_MS};
use crate::activities::jira::{clamp_rows, date, due_text, parse_due, Edit, Issue, Task};
use crate::activities::jira_worker::{Account, Change, Fail, JiraBox, JiraMailbox, JiraWorker, Job};
use crate::activities::question::MAX_QUESTION;
use crate::render::card::{JiraAction, JiraBody, JiraCard, JiraRow};

/// Jira is looked at again this often, and when the card opens (not twice in `LOOK_AGAIN_MS`).
const POLL_MS: u64 = 5 * 60_000;
const LOOK_AGAIN_MS: u64 = 10_000;
/// A running focus session is written this often.
const FOCUS_KEEP_S: i64 = 60;
const FOCUS_MORE_MIN: u32 = 5;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Page {
    /// The task being worked on; without one, the list.
    #[default]
    Home,
    Tasks,
    Status,
    Priority,
    Text,
    /// The focus session.
    Focus,
    /// Whether to throw its time away.
    Discard,
    /// Time Jira didn't take: again, or not at all.
    Unlogged,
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
    focus: Option<Focus>,
    /// Time worked that Jira hasn't confirmed, the oldest first.
    unlogged: Vec<Spent>,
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
    /// When the focus session was started, paused or went on.
    focus_ms: u64,
    /// When it was last written (UTC seconds).
    focus_kept: i64,
    /// A session that ended, for a moment: what the pill says, and when.
    ended: Option<(String, u64)>,
    /// The first of the unlogged time, on its way, by its number.
    logging: Option<u32>,
    /// Why Jira didn't take it.
    log_wrong: Option<Fail>,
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
        Jira { worker, mailbox, seen: JiraBox::default(), kept, page: Page::Home, scroll: 0, draft: None, sending: None, sent: 0, wrong: None, polled_ms: None, focus_ms: 0, focus_kept: 0, ended: None, logging: None, log_wrong: None }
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
        // Time that found no network goes when there may be one; what Jira refused waits for the user.
        if !matches!(self.log_wrong, Some(Fail::Said(_))) {
            self.log_time();
        }
    }

    /// Sends the oldest unlogged time. The worker looks whether an earlier try made it, so a
    /// second one can't log it twice.
    fn log_time(&mut self) {
        let Some(spent) = self.kept.unlogged.first().filter(|_| self.logging.is_none()) else { return };
        self.sent += 1;
        self.logging = Some(self.sent);
        self.worker.send(Job::Change(self.sent, spent.task.key.clone(), Change::Log(spent.clone())));
    }

    /// The session is over: its time goes to Jira, if the user wants it there.
    fn end_focus(&mut self, utc: i64) -> Option<Spent> {
        let spent = self.kept.focus.take()?.spent(utc);
        if settings::current().jira_focus_log {
            self.kept.unlogged.push(spent.clone());
        }
        self.keep();
        if !self.signed_out() && !matches!(self.log_wrong, Some(Fail::Said(_))) {
            self.log_time();
        }
        Some(spent)
    }

    pub(super) fn focus_ended_ms(&self) -> Option<u64> {
        self.ended.as_ref().map(|(_, at)| *at)
    }

    fn change(&mut self, key: String, change: Change) {
        self.sent += 1;
        self.sending = Some(self.sent);
        self.wrong = None;
        self.worker.send(Job::Change(self.sent, key, change));
    }

    /// The page on show: the list stands in for a task there isn't.
    fn page(&self) -> Page {
        match self.page {
            _ if self.signed_out() => Page::Tasks,
            Page::Focus | Page::Discard if focus_on() && self.kept.focus.is_some() => self.page,
            Page::Unlogged if !self.kept.unlogged.is_empty() => self.page,
            _ if self.kept.task.is_none() => Page::Tasks,
            Page::Focus | Page::Discard | Page::Unlogged => Page::Home,
            page => page,
        }
    }

    fn signed_out(&self) -> bool {
        settings::current().jira_signed_in == 0 || self.seen.account == Account::SignedOut
    }
}

/// "24:13"
fn focus_left(f: &Focus) -> String {
    format_timer(f.left_s(unix_now()) as u64 * 1000)
}

fn jira_on() -> bool {
    let s = settings::current();
    s.enabled && s.jira_on
}

fn focus_on() -> bool {
    jira_on() && settings::current().jira_focus
}

impl App {
    /// The open tasks assigned to the user, the last changed first; `None` while Jira is off,
    /// signed out or hasn't answered yet.
    pub(super) fn jira_tasks(&self) -> Option<&[Task]> {
        let signed_in = jira_on() && !self.jira.signed_out() && self.jira.seen.account == Account::SignedIn;
        self.jira.seen.tasks.as_deref().filter(|_| signed_in)
    }

    /// Now Brief's row of open tasks, unless there are none.
    pub(super) fn brief_tasks(&self) -> Option<DayRow> {
        let tasks = self.jira_tasks().filter(|_| settings::current().jira_in_brief)?;
        let first = tasks.first().map_or_else(String::new, |t| format!("{} {}", t.key, t.title));
        tasks_row(tasks.len(), &first, None)
    }

    /// The brief becomes the Jira card, on its list of tasks.
    pub(super) fn show_jira_tasks(&mut self) {
        self.jira_opening();
        self.jira_page(Page::Tasks);
        self.open = Some(OpenCard::Activity(ActivityKind::Jira));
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
        self.jira.log_wrong = None;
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
        let look = self.jira.polled_ms.filter(|_| jira_on() && !self.jira.signed_out()).map(|at| (at + POLL_MS).saturating_sub(now) + 5);
        let moment = self.jira.focus_ended_ms().map(|at| (at + FOCUS_MOMENT_MS).saturating_sub(now) + 5);
        // The countdown turns with the clock's seconds.
        let second = self.jira.kept.focus.as_ref().filter(|f| f.running()).map(|_| {
            let part = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_millis() as u64);
            1005 - part
        });
        [look, moment, second].into_iter().flatten().min()
    }

    // ---- the focus session --------------------------------------------------------------------

    /// Follows the session: called with every refresh.
    pub(super) fn tick_focus(&mut self, now: u64) {
        if self.jira.focus_ended_ms().is_some_and(|at| now.saturating_sub(at) >= FOCUS_MOMENT_MS) {
            self.jira.ended = None;
        }
        let utc = unix_now();
        let away = self.away_log.locked() || !focus_on() || self.jira.signed_out();
        let Some(f) = self.jira.kept.focus.as_mut() else { return };
        let ran = f.running();
        let done = f.look(utc);
        // Nobody works on it while the PC is locked, and what can't be seen doesn't count on.
        if away && !done {
            f.pause(utc);
        }
        if ran != f.running() {
            self.jira.focus_ms = now;
        }
        if ran != self.jira.kept.focus.as_ref().is_some_and(Focus::running) || ran && (utc - self.jira.focus_kept).abs() >= FOCUS_KEEP_S {
            self.jira.focus_kept = utc;
            self.jira.keep();
        }
        if done {
            self.focus_over(now, utc);
        }
    }

    /// The goal is reached: a sound and a moment in the pill, as a timer's end.
    fn focus_over(&mut self, now: u64, utc: i64) {
        let Some(spent) = self.jira.end_focus(utc) else { return };
        let s = settings::current();
        if quiet_now() && !s.quiet_timer {
            return;
        }
        self.jira.ended = Some((format!("{} on {}", minutes_text(spent.minutes), spent.task.key), now));
        if s.timer_sound != "none" {
            play_windows_sound(&s.timer_sound);
        }
    }

    pub(super) fn toggle_focus(&mut self, now: u64) {
        let utc = unix_now();
        let Some(f) = self.jira.kept.focus.as_mut() else { return };
        if f.running() {
            f.pause(utc);
        } else {
            f.resume(utc);
        }
        self.jira.focus_ms = now;
        self.jira.keep();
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
            if self.jira.logging == Some(n) {
                self.jira.logging = None;
                self.jira.log_wrong = went.err();
                if self.jira.log_wrong.is_none() && !self.jira.kept.unlogged.is_empty() {
                    self.jira.kept.unlogged.remove(0);
                    self.jira.keep();
                    self.jira.log_time();
                }
                continue;
            }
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
        // What's going on comes first, then what needs the user.
        if focus_on() && self.jira.kept.focus.is_some() {
            self.jira.page = Page::Focus;
        } else if matches!(self.jira.log_wrong, Some(Fail::Said(_))) && self.jira.logging.is_none() {
            self.jira.page = Page::Unlogged;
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
                Err(_) => {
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
                let page = match self.jira.page() {
                    Page::Home => Page::Tasks,
                    Page::Discard => Page::Focus,
                    _ => Page::Home,
                };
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
            JiraAction::Focus => {
                if let (None, Some(task), true) = (&self.jira.kept.focus, &self.jira.kept.task, focus_on()) {
                    self.jira.kept.focus = Some(Focus::start(task.clone(), settings::current().jira_focus_min, unix_now()));
                    self.jira.focus_ms = now_ms();
                    self.jira.keep();
                }
                self.jira_page(Page::Focus);
            }
            JiraAction::FocusToggle => self.toggle_focus(now_ms()),
            JiraAction::FocusMore => {
                if let Some(f) = self.jira.kept.focus.as_mut() {
                    f.add_minutes(FOCUS_MORE_MIN);
                    self.jira.keep();
                }
            }
            JiraAction::FocusFinish => {
                self.jira.end_focus(unix_now());
                self.jira_page(Page::Home);
            }
            JiraAction::FocusDiscard => self.jira_page(Page::Discard),
            JiraAction::Unlogged => self.jira_page(Page::Unlogged),
            JiraAction::Choose(i) if self.jira.page == Page::Discard => {
                if i == 0 {
                    self.jira_page(Page::Focus);
                } else {
                    self.jira.kept.focus = None;
                    self.jira.keep();
                    self.jira_page(Page::Home);
                }
            }
            JiraAction::Choose(i) if self.jira.page == Page::Unlogged => {
                if i == 0 {
                    self.jira.log_time();
                } else if self.jira.logging.is_none() && !self.jira.kept.unlogged.is_empty() {
                    self.jira.kept.unlogged.remove(0);
                    self.jira.log_wrong = None;
                    self.jira.keep();
                    self.jira.log_time();
                }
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
            Page::Home | Page::Focus => return false,
            Page::Tasks => self.jira_tasks().map_or(0, <[_]>::len),
            Page::Status => self.jira.issue().map_or(0, |i| i.moves.len()),
            Page::Priority => self.jira.issue().map_or(0, |i| i.priorities.len()),
            Page::Text | Page::Discard | Page::Unlogged => 0,
        };
        self.jira.scroll = clamp_rows(self.jira.scroll as i32 - notches, rows);
        true
    }

    // ---- what shows ---------------------------------------------------------------------------

    pub(super) fn jira_presence(&self) -> Option<Presence> {
        let is = |state, changed_ms| Some(Presence { kind: ActivityKind::Jira, state, changed_ms });
        if let Some(at) = self.jira.focus_ended_ms().filter(|_| focus_on()) {
            return is(PresenceState::Moment, at);
        }
        if let Some(f) = self.jira.kept.focus.as_ref().filter(|_| focus_on() && !self.jira.signed_out()) {
            return is(if f.running() { PresenceState::Running } else { PresenceState::Paused }, self.jira.focus_ms);
        }
        let shows = jira_on() && settings::current().jira_pill && !self.jira.signed_out() && (self.jira.kept.task.is_some() || self.jira_tasks().is_some_and(|t| !t.is_empty()));
        if shows { is(PresenceState::Resting, 0) } else { None }
    }

    pub(super) fn jira_pill(&self) -> PillContent {
        if let Some((detail, _)) = self.jira.ended.as_ref().filter(|_| focus_on()) {
            return PillContent::Jira { head: "Focus done".into(), detail: detail.clone() };
        }
        if let Some(f) = self.jira.kept.focus.as_ref().filter(|_| focus_on()) {
            return PillContent::Focus { text: focus_left(f), key: f.task.key.clone(), paused: !f.running() };
        }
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
        let focus = j.kept.focus.as_ref().filter(|_| focus_on());
        let choices = |names: [String; 2]| JiraBody::Choices { rows: names.map(|n| (n, false)).to_vec(), scroll: 0, note: String::new() };
        match (page, task, j.issue()) {
            (Page::Focus, ..) if focus.is_some() => {
                let f = focus?;
                let ran = minutes_text(f.ran_s(unix_now()) / 60);
                let label = if f.running() { format!("{ran} so far") } else { format!("Paused · {ran} so far") };
                card(&f.task.key, &f.task.title, JiraBody::Focus { time: focus_left(f), label, part: f.part(unix_now()), paused: !f.running() })
            }
            (Page::Discard, ..) if focus.is_some() => {
                let f = focus?;
                let ran = minutes_text(f.ran_s(unix_now()) / 60);
                card("Discard this session?", &f.task.key, choices(["Keep going".into(), format!("Discard {ran}")]))
            }
            (Page::Unlogged, ..) if !j.kept.unlogged.is_empty() => {
                let spent = &j.kept.unlogged[0];
                let title = format!("{} on {}", minutes_text(spent.minutes), spent.task.key);
                let why = j.log_wrong.as_ref().map_or("Not in Jira yet".into(), Fail::text);
                card(&title, &why, choices(["Log it now".into(), "Don't log it".into()]))
            }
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
                match focus {
                    Some(f) if f.task.key == t.key => rows.insert(0, ("Focus", format!("{} left", focus_left(f)), Some(JiraAction::Focus))),
                    Some(f) => rows.insert(0, ("Focus", format!("On {} · {} left", f.task.key, focus_left(f)), Some(JiraAction::Focus))),
                    None if focus_on() => rows.insert(0, ("Focus", format!("Start {}", minutes_text(settings::current().jira_focus_min)), Some(JiraAction::Focus))),
                    None => {}
                }
                if let Some(spent) = j.kept.unlogged.first() {
                    let state = if j.logging.is_some() { "logging…" } else { "not logged yet" };
                    rows.insert(0, ("Time", format!("{} on {} · {state}", minutes_text(spent.minutes), spent.task.key), Some(JiraAction::Unlogged)));
                }
                card(&t.key, if issue.is_some() { "Working on this" } else { "Asking Jira…" }, JiraBody::Task { rows })
            }
        }
    }
}
