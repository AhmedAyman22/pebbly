//! What's typed as a reminder: "call Omar at 5", "rent on the 1st of every month", its words about
//! the time taken out of its text. Pure: local times are unix seconds already shifted to local.

use super::football::civil_from_days;
use super::reminder::{day_count, day_or_last, weekday_of, Every, Repeat, ALL_DAYS, DAY};

/// A day named without a time ("tomorrow"): this hour.
const DEFAULT_HOUR: i64 = 9;
/// "at 3" means the afternoon unless it's already late or still night: hours before this are
/// only taken from [`LATE_HOUR`] on, or before it.
const EARLY_HOUR: i64 = 6;
const LATE_HOUR: i64 = 20;
/// Kept of what's typed (characters).
const MAX_TEXT: usize = 200;

/// What Windows says about the region.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Region {
    /// 5/1 is 5 January.
    pub day_first: bool,
    /// The days off (bit 0 is Monday), for "every weekday".
    pub weekend: u8,
}

impl Region {
    /// From Windows' short date ("dd/MM/yyyy") and the country's two letters.
    pub fn new(short_date: &str, country: &str) -> Region {
        let first = short_date.find(['d', 'M']).map(|i| &short_date[i..=i]);
        let weekend = match country {
            "EG" | "SA" | "KW" | "QA" | "BH" | "OM" | "JO" | "IQ" | "SY" | "YE" | "LY" | "DZ" | "SD" | "PS" | "IL" | "BD" | "MV" => 0b011_0000,
            "IR" => 0b001_0000,
            _ => 0b110_0000,
        };
        Region { day_first: first != Some("M"), weekend }
    }
}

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
    pub repeat: Option<Repeat>,
}

/// Why what's typed is no reminder yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    NoTime,
    Past,
    /// "every day until" and nothing that reads as an end: saying so beats never stopping.
    Until,
    /// It ends before it first comes.
    Ended,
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
    Date { year: Option<i64>, month: i64, day: i64 },
    /// "the 5th"
    OfMonth(i64),
}

/// A repeat as said; what it leaves open comes from the day.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Again {
    Minutes(i64),
    Days(i64),
    /// No days: the first one's.
    Weeks(i64, u8),
    Months(i64),
    Years(i64),
    /// "every 5 jan", "every 5th": a year or a month by the day named.
    Dated,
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

fn part(w: &str) -> Option<Part> {
    Some(match w {
        "morning" => Part::Morning,
        "afternoon" => Part::Afternoon,
        "evening" => Part::Evening,
        "night" => Part::Night,
        _ => return None,
    })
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

/// "5th" and "fifth" as 5.
fn ordinal(w: &str) -> Option<i64> {
    const WORDS: [&str; 20] = [
        "first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth", "ninth", "tenth", "eleventh", "twelfth", "thirteenth", "fourteenth", "fifteenth",
        "sixteenth", "seventeenth", "eighteenth", "nineteenth", "twentieth",
    ];
    let n = if let Some(digits) = ["st", "nd", "rd", "th"].iter().find_map(|s| w.strip_suffix(s)).filter(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit())) {
        digits.parse().ok()?
    } else if let Some(i) = WORDS.iter().position(|x| *x == w) {
        i as i64 + 1
    } else if let Some(i) = w.strip_prefix("twenty-").and_then(|r| WORDS[..9].iter().position(|x| *x == r)) {
        i as i64 + 21
    } else {
        match w {
            "thirtieth" => 30,
            "thirty-first" => 31,
            _ => return None,
        }
    };
    (1..=31).contains(&n).then_some(n)
}

/// Where a repeating one ends.
#[derive(Clone, Copy)]
enum End {
    /// Through that day, or up to a time on it.
    On(Option<Day>, Option<Clock>),
    /// The next such weekday, that day too ("the end of the week").
    Week(i64),
    /// The last day of the month: this one, or the one named.
    Month(Option<(Option<i64>, i64)>),
    /// The last day of the year.
    Year(Option<i64>),
    /// "until march": the day before it starts.
    Before(Option<i64>, i64),
    /// "for 2 weeks", in seconds, and "for 3 months".
    Secs(i64),
    Months(i64),
    /// No telling.
    Unclear,
}

/// A piece of a date.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Atom {
    /// A number and how many digits it has.
    Num(i64, usize),
    /// "5th": only ever a day.
    Nth(i64),
    Month(i64),
}

/// A word's pieces: "5-Jan-2027", "5jan", "5th", "2027/01/05"; `None` when it's no part of a date.
fn atoms(w: &str) -> Option<Vec<Atom>> {
    if let Some(n) = ordinal(w) {
        return Some(vec![Atom::Nth(n)]);
    }
    let mut out = Vec::new();
    for piece in w.split(['/', '-', '.', ',', '\'']).filter(|p| !p.is_empty()) {
        let mut rest = piece;
        while !rest.is_empty() {
            let digits = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
            if digits > 0 {
                let tail = &rest[digits..];
                if let Some(s) = ["st", "nd", "rd", "th"].iter().find(|s| tail.starts_with(**s)) {
                    out.push(Atom::Nth(ordinal(&rest[..digits + 2])?));
                    rest = &tail[s.len()..];
                    continue;
                }
                out.push(Atom::Num(rest[..digits].parse().ok().filter(|_| digits <= 8)?, digits));
                rest = tail;
            } else {
                let letters = rest.find(|c: char| c.is_ascii_digit()).unwrap_or(rest.len());
                out.push(Atom::Month(month(&rest[..letters])?));
                rest = &rest[letters..];
            }
        }
    }
    (!out.is_empty() && out.len() <= 3).then_some(out)
}

fn full_year(n: i64, digits: usize) -> Option<i64> {
    match digits {
        4 => (1900..2200).contains(&n).then_some(n),
        2 => Some(2000 + n),
        _ => None,
    }
}

