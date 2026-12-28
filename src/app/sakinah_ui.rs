//! Sakinah in the app: the prayer times worked out for the place its worker found, what is due
//! said once (the pill's moment, the reminder's card opening by itself), what plays paused at a
//! prayer's time, and the pill's and the card's contents.

use super::*;
use crate::activities::sakinah::{around, current, next, solar_day, Calc, DayTimes, Ledger, Prayer, Slot, Stage, Wants, PRAYERS, PRAYER_MOMENT_MS};
use crate::activities::sakinah_text as words;
use crate::activities::sakinah_worker::{read_ledger, write_ledger, PlaceMailbox, SakinahWorker};
use crate::activities::weather_worker::UNNAMED;
use crate::platform::os::clock_24h;
use crate::render::card::{BriefPrayers, PrayerCard, PrayerTime};
use crate::settings::{SakinahLanguage, WeatherCity};

/// The times around now, after the day, place and rules they were worked out for.
type Times = (i64, WeatherCity, Calc, [DayTimes; 3], Vec<Slot>);

/// What played when a prayer's time came in, until it plays again.
struct Paused {
    ids: Vec<u32>,
    at_ms: u64,
}

pub(super) struct Sakinah {
    pub(super) worker: SakinahWorker,
    mailbox: PlaceMailbox,
    place: Option<WeatherCity>,
    times: Option<Times>,
    ledger: Ledger,
    /// The pill's moment, and since when.
    moment: Option<(Stage, Slot, u64)>,
    /// The reminder the card shows; without one it shows the day.
    reminder: Option<(Stage, Slot)>,
    /// The reminder's card still has to open: a fullscreen app or another card was in the way.
    pending: bool,
    paused: Option<Paused>,
}

impl Sakinah {
    pub(super) fn start() -> Self {
        let mailbox = PlaceMailbox::default();
        let place = crate::activities::sakinah_worker::place_of(&settings::current());
        let worker = SakinahWorker::start(place, mailbox.clone(), crate::platform::windows::post_sakinah);
        Sakinah { worker, mailbox, place: None, times: None, ledger: read_ledger(), moment: None, reminder: None, pending: false, paused: None }
    }

    /// The worker's place, new or gone.
    pub(super) fn take_place(&mut self) {
        self.place = self.mailbox.lock().ok().and_then(|p| p.clone());
    }

    fn slots(&self) -> &[Slot] {
        self.times.as_ref().map_or(&[], |t| &t.4)
    }

    /// The moment while it lasts.
    fn moment_on(&self, now: u64) -> Option<(Stage, Slot, u64)> {
        self.moment.filter(|(_, _, at)| now.saturating_sub(*at) < PRAYER_MOMENT_MS)
    }

    /// When the moment on the island began.
    pub(super) fn moment_since(&self) -> Option<u64> {
        self.moment.map(|(_, _, at)| at)
    }

    /// Works the times out again when the day, the place or the rules changed.
    fn follow_times(&mut self, utc: i64, s: &Settings) {
        let Some(place) = self.place.as_ref().filter(|_| s.enabled && s.sakinah_on) else {
            self.times = None;
            return;
        };
        let (day, calc) = (solar_day(utc, place.lon), Calc::of(s, place));
        if self.times.as_ref().is_some_and(|(d, p, c, ..)| (*d, p, c) == (day, place, &calc)) {
            return;
        }
        let (days, slots) = around(utc, place, &calc);
        self.times = Some((day, place.clone(), calc, days, slots));
    }
}

impl App {
    /// Says what is due now, once: called with every refresh. The reminder's card opens at the
    /// refresh's end ([`App::prayer_card_due`]).
    pub(super) fn tick_sakinah(&mut self, now: u64) {
        let (s, utc) = (settings::current(), unix_now());
        self.sakinah.follow_times(utc, &s);
        self.resume_after_prayer(now, s.sakinah_resume_min);
        if self.sakinah.times.is_none() {
            (self.sakinah.moment, self.sakinah.reminder, self.sakinah.pending) = (None, None, false);
            return;
        }
        // Held back by the quiet hours, a reminder waits as it does for a locked PC.
        let present = !self.away_log.locked() && (s.quiet_prayer || !quiet_now());
        let slots = self.sakinah.times.take();
        let said = slots.as_ref().map(|t| self.sakinah.ledger.poll(&t.4, utc, &Wants::of(&s), present)).unwrap_or_default();
        self.sakinah.times = slots;
        for (stage, slot) in &said {
            log(&format!("sakinah: {:?} {stage:?}", slot.prayer));
            match stage {
                Stage::Adhan => {
                    if s.sakinah_pause && s.sakinah_pause_prayers[slot.prayer as usize] {
                        self.pause_for_prayer(now);
                    }
                }
                Stage::Before => self.sakinah.moment = Some((*stage, *slot, now)),
                Stage::Due | Stage::Follow => {
                    self.sakinah.moment = Some((*stage, *slot, now));
                    self.sakinah.reminder = Some((*stage, *slot));
                    self.sakinah.pending = true;
                    if s.sakinah_sound != "none" && (s.sakinah_fullscreen || !self.fullscreen) {
                        play_windows_sound(&s.sakinah_sound);
                    }
                }
            }
        }
        if !said.is_empty() {
            write_ledger(&self.sakinah.ledger);
        }
        // Prayed, or its time over: nothing left to remind of. Its card closed: the day again.
        if let Some((_, slot)) = self.sakinah.reminder {
            let over = utc >= slot.end || self.sakinah.ledger.prayed(slot.day, slot.prayer);
            let shown = self.open == Some(OpenCard::Activity(ActivityKind::Prayer));
            if (over || (!self.sakinah.pending && self.sakinah.moment_on(now).is_none())) && !shown {
                (self.sakinah.reminder, self.sakinah.pending) = (None, false);
            }
        }
    }

