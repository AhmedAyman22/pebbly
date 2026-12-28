//! Finds the place Sakinah's prayer times are for, on its own thread: the city picked in its
//! settings or where the PC is (Windows' location service every 3 hours, and after a wake). Apart
//! from the weather's, so the weather can be off. The times themselves need no network.

use std::path::PathBuf;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::sakinah::{Ledger, Rounds};
use super::weather::{LocateState, Located};
use super::weather_worker::{locate, Place, LOCATE_EVERY};
use crate::platform::log::log;
use crate::settings::{Settings, WeatherCity};

/// Where the prayer times are for (`None`: nowhere yet).
pub type PlaceMailbox = Arc<Mutex<Option<WeatherCity>>>;

/// The settings' place: a picked city wins over the location; nowhere while Sakinah is off.
pub fn place_of(s: &Settings) -> Place {
    match (&s.sakinah_city, s.sakinah_locate) {
        _ if !s.sakinah_on => Place::Off,
        (Some(c), _) => Place::City(c.clone()),
        (None, true) => Place::Locate,
        (None, false) => Place::Off,
    }
}

fn file(name: &str) -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join(crate::DIR).join(name)
}

fn read<T: Default + serde::de::DeserializeOwned>(name: &str) -> T {
    std::fs::read_to_string(file(name)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn write<T: serde::Serialize>(name: &str, value: &T) {
    let path = file(name);
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Err(e) = serde_json::to_string(value).map_err(std::io::Error::other).and_then(|t| std::fs::write(&path, t)) {
        log(&format!("sakinah: {name}: {e}"));
    }
}

/// Where Sakinah last found the PC (its settings page's location row).
pub fn read_located() -> Located {
    read("sakinah-place.json")
}

/// What was said, from before a restart.
pub fn read_ledger() -> Ledger {
    read("sakinah.json")
}

pub fn write_ledger(l: &Ledger) {
    write("sakinah.json", l);
}

/// How far the adhkar were said, by their window.
pub fn read_rounds() -> Rounds {
    read("sakinah-adhkar.json")
}

pub fn write_rounds(r: &Rounds) {
    write("sakinah-adhkar.json", r);
}

/// While Windows keeps the location from Pebbly, it is asked again this often: allowed there,
/// the times come by themselves.
const DENIED_EVERY: Duration = Duration::from_secs(10);

#[derive(Clone)]
pub struct SakinahWorker {
    tx: Sender<Place>,
}

impl SakinahWorker {
    /// `post` runs on the worker thread each time the place is another one (the mailbox has it).
    pub fn start(place: Place, mailbox: PlaceMailbox, post: impl Fn() + Send + 'static) -> Self {
        let (tx, rx) = channel::<Place>();
        std::thread::Builder::new()
            .name("sakinah".into())
            .spawn(move || {
                unsafe {
                    let _ = windows::Win32::System::WinRT::RoInitialize(windows::Win32::System::WinRT::RO_INIT_MULTITHREADED);
                }
                let mut place = place;
                let mut said: Option<WeatherCity> = None;
                let mut tell = |city: Option<WeatherCity>| {
                    if city != said {
                        if let Ok(mut slot) = mailbox.lock() {
                            *slot = city.clone();
                        }
                        said = city;
                        post();
                    }
                };
                let mut fails = 0usize;
                loop {
                    let (mut failed, mut denied) = (false, false);
                    match &place {
                        Place::Off => tell(None),
                        Place::City(c) => tell(Some(c.clone())),
                        Place::Locate => {
                            let last = read_located();
                            // The last place holds until there is a newer one: offline at startup too.
                            tell(last.city.clone());
                            let now = match locate(last.city.as_ref()) {
                                Ok(c) => Located { state: LocateState::Found, city: Some(c) },
                                Err(true) => Located { state: LocateState::Denied, city: None },
                                Err(false) => Located { state: LocateState::Failed, city: last.city.clone() },
                            };
                            failed = now.state == LocateState::Failed;
                            denied = now.state == LocateState::Denied;
                            if now != last {
                                log(&format!("sakinah: location {:?}", now.state));
                                write("sakinah-place.json", &now);
                            }
                            tell(now.city);
                        }
                    }
                    // After a wake the location is often not there yet: again soon, then less often.
                    fails = if failed { fails + 1 } else { 0 };
                    let wait = match fails {
                        0 if denied => DENIED_EVERY,
                        0 => LOCATE_EVERY,
                        n => Duration::from_secs([15, 60, 300, 900][(n - 1).min(3)]),
                    };
                    match rx.recv_timeout(wait) {
                        Ok(next) => place = next,
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => return,
                    }
                }
            })
            .expect("spawn sakinah thread");
        SakinahWorker { tx }
    }

    /// The settings changed, or the PC woke (perhaps somewhere else).
    pub fn set_place(&self, place: Place) {
        let _ = self.tx.send(place);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_place_is_sakinahs_own() {
        let cairo = WeatherCity { name: "Cairo".into(), country: "Egypt".into(), lat: 30.06, lon: 31.25 };
        let on = Settings { sakinah_on: true, weather_on: false, weather_locate: false, ..Settings::default() };
        assert_eq!(place_of(&on), Place::Locate, "whatever the weather's settings are");
        assert_eq!(place_of(&Settings { sakinah_city: Some(cairo.clone()), ..on.clone() }), Place::City(cairo));
        assert_eq!(place_of(&Settings { sakinah_locate: false, ..on }), Place::Off);
        assert_eq!(place_of(&Settings::default()), Place::Off, "off: the location isn't asked for");
    }
}
