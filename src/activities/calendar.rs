//! The next meeting: reads a calendar's private iCal link (Google Calendar's "Secret address in
//! iCal format", or any other .ics) into the meetings around now, and picks the one to count down
//! to. The pure part; calendar_worker.rs fetches.
//!
//! Times here are seconds: `utc` since 1970, `wall` the same count on a local clock.

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};

const DAY: i64 = 86_400;
/// A meeting's heads-up stays in front this long.
pub const MEETING_MOMENT_MS: u64 = 8_000;
/// This close to its start a meeting goes ahead of the music, and its card may open.
pub const NEAR_S: i64 = 5 * 60;
pub const OPEN_BEFORE_S: i64 = 60;
/// Not joined, a meeting stays this long after its start.
pub const LATE_S: i64 = 10 * 60;

/// Which service a join link opens, from its host.
const SERVICES: [(&str, &str); 14] = [
    ("meet.google.com", "Google Meet"),
    ("zoom.us", "Zoom"),
    ("zoomgov.com", "Zoom"),
    ("teams.microsoft.com", "Microsoft Teams"),
    ("teams.live.com", "Microsoft Teams"),
    ("teams.microsoft.us", "Microsoft Teams"),
    ("webex.com", "Webex"),
    ("whereby.com", "Whereby"),
    ("meet.jit.si", "Jitsi Meet"),
    ("gotomeeting.com", "GoTo Meeting"),
    ("meet.goto.com", "GoTo Meeting"),
    ("chime.aws", "Amazon Chime"),
    ("bluejeans.com", "BlueJeans"),
    ("app.slack.com", "Slack"),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Join {
    pub url: String,
    /// "Google Meet"
    pub service: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Meeting {
    pub uid: String,
    pub title: String,
    /// Unix seconds.
    pub start: i64,
    pub end: i64,
    /// Where it is, as written ("" for nowhere, or when that is only the join link).
    pub place: String,
    pub join: Option<Join>,
}

impl Meeting {
    /// This meeting on this day: a repeating one has the same uid every time.
    pub fn key(&self) -> (String, i64) {
        (self.uid.clone(), self.start)
    }

    /// The same as a number, for the card's buttons.
    pub fn id(&self) -> u64 {
        let mut h = DefaultHasher::new();
        self.key().hash(&mut h);
        h.finish()
    }
}

/// A calendar as read: its own name and its meetings, soonest first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Calendar {
    pub name: String,
    pub meetings: Vec<Meeting>,
}

/// What a pasted link is asked for as: https (webcal:// is the same address), with a host and
/// nothing a URL can't hold.
pub fn link_url(pasted: &str) -> Option<String> {
    let t = pasted.trim();
    let scheme = ["https://", "webcal://", "webcals://"].into_iter().find(|s| t.get(..s.len()).is_some_and(|h| h.eq_ignore_ascii_case(s)))?;
    let rest = &t[scheme.len()..];
    let ok = rest.contains('.') && rest.contains('/') && rest.chars().all(|c| c.is_ascii_graphic() && !matches!(c, '"' | '<' | '>' | '\\'));
    ok.then(|| format!("https://{rest}"))
}

/// The link opens the calendar's public page, not its private feed: only public events are in it.
pub fn is_public_google(url: &str) -> bool {
    host_of(url).is_some_and(|h| h == "calendar.google.com") && url.contains("/public/")
}

/// The address a Google feed belongs to (in its path): whose answer to an invitation counts.
pub fn owner_of(url: &str) -> Option<String> {
    let id = url.split("/calendar/ical/").nth(1)?.split('/').next()?;
    let id = id.replace("%40", "@");
    id.contains('@').then_some(id)
}

/// A link's host, lower case, without a port. `None` when it has a user part: what stands before
/// an @ only looks like the host.
fn host_of(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://")?;
    let authority = rest.split(['/', '?', '#', '\\']).next()?;
    (!authority.contains('@')).then(|| authority.split(':').next().unwrap_or("").to_ascii_lowercase()).filter(|h| !h.is_empty())
}

fn service_of(url: &str) -> Option<&'static str> {
    let host = host_of(url)?;
    let known = |d: &str| host == d || host.strip_suffix(d).is_some_and(|sub| sub.ends_with('.'));
    let service = SERVICES.iter().find(|(d, _)| known(d))?.1;
    // Slack's host is every workspace's too: only a huddle is a call.
    (service != "Slack" || url.contains("/huddle/")).then_some(service)
}

/// The first link in `text` to a meeting service. A description is often HTML.
fn join_in(text: &str) -> Option<Join> {
    text.match_indices("https://").find_map(|(i, _)| {
        let rest = &text[i..];
        let end = rest.find(|c: char| c.is_whitespace() || c.is_control() || matches!(c, '"' | '\'' | '<' | '>' | '\\' | ')' | ']')).unwrap_or(rest.len());
        let url = rest[..end].trim_end_matches(['.', ',', ';']).replace("&amp;", "&");
        service_of(&url).map(|service| Join { url, service })
    })
}

// ---- the calendar's days ------------------------------------------------------------------------

/// Days since 1970 of a date (Howard Hinnant's days_from_civil).
fn days(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

/// The date `day` days after 1970: year, month, day.
fn civil(day: i64) -> (i64, i64, i64) {
    let z = day + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, doy - (153 * mp + 2) / 5 + 1)
}

fn month_len(y: i64, m: i64) -> i64 {
    let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    days(ny, nm, 1) - days(y, m, 1)
}

/// 0 Monday … 6 Sunday.
fn weekday(day: i64) -> i64 {
    (day + 3).rem_euclid(7)
}

