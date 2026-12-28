//! The adhkar's window (`pebbly-settings.exe --adhkar morning [day]`): apart from the pill, so it
//! stays until it is closed. How far it got is kept, for the next time it opens that day.

use std::cell::RefCell;
use std::rc::Rc;

use pebbly::activities::sakinah::{solar_day, AdhkarSet, Round, Rounds};
use pebbly::activities::sakinah_adhkar::adhkar;
use pebbly::activities::sakinah_text as words;
use pebbly::activities::sakinah_worker::{read_located, read_rounds, write_rounds};
use pebbly::platform::frame::style_frame;
use pebbly::settings::{self, SakinahLanguage};
use pebbly_ui::{AdhkarWindow, Theme};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use slint::ComponentHandle;
use windows::core::HSTRING;
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HWND};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, SetForegroundWindow, ShowWindow, SW_RESTORE};

use crate::wrap::rewrap;

/// The set and the day on the command line; without a day, today's.
pub fn asked(args: &[String]) -> Option<(AdhkarSet, i64)> {
    let i = args.iter().position(|a| a == "--adhkar")?;
    let set = AdhkarSet::from_id(args.get(i + 1)?)?;
    let day = args.get(i + 2).and_then(|d| d.parse().ok());
    Some((set, day.unwrap_or_else(today)))
}

/// The day by the place's own sun, as Pebbly counts it.
fn today() -> i64 {
    let lon = settings::load().sakinah_city.or(read_located().city).map_or(0.0, |c| c.lon);
    solar_day(crate::unix_ms() / 1000, lon)
}

fn show(ui: &AdhkarWindow, round: Round, l: SakinahLanguage) {
    let all = adhkar(round.set);
    let at = round.at.min(all.len() - 1);
    let d = all[at];
    let arabic = l == SakinahLanguage::Arabic;
    ui.set_place(words::place_in(at, all.len(), l).into());
    ui.set_count(words::times(d.times, l).into());
    ui.set_progress((at as f32 + round.said as f32 / d.times as f32) / all.len() as f32);
    ui.set_arabic(d.arabic.into());
    ui.set_meaning(if arabic { "" } else { d.english }.into());
    ui.set_source(if arabic { d.source.1 } else { d.source.0 }.into());
    ui.set_say_label(words::say(round.said, d.times, at + 1 == all.len(), l).into());
    ui.set_can_back(at > 0 || round.said > 0);
    ui.set_can_skip(d.times > 1);
    ui.set_done(round.done);
    rewrap(ui);
}

fn hwnd_of(ui: &AdhkarWindow) -> Option<HWND> {
    match ui.window().window_handle().window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(HWND(h.hwnd.get() as *mut _)),
        _ => None,
    }
}

pub fn run(set: AdhkarSet, day: i64) -> Result<(), slint::PlatformError> {
    let s = settings::load();
    let l = s.sakinah_language;
    let title = words::adhkar(set, l);
    // One window for each: a second launch brings the first to the front.
    let _one = unsafe {
        let mutex = CreateMutexW(None, true, &HSTRING::from(format!("Local\\Pebbly.Adhkar.{}", set.id())));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if let Ok(hwnd) = FindWindowW(None, &HSTRING::from(title)) {
                let _ = ShowWindow(hwnd, SW_RESTORE);
                let _ = SetForegroundWindow(hwnd);
            }
            return Ok(());
        }
        mutex
    };
    let ui = AdhkarWindow::new()?;
    let dark = crate::dark_for(s.settings_theme);
    ui.global::<Theme>().set_dark(dark);
    ui.set_rtl(l == SakinahLanguage::Arabic);
    ui.set_name(title.into());
    ui.set_back_label(words::back(l).into());
    ui.set_skip_label(words::skip(l).into());
    ui.set_done_label(words::all_said(l).into());
    ui.set_again_label(words::again(l).into());
    ui.set_close_label(words::close(l).into());

    let start = read_rounds().get(day, set).unwrap_or(Round::new(day, set));
    show(&ui, start, l);
    let round = Rc::new(RefCell::new(start));
    let step = |change: fn(&mut Round, &[u32])| {
        let (ui, round) = (ui.as_weak(), round.clone());
        move || {
            let times: Vec<u32> = adhkar(set).iter().map(|d| d.times).collect();
            let mut r = round.borrow_mut();
            change(&mut r, &times);
            // Read again: the other set's window keeps its own in the same file.
            let mut all: Rounds = read_rounds();
            all.keep(*r);
            write_rounds(&all);
            if let Some(ui) = ui.upgrade() {
                show(&ui, *r, l);
            }
        }
    };
    ui.on_say(step(|r, times| r.say(times)));
    ui.on_skip(step(|r, times| r.skip(times.len())));
    ui.on_back(step(|r, _| r.back()));
    ui.on_again(step(|r, _| *r = Round::new(r.day, r.set)));
    let weak = ui.as_weak();
    ui.on_leave(move || {
        if let Some(ui) = weak.upgrade() {
            let _ = ui.hide();
        }
    });
    let weak = ui.as_weak();
    ui.on_rewrap(move || {
        if let Some(ui) = weak.upgrade() {
            rewrap(&ui);
        }
    });
    ui.show()?;
    // Winit makes the window as the event loop starts; Pebbly let it come to the front.
    let weak = ui.as_weak();
    let front = Rc::new(slint::Timer::default());
    let stop = Rc::downgrade(&front);
    front.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(5), move || {
        if let Some(hwnd) = weak.upgrade().and_then(|ui| hwnd_of(&ui)) {
            style_frame(hwnd, dark);
            unsafe {
                let _ = SetForegroundWindow(hwnd);
            }
            if let Some(t) = stop.upgrade() {
                t.stop();
            }
        }
    });
    slint::run_event_loop()
}
