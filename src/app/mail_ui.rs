//! Gmail in the app: a new message leads the pill for a moment, then waits in the stack until its
//! card was open; the card shows one message at a time.

use super::*;
use crate::activities::brief::mail_row;
use crate::activities::mail::{gmail_url, is_rtl, Inbox, Mail, MAIL_MOMENT_MS};
use crate::activities::mail_worker::{Link, MailMailbox, MailWorker, Watch};
use crate::render::card::{MailCard, MAIL_LINE, MAIL_MAX_LINES};

/// Waiting at most; the oldest go first.
const MOST_WAITING: usize = 30;
/// Characters a line of the card holds, about (the subject's larger, bold type; the body's).
const SUBJECT_PER_LINE: usize = 38;
const BODY_PER_LINE: usize = 50;

pub(super) struct MailUi {
    pub(super) worker: MailWorker,
    mailbox: MailMailbox,
    /// Not looked at yet, newest first.
    waiting: Vec<Mail>,
    /// The unread mail as a whole; `None` while off, signed out or not fetched yet.
    pub(super) inbox: Option<Inbox>,
    link: Link,
    /// When the pill's moment began: a new message, or the login refused.
    moment: Option<u64>,
    /// The message on the card, and those shown since it opened.
    shown: Option<u32>,
    looked: Vec<u32>,
    scroll: f32,
}

impl MailUi {
    pub(super) fn start() -> Self {
        let mailbox = MailMailbox::default();
        let worker = MailWorker::start(Watch::of(&settings::current()), mailbox.clone(), crate::platform::windows::post_mail);
        MailUi { worker, mailbox, waiting: Vec::new(), inbox: None, link: Link::Off, moment: None, shown: None, looked: Vec::new(), scroll: 0.0 }
    }

    fn moment_on(&self, now: u64) -> Option<u64> {
        self.moment.filter(|at| now.saturating_sub(*at) < MAIL_MOMENT_MS)
    }

    /// The place on the card of the message it shows.
    fn index(&self) -> usize {
        self.shown.and_then(|uid| self.waiting.iter().position(|m| m.uid == uid)).unwrap_or(0)
    }

    pub(super) fn nothing_to_read(&self) -> bool {
        self.waiting.is_empty()
    }
}

impl App {
    /// The worker has something: new messages, ones read elsewhere, or the login refused.
    pub(super) fn take_mail(&mut self) -> Result<()> {
        let Some(got) = self.mail.mailbox.lock().ok().map(|mut m| {
            let got = m.clone();
            (m.new, m.reset) = (Vec::new(), false);
            got
        }) else {
            return Ok(());
        };
        let open = self.open == Some(OpenCard::Activity(ActivityKind::Mail));
        if got.reset {
            self.mail.waiting.clear();
            self.mail.moment = None;
        }
        let denied = got.link == Link::Denied && self.mail.link != Link::Denied;
        self.mail.link = got.link;
        if got.inbox.is_some() && !open {
            self.mail.waiting.retain(|m| got.unread.contains(&m.uid));
        }
        self.mail.inbox = got.inbox;
        let new = !got.new.is_empty();
        for m in got.new {
            self.mail.waiting.insert(0, m);
        }
        self.mail.waiting.truncate(MOST_WAITING);
        if new || denied {
            self.mail.moment = Some(now_ms());
        }
        let sound = settings::current().mail_sound.clone();
        if new && sound != "none" && !self.fullscreen && !self.away_log.locked() && !quiet_now() {
            play_windows_sound(&sound);
        }
        if open && self.mail.waiting.is_empty() {
            self.close_card()?;
        }
        self.refresh()
    }

    /// Now Brief's row of unread mail, unless all is read; who wrote only if the pill may say it.
    /// A click opens the inbox.
    pub(super) fn brief_mail(&self) -> Option<DayRow> {
        let s = settings::current();
        let inbox = self.mail.inbox.as_ref().filter(|_| s.mail_on && s.mail_in_brief)?;
        let senders: &[String] = if s.mail_details { &inbox.senders } else { &[] };
        mail_row(inbox.unread, senders, Some(gmail_url(&s.mail_address, 0)))
    }