// ---- the file's lines ---------------------------------------------------------------------------

/// One property: `DTSTART;TZID=Africa/Cairo:20261228T100000`.
struct Prop {
    name: String,
    params: Vec<(String, String)>,
    value: String,
}

impl Prop {
    fn param(&self, name: &str) -> Option<&str> {
        self.params.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }
}

/// The file's lines whole again: a long one continues on the next after a space or a tab. Joined
/// as bytes, since the break may be inside a letter.
fn unfold(data: &[u8]) -> Vec<String> {
    let mut lines: Vec<Vec<u8>> = Vec::new();
    for raw in data.split(|b| *b == b'\n') {
        let raw = raw.strip_suffix(b"\r").unwrap_or(raw);
        match (raw.first(), lines.last_mut()) {
            (Some(b' ' | b'\t'), Some(last)) => last.extend_from_slice(&raw[1..]),
            _ => lines.push(raw.to_vec()),
        }
    }
    lines.iter().map(|l| String::from_utf8_lossy(l).into_owned()).collect()
}

fn prop(line: &str) -> Option<Prop> {
    // The value starts at the first colon outside quotes; the parameters split at semicolons there.
    let (mut quoted, mut cuts, mut colon) = (false, Vec::new(), None);
    for (i, c) in line.char_indices() {
        match c {
            '"' => quoted = !quoted,
            ';' if !quoted => cuts.push(i),
            ':' if !quoted => {
                colon = Some(i);
                break;
            }
            _ => {}
        }
    }
    let colon = colon?;
    let name = &line[..cuts.first().copied().unwrap_or(colon)];
    let params = cuts
        .iter()
        .enumerate()
        .filter_map(|(n, at)| line[at + 1..cuts.get(n + 1).copied().unwrap_or(colon)].split_once('='))
        .map(|(k, v)| (k.to_ascii_uppercase(), v.trim_matches('"').to_string()))
        .collect();
    Some(Prop { name: name.to_ascii_uppercase(), params, value: line[colon + 1..].to_string() })
}

/// A text value's escapes undone.
fn unescape(v: &str) -> String {
    let mut out = String::with_capacity(v.len());
    let mut it = v.chars();
    while let Some(c) = it.next() {
        match c {
            '\\' => match it.next() {
                Some('n' | 'N') => out.push('\n'),
                Some(c) => out.push(c),
                None => {}
            },
            c => out.push(c),
        }
    }
    out
}

/// One line of text, without the line breaks and runs of spaces a title can carry.
fn one_line(v: &str) -> String {
    unescape(v).split_whitespace().collect::<Vec<_>>().join(" ")
}

// ---- times and zones ----------------------------------------------------------------------------

/// A date or a time as the file writes it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Stamp {
    /// The clock's own reading.
    wall: i64,
    utc: bool,
    /// Only a date.
    date: bool,
}

fn stamp(v: &str) -> Option<Stamp> {
    let v = v.trim();
    let num = |a: usize, b: usize| v.get(a..b).filter(|s| s.bytes().all(|b| b.is_ascii_digit())).and_then(|s| s.parse::<i64>().ok());
    let (y, m, d) = (num(0, 4)?, num(4, 6)?, num(6, 8)?);
    if !(1..=12).contains(&m) || !(1..=month_len(y, m)).contains(&d) {
        return None;
    }
    let day = days(y, m, d) * DAY;
    if v.len() == 8 {
        return Some(Stamp { wall: day, utc: false, date: true });
    }
    let (h, min, s) = (num(9, 11)?, num(11, 13)?, num(13, 15).unwrap_or(0));
    (h < 24 && min < 60 && s <= 60).then_some(Stamp { wall: day + h * 3600 + min * 60 + s, utc: v.ends_with('Z'), date: false })
}

/// "PT1H30M", "P1D", "P2W" in seconds.
fn duration(v: &str) -> Option<i64> {
    let (mut total, mut n) = (0i64, 0i64);
    for c in v.trim().trim_start_matches('+').strip_prefix('P')?.chars() {
        let unit = match c {
            '0'..='9' => {
                n = (n * 10 + c as i64 - '0' as i64).min(1_000_000);
                continue;
            }
            'T' => 0,
            'W' => 7 * DAY,
            'D' => DAY,
            'H' => 3600,
            'M' => 60,
            'S' => 1,
            _ => return None,
        };
        total += n * unit;
        n = 0;
    }
    Some(total)
}

/// "+0200", "-033000" in seconds.
fn offset(v: &str) -> Option<i64> {
    let v = v.trim();
    let sign = if v.starts_with('-') { -1 } else { 1 };
    let n = v.trim_start_matches(['+', '-']);
    let two = |a: usize| n.get(a..a + 2).and_then(|s| s.parse::<i64>().ok());
    Some(sign * (two(0)? * 3600 + two(2)? * 60 + two(4).unwrap_or(0)))
}

/// Standard or daylight time in a zone: from these onsets on, this far ahead of UTC.
struct Observance {
    start: i64,
    from: i64,
    to: i64,
    rule: Option<Rule>,
    dates: Vec<i64>,
}

impl Observance {
    /// The last time it came in up to `wall`.
    fn onset(&self, wall: i64) -> Option<i64> {
        let ruled = self.rule.as_ref().and_then(|r| {
            // Its UNTIL is in UTC, by the offset it replaces.
            let until = r.until.map(|u| if u.utc { u.wall + self.from } else { u.wall });
            r.occurrences(self.start, until, wall - 800 * DAY, wall).last().copied()
        });
        let given = self.dates.iter().copied().chain([self.start]).filter(|t| *t <= wall).max();
        ruled.max(given)
    }
}

