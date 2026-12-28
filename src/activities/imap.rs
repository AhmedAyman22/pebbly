//! The little of IMAP that Gmail's new-mail notices need, over any stream: sign in, open the
//! inbox read-only (EXAMINE: nothing here can change a message, not even mark it read), search,
//! fetch, and wait for news (IDLE). mail_worker.rs brings the connection.

use std::io::{ErrorKind, Read, Write};
use std::time::Instant;

use super::mail::FETCH_BYTES;

/// A line, or a literal, longer than this isn't one of ours.
const MAX_ANSWER: usize = 8 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fail {
    /// Gmail doesn't take this address and password: trying again won't help.
    Denied(String),
    /// The network, or Gmail for now.
    Net(String),
}

impl From<std::io::Error> for Fail {
    fn from(e: std::io::Error) -> Self {
        Fail::Net(e.to_string())
    }
}

/// One answer: its text (each literal left out as "{}") and the literals.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Answer {
    pub text: String,
    pub literals: Vec<Vec<u8>>,
}

/// A message as fetched.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Fetched {
    pub uid: u32,
    pub thread: u64,
    pub at: i64,
    pub raw: Vec<u8>,
}

pub struct Imap<S> {
    stream: S,
    buf: Vec<u8>,
    tag: u32,
    /// A message came since [`Imap::unread`] last asked, whatever was being said then.
    news: bool,
}

impl<S: Read + Write> Imap<S> {
    /// Reads the server's greeting.
    pub fn new(stream: S) -> Result<Self, Fail> {
        let mut i = Imap { stream, buf: Vec::new(), tag: 0, news: false };
        let hello = i.answer()?.text;
        if hello.starts_with("* OK") { Ok(i) } else { Err(Fail::Net(hello)) }
    }

    pub fn login(&mut self, address: &str, password: &str) -> Result<(), Fail> {
        // Callers let only plain characters through (mail::address_ok, app_password).
        self.command(&format!("LOGIN \"{address}\" \"{password}\"")).map(|_| ()).map_err(|e| match e {
            Fail::Net(t) if denied(&t) => Fail::Denied(t),
            e => e,
        })
    }

    /// Opens the inbox read-only: its UIDVALIDITY and the UID the next message gets.
    pub fn examine(&mut self) -> Result<(u32, u32), Fail> {
        let answers = self.command("EXAMINE INBOX")?;
        let find = |key: &str| answers.iter().find_map(|a| number_after(&a.text, key)).map(|n| n as u32);
        find("UIDVALIDITY ").zip(find("UIDNEXT ")).ok_or_else(|| Fail::Net("the inbox gave no UIDs".into()))
    }

    /// The unread messages' UIDs, oldest first; `primary`: only the Primary tab's.
    pub fn unread(&mut self, primary: bool) -> Result<Vec<u32>, Fail> {
        let tab = if primary { " X-GM-RAW \"category:primary\"" } else { "" };
        self.news = false;
        let answers = self.command(&format!("UID SEARCH UNSEEN{tab}"))?;
        let mut uids: Vec<u32> = answers.iter().filter_map(|a| a.text.strip_prefix("* SEARCH")).flat_map(|t| t.split_whitespace().filter_map(|n| n.parse().ok()).collect::<Vec<_>>()).collect();
        uids.sort_unstable();
        Ok(uids)
    }

    /// The messages themselves (their first part, unread as before), or only their senders.
    pub fn fetch(&mut self, uids: &[u32], whole: bool) -> Result<Vec<Fetched>, Fail> {
        if uids.is_empty() {
            return Ok(Vec::new());
        }
        let list = uids.iter().map(u32::to_string).collect::<Vec<_>>().join(",");
        let what = if whole { format!("BODY.PEEK[]<0.{FETCH_BYTES}>") } else { "BODY.PEEK[HEADER.FIELDS (FROM)]".into() };
        let answers = self.command(&format!("UID FETCH {list} (UID X-GM-THRID INTERNALDATE {what})"))?;
        Ok(answers.into_iter().filter_map(fetched).collect())
    }

