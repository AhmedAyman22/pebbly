//! Everything the user can configure, stored as JSON in %APPDATA%\Pebbly\settings.json and
//! shared with the settings window (`pebbly-settings.exe`), which tells the app to reload.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Registered window message the settings window posts after saving.
pub const SETTINGS_CHANGED: &str = "Pebbly.SettingsChanged";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Hotkey {
    WinAltN,
    WinAltT,
    CtrlAltN,
    WinShiftN,
    Off,
}

/// The question card's shortcut.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuestionHotkey {
    WinAltC,
    WinShiftC,
    Off,
}

/// The reminder card's shortcut.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReminderHotkey {
    WinAltQ,
    CtrlAltQ,
    Off,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrayClick {
    Picker,
    Settings,
}

/// A set of the features' switches, picked from the tray. Each keeps its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Profile {
    /// The switches as the user set them, before any other profile.
    Mine,
    Work,
    Gaming,
    Minimal,
}

impl Profile {
    pub const ALL: [Profile; 4] = [Profile::Mine, Profile::Work, Profile::Gaming, Profile::Minimal];

    pub fn name(self) -> &'static str {
        match self {
            Profile::Mine => "My setup",
            Profile::Work => "Work",
            Profile::Gaming => "Gaming",
            Profile::Minimal => "Minimal",
        }
    }

    /// What it turns off of the user's own setup the first time it's picked. The screen time and
    /// the week's music only count in the background: a gap would spoil them, so they stay.
    fn turns_off(self) -> &'static [&'static str] {
        match self {
            Profile::Mine => &[],
            Profile::Work => &["match", "games_downloads", "games_playtime", "island", "lyrics"],
            Profile::Gaming => &["brief", "away", "weather", "shelf", "transfer", "question", "github", "gitlab", "jira"],
            Profile::Minimal => &[
                "spotify", "lyrics", "weather", "brief", "away", "match", "games_downloads", "games_playtime", "island", "shelf", "capture", "transfer", "question", "live", "github", "gitlab",
                "power", "buds", "headsets", "jira", "mail",
            ],
        }
    }
}

/// What can lead the pill, for the user's own order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PillGroup {
    Timer,
    Match,
    Meeting,
    Music,
    Live,
    Games,
    Files,
    Headphones,
    Privacy,
}

impl PillGroup {
    /// Close to the automatic order.
    pub const ALL: [PillGroup; 9] =
        [PillGroup::Timer, PillGroup::Match, PillGroup::Meeting, PillGroup::Music, PillGroup::Live, PillGroup::Games, PillGroup::Files, PillGroup::Headphones, PillGroup::Privacy];
}

/// The features' main switches by name, as a profile keeps them. App notifications aren't here:
/// only the user turns those on. A profile saved before a feature came leaves it as it is.
type Switch = (&'static str, fn(&mut Settings) -> &mut bool);
const SWITCHES: [Switch; 32] = [
    ("media", |s| &mut s.media_enabled),
    ("spotify", |s| &mut s.spotify_on),
    ("lyrics", |s| &mut s.media_lyrics),
    ("music_week", |s| &mut s.music_week),
    ("timer", |s| &mut s.timer_enabled),
    ("stopwatch", |s| &mut s.stopwatch_enabled),
    ("reminders", |s| &mut s.reminders_on),
    ("clock", |s| &mut s.idle_clock),
    ("weather", |s| &mut s.weather_on),
    ("brief", |s| &mut s.brief_morning),
    ("away", |s| &mut s.away_summary),
    ("match", |s| &mut s.match_enabled),
    ("games_downloads", |s| &mut s.games_downloads),
    ("games_playtime", |s| &mut s.games_playtime),
    ("island", |s| &mut s.island_on),
    ("shelf", |s| &mut s.shelf_on),
    ("capture", |s| &mut s.capture_moment),
    ("transfer", |s| &mut s.transfer_on),
    ("question", |s| &mut s.question_on),
    ("live", |s| &mut s.live_enabled),
    ("github", |s| &mut s.github_on),
    ("gitlab", |s| &mut s.gitlab_on),
    ("volume", |s| &mut s.volume_moment),
    ("power", |s| &mut s.power_moment),
    ("privacy", |s| &mut s.privacy_on),
    ("buds", |s| &mut s.buds_enabled),
    ("headsets", |s| &mut s.headsets_on),
    ("wellbeing", |s| &mut s.wellbeing_on),
    ("sakinah", |s| &mut s.sakinah_on),
    ("calendar", |s| &mut s.calendar_on),
    ("jira", |s| &mut s.jira_on),
    ("mail", |s| &mut s.mail_on),
];

/// What a long press on the Buds does when their touch and hold is the PC's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BudsPcAction {
    #[default]
    MicMute,
    PlayPause,
    Next,
    Screenshot,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PillSize {
    Compact,
    Standard,
    Large,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CardSize {
    Compact,
    Large,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnimationSpeed {
    Off,
    Slow,
    Normal,
    Fast,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Marquee {
    /// Once per track and while hovered (v1).
    ChangeHover,
    Hover,
    Off,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    System,
    Dark,
    Light,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PillButtons {
    All,
    Play,
    None,
}

/// Sakinah's language: its pills, cards and texts (the rest of Pebbly is in English).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SakinahLanguage {
    #[default]
    English,
    Arabic,
}

/// Whose angles the prayer times are worked out with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrayerMethod {
    /// The country's own (activities::sakinah::method_for).
    #[default]
    Auto,
    MuslimWorldLeague,
    Egyptian,
    UmmAlQura,
    Karachi,
    Dubai,
    Kuwait,
    Qatar,
    Singapore,
    Turkey,
    NorthAmerica,
    Tehran,
}

/// What the prayer card quotes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrayerText {
    #[default]
    Both,
    Quran,
    Hadith,
    None,
}

/// How often a short dhikr shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DhikrPace {
    /// Every three hours.
    #[default]
    Light,
    /// Every hour.
    Moderate,
    /// Every half hour.
    Frequent,
}

impl DhikrPace {
    pub fn minutes(self) -> u32 {
        match self {
            DhikrPace::Light => 180,
            DhikrPace::Moderate => 60,
            DhikrPace::Frequent => 30,
        }
    }
}

/// A place picked for the weather (Open-Meteo's geocoding).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WeatherCity {
    pub name: String,
    pub country: String,
    pub lat: f64,
    pub lon: f64,
}

/// A calendar added in the settings. `link` is its private address, encrypted for this Windows
/// account (calendar_worker::seal): whoever has it can read the calendar.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CalendarLink {
    pub name: String,
    pub link: String,
}

/// The Buds chosen in the settings: their Bluetooth address ("A1:B2:C3:D4:E5:F6"; a name can
/// change on the phone) and the name they had, shown while they aren't paired.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BudsDevice {
    pub address: String,
    pub name: String,
}

/// A daily limit for an app (its exe's file name): crossing it shows a moment.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppLimit {
    pub exe: String,
    pub minutes: u32,
}

/// The user's answer to an app that asked to show notifications (the API): the name it gave
/// and the exe it ran from (the full path), both, since a name alone can be anyone's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiApp {
    pub name: String,
    pub exe: String,
    pub allowed: bool,
}

