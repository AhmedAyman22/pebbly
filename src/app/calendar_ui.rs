//! The next meeting in the app: its countdown in the pill, the heads-up, the card that opens as
//! it starts, and Join.

use super::*;
use crate::activities::brief::meetings_row;
use crate::activities::calendar::{later_today, next, on_day, when_text, Meeting, MEETING_MOMENT_MS, NEAR_S, OPEN_BEFORE_S};
use crate::activities::calendar_worker::{links_of, CalendarMailbox, CalendarWorker};
use crate::activities::sakinah_text::clock;
use crate::platform::os::clock_24h;
use crate::render::card::MeetingCard;
use crate::settings::SakinahLanguage;

/// The card that opened by itself closes after this long.
const CARD_MS: u32 = 60_000;
/// Later meetings the card lists.
const LATER: usize = 3;

type Key = (String, i64);

pub(super) struct Meetings {
    pub(super) worker: CalendarWorker,
    mailbox: CalendarMailbox,
    list: Option<Vec<Meeting>>,
    /// Said once: a heads-up, a start.
    warned: Vec<Key>,
    opened: Vec<Key>,
    /// Joined or closed: the pill goes on to the next one.
    done: Vec<Key>,
    /// The heads-up in front, and since when.
    moment: Option<(Key, u64)>,
    /// The meeting whose card still has to open: a fullscreen app or another card was in the way.
    pending: Option<Key>,
    /// When the pill last went on to another meeting.
    shown: Option<(Key, u64)>,
}

impl Meetings {
    pub(super) fn start() -> Self {
        let mailbox = CalendarMailbox::default();
        let worker = CalendarWorker::start(links_of(&settings::current()), mailbox.clone(), crate::platform::windows::post_calendar);
        Meetings { worker, mailbox, list: None, warned: Vec::new(), opened: Vec::new(), done: Vec::new(), moment: None, pending: None, shown: None }
    }

    /// The worker's meetings, new or gone.
    pub(super) fn take(&mut self) {
        self.list = self.mailbox.lock().ok().and_then(|l| l.clone());
    }

    pub(super) fn moment_since(&self) -> Option<u64> {
        self.moment.as_ref().map(|(_, at)| *at)
    }

    /// The meeting the pill counts down to.
    fn front(&self, utc: i64) -> Option<&Meeting> {
        let s = settings::current();
        let list = self.list.as_ref().filter(|_| s.enabled && s.calendar_on)?;
        // Only those with a link: the ones without are passed over like the ones joined.
        let passed: Vec<Key> = list.iter().filter(|m| s.calendar_links_only && m.join.is_none()).map(Meeting::key).chain(self.done.iter().cloned()).collect();
        next(list, utc, s.calendar_show_min as i64 * 60, &passed)
    }
}

fn near(m: &Meeting, utc: i64) -> bool {
    m.start - NEAR_S <= utc
}

impl App {
    /// Says what is due now, once: called with every refresh.
    pub(super) fn tick_calendar(&mut self, now: u64) {
        let (s, utc) = (settings::current(), unix_now());
        let front = self.meetings.front(utc).map(|m| (m.key(), m.start));
        let c = &mut self.meetings;
        // Two days on, nothing asks about them again.
        for keys in [&mut c.warned, &mut c.opened, &mut c.done] {
            keys.retain(|(_, start)| utc - start < 2 * 86_400);
        }
        if c.pending.is_some() && c.pending != front.as_ref().map(|(k, _)| k.clone()) {
            c.pending = None;
        }
        let Some((key, start)) = front else {
            (c.moment, c.shown) = (None, None);
            return;
        };
        if c.shown.as_ref().map(|(k, _)| k) != Some(&key) {
            c.shown = Some((key.clone(), now));
        }
        if c.moment.as_ref().is_some_and(|(k, _)| *k != key) {
            c.moment = None;
        }
        let begins = utc >= start - OPEN_BEFORE_S;
        if begins && !c.opened.contains(&key) {
            // Its start says it all: no heads-up after this.
            c.opened.push(key.clone());
            c.warned.push(key.clone());
            c.moment = Some((key.clone(), now));
            c.pending = (s.calendar_open_card && !quiet_now()).then_some(key);
        } else if s.calendar_before_min > 0 && utc >= start - s.calendar_before_min as i64 * 60 && !c.warned.contains(&key) {
            c.warned.push(key.clone());
            c.moment = Some((key, now));
        }
    }

    /// Whether the starting meeting's card opens now (and it won't be asked again).
    pub(super) fn meeting_card_due(&mut self) -> bool {
        let due = self.meeting_card_waits();
        if due {
            self.meetings.pending = None;
        }
        due
    }

    fn meeting_card_waits(&self) -> bool {
        self.meetings.pending.is_some() && should_show_done_card(self.fullscreen) && self.card_state == CardState::Closed && !self.away_log.locked()
    }

    pub(super) fn open_meeting_card(&mut self) -> Result<()> {
        let which = OpenCard::Activity(ActivityKind::Meeting);
        self.open_card(which, false)?;
        if self.open == Some(which) {
            self.brief_auto = true;
            unsafe { SetTimer(Some(self.main.hwnd), TIMER_BRIEF_IDLE, CARD_MS, None) };
        }
        Ok(())
    }