/// What a wall clock is ahead of UTC by.
enum Zone<'a> {
    Fixed(i64),
    Rules(&'a [Observance]),
}

impl Zone<'_> {
    fn offset_at(&self, wall: i64) -> i64 {
        match self {
            Zone::Fixed(o) => *o,
            Zone::Rules(all) => all
                .iter()
                .filter_map(|o| o.onset(wall).map(|at| (at, o.to)))
                .max_by_key(|(at, _)| *at)
                .map(|(_, to)| to)
                .or_else(|| all.iter().min_by_key(|o| o.start).map(|o| o.from))
                .unwrap_or(0),
        }
    }

    fn utc(&self, wall: i64) -> i64 {
        wall - self.offset_at(wall)
    }

    fn wall(&self, utc: i64) -> i64 {
        let guess = utc + self.offset_at(utc);
        utc + self.offset_at(guess)
    }
}

// ---- repeating ----------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
enum Freq {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

/// An RRULE, as far as calendars use it (no hours, week numbers or days of the year).
#[derive(Clone, Debug)]
struct Rule {
    freq: Freq,
    interval: i64,
    count: Option<usize>,
    until: Option<Stamp>,
    /// (which one in the month or year, 0 for each; the weekday)
    by_day: Vec<(i64, i64)>,
    by_month_day: Vec<i64>,
    by_month: Vec<i64>,
    by_set_pos: Vec<i64>,
    week_start: i64,
}

fn weekday_code(s: &str) -> Option<i64> {
    ["MO", "TU", "WE", "TH", "FR", "SA", "SU"].iter().position(|d| *d == s).map(|i| i as i64)
}

impl Rule {
    fn parse(v: &str) -> Option<Rule> {
        let mut r = Rule { freq: Freq::Daily, interval: 1, count: None, until: None, by_day: vec![], by_month_day: vec![], by_month: vec![], by_set_pos: vec![], week_start: 0 };
        let mut freq = None;
        let numbers = |v: &str| v.split(',').map(|n| n.trim().parse::<i64>().ok()).collect::<Option<Vec<_>>>();
        for part in v.split(';').filter(|p| !p.is_empty()) {
            let (k, v) = part.split_once('=')?;
            match k.to_ascii_uppercase().as_str() {
                "FREQ" => {
                    freq = Some(match v {
                        "DAILY" => Freq::Daily,
                        "WEEKLY" => Freq::Weekly,
                        "MONTHLY" => Freq::Monthly,
                        "YEARLY" => Freq::Yearly,
                        _ => return None,
                    })
                }
                "INTERVAL" => r.interval = v.parse::<i64>().ok()?.clamp(1, 10_000),
                "COUNT" => r.count = Some(v.parse().ok()?),
                "UNTIL" => r.until = Some(stamp(v)?),
                "BYDAY" => {
                    r.by_day = v
                        .split(',')
                        .map(|d| {
                            let d = d.trim();
                            let cut = d.len().checked_sub(2)?;
                            let nth = d.get(..cut)?;
                            Some((if nth.is_empty() { 0 } else { nth.trim_start_matches('+').parse().ok()? }, weekday_code(d.get(cut..)?)?))
                        })
                        .collect::<Option<_>>()?
                }
                "BYMONTHDAY" => r.by_month_day = numbers(v)?,
                "BYMONTH" => r.by_month = numbers(v)?,
                "BYSETPOS" => r.by_set_pos = numbers(v)?,
                "WKST" => r.week_start = weekday_code(v)?,
                // Said by some for the start's own time.
                "BYHOUR" | "BYMINUTE" | "BYSECOND" => {}
                k if k.starts_with("X-") => {}
                _ => return None,
            }
        }
        r.freq = freq?;
        Some(r)
    }

    /// The days a span of `len` days from `first` holds by BYDAY and BYMONTHDAY (`first` begins a
    /// month, or a year when neither the month nor its days are given).
    fn span_days(&self, first: i64, len: i64, start_day: i64) -> Vec<i64> {
        let all = first..first + len;
        let in_month = |day: i64| {
            let (y, m, d) = civil(day);
            self.by_month_day.contains(&d) || self.by_month_day.contains(&(d - month_len(y, m) - 1))
        };
        let by_day = |day: i64| {
            self.by_day.iter().any(|(nth, wd)| {
                *wd == weekday(day)
                    && match nth {
                        0 => true,
                        n if *n > 0 => (day - first) / 7 + 1 == *n,
                        n => (first + len - 1 - day) / 7 + 1 == -n,
                    }
            })
        };
        match (self.by_day.is_empty(), self.by_month_day.is_empty()) {
            (true, true) => {
                // The start's own day of the month; a month without it has none.
                let d = civil(start_day).2;
                if d <= len { vec![first + d - 1] } else { vec![] }
            }
            (true, false) => all.filter(|d| in_month(*d)).collect(),
            (false, true) => all.filter(|d| by_day(*d)).collect(),
            (false, false) => all.filter(|d| in_month(*d) && by_day(*d)).collect(),
        }
    }

