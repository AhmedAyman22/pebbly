//! Watches a Gmail inbox on its own thread: one connection to imap.gmail.com that waits for news
//! (IDLE), with an app password kept encrypted for the Windows account. Read-only.

use std::net::{Shutdown, TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use schannel::schannel_cred::{Direction, SchannelCred};
use schannel::tls_stream::{Builder, TlsStream};

use super::imap::{Fail, Imap};
use super::mail::{parse, Inbox, Mail};
use super::spotify::{protect, unprotect};
use crate::platform::log::log;
use crate::settings::Settings;

const HOST: &str = "imap.gmail.com";
const PORT: u16 = 993;
/// Connecting, and each answer to a command.
const ANSWER_WAIT: Duration = Duration::from_secs(30);
/// IDLE is asked again this often: Gmail, and routers on the way, drop a line silent for longer.
const IDLE_FOR: Duration = Duration::from_secs(9 * 60);
/// Gmail sorts a message into its tab a moment after it came.
const TAB_LAG: Duration = Duration::from_secs(5);
/// After a long sleep: only the newest this many are shown (the count says the rest).
const MOST_NEW: usize = 10;
/// Names said of the unread mail.
const SENDERS: usize = 3;

/// What to watch.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Watch {
    pub on: bool,
    pub address: String,
    /// Only the inbox's Primary tab.
    pub primary: bool,
}

impl Watch {
    pub fn of(s: &Settings) -> Watch {
        Watch { on: s.enabled && s.mail_on && !s.mail_address.is_empty(), address: s.mail_address.clone(), primary: s.mail_primary }
    }
}

/// How the connection stands (the settings page's line).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Link {
    #[default]
    Off,
    Connected,
    /// No network, or Gmail doesn't answer: tried again by itself.
    Offline,
    /// Gmail refuses the password (revoked, or the account's password changed).
    Denied,
}

/// What the worker has for the app, which takes `new` and `read` out of it.
#[derive(Clone, Debug, Default)]
pub struct MailBox {
    /// Came since the last look, oldest first.
    pub new: Vec<Mail>,
    /// The unread messages, while signed in and fetched once (`None`: not known).
    pub inbox: Option<Inbox>,
    /// The UIDs unread now: a message shown before and not among them was read elsewhere.
    pub unread: Vec<u32>,
    pub link: Link,
    /// Another account, or off: what was shown before goes.
    pub reset: bool,
}

pub type MailMailbox = Arc<Mutex<MailBox>>;

// ---- the login, and the state on disk --------------------------------------------------------

fn file(name: &str) -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join(crate::DIR).join(name)
}

/// Keeps the login, encrypted for this Windows account.
pub fn save_login(address: &str, password: &str) -> Result<(), String> {
    let plain = serde_json::to_vec(&(address, password)).map_err(|e| e.to_string())?;
    let sealed = protect(&plain).ok_or("Windows could not encrypt it")?;
    let path = file("mail.bin");
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    std::fs::write(path, sealed).map_err(|e| e.to_string())
}

pub fn forget_login() {
    let _ = std::fs::remove_file(file("mail.bin"));
}

/// The password kept for `address`.
fn load_login(address: &str) -> Option<String> {
    let plain = unprotect(&std::fs::read(file("mail.bin")).ok()?)?;
    let (kept, password): (String, String) = serde_json::from_slice(&plain).ok()?;
    (kept == address).then_some(password)
}

fn login_changed() -> Option<SystemTime> {
    std::fs::metadata(file("mail.bin")).and_then(|m| m.modified()).ok()
}

