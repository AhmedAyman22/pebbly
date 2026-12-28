//! Quick reminders: the list kept on disk, what is due, and when a repeating one comes again.
//! The pure part (local times are unix seconds already shifted to local); reminder_parse.rs reads
//! what's typed, app/reminders_ui.rs runs it.

use std::path::Path;

use serde::{Deserialize, Serialize};

use super::football::civil_from_days;
use super::weather::clock_text;

pub(super) const DAY: i64 = 86_400;
/// The snooze button's wait.
pub const SNOOZE_S: i64 = 10 * 60;
/// Every day of the week, as `Every::Weeks` has them.
pub(super) const ALL_DAYS: u8 = 0b111_1111;
const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// Windows' clock rules: unix seconds to local ones (`false`), or back (`true`).
pub type Zone<'a> = &'a dyn Fn(i64, bool) -> i64;

/// 0 is Monday (1 January 1970 was a Thursday).
pub(super) fn weekday_of(day: i64) -> i64 {
    (day + 3).rem_euclid(7)
}

/// The day count of a date, `None` when there is no such date.
pub(super) fn day_count(year: i64, month: i64, day: i64) -> Option<i64> {
    let (y, m) = if month <= 2 { (year - 1, month + 9) } else { (year, month - 3) };
    let days = 365 * y + y.div_euclid(4) - y.div_euclid(100) + y.div_euclid(400) + (153 * m + 2) / 5 + day - 1 - 719_468;
    (civil_from_days(days) == (year, month, day)).then_some(days)
}

