//! Sakinah in the app: the prayer times worked out for the place its worker found, what is due
//! said once (the pill's moment, the reminder's card opening by itself), the adhkar offered (their
//! window is pebbly-settings.exe's), what plays paused at a prayer's time, and the pill's and the
//! card's contents.

use super::*;
use crate::activities::sakinah::{
    adhkar_slots, around, dhikr_in, next, solar_day, AdhkarSet, AdhkarSlot, AdhkarWants, Calc, DayTimes, Ledger, Slot, Stage, Wants, ADHKAR_OFFER_MS, PRAYERS, PRAYER_MOMENT_MS,
};
use crate::activities::sakinah_adhkar::short;
use crate::activities::sakinah_text as words;
use crate::activities::sakinah_worker::{place_of, read_ledger, read_rounds, write_ledger, PlaceMailbox, SakinahWorker};
use crate::activities::weather_worker::{ask_location, Place, UNNAMED};
use crate::activities::wellbeing_worker::idle_ms;
use crate::platform::os::clock_24h;
use crate::platform::sound;
use crate::render::card::{AdhkarCard, BriefPrayers, PrayerCard, PrayerTime};
use crate::settings::{SakinahLanguage, WeatherCity};

/// The times around now, after the day, place and rules they were worked out for.
type Times = (i64, WeatherCity, Calc, [DayTimes; 3], Vec<Slot>);

/// The adhkar come up only for someone at the PC: a key or the mouse within this long.
const AT_THE_PC_MS: u64 = 2 * 60_000;

/// What Sakinah says now; without anything its card shows the day.
#[derive(Clone, Copy, Debug, PartialEq)]
enum View {
    Reminder(Stage, Slot),
    Adhkar(i64, AdhkarSet),
    /// The `n`th short dhikr.
    Dhikr(usize),
}

impl View {
    /// How long its moment lasts in the pill.
    fn lasts_ms(self) -> u64 {
        if matches!(self, View::Adhkar(..)) { ADHKAR_OFFER_MS } else { PRAYER_MOMENT_MS }
    }
}

pub(super) struct Sakinah {
    pub(super) worker: SakinahWorker,
    mailbox: PlaceMailbox,
    place: Option<WeatherCity>,
    times: Option<Times>,
    ledger: Ledger,
    /// The pill's moment, and since when.
    moment: Option<(View, u64)>,
    /// What the card shows; without one it shows the day.
    view: Option<View>,
    /// The view's card still has to open: a fullscreen app or another card was in the way.
    pending: bool,
    /// When the last short dhikr showed (or Pebbly started).
    dhikr_ms: u64,
}

impl Sakinah {
    pub(super) fn start() -> Self {
        let mailbox = PlaceMailbox::default();
        let place = place_of(&settings::current());
        let worker = SakinahWorker::start(place, mailbox.clone(), crate::platform::windows::post_sakinah);
        Sakinah { worker, mailbox, place: None, times: None, ledger: read_ledger(), moment: None, view: None, pending: false, dhikr_ms: now_ms() }
    }

    /// The place the settings ask for; Windows asks the user first if it is the PC's own.
    pub(super) fn set_place(&self, s: &Settings) {
        let place = place_of(s);
        if place == Place::Locate {
            let worker = self.worker.clone();
            ask_location(move || worker.set_place(Place::Locate));
        }
        self.worker.set_place(place);
    }

    /// The worker's place, new or gone.
    pub(super) fn take_place(&mut self) {
        self.place = self.mailbox.lock().ok().and_then(|p| p.clone());
    }

    fn slots(&self) -> &[Slot] {
        self.times.as_ref().map_or(&[], |t| &t.4)
    }

    /// The moment while it lasts.
    fn moment_on(&self, now: u64) -> Option<(View, u64)> {
        self.moment.filter(|(v, at)| now.saturating_sub(*at) < v.lasts_ms())
    }

    /// When a prayer's moment on the island began (the adhkar never come over a full screen).
    pub(super) fn moment_since(&self) -> Option<u64> {
        self.moment.filter(|(v, _)| matches!(v, View::Reminder(..))).map(|(_, at)| at)
    }

    /// The adhkar's times around now.
    fn adhkar_slots(&self) -> Vec<AdhkarSlot> {
        self.times.as_ref().map(|t| adhkar_slots(&t.3)).unwrap_or_default()
    }

