//! Dev tool: draws the settings window off-screen (software renderer, no window opens) with
//! sample lists, one PNG per page and one scrolled to each page's last section.
//! Usage: `settingsheet [out-dir] [dark|light] [width] [height] [--win10]`; `--win10`
//! shows what Windows 10 lacks (with `PEBBLY_FONTS=win10` for its fonts). `settingsheet --news
//! [out-dir] [dark|light]` draws What's new instead, one PNG per slide.

use std::time::Duration;

use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use pebbly_ui::*;

#[path = "pebbly-settings/news_slides.rs"]
mod news_slides;

const SCALE: f32 = 1.25;

fn item(id: &str, name: &str, sub: &str, shown: bool, current: bool, tint: (u8, u8, u8)) -> Item {
    Item {
        id: id.into(),
        name: name.into(),
        sub: sub.into(),
        shown,
        current,
        tint: slint::Color::from_rgb_u8(tint.0, tint.1, tint.2),
        letter: pebbly::settings_ui::badge_letter(name).into(),
    }
}

fn team(id: &str, name: &str, league: &str, abbr: &str, primary: (u8, u8, u8), secondary: (u8, u8, u8), followed: bool) -> Team {
    let path = pebbly::activities::football_worker::crest_path(id);
    let crest = path.exists().then(|| slint::Image::load_from_path(&path).ok()).flatten();
    Team {
        id: id.into(),
        name: name.into(),
        league: league.into(),
        abbr: abbr.into(),
        primary: slint::Color::from_rgb_u8(primary.0, primary.1, primary.2),
        secondary: slint::Color::from_rgb_u8(secondary.0, secondary.1, secondary.2),
        has_crest: crest.is_some(),
        crest: crest.unwrap_or_default(),
        followed,
    }
}

fn model<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(v))
}

/// Sample lists, like a real PC's.
fn sample(ui: &SettingsWindow) {
    let st = ui.global::<Store>();
    st.set_apps(model(vec![
        item("Spotify.exe", "Spotify", "Playing now", true, true, (0x1D, 0xB9, 0x54)),
        item("com.github.th-ch.youtube-music", "YouTube Music", "Shown", true, false, (0xFF, 0x00, 0x33)),
        item("Brave", "Brave", "Hidden", false, false, (0xFB, 0x54, 0x2B)),
    ]));
    st.set_devices(model(vec![
        item("a", "SteelSeries Sonar - Gaming", "Virtual", true, true, (0, 0, 0)),
        item("b", "Galaxy Buds2 (Ekin)", "Bluetooth", true, false, (0, 0, 0)),
        item("c", "Speakers (Realtek)", "Built-in", false, false, (0, 0, 0)),
    ]));
    st.set_sakinah_on(true);
    st.set_calendar_on(true);
    st.set_calendars(model(vec![Item { name: "Work".into(), shown: true, ..Default::default() }]));
    st.set_sakinah_place("Cairo".into());
    st.set_sakinah_located("Cairo · Egypt".into());
    st.set_mail_on(true);
    st.set_mail_address("ahmed@example.com".into());
    st.set_mail_status("connected".into());
    let prayers = [("Fajr", "5:17 am", 0), ("Dhuhr", "11:57 am", 2), ("Asr", "2:45 pm", 0), ("Maghrib", "5:03 pm", 0), ("Isha", "6:26 pm", 0)];
    st.set_sakinah_rows(model(prayers.iter().map(|(name, time, adjust)| PrayerRow { name: (*name).into(), time: (*time).into(), remind: true, adjust: *adjust }).collect()));
    st.set_jira_on(true);
    st.set_sounds(model(["Alarm01", "Alarm02", "Alarm03", "Ring01", "Muted"].iter().map(|s| SharedString::from(*s)).collect()));
    st.set_teams(model(vec![
        team("436", "Fenerbahçe", "Trendyol Süper Lig", "FB", (0x0B, 0x2A, 0x6F), (0xFF, 0xE5, 0x00), true),
        team("364", "Liverpool", "Premier Lig", "LIV", (0xC8, 0x10, 0x2E), (0xFF, 0xFF, 0xFF), true),
    ]));
    st.set_exceptions(model(vec![SharedString::from("vlc.exe"), SharedString::from("mpv.exe")]));
    st.set_api_on(true);
    st.set_api_apps(model(vec![item("a", "Ekin", "ekin.exe", true, false, (0xEB, 0x57, 0x57)), item("b", "Backupper", "python.exe", false, false, (0x2F, 0x80, 0xED))]));
    st.set_buds_status("Earbuds' battery; in the pill on connect and when low".into());
    st.set_version("Version 0.1.0".into());
    st.set_media_live(true);
    st.on_search(|q| model(search_hits(&q)));
    st.on_search_count(|q, page| search_hits(&q).iter().filter(|h| h.page == page).count() as i32);
    st.on_hex_ok(|t| pebbly::settings::parse_hex(&t).is_some());
}