/// A team whose matches come to Pebbly (ESPN team id, its display name and its league
/// slug, which the settings window shows under the name).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FollowedTeam {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub league: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    // Ana sayfa
    pub enabled: bool,
    // General
    pub autostart: bool,
    pub hotkey_picker: Hotkey,
    /// Opens the question card (a quick question to Claude Code).
    pub hotkey_question: QuestionHotkey,
    /// Ask Claude: off, neither the shortcut nor Ctrl and a click on the pill opens it.
    pub question_on: bool,
    /// Typed reminders ("call Omar at 5"); off, the ones waiting are kept but don't ring.
    pub reminders_on: bool,
    /// Opens the card a reminder is typed into.
    pub hotkey_reminder: ReminderHotkey,
    pub tray_left_click: TrayClick,
    pub card_close_on_leave: bool,
    pub card_leave_close_ms: u32,
    /// The profile in use, and the switches each one had when it was left.
    pub profile: Profile,
    pub profile_switches: BTreeMap<Profile, BTreeMap<String, bool>>,
    /// Quiet hours: no moments, cards opening by themselves or sounds, from and to these minutes
    /// of the day (local time; past midnight when `from` is later).
    pub quiet_on: bool,
    pub quiet_from_min: u32,
    pub quiet_to_min: u32,
    /// A timer still rings then: the user started it.
    pub quiet_timer: bool,
    /// Sakinah's prayer reminders come in the quiet hours too: Fajr is often in them.
    pub quiet_prayer: bool,
    // Appearance
    /// Moves the pill (and its cards) right (+) or left (−) of where v1 puts it.
    pub pill_offset_dip: i32,
    pub pill_size: PillSize,
    pub pill_opacity_pct: u8,
    pub pill_slivers: bool,
    /// The user's own order of what leads the pill, instead of the automatic one.
    pub pill_order_on: bool,
    pub pill_order: Vec<PillGroup>,
    pub card_size: CardSize,
    pub card_blur: bool,
    pub material_darkness_pct: u8,
    pub material_saturation_pct: u16,
    pub accent_color: String,
    /// The accent comes from the wallpaper (One UI's palette); `accent_color` when it has none.
    pub accent_from_wallpaper: bool,
    pub use_cover_color: bool,
    pub animation_speed: AnimationSpeed,
    pub marquee: Marquee,
    pub marquee_speed_dip_s: u8,
    pub settings_theme: Theme,
    // Etkinlikler
    pub media_enabled: bool,
    /// The user's own Spotify app (its client ID); empty: the one Pebbly ships with.
    pub spotify_client_id: String,
    pub timer_enabled: bool,
    pub stopwatch_enabled: bool,
    pub buds_enabled: bool,
    pub match_enabled: bool,
    pub wheel_switches_activity: bool,
    pub keep_user_front: bool,
    // Media
    pub media_hidden_apps: Vec<String>,
    /// 0 = paused media stays until the player closes.
    pub media_paused_keep_min: u32,
    pub media_middle_click: bool,
    pub media_pill_buttons: PillButtons,
    pub media_pill_artist: bool,
    pub media_card_wave: bool,
    /// Synced lyrics on the media card (from lrclib.net).
    pub media_lyrics: bool,
    /// ...and the line on in the pill, in the title's place.
    pub media_pill_lyrics: bool,
    /// Bars in the media pill that move with the sound.
    pub media_waveform: bool,
    /// What Pebbly does through Spotify's own Web API (the heart, the queue, the volume, shuffle and
    /// repeat); off, Spotify is a player like any other and nothing asks it to sign in.
    pub spotify_on: bool,
    pub output_hidden_devices: Vec<String>,
    // Timer and stopwatch
    /// A sound in C:\Windows\Media without ".wav", or "none".
    pub timer_sound: String,
    pub timer_done_open_card: bool,
    pub timer_add_minutes: u32,
    pub timer_presets_min: Vec<u32>,
    pub stopwatch_tenths: bool,
    // Galaxy Buds
    pub buds_low_battery_pct: u8,
    pub buds_front_on_connect_s: u32,
    pub buds_show_case: bool,
    /// Taking a bud out pauses the music; putting it back plays it again.
    pub buds_ear_pause: bool,
    /// The pair to use (`None`: whichever paired Buds connect).
    pub buds_device: Option<BudsDevice>,
    /// A long press on the Buds when the card set touch and hold to "Bilgisayarda".
    pub buds_pc_action: BudsPcAction,
    /// Opening the case while the Buds aren't connected here offers to connect them.
    pub buds_offer: bool,
    /// The model id (with its colour) of the Buds last connected: the offer draws them before
    /// they connect.
    pub buds_model: Option<u16>,
    // Live match
    pub match_teams: Vec<FollowedTeam>,
    pub match_show_before_min: u32,
    pub match_keep_after_min: u32,
    pub match_opponent_moment: bool,
    /// Played when a followed team scores ("none": silent).
    pub match_goal_sound: String,
    // System
    /// The pill shows the level for a moment when the volume changes.
    pub volume_moment: bool,
    /// The pill shows the battery for a moment on plug-in and when it runs low.
    pub power_moment: bool,
    pub power_low_pct: u8,
    /// An app using the microphone or the camera shows in the pill.
    pub privacy_on: bool,
    /// Battery of Bluetooth headsets other than the Galaxy Buds.
    pub headsets_on: bool,
    /// With nothing else on, the pill shows the clock and the weather instead of hiding.
    pub idle_clock: bool,
    /// The weather at all; off, neither a forecast nor the location is asked for.
    pub weather_on: bool,
    /// The weather's city (`None`: where the PC is, or the clock alone).
    pub weather_city: Option<WeatherCity>,
    /// Without a city: the weather where the PC is (Windows' location service).
    pub weather_locate: bool,
    /// The weather waits at the back of the stack while other things are on.
    pub weather_in_stack: bool,
    /// Snow, rain, sun and stars moving behind the weather.
    pub weather_effects: bool,
    /// Now Brief opens by itself on the day's first unlock.
    pub brief_morning: bool,
    /// The greeting's name; empty: the Windows account's.
    pub brief_name: String,
    /// Back from a lock: what happened meanwhile, a moment in the pill and a list.
    pub away_summary: bool,
    /// Rain or snow about to start in that city shows for a moment.
    pub rain_moment: bool,
    /// Thunder, gales, heat, frost and bad air there show for a moment (and on the weather card).
    pub weather_alerts: bool,
    /// Live activities other programs send (`pebbly.exe push`, Claude Code's hooks).
    pub live_enabled: bool,
    /// A new screenshot (ShareX, Windows' Screenshots folder) shows in the pill for a moment.
    pub capture_moment: bool,
    /// Files dropped on the pill wait on the shelf; off, the pill takes no drops.
    pub shelf_on: bool,
    /// A new screenshot goes onto the shelf (while it's on).
    pub capture_to_shelf: bool,
    /// Explorer copying, moving or deleting shows in the pill with its progress.
    pub transfer_on: bool,
    /// Claude's permission requests get "Allow" / "Deny" on its card.
    pub claude_ask: bool,
    /// Other apps may ask to show notifications over loopback HTTP (DOCS.md); off until the
    /// user turns it on, in the setup or here: nothing listens before.
    pub api_enabled: bool,
    /// The user's answers to the apps that asked, newest last.
    pub api_apps: Vec<ApiApp>,
    /// GitHub alerts, once the user has signed in there (nothing asks GitHub before).
    pub github_on: bool,
    /// A review requested from the user.
    pub github_reviews: bool,
    /// Their builds (GitHub Actions) that failed...
    pub github_builds: bool,
    /// ...and those that passed.
    pub github_passed: bool,
    /// GitLab alerts, the same way: a review requested, the user's pipelines that failed, and
    /// those that passed.
    pub gitlab_on: bool,
    pub gitlab_reviews: bool,
    pub gitlab_builds: bool,
    pub gitlab_passed: bool,
    // Oyunlar
    /// Steam's games (downloads, play) from its registry key and files.
    pub games_steam: bool,
    /// The new Epic Games launcher's games, from its folder.
    pub games_epic: bool,
    /// A download or an update shows in the pill, and "Updated" when done.
    pub games_downloads: bool,
    /// A game running (not fullscreen) shows in the pill, and how long it was played when it ends.
    pub games_playtime: bool,
    /// While a fullscreen app hides the pill, what can't wait comes down from the top of the
    /// screen for a few seconds (the in-game island).
    pub island_on: bool,
    // Dijital Denge
    /// The time each app is in front is counted (kept on this PC, a week).
    pub wellbeing_on: bool,
    /// Now Brief has a screen time row.
    pub wellbeing_in_brief: bool,
    /// An app past its limit shows a moment.
    pub wellbeing_limit_moments: bool,
    /// What plays is counted (kept on this PC, a week) for the week's music.
    pub music_week: bool,
    pub wellbeing_limits: Vec<AppLimit>,
    /// How long the hook waits for the card's answer before Claude's own dialog takes over (10–300 s).
    pub claude_ask_wait_s: u32,
    // Sakinah
    /// The Muslim companion; nobody gets it without turning it on.
    pub sakinah_on: bool,
    pub sakinah_language: SakinahLanguage,
    /// Without a city: the prayer times where the PC is (Windows' location service).
    pub sakinah_locate: bool,
    /// The prayer times' own city, apart from the weather's.
    pub sakinah_city: Option<WeatherCity>,
    pub sakinah_method: PrayerMethod,
    /// Asr when a shadow is twice its object's length, not once.
    pub sakinah_hanafi_asr: bool,
    /// Minutes added to Fajr, Dhuhr, Asr, Maghrib and Isha, to match a local mosque.
    pub sakinah_adjust_min: [i32; 5],
    /// A reminder as each prayer's time comes in, for these prayers.
    pub sakinah_reminders: bool,
    pub sakinah_prayers: [bool; 5],
    pub sakinah_text: PrayerText,
    /// The reminder's card goes back into the pill after this long.
    pub sakinah_card_s: u32,
    /// A sound in C:\Windows\Media without ".wav", "file" (the user's own), or "none".
    pub sakinah_sound: String,
    /// The user's own sound: an adhan they have.
    pub sakinah_sound_file: String,
    /// Over a fullscreen app the reminder comes down on the island.
    pub sakinah_fullscreen: bool,
    /// Whatever plays pauses as a prayer's time comes in.
    pub sakinah_pause_media: bool,
    /// A heads-up before each prayer.
    pub sakinah_before: bool,
    /// The next prayer and the time left, in the pill.
    pub sakinah_countdown: bool,
    /// ...all day, not only shortly before the prayer.
    pub sakinah_countdown_always: bool,
    /// How long before a prayer the heads-up and the countdown come.
    pub sakinah_before_min: u32,
    /// Now Brief has the day's prayer times.
    pub sakinah_in_brief: bool,
    // The next meeting
    /// Its countdown and card, from these calendars; off, none of them is asked.
    pub calendar_on: bool,
    pub calendars: Vec<CalendarLink>,
    /// The countdown shows this many minutes before a meeting.
    pub calendar_show_min: u32,
    /// The heads-up comes this many minutes before (0: none).
    pub calendar_before_min: u32,
    /// The card opens a minute before the start.
    pub calendar_open_card: bool,
    /// Meetings without a join link are passed over.
    pub calendar_links_only: bool,
    /// Now Brief has a row for the day's meetings.
    pub calendar_in_brief: bool,
    // Jira
    /// Jira at all; off, nothing is asked of it.
    pub jira_on: bool,
    /// The task being worked on (or "pick a task") waits in the pill.
    pub jira_pill: bool,
    /// Focus sessions: a countdown on the task being worked on.
    pub jira_focus: bool,
    pub jira_focus_min: u32,
    /// A session's time goes into the task's work log.
    pub jira_focus_log: bool,
    /// Now Brief has a row for the open tasks.
    pub jira_in_brief: bool,
    /// When the settings window last signed in (UTC seconds), 0 signed out: the app looks again
    /// when it changes. The sign-in itself is in jira_worker's encrypted file, never here.
    pub jira_signed_in: i64,
    // Gmail
    /// New mail in the pill; nobody gets it without signing in.
    pub mail_on: bool,
    /// The account signed in, "" for none (its app password is in mail.bin, encrypted).
    pub mail_address: String,
    /// Only the inbox's Primary tab: no promotions, social or updates.
    pub mail_primary: bool,
    /// The pill says who wrote and the subject; off, only that there is new mail.
    pub mail_details: bool,
    /// Now Brief has a row for the unread mail.
    pub mail_in_brief: bool,
    /// A sound in C:\Windows\Media without ".wav", or "none".
    pub mail_sound: String,
    /// The morning's adhkar, this many minutes after Fajr comes in, and the evening's after Asr.
    pub sakinah_morning: bool,
    pub sakinah_morning_min: u32,
    pub sakinah_evening: bool,
    pub sakinah_evening_min: u32,
    /// A short dhikr in the pill now and then.
    pub sakinah_dhikr: bool,
    pub sakinah_dhikr_pace: DhikrPace,
    // About
    /// Ask GitHub once a day whether a newer release is out.
    pub update_check: bool,
    // Tam screen
    pub fullscreen_hide: bool,
    /// Executable names (e.g. "vlc.exe") that never count as fullscreen.
    pub fullscreen_exceptions: Vec<String>,
    // Hidden: the settings window's last position and size (x, y, w, h), its last page and
    // whether its preview strip was collapsed.
    pub settings_window: Option<(i32, i32, i32, i32)>,
    pub settings_page: u8,
    pub settings_preview_collapsed: bool,
}