    pub fn idle(&mut self) -> Result<(), Fail> {
        let tag = self.send("IDLE")?;
        loop {
            let a = self.answer()?;
            if a.text.starts_with('+') {
                return Ok(());
            }
            if a.text.starts_with(&tag) {
                return Err(Fail::Net(a.text));
            }
        }
    }

    /// Waits until the inbox changes, the stream's read times out, or `until`.
    pub fn wait(&mut self, until: Instant) -> Result<(), Fail> {
        while !self.news && Instant::now() < until {
            match self.try_answer() {
                Ok(a) if a.text.starts_with("* BYE") => return Err(Fail::Net(a.text)),
                Ok(a) if a.text.ends_with(" EXPUNGE") || a.text.contains(" FETCH ") => return Ok(()),
                // "* OK Still here"
                Ok(_) => {}
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => return Ok(()),
                Err(e) => return Err(e.into()),
            }
        }
        Ok(())
    }

    /// Ends [`Imap::idle`].
    pub fn done(&mut self) -> Result<(), Fail> {
        self.stream.write_all(b"DONE\r\n")?;
        self.stream.flush()?;
        let tag = format!("p{} ", self.tag);
        self.until(&tag).map(|_| ())
    }

    pub fn logout(&mut self) {
        let _ = self.send("LOGOUT");
    }

    fn send(&mut self, command: &str) -> Result<String, Fail> {
        self.tag += 1;
        let tag = format!("p{} ", self.tag);
        self.stream.write_all(format!("{tag}{command}\r\n").as_bytes())?;
        self.stream.flush()?;
        Ok(tag)
    }

    fn command(&mut self, command: &str) -> Result<Vec<Answer>, Fail> {
        let tag = self.send(command)?;
        self.until(&tag)
    }

    /// The answers up to the command's own; anything but OK is why it failed.
    fn until(&mut self, tag: &str) -> Result<Vec<Answer>, Fail> {
        let mut all = Vec::new();
        loop {
            let a = self.answer()?;
            match a.text.strip_prefix(tag) {
                Some(end) if end.starts_with("OK") => return Ok(all),
                Some(end) => return Err(Fail::Net(end.to_string())),
                None => all.push(a),
            }
        }
    }

    fn answer(&mut self) -> Result<Answer, Fail> {
        Ok(self.try_answer()?)
    }

    /// The next answer, whole. When a read times out halfway, what came stays for the next call.
    fn try_answer(&mut self) -> std::io::Result<Answer> {
        loop {
            if let Some((a, used)) = parse(&self.buf) {
                self.buf.drain(..used);
                self.news |= a.text.ends_with(" EXISTS");
                return Ok(a);
            }
            if self.buf.len() > MAX_ANSWER {
                return Err(std::io::Error::other("an answer too long"));
            }
            let mut chunk = [0u8; 16 * 1024];
            match self.stream.read(&mut chunk)? {
                0 => return Err(ErrorKind::UnexpectedEof.into()),
                n => self.buf.extend_from_slice(&chunk[..n]),
            }
        }
    }
}

/// An answer at `b`'s start and its length; `None` until all of it is there.
fn parse(b: &[u8]) -> Option<(Answer, usize)> {
    let mut a = Answer::default();
    let mut at = 0;
    loop {
        let end = at + b[at..].iter().position(|c| *c == b'\n')?;
        let line = b[at..end].strip_suffix(b"\r").unwrap_or(&b[at..end]);
        at = end + 1;
        // "{123}" at a line's end: that many bytes follow, then the answer goes on.
        let size = line.strip_suffix(b"}").and_then(|l| Some((l, l.iter().rposition(|c| *c == b'{')?))).and_then(|(l, i)| Some((i, std::str::from_utf8(&l[i + 1..]).ok()?.parse::<usize>().ok()?)));
        let Some((i, n)) = size else {
            a.text.push_str(&String::from_utf8_lossy(line));
            return Some((a, at));
        };
        a.text.push_str(&String::from_utf8_lossy(&line[..i]));
        a.text.push_str("{}");
        a.literals.push(b.get(at..at.checked_add(n)?)?.to_vec());
        at += n;
    }
}

