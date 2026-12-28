//! What's new (`pebbly-settings.exe --whats-new [since]`): Pebbly opens it once after an update
//! with the version last seen; About opens it without one.

use std::rc::Rc;

use pebbly::news::keep_seen;
use pebbly::platform::frame::style_frame;
use pebbly::update::{parse_version, Version};
use pebbly_ui::{NewsWindow, Theme};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use slint::ComponentHandle;
use windows::core::w;
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HWND};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, FindWindowW, SetForegroundWindow, ShowWindow, ASFW_ANY, SW_RESTORE};

use crate::news_slides::fill;

/// Whether the window is asked for, and since which version.
pub fn asked(args: &[String]) -> Option<Option<Version>> {
    let i = args.iter().position(|a| a == "--whats-new")?;
    Some(args.get(i + 1).and_then(|v| parse_version(v)))
}

fn hwnd_of(ui: &NewsWindow) -> Option<HWND> {
    match ui.window().window_handle().window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(HWND(h.hwnd.get() as *mut _)),
        _ => None,
    }
}

pub fn run(since: Option<Version>) -> Result<(), slint::PlatformError> {
    // One window: a second launch brings the first to the front.
    let _one = unsafe {
        let mutex = CreateMutexW(None, true, w!("Local\\Pebbly.News"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if let Ok(hwnd) = FindWindowW(None, w!("What's new in Pebbly")) {
                let _ = ShowWindow(hwnd, SW_RESTORE);
                let _ = SetForegroundWindow(hwnd);
            }
            return Ok(());
        }
        mutex
    };
    let ui = NewsWindow::new()?;
    let dark = crate::dark_for(pebbly::settings::load().settings_theme);
    ui.global::<Theme>().set_dark(dark);
    fill(&ui, since);
    ui.on_open(|page| {
        // The click was ours: the settings may come to the front.
        unsafe {
            let _ = AllowSetForegroundWindow(ASFW_ANY);
        }
        if let Err(e) = std::env::current_exe().and_then(|exe| std::process::Command::new(exe).args(["--page", &page.to_string()]).spawn()) {
            pebbly::platform::log::log(&format!("what's new: the settings didn't open ({e})"));
        }
    });
    let weak = ui.as_weak();
    ui.on_leave(move || {
        if let Some(ui) = weak.upgrade() {
            let _ = ui.hide();
        }
    });
    ui.show()?;
    // Winit makes the window as the event loop starts: only then has it been seen.
    let weak = ui.as_weak();
    let front = Rc::new(slint::Timer::default());
    let stop = Rc::downgrade(&front);
    front.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(5), move || {
        if let Some(hwnd) = weak.upgrade().and_then(|ui| hwnd_of(&ui)) {
            style_frame(hwnd, dark);
            unsafe {
                let _ = SetForegroundWindow(hwnd);
            }
            keep_seen();
            if let Some(t) = stop.upgrade() {
                t.stop();
            }
        }
    });
    slint::run_event_loop()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_command_line_says_since_when() {
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(asked(&args(&["x.exe", "--page", "7"])), None);
        assert_eq!(asked(&args(&["x.exe", "--whats-new"])), Some(None));
        assert_eq!(asked(&args(&["x.exe", "--whats-new", "0.7.1"])), Some(Some((0, 7, 1))));
    }
}
