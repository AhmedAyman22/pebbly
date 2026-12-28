//! Fetches the calendars added in the settings every 10 minutes, on its own thread, and keeps the
//! meetings from half a day ago to two days ahead. A calendar's link opens it to whoever has it,
//! so it is kept encrypted for this Windows account and never written to the log.

use std::io::Read;
use std::path::PathBuf;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::calendar::{link_url, merge, owner_of, read_calendar, Calendar, Meeting};
use super::spotify::{protect, unprotect};
use crate::platform::http::get_bytes;
use crate::platform::log::log;
use crate::settings::{CalendarLink, Settings};

const EVERY: Duration = Duration::from_secs(10 * 60);
/// A feed holds the calendar's whole history: a big one is asked for less often.
const EVERY_BIG: Duration = Duration::from_secs(30 * 60);
const BIG: usize = 2 << 20;
/// Unpacked, a feed larger than this isn't read.
const MOST: u64 = 64 << 20;
const BACK_S: i64 = 12 * 3600;
const AHEAD_S: i64 = 48 * 3600;

/// The meetings around now (`None`: off, no calendar, or none has answered yet).
pub type CalendarMailbox = Arc<Mutex<Option<Vec<Meeting>>>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FeedError {
    /// No answer; the next try may get one.
    Offline,
    /// Google answers that there is no such link (reset, or mistyped).
    Refused,
    /// Something answered, but it isn't a calendar.
    NotCalendar,
}

fn unix_now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

fn unzip(body: Vec<u8>) -> Option<Vec<u8>> {
    if !body.starts_with(&[0x1f, 0x8b]) {
        return Some(body);
    }
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(&body[..]).take(MOST + 1).read_to_end(&mut out).ok()?;
    (out.len() as u64 <= MOST).then_some(out)
}

/// Asks `url` for its calendar: the meetings around now, and how many bytes the feed holds.
pub fn fetch(url: &str) -> Result<(Calendar, usize), FeedError> {
    let (status, body) = get_bytes(url, &[("Accept-Encoding", "gzip")]).map_err(|_| FeedError::Offline)?;
    match status {
        200 => {}
        400..=499 if status != 408 && status != 429 => return Err(FeedError::Refused),
        _ => return Err(FeedError::Offline),
    }
    let body = unzip(body).ok_or(FeedError::NotCalendar)?;
    let now = unix_now();
    let read = read_calendar(&body, owner_of(url).as_deref(), crate::app::tz_offset_s(), now - BACK_S, now + AHEAD_S);
    read.map(|c| (c, body.len())).ok_or(FeedError::NotCalendar)
}

fn hex(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    let digit = |b: u8| (b as char).to_digit(16);
    s.len().is_multiple_of(2).then_some(())?;
    s.as_bytes().chunks(2).map(|p| Some((digit(p[0])? * 16 + digit(p[1])?) as u8)).collect()
}

/// A link as the settings keep it: encrypted for this Windows account.
pub fn seal(url: &str) -> Option<String> {
    protect(url.as_bytes()).map(|b| hex(&b))
}

pub fn unseal(link: &CalendarLink) -> Option<String> {
    link_url(&String::from_utf8(unprotect(&unhex(&link.link)?)?).ok()?)
}

fn state_path() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join(crate::DIR).join("calendar.json")
}

