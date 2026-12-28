//! Sakinah, the Muslim companion: when each prayer comes in where the PC is, and what is due to
//! be said about it (a heads-up, the prayer's time, one follow-up). The pure part, worked out on
//! the PC; sakinah_worker.rs finds the place, sakinah_text.rs has the words, the app draws.

use serde::{Deserialize, Serialize};

use crate::settings::{PrayerMethod, Settings, WeatherCity};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Prayer {
    Fajr,
    Dhuhr,
    Asr,
    Maghrib,
    Isha,
}

pub const PRAYERS: [Prayer; 5] = [Prayer::Fajr, Prayer::Dhuhr, Prayer::Asr, Prayer::Maghrib, Prayer::Isha];

/// The pill's moment stays in front this long.
pub const PRAYER_MOMENT_MS: u64 = 8000;
/// Media pauses only for a prayer whose time came in this recently (seconds): waking the PC an
/// hour later doesn't stop the music.
const ADHAN_FRESH_S: i64 = 120;
/// The follow-up comes at least this long before the prayer's time ends (seconds).
const FOLLOW_BEFORE_END_S: i64 = 10 * 60;
const DAY_S: i64 = 86_400;
/// The morning's adhkar are not brought up this close to Dhuhr (seconds).
const ADHKAR_BEFORE_DHUHR_S: i64 = 20 * 60;

/// How the times are worked out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Calc {
    /// Never `Auto` (see [`method_for`]).
    pub method: PrayerMethod,
    pub hanafi_asr: bool,
    /// Minutes added to each prayer.
    pub adjust: [i32; 5],
}

impl Calc {
    pub fn of(s: &Settings, place: &WeatherCity) -> Calc {
        let method = if s.sakinah_method == PrayerMethod::Auto { method_for(&place.country) } else { s.sakinah_method };
        Calc { method, hanafi_asr: s.sakinah_hanafi_asr, adjust: s.sakinah_adjust_min }
    }
}

/// The method a country's own authority uses, by the name OpenStreetMap and Open-Meteo give it
/// in English; the Muslim World League's anywhere else.
pub fn method_for(country: &str) -> PrayerMethod {
    match country {
        "Egypt" | "Sudan" | "Libya" => PrayerMethod::Egyptian,
        "Saudi Arabia" | "Yemen" => PrayerMethod::UmmAlQura,
        "Pakistan" | "India" | "Bangladesh" | "Afghanistan" => PrayerMethod::Karachi,
        "United Arab Emirates" => PrayerMethod::Dubai,
        "Kuwait" => PrayerMethod::Kuwait,
        "Qatar" => PrayerMethod::Qatar,
        "Turkey" | "Türkiye" => PrayerMethod::Turkey,
        "Singapore" | "Malaysia" | "Indonesia" | "Brunei" => PrayerMethod::Singapore,
        "United States" | "United States of America" | "Canada" => PrayerMethod::NorthAmerica,
        "Iran" => PrayerMethod::Tehran,
        _ => PrayerMethod::MuslimWorldLeague,
    }
}

/// When Isha comes in.
enum Isha {
    /// The sun this far below the horizon (degrees).
    Angle(f64),
    /// Minutes after Maghrib.
    After(i64),
}

struct Rule {
    fajr: f64,
    isha: Isha,
    /// Maghrib at this angle instead of the sunset.
    maghrib: Option<f64>,
    /// The method's own minutes: sunrise, then Dhuhr, Asr and Maghrib.
    minutes: [i64; 4],
}

fn rule(m: PrayerMethod) -> Rule {
    let plain = |fajr, isha| Rule { fajr, isha, maghrib: None, minutes: [0; 4] };
    match m {
        PrayerMethod::Auto | PrayerMethod::MuslimWorldLeague => plain(18.0, Isha::Angle(17.0)),
        PrayerMethod::Egyptian => plain(19.5, Isha::Angle(17.5)),
        PrayerMethod::UmmAlQura => plain(18.5, Isha::After(90)),
        PrayerMethod::Karachi => plain(18.0, Isha::Angle(18.0)),
        PrayerMethod::Dubai => Rule { minutes: [-3, 3, 3, 3], ..plain(18.2, Isha::Angle(18.2)) },
        PrayerMethod::Kuwait => plain(18.0, Isha::Angle(17.5)),
        PrayerMethod::Qatar => plain(18.0, Isha::After(90)),
        PrayerMethod::Singapore => plain(20.0, Isha::Angle(18.0)),
        PrayerMethod::Turkey => Rule { minutes: [-7, 5, 4, 7], ..plain(18.0, Isha::Angle(17.0)) },
        PrayerMethod::NorthAmerica => plain(15.0, Isha::Angle(15.0)),
        PrayerMethod::Tehran => Rule { maghrib: Some(4.5), ..plain(17.7, Isha::Angle(14.0)) },
    }
}

