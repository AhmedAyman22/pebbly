//! Quick reminders in Pebbly: the card "call Omar at 5" is typed into, the ones waiting under it,
//! and the pill and card of one whose time came. They outlive a restart in `reminders.json`
//! beside `settings.json`.

use super::*;
use crate::activities::reminder::{parse, when_text, Problem, Reminders, When};
use crate::render::card::{RemindCard, RemindRow, ReminderCard, REMIND_ROWS};

/// The card stays this long after Enter, to show what was saved.
const SAVED_SHOW_MS: u32 = 1800;

fn path() -> PathBuf {
    settings::settings_path().with_file_name("reminders.json")
}

/// Windows' own rules between UTC and local time at that date (the clocks may change before a
/// reminder rings, so today's offset won't do).
fn shifted(unix: i64, to_utc: bool) -> i64 {
    use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime, TzSpecificLocalTimeToSystemTime};
    const EPOCH_S: i64 = 11_644_473_600;
    let ticks = (unix + EPOCH_S) * 10_000_000;
    let (mut from, mut to, mut out) = (SYSTEMTIME::default(), SYSTEMTIME::default(), FILETIME::default());
    let done = unsafe {
        FileTimeToSystemTime(&FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 }, &mut from)
            .and_then(|_| if to_utc { TzSpecificLocalTimeToSystemTime(None, &from, &mut to) } else { SystemTimeToTzSpecificLocalTime(None, &from, &mut to) })
            .and_then(|_| SystemTimeToFileTime(&to, &mut out))
    };
    match done {
        Ok(()) => ((out.dwHighDateTime as i64) << 32 | out.dwLowDateTime as i64) / 10_000_000 - EPOCH_S,
        Err(_) => unix + if to_utc { -tz_offset_s() } else { tz_offset_s() },
    }
}

/// Pebbly and its reminders are on.
fn reminders_on() -> bool {
    let s = settings::current();
    s.enabled && s.reminders_on
}

/// The quiet hours hold them back (the timers' switch): what comes due rings when they end.
fn held() -> bool {
    quiet_now() && !settings::current().quiet_timer
}

pub(super) struct ReminderSlot {
    list: Reminders,
    /// What's typed into the card.
    field: Field,
    /// When the one showing came to the front.
    pub(super) changed_ms: u64,
    /// One rang under a fullscreen app: its card waits.
    pub(super) pending: bool,
}

impl ReminderSlot {
    pub(super) fn load() -> Self {
        ReminderSlot { list: Reminders::load(&path()), field: Field::default(), changed_ms: 0, pending: false }
    }

    fn save(&self) {
        if let Err(e) = self.list.save(&path()) {
            log(&format!("reminders: couldn't save: {e:?}"));
        }
    }

    pub(super) fn next_in_ms(&self) -> Option<u64> {
        // Off, an overdue one asks for no ticks; held, a look a minute finds the quiet hours' end.
        let next = self.list.next_in_ms(unix_now()).filter(|_| reminders_on())?;
        Some(if held() { next.max(60_000) } else { next })
    }
}

impl App {
    /// Reminders whose time came: the alarm once, and whether their card opens now (a timer's
    /// end's settings, and its wait for the end of fullscreen).
    pub(super) fn check_reminders(&mut self, now: u64) -> bool {
        let s = settings::current();
        if !reminders_on() || held() {
            return false;
        }
        let rang = self.reminders.list.ring(unix_now());
        if rang.is_empty() {
            return false;
        }
        log(&format!("reminders: {} due", rang.len()));
        self.reminders.changed_ms = now;
        for r in rang {
            self.note_away(format!("reminder-{}", r.id), AwayKind::Timer, r.text);
        }
        if s.timer_sound != "none" {
            play_windows_sound(&s.timer_sound);
        }
        self.reminders.pending = s.timer_done_open_card && !should_show_done_card(self.fullscreen);
        s.timer_done_open_card && !self.reminders.pending
    }

    pub(super) fn reminder_presence(&self) -> Option<Presence> {
        let shown = reminders_on() && !held() && self.reminders.list.due().is_some();
        shown.then_some(Presence { kind: ActivityKind::Reminder, state: PresenceState::Done, changed_ms: self.reminders.changed_ms })
    }

