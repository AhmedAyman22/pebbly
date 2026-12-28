//! The settings window's logic that isn't drawing: the search index and its case folding,
//! fullscreen exception names, the timer presets, team crest stand-ins (design:
//! docs/superpowers/designs/2026-10-20-settings-v2/notes.md §5.12, §5.16, §9).

use crate::activities::buds::Paired;
use crate::settings::BudsDevice;

/// Every page, by its number (the sidebar groups them its own way): `SearchHit::page` and the window's `Store.page` index this.
pub const PAGES: [&str; 26] = ["Appearance", "General", "Media", "Timer", "Galaxy Buds", "Live match", "Full screen", "About", "System", "Games", "Digital Wellbeing", "Features", "Sakinah", "Jira", "Gmail", "GitHub", "Calendar", "Weather", "Now Brief", "Claude Code", "Files", "App notifications", "Headphones", "Spotify", "Reminders", "GitLab"];

/// One searchable row: page, row key (the window scrolls to it), section, title, description,
/// extra words people might type.
pub struct Entry {
    pub page: u8,
    pub row: &'static str,
    pub section: &'static str,
    pub title: &'static str,
    pub desc: &'static str,
    pub keywords: &'static str,
}

const fn e(page: u8, row: &'static str, section: &'static str, title: &'static str, desc: &'static str, keywords: &'static str) -> Entry {
    Entry { page, row, section, title, desc, keywords }
}

