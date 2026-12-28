//! Quick reminders: "call Omar at 5" as text and a time, the list kept on disk, what is due. The
//! pure part (local times are unix seconds already shifted to local); app/reminders_ui.rs runs it.

use std::path::Path;

use serde::{Deserialize, Serialize};

use super::football::civil_from_days;
use super::weather::clock_text;

const DAY: i64 = 86_400;
/// The snooze button's wait.
pub const SNOOZE_S: i64 = 10 * 60;
/// A day named without a time ("tomorrow"): this hour.
const DEFAULT_HOUR: i64 = 9;
/// "at 3" means the afternoon unless it's already late or still night: hours before this are
/// only taken from [`LATE_HOUR`] on, or before it.
const EARLY_HOUR: i64 = 6;
const LATE_HOUR: i64 = 20;
/// Kept of what's typed (characters).
const MAX_TEXT: usize = 200;

/// When a reminder rings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum When {
    /// Seconds from now ("in 20 min"): whatever the clocks do meanwhile.
    In(i64),
    /// A local time.
    At(i64),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parsed {
    pub text: String,
    pub when: When,
}

/// Why what's typed is no reminder yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    NoTime,
    Past,
    /// "every day at 9": saying so beats ringing once.
    Repeats,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    Morning,
    Afternoon,
    Evening,
    Night,
}

#[derive(Clone, Copy)]
struct Clock {
    h: i64,
    m: i64,
    /// Said with am or pm, or in 24 hours: no guessing which half of the day.
    exact: bool,
}

#[derive(Clone, Copy)]
enum Day {
    /// Days from today.
    Offset(i64),
    /// 0 is Monday; `next`: said so, never today.
    Week { day: i64, next: bool },
    Date { month: i64, day: i64 },
}

fn number(w: &str) -> Option<i64> {
    const WORDS: [&str; 12] = ["one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve"];
    if let Some(i) = WORDS.iter().position(|x| *x == w) {
        return Some(i as i64 + 1);
    }
    match w {
        "fifteen" => Some(15),
        "twenty" => Some(20),
        "thirty" => Some(30),
        "forty" | "forty-five" => Some(if w == "forty" { 40 } else { 45 }),
        _ if !w.is_empty() && w.len() <= 3 && w.bytes().all(|b| b.is_ascii_digit()) => w.parse().ok(),
        _ => None,
    }
}

fn unit(w: &str) -> Option<i64> {
    Some(match w {
        "s" | "sec" | "secs" | "second" | "seconds" => 1,
        "m" | "min" | "mins" | "minute" | "minutes" => 60,
        "h" | "hr" | "hrs" | "hour" | "hours" => 3600,
        "d" | "day" | "days" => DAY,
        "w" | "week" | "weeks" => 7 * DAY,
        _ => return None,
    })
}

/// "20min", "2h", "1.5h", "1h30", "1h30m" in one word.
fn glued(w: &str) -> Option<i64> {
    let (mut total, mut rest, mut last) = (0.0, w, 0);
    while !rest.is_empty() {
        let digits = rest.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(rest.len());
        let n: f64 = rest[..digits].parse().ok().filter(|_| digits <= 4)?;
        rest = &rest[digits..];
        let letters = rest.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(rest.len());
        let u = match &rest[..letters] {
            // The minutes of "1h30".
            "" if last == 3600 => 60,
            u => unit(u)?,
        };
        rest = &rest[letters..];
        total += n * u as f64;
        last = u;
    }
    (last > 0).then_some(total.round() as i64)
}