    /// Whether the reminder's card opens now (and it won't be asked again).
    pub(super) fn prayer_card_due(&mut self) -> bool {
        let due = self.prayer_card_waits();
        if due {
            self.sakinah.pending = false;
        }
        due
    }

    fn prayer_card_waits(&self) -> bool {
        self.sakinah.pending && should_show_done_card(self.fullscreen) && self.card_state == CardState::Closed && !self.away_log.locked()
    }

    /// Opens the reminder's card, for as long as the settings say.
    pub(super) fn open_prayer_card(&mut self) -> Result<()> {
        let which = OpenCard::Activity(ActivityKind::Prayer);
        self.open_card(which, false)?;
        if self.open == Some(which) {
            self.brief_auto = true;
            unsafe { SetTimer(Some(self.main.hwnd), TIMER_BRIEF_IDLE, settings::current().sakinah_card_s * 1000, None) };
        }
        Ok(())
    }

    /// The reminder's card, out by itself: a click in the user's own window leaves it.
    pub(super) fn prayer_card_auto(&self) -> bool {
        self.brief_auto && self.open == Some(OpenCard::Activity(ActivityKind::Prayer))
    }

    pub(super) fn pray(&mut self, day: i64, prayer: Prayer) {
        self.sakinah.ledger.pray(day, prayer);
        write_ledger(&self.sakinah.ledger);
        self.sakinah.moment = None;
        self.sakinah.pending = false;
    }

    /// Whether the card shows a reminder (else the day's times).
    pub(super) fn prayer_reminding(&self) -> bool {
        self.sakinah.reminder.is_some()
    }

    // ---- what plays -------------------------------------------------------------------------

    fn pause_for_prayer(&mut self, now: u64) {
        let playing: Vec<u32> = self.media.iter().filter(|m| m.playing).map(|m| m.id).collect();
        if playing.is_empty() {
            return;
        }
        log(&format!("sakinah: pausing {} session(s)", playing.len()));
        for id in &playing {
            self.media_worker.send(*id, MediaCommand::Pause);
        }
        self.sakinah.paused = Some(Paused { ids: playing, at_ms: now });
    }

    /// Plays again what a prayer paused, once its minutes are over (0: never).
    fn resume_after_prayer(&mut self, now: u64, after_min: u32) {
        let over = self.sakinah.paused.as_ref().is_some_and(|p| after_min == 0 || now.saturating_sub(p.at_ms) >= after_min as u64 * 60_000);
        let Some(paused) = over.then(|| self.sakinah.paused.take()).flatten().filter(|_| after_min > 0) else { return };
        for m in self.media.iter().filter(|m| paused.ids.contains(&m.id) && !m.playing) {
            log(&format!("sakinah: playing {} again", m.app_id));
            self.media_worker.send(m.id, MediaCommand::Play);
        }
    }

    /// Media played by hand since (or gone) isn't Sakinah's to start again.
    pub(super) fn forget_played(&mut self) {
        if let Some(p) = &mut self.sakinah.paused {
            p.ids.retain(|id| self.media.iter().any(|m| m.id == *id && !(m.playing && m.changed_ms > p.at_ms)));
            if p.ids.is_empty() {
                self.sakinah.paused = None;
            }
        }
    }

    // ---- what shows ---------------------------------------------------------------------------

    /// The pill's moment as a presence, if one is on.
    pub(super) fn prayer_moment(&self, now: u64) -> Option<Presence> {
        self.sakinah.moment_on(now).map(|(_, _, at)| Presence { kind: ActivityKind::Prayer, state: PresenceState::Moment, changed_ms: at })
    }

    /// Whether the next prayer's countdown waits in the stack.
    pub(super) fn prayer_countdown(&self, now: u64) -> bool {
        settings::current().sakinah_countdown && self.sakinah.times.is_some() && self.sakinah.moment_on(now).is_none()
    }