/// Every setting row, in page order (notes §10).
pub const INDEX: &[Entry] = &[
    e(0, "pill-size", "Pill", "Pill size", "Height 32 DIP", "big small normal size height"),
    e(0, "pill-offset", "Pill", "Position", "Left or right of the taskbar's centre", "centre center move left right place shift"),
    e(0, "pill-opacity", "Pill", "Background opacity", "In the timer, stopwatch, Buds and match pills; the media pill keeps the cover's color", "transparency translucent see-through background"),
    e(0, "pill-slivers", "Pill", "Show the activities behind", "Thin slivers peeking out right of the front pill", "stack behind peek sliver"),
    e(0, "pill-order", "Pill", "Order in the pill", "Which features come to the front first; urgent things stay ahead", "order priority sort first front arrange rank"),
    e(0, "wallpaper-accent", "Color", "From the wallpaper", "The accent comes from the wallpaper's color; on a gray wallpaper, the color you picked", "wallpaper background desktop colour color palette one ui material you"),
    e(0, "accent", "Color", "Accent color", "Timer, stopwatch and picker", "colour color purple blue"),
    e(0, "cover-color", "Color", "Use the cover's color", "The media pill and card take the album cover's color; when off, the app's", "album cover art colour color"),
    e(0, "card-size", "Card", "Card size", "Compact or large", "compact large big size"),
    e(0, "card-blur", "Card", "Blur", "The desktop behind the card blurs", "transparent acrylic material frosted"),
    e(0, "darkness", "Card", "Material darkness", "How dark the blurred background gets", "dark dim material"),
    e(0, "saturation", "Card", "Color saturation", "How vivid the blurred background's colors are", "vivid vibrant material colour"),
    e(0, "speed", "Motion", "Animation speed", "The pill growing and shrinking, the card opening, content changes", "animation fast slow off motion"),
    e(0, "marquee", "Motion", "Scrolling title", "A song title too long for the pill", "scroll title ticker"),
    e(0, "marquee-speed", "Motion", "Scroll speed", "How fast the title scrolls", "scroll speed ticker"),
    e(1, "autostart", "Startup", "Start with Windows", "Pebbly starts by itself when you sign in", "startup boot launch automatic sign in"),
    e(1, "hotkey", "Shortcut and tray", "Picker shortcut", "Opens the timer picker", "keyboard key hotkey win alt"),
    e(19, "question-on", "Ask Claude", "Ask Claude", "The question card, by the shortcut, the tray or Ctrl and a click on the pill", "claude question ask ai assistant disable"),
    e(19, "question-hotkey", "Ask Claude", "Ask Claude shortcut", "Opens a text box on the card, the answer flows in from Claude Code; Ctrl and a click on the pill opens it too", "claude question ask ai assistant shortcut spotlight"),
    e(1, "tray-click", "Shortcut and tray", "Left click on the tray icon", "The timer picker or the settings", "tray icon notification area"),
    e(1, "close-on-leave", "Card and interaction", "Close the card when the mouse leaves", "The card closes when the mouse moves away", "close mouse hover"),
    e(1, "leave-ms", "Card and interaction", "Close delay", "How long the card waits to close after the mouse leaves", "delay time close"),
    e(1, "wheel-switches", "Card and interaction", "Wheel and scrolling switch activities", "Over the pill and the card; two fingers on a touchpad", "wheel scroll mouse touchpad swipe"),
    e(1, "keep-user-front", "Card and interaction", "Keep the activity I pick in front", "The activity you bring forward with the wheel stays in front until something new happens", "front pick choose pin"),
    e(1, "theme", "This window", "Theme", "The pill and cards are always dark", "dark light system mode appearance"),
    e(2, "media-on", "Media", "Show media", "The playing song in the pill; click for the media card", "music song spotify youtube player"),
    e(2, "pill-buttons", "Pill", "Pill buttons", "The title stretches up to the buttons", "previous next play pause buttons"),
    e(2, "pill-artist", "Pill", "Show the artist", "Beside the title, dimmed", "artist singer band"),
    e(2, "pill-lyrics", "Pill", "Lyrics in the pill", "With synced lyrics, the line on slides into the pill in place of the song's title", "lyrics words karaoke line song"),
    e(2, "media-waveform", "Pill", "Waveform", "Bars between the cover and the title move with the sound", "wave bars level sound equalizer visualizer"),
    e(2, "card-wave", "Card", "Wavy progress bar", "Waves while playing; a straight line when off", "wave progress bar"),
    e(2, "media-lyrics", "Card", "Lyrics", "A «Lyrics» chip on the card; synced lyrics come from lrclib.net", "lyrics words lrclib karaoke song"),
    e(2, "middle-click", "Behavior", "Middle-click to play/pause", "The middle mouse button over the media pill", "middle click mouse pause"),
    e(2, "paused-keep", "Behavior", "How long it stays in the pill when paused", "Then the pill goes; it comes back when it plays", "pause stay time linger"),
    e(2, "apps", "Apps", "Apps", "Media apps to show in the pill", "spotify brave chrome hide app"),
    e(23, "spotify-id", "Spotify", "Your own Spotify ID", "For the heart, queue, search, shuffle, repeat and volume when Pebbly's shared Spotify app has no room for you", "spotify client id developer app connect login premium account"),
    e(2, "devices", "Sound output picker", "Sound output picker", "Devices shown on the media card's output page", "speakers headphones output device sound"),
    e(23, "spotify-on", "Spotify", "Spotify controls", "The heart, the queue, the volume, shuffle and repeat, through your Spotify account; when off, Spotify is a player like any other", "spotify heart like liked queue volume shuffle repeat sign in login account"),
    e(23, "spotify-sign-out", "Spotify", "Sign out of Spotify", "Deletes the login kept on this PC", "spotify logout log out sign out disconnect account"),
    e(3, "timer-on", "Timer", "Timer", "Counts down; an alarm when time's up", "countdown timer"),
    e(3, "stopwatch-on", "Timer", "Stopwatch", "Counts up, with laps", "stopwatch laps"),
    e(24, "reminders-on", "Reminders", "Quick reminders", "Type \"call Omar at 5\" and the pill reminds you; when off, the ones waiting are kept but don't ring", "reminder remind note todo task alarm"),
    e(24, "reminder-hotkey", "Reminders", "Reminder shortcut", "Opens the card a reminder is typed into", "reminder remind keyboard key hotkey win alt"),
    e(3, "sound", "When time's up", "Alarm sound", "Windows' alarm and ring sounds", "alarm ring chime sound"),
    e(3, "done-card", "When time's up", "Open the card", "The card opens by itself when time's up", "card open finish"),
    e(3, "add-minutes", "When time's up", "Add button", "On a finished timer's card", "add minute extend"),
    e(3, "presets", "Picker", "Presets", "The picker's chips, in minutes (1–180)", "preset minutes quick durations"),
    e(3, "tenths", "Stopwatch", "Show tenths", "Like 00:12.4 on the card; when off, it updates once a second", "tenths decimal precision"),
    e(4, "buds-on", "Galaxy Buds", "Show Buds", "Earbuds' battery; in the pill on connect and when low", "earbuds headphones battery buds samsung"),
    e(4, "buds-device", "Activity", "Earbuds", "Which Buds: the first to connect, or a paired device you pick", "device pick paired bluetooth buds pro name"),
    e(4, "buds-low", "Battery warning", "Low battery warning", "Below this the Buds come forward and the rings turn red", "low battery warning"),
    e(4, "buds-front", "In the pill", "Come forward on connect", "The pill comes forward briefly when the earbuds connect", "connect front"),
    e(4, "buds-case", "In the pill", "Show the case battery", "While a bud is in the case", "case charging"),
    e(4, "buds-ear-pause", "Music", "Pause when taken out", "Music pauses when a bud comes out and plays again when it goes back", "ear remove insert pause resume music automatic"),
    e(4, "buds-offer", "Connection", "Offer to connect when the case opens", "Asks in the pill while not connected", "case lid open connect offer phone"),
    e(5, "match-on", "Live match", "Show live matches", "Only the teams you follow", "football soccer match score"),
    e(5, "team-add", "Add a team", "Add a team", "Results come from ESPN", "team search club"),
    e(5, "teams", "Followed", "Followed teams", "The teams you follow", "team follow"),
    e(5, "show-before", "When", "Show before the match", "In the pill with the kick-off time", "before kick-off time"),
    e(5, "keep-after", "When", "How long it stays after the match", "How long the final score stays in the pill", "after final score"),
    e(5, "opponent-moment", "Moments", "A moment for the opponent's goals too", "The pill grows briefly, without the glow", "goal opponent moment"),
    e(5, "goal-sound", "Moments", "Goal sound", "A short sound plays when your team scores", "goal sound chime"),
    e(6, "fullscreen-hide", "Full screen", "Hide in full screen", "The pill and cards hide while a full-screen app is in front", "game video presentation hide"),
    e(6, "exceptions", "Exceptions", "Exceptions", "Pebbly stays visible even when these apps are full screen", "exception app exe"),
    e(7, "update", "Updates", "Update", "Downloads a new version if there is one, checks it and restarts Pebbly", "update version new download github"),
    e(7, "update-check", "Updates", "Check for updates", "Asks GitHub once a day whether there's a new version", "update check automatic github internet"),
    e(7, "whats-new", "Updates", "What's new", "The latest features, one by one", "whats new news features changes release notes changelog tour"),
    e(7, "log", "Files", "Log", "Pebbly's log file", "log record debug"),
    e(7, "file", "Files", "Settings file", "settings.json", "json file"),
    e(7, "reset", "Reset", "Reset to defaults", "Teams and lists are reset too", "reset defaults restore"),
    e(8, "volume-moment", "Volume", "Show the volume", "The level shows in the pill for a moment when the volume changes", "sound level volume louder quieter mute speaker"),
    e(8, "power-moment", "Charging", "Show charging", "The pill comes forward for a moment when the charger is plugged in and when the battery is low", "charging battery power adapter plug laptop"),
    e(8, "power-low", "Charging", "Low battery", "Warns once when the laptop's battery drops below this", "low battery warning percent"),
    e(8, "privacy-on", "Microphone / camera", "Microphone and camera use", "In the pill, with the app's name, while an app uses the microphone or camera", "microphone camera privacy webcam recording discord zoom"),
    e(19, "live-on", "Live activities", "Live activities", "pebbly.exe push and Claude Code's hooks show an activity in the pill", "claude script live activity hook push build"),
    e(20, "capture-moment", "Screenshots", "Show screenshots", "A moment in the pill when ShareX or the Snipping Tool saves a new image; you can drag it out", "screenshot sharex snip snipping crop capture"),
    e(20, "shelf-on", "Shelf", "Keep dropped files", "Files dropped on the pill wait on the shelf; when off, the pill takes no drops", "shelf drop drag files keep"),
    e(20, "transfer-on", "File copies", "Copy progress", "While Explorer copies, moves or deletes, the percent and the time left in the pill; even with its window minimised", "copy move delete file progress explorer percent time left"),
    e(20, "capture-to-shelf", "Screenshots", "Add screenshots to the shelf", "New images land on the shelf, to drag and drop later", "screenshot shelf sharex"),
    e(19, "claude-ask", "Live activities", "Claude permissions", "When Claude asks for permission, its card shows Allow / Deny", "claude permission approve deny hook"),
    e(19, "claude-ask-wait", "Live activities", "Waiting for permission", "The card waits this long for an answer, then Claude asks in its own window", "claude permission wait time seconds timeout"),
    e(21, "api-on", "App notifications", "App notifications", "Other apps can show notifications in the pill through 127.0.0.1:20034; you're asked first", "api notification app permission http localhost 20034 developer docs"),
    e(21, "api-apps", "App notifications", "Allowed apps", "Your answers when they asked; click: allow / block", "api app allow block mute list"),
    e(22, "headsets-on", "Other headphones", "Show other headphones", "Bluetooth headphones other than Galaxy Buds, with their battery", "headphones bluetooth battery sony airpods jbl"),
    e(18, "brief-morning", "Now Brief", "Morning Now Brief", "A good-morning card at the day's first unlock: weather, your day, matches, music", "brief morning summary good morning card lock"),
    e(18, "brief-morning", "Now Brief", "Morning Now Brief", "A good-morning card at the day's first unlock: weather, matches, music", "brief morning summary good morning card lock"),
    e(16, "calendar-on", "Next meeting", "Next meeting", "A countdown to your next meeting from Google Calendar, with a Join button", "google calendar meeting meet zoom teams join countdown event agenda ical ics outlook"),
    e(16, "calendar-link", "Next meeting", "Calendar link", "Your calendar's secret address in iCal format; more than one can be added", "google calendar add connect secret address ical ics outlook icloud"),
    e(16, "calendar-before", "Next meeting", "Meeting heads-up", "A moment in the pill some minutes before a meeting", "meeting reminder before minutes early"),
    e(16, "calendar-open-card", "Next meeting", "Open the meeting's card", "A minute before it starts, with Join", "meeting card join open start"),
    e(16, "calendar-links-only", "Next meeting", "Only online meetings", "Passes over meetings without a link to join", "meeting online link zoom meet teams"),
    e(16, "calendar-in-brief", "Next meeting", "Meetings in Now Brief", "How many meetings today, and the next one, on the morning card", "brief morning summary meetings today"),
    e(18, "brief-name", "Now Brief", "Your name in the greeting", "When empty, the name on your Windows account", "name greeting good morning brief"),
    e(18, "away-summary", "Now Brief", "While you were away", "On unlocking, what happened while it was locked: a moment in the pill and a list: Claude, goals, rain, downloads", "away lock missed summary what happened claude goal rain download"),
    e(17, "idle-clock", "Clock and weather", "Clock and weather when idle", "The pill stays when nothing's on, showing the time, date and weather", "clock time date weather idle"),
    e(17, "weather-on", "Clock and weather", "Weather", "The forecast and its warnings; when off, neither the forecast nor your location is asked for", "weather forecast rain temperature location disable"),
    e(17, "weather-in-stack", "Clock and weather", "Always show the weather", "With other activities on, the weather waits at the back of the stack", "weather stack back always"),
    e(17, "weather-effects", "Clock and weather", "Weather effects", "Snow, rain, sun and stars move behind the weather", "effects animation snow rain sun stars storm fog cloud"),
    e(17, "rain-moment", "Clock and weather", "Rain warning", "The pill comes forward for a moment before rain or snow starts where you are", "rain snow precipitation warning umbrella weather"),
    e(17, "weather-alerts", "Clock and weather", "Weather alerts", "The pill comes forward for a moment before storms, strong wind, extreme heat, frost and poor air quality", "storm lightning thunder wind gust heat hot temperature frost ice pollution air quality aqi warning"),
    e(9, "games-downloads", "In the pill", "Downloads", "Progress, speed and pause on Steam and Epic; Updated when done", "download update updated steam epic game"),
    e(9, "games-playtime", "In the pill", "Play time", "In the pill while a game runs; when it closes, how long you played", "game time played playing fortnite steam epic"),
    e(9, "island-on", "Full screen", "In-game island", "In full screen, urgent moments like a goal, Claude's permission or a finished timer show at the top for a few seconds; clicks pass through", "in-game island full screen top notification goal claude timer dynamic island"),
    e(9, "games-steam", "Stores", "Steam", "Steam's registry and library files", "steam valve game library"),
    e(9, "games-epic", "Stores", "Epic Games", "The new Epic launcher's folder", "epic games launcher fortnite game"),
    e(10, "wellbeing-on", "Digital Wellbeing", "Screen time", "How long each app was in front; it stays on this PC", "screen time digital wellbeing usage app"),
    e(10, "wellbeing-in-brief", "Digital Wellbeing", "Show in Now Brief", "Yesterday's or today's screen time in the Brief", "brief screen time morning"),
    e(10, "wellbeing-limits", "Limits", "App limits", "A moment in the pill when an app passes its daily limit", "limit time warning discord game break"),
    e(2, "music-week", "Music", "The week's music", "The tracks and artists played most; counted on this PC, nothing goes online", "music song artist weekly summary wrapped spotify most played"),
    e(17, "weather-locate", "Clock and weather", "Use my location", "Without a picked city, the weather where the PC is; the location from Windows, the place's name from OpenStreetMap", "location automatic place where gps"),
    e(17, "weather-city", "Clock and weather", "City for the weather", "The temperature and sky are this city's; the data comes from Open-Meteo", "city location weather temperature degrees"),
    e(11, "profile", "Profile", "Profile", "Work, Gaming and Minimal keep their own switches; also in the tray menu", "profile mode work gaming minimal preset switch"),
    e(11, "quiet", "Quiet hours", "Quiet hours", "No pop-ups or sounds between the times you choose", "quiet hours do not disturb dnd night silent mute sleep"),
    e(11, "features", "Features", "Turn features on or off", "Every feature's switch in one list", "feature switch toggle enable disable on off everything all"),
    e(12, "sakinah-on", "Sakinah", "Prayer companion", "Prayer times where you are, with a reminder as each comes in", "muslim islam islamic prayer salah salat azan adhan sakinah سكينة صلاة أذان مواقيت fajr dhuhr asr maghrib isha"),
    e(12, "sakinah-language", "Sakinah", "Sakinah's language", "English or Arabic, for its pill and cards", "arabic english language العربية عربي"),
    e(12, "sakinah-countdown", "Before the prayer", "Next prayer countdown", "The time left to the next prayer, in the pill shortly before it or all day", "next prayer countdown time left early"),
    e(12, "sakinah-in-brief", "Sakinah", "Prayer times in Now Brief", "The day's prayer times on the morning card", "brief morning summary prayer times"),
    e(12, "sakinah-locate", "Place and times", "Use my location for prayer times", "Without a picked city, the times where the PC is; the location from Windows, the place's name from OpenStreetMap", "location prayer place gps"),
    e(12, "sakinah-city", "Place and times", "City for prayer times", "Its own, apart from the weather's", "city location prayer place"),
    e(12, "sakinah-method", "Place and times", "Calculation method", "By your country, or one you pick; Hanafi Asr and a correction for each prayer too", "method angle egyptian umm al-qura makkah karachi diyanet isna hanafi shafi asr correct adjust minutes mosque"),
    e(12, "sakinah-reminders", "Reminder", "Remind at each prayer", "A card with a verse or a hadith on praying on time, for the prayers you choose", "reminder prayer verse quran hadith card sound adhan azan"),
    e(12, "sakinah-before", "Before the prayer", "Heads-up before prayer", "A moment in the pill some minutes before", "before prayer minutes early heads-up"),
    e(12, "sakinah-adhkar", "Adhkar", "Morning and evening adhkar", "A window to go through, with how many times each is said", "adhkar azkar dhikr morning evening أذكار اذكار الصباح المساء ذكر"),
    e(12, "sakinah-dhikr", "Adhkar", "Dhikr through the day", "A short dhikr in the pill: light, moderate or frequent", "adhkar azkar dhikr tasbih often frequency أذكار اذكار ذكر"),
    e(12, "sakinah-pause", "Media", "Pause media at the adhan", "Whatever plays pauses as the prayer's time comes in", "pause music video spotify youtube adhan azan prayer"),
    e(13, "jira-on", "Jira", "Jira tasks", "Your open tasks on a card: pick the one you're working on, change its status and details", "jira atlassian task issue ticket work status"),
    e(13, "jira-pill", "Jira", "My task in the pill", "The task you're working on waits in the pill", "jira task pill current"),
    e(13, "jira-in-brief", "Jira", "Tasks in Now Brief", "How many tasks are open, on the morning card", "brief morning summary tasks jira"),
    e(13, "jira-focus", "Focus sessions", "Focus sessions", "A countdown on the task you're working on, in the pill", "jira focus pomodoro timer session work concentrate length"),
    e(13, "jira-focus-log", "Focus sessions", "Log the time to the task", "A session's minutes go into the task's work log in Jira", "jira focus time tracking worklog log hours"),
    e(13, "jira-sign-in", "Sign in", "Sign in to Jira", "With your site, your email and an API token", "jira atlassian login token account sign out"),
    e(14, "mail-on", "Gmail", "New Gmail messages", "Who wrote and the subject in the pill as a message comes; its card shows the text", "gmail email e-mail mail inbox notification message google"),
    e(14, "mail-account", "Gmail", "Gmail account", "Signs in with an app password, kept encrypted on this PC", "gmail sign in login account app password connect disconnect"),
    e(14, "mail-in-brief", "Gmail", "Unread mail in Now Brief", "How many are unread and who wrote, on the morning card", "brief morning summary unread gmail"),
    e(14, "mail-primary", "Gmail", "Primary tab only", "No promotions, social or updates", "gmail primary promotions social updates tab category newsletter"),
    e(14, "mail-details", "Gmail", "Sender and subject in the pill", "Off, the pill only says there is new mail", "gmail privacy hide sender subject preview"),
    e(14, "mail-sound", "Gmail", "New mail sound", "Windows' alarm and ring sounds", "gmail mail sound chime"),
    e(15, "github-on", "GitHub", "GitHub alerts", "Reviews requested from you, and your builds that fail or finish", "github review pull request pr build ci actions workflow failed passed"),
    e(15, "github-account", "GitHub", "GitHub account", "Sign in with a code on GitHub's page, and choose the repositories Pebbly may see", "github sign in login account code repositories sign out"),
    e(15, "github-reviews", "GitHub", "Review requests", "When someone asks for your review", "github review pull request pr"),
    e(15, "github-builds", "GitHub", "Failed builds", "The GitHub Actions you started; the ones that pass too, if you like", "github build ci actions workflow failed passed finished"),
    e(25, "gitlab-on", "GitLab", "GitLab alerts", "Reviews requested from you, and your pipelines that fail or pass", "gitlab review merge request mr build ci pipeline failed passed"),
    e(25, "gitlab-account", "GitLab", "GitLab account", "Sign in with a code on GitLab's page", "gitlab sign in login account code sign out"),
    e(25, "gitlab-reviews", "GitLab", "Review requests", "When someone asks for your review", "gitlab review merge request mr"),
    e(25, "gitlab-builds", "GitLab", "Failed pipelines", "The pipelines you started; the ones that pass too, if you like", "gitlab build ci pipeline failed passed finished"),
];