/// A length of time from the first word on: seconds, and the words it took.
fn duration(w: &[String]) -> Option<(i64, usize)> {
    let word = |i: usize| w.get(i).map_or("", String::as_str);
    let (mut total, mut at) = (0, 0);
    loop {
        // "1 hour and 30 minutes": the "and" only with a length after it.
        let i = if at > 0 && word(at) == "and" { at + 1 } else { at };
        let (secs, n) = if let Some(secs) = glued(word(i)) {
            (secs, 1)
        } else if word(i) == "half" {
            let n = if matches!(word(i + 1), "a" | "an") { 2 } else { 1 };
            match unit(word(i + n)) {
                Some(u) => (u / 2, n + 1),
                None => break,
            }
        } else if let Some(u) = unit(word(i + 1)) {
            let count = match word(i) {
                "a" | "an" => 1.0,
                x => match number(x).map(|n| n as f64).or_else(|| x.parse().ok().filter(|_| x.contains('.') && x.len() <= 5)) {
                    Some(n) => n,
                    None => break,
                },
            };
            let half = (word(i + 2), word(i + 3), word(i + 4)) == ("and", "a", "half");
            (((count + if half { 0.5 } else { 0.0 }) * u as f64).round() as i64, if half { 5 } else { 2 })
        } else {
            break;
        };
        total += secs;
        at = i + n;
    }
    (at > 0 && total > 0).then_some((total, at))
}

/// A clock time from the first word on, and the words it took. A bare number counts only
/// after "at" (`led`).
fn clock(w: &[String], led: bool) -> Option<(Clock, usize)> {
    let word = |i: usize| w.get(i).map_or("", String::as_str);
    match word(0) {
        "noon" | "midday" => return Some((Clock { h: 12, m: 0, exact: true }, 1)),
        "midnight" => return Some((Clock { h: 0, m: 0, exact: true }, 1)),
        _ => {}
    }
    let half = |s: &str| match s {
        "am" | "a.m" => Some(false),
        "pm" | "p.m" => Some(true),
        _ => None,
    };
    let first = word(0);
    let split = first.find(|c: char| c.is_ascii_alphabetic()).filter(|i| *i > 0).unwrap_or(first.len());
    let (digits, suffix) = first.split_at(split);
    let (pm, mut n) = match (suffix, half(suffix), half(word(1))) {
        ("", _, Some(pm)) => (Some(pm), 2),
        ("", _, None) => (None, 1),
        (_, Some(pm), _) => (Some(pm), 1),
        _ => return None,
    };
    let (h, m, sep) = match digits.split_once([':', '.']) {
        Some((h, m)) if m.len() == 2 => (number(h)?, number(m)?, true),
        Some(_) => return None,
        None => (number(digits)?, 0, false),
    };
    if !sep && pm.is_none() && word(1) == "o'clock" {
        n = 2;
    } else if !led && pm.is_none() && !(sep && digits.contains(':')) {
        return None;
    }
    if m > 59 {
        return None;
    }
    match pm {
        Some(pm) => (1..=12).contains(&h).then(|| (Clock { h: h % 12 + if pm { 12 } else { 0 }, m, exact: true }, n)),
        // "17:00" and "05:30" are 24-hour times; "5:30" could be either half.
        None => (h <= 23).then(|| (Clock { h, m, exact: h == 0 || h > 12 || digits.starts_with('0') }, n)),
    }
}

fn weekday(w: &str, short: bool) -> Option<i64> {
    const DAYS: [&str; 7] = ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"];
    let short = short && matches!(w, "mon" | "tue" | "tues" | "wed" | "thu" | "thur" | "thurs" | "fri" | "sat" | "sun");
    DAYS.iter().position(|d| *d == w || short && d.starts_with(w)).map(|i| i as i64)
}

fn month(w: &str) -> Option<i64> {
    const MONTHS: [&str; 12] = ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];
    MONTHS.iter().position(|m| *m == w || w == "sept" && *m == "september" || w.len() == 3 && m.starts_with(w)).map(|i| i as i64 + 1)
}

fn day_of_month(w: &str) -> Option<i64> {
    let digits = ["st", "nd", "rd", "th"].iter().find_map(|s| w.strip_suffix(s)).unwrap_or(w);
    number(digits).filter(|n| digits.starts_with(|c: char| c.is_ascii_digit()) && (1..=31).contains(n))
}