/// The day of `month`, or its last one when the month is shorter (the 31st, 29 February).
pub(super) fn day_or_last(year: i64, month: i64, day: i64) -> i64 {
    (0..4).find_map(|back| day_count(year, month, day - back)).unwrap_or(0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Every {
    Minutes(i64),
    Days(i64),
    /// Every `n` weeks on `days` (bit 0 is Monday).
    Weeks { n: i64, days: u8 },
    Months { n: i64, day: i64 },
    Years { n: i64, month: i64, day: i64 },
}

/// How a reminder repeats, and its time of day (seconds; past 24 hours for a night's small hours).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Repeat {
    pub every: Every,
    pub secs: i64,
    /// The last moment it may come (local); none, it never ends.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<i64>,
}

impl Repeat {
    /// Whether a day may be the first one.
    pub(super) fn falls_on(&self, d: i64) -> bool {
        let (y, m, _) = civil_from_days(d);
        match self.every {
            Every::Minutes(_) | Every::Days(_) => true,
            Every::Weeks { days, .. } => days >> weekday_of(d) & 1 == 1,
            Every::Months { day, .. } => day_or_last(y, m, day) == d,
            Every::Years { month, day, .. } => m == month && day_or_last(y, m, day) == d,
        }
    }

    /// The day after `d` it comes on, `d` being one.
    fn day_after(&self, d: i64) -> i64 {
        let (y, m, _) = civil_from_days(d);
        match self.every {
            Every::Minutes(_) => d,
            Every::Days(n) => d + n.max(1),
            Every::Weeks { n, days } => {
                let monday = d - weekday_of(d);
                let on = |from: i64, to: i64| (from..to).find(|x| days >> weekday_of(*x) & 1 == 1);
                let then = monday + 7 * n.max(1);
                on(d + 1, monday + 7).or_else(|| on(then, then + 7)).unwrap_or(d + 7)
            }
            Every::Months { n, day } => {
                let months = y * 12 + m - 1 + n.max(1);
                day_or_last(months.div_euclid(12), months.rem_euclid(12) + 1, day)
            }
            Every::Years { n, month, day } => day_or_last(y + n.max(1), month, day),
        }
    }

    /// Whether it still comes on a day (a night's small hours belong to the day before them).
    pub(super) fn reaches(&self, d: i64) -> bool {
        self.until.is_none_or(|u| d * DAY + self.secs.min(DAY - 1) <= u)
    }

    /// The occurrences around `now`, counted from the one at `at` (UTC): the last one come by
    /// then (`at` itself if none has since), and the first one after, `None` past its end.
    pub(super) fn around(&self, at: i64, now: i64, zone: Zone) -> (i64, Option<i64>) {
        if let Every::Minutes(n) = self.every {
            let step = n.max(1) * 60;
            let end = self.until.map(|u| zone(u, true));
            let last = at + (end.map_or(now, |e| e.min(now)) - at).max(0) / step * step;
            return (last, Some(last + step).filter(|next| end.is_none_or(|e| *next <= e)));
        }
        // To the nearest day: a clock change may have moved it by an hour.
        let mut d = (zone(at, false) - self.secs + DAY / 2).div_euclid(DAY);
        let mut last = at;
        loop {
            d = self.day_after(d);
            if !self.reaches(d) {
                return (last, None);
            }
            let next = zone(d * DAY + self.secs, true);
            if next > now && next > last {
                return (last, Some(next));
            }
            last = next.max(last);
        }
    }

    /// "Every day 17:00", "Every Sun–Thu 09:00", "Every 2 hours".
    pub fn label(&self) -> String {
        let nth = |n: i64, one: &str| if n > 1 { format!("Every {n} {one}s") } else { format!("Every {one}") };
        let what = match self.every {
            Every::Minutes(n) if n % 60 == 0 => return nth(n / 60, "hour"),
            Every::Minutes(n) => return nth(n, "minute"),
            Every::Days(n) => nth(n, "day"),
            Every::Weeks { n: 1, days: ALL_DAYS } => "Every day".into(),
            Every::Weeks { n: 1, days } => format!("Every {}", days_text(days)),
            Every::Weeks { n, days } => format!("Every {n} weeks, {}", days_text(days)),
            Every::Months { n, day } => format!("{} on the {day}{}", nth(n, "month"), suffix(day)),
            Every::Years { n, month, day } => format!("{} on {day} {}", nth(n, "year"), MONTHS[(month - 1).clamp(0, 11) as usize]),
        };
        format!("{what} {}", clock_text(self.secs).0)
    }

    /// The label and its end: "Every day 17:00 until 5 Jan", "Every 2 hours until 18:00".
    pub fn label_until(&self, now_local: i64) -> String {
        let Some(until) = self.until else { return self.label() };
        let (day, today) = (until.div_euclid(DAY), now_local.div_euclid(DAY));
        let (y, m, d) = civil_from_days(day);
        let mut end = Vec::new();
        let all_day = until.rem_euclid(DAY) == DAY - 1;
        if all_day || day != today {
            end.push(format!("{d} {}", MONTHS[(m - 1) as usize]));
            if (day - today).abs() > 180 {
                end.push(y.to_string());
            }
        }
        if !all_day {
            end.push(clock_text(until).0);
        }
        format!("{} until {}", self.label(), end.join(" "))
    }
}

fn suffix(n: i64) -> &'static str {
    match (n % 10, n / 10) {
        (_, 1) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    }
}

/// "Mon, Thu"; three or more in a row as "Sun–Thu", over the week's end too.
fn days_text(days: u8) -> String {
    let on = |d: usize| days >> (d % 7) & 1 == 1;
    if days & ALL_DAYS == ALL_DAYS {
        return "day".into();
    }
    let count = (0..7).filter(|d| on(*d)).count();
    let start = (0..7).find(|d| on(*d) && !on(d + 6));
    match start {
        Some(s) if count >= 3 && (s..s + count).all(on) => format!("{}–{}", DAYS[s], DAYS[(s + count - 1) % 7]),
        _ => (0..7).filter(|d| on(*d)).map(|d| DAYS[d]).collect::<Vec<_>>().join(", "),
    }
}

/// "Today", "Tomorrow", "Fri 1 Jan", and the year too for a day more than half a year away.
pub fn day_text(at_local: i64, now_local: i64) -> String {
    let day = at_local.div_euclid(DAY);
    match day - now_local.div_euclid(DAY) {
        0 => "Today".into(),
        1 => "Tomorrow".into(),
        -1 => "Yesterday".into(),
        away => {
            let date = clock_text(at_local).1;
            if away.abs() > 180 { format!("{date} {}", civil_from_days(day).0) } else { date }
        }
    }
}