/// The date the pieces make, in whichever order they come. `whole`: they are one word, so a
/// two-digit year is a year ("5-jan-27") and not a time.
fn date_of(a: &[Atom], whole: bool, today: i64, region: Region) -> Option<Day> {
    let this_year = civil_from_days(today).0;
    let date = |year: Option<i64>, month: i64, day: i64| {
        // Without a year, one that has the date (29 February).
        let exists = year.map_or_else(|| day_count(2028, month, day), |y| day_count(y, month, day)).is_some();
        exists.then_some(Day::Date { year, month, day })
    };
    let day_of = |x: Atom| match x {
        Atom::Nth(n) => Some(n),
        Atom::Num(n, digits) if digits <= 2 => Some(n),
        _ => None,
    };
    let year_of = |x: Atom| match x {
        Atom::Num(n, 4) => full_year(n, 4),
        Atom::Num(n, 2) if whole || (this_year % 100..=this_year % 100 + 40).contains(&n) => full_year(n, 2),
        _ => None,
    };
    if let Some(at) = a.iter().position(|x| matches!(x, Atom::Month(_))) {
        let Atom::Month(month) = a[at] else { return None };
        let rest: Vec<Atom> = a.iter().copied().enumerate().filter(|(i, _)| *i != at).map(|(_, x)| x).collect();
        return match rest[..] {
            [d] => date(None, month, day_of(d)?),
            // The year is the long one, or the last; "27 jan 5th" has only one reading.
            [x, y] => {
                let with = |d: Atom, yr: Atom| date(Some(year_of(yr)?), month, day_of(d)?);
                if matches!(x, Atom::Num(_, 4)) { with(y, x) } else { with(x, y).or_else(|| with(y, x)) }
            }
            _ => None,
        };
    }
    // Numbers alone: the region's order, or the other one when that is no date ("5/13").
    let either = |year: Option<i64>, x: Atom, y: Atom, day_first: bool| {
        let (x, y) = (day_of(x)?, day_of(y)?);
        let (a, b) = if day_first { ((y, x), (x, y)) } else { ((x, y), (y, x)) };
        date(year, a.0, a.1).or_else(|| date(year, b.0, b.1))
    };
    match a {
        [Atom::Num(n, 8)] => {
            let ymd = |y: i64, m: i64, d: i64| full_year(y, 4).and_then(|y| date(Some(y), m, d));
            let dm = |(m, d): (i64, i64)| ymd(n % 10_000, m, d);
            let (x, y) = (n / 1_000_000, n / 10_000 % 100);
            let (a, b) = if region.day_first { ((y, x), (x, y)) } else { ((x, y), (y, x)) };
            ymd(n / 10_000, n / 100 % 100, n % 100).or_else(|| dm(a)).or_else(|| dm(b))
        }
        [x, y] if whole => either(None, *x, *y, region.day_first),
        // A year first is followed by the month, wherever it's written.
        [y @ Atom::Num(_, 4), a, b] => either(year_of(*y), *a, *b, false).filter(|_| year_of(*y).is_some()),
        [a, y @ Atom::Num(_, 4), b] | [a, b, y @ Atom::Num(_, 4)] => either(year_of(*y), *a, *b, region.day_first).filter(|_| year_of(*y).is_some()),
        [a, b, c] if whole => {
            let ahead = |d: &Day| matches!(d, Day::Date { year: Some(y), .. } if *y >= this_year);
            let last = year_of(*c).and_then(|y| either(Some(y), *a, *b, region.day_first));
            // "27/1/5": five is long gone, so the year came first.
            let first = || year_of(*a).and_then(|y| either(Some(y), *b, *c, false));
            last.filter(ahead).or_else(|| first().filter(ahead)).or(last)
        }
        _ => None,
    }
}

/// A date from the first word on, and the words it took. `led`: after "on", "from" or "every".
fn date(w: &[String], led: bool, start: bool, today: i64, region: Region) -> Option<(Day, usize)> {
    let edge = |to: usize| start || to >= w.len() || w[to].is_empty() || matches!(w[to].as_str(), "at" | "@" | "by" | "around" | "in" | "every" | "each") || clock(&w[to..], false).is_some();
    let mut taken: Vec<(Vec<Atom>, usize)> = Vec::new();
    let mut all = Vec::new();
    for (i, word) in w.iter().enumerate().take(6) {
        // "the 5th of january"; "of" and "the" only inside.
        if i > 0 && matches!(word.as_str(), "of" | "the" | "in") {
            continue;
        }
        let Some(a) = atoms(word) else { break };
        all.extend(a);
        if all.len() > 3 {
            break;
        }
        taken.push((all.clone(), i + 1));
    }
    // The longest reading first.
    for (a, to) in taken.iter().rev() {
        let whole = *to == 1;
        let named = a.iter().any(|x| matches!(x, Atom::Month(_)));
        // Bare numbers with a gap or a dot could be anything else: "1/2 kg", "chapters 3-4".
        let sure = named || a.len() == 3 || a.len() == 1 || w[0].contains('/') && w[0] != "24/7" && edge(*to) || led;
        if let Some(d) = date_of(a, whole, today, region).filter(|_| sure) {
            return Some((d, *to));
        }
    }
    None
}

/// Another day from the first word on. `led`: after "on", "next" or "this", where "sat" and
/// "sun" are days and not words.
fn day(w: &str, led: bool, next: bool) -> Option<Day> {
    match w {
        "today" => Some(Day::Offset(0)),
        "tomorrow" | "tmrw" | "tmr" | "tomorow" | "tommorow" | "tommorrow" => Some(Day::Offset(1)),
        "week" if next => Some(Day::Offset(7)),
        _ => weekday(w, led).map(|day| Day::Week { day, next }),
    }
}

/// What the words say about the time, and which of them say it (those are blanked in `w`).
struct Found {
    w: Vec<String>,
    after: Option<i64>,
    clock: Option<Clock>,
    day: Option<Day>,
    part: Option<Part>,
    again: Option<Again>,
    end: Option<End>,
}

impl Found {
    fn word(&self, i: usize) -> &str {
        self.w.get(i).map_or("", String::as_str)
    }

    /// The word before, `""` at the start.
    fn before(&self, i: usize) -> &str {
        i.checked_sub(1).map_or("", |i| self.word(i))
    }

    fn take(&mut self, from: usize, to: usize) {
        self.w[from..to].iter_mut().for_each(String::clear);
    }

    /// "sunday to thursday", "mon-fri".
    fn day_range(&self, i: usize) -> Option<(u8, usize)> {
        let (from, to, end) = match self.word(i).split_once('-') {
            Some((a, b)) => (a, b, i + 1),
            None if matches!(self.word(i + 1), "to" | "through" | "thru" | "-") => (self.word(i), self.word(i + 2), i + 3),
            None => return None,
        };
        let (from, to) = (weekday(from, true)?, weekday(to, true)?);
        let days = (0..=(to - from).rem_euclid(7)).fold(0, |days, n| days | 1 << ((from + n) % 7));
        Some((days, end))
    }

    /// Weekdays from `i` on: "mon and thu", "sunday, tuesday", "weekdays".
    fn week_days(&self, i: usize, region: Region) -> Option<(u8, usize)> {
        let (mut days, mut to, mut at) = (0, i, i);
        loop {
            let w = self.word(at);
            if let Some((range, end)) = self.day_range(at) {
                days |= range;
                to = end;
                at = to + usize::from(matches!(self.word(to), "and" | "&" | "+"));
                continue;
            }
            days |= match w.trim_end_matches('s') {
                "weekday" | "workday" => ALL_DAYS & !region.weekend,
                "weekend" => region.weekend,
                one => match weekday(w, true).or_else(|| weekday(one, true)) {
                    Some(d) => 1 << d,
                    None => break,
                },
            };
            to = at + 1;
            at = to + usize::from(matches!(self.word(to), "and" | "&" | "+"));
        }
        (days != 0).then_some((days, to))
    }

    /// "every day", "every 2 weeks on mon", "daily", "on mondays", "every 5th of the month".
    fn find_again(&mut self, today: i64, region: Region) {
        for i in 0..self.w.len() {
            let every = matches!(self.word(i), "every" | "each");
            let hit = if every { self.every(i + 1, today, region) } else { self.adverb(i, region) };
            let Some((again, to)) = hit else { continue };
            self.again = Some(again);
            // "the 5th of every month"
            let from = if self.before(i) == if every { "of" } else { "on" } { i - 1 } else { i };
            self.take(from, to);
            if let Again::Weeks(n, 0) = again {
                let on = to + usize::from(self.word(to) == "on");
                if let Some((days, end)) = self.week_days(on, region) {
                    self.again = Some(Again::Weeks(n, days));
                    self.take(to, end);
                }
            }
            // "every day from sunday to thursday" is those days, not one week's.
            if again == Again::Days(1) {
                if let Some((from, (days, end))) = (0..self.w.len()).filter(|i| self.word(*i) == "from").find_map(|i| Some((i, self.day_range(i + 1)?))) {
                    self.again = Some(Again::Weeks(1, days));
                    self.take(from, end);
                }
            }
            return;
        }
    }