/// A day from the first word on, and the words it took. `led`: after "on", "next" or "this",
/// where "sat" and "sun" are days and not words.
fn day(w: &[String], led: bool, next: bool) -> Option<(Day, usize)> {
    let word = |i: usize| w.get(i).map_or("", String::as_str);
    match word(0) {
        "today" => return Some((Day::Offset(0), 1)),
        "tomorrow" | "tmrw" | "tmr" | "tomorow" | "tommorow" | "tommorrow" => return Some((Day::Offset(1), 1)),
        "week" if next => return Some((Day::Offset(7), 1)),
        _ => {}
    }
    if let Some(day) = weekday(word(0), led) {
        return Some((Day::Week { day, next }, 1));
    }
    if let (Some(month), Some(day)) = (month(word(0)), day_of_month(word(1))) {
        return Some((Day::Date { month, day }, 2));
    }
    let of = usize::from(word(1) == "of");
    if let (Some(day), Some(month)) = (day_of_month(word(0)), month(word(1 + of))) {
        return Some((Day::Date { month, day }, 2 + of));
    }
    None
}

fn part(w: &str) -> Option<Part> {
    Some(match w {
        "morning" => Part::Morning,
        "afternoon" => Part::Afternoon,
        "evening" => Part::Evening,
        "night" => Part::Night,
        _ => return None,
    })
}

/// What the words say about the time, and which of them say it.
struct Found {
    used: Vec<bool>,
    after: Option<i64>,
    clock: Option<Clock>,
    day: Option<Day>,
    part: Option<Part>,
}

fn find(w: &[String]) -> Found {
    let mut f = Found { used: vec![false; w.len()], after: None, clock: None, day: None, part: None };
    let word = |i: usize| w.get(i).map_or("", String::as_str);
    let take = |used: &mut Vec<bool>, from: usize, to: usize| used[from..to].fill(true);
    // The last one said wins: "look at 3 flats at 5".
    for i in (0..w.len()).rev() {
        if matches!(word(i), "in" | "after") {
            if let Some((secs, n)) = duration(&w[i + 1..]) {
                f.after = Some(secs);
                take(&mut f.used, i, i + 1 + n);
                break;
            }
        }
    }
    // "in 2 days" leaves the time of day open; "in 20 min" is all there is to say.
    if f.after.is_some_and(|s| s % DAY != 0) {
        return f;
    }
    // The day first, so that its number is not taken for a time ("on 5 jan").
    let mut i = 0;
    while i < w.len() && f.after.is_none() {
        let next = matches!(word(i), "next");
        let led = next || matches!(word(i), "on" | "this");
        let the = usize::from(led && word(i + 1) == "the");
        let from = i + usize::from(led) + the;
        if !f.used[i] {
            if word(i) == "tonight" {
                (f.day, f.part) = (Some(Day::Offset(0)), Some(Part::Night));
                take(&mut f.used, i, i + 1);
                break;
            }
            if let Some((d, n)) = w.get(from..).and_then(|w| day(w, led, next)) {
                f.day = Some(d);
                take(&mut f.used, i, from + n);
                break;
            }
        }
        i += 1;
    }
    for i in (0..w.len()).rev() {
        if f.used[i] {
            continue;
        }
        let led = matches!(word(i), "at" | "@" | "by" | "around");
        // "tomorrow 5": right after its day, at the very end.
        let after_day = i > 0 && f.used[i - 1] && i + 1 == w.len();
        let glued: Option<Vec<String>> = word(i).strip_prefix('@').filter(|r| !r.is_empty()).map(|r| std::iter::once(r.to_string()).chain(w[i + 1..].iter().cloned()).collect());
        let hit = match &glued {
            Some(w) => clock(w, true).map(|(c, n)| (c, i + n)),
            None if led => clock(&w[i + 1..], true).map(|(c, n)| (c, i + 1 + n)),
            None => clock(&w[i..], after_day).map(|(c, n)| (c, i + n)),
        };
        if let Some((c, to)) = hit.filter(|(_, to)| !f.used[i..*to].contains(&true)) {
            f.clock = Some(c);
            // "around 5pm", found at its number first: the word before goes with it.
            let from = if i > 0 && !f.used[i - 1] && matches!(word(i - 1), "at" | "@" | "by" | "around") { i - 1 } else { i };
            take(&mut f.used, from, to);
            break;
        }
    }
    for i in 0..w.len() {
        let Some(p) = part(word(i)).filter(|_| !f.used[i]) else { continue };
        let from = match (i.checked_sub(1).map(word), i.checked_sub(2).map(word)) {
            (Some("the"), Some("in")) => i - 2,
            (Some("this"), _) => i - 1,
            (Some("at"), _) if p == Part::Night => i - 1,
            _ if i > 0 && f.used[i - 1] => i,
            _ => continue,
        };
        f.part = Some(p);
        take(&mut f.used, from, i + 1);
        break;
    }
    f
}