    /// The meeting's card, out by itself: a click in the user's own window leaves it.
    pub(super) fn meeting_card_auto(&self) -> bool {
        self.brief_auto && self.open == Some(OpenCard::Activity(ActivityKind::Meeting))
    }

    /// Join opens the link the card was painted with; it and Dismiss send the pill on to the
    /// next meeting.
    pub(super) fn meeting_answered(&mut self, id: u64, join: bool) {
        let Some(m) = self.meetings.list.iter().flatten().find(|m| m.id() == id) else { return };
        if let (true, Some(j)) = (join, &m.join) {
            open_url(&j.url);
        }
        self.meetings.done.push(m.key());
        self.meetings.moment = None;
    }

    pub(super) fn meeting_presence(&self, now: u64) -> Option<Presence> {
        let utc = unix_now();
        let m = self.meetings.front(utc)?;
        // In the quiet hours it counts down where it is, without coming forward.
        let moment = self.meetings.moment_since().filter(|at| !quiet_now() && now.saturating_sub(*at) < MEETING_MOMENT_MS);
        let (state, changed_ms) = match moment {
            Some(at) => (PresenceState::Moment, at),
            None if near(m, utc) => (PresenceState::Waiting, self.meetings.shown.as_ref().map_or(0, |(_, at)| *at)),
            None => (PresenceState::Running, self.meetings.shown.as_ref().map_or(0, |(_, at)| *at)),
        };
        Some(Presence { kind: ActivityKind::Meeting, state, changed_ms })
    }

    /// Milliseconds until something here changes.
    pub(super) fn calendar_wake_in(&self, now: u64) -> Option<u64> {
        let s = settings::current();
        let list = self.meetings.list.as_ref().filter(|l| s.calendar_on && !l.is_empty())?;
        let utc = unix_now();
        let mut wake: Vec<u64> = Vec::new();
        if let Some(at) = self.meetings.moment_since().map(|at| at + MEETING_MOMENT_MS).filter(|at| *at > now) {
            wake.push(at - now + 5);
        }
        if self.meeting_card_waits() {
            wake.push(50);
        }
        // Each meeting's own times to the second: it shows, warns, is near, opens its card, starts.
        // The minutes in the pill turn on the same second as the start.
        let lead = s.calendar_show_min as i64 * 60;
        let steps = [lead, s.calendar_before_min as i64 * 60, NEAR_S, OPEN_BEFORE_S, 0];
        let due = list.iter().flat_map(|m| steps.map(|b| m.start - b)).filter(|t| *t > utc).min();
        let turn = self.meetings.front(utc).map(|m| utc + (m.start - utc - 1).rem_euclid(60) + 1);
        wake.extend(due.into_iter().chain(turn).min().map(|t| (t - utc) as u64 * 1000 + 20));
        wake.into_iter().min()
    }

    /// Today's meetings, those over too: `None` while the calendar is off or hasn't answered yet.
    pub fn todays_meetings(&self) -> Option<Vec<&Meeting>> {
        let list = self.meetings.list.as_ref().filter(|_| settings::current().calendar_on)?;
        Some(on_day(list, unix_now(), tz_offset_s()))
    }

    /// Now Brief's row of today's meetings; a click opens the day in Google Calendar.
    pub(super) fn brief_meetings(&self) -> Option<DayRow> {
        let list = self.todays_meetings().filter(|_| settings::current().calendar_in_brief)?;
        let list: Vec<_> = list.iter().map(|m| (m.start, m.end, m.title.clone())).collect();
        let time = |t: i64| clock(t + tz_offset_s(), clock_24h(), SakinahLanguage::English);
        Some(meetings_row(&list, unix_now(), tz_offset_s(), time, Some("https://calendar.google.com/calendar/r/day".into())))
    }

    pub(super) fn meeting_pill(&self) -> Option<PillContent> {
        let utc = unix_now();
        let m = self.meetings.front(utc)?;
        Some(PillContent::Meeting { title: m.title.clone(), when: when_text(m.start, utc) })
    }

    pub(super) fn meeting_card(&self) -> Option<MeetingCard> {
        let (utc, tz, h24) = (unix_now(), tz_offset_s(), clock_24h());
        let m = self.meetings.front(utc)?;
        let time = |t: i64| clock(t + tz, h24, SakinahLanguage::English);
        let hours = if m.end > m.start { format!("{} – {}", time(m.start), time(m.end)) } else { time(m.start) };
        let list = self.meetings.list.as_deref().unwrap_or_default();
        let later = later_today(list, m, utc, tz);
        Some(MeetingCard {
            id: m.id(),
            title: m.title.clone(),
            when: format!("{} · {hours}", when_text(m.start, utc)),
            place: [m.place.as_str(), m.join.as_ref().map_or("", |j| j.service)].into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" · "),
            later: later.iter().take(LATER).map(|m| (time(m.start), m.title.clone())).collect(),
            more: later.len().saturating_sub(LATER),
            join: m.join.is_some(),
        })
    }
}
