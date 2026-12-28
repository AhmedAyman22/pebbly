//! Installing (and upgrading, repairing): the steps of the spec's 2.4, in order, on a worker
//! thread. A failure before the exes are in place puts the old ones back.

use std::path::{Path, PathBuf};
use std::time::Duration;

use pebbly::settings::Settings;

use crate::payload::unpack;
use crate::plan::{legacy_files, place_steps, uninstall_values, EXE, SETUP_EXE, STAGED};
use crate::system::{close_settings, delete_key, delete_patiently, quit_pebbly, shortcut, start_and_watch, write_values, Places};

#[derive(Clone, Debug)]
pub struct Options {
    pub autostart: bool,
    pub claude: bool,
    pub desktop: bool,
    /// Other apps' notifications (the API); `None` leaves the setting as it is (`--quiet`).
    pub api: Option<bool>,
    /// The features picked on a first install, only the ones changed there (empty: nobody was asked).
    pub features: Vec<(Feature, bool)>,
    /// Start Pebbly at the end (not in the sandbox, not with `--no-launch`).
    pub launch: bool,
}

pub const NO_FILES: &str = "This setup was built without files (no PEBBLY_SETUP_PAYLOAD).";
const NOT_WRITABLE: &str = "Can't write to this folder; pick another place.";

/// Installs `payload` into `places.dir`; `progress(step, 0..1)` as it goes. The notes are what
/// didn't work but doesn't stop Pebbly (a shortcut, Claude Code).
pub fn run(places: &Places, opts: &Options, payload: &[u8], version: &str, progress: impl Fn(&str, f32)) -> Result<Vec<String>, String> {
    if payload.is_empty() {
        return Err(NO_FILES.into());
    }
    progress("Getting ready", 0.05);
    let (_, files) = unpack(payload)?;
    let dir = places.dir.clone();
    std::fs::create_dir_all(&dir).map_err(|_| NOT_WRITABLE.to_string())?;

    if !places.sandbox {
        progress("Closing Pebbly", 0.15);
        quit_pebbly(Duration::from_secs(10))?;
        // Now Bar, the name before: it quits the same way (its own setup's way).
        if !pebbly::legacy::quit_running(Duration::from_secs(10)) {
            return Err("Pebbly didn't close; quit it from the taskbar and try again.".into());
        }
        let mut windows = vec![dir.join("pebbly-settings.exe")];
        if let Some(old) = &places.legacy_dir {
            windows.extend([old.join(pebbly::legacy::SETTINGS_EXE), old.join("nowbar-settings.old.exe")]);
        }
        close_settings(&windows, Duration::from_secs(3));
    }

    progress("Copying files", 0.3);
    let staged = dir.join(STAGED);
    let _ = std::fs::remove_dir_all(&staged);
    std::fs::create_dir_all(&staged).map_err(|_| NOT_WRITABLE.to_string())?;
    for f in &files {
        std::fs::write(staged.join(&f.name), &f.bytes).map_err(|_| NOT_WRITABLE.to_string())?;
    }
    for e in crate::plan::EXES {
        let _ = std::fs::remove_file(dir.join(format!("{e}.old.exe")));
    }
    let placed = place(&dir, &staged);
    let _ = std::fs::remove_dir_all(&staged);
    let done = placed?;
    if !places.portable {
        copy_self(&dir).inspect_err(|_| undo(&done))?;
    }

    // Before anything writes settings.json: Now Bar's settings, log and caches become Pebbly's.
    if places.legacy_dir.is_some() || places.legacy.roaming.exists() || places.legacy.local.exists() {
        progress("Moving over from Now Bar", 0.5);
        pebbly::legacy::move_folder(&places.legacy.roaming, &places.roaming);
        pebbly::legacy::move_folder(&places.legacy.local, &places.local);
    }

    let mut notes = Vec::new();
    let exe = dir.join(EXE);
    if !places.portable {
        progress("Registering", 0.6);
        let date = today();
        write_values(&places.uninstall_key, &uninstall_values(&dir, version, folder_kb(&dir), &date))?;

        progress("Shortcuts", 0.7);
        if let Err(e) = shortcut(&places.start_menu.join("Pebbly.lnk"), &exe) {
            notes.push(e);
        }
        let on_desktop = places.desktop.join("Pebbly.lnk");
        if opts.desktop {
            if let Err(e) = shortcut(&on_desktop, &exe) {
                notes.push(e);
            }
        } else {
            let _ = std::fs::remove_file(&on_desktop);
        }
    }

    progress("Starting with Windows", 0.78);
    set_autostart(places, &exe, opts.autostart)?;
    let _ = pebbly::platform::autostart::set_autostart_for(&places.legacy.run_name, &exe, false);
    if let Some(on) = opts.api {
        set_api(&places.roaming.join("settings.json"), on)?;
    }
    if !opts.features.is_empty() {
        set_features(&places.roaming.join("settings.json"), &opts.features)?;
    }

    if let Some(path) = &places.claude {
        progress("Claude Code", 0.86);
        let changed = if opts.claude {
            pebbly::claude_hooks::rewrite_at(path, |v| pebbly::claude_hooks::install(v, &exe.display().to_string()))
        } else {
            pebbly::claude_hooks::rewrite_at(path, without_ours)
        };
        if changed.is_err() {
            notes.push("Couldn't connect Claude Code: its settings file is open or can't be read.".into());
        }
    }

    retire_now_bar(places);

    if opts.launch {
        progress("Starting Pebbly", 0.94);
        if !start_and_watch(&exe, &[], Duration::from_secs(2)) {
            return Err("Pebbly didn't start. Restart and try again.".into());
        }
    }
    for e in crate::plan::EXES {
        let _ = std::fs::remove_file(dir.join(format!("{e}.old.exe")));
    }
    progress("Done", 1.0);
    Ok(notes)
}