/// The sun at a unix time: its declination (degrees) and the equation of time (seconds). The US
/// Naval Observatory's approximation, good to about a second of time for this century.
fn sun(t: f64) -> (f64, f64) {
    let d = t / DAY_S as f64 + 2_440_587.5 - 2_451_545.0;
    let g = (357.529 + 0.985_600_28 * d).to_radians();
    let q = 280.459 + 0.985_647_36 * d;
    let l = (q + 1.915 * g.sin() + 0.020 * (2.0 * g).sin()).to_radians();
    let e = (23.439 - 0.000_000_36 * d).to_radians();
    let ra = (e.cos() * l.sin()).atan2(l.cos()).to_degrees();
    let eqt = (q - ra + 180.0).rem_euclid(360.0) - 180.0;
    ((e.sin() * l.sin()).asin().to_degrees(), eqt * 240.0)
}

/// Solar noon of `day` (days since 1970, by the place's own sun).
fn transit(day: i64, lon: f64) -> f64 {
    let noon = (day * DAY_S + DAY_S / 2) as f64 - lon * 240.0;
    noon - sun(noon).1
}

/// When the sun stands `altitude(declination)` degrees high, before (`-1`) or after (`1`) noon;
/// `None` on a day it never does.
fn at_altitude(day: i64, (lat, lon): (f64, f64), side: f64, altitude: impl Fn(f64) -> f64) -> Option<f64> {
    let noon = transit(day, lon);
    let mut t = noon;
    // The sun moves on between noon and the time looked for: the second pass has it to the second.
    for _ in 0..3 {
        let (dec, eqt) = sun(t);
        let (la, de) = (lat.to_radians(), dec.to_radians());
        let cos = (altitude(dec).to_radians().sin() - la.sin() * de.sin()) / (la.cos() * de.cos());
        if !(-1.0..=1.0).contains(&cos) {
            return None;
        }
        let own_noon = (day * DAY_S + DAY_S / 2) as f64 - lon * 240.0 - eqt;
        t = own_noon + side * cos.acos().to_degrees() * 240.0;
    }
    Some(t)
}

/// The sun's upper edge on the horizon, refraction included.
const HORIZON: f64 = -0.833;

/// One day's times (unix seconds, whole minutes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DayTimes {
    pub day: i64,
    pub sunrise: i64,
    pub at: [i64; 5],
}

/// The prayers of `day` at a place. Where twilight lasts all night, Fajr and Isha keep to a part
/// of the night (a seventh above 48°, half elsewhere); where the sun doesn't rise or set that day,
/// the times are the nearest latitude's where it does.
pub fn day_times(day: i64, lat: f64, lon: f64, c: &Calc) -> DayTimes {
    let mut place = (lat.clamp(-89.0, 89.0), lon);
    let (rise, set) = loop {
        match (at_altitude(day, place, -1.0, |_| HORIZON), at_altitude(day, place, 1.0, |_| HORIZON)) {
            // A day (or night) under two hours, at the edge of the polar ones, has no room for prayers either.
            (Some(r), Some(s)) if (7200.0..=DAY_S as f64 - 7200.0).contains(&(s - r)) => break (r, s),
            // Ends at the latest at the equator, where the sun always rises.
            _ => place.0 -= 0.5 * place.0.signum(),
        }
    };
    let r = rule(c.method);
    let night = DAY_S as f64 - (set - rise);
    let part = night / if lat.abs() > 48.0 { 7.0 } else { 2.0 };
    let shadow = if c.hanafi_asr { 2.0 } else { 1.0 };
    let below = |angle: f64, side| at_altitude(day, place, side, move |_| -angle);
    let fajr = below(r.fajr, -1.0).map_or(rise - part, |t| t.max(rise - part));
    let noon = transit(day, lon);
    let asr = at_altitude(day, place, 1.0, |dec| (1.0 / (shadow + (place.0 - dec).abs().to_radians().tan())).atan().to_degrees()).unwrap_or(noon);
    // A polar day's sun only skims the horizon, with no shadow to tell noon from Asr by.
    let asr = asr.max(noon + (set - noon) / 5.0);
    let maghrib = r.maghrib.and_then(|a| below(a, 1.0)).unwrap_or(set).min(set + part / 2.0);
    let isha = match r.isha {
        Isha::Angle(a) => below(a, 1.0).map_or(set + part, |t| t.min(set + part)),
        // Umm al-Qura's calendar has Isha half an hour later in Ramadan.
        Isha::After(min) => (maghrib + (min * 60 + if c.method == PrayerMethod::UmmAlQura && hijri_month(day) == 9 { 1800 } else { 0 }) as f64).min(set + night / 2.0),
    };
    let nearest = |t: f64| (t / 60.0).round() as i64 * 60;
    // Dhuhr is once the sun has passed its height: never a minute early.
    let after = |t: f64| (t / 60.0).ceil() as i64 * 60;
    let own = |i: usize| c.adjust[i] as i64 * 60;
    // The methods' own minutes are for their countries: a far north night can be shorter than they are.
    let [sunrise_m, dhuhr_m, asr_m, maghrib_m] = if night > 5.0 * 3600.0 { r.minutes.map(|m| m * 60) } else { [0; 4] };
    DayTimes {
        day,
        sunrise: nearest(rise) + sunrise_m,
        at: [nearest(fajr) + own(0), after(noon) + dhuhr_m + own(1), nearest(asr) + asr_m + own(2), nearest(maghrib) + maghrib_m + own(3), nearest(isha) + own(4)],
    }
}