impl Default for Settings {
    /// Exactly v1's behaviour.
    fn default() -> Self {
        Settings {
            enabled: true,
            autostart: true,
            hotkey_picker: Hotkey::WinAltN,
            hotkey_question: QuestionHotkey::WinAltC,
            question_on: true,
            reminders_on: true,
            hotkey_reminder: ReminderHotkey::WinAltQ,
            tray_left_click: TrayClick::Picker,
            card_close_on_leave: true,
            card_leave_close_ms: 600,
            profile: Profile::Mine,
            profile_switches: BTreeMap::new(),
            quiet_on: false,
            quiet_from_min: 22 * 60,
            quiet_to_min: 7 * 60,
            quiet_timer: true,
            quiet_prayer: true,
            pill_offset_dip: 0,
            pill_size: PillSize::Standard,
            pill_opacity_pct: 92,
            pill_slivers: true,
            pill_order_on: false,
            pill_order: PillGroup::ALL.to_vec(),
            card_size: CardSize::Large,
            card_blur: true,
            material_darkness_pct: 35,
            material_saturation_pct: 200,
            accent_color: "#5D57D2".into(),
            accent_from_wallpaper: true,
            use_cover_color: true,
            animation_speed: AnimationSpeed::Normal,
            marquee: Marquee::ChangeHover,
            marquee_speed_dip_s: 30,
            settings_theme: Theme::System,
            media_enabled: true,
            spotify_client_id: String::new(),
            timer_enabled: true,
            stopwatch_enabled: true,
            buds_enabled: true,
            match_enabled: true,
            wheel_switches_activity: true,
            keep_user_front: true,
            media_hidden_apps: Vec::new(),
            media_paused_keep_min: 10,
            media_middle_click: true,
            media_pill_buttons: PillButtons::All,
            media_pill_artist: true,
            media_card_wave: true,
            media_lyrics: true,
            media_pill_lyrics: true,
            media_waveform: true,
            spotify_on: true,
            output_hidden_devices: Vec::new(),
            timer_sound: "Alarm01".into(),
            timer_done_open_card: true,
            timer_add_minutes: 1,
            timer_presets_min: vec![1, 3, 5, 10, 15, 30],
            stopwatch_tenths: true,
            buds_low_battery_pct: 15,
            buds_front_on_connect_s: 5,
            buds_show_case: true,
            buds_ear_pause: true,
            buds_device: None,
            buds_pc_action: BudsPcAction::MicMute,
            buds_offer: true,
            buds_model: None,
            match_teams: Vec::new(),
            match_show_before_min: 60,
            match_keep_after_min: 30,
            match_opponent_moment: true,
            match_goal_sound: "tada".into(),
            volume_moment: true,
            power_moment: true,
            power_low_pct: 15,
            privacy_on: true,
            headsets_on: true,
            idle_clock: true,
            weather_on: true,
            weather_city: None,
            weather_locate: true,
            weather_in_stack: true,
            weather_effects: true,
            brief_morning: true,
            brief_name: String::new(),
            away_summary: true,
            rain_moment: true,
            weather_alerts: true,
            live_enabled: true,
            capture_moment: true,
            shelf_on: true,
            capture_to_shelf: true,
            transfer_on: true,
            claude_ask: true,
            api_enabled: false,
            github_on: true,
            github_reviews: true,
            github_builds: true,
            github_passed: true,
            gitlab_on: true,
            gitlab_reviews: true,
            gitlab_builds: true,
            gitlab_passed: true,
            api_apps: Vec::new(),
            claude_ask_wait_s: 60,
            games_steam: true,
            games_epic: true,
            games_downloads: true,
            games_playtime: true,
            island_on: true,
            wellbeing_on: true,
            wellbeing_in_brief: true,
            wellbeing_limit_moments: true,
            music_week: true,
            wellbeing_limits: Vec::new(),
            sakinah_on: false,
            sakinah_language: SakinahLanguage::English,
            sakinah_locate: true,
            sakinah_city: None,
            sakinah_method: PrayerMethod::Auto,
            sakinah_hanafi_asr: false,
            sakinah_adjust_min: [0; 5],
            sakinah_reminders: true,
            sakinah_prayers: [true; 5],
            sakinah_text: PrayerText::Both,
            sakinah_card_s: 20,
            sakinah_sound: "none".into(),
            sakinah_sound_file: String::new(),
            sakinah_fullscreen: true,
            sakinah_pause_media: true,
            sakinah_before: true,
            sakinah_countdown: true,
            sakinah_countdown_always: false,
            sakinah_before_min: 10,
            sakinah_in_brief: true,
            calendar_on: false,
            calendars: Vec::new(),
            calendar_show_min: 30,
            calendar_before_min: 5,
            calendar_open_card: true,
            calendar_links_only: false,
            calendar_in_brief: true,
            jira_on: false,
            jira_pill: true,
            jira_focus: true,
            jira_focus_min: 25,
            jira_focus_log: true,
            jira_in_brief: true,
            jira_signed_in: 0,
            mail_on: false,
            mail_address: String::new(),
            mail_primary: false,
            mail_details: true,
            mail_in_brief: true,
            mail_sound: "none".into(),
            sakinah_morning: true,
            sakinah_morning_min: 15,
            sakinah_evening: true,
            sakinah_evening_min: 15,
            sakinah_dhikr: true,
            sakinah_dhikr_pace: DhikrPace::Light,
            update_check: true,
            fullscreen_hide: true,
            fullscreen_exceptions: Vec::new(),
            settings_window: None,
            settings_page: 0,
            settings_preview_collapsed: false,
        }
    }
}