    /// What follows "every", and where it ends.
    fn every(&mut self, i: usize, today: i64, region: Region) -> Option<(Again, usize)> {
        let unit_of = |w: &str, n: i64| {
            Some(match w {
                "day" | "days" => Again::Days(n),
                "week" | "weeks" => Again::Weeks(n, 0),
                "month" | "months" => Again::Months(n),
                "year" | "years" => Again::Years(n),
                _ => match unit(w)? {
                    s if (60..DAY).contains(&s) => Again::Minutes(n * s / 60),
                    _ => return None,
                },
            })
        };
        // "every other day", "every 2 weeks", "every 2nd friday".
        let first = self.word(i);
        let (n, j) = match first {
            "other" => (2, i + 1),
            "single" => (1, i + 1),
            _ => match number(first).or_else(|| ordinal(first)).filter(|n| *n > 0) {
                Some(n) => (n, i + 1),
                None => (1, i),
            },
        };
        if let Some((secs, took)) = duration(&self.w[i.min(self.w.len())..]).filter(|(s, _)| s % DAY != 0) {
            return (secs >= 60).then_some((Again::Minutes(secs / 60), i + took));
        }
        if let Some(again) = unit_of(self.word(j), n) {
            return Some((again, j + 1));
        }
        if let Some((days, to)) = self.week_days(j, region) {
            return Some((Again::Weeks(n, days), to));
        }
        if let Some(p) = part(self.word(j)) {
            self.part = Some(p);
            return Some((Again::Days(n), j + 1));
        }
        // "every 5 jan" and "every 5th": the day itself is found with the other days.
        let dated = date(self.w.get(i..)?, true, false, today, region).is_some() || ordinal(first).is_some();
        dated.then_some((Again::Dated, i))
    }

    /// "daily" and its like beside the time or at the end ("the daily report" is a text), and
    /// "on mondays".
    fn adverb(&self, i: usize, region: Region) -> Option<(Again, usize)> {
        let w = self.word(i);
        let again = match w {
            "everyday" => return Some((Again::Days(1), i + 1)),
            "daily" => Again::Days(1),
            "hourly" => Again::Minutes(60),
            "weekly" => Again::Weeks(1, 0),
            "monthly" => Again::Months(1),
            "yearly" | "annually" => Again::Years(1),
            _ => {
                let plural = w.ends_with("days") && w != "days" || w == "weekends";
                let (days, to) = self.week_days(i, region).filter(|_| plural)?;
                return Some((Again::Weeks(1, days), to));
            }
        };
        let next = self.word(i + 1);
        (next.is_empty() || matches!(next, "at" | "@" | "on" | "from" | "starting" | "in" | "until" | "till" | "til" | "ending" | "for") || clock(&self.w[i + 1..], false).is_some()).then_some((again, i + 1))
    }

    /// "until friday", "till 5 jan", "ending on the 5th", "from 1 jan to 1 feb", "for 2 weeks".
    fn find_end(&mut self, today: i64, region: Region) {
        let by_time = matches!(self.again, Some(Again::Minutes(_)));
        for i in 0..self.w.len() {
            let from = self.w[..i].iter().any(|w| matches!(w.as_str(), "from" | "starting"));
            let said = matches!(self.word(i), "until" | "till" | "til");
            let hit = match self.word(i) {
                "for" => self.length(i + 1),
                "ending" | "ends" | "through" | "thru" => self.end_at(i + 1, by_time, today, region),
                "to" if from => self.end_at(i + 1, by_time, today, region),
                _ if said => self.end_at(i + 1, by_time, today, region),
                _ => None,
            };
            if let Some((end, to)) = hit {
                self.end = Some(end);
                return self.take(i, to);
            }
            if said {
                self.end = Some(End::Unclear);
                return;
            }
        }
    }

    /// The end said from `i` on, and where its words stop. `by_time`: for "every 2 hours" a time
    /// is part of the end; for a daily one it's the time of day ("every day until friday at 9").
    fn end_at(&self, i: usize, by_time: bool, today: i64, region: Region) -> Option<(End, usize)> {
        let skip = |i: usize, words: &[&str]| i + usize::from(words.contains(&self.word(i)));
        let year = |i: usize| self.word(i).parse().ok().filter(|_| self.word(i).len() == 4).and_then(|y| full_year(y, 4));
        let i = skip(skip(i, &["on"]), &["the"]);
        if self.word(i) == "end" && self.word(i + 1) == "of" {
            let j = skip(i + 2, &["the", "this"]);
            let end = match self.word(j) {
                "day" | "today" => End::On(Some(Day::Offset(0)), None),
                // The last day off closes the week.
                "week" => End::Week((0..7).find(|d| region.weekend >> d & 1 == 1 && region.weekend >> ((d + 1) % 7) & 1 == 0)?),
                "month" => End::Month(None),
                "year" => End::Year(None),
                w => match month(w) {
                    Some(m) => return Some((End::Month(Some((year(j + 1), m))), j + 1 + usize::from(year(j + 1).is_some()))),
                    None => End::Year(Some(year(j)?)),
                },
            };
            return Some((end, j + 1));
        }
        let dated = |i: usize| date(self.w.get(i..)?, true, false, today, region).map(|(d, n)| (d, i + n));
        let named = weekday(self.word(i), true).is_some();
        let next = self.word(i) == "next";
        let j = skip(i, &["next", "this"]);
        let found = dated(i)
            .map(|(d, to)| (d, to + usize::from(weekday(self.word(to), true).is_some())))
            .or_else(|| dated(i + 1).filter(|_| named))
            .or_else(|| day(self.word(j), true, next).map(|d| (d, j + 1)))
            .or_else(|| ordinal(self.word(i)).map(|n| (Day::OfMonth(n), i + 1)));
        let time = |to: usize| {
            let at = skip(to, &["at", "@"]);
            clock(self.w.get(at..)?, true).filter(|_| by_time).map(|(c, n)| (c, at + n))
        };
        match found {
            Some((d, to)) => Some(match time(to) {
                Some((c, to)) => (End::On(Some(d), Some(c)), to),
                None => (End::On(Some(d), None), to),
            }),
            None => {
                if let Some(m) = month(self.word(i)) {
                    let y = year(i + 1);
                    // "every month until march" has March's too.
                    let whole = matches!(self.again, Some(Again::Months(_) | Again::Years(_) | Again::Dated));
                    return Some((if whole { End::Month(Some((y, m))) } else { End::Before(y, m) }, i + 1 + usize::from(y.is_some())));
                }
                year(i).map(|y| (End::Year(Some(y)), i + 1)).or_else(|| time(i).map(|(c, to)| (End::On(None, Some(c)), to)))
            }
        }
    }

