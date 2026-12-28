//! What's new: the slides a window shows once after an update, and which of them are news to
//! this PC. The version last seen is kept next to the log; the window (pebbly-settings.exe
//! `--whats-new`) keeps it once it's up, so one that never opened is offered again.

use std::path::{Path, PathBuf};

use crate::platform::log::{log, log_path};
use crate::platform::updater::VERSION;
use crate::update::{parse_version, Version};

/// One new feature. The picture is a sample card over its pill, drawn by ui/news.slint.
pub struct Slide {
    /// The release it came with: news to whoever last saw an older one.
    pub version: &'static str,
    pub title: &'static str,
    pub text: &'static str,
    /// The settings page its button opens (`settings_ui::PAGES`).
    pub page: u8,
    pub tint: (u8, u8, u8),
    /// The icon's strokes in a 24 × 24 box. Drawn, not a font's: Windows 10 lacks some glyphs.
    pub icon: &'static str,
    pub pill: (&'static str, &'static str),
    pub card: &'static str,
    pub rows: &'static [&'static str],
    pub chips: &'static [&'static str],
}

/// Oldest release first, in the order they show.
pub const SLIDES: &[Slide] = &[
    Slide {
        version: "0.8.0",
        title: "Sakinah, a prayer companion",
        text: "Prayer times where you are, reminders with a verse or hadith, and morning and evening adhkar. Your media can pause at the adhan.",
        page: 12,
        tint: (0x25, 0x9B, 0x96),
        icon: "M 20 14.5 A 8.5 8.5 0 1 1 9.5 4 A 7 7 0 0 0 20 14.5 Z",
        pill: ("Asr", "in 10 min"),
        card: "Next prayer: Asr",
        rows: &["Asr  ·  2:45 pm", "Maghrib  ·  5:03 pm", "Isha  ·  6:26 pm"],
        chips: &[],
    },
    Slide {
        version: "0.8.0",
        title: "Your next meeting",
        text: "A countdown to the next meeting on your Google Calendar. Join opens Meet, Zoom or Teams in one click.",
        page: 16,
        tint: (0x5D, 0xB3, 0xFF),
        icon: "M 5 6 H 19 V 20 H 5 Z M 5 10.5 H 19 M 9 3.5 V 7.5 M 15 3.5 V 7.5",
        pill: ("Design review", "in 12 min"),
        card: "Design review",
        rows: &["10:30 – 11:00", "Google Meet"],
        chips: &["Join"],
    },
    Slide {
        version: "0.8.0",
        title: "Gmail in the pill",
        text: "A new message shows who wrote and what about. Click the pill to read it on a card.",
        page: 14,
        tint: (0xFF, 0x6B, 0x6B),
        icon: "M 3.5 6 H 20.5 V 18.5 H 3.5 Z M 3.5 6.5 L 12 13 L 20.5 6.5",
        pill: ("Book club", "Next month's pick"),
        card: "Next month's pick",
        rows: &["Book club", "We meet on the 4th.", "Send your vote by Friday!"],
        chips: &[],
    },
    Slide {
        version: "0.8.0",
        title: "Jira and focus sessions",
        text: "Keep the task you're working on in the pill and change its status from the card. Focus sessions can log their time in Jira.",
        page: 13,
        tint: (0x7C, 0x9C, 0xFF),
        icon: "M 4.5 4.5 H 19.5 V 19.5 H 4.5 Z M 8 12.5 L 11 15.5 L 16.5 9",
        pill: ("APP-12", "Tidy the start page"),
        card: "Tidy the start page",
        rows: &["APP-12  ·  In Progress", "Focus session  ·  24 min left"],
        chips: &[],
    },
    Slide {
        version: "0.8.0",
        title: "Quick reminders",
        text: "Press Win+Alt+Q and type it the way you'd say it: \"call the dentist at 5\", or \"stretch every 2 hours until 6pm\".",
        page: 24,
        tint: (0xF4, 0xA3, 0x01),
        icon: "M 6 17 V 11 A 6 6 0 0 1 18 11 V 17 L 19.5 18.5 H 4.5 Z M 10 21 H 14",
        pill: ("call the dentist", "17:00"),
        card: "call the dentist",
        rows: &["Today at 17:00"],
        chips: &["Done", "+10 min"],
    },
    Slide {
        version: "0.8.0",
        title: "GitHub alerts",
        text: "Pebbly tells you when someone asks for your review, and when a build you started fails or finishes.",
        page: 15,
        tint: (0x59, 0xD4, 0x99),
        icon: "M 7 8.5 V 15.5 M 7 8.5 A 2.5 2.5 0 1 1 7.01 8.5 M 7 20.5 A 2.5 2.5 0 1 1 7.01 20.5 M 17 8.5 A 2.5 2.5 0 1 1 17.01 8.5 M 17 8.5 V 10 A 3 3 0 0 1 14 13 H 7",
        pill: ("Review requested", "Add dark mode"),
        card: "Add dark mode",
        rows: &["Review requested", "sample/website"],
        chips: &["Open"],
    },
    Slide {
        version: "0.8.0",
        title: "A fuller Now Brief",
        text: "The morning card now has the day's meetings, your tasks, unread mail and prayer times too.",
        page: 18,
        tint: (0xFF, 0xD9, 0x68),
        icon: "M 12 7.5 A 4.5 4.5 0 1 1 11.99 7.5 Z M 12 2 V 4.5 M 12 19.5 V 22 M 2 12 H 4.5 M 19.5 12 H 22 M 5 5 L 6.7 6.7 M 17.3 17.3 L 19 19 M 5 19 L 6.7 17.3 M 17.3 6.7 L 19 5",
        pill: ("Now Brief", "your day"),
        card: "Good morning",
        rows: &["2 meetings, the first at 10:30", "3 open tasks", "12 unread emails"],
        chips: &[],
    },
    Slide {
        version: "0.8.0",
        title: "Make it yours",
        text: "Every feature has its own page and switch. Add quiet hours, change profiles from the tray, and choose what comes first in the pill.",
        page: 11,
        tint: (0xA7, 0x8B, 0xFA),
        icon: "M 3 7 H 11 M 17 7 H 21 M 14 4.5 A 2.5 2.5 0 1 1 13.99 4.5 Z M 3 17 H 7 M 13 17 H 21 M 10 14.5 A 2.5 2.5 0 1 1 9.99 14.5 Z",
        pill: ("Work", "profile on"),
        card: "Profiles",
        rows: &["Quiet hours  ·  22:00 – 07:00"],
        chips: &["Work", "Gaming", "Minimal"],
    },
    Slide {
        version: "0.8.0",
        title: "Spotify, your way",
        text: "Use your own Spotify ID, and sign out whenever you like. Lost sign-ins, mixed-up hearts and the stuck volume slider are fixed.",
        page: 23,
        tint: (0x1D, 0xB9, 0x54),
        icon: "M 9 17.5 V 5.5 L 19 3.5 V 15.5 M 9 17.5 A 2.8 2.5 0 1 1 8.99 17 M 19 15.5 A 2.8 2.5 0 1 1 18.99 15",
        pill: ("Sample song", "Sample artist"),
        card: "Sample song",
        rows: &["Sample artist", "1:12  /  3:40"],
        chips: &["Queue", "Lyrics"],
    },
];