    /// The due one's text, its time, and how many wait behind it.
    fn due_reminder(&self) -> Option<(u64, String, String)> {
        let (r, more) = self.reminders.list.due()?;
        let (now, at) = (shifted(unix_now(), false), shifted(r.at_utc, false));
        // Today's needs no day.
        let mut when = when_text(at, now).trim_start_matches("Today ").to_string();
        if more > 0 {
            when.push_str(&crate::text::fill(" · +{} more", &[&more]));
        }
        Some((r.id, r.text.clone(), when))
    }

    pub(super) fn reminder_pill(&self) -> Option<PillContent> {
        self.due_reminder().map(|(_, text, when)| PillContent::Reminder { text, when })
    }

    pub(super) fn reminder_card(&self) -> Option<CardContent> {
        self.due_reminder().map(|(id, text, when)| CardContent::Reminder(ReminderCard { id, text, when }))
    }

    /// The card to type into: what the words mean so far, and the reminders waiting.
    pub(super) fn remind_card(&self) -> RemindCard {
        let now = shifted(unix_now(), false);
        let typed = &self.reminders.field.text;
        let (hint, ready) = if typed.trim().is_empty() {
            ("Say what and when: at 5, in 20 min, tomorrow at 9".to_string(), false)
        } else {
            match parse(typed, now) {
                Ok(p) => {
                    let at = match p.when {
                        When::In(s) => now + s,
                        When::At(t) => t,
                    };
                    (format!("{} · {}", when_text(at, now), p.text), true)
                }
                Err(Problem::NoTime) => ("Add when: at 5, in 20 min, tomorrow at 9".to_string(), false),
                Err(Problem::Past) => ("That time has already passed".to_string(), false),
                Err(Problem::Repeats) => ("Repeating reminders aren't supported, only one time".to_string(), false),
            }
        };
        let items = self.reminders.list.items();
        RemindCard {
            typed: typed.clone(),
            caret: self.question_caret,
            hint,
            ready,
            rows: items.iter().take(REMIND_ROWS).map(|r| RemindRow { id: r.id, text: r.text.clone(), when: when_text(shifted(r.at_utc, false), now) }).collect(),
            more: items.len().saturating_sub(REMIND_ROWS),
        }
    }

    /// A character typed into the reminder card: Enter saves it once its time is understood.
    pub(super) fn remind_key(&mut self, unit: u16) -> Result<()> {
        // Typing on after a save: the card stays.
        self.disarm_leave();
        match self.reminders.field.key(unit) {
            FieldEdit::Changed => {}
            FieldEdit::Submit => {
                let now = unix_now();
                let Ok(p) = parse(&self.reminders.field.text, shifted(now, false)) else { return Ok(()) };
                let at = match p.when {
                    When::In(s) => now + s,
                    When::At(t) => shifted(t, true),
                };
                self.reminders.list.add(p.text, at);
                self.reminders.save();
                self.reminders.field.clear();
                log("reminders: one added");
                // The list shows it for a moment, then the card goes by itself.
                unsafe { SetTimer(Some(self.ui.card_window.timer_owner()), TIMER_LEAVE, SAVED_SHOW_MS, None) };
            }
            FieldEdit::Close => {
                self.reminders.field.clear();
                return self.close_card();
            }
            FieldEdit::Paste => {
                if let Some(text) = crate::platform::clipboard::get_text(self.main.hwnd) {
                    self.reminders.field.insert(&text);
                }
            }
            FieldEdit::None => return Ok(()),
        }
        self.question_caret = true;
        unsafe { SetTimer(Some(self.main.hwnd), TIMER_CARET, CARET_BLINK_MS, None) };
        self.refresh()
    }

    /// Done, or a waiting one's ×.
    pub(super) fn drop_reminder(&mut self, id: u64) {
        self.reminders.list.remove(id);
        self.reminders.save();
    }

    pub(super) fn snooze_reminder(&mut self, id: u64) {
        self.reminders.list.snooze(id, unix_now());
        self.reminders.save();
    }
}

#[cfg(test)]
mod tests {
    use super::shifted;

    #[test]
    fn local_time_and_back() {
        // Noon in winter and in summer: never inside a clock change.
        for unix in [1_798_459_200, 1_814_184_000] {
            assert_eq!(shifted(shifted(unix, false), true), unix);
            assert_eq!((shifted(unix, false) - unix) % 900, 0);
        }
    }
}