fn number_after(text: &str, key: &str) -> Option<u64> {
    let rest = &text[text.find(key)? + key.len()..];
    rest[..rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len())].parse().ok()
}

fn fetched(a: Answer) -> Option<Fetched> {
    let raw = a.literals.into_iter().next()?;
    let date = a.text.split_once("INTERNALDATE \"").and_then(|(_, r)| r.split_once('"')).and_then(|(d, _)| internal_date(d));
    Some(Fetched { uid: number_after(&a.text, "UID ")? as u32, thread: number_after(&a.text, "X-GM-THRID ").unwrap_or(0), at: date.unwrap_or(0), raw })
}

/// "28-Dec-2026 08:04:44 +0200" (the day may be " 8") as unix seconds.
fn internal_date(s: &str) -> Option<i64> {
    let mut f = s.trim().split([' ', '-', ':']);
    let mut next = || f.next();
    let day: i64 = next()?.parse().ok()?;
    let name = next()?;
    let month = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"].iter().position(|m| *m == name)? as i64 + 1;
    let mut number = || next()?.parse::<i64>().ok();
    let (year, h, m, sec) = (number()?, number()?, number()?, number()?);
    let zone = s.trim().rsplit(' ').next()?;
    let z: i64 = zone.get(1..)?.parse().ok()?;
    let offset = (z / 100 * 60 + z % 100) * 60 * if zone.starts_with('-') { -1 } else { 1 };
    // Days since 1970 (Howard Hinnant's days_from_civil).
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468;
    Some(days * 86_400 + h * 3600 + m * 60 + sec - offset)
}