    /// Milliseconds until something here changes.
    pub(super) fn sakinah_wake_in(&self, now: u64) -> Option<u64> {
        let (s, utc) = (settings::current(), unix_now());
        let mut wake: Vec<u64> = Vec::new();
        if let Some((_, _, at)) = self.sakinah.moment_on(now) {
            wake.push(at + PRAYER_MOMENT_MS - now + 5);
        }
        if let (Some(p), true) = (&self.sakinah.paused, s.sakinah_resume_min > 0) {
            wake.push((p.at_ms + s.sakinah_resume_min as u64 * 60_000).saturating_sub(now) + 5);
        }
        if self.prayer_card_waits() {
            wake.push(50);
        }
        if self.sakinah.times.is_some() {
            // The minutes turn while they show; each due time to its second.
            wake.push((60 - utc.rem_euclid(60)) as u64 * 1000 + 20);
            wake.extend(self.sakinah.ledger.wake_in(self.sakinah.slots(), utc, &Wants::of(&s)).map(|t| t as u64 * 1000 + 20));
        }
        wake.into_iter().min()
    }

    fn prayer_clock(&self, utc: i64, l: SakinahLanguage) -> String {
        words::clock(utc + tz_offset_s(), clock_24h(), l)
    }

    /// "2:45 pm", or "began 40 min ago" when the reminder had to wait.
    fn prayer_when(&self, stage: Stage, slot: &Slot, l: SakinahLanguage) -> String {
        let utc = unix_now();
        match stage {
            Stage::Before if slot.at > utc => words::time_left(slot.at - utc, l),
            Stage::Follow => words::until(&self.prayer_clock(slot.end, l), l),
            _ if utc - slot.at >= 5 * 60 => words::began(utc - slot.at, l),
            _ => self.prayer_clock(slot.at, l),
        }
    }

    pub(super) fn prayer_pill(&self, now: u64) -> Option<PillContent> {
        let l = settings::current().sakinah_language;
        let rtl = l == SakinahLanguage::Arabic;
        if let Some((stage, slot, _)) = self.sakinah.moment_on(now) {
            return Some(PillContent::Prayer { rtl, head: words::heading(slot.prayer, l), detail: self.prayer_when(stage, &slot, l) });
        }
        let slot = next(self.sakinah.slots(), unix_now())?;
        Some(PillContent::Prayer { rtl, head: words::name(slot.prayer, l).to_string(), detail: words::time_left(slot.at - unix_now(), l) })
    }

    pub(super) fn prayer_card(&self) -> Option<PrayerCard> {
        let (s, utc) = (settings::current(), unix_now());
        let l = s.sakinah_language;
        let (_, place, _, days, slots) = self.sakinah.times.as_ref()?;
        // A place without a name goes unsaid.
        let at = |when: String| if place.name.is_empty() || place.name == UNNAMED { when } else { format!("{when} · {}", place.name) };
        let rtl = l == SakinahLanguage::Arabic;
        if let Some((stage, slot)) = self.sakinah.reminder {
            return Some(PrayerCard {
                rtl,
                title: words::heading(slot.prayer, l),
                sub: at(self.prayer_when(stage, &slot, l)),
                quote: words::quote(slot.day, slot.prayer, s.sakinah_text, l),
                times: Vec::new(),
                close: Some(words::close(l).to_string()),
                prayed: s.sakinah_follow.then(|| (words::prayed(l).to_string(), slot.day, slot.prayer)),
            });
        }
        let coming = next(slots, utc)?;
        let on = current(slots, utc).filter(|c| s.sakinah_follow && !self.sakinah.ledger.prayed(c.day, c.prayer));
        Some(PrayerCard {
            rtl,
            title: words::heading(coming.prayer, l),
            sub: at(words::time_left(coming.at - utc, l)),
            quote: None,
            times: self.prayer_day(days, &coming, &s),
            close: None,
            prayed: on.map(|c| (words::prayed_one(c.prayer, l), c.day, c.prayer)),
        })
    }

    /// Now Brief's prayer times: the ones the day's card shows.
    pub(super) fn brief_prayers(&self) -> Option<BriefPrayers> {
        let s = settings::current();
        let (_, _, _, days, slots) = self.sakinah.times.as_ref().filter(|_| s.sakinah_in_brief)?;
        let coming = next(slots, unix_now())?;
        Some(BriefPrayers { rtl: s.sakinah_language == SakinahLanguage::Arabic, times: self.prayer_day(days, &coming, &s) })
    }

    /// The times of the day `coming` is in, sunrise among them: after Isha the day to come is the
    /// one that counts.
    fn prayer_day(&self, days: &[DayTimes; 3], coming: &Slot, s: &Settings) -> Vec<PrayerTime> {
        let l = s.sakinah_language;
        let day = days.iter().find(|d| d.day == coming.day).unwrap_or(&days[1]);
        let mut times: Vec<PrayerTime> = PRAYERS
            .iter()
            .map(|p| PrayerTime {
                name: words::name(*p, l).to_string(),
                time: self.prayer_clock(day.at[*p as usize], l),
                next: *p == coming.prayer,
                prayed: s.sakinah_follow && self.sakinah.ledger.prayed(day.day, *p),
            })
            .collect();
        times.insert(1, PrayerTime { name: words::sunrise(l).to_string(), time: self.prayer_clock(day.sunrise, l), next: false, prayed: false });
        times
    }
}
