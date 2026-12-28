//! What's new: the slides a window shows once after an update, and which of them are news to
//! this PC. The version last seen is kept next to the log; the window (pebbly-settings.exe
//! `--whats-new`) keeps it once it's up, so one that never opened is offered again.

use std::path::{Path, PathBuf};

use crate::platform::log::{log, log_path};
use crate::platform::updater::VERSION;
use crate::update::{parse_version, Version};

/// One new feature. Its picture is the real pill over the real card, with made-up content:
/// `readmesheet --news` draws them with the app's own code (how to redraw is told there).
pub struct Slide {
    /// The release it came with: news to whoever last saw an older one.
    pub version: &'static str,
    pub title: &'static str,
    pub text: &'static str,
    /// The settings page its button opens (`settings_ui::PAGES`).
    pub page: u8,
    pub tint: (u8, u8, u8),
    /// Its pictures, `assets/news/<art>-pill.png` and `-card.png` (ui/news.slint names each).
    pub art: &'static str,
}

/// Oldest release first, in the order they show.
pub const SLIDES: &[Slide] = &[
    Slide {
        version: "0.8.0",
        title: "Sakinah, a prayer companion",
        text: "Prayer times where you are, reminders with a verse or hadith, and morning and evening adhkar. Your media can pause at the adhan.",
        page: 12,
        tint: (0x25, 0x9B, 0x96),
        art: "sakinah",
    },
    Slide {
        version: "0.8.0",
        title: "Your next meeting",
        text: "A countdown to the next meeting on your Google Calendar. Join opens Meet, Zoom or Teams in one click.",
        page: 16,
        tint: (0x5D, 0xB3, 0xFF),
        art: "calendar",
    },
    Slide {
        version: "0.8.0",
        title: "Gmail in the pill",
        text: "A new message shows who wrote and what about. Click the pill to read it on a card.",
        page: 14,
        tint: (0xFF, 0x6B, 0x6B),
        art: "gmail",
    },
    Slide {
        version: "0.8.0",
        title: "Jira and focus sessions",
        text: "Keep the task you're working on in the pill and change its status from the card. Focus sessions can log their time in Jira.",
        page: 13,
        tint: (0x7C, 0x9C, 0xFF),
        art: "jira",
    },
    Slide {
        version: "0.8.0",
        title: "Quick reminders",
        text: "Press Win+Alt+Q and type it the way you'd say it: \"call the dentist at 5\", or \"stretch every 2 hours until 6pm\".",
        page: 24,
        tint: (0xF4, 0xA3, 0x01),
        art: "reminders",
    },
    Slide {
        version: "0.8.0",
        title: "GitHub alerts",
        text: "Pebbly tells you when someone asks for your review, and when a build you started fails or finishes.",
        page: 15,
        tint: (0x59, 0xD4, 0x99),
        art: "github",
    },
    Slide {
        version: "0.8.0",
        title: "A fuller Now Brief",
        text: "The morning card now has the day's meetings, your tasks, unread mail and prayer times too.",
        page: 18,
        tint: (0xFF, 0xD9, 0x68),
        art: "brief",
    },
    Slide {
        version: "0.8.0",
        title: "Make it yours",
        text: "Every feature has its own page and switch. Add quiet hours, change profiles from the tray, and choose what comes first in the pill.",
        page: 11,
        tint: (0xA7, 0x8B, 0xFA),
        art: "features",
    },
    Slide {
        version: "0.8.0",
        title: "Spotify, your way",
        text: "Use your own Spotify ID, and sign out whenever you like. Lost sign-ins, mixed-up hearts and the stuck volume slider are fixed.",
        page: 23,
        tint: (0x1D, 0xB9, 0x54),
        art: "spotify",
    },
    Slide {
        version: "0.8.2",
        title: "GitLab alerts",
        text: "Pebbly tells you when someone asks for your review on gitlab.com, and when a pipeline you started fails or passes.",
        page: 25,
        tint: (0xFC, 0x6D, 0x26),
        art: "gitlab",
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
            assert!(!s.text.is_empty(), "{}", s.title);
            // The window picks the pictures by name: one it doesn't know would be blank.
            for kind in ["pill", "card"] {
                let file = format!("assets/news/{}-{kind}.png", s.art);
                assert!(Path::new(env!("CARGO_MANIFEST_DIR")).join(&file).exists(), "{file}");
                assert!(include_str!("../ui/news.slint").contains(&format!("art == \"{}\" ? @image-url(\"../{file}\")", s.art)), "{file}");
            }
        }
        let page = |title: &str| PAGES[SLIDES.iter().find(|s| s.title.contains(title)).unwrap().page as usize];
        for name in ["Sakinah", "Gmail", "Jira", "GitHub", "GitLab", "Now Brief", "Spotify"] {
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