/// "Today 17:00" of a local time.
pub fn when_text(at_local: i64, now_local: i64) -> String {
    format!("{} {}", day_text(at_local, now_local), clock_text(at_local).0)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reminder {
    pub id: u64,
    pub text: String,
    /// When it's for (a repeating one: this time).
    pub at_utc: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeat: Option<Repeat>,
    /// Put off until then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snoozed_utc: Option<i64>,
    /// It has rung, and waits for Done (not kept: after a restart it rings again).
    #[serde(skip)]
    pub rung: bool,
}

impl Reminder {
    /// When it rings.
    pub fn due_utc(&self) -> i64 {
        self.snoozed_utc.unwrap_or(self.at_utc)
    }
}

/// The reminders not done yet, the soonest first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reminders {
    items: Vec<Reminder>,
}

impl Reminders {
    /// No file is no reminders; a file that can't be read as such is put aside, not written over.
    pub fn load(path: &Path) -> Reminders {
        let Ok(text) = std::fs::read_to_string(path) else { return Reminders::default() };
        match serde_json::from_str::<Vec<Reminder>>(&text) {
            Ok(items) => {
                let mut r = Reminders { items };
                r.sort();
                r
            }
            Err(_) => {
                let _ = std::fs::rename(path, path.with_extension("json.bad"));
                Reminders::default()
            }
        }
    }