/// What is left of Now Bar once Pebbly took its place: its installed apps entry, shortcuts and
/// files (the folder too, when that empties it and Pebbly moved out). Not this exe, when an old
/// updater started it as `nowbar.exe`: that one goes once it has ended.
fn retire_now_bar(places: &Places) {
    let _ = std::fs::remove_file(places.start_menu.join(pebbly::legacy::SHORTCUT));
    let _ = std::fs::remove_file(places.desktop.join(pebbly::legacy::SHORTCUT));
    if places.legacy_installed().is_some() {
        delete_key(&places.legacy.uninstall_key);
    }
    let Some(old) = &places.legacy_dir else { return };
    let me = std::env::current_exe().ok();
    for p in legacy_files(old) {
        if me.as_deref().is_none_or(|me| !crate::system::inside(me, &p)) {
            delete_patiently(&p);
        }
    }
    if !crate::system::inside(&places.dir, old) {
        let _ = std::fs::remove_dir(old);
    }
}

/// Settings without our hooks; `None` when there were none (nothing to write).
pub fn without_ours(v: serde_json::Value) -> Option<serde_json::Value> {
    let next = pebbly::claude_hooks::remove(v.clone());
    (next != v).then_some(next)
}

/// Pebbly's own setting (its first start would otherwise turn starting with Windows back
/// on) and the Run value.
pub fn set_autostart(places: &Places, exe: &Path, on: bool) -> Result<(), String> {
    let file = places.roaming.join("settings.json");
    let mut s = pebbly::settings::load_from(&file);
    if s.autostart != on || !file.exists() {
        s.autostart = on;
        pebbly::settings::save_to(&file, &s).map_err(|e| pebbly::text::fill("Couldn't write the settings: {}", &[&e]))?;
    }
    pebbly::platform::autostart::set_autostart_for(&places.run_name, exe, on).map_err(|e| pebbly::text::fill("Couldn't set it to start with Windows: {}", &[&e]))
}

/// The user's answer to "Turn on app notifications", in Pebbly's settings (the rest stays).
pub fn set_api(file: &Path, on: bool) -> Result<(), String> {
    edit_settings(file, |s| s.api_enabled = on)
}

/// What a first install asks about, each with the switches it stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feature {
    Music,
    Spotify,
    Timers,
    Weather,
    Matches,
    Games,
    Files,
    Claude,
    Headphones,
    ScreenTime,
}

impl Feature {
    pub const ALL: [Feature; 10] = [
        Feature::Music,
        Feature::Spotify,
        Feature::Timers,
        Feature::Weather,
        Feature::Matches,
        Feature::Games,
        Feature::Files,
        Feature::Claude,
        Feature::Headphones,
        Feature::ScreenTime,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Feature::Music => "Music and lyrics",
            Feature::Spotify => "Spotify controls",
            Feature::Timers => "Timers and reminders",
            Feature::Weather => "Weather and morning brief",
            Feature::Matches => "Live matches",
            Feature::Games => "Games",
            Feature::Files => "Files and screenshots",
            Feature::Claude => "Claude Code",
            Feature::Headphones => "Headphones",
            Feature::ScreenTime => "Screen time",
        }
    }

    fn switches(self, s: &mut Settings) -> Vec<&mut bool> {
        match self {
            Feature::Music => vec![&mut s.media_enabled, &mut s.media_lyrics, &mut s.music_week],
            Feature::Spotify => vec![&mut s.spotify_on],
            Feature::Timers => vec![&mut s.timer_enabled, &mut s.stopwatch_enabled, &mut s.reminders_on],
            Feature::Weather => vec![&mut s.weather_on, &mut s.brief_morning],
            Feature::Matches => vec![&mut s.match_enabled],
            Feature::Games => vec![&mut s.games_downloads, &mut s.games_playtime, &mut s.island_on],
            Feature::Files => vec![&mut s.shelf_on, &mut s.capture_moment, &mut s.transfer_on],
            Feature::Claude => vec![&mut s.question_on, &mut s.live_enabled],
            Feature::Headphones => vec![&mut s.buds_enabled, &mut s.headsets_on],
            Feature::ScreenTime => vec![&mut s.wellbeing_on],
        }
    }

    /// Whether any of it is on.
    pub fn is_on(self, s: &Settings) -> bool {
        self.switches(&mut s.clone()).into_iter().any(|on| *on)
    }
}