/// The Hijri month (1–12) of a day, by the tabular calendar: a sighted month can start a day
/// either side of it.
fn hijri_month(day: i64) -> i64 {
    let l = day + 2_440_588 - 1_948_440 + 10_632;
    let n = (l - 1) / 10_631;
    let l = l - 10_631 * n + 354;
    let j = ((10_985 - l) / 5_316) * ((50 * l) / 17_719) + (l / 5_670) * ((43 * l) / 15_238);
    let l = l - ((30 - j) / 15) * ((17_719 * j) / 50) - (j / 16) * ((15_238 * j) / 43) + 29;
    (24 * l) / 709
}

/// One prayer: when its time comes in, and until when the reminders count it as on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    pub day: i64,
    pub prayer: Prayer,
    pub at: i64,
    /// The next prayer's time; the sunrise for Fajr, the middle of the night for Isha.
    pub end: i64,
}

/// The day (days since 1970) by a place's own sun.
pub fn solar_day(now: i64, lon: f64) -> i64 {
    (now + (lon * 240.0) as i64).div_euclid(DAY_S)
}

/// Yesterday's, today's and tomorrow's prayers, in order.
pub fn slots(days: &[DayTimes; 3], next_fajr: i64) -> Vec<Slot> {
    let mut out = Vec::with_capacity(15);
    for (i, d) in days.iter().enumerate() {
        let fajr = days.get(i + 1).map_or(next_fajr, |n| n.at[0]);
        let ends = [d.sunrise, d.at[2], d.at[3], d.at[4], d.at[3] + (fajr - d.at[3]) / 2];
        for (k, prayer) in PRAYERS.into_iter().enumerate() {
            // Far north in summer Isha comes in after the middle of the night: until Fajr then.
            let end = if prayer == Prayer::Isha && ends[k] <= d.at[k] { fajr } else { ends[k] };
            out.push(Slot { day: d.day, prayer, at: d.at[k], end });
        }
    }
    out
}

/// Three days around `now`: their times and the prayers in them.
pub fn around(now: i64, place: &WeatherCity, c: &Calc) -> ([DayTimes; 3], Vec<Slot>) {
    let day = solar_day(now, place.lon);
    let times = |d| day_times(d, place.lat, place.lon, c);
    let days = [times(day - 1), times(day), times(day + 1)];
    let all = slots(&days, times(day + 2).at[0]);
    (days, all)
}

/// The prayer whose time it is now.
pub fn current(slots: &[Slot], now: i64) -> Option<Slot> {
    slots.iter().rev().find(|s| s.at <= now).copied().filter(|s| now < s.end)
}

/// The next prayer to come in.
pub fn next(slots: &[Slot], now: i64) -> Option<Slot> {
    slots.iter().find(|s| s.at > now).copied()
}

/// The adhkar said once a day, in the morning and in the evening.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdhkarSet {
    Morning,
    Evening,
}

/// When a day's morning or evening adhkar are said.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AdhkarSlot {
    pub day: i64,
    pub set: AdhkarSet,
    pub at: i64,
    pub end: i64,
}