    pub(super) fn mail_presence(&self, now: u64) -> Option<Presence> {
        if !settings::current().mail_on {
            return None;
        }
        let state = match self.mail.moment_on(now) {
            Some(_) => PresenceState::Moment,
            None if !self.mail.waiting.is_empty() => PresenceState::Running,
            None => return None,
        };
        Some(Presence { kind: ActivityKind::Mail, state, changed_ms: self.mail.moment.unwrap_or(0) })
    }

    pub(super) fn mail_wake_in(&self, now: u64) -> Option<u64> {
        self.mail.moment_on(now).map(|at| at + MAIL_MOMENT_MS - now + 5)
    }

    pub(super) fn mail_pill(&self, now: u64) -> Option<PillContent> {
        let Some(newest) = self.mail.waiting.first() else {
            return (self.mail.link == Link::Denied).then(|| PillContent::Mail { head: "Gmail".into(), detail: "sign in again".into() });
        };
        let count = self.mail.waiting.len();
        let many = if count == 1 { "New email".to_string() } else { crate::text::fill("{} new emails", &[&count]) };
        Some(if !settings::current().mail_details {
            PillContent::Mail { head: many, detail: String::new() }
        } else if count == 1 || self.mail.moment_on(now).is_some() {
            PillContent::Mail { head: newest.from.clone(), detail: newest.subject.clone() }
        } else {
            PillContent::Mail { head: many, detail: newest.from.clone() }
        })
    }

    pub(super) fn mail_card(&self) -> Option<MailCard> {
        let i = self.mail.index();
        let m = self.mail.waiting.get(i)?;
        let body = if m.body.is_empty() { "No text to show here. Open it in Gmail.".to_string() } else { m.body.clone() };
        let when = m.at + tz_offset_s();
        let clock = crate::activities::sakinah_text::clock(when, crate::platform::os::clock_24h(), settings::SakinahLanguage::English);
        Some(MailCard {
            from: m.from.clone(),
            address: m.address.clone(),
            when: clock,
            subject_lines: lines_estimate(&m.subject, SUBJECT_PER_LINE).min(2),
            subject: m.subject.clone(),
            lines: lines_estimate(&body, BODY_PER_LINE).min(MAIL_MAX_LINES),
            rtl: is_rtl(&body),
            body,
            scroll: self.mail.scroll,
            place: (i, self.mail.waiting.len()),
        })
    }

    /// The card opens on the newest message.
    pub(super) fn enter_mail(&mut self) {
        self.mail.scroll = 0.0;
        self.mail.shown = self.mail.waiting.first().map(|m| m.uid);
        self.mail.looked = self.mail.shown.into_iter().collect();
    }

    pub(super) fn step_mail(&mut self, by: i32) {
        let to = (self.mail.index() as i32 + by).clamp(0, self.mail.waiting.len() as i32 - 1);
        if let Some(uid) = self.mail.waiting.get(to as usize).map(|m| m.uid) {
            self.mail.scroll = 0.0;
            self.mail.shown = Some(uid);
            self.mail.looked.push(uid);
        }
    }

    pub(super) fn scroll_mail(&mut self, delta: i32) -> Result<()> {
        let overflow = self.ui.card.answer_overflow();
        self.mail.scroll = (self.mail.scroll - delta as f32 / 120.0 * self.ui.card_scale.px(3.0 * MAIL_LINE)).clamp(0.0, overflow);
        self.refresh()
    }

    pub(super) fn open_in_gmail(&mut self) -> Result<()> {
        if let Some(m) = self.mail.waiting.get(self.mail.index()) {
            open_url(&gmail_url(&settings::current().mail_address, m.thread));
        }
        self.close_card()
    }

    /// The card closing: what it showed no longer waits.
    pub(super) fn leave_mail(&mut self) {
        if self.open != Some(OpenCard::Activity(ActivityKind::Mail)) {
            return;
        }
        let looked = std::mem::take(&mut self.mail.looked);
        self.mail.waiting.retain(|m| !looked.contains(&m.uid));
        (self.mail.shown, self.mail.moment) = (None, None);
    }
}