impl Settings {
    /// Values pulled into their allowed ranges (a hand-edited file can hold anything).
    pub fn sanitized(mut self) -> Self {
        self.brief_name = self.brief_name.trim().chars().take(24).collect::<String>().trim_end().to_string();
        self.spotify_client_id = parse_spotify_id(&self.spotify_client_id).unwrap_or_default();
        self.card_leave_close_ms = self.card_leave_close_ms.clamp(200, 3000);
        self.claude_ask_wait_s = self.claude_ask_wait_s.clamp(10, 300);
        self.quiet_from_min %= 24 * 60;
        self.quiet_to_min %= 24 * 60;
        // Every group once: the ones a hand edit left out go last.
        let mut order: Vec<PillGroup> = Vec::new();
        for g in self.pill_order.iter().copied().chain(PillGroup::ALL) {
            if !order.contains(&g) {
                order.push(g);
            }
        }
        self.pill_order = order;
        self.pill_offset_dip = self.pill_offset_dip.clamp(-200, 200);
        self.pill_opacity_pct = self.pill_opacity_pct.clamp(70, 100);
        self.material_darkness_pct = self.material_darkness_pct.clamp(10, 60);
        self.material_saturation_pct = self.material_saturation_pct.clamp(100, 250);
        self.marquee_speed_dip_s = self.marquee_speed_dip_s.clamp(15, 60);
        if parse_hex(&self.accent_color).is_none() {
            self.accent_color = Settings::default().accent_color;
        }
        self.media_paused_keep_min = self.media_paused_keep_min.min(24 * 60);
        self.timer_add_minutes = self.timer_add_minutes.clamp(1, 60);
        self.timer_presets_min = self.timer_presets_min.iter().map(|m| (*m).clamp(1, 180)).take(6).collect();
        if self.timer_presets_min.is_empty() {
            self.timer_presets_min = Settings::default().timer_presets_min;
        }
        self.buds_low_battery_pct = self.buds_low_battery_pct.clamp(5, 50);
        self.buds_front_on_connect_s = self.buds_front_on_connect_s.min(60);
        self.match_show_before_min = self.match_show_before_min.min(180);
        self.match_keep_after_min = self.match_keep_after_min.min(120);
        self.power_low_pct = self.power_low_pct.clamp(5, 50);
        self.sakinah_adjust_min = self.sakinah_adjust_min.map(|m| m.clamp(-30, 30));
        self.sakinah_card_s = self.sakinah_card_s.clamp(5, 300);
        self.sakinah_before_min = self.sakinah_before_min.clamp(1, 60);
        self.jira_focus_min = self.jira_focus_min.clamp(5, 180);
        self.calendar_show_min = self.calendar_show_min.clamp(5, 12 * 60);
        self.calendar_before_min = self.calendar_before_min.min(60);
        self.calendars.retain(|c| !c.link.is_empty());
        self.calendars.truncate(8);
        self.sakinah_morning_min = self.sakinah_morning_min.min(120);
        self.sakinah_evening_min = self.sakinah_evening_min.min(120);
        self.wellbeing_limits.retain(|l| l.minutes > 0 && !l.exe.trim().is_empty());
        for l in &mut self.wellbeing_limits {
            l.minutes = l.minutes.min(24 * 60);
        }
        // One answer per app (name and exe; Windows paths ignore case), the last one given.
        let mut apps: Vec<ApiApp> = Vec::new();
        for a in std::mem::take(&mut self.api_apps) {
            let (name, exe) = (a.name.trim().to_string(), a.exe.trim().to_string());
            if name.is_empty() || exe.is_empty() {
                continue;
            }
            apps.retain(|b| !(b.name == name && b.exe.to_lowercase() == exe.to_lowercase()));
            apps.push(ApiApp { name, exe, allowed: a.allowed });
        }
        let extra = apps.len().saturating_sub(64);
        self.api_apps = apps.split_off(extra);
        if self.settings_page > crate::settings_ui::LAST_PAGE {
            self.settings_page = 0;
        }
        self
    }