    /// "2 weeks", "the next 3 months", from `i` on. Only what outlasts one round is an end:
    /// "fast every month for 3 days" and "study every day for 2 hours" say what to do.
    fn length(&self, i: usize) -> Option<(End, usize)> {
        let i = i + usize::from(self.word(i) == "the");
        let i = i + usize::from(self.word(i) == "next");
        let round = match self.again? {
            Again::Minutes(n) => n.saturating_mul(60),
            Again::Weeks(_, days) if days.count_ones() > 1 => DAY,
            Again::Days(n) => n.saturating_mul(DAY),
            Again::Weeks(n, _) => n.saturating_mul(7 * DAY),
            Again::Months(n) => n.saturating_mul(31 * DAY),
            Again::Years(n) => n.saturating_mul(366 * DAY),
            Again::Dated => 31 * DAY,
        };
        let months = match self.word(i + 1) {
            "month" | "months" => 1,
            "year" | "years" => 12,
            _ => 0,
        };
        let n = if matches!(self.word(i), "a" | "one") { Some(1) } else { number(self.word(i)).filter(|n| *n > 0) };
        let (end, secs, to) = match n.filter(|_| months > 0) {
            Some(n) => (End::Months(n * months), n * months * 30 * DAY, i + 2),
            None => {
                let (secs, took) = duration(self.w.get(i..)?)?;
                (End::Secs(secs), secs, i + took)
            }
        };
        (secs > round && secs < 200 * 366 * DAY).then_some((end, to))
    }

    fn find_after(&mut self) {
        // The last one said wins, as with the clock.
        for i in (0..self.w.len()).rev() {
            if matches!(self.word(i), "in" | "after") {
                if let Some((secs, n)) = duration(&self.w[i + 1..]) {
                    self.after = Some(secs);
                    self.take(i, i + 1 + n);
                    return;
                }
            }
        }
    }

    /// Takes a day at `from..to` with the words that lead to it, and a weekday beside a date
    /// ("monday 4 jan").
    fn take_day(&mut self, mut from: usize, mut to: usize, dated: bool) {
        if dated {
            to += usize::from(weekday(self.word(to), true).is_some());
            from -= usize::from(weekday(self.before(from), true).is_some());
        }
        while matches!(self.before(from), "on" | "the" | "from" | "starting" | "beginning" | "this" | "next") {
            from -= 1;
        }
        self.take(from, to);
    }

    fn find_day(&mut self, today: i64, region: Region) {
        for i in 0..self.w.len() {
            let led = matches!(self.before(i), "on" | "from" | "starting" | "every" | "each") || self.before(i) == "the" && i >= 2 && self.word(i - 2) == "on";
            if let Some((d, n)) = date(&self.w[i..], led, i == 0, today, region) {
                self.day = Some(d);
                return self.take_day(i, i + n, true);
            }
        }
        for i in 0..self.w.len() {
            let next = self.before(i) == "next";
            let led = next || matches!(self.before(i), "on" | "this" | "from" | "starting");
            if self.word(i) == "tonight" {
                (self.day, self.part) = (Some(Day::Offset(0)), Some(Part::Night));
                return self.take(i, i + 1);
            }
            if let Some(d) = day(self.word(i), led, next) {
                self.day = Some(d);
                return self.take_day(i, i + 1, false);
            }
            // "on the 5th", "the 5th" beside the time or at the end: this month's or next's.
            if let Some(n) = ordinal(self.word(i)).filter(|_| matches!(self.before(i), "the" | "on") || self.again == Some(Again::Dated) && self.before(i).is_empty()) {
                let of_month = ["of", "the", "month"].iter().enumerate().all(|(k, x)| self.word(i + 1 + k) == *x);
                let to = i + 1 + if of_month { 3 } else { 0 };
                let next = self.word(to);
                if of_month || next.is_empty() || matches!(next, "at" | "@" | "by") || clock(&self.w[to..], false).is_some() {
                    self.day = Some(Day::OfMonth(n));
                    return self.take_day(i, to, true);
                }
            }
        }
    }

    fn find_clock(&mut self) {
        let repeats = self.again.is_some();
        let lead = move |w: &str| matches!(w, "at" | "@" | "by" | "around") || repeats && matches!(w, "from" | "starting");
        // The last one said wins: "look at 3 flats at 5".
        for i in (0..self.w.len()).rev() {
            let word = self.word(i);
            if word.is_empty() {
                continue;
            }
            // "tomorrow 5": right after its day, at the very end.
            let after_day = i > 0 && self.before(i).is_empty() && i + 1 == self.w.len();
            let glued: Option<Vec<String>> = word.strip_prefix('@').filter(|r| !r.is_empty()).map(|r| std::iter::once(r.to_string()).chain(self.w[i + 1..].iter().cloned()).collect());
            let hit = match &glued {
                Some(w) => clock(w, true).map(|(c, n)| (c, i + n)),
                None if lead(word) => clock(&self.w[i + 1..], true).map(|(c, n)| (c, i + 1 + n)),
                None => clock(&self.w[i..], after_day).map(|(c, n)| (c, i + n)),
            };
            if let Some((c, to)) = hit {
                self.clock = Some(c);
                // "around 5pm", found at its number first: the word before goes with it.
                let mut from = i;
                while lead(self.before(from)) {
                    from -= 1;
                }
                self.take(from, to);
                return;
            }
        }
    }

    fn find_part(&mut self) {
        for i in 0..self.w.len() {
            let Some(p) = part(self.word(i)) else { continue };
            let from = match (self.before(i), i.checked_sub(2).map(|i| self.word(i))) {
                ("the", Some("in")) => i - 2,
                ("this", _) => i - 1,
                ("at", _) if p == Part::Night => i - 1,
                ("", _) if i > 0 => i,
                _ => continue,
            };
            self.part = Some(p);
            return self.take(from, i + 1);
        }
    }
}

fn find(w: Vec<String>, today: i64, region: Region) -> Found {
    let mut f = Found { w, after: None, clock: None, day: None, part: None, again: None, end: None };
    f.find_again(today, region);
    if f.again.is_some() {
        f.find_end(today, region);
    }
    f.find_after();
    // "in 2 days" leaves the time of day open; "in 20 min" is all there is to say.
    if f.after.is_some_and(|s| s % DAY != 0) {
        return f;
    }
    // The day first, so that its number is not taken for a time ("on 5 jan").
    if f.after.is_none() {
        f.find_day(today, region);
    }
    f.find_clock();
    f.find_part();
    f
}

/// The first day from today on that `is` one (29 February is at most eight years away).
fn ahead(today: i64, is: impl Fn(i64, i64, i64) -> bool) -> Option<i64> {
    (today..today + 366 * 8 + 1).find(|d| {
        let (y, m, dd) = civil_from_days(*d);
        is(y, m, dd)
    })
}