    /// Puts `v` in the pill, and in the card it opens.
    fn say(&mut self, v: View, now: u64) {
        (self.moment, self.view) = (Some((v, now)), Some(v));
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
        if !s.enabled || !s.sakinah_on {
            (self.sakinah.moment, self.sakinah.view, self.sakinah.pending) = (None, None, false);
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
                    if s.sakinah_pause_media {
                        self.pause_for_prayer();
                    }
                }
                Stage::Before => self.sakinah.moment = Some((View::Reminder(*stage, *slot), now)),
                Stage::Due => {
                    self.sakinah.say(View::Reminder(*stage, *slot), now);
                    // Sakinah's card, already open, goes over to it by itself.
                    self.sakinah.pending = self.open != Some(OpenCard::Activity(ActivityKind::Prayer));
                    if s.sakinah_fullscreen || !self.fullscreen {
                        sound::play(&s.sakinah_sound, &s.sakinah_sound_file);
                    }
                }
            }
        }
        if !said.is_empty() {
            write_ledger(&self.sakinah.ledger);
        }
        self.tick_adhkar(now, utc, &s);
        // Its time over: nothing left to remind of. Its card closed: the day again.
        if let Some(view) = self.sakinah.view {
            let over = matches!(view, View::Reminder(_, slot) if utc >= slot.end);
            let shown = self.open == Some(OpenCard::Activity(ActivityKind::Prayer));
            if (over || (!self.sakinah.pending && self.sakinah.moment_on(now).is_none())) && !shown {
                (self.sakinah.view, self.sakinah.pending) = (None, false);
            }
        }
    }

    /// Offers the morning's or the evening's adhkar once in their time, and a short dhikr at
    /// its pace: only to someone at the PC, never over a full screen, a card or a prayer's
    /// reminder, and not in the quiet hours.
    fn tick_adhkar(&mut self, now: u64, utc: i64, s: &Settings) {
        let busy = self.sakinah.view.is_some() || self.sakinah.moment_on(now).is_some() || self.open.is_some() || self.card_state != CardState::Closed;
        if busy || self.fullscreen || self.away_log.locked() || quiet_now() {
            return;
        }
        let due = self.sakinah.ledger.adhkar_due(&self.sakinah.adhkar_slots(), utc, &AdhkarWants::of(s));
        let short_due = s.sakinah_dhikr && dhikr_in(self.sakinah.dhikr_ms, now, s.sakinah_dhikr_pace.minutes()) == 0;
        if (due.is_none() && !short_due) || idle_ms() > AT_THE_PC_MS {
            return;
        }
        // Either way the next short one is a whole pace away.
        self.sakinah.dhikr_ms = now;
        if let Some(slot) = due {
            log(&format!("sakinah: {:?} adhkar", slot.set));
            self.sakinah.ledger.brought(&slot);
            write_ledger(&self.sakinah.ledger);
            self.sakinah.say(View::Adhkar(slot.day, slot.set), now);
            self.sakinah.pending = true;
        } else {
            // By the clock, so a restart doesn't begin with the same one.
            let n = utc / (s.sakinah_dhikr_pace.minutes() as i64 * 60);
            self.sakinah.say(View::Dhikr(n as usize), now);
        }
    }

    /// The adhkar's window: the ones offered, or whose time it is from the day's card.
    pub(super) fn open_adhkar(&mut self) {
        let offered = if let Some(View::Adhkar(day, set)) = self.sakinah.view { Some((day, set)) } else { None };
        let open = || read_rounds().open(&self.sakinah.adhkar_slots(), unix_now(), &AdhkarWants::of(&settings::current())).map(|s| (s.day, s.set));
        if let Some((day, set)) = offered.or_else(open) {
            open_settings_with(&["--adhkar", set.id(), &day.to_string()]);
        }
        (self.sakinah.moment, self.sakinah.view) = (None, None);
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

    /// Opens the reminder's card, for as long as the settings say (the adhkar's offer: 5 seconds).
    pub(super) fn open_prayer_card(&mut self) -> Result<()> {
        let which = OpenCard::Activity(ActivityKind::Prayer);
        self.open_card(which, false)?;
        if self.open == Some(which) {
            self.brief_auto = true;
            let ms = if matches!(self.sakinah.view, Some(View::Adhkar(..))) { ADHKAR_OFFER_MS as u32 } else { settings::current().sakinah_card_s * 1000 };
            unsafe { SetTimer(Some(self.main.hwnd), TIMER_BRIEF_IDLE, ms, None) };
        }
        Ok(())
    }

    /// The reminder's card, out by itself: a click in the user's own window leaves it.
    pub(super) fn prayer_card_auto(&self) -> bool {
        self.brief_auto && self.open == Some(OpenCard::Activity(ActivityKind::Prayer))
    }

    fn pause_for_prayer(&mut self) {
        let playing: Vec<u32> = self.media.iter().filter(|m| m.playing).map(|m| m.id).collect();
        log(&format!("sakinah: pausing {} session(s)", playing.len()));
        for id in playing {
            self.media_worker.send(id, MediaCommand::Pause);
        }
    }

    // ---- what shows ---------------------------------------------------------------------------

    /// The pill's moment as a presence, if one is on.
    pub(super) fn prayer_moment(&self, now: u64) -> Option<Presence> {
        self.sakinah.moment_on(now).map(|(_, at)| Presence { kind: ActivityKind::Prayer, state: PresenceState::Moment, changed_ms: at })
    }

    /// Whether the next prayer's countdown waits in the stack: only shortly before it, unless the
    /// settings want it all day.
    pub(super) fn prayer_countdown(&self, now: u64) -> bool {
        let (s, utc) = (settings::current(), unix_now());
        let near = |slot: Slot| s.sakinah_countdown_always || slot.at - utc <= s.sakinah_before_min as i64 * 60;
        s.sakinah_countdown && self.sakinah.moment_on(now).is_none() && next(self.sakinah.slots(), utc).is_some_and(near)
    }

    /// Milliseconds until something here changes.
    pub(super) fn sakinah_wake_in(&self, now: u64) -> Option<u64> {
        let (s, utc) = (settings::current(), unix_now());
        let mut wake: Vec<u64> = Vec::new();
        if let Some((v, at)) = self.sakinah.moment_on(now) {
            wake.push(at + v.lasts_ms() - now + 5);
        }
        if self.prayer_card_waits() {
            wake.push(50);
        }
        if self.sakinah.times.is_some() {
            // The minutes turn while they show; each due time to its second.
            wake.push((60 - utc.rem_euclid(60)) as u64 * 1000 + 20);
            wake.extend(self.sakinah.ledger.wake_in(self.sakinah.slots(), utc, &Wants::of(&s)).map(|t| t as u64 * 1000 + 20));
        }
        if s.enabled && s.sakinah_on && s.sakinah_dhikr {
            // Due but held back (nobody at the PC, a card open): looked at again in a minute.
            let wait = dhikr_in(self.sakinah.dhikr_ms, now, s.sakinah_dhikr_pace.minutes());
            wake.push(if wait == 0 { 60_000 } else { wait + 5 });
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
            _ if utc - slot.at >= 5 * 60 => words::began(utc - slot.at, l),
            _ => self.prayer_clock(slot.at, l),
        }
    }

    pub(super) fn prayer_pill(&self, now: u64) -> Option<PillContent> {
        let l = settings::current().sakinah_language;
        let rtl = l == SakinahLanguage::Arabic;
        if let Some((view, _)) = self.sakinah.moment_on(now) {
            return Some(match view {
                View::Reminder(stage, slot) => PillContent::Prayer { rtl, head: words::heading(slot.prayer, l), detail: self.prayer_when(stage, &slot, l) },
                View::Adhkar(_, set) => PillContent::Prayer { rtl, head: words::adhkar(set, l).into(), detail: words::their_time(l).into() },
                View::Dhikr(n) => PillContent::Dhikr { text: short(n).arabic },
            });
        }
        let slot = next(self.sakinah.slots(), unix_now())?;
        Some(PillContent::Prayer { rtl, head: words::name(slot.prayer, l).to_string(), detail: words::time_left(slot.at - unix_now(), l) })
    }

    pub(super) fn sakinah_card(&self) -> Option<CardContent> {
        let l = settings::current().sakinah_language;
        if let Some(View::Dhikr(n)) = self.sakinah.view {
            let (d, arabic) = (short(n), l == SakinahLanguage::Arabic);
            return Some(CardContent::Adhkar(Box::new(AdhkarCard {
                rtl: arabic,
                title: words::dhikr(l).into(),
                arabic: d.arabic.into(),
                english: (!arabic).then(|| d.english.into()),
                source: if arabic { d.source.1 } else { d.source.0 }.into(),
                close: words::close(l).into(),
            })));
        }
        self.prayer_card().map(|c| CardContent::Prayer(Box::new(c)))
    }

    fn prayer_card(&self) -> Option<PrayerCard> {
        let (s, utc) = (settings::current(), unix_now());
        let l = s.sakinah_language;
        let (_, place, _, days, slots) = self.sakinah.times.as_ref()?;
        // A place without a name goes unsaid.
        let at = |when: String| if place.name.is_empty() || place.name == UNNAMED { when } else { format!("{when} · {}", place.name) };
        let rtl = l == SakinahLanguage::Arabic;
        if let Some(View::Adhkar(_, set)) = self.sakinah.view {
            return Some(PrayerCard {
                rtl,
                title: words::adhkar(set, l).into(),
                sub: words::their_time(l).into(),
                quote: None,
                times: Vec::new(),
                close: None,
                adhkar: Some(words::start(set, l).into()),
            });
        }
        if let Some(View::Reminder(stage, slot)) = self.sakinah.view {
            return Some(PrayerCard {
                rtl,
                title: words::heading(slot.prayer, l),
                sub: at(self.prayer_when(stage, &slot, l)),
                quote: words::quote(slot.day, slot.prayer, s.sakinah_text),
                times: Vec::new(),
                close: Some(words::close(l).to_string()),
                adhkar: None,
            });
        }
        let coming = next(slots, utc)?;
        Some(PrayerCard {
            rtl,
            title: words::heading(coming.prayer, l),
            sub: at(words::time_left(coming.at - utc, l)),
            quote: None,
            times: self.prayer_day(days, &coming, &s),
            close: None,
            adhkar: read_rounds().open(&adhkar_slots(days), utc, &AdhkarWants::of(&s)).map(|a| words::adhkar(a.set, l).into()),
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
            })
            .collect();
        times.insert(1, PrayerTime { name: words::sunrise(l).to_string(), time: self.prayer_clock(day.sunrise, l), next: false });
        times
    }
}