/// Whether Gmail's "no" to a sign-in is about the address or the password.
fn denied(text: &str) -> bool {
    ["AUTHENTICATIONFAILED", "Invalid credentials", "pplication-specific password", "WEBALERT"].iter().any(|k| text.contains(k))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// Gives its pieces one read at a time (`None`: a read that times out); keeps what is written.
    struct Script(Vec<Option<Vec<u8>>>, Vec<u8>);

    impl Read for Script {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if self.0.is_empty() {
                return Ok(0);
            }
            let Some(piece) = self.0.remove(0) else { return Err(ErrorKind::TimedOut.into()) };
            buf[..piece.len()].copy_from_slice(&piece);
            Ok(piece.len())
        }
    }

    impl Write for Script {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.1.extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    fn after_hello(pieces: &[Option<&str>]) -> Imap<Script> {
        let mut all = vec![Some(b"* OK Gimap ready\r\n".to_vec())];
        all.extend(pieces.iter().map(|p| p.map(|p| p.as_bytes().to_vec())));
        Imap::new(Script(all, Vec::new())).unwrap()
    }

    fn sent(i: &Imap<Script>) -> String {
        String::from_utf8(i.stream.1.clone()).unwrap()
    }

    #[test]
    fn a_wrong_password_is_told_from_a_busy_server() {
        let mut i = after_hello(&[Some("p1 NO [AUTHENTICATIONFAILED] Invalid credentials (Failure)\r\n")]);
        assert!(matches!(i.login("a@gmail.com", "x"), Err(Fail::Denied(_))));
        assert_eq!(sent(&i), "p1 LOGIN \"a@gmail.com\" \"x\"\r\n");
        let mut i = after_hello(&[Some("p1 NO [ALERT] Too many simultaneous connections. (Failure)\r\n")]);
        assert!(matches!(i.login("a@gmail.com", "x"), Err(Fail::Net(_))));
        assert!(matches!(i.examine(), Err(Fail::Net(_))), "closed");
    }

    #[test]
    fn the_inbox_opens_read_only() {
        let mut i = after_hello(&[Some("* 3 EXISTS\r\n* OK [UIDVALIDITY 1] UIDs valid.\r\n* OK [UIDNE"), Some("XT 4392] Predicted next UID.\r\np1 OK [READ-ONLY] INBOX selected. (Success)\r\n")]);
        assert_eq!(i.examine(), Ok((1, 4392)));
        assert_eq!(sent(&i), "p1 EXAMINE INBOX\r\n");
    }

    #[test]
    fn unread_mail_by_tab() {
        let mut i = after_hello(&[Some("* SEARCH 9 4\r\np1 OK\r\n* SEARCH\r\np2 OK\r\n")]);
        assert_eq!(i.unread(false), Ok(vec![4, 9]));
        assert_eq!(i.unread(true), Ok(vec![]));
        assert_eq!(sent(&i), "p1 UID SEARCH UNSEEN\r\np2 UID SEARCH UNSEEN X-GM-RAW \"category:primary\"\r\n");
    }

    #[test]
    fn a_message_comes_as_a_literal() {
        // The message itself says "UID 1" and ends a line in "{5}": neither is the server's word.
        let body = "Subject: UID 1\r\n\r\nx {5}\r\np1 OK\r\n";
        let text = format!("* 2 FETCH (X-GM-THRID 1278455344230334865 UID 77 INTERNALDATE \"28-Dec-2026 10:04:44 +0200\" BODY[]<0> {{{}}}\r\n{body})\r\n* 3 FETCH (FLAGS (\\Seen))\r\np1 OK Success\r\n", body.len());
        let (a, b) = text.split_at(130);
        let mut i = after_hello(&[Some(a), Some(b)]);
        assert_eq!(i.fetch(&[77], true), Ok(vec![Fetched { uid: 77, thread: 1278455344230334865, at: 1_798_445_084, raw: body.into() }]));
        assert!(sent(&i).contains("BODY.PEEK[]"), "stays unread");
        assert_eq!(i.fetch(&[], true), Ok(vec![]), "nothing asked");
    }

    #[test]
    fn idle_ends_with_news_or_quiet() {
        let mut i = after_hello(&[Some("+ idling\r\n* OK Still here\r\n"), None, Some("p1 OK IDLE terminated\r\n+ idling\r\n* 4 EXI"), None, Some("STS\r\n"), Some("p2 OK\r\n")]);
        let later = Instant::now() + Duration::from_secs(60);
        i.idle().unwrap();
        assert_eq!(i.wait(later), Ok(()), "quiet");
        i.done().unwrap();
        i.idle().unwrap();
        assert_eq!(i.wait(later), Ok(()), "half an answer, then quiet");
        i.done().unwrap();
        assert_eq!(sent(&i), "p1 IDLE\r\nDONE\r\np2 IDLE\r\nDONE\r\n");
        i.news = false;
        i.stream.0 = vec![Some(b"+ idling\r\n* BYE Session expired\r\n".to_vec())];
        i.idle().unwrap();
        assert!(i.wait(later).is_err());
    }

    #[test]
    fn mail_that_comes_before_the_wait_ends_it() {
        let mut i = after_hello(&[Some("* SEARCH 4\r\n* 5 EXISTS\r\np1 OK\r\n+ idling\r\n")]);
        i.unread(false).unwrap();
        i.idle().unwrap();
        assert_eq!(i.wait(Instant::now() + Duration::from_secs(60)), Ok(()), "the script has no more: a read would fail");
    }

    #[test]
    fn dates_in_their_zones() {
        assert_eq!(internal_date("01-Jan-1970 00:00:00 +0000"), Some(0));
        assert_eq!(internal_date(" 1-Mar-2024 00:00:00 +0000"), Some(1_709_251_200));
        assert_eq!(internal_date("29-Feb-2024 23:30:00 -0030"), Some(1_709_251_200));
        assert_eq!(internal_date("nonsense"), None);
    }
}