/// The hour a part of the day stands for without a time.
fn part_hour(p: Option<Part>) -> i64 {
    match p {
        Some(Part::Morning) => 9,
        Some(Part::Afternoon) => 15,
        Some(Part::Evening) => 19,
        Some(Part::Night) => 21,
        None => DEFAULT_HOUR,
    }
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
        if f.part.is_none() && matches!(day, Some(Day::Offset(0)) | None) {
            return Err(Problem::NoTime);
        }
        return on_day(day.unwrap_or(Day::Offset(0)), now, part_hour(f.part) * 3600);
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

/// A repeating one: its first time, and the rule for the rest.
fn resolve_again(f: &Found, again: Again, now: i64) -> Result<(When, Repeat), Problem> {
    let today = now.div_euclid(DAY);
    if let Again::Minutes(n) = again {
        let every = Repeat { every: Every::Minutes(n), secs: 0, until: None };
        // "every 2 hours" starts one round from now, "every 2 hours from 9" at 9.
        let set = f.clock.is_some() || f.day.is_some() || f.after.is_some();
        let first = if set { resolve(f, now)? } else { When::In(n * 60) };
        let at = match first {
            When::In(s) => now + s,
            When::At(t) => t,
        };
        // "for 2 hours" counts from now unless a start was said.
        let until = f.end.map(|end| end_of(end, if set { at } else { now }, at, now)).transpose()?;
        return if until.is_some_and(|u| u < at) { Err(Problem::Ended) } else { Ok((first, Repeat { until, ..every })) };
    }
    let secs = f.clock.map_or(part_hour(f.part) * 3600, |c| daytime(c, f.part));
    let start = match (f.after, f.day) {
        (Some(secs), _) => today + secs / DAY,
        (None, Some(Day::Offset(n))) => today + n,
        // The first time that day comes round is found below; a year said is a start.
        (None, Some(Day::Date { year: Some(y), month, day })) => day_count(y, month, day).ok_or(Problem::NoTime)?,
        (None, Some(Day::Date { month, day, .. })) => ahead(today, |_, m, d| (m, d) == (month, day)).ok_or(Problem::NoTime)?,
        (None, Some(Day::Week { day, next })) => today + in_week(today, day, next),
        (None, Some(Day::OfMonth(_)) | None) => today,
    };
    // Without days of its own, it takes the first time's.
    let from = if start * DAY + secs > now { start } else { start + 1 };
    let every = match (again, f.day) {
        (Again::Days(n), _) => Every::Days(n),
        (Again::Weeks(n, 0), Some(Day::Week { day, .. })) => Every::Weeks { n, days: 1 << day },
        (Again::Weeks(n, 0), Some(_)) => Every::Weeks { n, days: 1 << weekday_of(start) },
        (Again::Weeks(n, 0), None) => Every::Weeks { n, days: 1 << weekday_of(from) },
        (Again::Weeks(n, days), _) => Every::Weeks { n, days },
        (Again::Months(n), Some(Day::OfMonth(day))) => Every::Months { n, day },
        (Again::Dated, Some(Day::OfMonth(day))) => Every::Months { n: 1, day },
        (Again::Months(n), day) => Every::Months { n, day: civil_from_days(if day.is_some() { start } else { from }).2 },
        (Again::Dated, Some(Day::Date { month, day, .. })) => Every::Years { n: 1, month, day },
        (Again::Years(n), Some(Day::Date { month, day, .. })) => Every::Years { n, month, day },
        (Again::Years(n), day) => {
            let (_, month, day) = civil_from_days(if day.is_some() { start } else { from });
            Every::Years { n, month, day }
        }
        (Again::Dated, _) => return Err(Problem::NoTime),
        (Again::Minutes(n), _) => Every::Minutes(n),
    };
    let repeat = Repeat { every, secs, until: None };
    let first = (from..from + 366 * 8 + 1).find(|d| repeat.falls_on(*d)).ok_or(Problem::NoTime)?;
    let until = f.end.map(|end| end_of(end, first * DAY, first * DAY, now)).transpose()?;
    let repeat = Repeat { until, ..repeat };
    if !repeat.reaches(first) {
        return Err(Problem::Ended);
    }
    Ok((When::At(first * DAY + secs), repeat))
}

/// The last local moment of a repeating one that first comes at `first`; lengths count from
/// `start`. A weekday or a day of the month is the next one after the first time.
fn end_of(end: End, start: i64, first: i64, now: i64) -> Result<i64, Problem> {
    let last_of = |day: i64| (day + 1) * DAY - 1;
    let today = first.div_euclid(DAY);
    let (y, m, _) = civil_from_days(today);
    let month_end = |y: i64, m: i64| last_of(day_or_last(y, m, 31));
    let day = match end {
        End::Unclear => return Err(Problem::Until),
        End::Secs(secs) => return Ok(start + secs - i64::from(secs % DAY == 0)),
        End::Months(n) => {
            let (y, m, d) = civil_from_days(start.div_euclid(DAY));
            let months = y * 12 + m - 1 + n;
            return Ok(day_or_last(months.div_euclid(12), months.rem_euclid(12) + 1, d) * DAY + start.rem_euclid(DAY) - 1);
        }
        End::Week(day) => today + in_week(today, day, false),
        End::Month(None) => return Ok(month_end(y, m)),
        End::Month(Some((year, to))) => return Ok(month_end(year.unwrap_or(if to < m { y + 1 } else { y }), to)),
        End::Year(year) => return Ok(month_end(year.unwrap_or(y), 12)),
        End::Before(year, to) => return day_count(year.unwrap_or(if to <= m { y + 1 } else { y }), to, 1).map(|d| d * DAY - 1).ok_or(Problem::Until),
        End::On(None, None) => return Err(Problem::Until),
        End::On(None, Some(c)) => {
            // The next such time: "every 2 hours until 6".
            let half = |h: i64| today * DAY + h * 3600 + c.m * 60;
            let hours = if c.exact { [c.h, c.h + 24, c.h + 24, c.h + 24] } else { [c.h % 12, c.h % 12 + 12, c.h % 12 + 24, c.h % 12 + 36] };
            return hours.into_iter().map(half).find(|t| *t >= first).ok_or(Problem::Until);
        }
        End::On(Some(day), _) => match day {
            Day::Offset(n) => now.div_euclid(DAY) + n,
            Day::Week { day, .. } => today + in_week(today, day, true),
            Day::Date { year: Some(y), month, day } => day_count(y, month, day).ok_or(Problem::Until)?,
            Day::Date { month, day, .. } => ahead(today, |_, m, d| (m, d) == (month, day)).ok_or(Problem::Until)?,
            Day::OfMonth(day) => ahead(today + 1, |_, _, d| d == day).ok_or(Problem::Until)?,
        },
    };
    Ok(match end {
        End::On(_, Some(c)) => day * DAY + daytime(c, None),
        _ => last_of(day),
    })
}

/// Seconds into its day of a time on a named day: "tomorrow at 5" is the afternoon's, "at 8" the
/// morning's; past 24 hours for a night's small hours.
fn daytime(c: Clock, part: Option<Part>) -> i64 {
    let h = match part {
        // "tonight at midnight", "tonight at 1 am"
        Some(Part::Night) if c.exact && c.h < EARLY_HOUR => c.h + 24,
        _ if c.exact => c.h,
        Some(Part::Morning) => c.h,
        Some(Part::Night) if c.h == 12 || c.h < 5 => c.h % 12 + 24,
        Some(_) => c.h % 12 + 12,
        None if c.h <= EARLY_HOUR => c.h + 12,
        None => c.h,
    };
    h * 3600 + c.m * 60
}

/// Days until a weekday, today counting unless `next` was said.
fn in_week(today: i64, day: i64, next: bool) -> i64 {
    let ahead = (day - weekday_of(today)).rem_euclid(7);
    if next && ahead == 0 { 7 } else { ahead }
}

fn on_day(day: Day, now: i64, secs: i64) -> Result<When, Problem> {
    let today = now.div_euclid(DAY);
    let at = |d: i64| d * DAY + secs;
    // Today's only while its time is ahead; else the day comes round again.
    let from = if at(today) > now { today } else { today + 1 };
    let d = match day {
        Day::Offset(n) => today + n,
        Day::Week { day, next } => {
            let d = today + in_week(today, day, next);
            if at(d) > now { d } else { d + 7 }
        }
        Day::Date { year: Some(y), month, day } => day_count(y, month, day).ok_or(Problem::NoTime)?,
        Day::Date { month, day, .. } => ahead(from, |_, m, d| (m, d) == (month, day)).ok_or(Problem::NoTime)?,
        Day::OfMonth(day) => ahead(from, |_, _, d| d == day).ok_or(Problem::NoTime)?,
    };
    if at(d) > now { Ok(When::At(at(d))) } else { Err(Problem::Past) }
}

/// Eastern digits as plain ones, and a time glued to an ISO date set apart ("2027-01-05T17:00").
fn tidy(input: &str) -> String {
    let plain: Vec<char> = input
        .chars()
        .map(|c| match c {
            '٠'..='٩' => char::from(b'0' + (c as u32 - '٠' as u32) as u8),
            '۰'..='۹' => char::from(b'0' + (c as u32 - '۰' as u32) as u8),
            '\u{2010}'..='\u{2015}' => '-',
            '’' => '\'',
            c => c,
        })
        .collect();
    let digit = |i: Option<usize>| i.and_then(|i| plain.get(i)).is_some_and(char::is_ascii_digit);
    let glue = |i: usize| matches!(plain[i], 'T' | 't') && digit(i.checked_sub(1)) && digit(Some(i + 1));
    (0..plain.len()).map(|i| if glue(i) { ' ' } else { plain[i] }).collect()
}

/// What's typed as a reminder: its words about the time taken out of its text.
pub fn parse(input: &str, now_local: i64, region: Region) -> Result<Parsed, Problem> {
    let input = tidy(input);
    let words: Vec<&str> = input.split_whitespace().collect();
    let mut low: Vec<String> = words.iter().map(|w| w.to_lowercase().trim_matches([',', '.', '!', '?', ';', '(', ')']).to_string()).collect();
    // A word of punctuation alone is no gap: gaps are the words taken.
    low.iter_mut().zip(&words).filter(|(l, _)| l.is_empty()).for_each(|(l, w)| *l = w.to_string());
    let mut f = find(low.clone(), now_local.div_euclid(DAY), region);
    let (when, repeat) = match f.again {
        Some(again) => {
            resolve_again(&f, again, now_local).map(|(w, r)| (w, Some(r)))?
        }
        None => (resolve(&f, now_local)?, None),
    };
    // "remind me to", and the "to" that a time at the start leaves behind ("at 5 to call").
    let word = |i: usize| low.get(i).map_or("", String::as_str);
    let please = usize::from(word(0) == "please");
    if word(please) == "remind" && word(please + 1) == "me" {
        f.take(0, please + 2);
    }
    if let Some(first) = f.w.iter().position(|w| !w.is_empty()).filter(|i| *i > 0) {
        if matches!(word(first), "to" | "that" | "about") {
            f.take(first, first + 1);
        }
    }
    let kept: Vec<&str> = words.iter().zip(&f.w).filter(|(_, left)| !left.is_empty()).map(|(w, _)| *w).collect();
    let text: String = kept.join(" ").trim_matches([',', ' ', ';']).chars().take(MAX_TEXT).collect();
    Ok(Parsed { text: if text.is_empty() { "Reminder".into() } else { text }, when, repeat })
}

#[cfg(test)]
mod tests {
    use super::super::reminder::when_text;
    use super::*;

    const EGYPT: Region = Region { day_first: true, weekend: 0b011_0000 };
    const US: Region = Region { day_first: false, weekend: 0b110_0000 };

    /// Monday 28 December 2026 at `h`:`m`, local.
    fn now(h: i64, m: i64) -> i64 {
        20_815 * DAY + h * 3600 + m * 60
    }

    fn when(w: When, now: i64) -> String {
        match w {
            When::In(s) => format!("in {s}"),
            When::At(t) => when_text(t, now),
        }
    }

    /// The reminder's text and its time as the card says it.
    fn say(input: &str, now: i64) -> (String, String) {
        match parse(input, now, EGYPT) {
            Ok(p) => (p.text, when(p.when, now)),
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
        check(n, "party 27 dec", "party", "Mon 27 Dec 2027 09:00");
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
    fn a_date_in_every_order() {
        let n = now(8, 6);
        for d in [
            "2027-01-05", "2027/1/5", "2027.01.05", "20270105", "05012027", "5/1/2027", "05-01-2027", "5.1.2027", "5/1/27", "5-1-27", "27/1/5", "5/2027/1", "5/1", "05/01",
            "5 jan", "jan 5", "5 January 2027", "January 5 2027", "January 5, 2027", "Jan. 5th, 2027", "2027 jan 5", "2027 5 jan", "jan 2027 5", "5 2027 jan", "5th jan 27", "5-jan-2027",
            "5/Jan/27", "jan-5-2027", "2027-jan-05", "5jan", "5jan2027", "jan5", "5th of January", "the 5th of january 2027", "january the 5th", "fifth of january", "5 1 2027", "2027 1 5",
            "tuesday 5 jan", "Tue, 5 Jan 2027", "5 jan tuesday", "٥/١/٢٠٢٧", "5 jan '27", "the 5th",
        ] {
            for (typed, text) in [(format!("pay rent {d}"), "pay rent"), (format!("{d} pay rent"), "pay rent"), (format!("pay rent on {d}"), "pay rent")] {
                // "the 5th" needs its place, and a year's end can't run into the text's start.
                if d == "the 5th" && typed.starts_with(d) {
                    continue;
                }
                check(n, &typed, text, "Tue 5 Jan 09:00");
            }
            check(n, &format!("pay rent {d} at 5"), "pay rent", "Tue 5 Jan 17:00");
            check(n, &format!("pay rent {d} 17:00"), "pay rent", "Tue 5 Jan 17:00");
            check(n, &format!("pay rent at 5pm on {d}"), "pay rent", "Tue 5 Jan 17:00");
        }
        check(n, "pay rent 2027-01-05T17:30", "pay rent", "Tue 5 Jan 17:30");
        check(n, "pay rent 5/6/2028", "pay rent", "Mon 5 Jun 2028 09:00");
        check(n, "pay rent on the twenty-first of march", "pay rent", "Sun 21 Mar 09:00");
        check(n, "leap 29 feb", "leap", "Tue 29 Feb 2028 09:00");
    }

    #[test]
    fn short_dates_follow_the_region_unless_only_one_order_fits() {
        let n = now(8, 6);
        let us = |t: &str| parse(t, n, US).map(|p| when(p.when, n)).unwrap_or_default();
        assert_eq!(us("pay 2/1/2027"), "Mon 1 Feb 09:00");
        assert_eq!(us("pay 2/1"), "Mon 1 Feb 09:00");
        assert_eq!(us("pay 13/1"), "Wed 13 Jan 09:00");
        assert_eq!(us("pay 2027-02-01"), "Mon 1 Feb 09:00");
        check(n, "pay 2/1/2027", "pay", "Sat 2 Jan 09:00");
        check(n, "pay 1/13/2027", "pay", "Wed 13 Jan 09:00");
        check(n, "pay 2027-02-01", "pay", "Mon 1 Feb 09:00");
        check(n, "pay 2027/13/1", "pay", "Wed 13 Jan 09:00");
    }

    #[test]
    fn the_region_from_windows() {
        assert_eq!(Region::new("dd/MM/yyyy", "EG"), EGYPT);
        assert_eq!(Region::new("M/d/yyyy", "US"), US);
        assert!(!Region::new("yyyy-MM-dd", "SE").day_first);
        assert!(Region::new("", "").day_first);
    }

    #[test]
    fn dates_that_are_none() {
        let n = now(8, 6);
        for t in ["gym every 9999999999999999999 days", "gym every 9999999999999 hours", "gym every 99999999999 years", "in 9999999999999999 hours"] {
            if let Ok(p) = parse(t, n, EGYPT) {
                p.repeat.map(|r| r.around(n, n, &|t, _| t));
            }
        }
        for t in ["pay 30/2", "pay 31/4/2027", "pay 2027-02-30", "pay 99/99/2027", "pay 5/2027", "pay 0/1", "pay 123456789"] {
            check(n, t, "", "NoTime");
        }
        check(n, "pay 5 jan 2026", "", "Past");
        check(n, "pay 5/1/2020", "", "Past");
        check(n, "buy 1/2 kg at 5", "buy 1/2 kg", "Today 17:00");
        check(n, "read chapters 3-4 at 5", "read chapters 3-4", "Today 17:00");
        check(n, "check the 24/7 line at 5", "check the 24/7 line", "Today 17:00");
        check(n, "install 1.2.3 at 5", "install 1.2.3", "Today 17:00");
        check(n, "read the 5th chapter at 5", "read the 5th chapter", "Today 17:00");
        check(n, "call 0100 123 4567 at 5", "call 0100 123 4567", "Today 17:00");
        check(n, "pay 2000 on 5 jan", "pay 2000", "Tue 5 Jan 09:00");
        check(n, "send 3 mails in march at 5", "send 3 mails in march", "Today 17:00");
    }

    /// The text, how it repeats, and its first time.
    #[track_caller]
    fn again(input: &str, text: &str, label: &str, first: &str) {
        let n = now(8, 6);
        let p = parse(input, n, EGYPT).unwrap_or_else(|e| panic!("{input}: {e:?}"));
        let said = (p.text.as_str(), p.repeat.map(|r| r.label()).unwrap_or_default(), when(p.when, n));
        assert_eq!(said, (text, label.to_string(), first.to_string()), "{input}");
    }

    #[test]
    fn repeating_ones() {
        again("drink water every day at 9", "drink water", "Every day 09:00", "Today 09:00");
        again("every day at 5 drink water", "drink water", "Every day 17:00", "Today 17:00");
        again("take pills every day at 8", "take pills", "Every day 08:00", "Tomorrow 08:00");
        again("water plants at 5 daily", "water plants", "Every day 17:00", "Today 17:00");
        again("water plants daily at 5", "water plants", "Every day 17:00", "Today 17:00");
        again("water plants everyday 5pm", "water plants", "Every day 17:00", "Today 17:00");
        again("take pills every morning", "take pills", "Every day 09:00", "Today 09:00");
        again("take pills every night at 10", "take pills", "Every day 22:00", "Today 22:00");
        again("lock up every night at 12", "lock up", "Every day 00:00", "Tomorrow 00:00");
        again("gym every other day at 6pm", "gym", "Every 2 days 18:00", "Today 18:00");
        again("gym every 3 days starting tomorrow at 7", "gym", "Every 3 days 07:00", "Tomorrow 07:00");
        again("stretch every 2 hours", "stretch", "Every 2 hours", "in 7200");
        again("stretch every hour", "stretch", "Every hour", "in 3600");
        again("stretch every 45 min", "stretch", "Every 45 minutes", "in 2700");
        again("stretch every 90min", "stretch", "Every 90 minutes", "in 5400");
        again("stretch every half an hour", "stretch", "Every 30 minutes", "in 1800");
        again("stretch every 2 hours starting at 10", "stretch", "Every 2 hours", "Today 10:00");
        again("stretch every 2 hours from 10am", "stretch", "Every 2 hours", "Today 10:00");
    }

    #[test]
    fn repeating_by_the_week() {
        again("standup every monday at 10", "standup", "Every Mon 10:00", "Today 10:00");
        again("standup every monday at 8am", "standup", "Every Mon 08:00", "Mon 4 Jan 08:00");
        again("gym every mon, wed and fri at 6pm", "gym", "Every Mon, Wed, Fri 18:00", "Today 18:00");
        again("gym on tuesdays and thursdays at 7am", "gym", "Every Tue, Thu 07:00", "Tomorrow 07:00");
        again("standup every weekday at 10", "standup", "Every Sun–Thu 10:00", "Today 10:00");
        again("rest every weekend at 10", "rest", "Every Fri, Sat 10:00", "Fri 1 Jan 10:00");
        again("report every week on thursday at 4", "report", "Every Thu 16:00", "Thu 31 Dec 16:00");
        again("report every week", "report", "Every Mon 09:00", "Today 09:00");
        again("report weekly on thursday", "report", "Every Thu 09:00", "Thu 31 Dec 09:00");
        again("report thursday at 4 every week", "report", "Every Thu 16:00", "Thu 31 Dec 16:00");
        again("report every 2 weeks on thu at 4", "report", "Every 2 weeks, Thu 16:00", "Thu 31 Dec 16:00");
        again("clean every 2nd friday", "clean", "Every 2 weeks, Fri 09:00", "Fri 1 Jan 09:00");
        let us = parse("standup every weekday at 8", now(8, 6), US).unwrap();
        assert_eq!(us.repeat.unwrap().label(), "Every Mon–Fri 08:00");
    }

    /// The label with its end, and the first time.
    #[track_caller]
    fn ends(input: &str, text: &str, label: &str, first: &str) {
        let n = now(8, 6);
        let p = parse(input, n, EGYPT).unwrap_or_else(|e| panic!("{input}: {e:?}"));
        let said = (p.text.as_str(), p.repeat.map(|r| r.label_until(n)).unwrap_or_default(), when(p.when, n));
        assert_eq!(said, (text, label.to_string(), first.to_string()), "{input}");
    }

    #[test]
    fn repeating_until_a_day() {
        // Today is Monday 28 December 2026.
        for end in ["until 5 jan", "until 5/1", "till 5 Jan 2027", "til jan 5th", "until 2027-01-05", "until tuesday 5 jan", "until the 5th", "ending on 5 jan", "ending 5/1/2027", "until 5 jan 2027,"] {
            ends(&format!("take pills every day at 9 {end}"), "take pills", "Every day 09:00 until 5 Jan", "Today 09:00");
            ends(&format!("every day at 9 {end} take pills"), "take pills", "Every day 09:00 until 5 Jan", "Today 09:00");
            ends(&format!("take pills every day {end} at 9"), "take pills", "Every day 09:00 until 5 Jan", "Today 09:00");
            ends(&format!("take pills daily {end}"), "take pills", "Every day 09:00 until 5 Jan", "Today 09:00");
        }
        ends("take pills every day at 9 until friday", "take pills", "Every day 09:00 until 1 Jan", "Today 09:00");
        ends("take pills every day at 9 until monday", "take pills", "Every day 09:00 until 4 Jan", "Today 09:00");
        ends("take pills every day at 9 until tomorrow", "take pills", "Every day 09:00 until 29 Dec", "Today 09:00");
        ends("take pills every day at 9 until next week", "take pills", "Every day 09:00 until 4 Jan", "Today 09:00");
        ends("take pills every day at 9 until the end of the month", "take pills", "Every day 09:00 until 31 Dec", "Today 09:00");
        ends("take pills every day at 9 until the end of the week", "take pills", "Every day 09:00 until 2 Jan", "Today 09:00");
        ends("take pills every day at 9 until end of january", "take pills", "Every day 09:00 until 31 Jan", "Today 09:00");
        ends("take pills every day at 9 until end of 2027", "take pills", "Every day 09:00 until 31 Dec 2027", "Today 09:00");
        ends("take pills every day at 9 until march", "take pills", "Every day 09:00 until 28 Feb", "Today 09:00");
        ends("take pills every day at 9 until march 2028", "take pills", "Every day 09:00 until 29 Feb 2028", "Today 09:00");
        ends("pay rent every month on the 1st until march", "pay rent", "Every month on the 1st 09:00 until 31 Mar", "Fri 1 Jan 09:00");
        ends("gym every mon and thu at 6pm until 1 feb", "gym", "Every Mon, Thu 18:00 until 1 Feb", "Today 18:00");
        ends("gym every day at 9 from 1 jan to 1 feb", "gym", "Every day 09:00 until 1 Feb", "Fri 1 Jan 09:00");
        ends("gym every day at 9 starting 1 jan until 5 jan", "gym", "Every day 09:00 until 5 Jan", "Fri 1 Jan 09:00");
        ends("gym until 5 jan every day at 9", "gym", "Every day 09:00 until 5 Jan", "Today 09:00");
        ends("stretch every 2 hours until 6pm", "stretch", "Every 2 hours until 18:00", "in 7200");
        ends("stretch every 2 hours until 6", "stretch", "Every 2 hours until 18:00", "in 7200");
        ends("stretch every 2 hours until friday at 5pm", "stretch", "Every 2 hours until 1 Jan 17:00", "in 7200");
        ends("stretch every 2 hours until friday", "stretch", "Every 2 hours until 1 Jan", "in 7200");
    }

    #[test]
    fn repeating_for_a_while() {
        ends("take pills every day at 9 for 2 weeks", "take pills", "Every day 09:00 until 10 Jan", "Today 09:00");
        ends("take pills every day at 8 for 5 days", "take pills", "Every day 08:00 until 2 Jan", "Tomorrow 08:00");
        ends("take pills every day for a week", "take pills", "Every day 09:00 until 3 Jan", "Today 09:00");
        ends("take pills every day for the next 2 months", "take pills", "Every day 09:00 until 27 Feb", "Today 09:00");
        ends("take pills daily for a month", "take pills", "Every day 09:00 until 27 Jan", "Today 09:00");
        ends("stretch every 30 min for 3 hours", "stretch", "Every 30 minutes until 11:06", "in 1800");
        // What to do, not until when.
        ends("study every day at 5 for 2 hours", "study for 2 hours", "Every day 17:00", "Today 17:00");
        ends("fast every month for 3 days", "fast for 3 days", "Every month on the 28th 09:00", "Today 09:00");
        ends("buy milk for sara every day", "buy milk for sara", "Every day 09:00", "Today 09:00");
        ends("walk to work every day at 9", "walk to work", "Every day 09:00", "Today 09:00");
    }

    #[test]
    fn a_range_of_weekdays_is_no_end() {
        ends("standup every day from sunday to thursday at 10", "standup", "Every Sun–Thu 10:00", "Today 10:00");
        ends("standup every sunday to thursday at 10", "standup", "Every Sun–Thu 10:00", "Today 10:00");
        ends("standup every mon-fri at 10 until 5 jan", "standup", "Every Mon–Fri 10:00 until 5 Jan", "Today 10:00");
    }

    #[test]
    fn ends_that_are_none() {
        let n = now(8, 6);
        check(n, "gym every day at 9 until", "", "Until");
        check(n, "gym every day at 9 until 30 feb", "", "Until");
        check(n, "gym every day at 9 until 5 jan 2026", "", "Ended");
        check(n, "gym every day at 7 until today", "", "Ended");
    }

    #[test]
    fn repeating_by_the_calendar() {
        again("pay rent every month on the 1st at 10", "pay rent", "Every month on the 1st 10:00", "Fri 1 Jan 10:00");
        again("pay rent on the 1st of every month", "pay rent", "Every month on the 1st 09:00", "Fri 1 Jan 09:00");
        again("pay rent every 5th of the month", "pay rent", "Every month on the 5th 09:00", "Tue 5 Jan 09:00");
        again("pay rent monthly on the 31st", "pay rent", "Every month on the 31st 09:00", "Thu 31 Dec 09:00");
        again("pay rent every month", "pay rent", "Every month on the 28th 09:00", "Today 09:00");
        again("backup every 3 months from 5/1/2027", "backup", "Every 3 months on the 5th 09:00", "Tue 5 Jan 09:00");
        again("Sara's birthday every year on 5 jan", "Sara's birthday", "Every year on 5 Jan 09:00", "Tue 5 Jan 09:00");
        again("Sara's birthday every 5 jan at 10", "Sara's birthday", "Every year on 5 Jan 10:00", "Tue 5 Jan 10:00");
        again("Sara's birthday 5 jan yearly", "Sara's birthday", "Every year on 5 Jan 09:00", "Tue 5 Jan 09:00");
        again("tidy every day at 9 from 5 jan", "tidy", "Every day 09:00", "Tue 5 Jan 09:00");
    }

    #[test]
    fn words_that_only_look_like_repeats() {
        let n = now(8, 6);
        check(n, "read the daily report at 9", "read the daily report", "Today 09:00");
        check(n, "call every client at 5", "call every client", "Today 17:00");
        check(n, "wait until sara calls at 5", "wait until sara calls", "Today 17:00");
        check(n, "gym every day at 5 until sara calls", "", "Until");
        check(n, "gym every 10 seconds", "", "NoTime");
        assert!(parse("read the daily report at 9", n, EGYPT).unwrap().repeat.is_none());
    }

    #[test]
    fn nothing_typed_can_crash_it() {
        let bits = ["every", "5", "th", "/", "-", "jan", "2027", "at", "the", "on", "of", ".", "@", "'", "in", "min", "29", "feb", "0", "week", "é", "٥", "99999999", "until", "for", "end", "other", " ", " ", " "];
        let mut seed = 7u64;
        for _ in 0..60_000 {
            let mut s = String::new();
            for _ in 0..8 {
                seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                s.push_str(bits[(seed >> 33) as usize % bits.len()]);
            }
            if let Ok(p) = parse(&s, now(8, 6), EGYPT) {
                assert!(!matches!(p.when, When::At(t) if t <= now(8, 6)), "{s}: in the past");
                if let Some(r) = p.repeat {
                    r.label();
                    let first = match p.when {
                        When::In(s) => now(8, 6) + s,
                        When::At(t) => t,
                    };
                    assert!(r.around(first, first, &|t, _| t).1.is_none_or(|next| next > first), "{s}: no next time");
                    assert!(r.until.is_none_or(|u| u >= first), "{s}: ended already");
                    r.label_until(first);
                }
            }
        }
    }
}
