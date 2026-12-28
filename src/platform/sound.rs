//! A prayer's sound: one of Windows' notification sounds, or an audio file of the user's own.

use std::sync::Mutex;

use windows::core::{Result, HSTRING};
use windows::Media::Core::MediaSource;
use windows::Media::Playback::{MediaPlayer, MediaPlayerAudioCategory};
use windows::Storage::StorageFile;
use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_FILENAME, SND_NODEFAULT};

use super::log::log;

/// The settings' name for the user's own file.
pub const OWN_FILE: &str = "file";

/// What plays a file; kept, or it falls silent.
static PLAYER: Mutex<Option<MediaPlayer>> = Mutex::new(None);

/// Plays C:\Windows\Media\<name>.wav, or `file` for [`OWN_FILE`]; nothing for "none". Without
/// waiting; what was playing stops.
pub fn play(name: &str, file: &str) {
    stop();
    match name {
        "none" => {}
        OWN_FILE => {
            // Opening a file waits, which the window's thread must not.
            let path = HSTRING::from(file);
            std::thread::spawn(move || {
                if let Err(e) = play_file(&path) {
                    log(&format!("sound: {e:?}"));
                }
            });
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