/// The morning's from Fajr until a little before Dhuhr, the evening's from Asr until a third of
/// the night is over: their best time comes first, and who missed it can still say them.
pub fn adhkar_slots(days: &[DayTimes; 3]) -> Vec<AdhkarSlot> {
    let slots = |(i, d): (usize, &DayTimes)| {
        let fajr = days.get(i + 1).map_or(d.at[0] + DAY_S, |n| n.at[0]);
        [
            AdhkarSlot { day: d.day, set: AdhkarSet::Morning, at: d.at[0], end: d.at[1] - ADHKAR_BEFORE_DHUHR_S },
            AdhkarSlot { day: d.day, set: AdhkarSet::Evening, at: d.at[2], end: d.at[3] + (fajr - d.at[3]) / 3 },
        ]
    };
    days.iter().enumerate().flat_map(slots).collect()
}

/// Minutes after its slot begins that each set is brought up; `None`: it isn't.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AdhkarWants {
    pub morning_min: Option<u32>,
    pub evening_min: Option<u32>,
}

impl AdhkarWants {
    pub fn of(s: &Settings) -> AdhkarWants {
        AdhkarWants { morning_min: s.sakinah_morning.then_some(s.sakinah_morning_min), evening_min: s.sakinah_evening.then_some(s.sakinah_evening_min) }
    }

    fn after(&self, set: AdhkarSet) -> Option<i64> {
        let min = if set == AdhkarSet::Morning { self.morning_min } else { self.evening_min };
        min.map(|m| m as i64 * 60)
    }
}

/// How far a day's adhkar were said.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Round {
    pub day: i64,
    pub set: AdhkarSet,
    /// The dhikr it is at, and how many times that one was said.
    pub at: usize,
    pub said: u32,
    pub done: bool,
}

/// What the settings ask to be told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wants {
    /// The reminder at each prayer's time.
    pub prayers: [bool; 5],
    /// Minutes before it.
    pub before_min: Option<u32>,
    /// Minutes after the reminder, unless "Prayed" was pressed.
    pub follow_min: Option<u32>,
}

impl Wants {
    pub fn of(s: &Settings) -> Wants {
        Wants {
            prayers: if s.sakinah_reminders { s.sakinah_prayers } else { [false; 5] },
            before_min: s.sakinah_before.then_some(s.sakinah_before_min),
            follow_min: s.sakinah_follow.then_some(s.sakinah_follow_min),
        }
    }

    fn wants(&self, p: Prayer) -> bool {
        self.prayers[p as usize]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Before,
    /// The prayer's time came in just now (media pauses).
    Adhan,
    Due,
    Follow,
}

/// What was told already and what was prayed, so a restart doesn't say it again
/// (%LOCALAPPDATA%\Pebbly\sakinah.json).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ledger {
    /// (day, prayer, stage, when)
    told: Vec<(i64, Prayer, Stage, i64)>,
    prayed: Vec<(i64, Prayer)>,
    adhkar: Vec<Round>,
}

impl Ledger {
    fn told_at(&self, s: &Slot, stage: Stage) -> Option<i64> {
        self.told.iter().find(|(d, p, st, _)| (*d, *p, *st) == (s.day, s.prayer, stage)).map(|t| t.3)
    }

    pub fn prayed(&self, day: i64, p: Prayer) -> bool {
        self.prayed.contains(&(day, p))
    }

    pub fn pray(&mut self, day: i64, p: Prayer) {
        if !self.prayed(day, p) {
            self.prayed.push((day, p));
        }
    }

    /// How far `day`'s `set` was said, if it was brought up or opened.
    pub fn round(&self, day: i64, set: AdhkarSet) -> Option<Round> {
        self.adhkar.iter().find(|r| (r.day, r.set) == (day, set)).copied()
    }

    /// Keeps where `r` is (and lets go of the days before yesterday).
    pub fn keep_round(&mut self, r: Round) {
        self.adhkar.retain(|x| (x.day, x.set) != (r.day, r.set) && (x.day - r.day).abs() <= 2);
        self.adhkar.push(r);
    }

    /// The adhkar to bring up now: each set once a day.
    pub fn adhkar_due(&self, slots: &[AdhkarSlot], now: i64, w: &AdhkarWants) -> Option<AdhkarSlot> {
        let due = |s: &&AdhkarSlot| w.after(s.set).is_some_and(|after| (s.at + after..s.end).contains(&now)) && self.round(s.day, s.set).is_none();
        slots.iter().find(due).copied()
    }