    /// The days of the `n`th period after the start's.
    fn period(&self, start_day: i64, n: i64) -> Vec<i64> {
        let step = n * self.interval;
        let month_ok = |day: i64| self.by_month.is_empty() || self.by_month.contains(&civil(day).1);
        let (y, m, _) = civil(start_day);
        let mut found = match self.freq {
            Freq::Daily => {
                let day = start_day + step;
                let (y, m, d) = civil(day);
                let ok = (self.by_day.is_empty() || self.by_day.iter().any(|(_, w)| *w == weekday(day)))
                    && (self.by_month_day.is_empty() || self.by_month_day.contains(&d) || self.by_month_day.contains(&(d - month_len(y, m) - 1)));
                if ok { vec![day] } else { vec![] }
            }
            Freq::Weekly => {
                let week = start_day - (weekday(start_day) - self.week_start).rem_euclid(7) + step * 7;
                let on = |day: &i64| if self.by_day.is_empty() { weekday(*day) == weekday(start_day) } else { self.by_day.iter().any(|(_, w)| *w == weekday(*day)) };
                (week..week + 7).filter(on).collect()
            }
            Freq::Monthly => {
                let months = y * 12 + m - 1 + step;
                let (y, m) = (months.div_euclid(12), months.rem_euclid(12) + 1);
                self.span_days(days(y, m, 1), month_len(y, m), start_day)
            }
            Freq::Yearly => {
                let y = y + step;
                if self.by_month.is_empty() && !self.by_day.is_empty() && self.by_month_day.is_empty() {
                    self.span_days(days(y, 1, 1), days(y + 1, 1, 1) - days(y, 1, 1), start_day)
                } else {
                    let months = match (self.by_month.is_empty(), self.by_month_day.is_empty()) {
                        (false, _) => self.by_month.iter().copied().filter(|m| (1..=12).contains(m)).collect(),
                        (true, true) => vec![m],
                        (true, false) => (1..=12).collect(),
                    };
                    months.into_iter().flat_map(|m| self.span_days(days(y, m, 1), month_len(y, m), start_day)).collect()
                }
            }
        };
        found.retain(|d| month_ok(*d));
        found.sort_unstable();
        found.dedup();
        if !self.by_set_pos.is_empty() {
            let len = found.len() as i64;
            let picked: Vec<i64> = self.by_set_pos.iter().filter_map(|p| if *p > 0 { Some(p - 1) } else { Some(len + p) }.filter(|i| (0..len).contains(i))).collect();
            found = found.iter().enumerate().filter(|(i, _)| picked.contains(&(*i as i64))).map(|(_, d)| *d).collect();
        }
        found
    }