fn version_of(s: &Slide) -> Version {
    parse_version(s.version).unwrap_or_default()
}

/// The slides newer than `since`; without it (opened from About), the newest release's with news.
pub fn slides(since: Option<Version>) -> Vec<&'static Slide> {
    let newest = SLIDES.iter().map(version_of).max().unwrap_or_default();
    SLIDES.iter().filter(|s| since.map_or(version_of(s) == newest, |v| version_of(s) > v)).collect()
}

/// `%LOCALAPPDATA%\Pebbly\news-seen`: the version whose news was last seen here.
fn seen_path() -> PathBuf {
    log_path().with_file_name("news-seen")
}

pub fn keep_seen() {
    if let Err(e) = std::fs::write(seen_path(), VERSION) {
        log(&format!("what's new: can't keep the version ({e})"));
    }
}

/// Nothing is news on a first install. Asked before the start writes its `installed` mark, which
/// tells an install from an update.
pub fn on_start() {
    if first_install(&seen_path(), &log_path().with_file_name("installed")) {
        keep_seen();
    }
}

fn first_install(seen: &Path, installed: &Path) -> bool {
    !seen.exists() && !installed.exists()
}

/// The version to show the news since, when there is any. No version kept (0.8.0 and older kept
/// none) or an unreadable one: all of it.
pub fn due() -> Option<String> {
    due_at(&seen_path())
}

fn due_at(seen: &Path) -> Option<String> {
    let since = std::fs::read_to_string(seen).ok().and_then(|t| parse_version(t.trim())).unwrap_or_default();
    (!slides(Some(since)).is_empty()).then(|| format!("{}.{}.{}", since.0, since.1, since.2))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings_ui::PAGES;

    #[test]
    fn only_newer_releases_are_news() {
        assert_eq!(slides(Some((0, 7, 1))).len(), SLIDES.iter().filter(|s| version_of(s) > (0, 7, 1)).count());
        assert!(!slides(Some((0, 7, 1))).is_empty());
        assert!(slides(parse_version(VERSION)).is_empty(), "nothing is newer than the running version");
        assert!(!slides(None).is_empty(), "About always has some");
    }

    #[test]
    fn slides_are_whole_and_open_their_page() {
        for s in SLIDES {
            assert!(parse_version(s.version).is_some_and(|v| Some(v) <= parse_version(VERSION)), "{}", s.title);
            assert!((s.page as usize) < PAGES.len(), "{}", s.title);
            assert!(!s.text.is_empty() && !s.icon.is_empty() && s.rows.len() <= 3 && s.chips.len() <= 3, "{}", s.title);
        }
        let page = |title: &str| PAGES[SLIDES.iter().find(|s| s.title.contains(title)).unwrap().page as usize];
        for name in ["Sakinah", "Gmail", "Jira", "GitHub", "Now Brief", "Spotify"] {
            assert_eq!(page(name), name);
        }
        assert_eq!((page("meeting"), page("reminders"), page("yours")), ("Calendar", "Reminders", "Features"));
        assert!(SLIDES.windows(2).all(|w| version_of(&w[0]) <= version_of(&w[1])), "oldest first");
    }

    #[test]
    fn an_update_has_news_once_and_a_first_install_none() {
        let dir = std::env::temp_dir().join(format!("pebbly-news-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (seen, installed) = (dir.join("news-seen"), dir.join("installed"));
        assert!(first_install(&seen, &installed));
        std::fs::write(&installed, "").unwrap();
        assert!(!first_install(&seen, &installed), "an install from before the news were kept");
        assert_eq!(due_at(&seen).as_deref(), Some("0.0.0"));
        std::fs::write(&seen, "0.7.1\r\n").unwrap();
        assert_eq!(due_at(&seen).as_deref(), Some("0.7.1"));
        std::fs::write(&seen, "what?").unwrap();
        assert_eq!(due_at(&seen).as_deref(), Some("0.0.0"));
        std::fs::write(&seen, VERSION).unwrap();
        assert_eq!(due_at(&seen), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