/// The calendars (their `link`s) that no longer open, for the settings window.
pub fn read_refused() -> Vec<String> {
    std::fs::read_to_string(state_path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn write_refused(refused: &[String]) {
    let path = state_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Err(e) = serde_json::to_string(refused).map_err(std::io::Error::other).and_then(|t| std::fs::write(&path, t)) {
        log(&format!("calendar: {e}"));
    }
}

/// The calendars to ask for: none while the feature is off.
pub fn links_of(s: &Settings) -> Vec<CalendarLink> {
    if s.calendar_on { s.calendars.clone() } else { Vec::new() }
}

pub struct CalendarWorker {
    tx: Sender<Vec<CalendarLink>>,
}

/// A calendar and its last answer.
struct Feed {
    link: CalendarLink,
    url: Option<String>,
    last: Option<Vec<Meeting>>,
    refused: bool,
}

impl Feed {
    fn new(link: CalendarLink) -> Self {
        let url = unseal(&link);
        // From another account or PC: Windows can't open it here.
        let refused = url.is_none();
        Feed { link, url, last: None, refused }
    }

    /// Asks again: how big the feed is, or `None` when nothing answered.
    fn ask(&mut self) -> Option<usize> {
        let Some(url) = &self.url else { return Some(0) };
        match fetch(url) {
            Ok((c, size)) => {
                (self.last, self.refused) = (Some(c.meetings), false);
                Some(size)
            }
            // What it said last still holds.
            Err(FeedError::Offline) => None,
            Err(e) => {
                if !self.refused {
                    log(&format!("calendar: a link no longer opens: {e:?}"));
                }
                (self.last, self.refused) = (None, true);
                Some(0)
            }
        }
    }
}

impl CalendarWorker {
    /// `post` runs on the worker thread each time the meetings are other ones.
    pub fn start(links: Vec<CalendarLink>, mailbox: CalendarMailbox, post: impl Fn() + Send + 'static) -> Self {
        let (tx, rx) = channel::<Vec<CalendarLink>>();
        std::thread::Builder::new()
            .name("calendar".into())
            .spawn(move || {
                let mut feeds: Vec<Feed> = links.into_iter().map(Feed::new).collect();
                let mut said: Option<Vec<Meeting>> = None;
                let mut refused = read_refused();
                let mut fails = 0usize;
                loop {
                    let sizes: Vec<Option<usize>> = feeds.iter_mut().map(Feed::ask).collect();
                    let all = feeds.iter().filter_map(|f| f.last.clone()).reduce(|mut a, b| {
                        a.extend(b);
                        a
                    });
                    let all = all.map(merge);
                    if all != said {
                        if let Ok(mut slot) = mailbox.lock() {
                            *slot = all.clone();
                        }
                        said = all;
                        post();
                    }
                    let now_refused: Vec<String> = feeds.iter().filter(|f| f.refused).map(|f| f.link.link.clone()).collect();
                    if now_refused != refused {
                        write_refused(&now_refused);
                        refused = now_refused;
                    }
                    // After a wake the network is often not there yet: again soon, then less often.
                    fails = if sizes.contains(&None) { fails + 1 } else { 0 };
                    let wait = match fails {
                        0 if sizes.iter().flatten().any(|s| *s > BIG) => EVERY_BIG,
                        0 => EVERY,
                        n => Duration::from_secs([15, 60, 300, 600][(n - 1).min(3)]),
                    };
                    let next = if feeds.is_empty() { rx.recv().map_err(|_| RecvTimeoutError::Disconnected) } else { rx.recv_timeout(wait) };
                    match next {
                        // The last of several quick changes; a calendar kept keeps its answer.
                        Ok(links) => {
                            let links = rx.try_iter().last().unwrap_or(links);
                            let mut old = std::mem::take(&mut feeds);
                            feeds = links.into_iter().map(|l| old.iter().position(|f| f.link.link == l.link).map(|i| old.swap_remove(i)).unwrap_or_else(|| Feed::new(l))).collect();
                        }
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => return,
                    }
                }
            })
            .expect("spawn calendar thread");
        CalendarWorker { tx }
    }

    /// The settings changed, or the PC woke: asks for these now.
    pub fn set_links(&self, links: Vec<CalendarLink>) {
        let _ = self.tx.send(links);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_is_kept_encrypted() {
        let url = "https://calendar.google.com/calendar/ical/me%40example.com/private-0a1b/basic.ics";
        let link = CalendarLink { name: "Work".into(), link: seal(url).expect("DPAPI") };
        assert!(!link.link.contains(&hex(b"private-0a1b")), "not readable in the settings file");
        assert_eq!(unseal(&link).as_deref(), Some(url));
        assert_eq!(unseal(&CalendarLink { name: String::new(), link: "zz".into() }), None);
        assert_eq!(unseal(&CalendarLink { name: String::new(), link: "éa".into() }), None);
    }

    #[test]
    fn off_asks_for_nothing() {
        let s = Settings { calendars: vec![CalendarLink { name: "Work".into(), link: "00".into() }], ..Settings::default() };
        assert!(links_of(&s).is_empty(), "off until turned on");
        assert_eq!(links_of(&Settings { calendar_on: true, ..s }).len(), 1);
    }

    #[test]
    fn a_zipped_feed_opens() {
        use std::io::Write;
        let mut z = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        z.write_all(b"BEGIN:VCALENDAR").unwrap();
        assert_eq!(unzip(z.finish().unwrap()).as_deref(), Some(&b"BEGIN:VCALENDAR"[..]));
        assert_eq!(unzip(b"BEGIN".to_vec()).as_deref(), Some(&b"BEGIN"[..]));
        assert_eq!(unzip(vec![0x1f, 0x8b, 0]), None);
    }
}