    /// Whether `minute` of the day is in the quiet hours.
    pub fn quiet_at(&self, minute: u32) -> bool {
        let (from, to) = (self.quiet_from_min, self.quiet_to_min);
        self.quiet_on && if from <= to { (from..to).contains(&minute) } else { minute >= from || minute < to }
    }

    /// The features' switches as they are now.
    pub fn switches(&self) -> BTreeMap<String, bool> {
        let mut s = self.clone();
        SWITCHES.iter().map(|(name, of)| (name.to_string(), *of(&mut s))).collect()
    }

    /// Leaves the profile in use (which keeps its switches) for `to`: its switches as it was last
    /// left, or the first time, the user's own setup with a few features off. So a profile never
    /// turns on something the user had turned off.
    pub fn switch_profile(&mut self, to: Profile) {
        if to == self.profile {
            return;
        }
        self.profile_switches.insert(self.profile, self.switches());
        let set = self.profile_switches.get(&to).cloned().unwrap_or_else(|| {
            let mut mine = self.profile_switches.get(&Profile::Mine).cloned().unwrap_or_else(|| self.switches());
            for name in to.turns_off() {
                mine.insert(name.to_string(), false);
            }
            mine
        });
        for (name, of) in SWITCHES {
            if let Some(on) = set.get(name) {
                *of(self) = *on;
            }
        }
        self.profile = to;
    }

    /// The question card's shortcut, none while Ask Claude is off.
    pub fn question_key(&self) -> QuestionHotkey {
        if self.question_on { self.hotkey_question } else { QuestionHotkey::Off }
    }

    /// The reminder card's shortcut, none while reminders are off.
    pub fn reminder_key(&self) -> ReminderHotkey {
        if self.reminders_on { self.hotkey_reminder } else { ReminderHotkey::Off }
    }

    /// The timer/stopwatch/picker accent as RGB.
    pub fn accent(&self) -> (u8, u8, u8) {
        parse_hex(&self.accent_color).unwrap_or((0x5D, 0x57, 0xD2))
    }
}

/// Timer presets from the settings window's text box ("1, 3, 5"): numbers anywhere, 1–180 each,
/// at most six; nothing usable → the defaults.
pub fn parse_presets(text: &str) -> Vec<u32> {
    let mins: Vec<u32> = text
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter_map(|t| t.parse::<u32>().ok())
        .map(|m| m.clamp(1, 180))
        .take(6)
        .collect();
    if mins.is_empty() { Settings::default().timer_presets_min } else { mins }
}

pub fn format_presets(mins: &[u32]) -> String {
    mins.iter().map(|m| m.to_string()).collect::<Vec<_>>().join(", ")
}

/// A Spotify client ID as typed or pasted: 32 letters and digits, or nothing (the shared one).
/// `None` for anything else.
pub fn parse_spotify_id(text: &str) -> Option<String> {
    let id = text.trim();
    (id.is_empty() || (id.len() == 32 && id.bytes().all(|b| b.is_ascii_alphanumeric()))).then(|| id.to_string())
}

/// "#RRGGBB" or "RRGGBB".
pub fn parse_hex(s: &str) -> Option<(u8, u8, u8)> {
    let h = s.trim().trim_start_matches('#');
    if h.len() != 6 || !h.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
    Some((byte(0)?, byte(2)?, byte(4)?))
}

/// Settings from JSON text: unknown keys are ignored, a key with a bad value keeps its default,
/// and everything is clamped to its range.
pub fn parse(text: &str) -> Settings {
    let Ok(value) = serde_json::from_str::<Value>(text) else { return Settings::default() };
    from_value(value).sanitized()
}

fn from_value(value: Value) -> Settings {
    if let Ok(s) = serde_json::from_value::<Settings>(value.clone()) {
        return s;
    }
    let Value::Object(given) = value else { return Settings::default() };
    let Ok(Value::Object(mut merged)) = serde_json::to_value(Settings::default()) else { return Settings::default() };
    for (key, v) in given {
        let mut trial = merged.clone();
        trial.insert(key, v);
        if serde_json::from_value::<Settings>(Value::Object(trial.clone())).is_ok() {
            merged = trial;
        }
    }
    serde_json::from_value(Value::Object(merged)).unwrap_or_default()
}

pub fn settings_path() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join(crate::DIR).join("settings.json")
}

/// Missing file → defaults; unreadable JSON → defaults, and the file is kept as `settings.json.bad`.
/// A UTF-8 BOM (PowerShell 5's `-Encoding UTF8`) is fine.
pub fn load_from(path: &Path) -> Settings {
    let Ok(text) = std::fs::read_to_string(path) else { return Settings::default() };
    let text = text.trim_start_matches('\u{feff}');
    if serde_json::from_str::<Value>(text).is_err() {
        let _ = std::fs::rename(path, path.with_extension("json.bad"));
        return Settings::default();
    }
    parse(text)
}

/// For a reload while running: `None` when the file can't be read or parsed right now (being
/// written, locked by an antivirus), so the current settings stay and nothing is renamed.
pub fn try_load_from(path: &Path) -> Option<Settings> {
    let text = std::fs::read_to_string(path).ok()?;
    let text = text.trim_start_matches('\u{feff}');
    serde_json::from_str::<Value>(text).ok()?;
    Some(parse(text))
}

pub fn try_load() -> Option<Settings> {
    try_load_from(&settings_path())
}

/// What the settings window saves: the fields it changed since `base` (what it loaded or last
/// saved) from `mine`, every other field from `disk` (the tray or a hand edit may have changed
/// it meanwhile).
pub fn merge(base: &Settings, mine: &Settings, disk: &Settings) -> Settings {
    let (Ok(Value::Object(b)), Ok(Value::Object(m)), Ok(Value::Object(mut d))) = (serde_json::to_value(base), serde_json::to_value(mine), serde_json::to_value(disk)) else {
        return mine.clone();
    };
    for (k, v) in m {
        if b.get(&k) != Some(&v) {
            d.insert(k, v);
        }
    }
    serde_json::from_value(Value::Object(d)).unwrap_or_else(|_| mine.clone())
}

/// What Pebbly saves for an app's answer (a prompt, "Sustur"): the file as it is now, since
/// the settings window may have saved after the last reload, with only the answer added.
pub fn with_api_answer(disk: Option<Settings>, running: &Settings, answer: ApiApp) -> Settings {
    let mut s = disk.unwrap_or_else(|| running.clone());
    s.api_apps.push(answer);
    s.sanitized()
}

/// The Buds card's choice of what a long press does on the PC, over the file's settings.
pub fn with_buds_pc_action(disk: Option<Settings>, running: &Settings, action: BudsPcAction) -> Settings {
    let mut s = disk.unwrap_or_else(|| running.clone());
    s.buds_pc_action = action;
    s.sanitized()
}

/// The Buds that connected, remembered over the file's settings.
pub fn with_buds_model(disk: Option<Settings>, running: &Settings, model: u16) -> Settings {
    let mut s = disk.unwrap_or_else(|| running.clone());
    s.buds_model = Some(model);
    s.sanitized()
}

/// The settings window's answers before it changes one: the file's (Pebbly may have kept
/// one since the window opened), in its working copy and in what it last saved, so its save
/// changes only the one it touched.
pub fn rebase_api_apps(working: &mut Settings, saved: &mut Settings, disk: Option<&Settings>) {
    if let Some(disk) = disk {
        working.api_apps = disk.api_apps.clone();
        saved.api_apps = disk.api_apps.clone();
    }
}