fn search_hits(q: &str) -> Vec<Hit> {
    pebbly::settings_ui::search(q)
        .into_iter()
        .map(|h| Hit {
            page: h.page as i32,
            row: h.row.into(),
            title: h.title.into(),
            path: h.path.into(),
            desc: h.desc.into(),
            mark_start: h.mark_start as i32,
            mark_len: h.mark_len as i32,
        })
        .collect()
}

fn draw_news(out: &str, dark: bool) {
    std::fs::create_dir_all(out).expect("out dir");
    let window = pebbly::slint_shot::install(SCALE);
    let ui = NewsWindow::new().expect("news window");
    ui.global::<Theme>().set_dark(dark);
    news_slides::fill(&ui, None);
    ui.show().expect("show");
    for at in 0..slint::Model::row_count(&ui.get_slides()) {
        ui.set_at(at as i32);
        let path = format!("{out}/news-{at}.png");
        pebbly::slint_shot::shot(&window, 720.0, 580.0, SCALE, Duration::from_millis(500), &path).expect("shot");
        println!("{path}");
    }
}

fn main() {
    let news: Vec<String> = std::env::args().skip_while(|a| a != "--news").skip(1).collect();
    if std::env::args().any(|a| a == "--news") {
        let out = news.first().cloned().unwrap_or_else(|| std::env::temp_dir().join("sheet").to_string_lossy().into_owned());
        return draw_news(&out, news.get(1).map(String::as_str) != Some("light"));
    }
    let win10 = std::env::args().any(|a| a == "--win10");
    let mut args = std::env::args().skip(1).filter(|a| a != "--win10");
    let out = args.next().unwrap_or_else(|| std::env::temp_dir().join("sheet").to_string_lossy().into_owned());
    let dark = args.next().as_deref() != Some("light");
    let width: f32 = args.next().and_then(|w| w.parse().ok()).unwrap_or(1240.0);
    let height: f32 = args.next().and_then(|h| h.parse().ok()).unwrap_or(760.0);
    std::fs::create_dir_all(&out).expect("out dir");
    let window = pebbly::slint_shot::install(SCALE);
    let ui = SettingsWindow::new().expect("settings window");
    ui.global::<Theme>().set_dark(dark);
    pebbly::set_slint_faces!(ui.global::<Theme>());
    sample(&ui);
    ui.global::<Store>().set_blur_available(!win10);
    ui.show().expect("show");
    let settle = Duration::from_millis(500);
    for page in 0..=pebbly::settings_ui::LAST_PAGE as i32 {
        ui.global::<Store>().set_page(page);
        let path = format!("{out}/page-{page}.png");
        pebbly::slint_shot::shot(&window, width, height, SCALE, settle, &path).expect("shot");
        println!("{path}");
    }
    let gmail = 14;
    ui.global::<Store>().set_page(gmail);
    ui.global::<Store>().set_mail_address("".into());
    let path = format!("{out}/page-{gmail}-signed-out.png");
    pebbly::slint_shot::shot(&window, width, height, SCALE, settle, &path).expect("shot");
    println!("{path}");
    ui.global::<Store>().set_page(0);
    ui.global::<Ui>().set_query("opak".into());
    let path = format!("{out}/search.png");
    pebbly::slint_shot::shot(&window, width, height, SCALE, settle, &path).expect("shot");
    println!("{path}");
    ui.global::<Ui>().set_query("".into());
    ui.global::<Ui>().set_dialog(true);
    let path = format!("{out}/dialog.png");
    pebbly::slint_shot::shot(&window, width, height, SCALE, settle, &path).expect("shot");
    println!("{path}");
}