    /// The wall times it gives from `from` to `to`, the start's included when the rule holds it.
    fn occurrences(&self, start: i64, until: Option<i64>, from: i64, to: i64) -> Vec<i64> {
        let (start_day, time) = (start.div_euclid(DAY), start.rem_euclid(DAY));
        let end = until.map_or(to, |u| u.min(to));
        // About how many days a period moves: a rule without a COUNT starts near `from`.
        let each = self.interval * match self.freq {
            Freq::Daily => 1,
            Freq::Weekly => 7,
            Freq::Monthly => 31,
            Freq::Yearly => 366,
        };
        let skip = if self.count.is_some() { 0 } else { ((from.div_euclid(DAY) - start_day) / each - 1).max(0) };
        let (mut out, mut left) = (Vec::new(), self.count.unwrap_or(usize::MAX));
        for n in skip.. {
            // The first day a period can hold; the end is behind every later one too.
            let first = match self.freq {
                Freq::Daily => start_day + n * self.interval,
                Freq::Weekly => start_day + n * self.interval * 7 - 6,
                Freq::Monthly => start_day + n * self.interval * 28 - 31,
                Freq::Yearly => start_day + n * self.interval * 365 - 366,
            };
            if first * DAY > end || left == 0 {
                break;
            }
            for wall in self.period(start_day, n).into_iter().map(|d| d * DAY + time).filter(|w| *w >= start) {
                if wall > end || left == 0 {
                    break;
                }
                left -= 1;
                if wall >= from {
                    out.push(wall);
                }
            }
        }
        out
    }
}

// ---- the events ---------------------------------------------------------------------------------

/// A VEVENT as read, before it repeats.
struct Event {
    uid: String,
    start: Stamp,
    tz: Option<String>,
    /// Seconds it takes.
    length: i64,
    rule: Option<Result<Rule, ()>>,
    /// More dates, and dates left out, each with its zone.
    more: Vec<(Stamp, Option<String>)>,
    except: Vec<(Stamp, Option<String>)>,
    /// The day of a repeating meeting this one stands for.
    instead_of: Option<(Stamp, Option<String>)>,
    title: String,
    place: String,
    join: Option<Join>,
    /// Cancelled, declined, or marked as free time.
    skip: bool,
}

fn event(props: &[Prop], owner: Option<&str>, zone: &dyn Fn(Option<&str>, i64) -> i64) -> Option<Event> {
    let get = |name: &str| props.iter().find(|p| p.name == name);
    let text = |name: &str| get(name).map(|p| p.value.as_str()).unwrap_or_default();
    let when = |p: &Prop| stamp(&p.value).map(|s| (s, p.param("TZID").map(str::to_string)));
    let list = |name: &str| -> Vec<(Stamp, Option<String>)> {
        let all = props.iter().filter(|p| p.name == name);
        // A PERIOD ("start/end") counts by its start.
        all.flat_map(|p| p.value.split(',').filter_map(|v| stamp(v.split('/').next()?)).map(|s| (s, p.param("TZID").map(str::to_string)))).collect()
    };
    let utc = |(s, tz): &(Stamp, Option<String>)| if s.utc { s.wall } else { zone(tz.as_deref(), s.wall) };
    let start = when(get("DTSTART")?)?;
    let length = match (get("DTEND").and_then(when), get("DURATION")) {
        (Some(end), _) => utc(&end) - utc(&start),
        (None, Some(d)) => duration(&d.value).unwrap_or(0),
        _ => 0,
    };
    let declined = owner.is_some_and(|me| {
        props.iter().filter(|p| p.name == "ATTENDEE" && p.param("PARTSTAT").is_some_and(|s| s.eq_ignore_ascii_case("DECLINED"))).any(|p| {
            let who = p.value.trim();
            who.get(..7).filter(|m| m.eq_ignore_ascii_case("mailto:")).map_or(who, |_| &who[7..]).eq_ignore_ascii_case(me)
        })
    });
    let (place, about) = (one_line(text("LOCATION")), unescape(text("DESCRIPTION")));
    let join = [text("X-GOOGLE-CONFERENCE"), &place, text("URL"), &about, text("X-MICROSOFT-SKYPETEAMSMEETINGURL")].into_iter().find_map(join_in);
    let title = one_line(text("SUMMARY"));
    Some(Event {
        uid: text("UID").to_string(),
        start: start.0,
        tz: start.1,
        length: length.max(0),
        rule: get("RRULE").map(|p| Rule::parse(&p.value).ok_or(())),
        more: list("RDATE"),
        except: list("EXDATE"),
        instead_of: get("RECURRENCE-ID").and_then(when),
        title: if title.is_empty() { "Busy".into() } else { title },
        place: if place.starts_with("https://") || place.starts_with("http://") { String::new() } else { place },
        join,
        skip: text("STATUS").eq_ignore_ascii_case("CANCELLED") || text("TRANSP").eq_ignore_ascii_case("TRANSPARENT") || declined,
    })
}

fn observance(props: &[Prop]) -> Option<Observance> {
    let get = |name: &str| props.iter().find(|p| p.name == name).map(|p| p.value.as_str());
    Some(Observance {
        start: stamp(get("DTSTART")?)?.wall,
        from: offset(get("TZOFFSETFROM")?)?,
        to: offset(get("TZOFFSETTO")?)?,
        rule: get("RRULE").and_then(Rule::parse),
        dates: props.iter().filter(|p| p.name == "RDATE").flat_map(|p| p.value.split(',').filter_map(stamp)).map(|s| s.wall).collect(),
    })
}

/// Reads a feed into the meetings that touch `from`..`to` (unix seconds). All-day events,
/// cancelled and declined ones and those marked as free aren't meetings. `local_offset_s` is for
/// times without a zone. `None`: not a calendar.
pub fn read_calendar(data: &[u8], owner: Option<&str>, local_offset_s: i64, from: i64, to: i64) -> Option<Calendar> {
    let lines = unfold(data);
    let first = lines.iter().map(|l| l.trim_start_matches('\u{feff}').trim()).find(|l| !l.is_empty())?;
    if !first.eq_ignore_ascii_case("BEGIN:VCALENDAR") {
        return None;
    }
    let mut name = String::new();
    let mut zones: HashMap<String, Vec<Observance>> = HashMap::new();
    let mut raw_events: Vec<Vec<Prop>> = Vec::new();
    // The components open around a line, each with its properties so far.
    let mut open: Vec<(String, Vec<Prop>)> = Vec::new();
    let mut zone_parts: Vec<Observance> = Vec::new();
    for p in lines.iter().filter_map(|l| prop(l.trim_start_matches('\u{feff}'))) {
        match p.name.as_str() {
            "BEGIN" => open.push((p.value.trim().to_ascii_uppercase(), Vec::new())),
            "END" => {
                let Some((kind, props)) = open.pop() else { continue };
                match kind.as_str() {
                    "VEVENT" => raw_events.push(props),
                    "STANDARD" | "DAYLIGHT" => zone_parts.extend(observance(&props)),
                    "VTIMEZONE" => {
                        let parts = std::mem::take(&mut zone_parts);
                        if let Some(id) = props.iter().find(|p| p.name == "TZID").filter(|_| !parts.is_empty()) {
                            zones.insert(id.value.trim().to_string(), parts);
                        }
                    }
                    _ => {}
                }
            }
            "X-WR-CALNAME" if open.len() == 1 => name = one_line(&p.value),
            _ => {
                if let Some((_, props)) = open.last_mut() {
                    props.push(p);
                }
            }
        }
    }
    let zone_of = |tz: Option<&str>| match tz.and_then(|t| zones.get(t)) {
        Some(rules) => Zone::Rules(rules),
        None if tz.is_some_and(|t| matches!(t, "UTC" | "Etc/UTC" | "GMT")) => Zone::Fixed(0),
        None => Zone::Fixed(local_offset_s),
    };
    let events: Vec<Event> = raw_events.iter().filter_map(|p| event(p, owner, &|tz, wall| zone_of(tz).utc(wall))).collect();
    let utc = |s: &Stamp, tz: Option<&str>| if s.utc { s.wall } else { zone_of(tz).utc(s.wall) };

    // Days of a repeating meeting that were moved, renamed or cancelled by themselves.
    let mut replaced: HashMap<&str, Vec<(Stamp, i64)>> = HashMap::new();
    for e in &events {
        if let Some((s, tz)) = &e.instead_of {
            replaced.entry(&e.uid).or_default().push((*s, utc(s, tz.as_deref())));
        }
    }
    let mut meetings = Vec::new();
    for e in events.iter().filter(|e| !e.skip && !e.start.date && e.length < DAY) {
        let zone = if e.start.utc { Zone::Fixed(0) } else { zone_of(e.tz.as_deref()) };
        let mut starts: Vec<i64> = Vec::new();
        match (&e.rule, &e.instead_of) {
            (Some(Ok(rule)), None) => {
                let until = rule.until.map(|u| match u {
                    // A date holds that whole day.
                    Stamp { date: true, wall, .. } => wall + DAY - 1,
                    Stamp { utc: true, wall, .. } => zone.wall(wall),
                    Stamp { wall, .. } => wall,
                });
                // A day more on both sides: the zone is at most that far from UTC.
                starts.extend(rule.occurrences(e.start.wall, until, from - e.length - DAY, to + DAY).into_iter().map(|w| zone.utc(w)));
            }
            _ => starts.push(zone.utc(e.start.wall)),
        }
        if e.instead_of.is_none() {
            starts.extend(e.more.iter().filter(|(s, _)| !s.date).map(|(s, tz)| utc(s, tz.as_deref())));
            let empty = Vec::new();
            let moved = replaced.get(e.uid.as_str()).unwrap_or(&empty);
            starts.retain(|at| {
                // An exception by date alone leaves out that day.
                let hit = |s: &Stamp, s_utc: i64| if s.date { zone.wall(*at).div_euclid(DAY) == s.wall.div_euclid(DAY) } else { s_utc == *at };
                !e.except.iter().any(|(s, tz)| hit(s, utc(s, tz.as_deref()))) && !moved.iter().any(|(s, at)| hit(s, *at))
            });
        }
        meetings.extend(starts.into_iter().filter(|at| *at <= to && at + e.length >= from).map(|at| Meeting {
            uid: e.uid.clone(),
            title: e.title.clone(),
            start: at,
            end: at + e.length,
            place: e.place.clone(),
            join: e.join.clone(),
        }));
    }
    Some(Calendar { name, meetings: merge(meetings) })
}

/// Soonest first, a meeting that is in two calendars once.
pub fn merge(mut meetings: Vec<Meeting>) -> Vec<Meeting> {
    // Of two copies the one with a link first.
    meetings.sort_by(|a, b| (a.start, a.end, &a.title, a.join.is_none()).cmp(&(b.start, b.end, &b.title, b.join.is_none())));
    let mut seen = HashSet::new();
    meetings.retain(|m| m.uid.is_empty() || seen.insert(m.key()));
    meetings
}

// ---- which one shows ----------------------------------------------------------------------------

/// The meeting to count down to: from `lead_s` before its start until [`LATE_S`] after it (or its
/// end), unless it's in `done` (joined or closed). One about to start goes ahead of one that began.
pub fn next<'a>(meetings: &'a [Meeting], now: i64, lead_s: i64, done: &[(String, i64)]) -> Option<&'a Meeting> {
    let on = |m: &&Meeting| m.start - lead_s <= now && now < m.end.min(m.start + LATE_S).max(m.start + 60) && !done.iter().any(|(u, s)| *u == m.uid && *s == m.start);
    let first = meetings.iter().find(on)?;
    // Later ones near their start: the newest of them.
    Some(meetings.iter().filter(on).rfind(|m| m.start - NEAR_S <= now).unwrap_or(first))
}