/// Lower case, one character for one (so match positions carry over).
pub fn fold(s: &str) -> String {
    s.chars().map(|c| c.to_lowercase().next().unwrap_or(c)).collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct SearchHit {
    pub page: u8,
    pub row: &'static str,
    pub section: &'static str,
    pub title: &'static str,
    /// "Appearance › Pill".
    pub path: String,
    pub desc: &'static str,
    /// The matched part of the title, in characters (0, 0 when the match was elsewhere).
    pub mark_start: usize,
    pub mark_len: usize,
}

/// Rows matching `query`: title starting with it first, then title containing it, then
/// description, section, page or keywords; ties keep page order.
pub fn search(query: &str) -> Vec<SearchHit> {
    let q = fold(query.trim());
    if q.is_empty() {
        return Vec::new();
    }
    let mut scored: Vec<(u8, SearchHit)> = INDEX
        .iter()
        .filter_map(|x| {
            let (shown, page) = (x.title, PAGES[x.page as usize]);
            let title = fold(shown);
            let at = title.find(&q).map(|byte| title[..byte].chars().count());
            let others = [x.desc, x.section, page, x.keywords];
            let score = match at {
                Some(0) => 3,
                Some(_) => 2,
                None if others.iter().any(|t| fold(t).contains(&q)) => 1,
                None => return None,
            };
            let (mark_start, mark_len) = at.map_or((0, 0), |i| (i, q.chars().count()));
            let path = format!("{page} › {}", x.section);
            Some((score, SearchHit { page: x.page, row: x.row, section: x.section, title: shown, path, desc: x.desc, mark_start, mark_len }))
        })
        .collect();
    // Alike ones stay in the index's order (stable), not their pages' numbers.
    scored.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    scored.into_iter().map(|(_, h)| h).collect()
}

/// A fullscreen exception as typed: trimmed, ".exe" added. `Ok(None)` for nothing typed;
/// `Err` with the message the window shows.
pub fn exception_name(text: &str, existing: &[String]) -> Result<Option<String>, String> {
    let name = text.trim();
    if name.is_empty() {
        return Ok(None);
    }
    if name.chars().any(|c| matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|')) {
        return Err("Invalid name".into());
    }
    let exe = if name.to_lowercase().ends_with(".exe") { name.to_string() } else { format!("{name}.exe") };
    match existing.iter().find(|x| x.eq_ignore_ascii_case(&exe)) {
        Some(have) => Err(crate::text::fill("{} is already on the list", &[&have])),
        None => Ok(Some(exe)),
    }
}

/// The picker's presets as saved: 1–180 minutes, no repeats, ascending, at most six (v1's six
/// when nothing valid is left).
pub fn tidy_presets(v: &[i32]) -> Vec<u32> {
    let mut m: Vec<u32> = v.iter().filter(|&&x| (1..=180).contains(&x)).map(|&x| x as u32).collect();
    m.sort_unstable();
    m.dedup();
    m.truncate(6);
    if m.is_empty() {
        vec![1, 3, 5, 10, 15, 30]
    } else {
        m
    }
}

/// The letters on a crest stand-in: ESPN's code, else the initials of two words, else the first
/// three letters.
pub fn team_code(name: &str, abbr: &str) -> String {
    if !abbr.trim().is_empty() {
        return abbr.trim().to_string();
    }
    let words: Vec<&str> = name.split_whitespace().collect();
    let code: String = if words.len() >= 2 { words.iter().take(2).filter_map(|w| w.chars().next()).collect() } else { name.chars().take(3).collect() };
    code.to_uppercase()
}

/// The highest settings page.
pub const LAST_PAGE: u8 = PAGES.len() as u8 - 1;

/// `--page N` on the settings window's command line: the page to open on.
pub fn page_arg(args: &[String]) -> Option<u8> {
    let i = args.iter().position(|a| a == "--page")?;
    args.get(i + 1)?.parse::<u8>().ok().filter(|p| *p <= LAST_PAGE)
}

/// `--at x,y,w,h` on the settings window's command line: the window rect (physical px, as
/// `GetWindowRect` gives it) a window restarted by an update reopens at.
pub fn at_arg(args: &[String]) -> Option<(i32, i32, u32, u32)> {
    let i = args.iter().position(|a| a == "--at")?;
    let parts: Vec<i32> = args.get(i + 1)?.split(',').map(|p| p.trim().parse().ok()).collect::<Option<_>>()?;
    match parts[..] {
        [x, y, w, h] if w > 0 && h > 0 => Some((x, y, w as u32, h as u32)),
        _ => None,
    }
}

/// The letter on a media app's badge: its name's first letter or digit, upper-cased.
pub fn badge_letter(name: &str) -> String {
    name.chars().find(|c| c.is_alphanumeric()).map_or_else(|| "?".to_string(), |c| c.to_uppercase().collect())
}

/// The badge colour of a media app in the settings list (notes §2.1).
pub fn app_badge(app_id: &str) -> [u8; 3] {
    let id = app_id.to_ascii_lowercase();
    let table: [(&str, [u8; 3]); 8] = [
        ("spotify", [0x1D, 0xB9, 0x54]),
        ("youtube", [0xFF, 0x00, 0x33]),
        ("brave", [0xFB, 0x54, 0x2B]),
        ("discord", [0x58, 0x65, 0xF2]),
        ("chrome", [0x42, 0x85, 0xF4]),
        ("msedge", [0x0C, 0x59, 0xA4]),
        ("firefox", [0xFF, 0x71, 0x39]),
        // Firefox's media sessions come with this id.
        ("308046b0af4a39cb", [0xFF, 0x71, 0x39]),
    ];
    table.iter().find(|(k, _)| id.contains(k)).map_or([0x8A, 0x93, 0xB4], |(_, c)| *c)
}

/// A steady, never-dark colour for a team without colours (from its id).
pub fn stand_in_colour(id: &str) -> [u8; 3] {
    let hash = id.bytes().fold(0x811C_9DC5u32, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193));
    let hue = (hash % 360) as f32;
    let (s, v) = (0.55f32, 0.78f32);
    let c = v * s;
    let x = c * (1.0 - ((hue / 60.0) % 2.0 - 1.0).abs());
    let (r, g, b) = match (hue / 60.0) as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    [((r + m) * 255.0) as u8, ((g + m) * 255.0) as u8, ((b + m) * 255.0) as u8]
}