/// "every day", "every monday", or "daily" at the end.
fn repeats(w: &[String]) -> bool {
    let every = |p: &[String]| p[0] == "every" && (unit(&p[1]).is_some() || part(&p[1]).is_some() || weekday(&p[1], true).is_some() || matches!(p[1].as_str(), "weekday" | "month" | "year") || number(&p[1]).is_some());
    w.windows(2).any(every) || w.last().is_some_and(|l| matches!(l.as_str(), "daily" | "weekly" | "monthly" | "everyday"))
}

/// The day count (since 1970) of a day this year, or next year once it's past.
fn date_ahead(today: i64, month: i64, day: i64) -> Option<i64> {
    // A year and a day ahead holds every date but 29 February.
    (today..today + 366 * 4 + 1).find(|d| {
        let (_, m, dd) = civil_from_days(*d);
        (m, dd) == (month, day)
    })
}

fn resolve(f: &Found, now: i64) -> Result<When, Problem> {
    let (today, now_h) = (now.div_euclid(DAY), now.rem_euclid(DAY) / 3600);
    if let Some(secs) = f.after {
        let Some(c) = f.clock.filter(|_| secs % DAY == 0) else { return Ok(When::In(secs)) };
        return Ok(When::At((today + secs / DAY) * DAY + daytime(c, f.part)));
    }
    // "in the evening" is today's.
    let day = f.day.or(f.part.map(|_| Day::Offset(0)));
    let Some(c) = f.clock else {
        let h = match (f.part, day) {
            (Some(Part::Morning), _) => 9,
            (Some(Part::Afternoon), _) => 15,
            (Some(Part::Evening), _) => 19,
            (Some(Part::Night), _) => 21,
            (None, Some(Day::Offset(0)) | None) => return Err(Problem::NoTime),
            (None, Some(_)) => DEFAULT_HOUR,
        };
        return on_day(day.unwrap_or(Day::Offset(0)), now, h * 3600);
    };
    let at = |d: i64, h: i64| (today + d) * DAY + h * 3600 + c.m * 60;
    // Both halves of the day, nearest first, leaving out the small hours by day.
    let nearest = |days: std::ops::Range<i64>| {
        let awake = |h: i64| h >= EARLY_HOUR || !(EARLY_HOUR..LATE_HOUR).contains(&now_h);
        days.flat_map(|d| [(d, c.h % 12), (d, c.h % 12 + 12)]).filter(|(_, h)| awake(*h)).map(|(d, h)| at(d, h)).find(|t| *t > now)
    };
    match day {
        None if c.exact => Ok(When::At(if at(0, c.h) > now { at(0, c.h) } else { at(1, c.h) })),
        None => nearest(0..3).map(When::At).ok_or(Problem::Past),
        Some(Day::Offset(0)) if f.part.is_none() && !c.exact => nearest(0..1).map(When::At).ok_or(Problem::Past),
        Some(day) => on_day(day, now, daytime(c, f.part)),
    }
}