    /// The adhkar whose time it is and that aren't said to the end yet.
    pub fn adhkar_open(&self, slots: &[AdhkarSlot], now: i64, w: &AdhkarWants) -> Option<AdhkarSlot> {
        let open = |s: &&AdhkarSlot| w.after(s.set).is_some() && (s.at..s.end).contains(&now) && !self.round(s.day, s.set).is_some_and(|r| r.done);
        slots.iter().find(open).copied()
    }

    /// When the follow-up for `s` is due: some minutes after its reminder, pulled in to leave
    /// time to pray before it ends; `None` with no room for one.
    fn follow_at(&self, s: &Slot, w: &Wants) -> Option<i64> {
        let told = self.told_at(s, Stage::Due)?;
        let min = w.follow_min?;
        let at = (told + min as i64 * 60).min(s.end - FOLLOW_BEFORE_END_S);
        (at > told + 60).then_some(at)
    }

    /// What to say now, each thing once. `present`: someone is at the PC (it isn't locked);
    /// without them the reminders wait, and only the adhan's pause goes through.
    pub fn poll(&mut self, slots: &[Slot], now: i64, w: &Wants, present: bool) -> Vec<(Stage, Slot)> {
        let mut out = Vec::new();
        let mut tell = |l: &mut Ledger, stage, s: Slot, say: bool| {
            l.told.push((s.day, s.prayer, stage, now));
            if say {
                out.push((stage, s));
            }
        };
        if let Some(s) = current(slots, now) {
            if self.told_at(&s, Stage::Adhan).is_none() {
                tell(self, Stage::Adhan, s, now - s.at <= ADHAN_FRESH_S);
            }
            if present && w.wants(s.prayer) && !self.prayed(s.day, s.prayer) {
                if self.told_at(&s, Stage::Due).is_none() {
                    tell(self, Stage::Due, s, true);
                } else if self.told_at(&s, Stage::Follow).is_none() && self.follow_at(&s, w).is_some_and(|at| now >= at) {
                    tell(self, Stage::Follow, s, true);
                }
            }
        }
        if let (true, Some(s), Some(min)) = (present, next(slots, now), w.before_min) {
            if w.wants(s.prayer) && now >= s.at - min as i64 * 60 && self.told_at(&s, Stage::Before).is_none() {
                // With seconds to go the prayer's own reminder says it.
                tell(self, Stage::Before, s, s.at - now >= 60);
            }
        }
        // Three days are enough to know what was said.
        if let Some(today) = slots.get(5).map(|s| s.day) {
            self.told.retain(|t| (t.0 - today).abs() <= 2);
            self.prayed.retain(|t| (t.0 - today).abs() <= 2);
        }
        out
    }

    /// Seconds until [`Ledger::poll`] may have something new.
    pub fn wake_in(&self, slots: &[Slot], now: i64, w: &Wants) -> Option<i64> {
        let coming = next(slots, now);
        let before = coming.zip(w.before_min).map(|(s, min)| s.at - min as i64 * 60);
        let follow = current(slots, now).filter(|s| !self.prayed(s.day, s.prayer) && self.told_at(s, Stage::Follow).is_none()).and_then(|s| self.follow_at(&s, w));
        [coming.map(|s| s.at), before, follow].into_iter().flatten().filter(|t| *t > now).min().map(|t| t - now)
    }
}

impl Round {
    pub fn new(day: i64, set: AdhkarSet) -> Round {
        Round { day, set, at: 0, said: 0, done: false }
    }

    /// Said once more; `times` is each dhikr's count. The last of one goes on to the next, the
    /// last of all is done.
    pub fn say(&mut self, times: &[u32]) {
        self.said += 1;
        if self.said >= times.get(self.at).copied().unwrap_or(1) {
            self.skip(times.len());
        }
    }

    pub fn skip(&mut self, len: usize) {
        (self.at, self.said) = (self.at + 1, 0);
        if self.at >= len {
            (self.at, self.done) = (0, true);
        }
    }

    pub fn back(&mut self) {
        (self.at, self.said) = (self.at.saturating_sub(1), 0);
    }
}