/// How Pebbly's connection stood last (for the settings window, another process).
pub fn read_link() -> Link {
    std::fs::read_to_string(file("mail-state.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn write_link(link: Link) {
    let path = file("mail-state.json");
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = serde_json::to_string(&link).map(|t| std::fs::write(path, t));
}

// ---- the connection ----------------------------------------------------------------------------

/// The socket under the worker's connection: shut from outside, it wakes the worker at once.
type Socket = Arc<Mutex<Option<TcpStream>>>;

/// Signs in; the certificate is checked by Windows against `HOST`.
fn connect(address: &str, password: &str, socket: &Socket) -> Result<Imap<TlsStream<TcpStream>>, Fail> {
    let mut last = Fail::Net(format!("{HOST} has no address"));
    let tcp = (HOST, PORT).to_socket_addrs()?.find_map(|a| TcpStream::connect_timeout(&a, ANSWER_WAIT).map_err(|e| last = e.into()).ok());
    let Some(tcp) = tcp else { return Err(last) };
    tcp.set_read_timeout(Some(ANSWER_WAIT))?;
    tcp.set_write_timeout(Some(ANSWER_WAIT))?;
    if let Ok(mut s) = socket.lock() {
        *s = Some(tcp.try_clone()?);
    }
    let cred = SchannelCred::builder().acquire(Direction::Outbound)?;
    let tls = Builder::new().domain(HOST).connect(cred, tcp).map_err(|e| Fail::Net(format!("TLS: {e}")))?;
    let mut imap = Imap::new(tls)?;
    imap.login(address, password)?;
    Ok(imap)
}

/// Tries a login (blocking: the settings window calls it off its UI thread).
pub fn check(address: &str, password: &str) -> Result<(), Fail> {
    let mut imap = connect(address, password, &Socket::default())?;
    imap.examine()?;
    imap.logout();
    Ok(())
}

// ---- the worker -----------------------------------------------------------------------------------

pub struct MailWorker {
    tx: Sender<Watch>,
    socket: Socket,
}

/// Where the last look ended: the inbox's UIDVALIDITY and the first UID not seen yet.
type Seen = Option<(u32, u32)>;

struct Run {
    rx: Receiver<Watch>,
    socket: Socket,
    mailbox: MailMailbox,
    post: Box<dyn Fn() + Send>,
    link: Link,
    /// Told while connected.
    pending: Option<Watch>,
}

impl MailWorker {
    /// `post` runs on the worker thread whenever the mailbox has something new.
    pub fn start(watch: Watch, mailbox: MailMailbox, post: impl Fn() + Send + 'static) -> Self {
        let (tx, rx) = channel::<Watch>();
        let socket = Socket::default();
        let run = Run { rx, socket: socket.clone(), mailbox, post: Box::new(post), link: read_link(), pending: None };
        std::thread::Builder::new().name("mail".into()).spawn(move || run.watch(watch)).expect("spawn mail thread");
        MailWorker { tx, socket }
    }

    /// Another account or tab, on or off; the same one again connects afresh (after a sleep the
    /// old connection is dead without knowing it).
    pub fn set(&self, watch: Watch) {
        let _ = self.tx.send(watch);
        if let Some(s) = self.socket.lock().ok().and_then(|mut s| s.take()) {
            let _ = s.shutdown(Shutdown::Both);
        }
    }
}

impl Run {
    fn watch(mut self, mut watch: Watch) {
        let mut seen: Seen = None;
        let mut fails = 0usize;
        loop {
            let login = login_changed();
            let password = if watch.on { load_login(&watch.address) } else { None };
            // How long until the next try; `None`: only when told.
            let (wait, denied) = match password {
                None => {
                    self.say(if watch.on { Link::Denied } else { Link::Off });
                    (None, watch.on)
                }
                Some(password) => match self.session(&watch, &password, &mut seen, &mut fails).err().unwrap_or_else(|| Fail::Net("asked again".into())) {
                    Fail::Denied(e) => {
                        log(&format!("mail: Gmail refuses the login: {e}"));
                        self.say(Link::Denied);
                        (None, true)
                    }
                    Fail::Net(e) => {
                        fails += 1;
                        // A line dropped now and then is ordinary: only said when it stays down.
                        if fails > 1 {
                            log(&format!("mail: {e}"));
                            self.say(Link::Offline);
                        }
                        (Some(Duration::from_secs([2, 10, 30, 60, 120, 300][(fails - 1).min(5)])), false)
                    }
                },
            };
            let next = match wait {
                _ if self.pending.is_some() => self.pending.take().ok_or(RecvTimeoutError::Timeout),
                Some(w) => self.rx.recv_timeout(w),
                // The settings window may keep a new password for the same address.
                None if denied => loop {
                    match self.rx.recv_timeout(Duration::from_secs(3)) {
                        Err(RecvTimeoutError::Timeout) if login_changed() == login => {}
                        other => break other,
                    }
                },
                None => self.rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            match next {
                Ok(mut to) => {
                    while let Ok(later) = self.rx.try_recv() {
                        to = later;
                    }
                    if (to.on, &to.address) != (watch.on, &watch.address) {
                        seen = None;
                        if let Ok(mut m) = self.mailbox.lock() {
                            *m = MailBox { reset: true, link: m.link, ..MailBox::default() };
                        }
                        (self.post)();
                    }
                    watch = to;
                    fails = 0;
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    /// Notes how the connection stands; a refused one's counts are no longer known.
    fn say(&mut self, link: Link) {
        if self.link != link {
            write_link(link);
            self.link = link;
        }
        let Ok(mut m) = self.mailbox.lock() else { return };
        if m.link == link {
            return;
        }
        m.link = link;
        if matches!(link, Link::Off | Link::Denied) {
            m.inbox = None;
        }
        drop(m);
        (self.post)();
    }

    /// Signs in and watches until something fails, or [`MailWorker::set`] says something else.
    fn session(&mut self, watch: &Watch, password: &str, seen: &mut Seen, fails: &mut usize) -> Result<(), Fail> {
        let mut imap = connect(&watch.address, password, &self.socket)?;
        let (validity, next) = imap.examine()?;
        // The first look only marks the place: what came before Pebbly started isn't news.
        if seen.is_none_or(|(v, _)| v != validity) {
            *seen = Some((validity, next));
        }
        *fails = 0;
        self.say(Link::Connected);
        let mut told: Vec<u32> = Vec::new();
        let mut first = true;
        loop {
            let mut unread = imap.unread(watch.primary)?;
            let from = seen.map_or(next, |(_, n)| n);
            if watch.primary && !first && unread == told {
                std::thread::sleep(TAB_LAG);
                unread = imap.unread(true)?;
            }
            if first || unread != told {
                let new: Vec<u32> = unread.iter().copied().filter(|u| *u >= from).collect();
                let newest = &new[new.len().saturating_sub(MOST_NEW)..];
                let mut mails: Vec<Mail> = imap.fetch(newest, true)?.into_iter().map(|f| Mail { uid: f.uid, thread: f.thread, at: f.at, ..parse(&f.raw) }).collect();
                mails.sort_by_key(|m| m.uid);
                let senders = self.senders(&mut imap, &unread)?;
                if let Some(last) = new.last() {
                    log(&format!("mail: {} new", new.len()));
                    *seen = Some((validity, last + 1));
                }
                if let Ok(mut m) = self.mailbox.lock() {
                    m.new.extend(mails);
                    m.inbox = Some(Inbox { unread: unread.len(), senders });
                    m.unread = unread.clone();
                }
                (self.post)();
                told = unread;
                first = false;
            }
            // Told while this connected: the socket wasn't there to be shut then.
            self.pending = self.rx.try_recv().ok();
            if self.pending.is_some() {
                return Ok(());
            }
            imap.idle()?;
            self.read_wait(IDLE_FOR);
            let waited = imap.wait(Instant::now() + IDLE_FOR);
            self.read_wait(ANSWER_WAIT);
            waited?;
            imap.done()?;
        }
    }

    /// The newest unread messages' senders, each once.
    fn senders(&self, imap: &mut Imap<TlsStream<TcpStream>>, unread: &[u32]) -> Result<Vec<String>, Fail> {
        let mut heads = imap.fetch(&unread[unread.len().saturating_sub(SENDERS * 2)..], false)?;
        heads.sort_by_key(|f| std::cmp::Reverse(f.uid));
        let mut names: Vec<String> = Vec::new();
        for name in heads.iter().map(|f| parse(&f.raw).from) {
            if !name.is_empty() && !names.contains(&name) && names.len() < SENDERS {
                names.push(name);
            }
        }
        Ok(names)
    }

    fn read_wait(&self, wait: Duration) {
        if let Some(s) = self.socket.lock().ok().as_ref().and_then(|s| s.as_ref()) {
            let _ = s.set_read_timeout(Some(wait));
        }
    }
}