    /// Writes a temporary file, then renames it over the target.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(&self.items).map_err(std::io::Error::other)?)?;
        std::fs::rename(&tmp, path)
    }

    fn sort(&mut self) {
        self.items.sort_by_key(|r| (r.due_utc(), r.id));
    }

    pub fn add(&mut self, text: String, at_utc: i64, repeat: Option<Repeat>) {
        let id = self.items.iter().map(|r| r.id).max().unwrap_or(0) + 1;
        self.items.push(Reminder { id, text, at_utc, repeat, snoozed_utc: None, rung: false });
        self.sort();
    }

    /// It goes, with every time it would come again.
    pub fn remove(&mut self, id: u64) {
        self.items.retain(|r| r.id != id);
    }

    /// Done for this time: a repeating one waits for its next, and goes after its last.
    pub fn done(&mut self, id: u64, now_utc: i64, zone: Zone) {
        let Some(r) = self.items.iter_mut().find(|r| r.id == id) else { return };
        match r.repeat.and_then(|rep| rep.around(r.at_utc, now_utc, zone).1) {
            Some(next) => {
                (r.at_utc, r.snoozed_utc, r.rung) = (next, None, false);
                self.sort();
            }
            None => self.remove(id),
        }
    }

    pub fn snooze(&mut self, id: u64, now_utc: i64) {
        if let Some(r) = self.items.iter_mut().find(|r| r.id == id) {
            (r.snoozed_utc, r.rung) = (Some(now_utc + SNOOZE_S), false);
        }
        self.sort();
    }

    pub fn items(&self) -> &[Reminder] {
        &self.items
    }

    /// Those whose time came just now (each is told once). A repeating one still waiting for Done
    /// rings again at its next time; of the times missed, only the last is told.
    pub fn ring(&mut self, now_utc: i64, zone: Zone) -> Vec<Reminder> {
        let mut rang = Vec::new();
        for r in &mut self.items {
            if let Some(rep) = r.repeat.filter(|_| r.at_utc <= now_utc) {
                let (last, _) = rep.around(r.at_utc, now_utc, zone);
                if last > r.at_utc {
                    (r.at_utc, r.snoozed_utc, r.rung) = (last, None, false);
                }
            }
            if !r.rung && r.due_utc() <= now_utc {
                r.rung = true;
                rang.push(r.clone());
            }
        }
        self.sort();
        rang
    }

    /// The one that rang and shows, the oldest first, and how many more wait behind it.
    pub fn due(&self) -> Option<(&Reminder, usize)> {
        let mut rung = self.items.iter().filter(|r| r.rung);
        rung.next().map(|r| (r, rung.count()))
    }

    /// Milliseconds until the next one rings.
    pub fn next_in_ms(&self, now_utc: i64, zone: Zone) -> Option<u64> {
        let next = |r: &Reminder| {
            let again = r.repeat.filter(|_| r.at_utc <= now_utc).and_then(|rep| rep.around(r.at_utc, now_utc, zone).1);
            match (r.rung, again) {
                (true, again) => again,
                (false, again) => Some(again.map_or(r.due_utc(), |a| a.min(r.due_utc()))),
            }
        };
        self.items.iter().filter_map(next).map(|at| (at - now_utc).max(0) as u64 * 1000).min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const UTC: Zone = &|t, _| t;

    fn day(y: i64, m: i64, d: i64) -> i64 {
        day_count(y, m, d).unwrap() * DAY
    }

    /// The first few times from `at` on, as dates.
    fn times(every: Every, at: i64, n: usize) -> Vec<(i64, i64, i64)> {
        let rep = Repeat { every, secs: at.rem_euclid(DAY), until: None };
        let mut t = at;
        (0..n)
            .map(|_| {
                t = rep.around(t, t, UTC).1.unwrap();
                assert_eq!(t.rem_euclid(DAY), at.rem_euclid(DAY));
                civil_from_days(t.div_euclid(DAY))
            })
            .collect()
    }

    #[test]
    fn dates_that_exist() {
        assert_eq!(day_count(1970, 1, 1), Some(0));
        assert_eq!(day_count(2026, 12, 28), Some(20_815));
        assert!(day_count(2028, 2, 29).is_some());
        for (y, m, d) in [(2027, 2, 29), (2027, 13, 1), (2027, 0, 5), (2027, 4, 31), (2027, 1, 0)] {
            assert_eq!(day_count(y, m, d), None, "{y}-{m}-{d}");
        }
    }

    #[test]
    fn repeats_step_through_the_calendar() {
        let at = day(2026, 12, 28) + 9 * 3600;
        assert_eq!(times(Every::Days(2), at, 3), [(2026, 12, 30), (2027, 1, 1), (2027, 1, 3)]);
        let mon_thu = 0b000_1001;
        assert_eq!(times(Every::Weeks { n: 1, days: mon_thu }, at, 3), [(2026, 12, 31), (2027, 1, 4), (2027, 1, 7)]);
        assert_eq!(times(Every::Weeks { n: 2, days: mon_thu }, at, 3), [(2026, 12, 31), (2027, 1, 11), (2027, 1, 14)]);
        assert_eq!(times(Every::Months { n: 1, day: 31 }, day(2026, 12, 31), 4), [(2027, 1, 31), (2027, 2, 28), (2027, 3, 31), (2027, 4, 30)]);
        assert_eq!(times(Every::Months { n: 3, day: 5 }, day(2026, 12, 5), 2), [(2027, 3, 5), (2027, 6, 5)]);
        assert_eq!(times(Every::Years { n: 1, month: 2, day: 29 }, day(2027, 2, 28), 2), [(2028, 2, 29), (2029, 2, 28)]);
    }

    #[test]
    fn a_daily_one_keeps_its_hour_when_the_clocks_change() {
        // An hour ahead from 1 January 2027 on.
        let change = day(2027, 1, 1);
        let zone = move |t: i64, to_utc: bool| match to_utc {
            true => t - if t >= change { 3600 } else { 0 },
            false => t + if t >= change { 3600 } else { 0 },
        };
        let rep = Repeat { every: Every::Days(1), secs: 9 * 3600, until: None };
        let mut at = day(2026, 12, 30) + 9 * 3600;
        for _ in 0..4 {
            at = rep.around(at, at, &zone).1.unwrap();
            assert_eq!(zone(at, false).rem_euclid(DAY), 9 * 3600);
        }
        assert_eq!(zone(at, false).div_euclid(DAY), day(2027, 1, 3) / DAY);
    }

    #[test]
    fn labels() {
        let say = |every| Repeat { every, secs: 9 * 3600, until: None }.label();
        assert_eq!(say(Every::Days(1)), "Every day 09:00");
        assert_eq!(say(Every::Days(2)), "Every 2 days 09:00");
        assert_eq!(say(Every::Minutes(90)), "Every 90 minutes");
        assert_eq!(say(Every::Minutes(60)), "Every hour");
        assert_eq!(say(Every::Weeks { n: 1, days: 0b000_1001 }), "Every Mon, Thu 09:00");
        assert_eq!(say(Every::Weeks { n: 1, days: 0b001_1111 }), "Every Mon–Fri 09:00");
        assert_eq!(say(Every::Weeks { n: 1, days: 0b100_1111 }), "Every Sun–Thu 09:00");
        assert_eq!(say(Every::Weeks { n: 1, days: ALL_DAYS }), "Every day 09:00");
        assert_eq!(say(Every::Weeks { n: 2, days: 1 }), "Every 2 weeks, Mon 09:00");
        assert_eq!(say(Every::Months { n: 1, day: 22 }), "Every month on the 22nd 09:00");
        assert_eq!(say(Every::Months { n: 1, day: 12 }), "Every month on the 12th 09:00");
        assert_eq!(say(Every::Years { n: 1, month: 1, day: 5 }), "Every year on 5 Jan 09:00");
    }

    #[test]
    fn they_ring_once_and_wait_for_done() {
        let mut r = Reminders::default();
        r.add("later".into(), 2_000, None);
        r.add("first".into(), 1_000, None);
        r.add("second".into(), 1_500, None);
        assert_eq!(r.next_in_ms(400, UTC), Some(600_000));
        assert!(r.ring(999, UTC).is_empty() && r.due().is_none());
        assert_eq!(r.ring(1_600, UTC).iter().map(|x| x.text.as_str()).collect::<Vec<_>>(), ["first", "second"]);
        assert!(r.ring(1_601, UTC).is_empty(), "told once");
        let (due, more) = r.due().unwrap();
        assert_eq!((due.text.as_str(), more), ("first", 1));
        let id = due.id;
        r.snooze(id, 1_600);
        assert_eq!(r.due().map(|(d, more)| (d.text.clone(), more)), Some(("second".into(), 0)));
        assert_eq!(r.next_in_ms(1_600, UTC), Some(400_000), "\"later\" comes before the snoozed one");
        assert_eq!(r.ring(1_600 + SNOOZE_S, UTC).len(), 2);
        r.done(id, 1_600 + SNOOZE_S, UTC);
        assert_eq!(r.items().len(), 2);
    }

    #[test]
    fn a_repeating_one_comes_again() {
        let hourly = Some(Repeat { every: Every::Minutes(60), secs: 0, until: None });
        let mut r = Reminders::default();
        r.add("water".into(), 3_600, hourly);
        assert_eq!(r.ring(3_600, UTC).len(), 1);
        let id = r.items()[0].id;
        r.done(id, 3_700, UTC);
        assert!(r.due().is_none());
        assert_eq!(r.next_in_ms(3_700, UTC), Some(3_500_000));
        // Left without Done, it still rings at the next hour; the times slept through ring once.
        assert_eq!(r.ring(7_200, UTC).len(), 1);
        assert_eq!(r.next_in_ms(7_300, UTC), Some(3_500_000));
        assert_eq!(r.ring(100_000, UTC).len(), 1);
        assert_eq!((r.items()[0].at_utc, r.items().len()), (97_200, 1));
        // A snooze doesn't move the times after it.
        r.snooze(id, 100_000);
        assert_eq!(r.ring(100_600, UTC).len(), 1);
        r.done(id, 100_700, UTC);
        assert_eq!(r.items()[0].at_utc, 100_800);
        r.remove(id);
        assert!(r.items().is_empty());
    }

    #[test]
    fn a_far_day_says_its_year() {
        let now = day(2026, 12, 28);
        assert_eq!(when_text(day(2027, 1, 5) + 3600, now), "Tue 5 Jan 01:00");
        assert_eq!(when_text(day(2027, 12, 5), now), "Sun 5 Dec 2027 00:00");
    }

    #[test]
    fn they_outlive_a_restart() {
        let dir = std::env::temp_dir().join(format!("pebbly-reminders-{}", std::process::id()));
        let path = dir.join("reminders.json");
        assert_eq!(Reminders::load(&path), Reminders::default(), "no file");
        let mut r = Reminders::default();
        r.add("call Omar".into(), 1_000, None);
        r.add("pay rent".into(), 9_000, Some(Repeat { every: Every::Months { n: 1, day: 1 }, secs: 9_000, until: None }));
        r.ring(1_000, UTC);
        r.save(&path).unwrap();
        let mut back = Reminders::load(&path);
        assert_eq!(back.items()[1], r.items()[1]);
        assert_eq!(back.ring(5_000, UTC).len(), 1, "missed or not done: it rings again");
        std::fs::write(&path, r#"[{"id": 1, "text": "from the first version", "at_utc": 5}]"#).unwrap();
        assert_eq!(Reminders::load(&path).items().len(), 1);
        std::fs::write(&path, "[{").unwrap();
        assert_eq!(Reminders::load(&path), Reminders::default());
        assert!(path.with_extension("json.bad").exists(), "kept, not written over");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_repeating_one_ends() {
        let utc = |t: i64, _: bool| t;
        let at = |d: i64| d * DAY + 9 * 3600;
        // Until the end of day 102.
        let daily = Repeat { every: Every::Days(1), secs: 9 * 3600, until: Some(103 * DAY - 1) };
        let mut r = Reminders::default();
        r.add("pills".into(), at(100), Some(daily));
        for d in 100..=102 {
            assert_eq!(r.ring(at(d), &utc).len(), 1, "day {d}");
            assert_eq!(r.items().len(), 1);
            r.done(1, at(d) + 60, &utc);
        }
        assert!(r.items().is_empty());

        // Not done by its end, or the PC was off since: its last time still shows, once.
        r.add("pills".into(), at(100), Some(daily));
        let rang = r.ring(at(150), &utc);
        assert_eq!(rang.iter().map(|x| x.at_utc).collect::<Vec<_>>(), [at(102)]);
        assert_eq!(r.next_in_ms(at(150), &utc), None);
        assert!(r.ring(at(151), &utc).is_empty());
        r.done(1, at(151), &utc);
        assert!(r.items().is_empty());

        // By the hour, up to and with its end.
        let hourly = Repeat { every: Every::Minutes(60), secs: 0, until: Some(at(100) + 7200) };
        assert_eq!(hourly.around(at(100), at(100) + 3600, &utc), (at(100) + 3600, Some(at(100) + 7200)));
        assert_eq!(hourly.around(at(100), at(100) + 9 * 3600, &utc), (at(100) + 7200, None));
        // A night's small hours are its last day's.
        let night = Repeat { every: Every::Days(1), secs: DAY, until: Some(103 * DAY - 1) };
        assert!(night.reaches(102) && !night.reaches(103));
    }

    #[test]
    fn the_end_in_the_label_and_on_disk() {
        let day = day_count(2027, 1, 5).unwrap();
        let now = (day - 8) * DAY;
        let say = |every, until| Repeat { every, secs: 9 * 3600, until }.label_until(now);
        assert_eq!(say(Every::Days(1), None), "Every day 09:00");
        assert_eq!(say(Every::Days(1), Some((day + 1) * DAY - 1)), "Every day 09:00 until 5 Jan");
        assert_eq!(say(Every::Days(1), Some((day + 366) * DAY - 1)), "Every day 09:00 until 5 Jan 2028");
        assert_eq!(say(Every::Minutes(120), Some(now + 18 * 3600)), "Every 2 hours until 18:00");
        assert_eq!(say(Every::Minutes(120), Some(day * DAY + 18 * 3600)), "Every 2 hours until 5 Jan 18:00");
        // One saved before there were ends.
        let old: Repeat = serde_json::from_str(r#"{"every":{"days":1},"secs":32400}"#).unwrap();
        assert_eq!(old.until, None);
    }
}
