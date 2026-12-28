//! Windows' own sounds, for the settings' names of them.

use windows::core::HSTRING;
use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_FILENAME, SND_NODEFAULT};

/// Plays C:\Windows\Media\<name>.wav without waiting; what was playing stops.
pub fn play(name: &str) {
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
    let path = HSTRING::from(format!(r"{windir}\Media\{name}.wav"));
    unsafe {
        let _ = PlaySoundW(&path, None, SND_FILENAME | SND_ASYNC | SND_NODEFAULT);
    }
}

pub fn stop() {
    unsafe {
        let _ = PlaySoundW(None, None, SND_ASYNC);
    }
}
