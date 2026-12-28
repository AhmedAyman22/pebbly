//! A prayer's sound: the adhan, one of Windows' notification sounds, or the user's own audio file.

use std::path::PathBuf;
use std::sync::Mutex;

use windows::core::{Result, HSTRING};
use windows::Media::Core::MediaSource;
use windows::Media::Playback::{MediaPlayer, MediaPlayerAudioCategory};
use windows::Storage::StorageFile;
use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_FILENAME, SND_NODEFAULT};

use super::log::log;

/// The settings' name for the user's own file.
pub const OWN_FILE: &str = "file";

/// The settings' names for the adhan that comes with Pebbly: its opening takbirs, and all of it.
/// Recited by Aaqib Azeez, CC0 (see the README's credits).
pub const ADHAN_SHORT: &str = "adhan-short";
pub const ADHAN: &str = "adhan";
static ADHANS: [(&str, &[u8]); 2] = [
    (ADHAN_SHORT, include_bytes!("../../assets/sakinah/adhan-short.mp3")),
    (ADHAN, include_bytes!("../../assets/sakinah/adhan.mp3")),
];

/// What plays a file; kept, or it falls silent.
static PLAYER: Mutex<Option<MediaPlayer>> = Mutex::new(None);

/// Plays the adhan, `file` for [`OWN_FILE`], or C:\Windows\Media\<name>.wav; nothing for "none".
/// Without waiting; what was playing stops.
pub fn play(name: &str, file: &str) {
    stop();
    match name {
        "none" => {}
        OWN_FILE => {
            let path = HSTRING::from(file);
            in_background(move || play_file(&path));
        }
        ADHAN_SHORT | ADHAN => {
            let name = name.to_string();
            in_background(move || play_file(&adhan_file(&name)?));
        }
        _ => {
            let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
            let path = HSTRING::from(format!(r"{windir}\Media\{name}.wav"));
            unsafe {
                let _ = PlaySoundW(&path, None, SND_FILENAME | SND_ASYNC | SND_NODEFAULT);
            }
        }
    }
}

/// Opening a file waits, which the window's thread must not.
fn in_background(play: impl FnOnce() -> Result<()> + Send + 'static) {
    std::thread::spawn(move || {
        if let Err(e) = play() {
            log(&format!("sound: {e:?}"));
        }
    });
}

/// The adhan as a file, for the player: written once, beside the log.
fn adhan_file(name: &str) -> Result<HSTRING> {
    let sound = ADHANS.iter().find(|(n, _)| *n == name).map_or(&[][..], |(_, b)| b);
    let dir = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join(crate::DIR);
    let path = dir.join(format!("{name}.mp3"));
    if std::fs::metadata(&path).map_or(true, |m| m.len() != sound.len() as u64) {
        std::fs::create_dir_all(&dir)?;
        std::fs::write(&path, sound)?;
    }
    Ok(HSTRING::from(path.as_os_str()))
}

fn play_file(path: &HSTRING) -> Result<()> {
    let source = MediaSource::CreateFromStorageFile(&StorageFile::GetFileFromPathAsync(path)?.join()?)?;
    let player = MediaPlayer::new()?;
    // Not a media session of its own: the pill would show it as music.
    player.CommandManager()?.SetIsEnabled(false)?;
    player.SetAudioCategory(MediaPlayerAudioCategory::Alerts)?;
    player.SetSource(&source)?;
    player.Play()?;
    if let Some(before) = PLAYER.lock().ok().and_then(|mut p| p.replace(player)) {
        let _ = before.Close();
    }
    Ok(())
}

pub fn stop() {
    unsafe {
        let _ = PlaySoundW(None, None, SND_ASYNC);
    }
    if let Some(p) = PLAYER.lock().ok().and_then(|mut p| p.take()) {
        let _ = p.Close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_adhan_is_written_out_whole() {
        for (name, sound) in ADHANS {
            let path = adhan_file(name).expect("written").to_string();
            assert_eq!(std::fs::read(path).expect("there"), sound);
        }
    }
}