pub fn load() -> Settings {
    load_from(&settings_path())
}

/// Writes a temporary file next to the target, then renames it over the target.
pub fn save_to(path: &Path, s: &Settings) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let text = serde_json::to_string_pretty(s).map_err(std::io::Error::other)?;
    // Its own temp file: the app and the settings window may save at the same moment.
    let tmp = path.with_extension(format!("json.{}.tmp", std::process::id()));
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

pub fn save(s: &Settings) -> std::io::Result<()> {
    save_to(&settings_path(), s)
}

static CURRENT: RwLock<Option<Arc<Settings>>> = RwLock::new(None);

/// The settings the running app uses (defaults until `install`).
pub fn current() -> Arc<Settings> {
    CURRENT.read().ok().and_then(|c| c.clone()).unwrap_or_else(|| Arc::new(Settings::default()))
}

pub fn install(s: Settings) {
    if let Ok(mut c) = CURRENT.write() {
        *c = Some(Arc::new(s));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_file(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("pebbly-settings-test-{}-{name}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        dir.join("settings.json")
    }

    #[test]
    fn a_spotify_id_is_32_letters_and_digits_or_nothing() {
        let id = "0123456789abcdef0123456789abcdef";
        assert_eq!(parse_spotify_id(&format!(" {id}\r\n")).as_deref(), Some(id), "pasted with its spaces");
        assert_eq!(parse_spotify_id("  ").as_deref(), Some(""), "back to the shared one");
        for bad in [&id[1..], "https://developer.spotify.com/dashboard", "0123456789abcdef0123456789abcde&"] {
            assert_eq!(parse_spotify_id(bad), None, "{bad}");
        }
        assert_eq!(parse(&format!(r#"{{"spotify_client_id": "{id}"}}"#)).spotify_client_id, id);
        assert_eq!(parse(r#"{"spotify_client_id": "nope"}"#).spotify_client_id, "");
    }

    #[test]
    fn the_buds_offer_and_the_remembered_model() {
        let s = Settings::default();
        assert!(s.buds_offer);
        assert_eq!(s.buds_model, None);
        assert!(!parse(r#"{"buds_offer": false}"#).buds_offer);
        assert_eq!(with_buds_model(None, &s, 316).buds_model, Some(316));
    }

    #[test]
    fn the_buds_pc_action_is_kept() {
        assert_eq!(Settings::default().buds_pc_action, BudsPcAction::MicMute);
        assert_eq!(parse(r#"{"buds_pc_action": "next"}"#).buds_pc_action, BudsPcAction::Next);
        let changed = with_buds_pc_action(None, &Settings::default(), BudsPcAction::Screenshot);
        assert_eq!(changed.buds_pc_action, BudsPcAction::Screenshot);
    }

    #[test]
    fn defaults_match_v1() {
        let s = Settings::default();
        assert!(s.enabled && s.autostart && s.card_blur && s.use_cover_color && s.fullscreen_hide);
        assert_eq!(s.card_leave_close_ms, 600);
        assert_eq!(s.media_paused_keep_min, 10);
        assert_eq!(s.buds_low_battery_pct, 15);
        assert_eq!(s.buds_front_on_connect_s, 5);
        assert!(s.buds_ear_pause);
        assert_eq!(s.timer_presets_min, vec![1, 3, 5, 10, 15, 30]);
        assert_eq!(s.accent_color, "#5D57D2");
        assert_eq!(s.pill_opacity_pct, 92);
        assert_eq!(s.hotkey_picker, Hotkey::WinAltN);
        assert_eq!((s.match_show_before_min, s.match_keep_after_min), (60, 30));
        assert_eq!(s.match_goal_sound, "tada");
        assert_eq!((s.material_darkness_pct, s.material_saturation_pct), (35, 200));
    }

    #[test]
    fn missing_keys_take_defaults() {
        assert_eq!(parse("{}"), Settings::default());
        let s = parse(r#"{"card_blur": false, "pill_size": "large"}"#);
        assert!(!s.card_blur);
        assert_eq!(s.pill_size, PillSize::Large);
        assert_eq!(s.card_leave_close_ms, 600);
    }

    #[test]
    fn the_chosen_buds_are_kept_by_address() {
        assert_eq!(parse("{}").buds_device, None, "automatic");
        let s = parse(r#"{"buds_device": {"address": "02:00:00:00:00:02", "name": "Galaxy Buds2"}}"#);
        assert_eq!(s.buds_device, Some(BudsDevice { address: "02:00:00:00:00:02".into(), name: "Galaxy Buds2".into() }));
    }

    #[test]
    fn unknown_keys_ignored() {
        assert!(!parse(r#"{"from_the_future": 1, "autostart": false}"#).autostart);
    }

    #[test]
    fn a_bad_value_only_resets_its_key() {
        let s = parse(r#"{"pill_size": "huge", "card_blur": false}"#);
        assert_eq!(s.pill_size, PillSize::Standard);
        assert!(!s.card_blur);
    }

    #[test]
    fn out_of_range_values_are_clamped() {
        let s = parse(r#"{"card_leave_close_ms": 50, "pill_opacity_pct": 10, "buds_low_battery_pct": 99, "timer_presets_min": [0, 500]}"#);
        assert_eq!(s.card_leave_close_ms, 200);
        assert_eq!(s.pill_opacity_pct, 70);
        assert_eq!(s.buds_low_battery_pct, 50);
        assert_eq!(s.timer_presets_min, vec![1, 180]);
    }

    #[test]
    fn roundtrip() {
        let path = temp_file("roundtrip");
        let mut s = Settings::default();
        s.match_teams.push(FollowedTeam { id: "436".into(), name: "Fenerbahçe".into(), league: "tur.1".into() });
        s.pill_size = PillSize::Compact;
        save_to(&path, &s).unwrap();
        assert_eq!(load_from(&path), s);
    }

    #[test]
    fn the_window_writes_only_what_it_changed() {
        // The window opened with these; meanwhile the tray turned autostart off on disk.
        let base = Settings::default();
        let disk = Settings { autostart: false, ..Settings::default() };
        let mine = Settings { pill_opacity_pct: 80, ..Settings::default() };
        let merged = merge(&base, &mine, &disk);
        assert_eq!((merged.autostart, merged.pill_opacity_pct), (false, 80), "the tray's change stays, the window's lands");
        assert_eq!(merge(&base, &base, &disk), disk, "nothing changed in the window: the disk wins");
    }

    #[test]
    fn api_is_off_by_default() {
        assert!(!Settings::default().api_enabled && Settings::default().api_apps.is_empty());
        let old = parse(r#"{"enabled": true}"#);
        assert!(!old.api_enabled, "an older file: nothing listens until the user says so");
    }

    #[test]
    fn api_apps_are_tidied() {
        let app = |name: &str, exe: &str, allowed| ApiApp { name: name.into(), exe: exe.into(), allowed };
        let s = Settings {
            api_apps: vec![app(" Ekin ", r"C:\Apps\ekin.exe", true), app("", r"C:\Apps\x.exe", true), app("Deniz", " ", true), app("Ekin", r"c:\apps\EKIN.exe", false)],
            ..Settings::default()
        }
        .sanitized();
        assert_eq!(s.api_apps, vec![app("Ekin", r"c:\apps\EKIN.exe", false)], "trimmed, empty ones dropped, the last answer kept");
        let many = Settings { api_apps: (0..80).map(|n| app(&format!("Uygulama {n}"), r"C:\Apps\a.exe", true)).collect(), ..Settings::default() }.sanitized();
        assert_eq!((many.api_apps.len(), many.api_apps[0].name.as_str()), (64, "Uygulama 16"), "the newest 64");
    }

    #[test]
    fn merge_keeps_api_apps_written_by_the_app() {
        // The window is open; meanwhile Pebbly saved the user's answer to a prompt.
        let base = Settings::default();
        let disk = Settings { api_apps: vec![ApiApp { name: "Ekin".into(), exe: r"C:\Apps\ekin.exe".into(), allowed: true }], ..Settings::default() };
        let mine = Settings { idle_clock: false, ..Settings::default() };
        let merged = merge(&base, &mine, &disk);
        assert_eq!((merged.idle_clock, merged.api_apps.len()), (false, 1));
    }

    #[test]
    fn an_answer_lands_on_the_file_as_it_is() {
        // The window saved the clock off; Pebbly hasn't reloaded it yet.
        let disk = Settings { idle_clock: false, ..Settings::default() };
        let ekin = ApiApp { name: "Ekin".into(), exe: r"C:\Apps\ekin.exe".into(), allowed: true };
        let s = with_api_answer(Some(disk), &Settings::default(), ekin.clone());
        assert_eq!((s.idle_clock, s.api_apps.clone()), (false, vec![ekin.clone()]), "the window's save stays");
        assert_eq!(with_api_answer(None, &Settings::default(), ekin.clone()).api_apps, vec![ekin], "an unreadable file: what runs");
    }

    #[test]
    fn the_window_edits_the_files_answers() {
        let app = |name: &str, allowed| ApiApp { name: name.into(), exe: r"C:\Apps\a.exe".into(), allowed };
        // The window opened with Deniz; meanwhile Pebbly kept an answer for Ekin.
        let (mut working, mut saved) = (Settings { api_apps: vec![app("Deniz", true)], ..Settings::default() }, Settings { api_apps: vec![app("Deniz", true)], ..Settings::default() });
        let disk = Settings { api_apps: vec![app("Deniz", true), app("Ekin", false)], ..Settings::default() };
        rebase_api_apps(&mut working, &mut saved, Some(&disk));
        working.api_apps[0].allowed = false;
        assert_eq!(merge(&saved, &working, &disk).api_apps, vec![app("Deniz", false), app("Ekin", false)], "blocking Deniz keeps Ekin's no");
    }

    #[test]
    fn a_bom_doesnt_reset_every_setting() {
        let dir = std::env::temp_dir().join(format!("pebbly-bom-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("settings.json");
        std::fs::write(&path, "\u{feff}{\"pill_opacity_pct\": 77}").unwrap();
        assert_eq!(load_from(&path).pill_opacity_pct, 77, "PowerShell 5 writes UTF-8 with a BOM");
        assert!(path.exists(), "not renamed to .bad");
        std::fs::write(&path, "{ half").unwrap();
        assert!(try_load_from(&path).is_none(), "a reload of a half-written file keeps the current settings");
        assert!(path.exists(), "and doesn't rename the file being edited");
    }

    #[test]
    fn the_wallpaper_gives_the_accent_by_default() {
        let old: Settings = serde_json::from_str(r##"{"enabled": true, "accent_color": "#3579FF"}"##).unwrap();
        assert!(old.accent_from_wallpaper, "an older file: the wallpaper's colour, its own accent kept for a grey one");
        assert_eq!(old.accent(), (0x35, 0x79, 0xFF));
    }

    #[test]
    fn screen_time_counts_by_default_and_limits_are_kept_sane() {
        let old: Settings = serde_json::from_str(r#"{"enabled": true}"#).unwrap();
        assert!(old.wellbeing_on && old.wellbeing_in_brief && old.wellbeing_limit_moments && old.wellbeing_limits.is_empty());
        let s = parse(r#"{"wellbeing_limits": [{"exe": "Discord.exe", "minutes": 120}, {"exe": "x.exe", "minutes": 0}, {"exe": "y.exe", "minutes": 99999}]}"#);
        assert_eq!(s.wellbeing_limits, vec![AppLimit { exe: "Discord.exe".into(), minutes: 120 }, AppLimit { exe: "y.exe".into(), minutes: 1440 }]);
    }

    #[test]
    fn the_question_card_has_win_alt_c_by_default() {
        let old: Settings = serde_json::from_str(r#"{"enabled": true}"#).unwrap();
        assert_eq!(old.hotkey_question, QuestionHotkey::WinAltC);
        assert_eq!(parse(r#"{"hotkey_question": "off"}"#).hotkey_question, QuestionHotkey::Off);
    }

    #[test]
    fn the_newer_switches_are_on_in_an_older_file() {
        let old = parse(r#"{"enabled": true}"#);
        assert!(old.spotify_on && old.shelf_on && old.question_on && old.weather_on, "an update takes nothing away");
    }

    #[test]
    fn the_calendar_waits_for_a_link() {
        let old = parse(r#"{"enabled": true}"#);
        assert!(!old.calendar_on && old.calendars.is_empty(), "an update asks for nothing");
        let s = parse(r#"{"calendar_on": true, "calendars": [{"name": "Work", "link": "0a"}, {"name": "empty"}], "calendar_show_min": 1}"#);
        assert_eq!((s.calendars.len(), s.calendar_show_min), (1, 5));
    }

    #[test]
    fn sakinah_waits_to_be_turned_on() {
        let old = parse(r#"{"enabled": true}"#);
        assert!(!old.sakinah_on, "an update brings it to nobody");
        let s = parse(r#"{"sakinah_on": true, "sakinah_language": "arabic", "sakinah_method": "umm_al_qura", "sakinah_adjust_min": [0, 90, 0, -2, 0], "sakinah_before_min": 0}"#);
        assert_eq!((s.sakinah_language, s.sakinah_method), (SakinahLanguage::Arabic, PrayerMethod::UmmAlQura));
        assert_eq!((s.sakinah_adjust_min, s.sakinah_before_min), ([0, 30, 0, -2, 0], 1));
    }

    #[test]
    fn gmail_waits_for_a_sign_in() {
        let old = parse(r#"{"enabled": true}"#);
        assert!(!old.mail_on && old.mail_address.is_empty(), "an update brings it to nobody");
        assert!(old.mail_details && !old.mail_primary);
    }

    #[test]
    fn quiet_hours_go_past_midnight() {
        let night = Settings { quiet_on: true, ..Settings::default() };
        assert!(night.quiet_at(22 * 60) && night.quiet_at(0) && night.quiet_at(6 * 60 + 59));
        assert!(!night.quiet_at(7 * 60) && !night.quiet_at(21 * 60 + 59));
        let noon = Settings { quiet_from_min: 12 * 60, quiet_to_min: 13 * 60, ..night.clone() };
        assert!(noon.quiet_at(12 * 60) && !noon.quiet_at(13 * 60) && !noon.quiet_at(0));
        let none = Settings { quiet_from_min: 60, quiet_to_min: 60, ..night.clone() };
        assert!(!none.quiet_at(60), "from and to alike: no quiet hours");
        assert!(!Settings { quiet_on: false, ..night }.quiet_at(0));
    }

    #[test]
    fn a_profile_never_turns_on_what_was_off_and_the_users_setup_comes_back() {
        let mut s = Settings { spotify_on: false, weather_on: false, api_enabled: true, ..Settings::default() };
        let mine = s.switches();
        s.switch_profile(Profile::Work);
        assert!(!s.match_enabled && !s.island_on && !s.spotify_on && !s.weather_on && s.media_enabled);
        s.switch_profile(Profile::Gaming);
        assert!(s.match_enabled && s.island_on && !s.spotify_on && !s.question_on, "from the user's setup, not from Work's");
        s.switch_profile(Profile::Minimal);
        assert!(s.api_enabled && s.music_week && s.wellbeing_on, "app notifications and the counting stay as they are");
        s.switch_profile(Profile::Mine);
        assert_eq!(s.switches(), mine);
    }

    #[test]
    fn a_profile_keeps_what_the_user_changes_in_it() {
        let mut s = Settings::default();
        s.switch_profile(Profile::Work);
        s.match_enabled = true;
        s.switch_profile(Profile::Mine);
        let mut s = parse(&serde_json::to_string(&s).unwrap());
        assert_eq!(s.profile, Profile::Mine);
        s.switch_profile(Profile::Work);
        assert!(s.match_enabled && !s.island_on, "kept across a save too");
    }

    #[test]
    fn a_profiles_names_are_all_switches() {
        for p in Profile::ALL {
            for name in p.turns_off() {
                assert!(SWITCHES.iter().any(|(n, _)| n == name), "{name}");
            }
        }
    }

    #[test]
    fn the_pill_order_has_every_group_once() {
        let s = parse(r#"{"pill_order": ["music", "music", "files"]}"#);
        assert_eq!(s.pill_order[..3], [PillGroup::Music, PillGroup::Files, PillGroup::Timer]);
        assert_eq!(s.pill_order.len(), PillGroup::ALL.len());
    }

    #[test]
    fn ask_claude_off_frees_its_shortcut() {
        let s = parse(r#"{"question_on": false, "hotkey_question": "win_shift_c"}"#);
        assert_eq!((s.question_key(), s.hotkey_question), (QuestionHotkey::Off, QuestionHotkey::WinShiftC), "kept for when it's on again");
        assert_eq!(Settings { question_on: true, ..s }.question_key(), QuestionHotkey::WinShiftC);
    }

    #[test]
    fn reminders_off_free_their_shortcut() {
        assert_eq!(parse(r#"{"enabled": true}"#).reminder_key(), ReminderHotkey::WinAltQ);
        let s = parse(r#"{"reminders_on": false, "hotkey_reminder": "ctrl_alt_q"}"#);
        assert_eq!((s.reminder_key(), s.hotkey_reminder), (ReminderHotkey::Off, ReminderHotkey::CtrlAltQ));
    }

    #[test]
    fn copies_show_by_default() {
        let old: Settings = serde_json::from_str(r#"{"enabled": true}"#).unwrap();
        assert!(old.transfer_on, "an older file: Explorer's copy progress in the pill");
    }

    #[test]
    fn the_weeks_music_counts_by_default() {
        let old: Settings = serde_json::from_str(r#"{"enabled": true}"#).unwrap();
        assert!(old.music_week, "an older file: what plays is counted, on this PC");
    }

    #[test]
    fn lyrics_show_in_the_pill_by_default() {
        let old: Settings = serde_json::from_str(r#"{"enabled": true}"#).unwrap();
        assert!(old.media_pill_lyrics, "an older file: the line on in place of the title");
    }

    #[test]
    fn the_away_summary_is_on_by_default() {
        let old: Settings = serde_json::from_str(r#"{"enabled": true}"#).unwrap();
        assert!(old.away_summary, "an older file: back from a lock, what happened meanwhile");
    }

    #[test]
    fn screenshots_show_and_go_to_the_shelf_by_default() {
        let old: Settings = serde_json::from_str(r#"{"enabled": true}"#).unwrap();
        assert!(old.capture_moment && old.capture_to_shelf);
    }

    #[test]
    fn claude_asks_default_on_for_a_minute_and_clamp() {
        let old: Settings = serde_json::from_str(r#"{"enabled": true}"#).unwrap();
        assert!(old.claude_ask, "an older file: the card answers Claude's permissions");
        assert_eq!(old.claude_ask_wait_s, 60);
        assert_eq!(Settings { claude_ask_wait_s: 2, ..Settings::default() }.sanitized().claude_ask_wait_s, 10);
        assert_eq!(Settings { claude_ask_wait_s: 9999, ..Settings::default() }.sanitized().claude_ask_wait_s, 300);
    }

    #[test]
    fn new_settings_default_and_clamp() {
        let old: Settings = serde_json::from_str(r#"{"enabled": true, "media_card_wave": false}"#).unwrap();
        assert!(old.media_lyrics && old.media_waveform && old.volume_moment && old.power_moment && old.privacy_on && old.headsets_on);
        assert!(old.weather_in_stack && old.weather_effects, "an older file: the weather in the stack, moving");
        assert!(old.brief_morning && old.brief_name.is_empty(), "an older file: the morning brief, the Windows name");
        let s = Settings { brief_name: "  Ekin Mehmet Ali Yılmaz Long Name  ".into(), ..Settings::default() }.sanitized();
        assert_eq!(s.brief_name, "Ekin Mehmet Ali Yılmaz L", "trimmed, 24 characters at most");
        assert!(old.rain_moment && old.buds_ear_pause && old.live_enabled && old.update_check);
        assert!(old.weather_alerts, "an older file: thunder, gales, heat, frost and the air warn");
        assert!(old.island_on, "an older file: the island over fullscreen apps");
        assert_eq!(old.power_low_pct, 15);
        let s = Settings { power_low_pct: 99, settings_page: 8, ..Settings::default() }.sanitized();
        assert_eq!((s.power_low_pct, s.settings_page), (50, 8), "System is page 8");
        let s = Settings { power_low_pct: 1, settings_page: crate::settings_ui::LAST_PAGE + 1, ..Settings::default() }.sanitized();
        assert_eq!((s.power_low_pct, s.settings_page), (5, 0));
    }

    /// v2 window: a followed team keeps its league; the window remembers its page and whether
    /// the preview strip was collapsed. Files from before still load.
    #[test]
    fn window_state_and_team_league() {
        let old = parse(r#"{"match_teams": [{"id": "436", "name": "Fenerbahçe"}]}"#);
        assert_eq!(old.match_teams[0].league, "");
        assert_eq!((old.settings_page, old.settings_preview_collapsed), (0, false));
        let s = parse(r#"{"match_teams": [{"id": "364", "name": "Liverpool", "league": "eng.1"}], "settings_page": 5, "settings_preview_collapsed": true}"#);
        assert_eq!(s.match_teams[0].league, "eng.1");
        assert_eq!((s.settings_page, s.settings_preview_collapsed), (5, true));
        assert_eq!(parse(r#"{"settings_page": 40}"#).settings_page, 0);
    }

    #[test]
    fn corrupt_file_falls_back() {
        let path = temp_file("corrupt");
        std::fs::write(&path, "{not json").unwrap();
        assert_eq!(load_from(&path), Settings::default());
        assert!(path.with_extension("json.bad").exists());
    }

    #[test]
    fn presets_text_roundtrip() {
        assert_eq!(parse_presets("1, 3, 5,10 ,15,30"), vec![1, 3, 5, 10, 15, 30]);
        assert_eq!(parse_presets("2;x;0;7"), vec![2, 1, 7]);
        assert_eq!(parse_presets(""), Settings::default().timer_presets_min);
        assert_eq!(parse_presets("1,2,3,4,5,6,7,8").len(), 6);
        assert_eq!(format_presets(&[1, 3, 5]), "1, 3, 5");
    }

    #[test]
    fn accent_parses_hex() {
        assert_eq!(parse_hex("#5D57D2"), Some((0x5D, 0x57, 0xD2)));
        assert_eq!(parse_hex("5d57d2"), Some((0x5D, 0x57, 0xD2)));
        assert_eq!(parse_hex("nope"), None);
    }
}