/// "in 12 min", "in 1 h 5 min", "now", "began 3 min ago".
pub fn when_text(start: i64, now: i64) -> String {
    let left = start - now;
    // The minute that is running counts: "in 1 min" until it starts.
    let min = (left + 59).div_euclid(60);
    match left {
        l if l > 0 && min >= 60 && min % 60 == 0 => format!("in {} h", min / 60),
        l if l > 0 && min >= 60 => format!("in {} h {} min", min / 60, min % 60),
        l if l > 0 => format!("in {min} min"),
        l if l > -60 => "now".into(),
        l => format!("began {} min ago", -l / 60),
    }
}

/// The meetings still to come on the local day of `now`, after `than`.
pub fn later_today<'a>(meetings: &'a [Meeting], than: &Meeting, now: i64, offset_s: i64) -> Vec<&'a Meeting> {
    let day = |t: i64| (t + offset_s).div_euclid(DAY);
    meetings.iter().filter(|m| m.start > now && m.key() != than.key() && m.start >= than.start && day(m.start) == day(now)).collect()
}

/// The meetings that begin on the local day of `now`, past ones too (Now Brief).
pub fn on_day(meetings: &[Meeting], now: i64, offset_s: i64) -> Vec<&Meeting> {
    let day = |t: i64| (t + offset_s).div_euclid(DAY);
    meetings.iter().filter(|m| day(m.start) == day(now)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const CAIRO: i64 = 2 * 3600;

    fn at(s: &str) -> i64 {
        stamp(s).unwrap().wall
    }

    fn feed(body: &str) -> Vec<u8> {
        format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nX-WR-CALNAME:Work\\, mostly\r\n{}END:VCALENDAR\r\n", body.replace('\n', "\r\n")).into_bytes()
    }

    fn read(body: &str, from: &str, to: &str) -> Vec<Meeting> {
        read_calendar(&feed(body), Some("me@example.com"), CAIRO, at(from), at(to)).unwrap().meetings
    }

    fn starts(body: &str, from: &str, to: &str) -> Vec<i64> {
        read(body, from, to).iter().map(|m| m.start).collect()
    }

    fn vevent(lines: &str) -> String {
        format!("BEGIN:VEVENT\nUID:a@google.com\nSUMMARY:Standup\n{lines}\nEND:VEVENT\n")
    }

    const BERLIN: &str = "BEGIN:VTIMEZONE\nTZID:Europe/Berlin\nX-LIC-LOCATION:Europe/Berlin\nBEGIN:DAYLIGHT\nTZOFFSETFROM:+0100\nTZOFFSETTO:+0200\nTZNAME:CEST\nDTSTART:19700329T020000\nRRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=-1SU\nEND:DAYLIGHT\nBEGIN:STANDARD\nTZOFFSETFROM:+0200\nTZOFFSETTO:+0100\nTZNAME:CET\nDTSTART:19701025T030000\nRRULE:FREQ=YEARLY;BYMONTH=10;BYDAY=-1SU\nEND:STANDARD\nEND:VTIMEZONE\n";

    #[test]
    fn reads_a_google_meeting() {
        let body = "BEGIN:VEVENT\nDTSTART:20261228T130000Z\nDTEND:20261228T133000Z\nUID:x1@google.com\nATTENDEE;CUTYPE=INDIVIDUAL;ROLE=REQ-PARTICIPANT;PARTSTAT=ACCEPTED;CN=\"Me: a;b\";\n X-NUM-GUESTS=0:mailto:me@example.com\nX-GOOGLE-CONFERENCE:https://meet.google.com/abc-defg-hij\nLOCATION:Room 4\\, floor 2\nSTATUS:CONFIRMED\nSUMMARY:Design re\n view\nTRANSP:OPAQUE\nBEGIN:VALARM\nACTION:DISPLAY\nDESCRIPTION:https://zoom.us/j/1\nEND:VALARM\nEND:VEVENT\n";
        let c = read_calendar(&feed(body), None, 0, at("20261228T000000Z"), at("20261229T000000Z")).unwrap();
        assert_eq!(c.name, "Work, mostly");
        let join = Join { url: "https://meet.google.com/abc-defg-hij".into(), service: "Google Meet" };
        assert_eq!(c.meetings, vec![Meeting { uid: "x1@google.com".into(), title: "Design review".into(), start: at("20261228T130000Z"), end: at("20261228T133000Z"), place: "Room 4, floor 2".into(), join: Some(join) }]);
        assert_eq!(read_calendar(b"<!DOCTYPE html>", None, 0, 0, 1), None, "a sign-in page isn't a calendar");
    }

    #[test]
    fn a_letter_cut_by_the_line_break_is_whole_again() {
        let mut data = b"BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:1\r\nDTSTART:20261228T100000Z\r\nSUMMARY:\xd8\xa7\xd8".to_vec();
        data.extend_from_slice(b"\r\n \xac\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n");
        assert_eq!(read_calendar(&data, None, 0, 0, i64::MAX / 4).unwrap().meetings[0].title, "اج");
    }

    #[test]
    fn what_isnt_a_meeting_is_left_out() {
        let day = ("20261228T000000Z", "20261229T000000Z");
        let count = |lines: &str| read(&vevent(lines), day.0, day.1).len();
        assert_eq!(count("DTSTART:20261228T100000Z\nDTEND:20261228T110000Z"), 1);
        assert_eq!(count("DTSTART;VALUE=DATE:20261228\nDTEND;VALUE=DATE:20261229"), 0, "all day");
        assert_eq!(count("DTSTART:20261228T100000Z\nSTATUS:CANCELLED"), 0);
        assert_eq!(count("DTSTART:20261228T100000Z\nTRANSP:TRANSPARENT"), 0, "free time");
        assert_eq!(count("DTSTART:20261228T100000Z\nATTENDEE;PARTSTAT=DECLINED:mailto:Me@Example.com"), 0);
        assert_eq!(count("DTSTART:20261228T100000Z\nATTENDEE;PARTSTAT=DECLINED:mailto:omar@example.com"), 1, "someone else can't come");
    }

    #[test]
    fn repeats_on_the_local_clock_across_a_time_change() {
        // 09:00 in Berlin: 08:00 UTC in winter, 07:00 from the last Sunday of March.
        let body = format!("{BERLIN}{}", vevent("DTSTART;TZID=Europe/Berlin:20260105T090000\nDTEND;TZID=Europe/Berlin:20260105T093000\nRRULE:FREQ=WEEKLY;BYDAY=MO"));
        assert_eq!(starts(&body, "20260320T000000Z", "20260401T000000Z"), vec![at("20260323T080000Z"), at("20260330T070000Z")]);
        assert_eq!(starts(&body, "20261020T000000Z", "20261028T000000Z"), vec![at("20261026T080000Z")]);
    }

    #[test]
    fn a_moved_a_cancelled_and_a_left_out_day() {
        let body = vevent("DTSTART:20261221T100000Z\nDTEND:20261221T103000Z\nRRULE:FREQ=DAILY;UNTIL=20261231T100000Z\nEXDATE:20261229T100000Z")
            + &vevent("RECURRENCE-ID:20261228T100000Z\nDTSTART:20261228T140000Z\nDTEND:20261228T143000Z")
            + &vevent("RECURRENCE-ID:20261230T100000Z\nDTSTART:20261230T100000Z\nSTATUS:CANCELLED");
        assert_eq!(starts(&body, "20261227T120000Z", "20270105T000000Z"), vec![at("20261228T140000Z"), at("20261231T100000Z")]);
    }

    #[test]
    fn rules_people_use() {
        let run = |start: &str, rule: &str| -> Vec<String> {
            let r = Rule::parse(rule).unwrap();
            let until = r.until.map(|u| u.wall);
            r.occurrences(at(start), until, i64::MIN / 4, at("20300101T000000"))
                .into_iter()
                .map(|w| {
                    let (y, m, d) = civil(w.div_euclid(DAY));
                    format!("{y}{m:02}{d:02}")
                })
                .collect()
        };
        assert_eq!(run("20260131T090000", "FREQ=MONTHLY;COUNT=3"), ["20260131", "20260331", "20260531"], "a month without a 31st has none");
        assert_eq!(run("20260113T090000", "FREQ=MONTHLY;BYDAY=2TU;COUNT=3"), ["20260113", "20260210", "20260310"]);
        assert_eq!(run("20260130T090000", "FREQ=MONTHLY;BYDAY=-1FR;COUNT=2"), ["20260130", "20260227"]);
        assert_eq!(run("20260130T090000", "FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1;COUNT=2"), ["20260130", "20260227"], "the last working day");
        assert_eq!(run("20260106T090000", "FREQ=WEEKLY;INTERVAL=2;BYDAY=TU,TH;WKST=SU;COUNT=4"), ["20260106", "20260108", "20260120", "20260122"]);
        assert_eq!(run("20240229T090000", "FREQ=YEARLY;COUNT=2"), ["20240229", "20280229"]);
        assert!(Rule::parse("FREQ=HOURLY").is_none() && Rule::parse("BYDAY=MO").is_none() && Rule::parse("FREQ=WEEKLY;BYDAY=é").is_none());
    }

    #[test]
    fn a_rule_it_cant_read_keeps_the_first_time() {
        assert_eq!(starts(&vevent("DTSTART:20261228T100000Z\nRRULE:FREQ=HOURLY"), "20261228T000000Z", "20261229T000000Z").len(), 1);
    }

    #[test]
    fn join_links_come_from_known_services_only() {
        let url = |t: &str| join_in(t).map(|j| (j.url, j.service));
        let html = "Hi,<br><a href=\"https://example.com/x\">agenda</a> <a href=\"https://us02web.zoom.us/j/123?pwd=a&amp;b=1\">Join</a>";
        assert_eq!(url(html), Some(("https://us02web.zoom.us/j/123?pwd=a&b=1".into(), "Zoom")));
        assert_eq!(url("Join: https://teams.microsoft.com/l/meetup-join/19%3a/0?context=%7b.").unwrap().1, "Microsoft Teams");
        for bad in ["https://zoom.us.evil.com/j/1", "https://notzoom.us/j/1", "https://meet.google.com@evil.com/x", "https://evil.com/?u=meet.google.com", "http://zoom.us/j/1", "https://app.slack.com/client/T1"] {
            assert_eq!(url(bad), None, "{bad}");
        }
    }

    #[test]
    fn links_as_pasted() {
        let secret = "https://calendar.google.com/calendar/ical/me%40example.com/private-0a1b/basic.ics";
        assert_eq!(link_url(&format!(" {secret}\n")).as_deref(), Some(secret));
        assert_eq!(link_url("webcal://p1.icloud.com/x").as_deref(), Some("https://p1.icloud.com/x"));
        for bad in ["", "me@example.com", "http://example.com/a.ics", "file:///c:/a.ics", "https://a b.com/x", "é"] {
            assert_eq!(link_url(bad), None, "{bad}");
        }
        assert_eq!(owner_of(secret).as_deref(), Some("me@example.com"));
        assert!(!is_public_google(secret) && is_public_google("https://calendar.google.com/calendar/ical/me%40example.com/public/basic.ics"));
    }

    fn m(uid: &str, start: i64, end: i64) -> Meeting {
        Meeting { uid: uid.into(), title: uid.into(), start, end, place: String::new(), join: None }
    }

    #[test]
    fn counts_down_then_makes_way() {
        let list = [m("a", 10_000, 13_600), m("b", 10_600, 12_400), m("c", 20_000, 20_000)];
        let pick = |now: i64, done: &[(String, i64)]| next(&list, now, 1_800, done).map(|m| m.uid.as_str());
        assert_eq!(pick(8_100, &[]), None, "not yet");
        assert_eq!(pick(8_200, &[]), Some("a"));
        assert_eq!(pick(10_200, &[]), Some("a"), "just begun, the next one 7 min off");
        assert_eq!(pick(10_300, &[]), Some("b"), "the next one is near");
        assert_eq!(pick(9_000, &[("a".into(), 10_000)]), Some("b"), "a was joined early");
        assert_eq!(pick(11_199, &[]), Some("b"));
        assert_eq!(pick(11_200, &[]), None);
        assert_eq!(pick(20_059, &[]), Some("c"), "without a length it still shows as it starts");
    }

    #[test]
    fn says_when() {
        let say = |left: i64| when_text(100_000, 100_000 - left);
        assert_eq!([say(3_900), say(3_600), say(720), say(661), say(1), say(0), say(-59), say(-180)], ["in 1 h 5 min", "in 1 h", "in 12 min", "in 12 min", "in 1 min", "now", "now", "began 3 min ago"]);
    }

    #[test]
    fn the_same_meeting_in_two_calendars_shows_once() {
        let linked = Meeting { join: Some(Join { url: "https://zoom.us/j/1".into(), service: "Zoom" }), ..m("a", 100, 200) };
        assert_eq!(merge(vec![m("b", 300, 400), m("a", 100, 200), linked.clone()]), vec![linked, m("b", 300, 400)]);
    }

    #[test]
    fn today_is_the_local_day() {
        // 23:00 UTC is already tomorrow in Cairo.
        let now = at("20261228T080000Z");
        let list = [m("past", now - 3_600, now), m("next", now + 600, now + 900), m("later", now + 7_200, now + 9_000), m("tomorrow", at("20261228T230000Z"), at("20261228T233000Z"))];
        assert_eq!(on_day(&list, now, CAIRO).len(), 3);
        assert_eq!(later_today(&list, &list[1], now, CAIRO), vec![&list[2]]);
    }
}