/// Turns the picked features on or off, over the user's settings.
fn set_features(file: &Path, picked: &[(Feature, bool)]) -> Result<(), String> {
    edit_settings(file, |s| {
        for (feature, on) in picked {
            for switch in feature.switches(s) {
                *switch = *on;
            }
        }
    })
}

/// Writes one change over the settings, keeping the rest.
fn edit_settings(file: &Path, change: impl FnOnce(&mut Settings)) -> Result<(), String> {
    // A file there that can't be read now (half written, locked) stays as it is: the defaults
    // must never go over the user's settings.
    let mut s = match (file.exists(), pebbly::settings::try_load_from(file)) {
        (false, _) => Settings::default(),
        (true, Some(s)) => s,
        (true, None) => return Ok(()),
    };
    let before = s.clone();
    change(&mut s);
    if s == before && file.exists() {
        return Ok(());
    }
    pebbly::settings::save_to(file, &s).map_err(|e| pebbly::text::fill("Couldn't write the settings: {}", &[&e]))
}

/// Renames along `place_steps`; on a failure the done ones are undone and the error says so.
fn place(dir: &Path, staged: &Path) -> Result<Vec<(PathBuf, PathBuf)>, String> {
    let mut done = Vec::new();
    for (from, to) in place_steps(dir, staged, |p| p.exists()) {
        let moved = std::fs::rename(&from, &to).or_else(|_| std::fs::copy(&from, &to).map(|_| ()));
        if moved.is_err() {
            undo(&done);
            return Err("Couldn't replace Pebbly's files; close Pebbly and try again.".into());
        }
        done.push((from, to));
    }
    Ok(done)
}

fn undo(done: &[(PathBuf, PathBuf)]) {
    for (from, to) in done.iter().rev() {
        let _ = std::fs::rename(to, from);
    }
}

/// The setup beside Pebbly: the installed apps list runs it to uninstall. Skipped when it
/// is already the one running from there (a repair).
fn copy_self(dir: &Path) -> Result<(), String> {
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let target = dir.join(SETUP_EXE);
    if crate::system::inside(&me, &target) {
        return Ok(());
    }
    let _ = std::fs::remove_file(dir.join("pebbly-setup.old.exe"));
    if target.exists() && std::fs::remove_file(&target).is_err() {
        // In use (an uninstaller window open): step it aside.
        let _ = std::fs::rename(&target, dir.join("pebbly-setup.old.exe"));
    }
    std::fs::copy(&me, &target).map(|_| ()).map_err(|_| NOT_WRITABLE.to_string())
}

/// The folder's files, in KB (the installed apps list shows it).
fn folder_kb(dir: &Path) -> u32 {
    let bytes: u64 = std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|e| e.metadata().ok()).filter(|m| m.is_file()).map(|m| m.len()).sum();
    (bytes / 1024) as u32
}

/// yyyymmdd, local time.
fn today() -> String {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{:04}{:02}{:02}", t.wYear, t.wMonth, t.wDay)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_picked_features_land_in_the_settings_and_keep_the_rest() {
        let dir = std::env::temp_dir().join(format!("pebbly-setup-features-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let file = dir.join("settings.json");
        let picked = [(Feature::Spotify, false), (Feature::Games, false)];
        set_features(&file, &picked).unwrap();
        let s = pebbly::settings::load_from(&file);
        assert!(Feature::ALL.iter().all(|f| f.is_on(&s) != picked.iter().any(|(p, _)| p == f)), "only the picked ones are off");
        assert!(!s.spotify_on && !s.island_on && s.media_enabled);
        std::fs::write(&file, "{half").unwrap();
        set_features(&file, &picked).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{half", "an unreadable file stays as it is");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_api_choice_lands_in_the_settings_and_keeps_the_rest() {
        let dir = std::env::temp_dir().join(format!("pebbly-setup-api-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let file = dir.join("settings.json");
        set_api(&file, true).unwrap();
        assert!(pebbly::settings::load_from(&file).api_enabled, "a first install writes it");
        let mut s = pebbly::settings::load_from(&file);
        s.idle_clock = false;
        pebbly::settings::save_to(&file, &s).unwrap();
        set_api(&file, false).unwrap();
        let s = pebbly::settings::load_from(&file);
        assert!(!s.api_enabled && !s.idle_clock, "only the API changes");
        // A file that can't be read now (half written, locked) is left as it is.
        std::fs::write(&file, "{\"idle_clock\": false, ").unwrap();
        set_api(&file, true).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{\"idle_clock\": false, ", "never the defaults over the user's settings");
    }
}