/// The Galaxy Buds page's device list: its labels, what each stands for (`None`: automatic) and
/// the one picked now.
#[derive(Debug, PartialEq)]
pub struct BudsChoices {
    pub labels: Vec<String>,
    pub values: Vec<Option<BudsDevice>>,
    pub current: usize,
}

/// "Otomatik", then the paired candidates (Samsung's service first; a name two of them share
/// gets its address's end), then the chosen pair when it's no longer paired.
pub fn buds_choices(paired: &[Paired], chosen: Option<&BudsDevice>) -> BudsChoices {
    let mut order: Vec<&Paired> = paired.iter().collect();
    order.sort_by_key(|p| !p.samsung);
    let mut labels = vec!["Automatic".to_string()];
    let mut values = vec![None];
    for p in &order {
        let name = if p.name.trim().is_empty() { "Unnamed device" } else { p.name.trim() };
        let shared = order.iter().filter(|o| o.name.trim() == p.name.trim()).count() > 1;
        let end = &p.address[p.address.len().saturating_sub(5)..];
        labels.push(if shared { format!("{name} · {end}") } else { name.to_string() });
        values.push(Some(BudsDevice { address: p.address.clone(), name: p.name.clone() }));
    }
    let at = |c: &BudsDevice| values.iter().position(|v| v.as_ref().is_some_and(|v| v.address.eq_ignore_ascii_case(&c.address)));
    let current = match chosen {
        None => 0,
        Some(c) => match at(c) {
            Some(i) => i,
            None => {
                labels.push(crate::text::fill("{} · not paired", &[&c.name]));
                values.push(Some(c.clone()));
                values.len() - 1
            }
        },
    };
    BudsChoices { labels, values, current }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_marks_the_title() {
        let h = search("opacity").into_iter().find(|h| h.row == "pill-opacity").unwrap();
        assert_eq!(h.title, "Background opacity");
        assert_eq!((h.mark_start, h.mark_len), (11, 7), "the mark is on the title");
        assert!(h.path.starts_with("Appearance › "), "{}", h.path);
    }
    #[test]
    fn buds_choices_start_with_automatic_and_keep_a_lost_pick() {
        let p = |address: &str, name: &str, samsung| Paired { address: address.into(), name: name.into(), samsung };
        let all = [p("02:00:00:00:00:03", "HC-05", false), p("02:00:00:00:00:01", "Galaxy Buds2", true), p("02:00:00:00:00:02", "Galaxy Buds2", true), p("02:00:00:00:00:04", "", false)];
        let c = buds_choices(&all, None);
        assert_eq!(c.labels, ["Automatic", "Galaxy Buds2 · 00:01", "Galaxy Buds2 · 00:02", "HC-05", "Unnamed device"]);
        assert_eq!((c.current, &c.values[0]), (0, &None));
        assert_eq!(c.values[3], Some(BudsDevice { address: "02:00:00:00:00:03".into(), name: "HC-05".into() }));
        let chosen = BudsDevice { address: "02:00:00:00:00:02".into(), name: "Galaxy Buds2".into() };
        assert_eq!(buds_choices(&all, Some(&chosen)).current, 2);
        let lost = BudsDevice { address: "02:00:00:00:00:09".into(), name: "Old Buds".into() };
        let c = buds_choices(&all, Some(&lost));
        assert_eq!((c.labels.last().map(String::as_str), c.current, c.values.last()), (Some("Old Buds · not paired"), 5, Some(&Some(lost.clone()))));
    }

    #[test]
    fn search_finds_the_app_api() {
        for q in ["api", "notification", "20034", "developer"] {
            assert!(search(q).iter().any(|h| h.row == "api-on" && h.page == 21), "{q}");
        }
        assert!(search("allowed").iter().any(|h| h.row == "api-apps"));
        assert!(search("notifications").iter().any(|h| h.row == "api-on" && h.title == "App notifications"));
    }

    #[test]
    fn folding_ignores_case() {
        assert_eq!(fold("OPACITY"), "opacity");
        assert_eq!(fold("Blur"), fold("BLUR"));
    }

    #[test]
    fn search_finds_rows_by_title_description_and_keywords() {
        let hits = search("opac");
        assert_eq!(hits[0].title, "Background opacity");
        assert_eq!(hits[0].page, 0);
        assert_eq!((hits[0].mark_start, hits[0].mark_len), (11, 4));
        // A keyword only ("acrylic") still finds the row.
        assert!(search("acrylic").iter().any(|h| h.title == "Blur"));
        assert!(search("hotkey").iter().any(|h| h.title == "Picker shortcut"));
        assert!(search("").is_empty());
        assert!(search("zzzz").is_empty());
    }

    #[test]
    fn search_finds_the_games_and_screen_time() {
        let rows = |q: &str, page: u8| search(q).into_iter().filter(|h| h.page == page).map(|h| h.row).collect::<Vec<_>>();
        assert_eq!((PAGES[9], PAGES[10]), ("Games", "Digital Wellbeing"));
        assert!(rows("steam", 9).contains(&"games-steam"), "{:?}", rows("steam", 9));
        assert!(rows("fortnite", 9).contains(&"games-epic"), "{:?}", rows("fortnite", 9));
        assert!(rows("download", 9).contains(&"games-downloads"), "{:?}", rows("download", 9));
        assert!(rows("island", 9).contains(&"island-on"), "{:?}", rows("island", 9));
        assert!(rows("full screen", 9).contains(&"island-on"), "{:?}", rows("full screen", 9));
        assert!(rows("screen time", 10).contains(&"wellbeing-on"), "{:?}", rows("screen time", 10));
        assert!(rows("limit", 10).contains(&"wellbeing-limits"), "{:?}", rows("limit", 10));
        assert_eq!(LAST_PAGE, 25);
    }

    #[test]
    fn search_finds_whats_new() {
        for q in ["what's new", "whats new", "changelog"] {
            assert!(search(q).iter().any(|h| h.row == "whats-new" && PAGES[h.page as usize] == "About"), "{q}");
        }
    }

    #[test]
    fn search_finds_jira() {
        for (q, row) in [("jira", "jira-on"), ("ticket", "jira-on"), ("token", "jira-sign-in"), ("pomodoro", "jira-focus"), ("worklog", "jira-focus-log")] {
            assert!(search(q).iter().any(|h| h.row == row && PAGES[h.page as usize] == "Jira"), "{q}");
        }
    }

    #[test]
    fn search_finds_gmail() {
        for (q, row) in [("gmail", "mail-on"), ("e-mail", "mail-on"), ("app password", "mail-account"), ("promotions", "mail-primary")] {
            assert!(search(q).iter().any(|h| h.row == row && h.page == 14), "{q}");
        }
        assert_eq!(PAGES[14], "Gmail");
    }

    #[test]
    fn every_page_but_none_twice_is_found() {
        for (page, name) in PAGES.iter().enumerate() {
            assert!(INDEX.iter().any(|x| x.page as usize == page), "{name} has nothing to search for");
            assert_eq!(PAGES.iter().filter(|n| *n == name).count(), 1, "{name}");
        }
        for (q, page) in [("meeting", "Calendar"), ("shelf", "Files"), ("permission", "Claude Code"), ("spotify id", "Spotify"), ("remind", "Reminders"), ("headphones", "Headphones")] {
            assert!(search(q).iter().any(|h| PAGES[h.page as usize] == page), "{q}");
        }
    }

    #[test]
    fn search_finds_github() {
        for (q, row) in [("github", "github-on"), ("pull request", "github-reviews"), ("workflow", "github-builds"), ("repositories", "github-account")] {
            assert!(search(q).iter().any(|h| h.row == row && h.page == 15), "{q}");
        }
        assert_eq!(PAGES[15], "GitHub");
    }

    #[test]
    fn search_finds_gitlab() {
        for (q, row) in [("gitlab", "gitlab-on"), ("merge request", "gitlab-reviews"), ("pipeline", "gitlab-builds"), ("gitlab account", "gitlab-account")] {
            assert!(search(q).iter().any(|h| h.row == row && h.page == 25), "{q}");
        }
        assert_eq!(PAGES[crate::activities::gitlab::SETTINGS_PAGE as usize], "GitLab");
    }

    #[test]
    fn search_finds_sakinah() {
        for (q, row) in [("prayer", "sakinah-on"), ("adhan", "sakinah-pause"), ("اذكار", "sakinah-adhkar"), ("dhikr", "sakinah-dhikr"), ("صلاة", "sakinah-on"), ("arabic", "sakinah-language"), ("hanafi", "sakinah-method"), ("hadith", "sakinah-reminders")] {
            assert!(search(q).iter().any(|h| h.row == row && h.page == 12), "{q}");
        }
        assert_eq!(PAGES[12], "Sakinah");
    }

    #[test]
    fn search_finds_the_feature_switches() {
        for q in ["features", "disable", "turn", "everything"] {
            assert!(search(q).iter().any(|h| h.row == "features" && h.page == 11), "{q}");
        }
        for (q, row) in [("spotify", "spotify-on"), ("shelf", "shelf-on"), ("ask claude", "question-on"), ("remind", "reminders-on"), ("weather", "weather-on")] {
            assert!(search(q).iter().any(|h| h.row == row), "{q}");
        }
    }

    #[test]
    fn search_finds_the_wallpaper_accent() {
        for q in ["wallpaper", "palette", "background", "desktop"] {
            assert!(search(q).iter().any(|h| h.row == "wallpaper-accent" && h.page == 0), "{q}");
        }
    }

    #[test]
    fn search_ranks_title_starts_first() {
        let hits = search("card");
        assert!(hits[0].title.to_lowercase().starts_with("card"), "{:?}", hits[0].title);
        assert_eq!(hits[0].path, format!("{} › {}", PAGES[hits[0].page as usize], hits[0].section));
    }

    #[test]
    fn search_finds_the_system_settings() {
        let rows = |q: &str, page: u8| search(q).into_iter().filter(|h| h.page == page).map(|h| h.row).collect::<Vec<_>>();
        assert_eq!(PAGES.get(8), Some(&"System"));
        assert!(rows("charging", 8).contains(&"power-moment"), "{:?}", rows("charging", 8));
        assert!(rows("battery", 8).contains(&"power-low"), "{:?}", rows("battery", 8));
        assert!(rows("volume", 8).contains(&"volume-moment"), "{:?}", rows("volume", 8));
        assert!(rows("microphone", 8).contains(&"privacy-on"), "{:?}", rows("microphone", 8));
        assert!(rows("camera", 8).contains(&"privacy-on"), "{:?}", rows("camera", 8));
        assert!(rows("headphones", 22).contains(&"headsets-on"), "{:?}", rows("headphones", 22));
        assert!(rows("claude", 19).contains(&"live-on"), "{:?}", rows("claude", 19));
        assert!(rows("script", 19).contains(&"live-on"), "{:?}", rows("script", 19));
        assert!(rows("lyrics", 2).contains(&"media-lyrics"), "{:?}", rows("lyrics", 2));
        assert!(rows("wave", 2).contains(&"media-waveform"), "{:?}", rows("wave", 2));
        // Every entry's page has a name (the hit's path is "System › Charging").
        assert!(INDEX.iter().all(|x| (x.page as usize) < PAGES.len()));
        assert_eq!(search("microphone")[0].path, "System › Microphone / camera");
    }

    #[test]
    fn search_finds_the_brief() {
        let rows = |q: &str| search(q).into_iter().filter(|h| h.page == 18).map(|h| h.row).collect::<Vec<_>>();
        for q in ["brief", "morning", "good morning", "summary"] {
            assert!(rows(q).contains(&"brief-morning"), "{q}: {:?}", rows(q));
        }
        assert!(rows("greeting").contains(&"brief-name"), "{:?}", rows("greeting"));
        assert_eq!(search("good morning")[0].path, "Now Brief › Now Brief");
    }

    #[test]
    fn search_finds_the_clock_and_weather() {
        let rows = |q: &str| search(q).into_iter().filter(|h| h.page == 17).map(|h| h.row).collect::<Vec<_>>();
        assert!(rows("clock").contains(&"idle-clock"), "{:?}", rows("clock"));
        assert!(rows("weather").contains(&"idle-clock"), "{:?}", rows("weather"));
        assert!(rows("city").contains(&"weather-city"), "{:?}", rows("city"));
        assert!(rows("temperature").contains(&"weather-city"), "{:?}", rows("temperature"));
        assert!(rows("rain").contains(&"rain-moment"), "{:?}", rows("rain"));
        assert!(rows("umbrella").contains(&"rain-moment"), "{:?}", rows("umbrella"));
        assert_eq!(search("city")[0].path, "Weather › Clock and weather");
        assert!(rows("effects").contains(&"weather-effects"), "{:?}", rows("effects"));
        for q in ["storm", "wind", "frost", "air quality", "warning"] {
            assert!(rows(q).contains(&"weather-alerts"), "{q}: {:?}", rows(q));
        }
        assert!(rows("snow").contains(&"weather-effects"), "{:?}", rows("snow"));
        assert!(rows("weather").contains(&"weather-in-stack"), "{:?}", rows("weather"));
    }
    #[test]
    fn exception_names_are_checked_and_get_exe() {
        let have = vec!["vlc.exe".to_string()];
        assert_eq!(exception_name("  mpv ", &have), Ok(Some("mpv.exe".into())));
        assert_eq!(exception_name("Game.EXE", &have), Ok(Some("Game.EXE".into())));
        assert_eq!(exception_name("   ", &have), Ok(None));
        assert_eq!(exception_name("VLC", &have), Err("vlc.exe is already on the list".into()));
        assert_eq!(exception_name("a/b.exe", &have), Err("Invalid name".into()));
    }

    #[test]
    fn presets_are_sorted_unique_in_range_and_at_most_six() {
        assert_eq!(tidy_presets(&[30, 5, 5, 0, 200, 1, 10, 15, 3, 45]), vec![1, 3, 5, 10, 15, 30]);
        assert_eq!(tidy_presets(&[]), vec![1, 3, 5, 10, 15, 30]);
        assert_eq!(tidy_presets(&[90, 7]), vec![7, 90]);
    }

    #[test]
    fn page_arg_parses() {
        let args = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(page_arg(&args(&["pebbly-settings.exe", "--page", "5"])), Some(5));
        assert_eq!(page_arg(&args(&["pebbly-settings.exe"])), None);
        assert_eq!(page_arg(&args(&["x", "--page", &(LAST_PAGE + 1).to_string()])), None, "no such page");
        assert_eq!(page_arg(&args(&["x", "--page", "ekin"])), None);
        assert_eq!(page_arg(&args(&["x", "--page"])), None);
    }

    #[test]
    fn at_arg_parses_a_window_rect() {
        let args = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(at_arg(&args(&["x", "--page", "7", "--at", "-1913,96,1408,1012"])), Some((-1913, 96, 1408, 1012)), "a monitor left of the main one");
        assert_eq!(at_arg(&args(&["x"])), None);
        assert_eq!(at_arg(&args(&["x", "--at", "10,20,0,500"])), None, "no size");
        assert_eq!(at_arg(&args(&["x", "--at", "10,20,30"])), None);
        assert_eq!(at_arg(&args(&["x", "--at", "10,20,30,40,50"])), None);
        assert_eq!(at_arg(&args(&["x", "--at", "a,b,c,d"])), None);
        assert_eq!(at_arg(&args(&["x", "--at"])), None);
    }

    #[test]
    fn badge_letter_is_the_first_letter_or_digit() {
        assert_eq!(badge_letter("Spotify"), "S");
        assert_eq!(badge_letter("youTube Music"), "Y");
        assert_eq!(badge_letter("  (beta) Brave"), "B");
        assert_eq!(badge_letter("7-Zip"), "7");
        assert_eq!(badge_letter("élan"), "É");
        assert_eq!(badge_letter(""), "?");
    }

    #[test]
    fn app_badges_by_app() {
        assert_eq!(app_badge("Spotify.exe"), [0x1D, 0xB9, 0x54]);
        assert_eq!(app_badge("com.github.th-ch.youtube-music"), [0xFF, 0x00, 0x33]);
        assert_eq!(app_badge("Brave"), [0xFB, 0x54, 0x2B]);
        assert_eq!(app_badge("MSEdge"), [0x0C, 0x59, 0xA4]);
        assert_eq!(app_badge("308046B0AF4A39CB"), [0xFF, 0x71, 0x39]);
        assert_eq!(app_badge("vlc.exe"), [0x8A, 0x93, 0xB4]);
    }

    #[test]
    fn team_stand_in_code_and_colours() {
        assert_eq!(team_code("Real Madrid", ""), "RM");
        assert_eq!(team_code("Liverpool", "LIV"), "LIV");
        assert_eq!(team_code("Beşiktaş", ""), "BEŞ");
        // No colours from ESPN: a steady colour from the id, never black.
        let (a, b) = (stand_in_colour("364"), stand_in_colour("364"));
        assert_eq!(a, b);
        assert_ne!(stand_in_colour("364"), stand_in_colour("102"));
        assert!(a.iter().any(|&c| c > 60));
    }
}