/// Seconds into its day of a time on a named day: "tomorrow at 5" is the afternoon's, "at 8" the
/// morning's; past 24 hours for a night's small hours.
fn daytime(c: Clock, part: Option<Part>) -> i64 {
    let h = match part {
        _ if c.exact => match part {
            // "tonight at midnight", "tonight at 1 am"
            Some(Part::Night) if c.h < EARLY_HOUR => c.h + 24,
            _ => c.h,
        },
        Some(Part::Morning) => c.h,
        Some(Part::Night) if c.h == 12 || c.h < 5 => c.h % 12 + 24,
        Some(_) => c.h % 12 + 12,
        None if c.h <= EARLY_HOUR => c.h + 12,
        None => c.h,
    };
    h * 3600 + c.m * 60
}

fn on_day(day: Day, now: i64, secs: i64) -> Result<When, Problem> {
    let today = now.div_euclid(DAY);
    let (d, again) = match day {
        Day::Offset(n) => (today + n, None),
        Day::Week { day, next } => {
            // 1 January 1970 was a Thursday.
            let ahead = (day - (today + 3)).rem_euclid(7);
            (today + if next && ahead == 0 { 7 } else { ahead }, Some(7))
        }
        Day::Date { month, day } => {
            let d = date_ahead(today, month, day).ok_or(Problem::NoTime)?;
            (d, date_ahead(d + 1, month, day).map(|n| n - d))
        }
    };
    let t = d * DAY + secs;
    match again {
        _ if t > now => Ok(When::At(t)),
        Some(days) => Ok(When::At(t + days * DAY)),
        None => Err(Problem::Past),
    }
}

/// What's typed as a reminder: its words about the time taken out of its text.
pub fn parse(input: &str, now_local: i64) -> Result<Parsed, Problem> {
    let words: Vec<&str> = input.split_whitespace().collect();
    let low: Vec<String> = words.iter().map(|w| w.to_lowercase().replace('’', "'").trim_matches([',', '.', '!', '?', ';', '(', ')']).to_string()).collect();
    if repeats(&low) {
        return Err(Problem::Repeats);
    }
    let mut f = find(&low);
    let when = resolve(&f, now_local)?;
    // "remind me to", and the "to" that a time at the start leaves behind ("at 5 to call").
    let word = |i: usize| low.get(i).map_or("", String::as_str);
    let please = usize::from(word(0) == "please");
    let asked = word(please) == "remind" && word(please + 1) == "me";
    if asked {
        f.used[..please + 2].fill(true);
    }
    if let Some(first) = f.used.iter().position(|u| !u).filter(|i| *i > 0) {
        if matches!(word(first), "to" | "that" | "about") {
            f.used[first] = true;
        }
    }
    let kept: Vec<&str> = words.iter().zip(&f.used).filter(|(_, used)| !**used).map(|(w, _)| *w).collect();
    let text: String = kept.join(" ").trim_matches([',', ' ', ';']).chars().take(MAX_TEXT).collect();
    Ok(Parsed { text: if text.is_empty() { "Reminder".into() } else { text }, when })
}