/// Milliseconds until the next short dhikr, 0 when it is due: `pace_min` after the last one.
pub fn dhikr_in(last_ms: u64, now_ms: u64, pace_min: u32) -> u64 {
    (last_ms + pace_min as u64 * 60_000).saturating_sub(now_ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn city(country: &str, lat: f64, lon: f64) -> WeatherCity {
        WeatherCity { name: "x".into(), country: country.into(), lat, lon }
    }

    fn calc(method: PrayerMethod) -> Calc {
        Calc { method, hanafi_asr: false, adjust: [0; 5] }
    }

    /// 28 December 2026.
    const DAY: i64 = 20_815;

    /// "5:17"-style times of a day at an offset from UTC, sunrise second.
    fn minutes(t: &DayTimes, offset_h: i64) -> [i64; 6] {
        let m = |u: i64| (u + offset_h * 3600).rem_euclid(DAY_S) / 60;
        [m(t.at[0]), m(t.sunrise), m(t.at[1]), m(t.at[2]), m(t.at[3]), m(t.at[4])]
    }

    fn hm(times: [(i64, i64); 6]) -> [i64; 6] {
        times.map(|(h, m)| h * 60 + m)
    }

    fn near(got: [i64; 6], want: [i64; 6], within: i64) {
        assert!(got.iter().zip(want).all(|(g, w)| (g - w).abs() <= within), "{got:?} against {want:?}");
    }

    #[test]
    fn egypt_matches_the_survey_authority() {
        // Published for 28 December 2026 (alwafd.news/6035032).
        let e = calc(PrayerMethod::Egyptian);
        near(minutes(&day_times(DAY, 30.04, 31.24, &e), 2), hm([(5, 17), (6, 50), (11, 56), (14, 45), (17, 3), (18, 26)]), 1);
        near(minutes(&day_times(DAY, 31.20, 29.92, &e), 2), hm([(5, 24), (6, 58), (12, 2), (14, 47), (17, 6), (18, 30)]), 1);
    }

    #[test]
    fn every_place_has_ordered_times_all_year() {
        for lat in [-78.0, -54.8, -33.9, 0.0, 21.4, 30.0, 51.5, 59.9, 69.6, 78.2, 90.0] {
            for lon in [-179.9, -118.2, 0.0, 31.2, 139.7, 179.9] {
                for method in [PrayerMethod::MuslimWorldLeague, PrayerMethod::Egyptian, PrayerMethod::UmmAlQura, PrayerMethod::Turkey, PrayerMethod::Tehran] {
                    let c = Calc { hanafi_asr: true, ..calc(method) };
                    for day in (DAY..DAY + 366).step_by(9) {
                        let t = day_times(day, lat, lon, &c);
                        let line = [t.at[0], t.sunrise, t.at[1], t.at[2], t.at[3], t.at[4]];
                        assert!(line.windows(2).all(|w| w[0] < w[1]), "{lat} {lon} {method:?} {day}: {line:?}");
                        assert!(line[5] < day_times(day + 1, lat, lon, &c).at[0], "{lat} {lon} {method:?} {day}: Isha before the next Fajr");
                    }
                }
            }
        }
    }

    #[test]
    fn asr_and_the_corrections_move_their_own_prayer() {
        let base = day_times(DAY, 30.04, 31.24, &calc(PrayerMethod::Egyptian));
        let hanafi = day_times(DAY, 30.04, 31.24, &Calc { hanafi_asr: true, ..calc(PrayerMethod::Egyptian) });
        assert!(hanafi.at[2] - base.at[2] > 25 * 60, "later");
        assert_eq!((hanafi.at[0], hanafi.at[1], hanafi.at[3]), (base.at[0], base.at[1], base.at[3]));
        let moved = day_times(DAY, 30.04, 31.24, &Calc { adjust: [2, 0, 0, -3, 0], ..calc(PrayerMethod::Egyptian) });
        assert_eq!((moved.at[0] - base.at[0], moved.at[3] - base.at[3], moved.at[4]), (120, -180, base.at[4]));
    }

    #[test]
    fn umm_al_qura_waits_two_hours_in_ramadan() {
        // 1 Ramadan 1447: 18 February 2026; 28 December 2026 is in Rajab 1448.
        let gap = |day| {
            let t = day_times(day, 21.42, 39.83, &calc(PrayerMethod::UmmAlQura));
            (t.at[4] - t.at[3]) / 60
        };
        assert_eq!((hijri_month(20_502 + 5), hijri_month(DAY)), (9, 7));
        assert_eq!((gap(20_502 + 5), gap(DAY)), (120, 90));
    }

    #[test]
    fn the_method_follows_the_country() {
        assert_eq!(method_for("Egypt"), PrayerMethod::Egyptian);
        assert_eq!(method_for("Türkiye"), PrayerMethod::Turkey);
        assert_eq!(method_for("France"), PrayerMethod::MuslimWorldLeague);
        let s = Settings { sakinah_method: PrayerMethod::Karachi, ..Settings::default() };
        assert_eq!(Calc::of(&s, &city("Egypt", 30.0, 31.0)).method, PrayerMethod::Karachi, "a picked method wins");
    }

    /// Cairo's day around a time, as (slots, the times of the day asked for).
    fn cairo(now: i64) -> (Vec<Slot>, DayTimes) {
        let (days, all) = around(now, &city("Egypt", 30.04, 31.24), &calc(PrayerMethod::Egyptian));
        (all, days[1])
    }

    const ALL: Wants = Wants { prayers: [true; 5], before_min: Some(10), follow_min: Some(30) };

    #[test]
    fn the_adhkar_come_up_once_in_their_time() {
        let (days, _) = around(DAY * DAY_S + 43_200, &city("Egypt", 30.04, 31.24), &calc(PrayerMethod::Egyptian));
        let (all, t) = (adhkar_slots(&days), days[1]);
        let w = AdhkarWants { morning_min: Some(15), evening_min: Some(0) };
        let mut l = Ledger::default();
        let due = |l: &Ledger, now| l.adhkar_due(&all, now, &w).map(|s| (s.day, s.set));
        assert_eq!(due(&l, t.at[0] + 14 * 60), None);
        assert_eq!(due(&l, t.at[0] + 15 * 60), Some((t.day, AdhkarSet::Morning)));
        assert_eq!(due(&l, t.at[1] - 60), None, "too close to Dhuhr");
        assert_eq!(due(&l, t.at[2]), Some((t.day, AdhkarSet::Evening)));
        assert_eq!(due(&l, t.at[3] + 2 * 3600), Some((t.day, AdhkarSet::Evening)), "still in the first third of the night");
        assert_eq!(due(&l, t.at[3] + 6 * 3600), None);
        l.keep_round(Round::new(t.day, AdhkarSet::Evening));
        assert_eq!(due(&l, t.at[2] + 60), None, "brought up once");
        assert_eq!(l.adhkar_open(&all, t.at[2] + 60, &w).map(|s| s.set), Some(AdhkarSet::Evening), "but still there to say");
        l.keep_round(Round { done: true, ..Round::new(t.day, AdhkarSet::Evening) });
        assert_eq!(l.adhkar_open(&all, t.at[2] + 60, &w), None);
        assert_eq!(l.adhkar_due(&all, t.at[0] + 3600, &AdhkarWants { morning_min: None, ..w }), None, "switched off");
    }

    #[test]
    fn a_round_counts_goes_on_and_ends() {
        let times = [1, 3, 1];
        let mut r = Round::new(DAY, AdhkarSet::Morning);
        r.say(&times);
        r.say(&times);
        assert_eq!((r.at, r.said, r.done), (1, 1, false));
        r.say(&times);
        r.say(&times);
        assert_eq!((r.at, r.said), (2, 0));
        r.back();
        assert_eq!((r.at, r.said), (1, 0), "from its first again");
        r.skip(3);
        r.say(&times);
        assert!(r.done);
    }

    #[test]
    fn an_older_ledger_still_reads() {
        let l: Ledger = serde_json::from_str(r#"{"told": [], "prayed": [[20815, "fajr"]]}"#).unwrap();
        assert!(l.prayed(DAY, Prayer::Fajr) && l.round(DAY, AdhkarSet::Morning).is_none());
    }

    #[test]
    fn a_short_dhikr_waits_its_pace() {
        assert_eq!(dhikr_in(1_000, 1_000, 30), 30 * 60_000);
        assert_eq!(dhikr_in(1_000, 1_000 + 31 * 60_000, 30), 0);
    }

    #[test]
    fn a_prayer_is_on_until_the_next_and_fajr_until_the_sunrise() {
        let (all, t) = cairo(DAY * DAY_S + 43_200);
        assert_eq!(current(&all, t.at[2] + 60).map(|s| (s.prayer, s.end)), Some((Prayer::Asr, t.at[3])));
        assert_eq!(current(&all, t.sunrise + 60), None, "between the sunrise and Dhuhr");
        assert_eq!(next(&all, t.sunrise + 60).map(|s| s.prayer), Some(Prayer::Dhuhr));
        let isha = current(&all, t.at[4] + 60).unwrap();
        assert!(isha.end > t.at[4] && isha.end < t.at[4] + 8 * 3600, "to the middle of the night");
        assert_eq!(next(&all, t.at[4] + 60).map(|s| (s.prayer, s.day)), Some((Prayer::Fajr, DAY + 1)));
    }

    #[test]
    fn each_thing_is_said_once() {
        let (all, t) = cairo(DAY * DAY_S + 43_200);
        let asr = t.at[2];
        let mut l = Ledger::default();
        l.pray(DAY, Prayer::Dhuhr);
        let mut say = |now| l.poll(&all, now, &ALL, true).into_iter().map(|(st, s)| (st, s.prayer)).collect::<Vec<_>>();
        assert_eq!(say(asr - 601), vec![]);
        assert_eq!(say(asr - 600), vec![(Stage::Before, Prayer::Asr)]);
        assert_eq!(say(asr - 300), vec![]);
        assert_eq!(say(asr), vec![(Stage::Adhan, Prayer::Asr), (Stage::Due, Prayer::Asr)]);
        assert_eq!(say(asr + 60), vec![]);
        assert_eq!(say(asr + 1800), vec![(Stage::Follow, Prayer::Asr)]);
        assert_eq!(say(asr + 3600), vec![], "one follow-up only");
    }

    #[test]
    fn prayed_ends_the_reminding() {
        let (all, t) = cairo(DAY * DAY_S + 43_200);
        let mut l = Ledger::default();
        l.poll(&all, t.at[2], &ALL, true);
        l.pray(DAY, Prayer::Asr);
        assert!(l.poll(&all, t.at[2] + 1800, &ALL, true).is_empty());
        assert_eq!(l.wake_in(&all, t.at[2] + 60, &ALL), Some(t.at[3] - 600 - t.at[2] - 60), "Maghrib's heads-up next");
    }

    #[test]
    fn a_locked_pc_is_told_on_the_unlock_while_the_time_runs() {
        let (all, t) = cairo(DAY * DAY_S + 43_200);
        let mut l = Ledger::default();
        let stages = |v: Vec<(Stage, Slot)>| v.into_iter().map(|x| x.0).collect::<Vec<_>>();
        assert_eq!(stages(l.poll(&all, t.at[2], &ALL, false)), vec![Stage::Adhan], "the music still pauses");
        assert_eq!(stages(l.poll(&all, t.at[2] + 2400, &ALL, true)), vec![Stage::Due], "back at the PC");
        assert!(l.poll(&all, t.at[2] + 2460, &ALL, true).is_empty(), "the follow-up counts from then");
        // Woken with Asr long over: only what is on now.
        let mut l = Ledger::default();
        let got = l.poll(&all, t.at[3] + 1200, &ALL, true);
        assert_eq!(got.iter().map(|(st, s)| (*st, s.prayer)).collect::<Vec<_>>(), vec![(Stage::Due, Prayer::Maghrib)], "too late to pause for");
    }

    #[test]
    fn the_follow_up_leaves_time_to_pray() {
        let (all, t) = cairo(DAY * DAY_S + 43_200);
        let late = Wants { follow_min: Some(120), ..ALL };
        let mut l = Ledger::default();
        l.poll(&all, t.at[3], &late, true);
        assert_eq!(l.follow_at(&current(&all, t.at[3]).unwrap(), &late), Some(t.at[4] - 600), "before Isha, not after it");
        let mut l = Ledger::default();
        l.poll(&all, t.at[4] - 660, &late, true);
        assert_eq!(l.follow_at(&current(&all, t.at[3]).unwrap(), &late), None, "told minutes before the end: no room");
    }

    #[test]
    fn a_prayer_switched_off_is_silent_but_still_pauses() {
        let (all, t) = cairo(DAY * DAY_S + 43_200);
        let w = Wants { prayers: [true, true, false, true, true], ..ALL };
        let mut l = Ledger::default();
        assert!(l.poll(&all, t.at[2] - 300, &w, true).iter().all(|(_, s)| s.prayer != Prayer::Asr));
        assert_eq!(l.poll(&all, t.at[2], &w, true).iter().map(|x| x.0).collect::<Vec<_>>(), vec![Stage::Adhan]);
    }

    #[test]
    fn the_ledger_survives_a_restart() {
        let (all, t) = cairo(DAY * DAY_S + 43_200);
        let mut l = Ledger::default();
        l.poll(&all, t.at[2], &ALL, true);
        l.pray(DAY, Prayer::Asr);
        let mut back: Ledger = serde_json::from_str(&serde_json::to_string(&l).unwrap()).unwrap();
        assert_eq!(back, l);
        assert!(back.poll(&all, t.at[2] + 5, &ALL, true).is_empty());
    }
}