/// "Today 17:00", "Tomorrow 09:00", "Fri 1 Jan 09:00" of a local time.
pub fn when_text(at_local: i64, now_local: i64) -> String {
    let (time, date) = clock_text(at_local);
    match at_local.div_euclid(DAY) - now_local.div_euclid(DAY) {
        0 => format!("Today {time}"),
        1 => format!("Tomorrow {time}"),
        -1 => format!("Yesterday {time}"),
        _ => format!("{date} {time}"),
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reminder {
    pub id: u64,
    pub text: String,
    pub at_utc: i64,
    /// It has rung, and waits for Done (not kept: after a restart it rings again).
    #[serde(skip)]
    pub rung: bool,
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
        self.items.sort_by_key(|r| (r.at_utc, r.id));
    }

    pub fn add(&mut self, text: String, at_utc: i64) {
        let id = self.items.iter().map(|r| r.id).max().unwrap_or(0) + 1;
        self.items.push(Reminder { id, text, at_utc, rung: false });
        self.sort();
    }

    pub fn remove(&mut self, id: u64) {
        self.items.retain(|r| r.id != id);
    }

    pub fn snooze(&mut self, id: u64, now_utc: i64) {
        if let Some(r) = self.items.iter_mut().find(|r| r.id == id) {
            (r.at_utc, r.rung) = (now_utc + SNOOZE_S, false);
        }
        self.sort();
    }

    pub fn items(&self) -> &[Reminder] {
        &self.items
    }

    /// Those whose time came just now (each is told once).
    pub fn ring(&mut self, now_utc: i64) -> Vec<Reminder> {
        self.items
            .iter_mut()
            .filter(|r| !r.rung && r.at_utc <= now_utc)
            .map(|r| {
                r.rung = true;
                r.clone()
            })
            .collect()
    }

    /// The one that rang and shows, the oldest first, and how many more wait behind it.
    pub fn due(&self) -> Option<(&Reminder, usize)> {
        let mut rung = self.items.iter().filter(|r| r.rung);
        rung.next().map(|r| (r, rung.count()))
    }

    /// Milliseconds until the next one rings.
    pub fn next_in_ms(&self, now_utc: i64) -> Option<u64> {
        self.items.iter().filter(|r| !r.rung).map(|r| (r.at_utc - now_utc).max(0) as u64 * 1000).min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Monday 28 December 2026 at `h`:`m`, local.
    fn now(h: i64, m: i64) -> i64 {
        20_815 * DAY + h * 3600 + m * 60
    }

    /// The reminder's text and its time as the card says it.
    fn say(input: &str, now: i64) -> (String, String) {
        match parse(input, now) {
            Ok(p) => (p.text, match p.when {
                When::In(s) => format!("in {s}"),
                When::At(t) => when_text(t, now),
            }),
            Err(e) => (String::new(), format!("{e:?}")),
        }
    }

    #[track_caller]
    fn check(now: i64, input: &str, text: &str, when: &str) {
        assert_eq!(say(input, now), (text.to_string(), when.to_string()), "{input}");
    }

    #[test]
    fn a_bare_hour_is_the_next_one_awake() {
        check(now(8, 6), "call Omar at 5", "call Omar", "Today 17:00");
        check(now(8, 6), "at 5 call Omar", "call Omar", "Today 17:00");
        check(now(8, 6), "call Omar at 9", "call Omar", "Today 09:00");
        check(now(15, 0), "call Omar at 9", "call Omar", "Today 21:00");
        check(now(19, 0), "call Omar at 5", "call Omar", "Tomorrow 17:00");
        check(now(14, 0), "call Omar at 1", "call Omar", "Tomorrow 13:00");
        check(now(23, 0), "sleep at 1", "sleep", "Tomorrow 01:00");
        check(now(3, 0), "wake up at 5", "wake up", "Today 05:00");
        check(now(8, 6), "lunch at 12", "lunch", "Today 12:00");
        check(now(8, 6), "call Omar at five", "call Omar", "Today 17:00");
        check(now(17, 0), "call Omar at 5", "call Omar", "Tomorrow 17:00");
    }

    #[test]
    fn clock_times_in_every_spelling() {
        let n = now(8, 6);
        for t in ["at 5:30", "at 5.30", "5:30", "at 5:30pm", "5:30 PM", "17:30", "at 17:30", "@5:30", "@ 5:30", "by 5:30", "5:30 p.m."] {
            check(n, &format!("call Omar {t}"), "call Omar", "Today 17:30");
        }
        check(n, "call Omar at 5am", "call Omar", "Tomorrow 05:00");
        check(n, "call Omar 05:30", "call Omar", "Tomorrow 05:30");
        check(n, "call Omar at 5 o'clock", "call Omar", "Today 17:00");
        check(n, "pray at noon", "pray", "Today 12:00");
        check(n, "sleep at midnight", "sleep", "Tomorrow 00:00");
        check(n, "Call Omar, at 5.", "Call Omar", "Today 17:00");
        for bad in ["call at 25", "call at 5:75", "call at 13pm", "call 3:1"] {
            check(n, bad, "", "NoTime");
        }
    }

    #[test]
    fn lengths_of_time() {
        let n = now(8, 6);
        for (t, s) in [
            ("in 20 min", 1200),
            ("in 20min", 1200),
            ("in 20 minutes", 1200),
            ("in an hour", 3600),
            ("in half an hour", 1800),
            ("in 1.5 hours", 5400),
            ("in 1h30", 5400),
            ("in 1h30m", 5400),
            ("in 1 hour 30 min", 5400),
            ("in 1 hour and 30 minutes", 5400),
            ("in an hour and a half", 5400),
            ("in two hours", 7200),
            ("in 3 days", 3 * DAY),
            ("in a week", 7 * DAY),
        ] {
            check(n, &format!("call Omar {t}"), "call Omar", &format!("in {s}"));
        }
        check(n, "in 10 minutes and call Omar", "and call Omar", "in 600");
        check(n, "call Omar in 2 days at 5", "call Omar", "Wed 30 Dec 17:00");
        check(n, "call Omar in 5", "", "NoTime");
        check(n, "call Omar in 0 min", "", "NoTime");
        check(n, "call Omar in 999999999999 hours", "", "NoTime");
    }

    #[test]
    fn days() {
        let n = now(8, 6);
        check(n, "call Omar tomorrow", "call Omar", "Tomorrow 09:00");
        check(n, "call Omar tomorrow at 5", "call Omar", "Tomorrow 17:00");
        check(n, "call Omar tomorrow 5", "call Omar", "Tomorrow 17:00");
        check(n, "call Omar at 8 tomorrow", "call Omar", "Tomorrow 08:00");
        check(n, "call Omar tomorrow morning", "call Omar", "Tomorrow 09:00");
        check(n, "call Omar tomorrow evening at 8", "call Omar", "Tomorrow 20:00");
        check(n, "call Omar tonight", "call Omar", "Today 21:00");
        check(n, "call Omar tonight at 10", "call Omar", "Today 22:00");
        check(n, "sleep tonight at 12", "sleep", "Tomorrow 00:00");
        check(n, "sleep tonight at midnight", "sleep", "Tomorrow 00:00");
        check(n, "call Omar at 7 in the evening", "call Omar", "Today 19:00");
        check(n, "call Omar this afternoon", "call Omar", "Today 15:00");
        check(n, "call Omar on friday", "call Omar", "Fri 1 Jan 09:00");
        check(n, "call Omar friday at 3", "call Omar", "Fri 1 Jan 15:00");
        check(n, "call Omar on sat at 3", "call Omar", "Sat 2 Jan 15:00");
        check(n, "call Omar monday at 5", "call Omar", "Today 17:00");
        check(n, "call Omar next monday at 5", "call Omar", "Mon 4 Jan 17:00");
        check(now(18, 0), "call Omar monday at 5", "call Omar", "Mon 4 Jan 17:00");
        check(n, "call Omar next week", "call Omar", "Mon 4 Jan 09:00");
        check(n, "renew passport on 5 jan at 10", "renew passport", "Tue 5 Jan 10:00");
        check(n, "renew passport January 5th", "renew passport", "Tue 5 Jan 09:00");
        check(n, "renew passport on the 5th of january", "renew passport", "Tue 5 Jan 09:00");
        check(n, "party 27 dec", "party", "Mon 27 Dec 09:00");
        check(n, "party 30 feb", "", "NoTime");
    }

    #[test]
    fn a_time_already_gone_says_so() {
        check(now(18, 0), "call Omar today at 5", "", "Past");
        check(now(18, 0), "call Omar today at 17:00", "", "Past");
        check(now(18, 0), "call Omar this morning", "", "Past");
        check(now(18, 0), "call Omar at 17:00", "call Omar", "Tomorrow 17:00");
    }

    #[test]
    fn the_text_keeps_its_own_numbers_and_words() {
        let n = now(8, 6);
        check(n, "look at 3 flats at 5", "look at 3 flats", "Today 17:00");
        check(n, "buy 5 apples at 6", "buy 5 apples", "Today 18:00");
        check(n, "send good morning message at 9", "send good morning message", "Today 09:00");
        check(n, "sat down with Sara in May", "", "NoTime");
        check(n, "remind me to call Omar at 5", "call Omar", "Today 17:00");
        check(n, "Remind me at 5 to call Omar", "call Omar", "Today 17:00");
        check(n, "remind me in 20 min that the oven is on", "the oven is on", "in 1200");
        check(n, "at 5", "Reminder", "Today 17:00");
        check(n, "اتصل بعمر at 5", "اتصل بعمر", "Today 17:00");
        for none in ["", "   ", "call Omar", "at", "in", "@", "on", "next", "today", "remind me"] {
            check(n, none, "", "NoTime");
        }
    }

    #[test]
    fn repeating_ones_are_refused() {
        let n = now(8, 6);
        for t in ["drink water every day at 9", "standup every monday at 10", "stretch every 2 hours", "water plants at 5 daily"] {
            check(n, t, "", "Repeats");
        }
        check(n, "read the daily report at 9", "read the daily report", "Today 09:00");
        check(n, "call every client at 5", "call every client", "Today 17:00");
    }

    #[test]
    fn they_ring_once_and_wait_for_done() {
        let mut r = Reminders::default();
        r.add("later".into(), 2_000);
        r.add("first".into(), 1_000);
        r.add("second".into(), 1_500);
        assert_eq!(r.next_in_ms(400), Some(600_000));
        assert!(r.ring(999).is_empty() && r.due().is_none());
        assert_eq!(r.ring(1_600).iter().map(|x| x.text.as_str()).collect::<Vec<_>>(), ["first", "second"]);
        assert!(r.ring(1_601).is_empty(), "told once");
        let (due, more) = r.due().unwrap();
        assert_eq!((due.text.as_str(), more), ("first", 1));
        let id = due.id;
        r.snooze(id, 1_600);
        assert_eq!(r.due().map(|(d, more)| (d.text.clone(), more)), Some(("second".into(), 0)));
        assert_eq!(r.next_in_ms(1_600), Some(400_000), "\"later\" comes before the snoozed one");
        assert_eq!(r.ring(1_600 + SNOOZE_S).len(), 2);
        r.remove(id);
        assert_eq!(r.items().len(), 2);
    }

    #[test]
    fn they_outlive_a_restart() {
        let dir = std::env::temp_dir().join(format!("pebbly-reminders-{}", std::process::id()));
        let path = dir.join("reminders.json");
        assert_eq!(Reminders::load(&path), Reminders::default(), "no file");
        let mut r = Reminders::default();
        r.add("call Omar".into(), 1_000);
        r.ring(1_000);
        r.save(&path).unwrap();
        let mut back = Reminders::load(&path);
        assert_eq!(back.ring(5_000).len(), 1, "missed or not done: it rings again");
        std::fs::write(&path, "[{").unwrap();
        assert_eq!(Reminders::load(&path), Reminders::default());
        assert!(path.with_extension("json.bad").exists(), "kept, not written over");
        let _ = std::fs::remove_dir_all(dir);
    }
}
