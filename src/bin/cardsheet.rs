//! Dev tool: renders sample cards to a PNG on a stand-in for the card material, to check card
//! layouts without touching the screen. Usage: `cardsheet [out.png]`.

use pebbly::activities::buds::{BudsSnapshot, Charging, Fit, FitTest, NoiseControl, Place, Touch, Worn};
use pebbly::activities::buds_controls::{AmbientCustom, Buds2Settings, Equalizer, Health};
use pebbly::activities::sakinah::{AdhkarSet, Prayer, PRAYERS};
use pebbly::activities::sakinah_text;
use pebbly::activities::brief::{DayKind, DayRow};
use pebbly::render::card::{fit_brief, BriefPrayers, MailCard, PrayerCard, PrayerTime};
use pebbly::settings::{BudsPcAction, PrayerText, SakinahLanguage};
use pebbly::activities::buds_nearby::Offer;
use pebbly::activities::media::{Caps, MediaSnapshot, Timeline};
use pebbly::platform::audio::{list_outputs, output_volume, picker_order, OutputBus, OutputKind};
use pebbly::activities::live::{AppIcon, LiveState};
use pebbly::render::card::{card_size_dip, card_tint, output_subline, paint_card, AppCard, BudsCard, BudsPage, AwayCard, AwayRow, BriefCard, MusicCard, MusicRow, QuestionCard, QuestionShow, RemindCard, RemindRow, ReminderCard, BriefMatchRow, BriefMusic, BriefWeather, CardContent, CardTeam, JiraAction, JiraBody, JiraCard, JiraRow, ClaudeAsk, ClaudeCard, LiveCard, LyricsView, MediaCard, MediaPage, OutputPage, OutputRow, QueuePage, ShelfCard, ShelfTile, SubTone, WeatherCard, GameCard, WellbeingApp, WellbeingCard, GAME_COVER_DIP};
use pebbly::activities::games::Store;
use pebbly::activities::shelf::{file_kind, op_label, ops, ShelfItem, ShelfOp};
use pebbly::activities::claude::StepKind;
use pebbly::render::crest::Crest;
use pebbly::render::gfx::{rect, Ink, TextKit};
use pebbly::render::layout::Scale;
use windows::core::{Interface, Result, HSTRING};
use windows::Win32::Foundation::GENERIC_WRITE;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT};
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};

/// Sakinah's reminder at Asr, or the day's times before Maghrib.
fn prayer_card(l: SakinahLanguage, reminder: bool) -> CardContent {
    let clock = |min: i64| sakinah_text::clock(min * 60, false, l);
    let p = if reminder { Prayer::Asr } else { Prayer::Maghrib };
    let mut times: Vec<PrayerTime> = PRAYERS
        .iter()
        .zip([317, 717, 885, 1023, 1106])
        .map(|(p, min)| PrayerTime { name: sakinah_text::name(*p, l).into(), time: clock(min), next: *p == Prayer::Maghrib, prayed: matches!(p, Prayer::Fajr | Prayer::Dhuhr) })
        .collect();
    times.insert(1, PrayerTime { name: sakinah_text::sunrise(l).into(), time: clock(410), next: false, prayed: false });
    CardContent::Prayer(Box::new(PrayerCard {
        rtl: l == SakinahLanguage::Arabic,
        title: sakinah_text::heading(p, l),
        sub: format!("{} · Cairo", if reminder { clock(885) } else { sakinah_text::time_left(134 * 60, l) }),
        quote: if reminder { sakinah_text::quote(6, p, PrayerText::Both, l) } else { None },
        times: if reminder { Vec::new() } else { times },
        close: reminder.then(|| sakinah_text::close(l).into()),
        prayed: Some((if reminder { sakinah_text::prayed(l).into() } else { sakinah_text::prayed_one(Prayer::Asr, l) }, 0, Prayer::Asr)),
        adhkar: (!reminder).then(|| sakinah_text::adhkar(AdhkarSet::Evening, l).into()),
    }))
}

/// A Gmail message, alone or among others.
fn mail_card(from: &str, subject: &str, body: &str, place: (usize, usize)) -> CardContent {
    use pebbly::activities::question::lines_estimate;
    CardContent::Mail(Box::new(MailCard {
        from: from.into(),
        address: "omar.adel@example.com".into(),
        when: "2:45 pm".into(),
        subject: subject.into(),
        subject_lines: lines_estimate(subject, 38).min(2),
        body: body.into(),
        lines: lines_estimate(body, 50).min(14),
        rtl: pebbly::activities::mail::is_rtl(body),
        scroll: 0.0,
        place,
    }))
}

fn media(accent: [u8; 3]) -> MediaSnapshot {
    MediaSnapshot {
        id: 1,
        app_id: "com.github.th-ch.youtube-music".into(),
        app_name: "YouTube Music".into(),
        title: "HEAVENLY JUMPSTYLE (Ultra Slowed)".into(),
        artist: "TWXNY, Sxilwix ve Innxcence".into(),
        playing: true,
        timeline: Some(Timeline { start: 0, end: 1_590_000_000, position: 690_000_000, last_updated: 1, rate: Some(1.0), playing: false }),
        can: Caps { play_pause: true, prev: true, next: true, seek: true, shuffle: false, repeat: false },
        shuffle: None,
        repeat: None,
        art: None,
        art_size: (0, 0),
        accent,
        changed_ms: 0,
    }
}

/// A stand-in thumbnail: a diagonal two-colour gradient, opaque (premultiplied BGRA).
/// An app's card (the API), sent by a made-up "Ekin".
fn app_card(title: &str, text: &str, status: &str, progress: Option<u8>, icon: Option<AppIcon>, buttons: &[&str], prompt: bool) -> CardContent {
    app_card_from("Ekin", title, text, status, progress, icon, buttons, prompt)
}

#[allow(clippy::too_many_arguments)]
fn app_card_from(name: &str, title: &str, text: &str, status: &str, progress: Option<u8>, icon: Option<AppIcon>, buttons: &[&str], prompt: bool) -> CardContent {
    CardContent::App(Box::new(AppCard {
        key: 10,
        title: title.into(),
        name: name.into(),
        exe: "ekin.exe".into(),
        text: text.into(),
        status: status.into(),
        progress,
        icon,
        accent: if prompt { (0x5D, 0x57, 0xD2) } else { (0x1D, 0xB9, 0x54) },
        buttons: buttons.iter().map(|b| b.to_string()).collect(),
        prompt,
    }))
}

fn swatch(side: u32, from: [u8; 3], to: [u8; 3]) -> Crest {
    let mut px = Vec::with_capacity((side * side * 4) as usize);
    for y in 0..side {
        for x in 0..side {
            let t = (x + y) as f32 / (2 * side.max(1)) as f32;
            let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t) as u8;
            px.extend_from_slice(&[mix(from[2], to[2]), mix(from[1], to[1]), mix(from[0], to[0]), 255]);
        }
    }
    Crest { px: std::sync::Arc::new(px), size: (side, side) }
}

/// `n` shelf tiles: photos in a few hues and files of every kind without a preview, one long name;
/// `selected` clicked, the footer's chips for them (`said`: one chip's result in its label).
fn shelf(n: usize, hover: Option<usize>, selected: &[usize], said: Option<(ShelfOp, &str)>) -> ShelfCard {
    let side = Scale(1.25).px(75.0) as u32;
    let photo = [([0xE8, 0x6A, 0x3A], [0x8E, 0x2B, 0x5C]), ([0x2F, 0x80, 0xED], [0x56, 0xCC, 0xF2]), ([0x11, 0x99, 0x8E], [0x38, 0xEF, 0x7D])];
    let files = [
        ("screenshot-2026-10-21.png", Some(0)),
        ("report.pdf", None),
        ("Screenshots", None),
        ("presentation-final-final.mp4", Some(1)),
        ("backup.zip", None),
        ("notes.txt", None),
        ("main.rs", None),
        ("theme.mp3", None),
        ("holiday.jpg", Some(2)),
        ("setup.exe", None),
        ("clip.mkv", None),
        ("logo.png", Some(1)),
    ];
    let tiles = (0..n)
        .map(|i| {
            let (name, hue) = files[i % files.len()];
            let kind = file_kind(name, name == "Screenshots");
            let thumb = hue.map(|h: usize| swatch(side, photo[h].0, photo[h].1));
            ShelfTile { name: name.to_string(), thumb, kind, selected: selected.contains(&i) }
        })
        .collect::<Vec<_>>();
    let items: Vec<ShelfItem> = tiles.iter().map(|t| ShelfItem { path: format!(r"C:\Shelf\{}", t.name).into(), name: t.name.clone(), kind: t.kind }).collect();
    let targets: Vec<&ShelfItem> = if selected.is_empty() { items.iter().collect() } else { selected.iter().map(|i| &items[*i]).collect() };
    let chips = ops(&targets)
        .into_iter()
        .map(|op| match said {
            Some((done, text)) if done == op => (op, text.to_string()),
            _ => (op, op_label(op).to_string()),
        })
        .collect();
    ShelfCard { tiles, hover, chips, said: said.map(|(op, _)| op) }
}

/// A picture in Epic's launcher cache on this PC (missing elsewhere: the store's colour shows).
fn epic(md5: &str) -> String {
    format!(r"{}\com.epicgames.eglv2\images\{md5}.jpg", std::env::var("LOCALAPPDATA").unwrap_or_default())
}

/// A Claude card: working with a task list (or thinking), asking for Bash, or done.
/// A game's card with this PC's cached box art (`cover` "" or missing: the store's colour).
fn game_card(store: Store, title: &str, cover: &str, status: &str, detail: &str, progress: Option<f32>, s: &Scale) -> CardContent {
    let (w, h) = (s.px(GAME_COVER_DIP.0).round() as u32, s.px(GAME_COVER_DIP.1).round() as u32);
    let cover = pebbly::render::crest::load_cover(std::path::Path::new(cover), w, h);
    let paused = status.starts_with("Paused");
    CardContent::Game(Box::new(GameCard { store, title: title.into(), cover, status: status.into(), detail: detail.into(), progress, paused }))
}

/// The card a reminder is typed into, with `rows` waiting.
fn remind(typed: &str, hint: &str, rows: usize, more: usize) -> CardContent {
    let waiting = [("buy bread", "Today 18:30"), ("send the signed contract to the landlord", "Tomorrow 09:00"), ("dentist", "Wed 30 Dec 11:15"), ("pay rent", "Every month on the 1st 09:00"), ("team standup", "Every Sun–Thu 10:00 until 5 Jan")];
    let rows = waiting.iter().take(rows).zip(1..).map(|((text, when), id)| RemindRow { id, text: (*text).into(), when: (*when).into() }).collect();
    CardContent::Remind(Box::new(RemindCard { typed: typed.into(), caret: true, hint: hint.into(), ready: hint.contains('·'), rows, more }))
}

fn jira(title: &str, sub: &str, body: JiraBody) -> CardContent {
    CardContent::Jira(Box::new(JiraCard { title: title.into(), sub: sub.into(), wrong: false, back: title != "My tasks", body }))
}

fn jira_rows() -> Vec<JiraRow> {
    use pebbly::activities::jira::Category::*;
    [
        ("PB-12", "Fix login after the session runs out", "In Progress", Doing),
        ("PB-31", "Add dark mode to the settings page and every dialog", "To Do", ToDo),
        ("PB-8", "إصلاح صفحة الدفع", "Waiting for customer", Doing),
        ("OPS-104", "Renew the certificate", "To Do", ToDo),
        ("PB-40", "Write release notes", "In Review", Doing),
        ("PB-41", "Sixth", "To Do", ToDo),
        ("PB-42", "Seventh", "To Do", ToDo),
    ]
    .map(|(key, title, status, category)| JiraRow { key: key.into(), title: title.into(), status: status.into(), category, current: key == "PB-12" })
    .to_vec()
}

fn jira_task() -> JiraBody {
    let rows = vec![
        ("Time", "25 min on PB-31 · not logged yet", Some(JiraAction::Unlogged)),
        ("Focus", "Start 25 min", Some(JiraAction::Focus)),
        ("Title", "Fix login after the session runs out", Some(JiraAction::Title)),
        ("Status", "In Progress", Some(JiraAction::Status)),
        ("Priority", "High", Some(JiraAction::Priority)),
        ("Due date", "5 Dec · overdue", None),
        ("Description", "The login page sends people back to the start", Some(JiraAction::Description)),
    ];
    JiraBody::Task { rows: rows.into_iter().map(|(l, v, a)| (l, v.to_string(), a)).collect() }
}

fn jira_text(text: &str, lines: Option<usize>, chips: Vec<(&'static str, JiraAction)>) -> JiraBody {
    JiraBody::Text { text: text.into(), placeholder: "Say something to the team…", caret: true, lines, chips, busy: false }
}

/// The question card as the app fills it (made-up words).
fn question(show: QuestionShow, asked: &str, answer: &str) -> CardContent {
    let answer = pebbly::activities::question::plain(answer);
    let lines = match show {
        QuestionShow::Idle => 0,
        QuestionShow::Thinking => 1,
        _ => pebbly::activities::question::lines_estimate(&answer, 46),
    };
    let copy = (show == QuestionShow::Answer).then(|| "Copy".to_string());
    CardContent::Question(Box::new(QuestionCard { question: asked.into(), caret: true, show, answer, lines, scroll: None, copy }))
}

/// Back from a lock: one row of each kind (made up).
fn away_card() -> AwayCard {
    use pebbly::activities::away::{self, AwayKind};
    let row = |kind, text: String, time: &str| AwayRow { kind, text, time: time.into(), crest: None };
    AwayCard {
        span: away::span_text(14 * 3600 + 120, 17 * 3600 + 14 * 60),
        rows: vec![
            row(AwayKind::Claude, away::claude_done("pebbly"), "17:09"),
            row(AwayKind::Match, away::goal_text("GS", "FB", (1, 0), "67′"), "16:52"),
            row(AwayKind::Rain { snow: false }, away::rain_text(false).into(), "16:20"),
            row(AwayKind::Game(Store::Epic), away::download_done("Rocket League"), "15:41"),
            row(AwayKind::App((0x58, 0x65, 0xF2)), away::app_text("Discord", "Ekin: is there a match tonight?"), "15:03"),
            row(AwayKind::Battery, away::battery_text(15), "14:30"),
        ],
        more: 2,
    }
}

fn claude_card(state: LiveState, thinking: bool, ask: bool, focus: bool) -> ClaudeCard {
    let steps = if thinking {
        vec![]
    } else {
        vec![
            (StepKind::Edit, "Editing: pill.rs".to_string()),
            (StepKind::Run, "Running: Run the tests".to_string()),
            (StepKind::Search, "Searching: paint_shelf".to_string()),
        ]
    };
    ClaudeCard {
        key: 1,
        title: "pebbly".into(),
        state,
        status: match state {
            LiveState::Run => "Working · 3:12".into(),
            LiveState::Wait => "Asking permission".into(),
            _ => "Bitti · 12 dk · 9 dosya".into(),
        },
        tasks: (!thinking && state == LiveState::Run).then(|| (3, 7, Some("Pill and card drawings".to_string()))),
        steps,
        summary: (state == LiveState::Done).then(|| "The shelf now takes ShareX's screenshots too; tests and clippy are clean, Pebbly restarted.".to_string()),
        ask: ask.then(|| ClaudeAsk { key: 7, tool: "Bash".into(), detail: "cargo build --profile quick --bin pebbly --bin pebbly-settings".into(), answerable: true }),
        can_focus: focus,
    }
}

fn main() -> Result<()> {
    let out = std::env::args().nth(1).unwrap_or_else(|| std::env::temp_dir().join("cardsheet.png").to_string_lossy().into_owned());
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
    let s = Scale(1.25);
    // The Buds manager: a Buds2 (made-up readings) on every page, then a model whose settings
    // aren't read here.
    let touch = Touch { on: true, gestures: 0x3F, hold: [2, 2], calls: true };
    let settings = Buds2Settings { eq: Equalizer::BassBoost, ambient: 1, seamless: true, anc_one: Some(false), custom: Some(AmbientCustom { on: true, left: 1, right: 2, tone: 3 }), edge_tap: Some(true), sidetone: Some(false) };
    let buds2 = BudsSnapshot {
        left: 93,
        right: 83,
        case: Some(60),
        noise: Some(NoiseControl::Anc),
        worn: Worn { left: false, right: true },
        touch: Some(touch),
        place: [Place::InCase, Place::Worn],
        charging: Some(Charging { left: true, ..Default::default() }),
        model: Some(316),
        settings: Some(settings),
    };
    let buds = BudsCard {
        b: buds2,
        health: Some(Health { temp: [35.9, 34.1], volt: [4.30, 4.01] }),
        firmware: Some("R177XXU0AXL3".into()),
        capacity: Some(58),
        remaining: Some(pebbly::activities::buds_controls::remaining_text(200)),
        ..Default::default()
    };
    let out_of_ears = BudsSnapshot { worn: Worn::default(), place: [Place::Out, Place::Out], charging: Some(Charging::default()), ..buds2 };
    let pc = BudsSnapshot { touch: Some(Touch { hold: [5, 6], ..touch }), ..buds2 };
    let buds_cards = [
        buds.clone(),
        BudsCard { page: BudsPage::Noise, ..buds.clone() },
        BudsCard { page: BudsPage::Equalizer, ..buds.clone() },
        BudsCard { page: BudsPage::Find, ..buds.clone() },
        BudsCard { page: BudsPage::Find, b: out_of_ears, finding: true, muted: [true, false], ..buds.clone() },
        BudsCard { page: BudsPage::Touch, b: pc, pc_action: BudsPcAction::PlayPause, ..buds.clone() },
        BudsCard { page: BudsPage::Advanced, fit: FitTest::Done(Fit::Good, Fit::Bad), ..buds.clone() },
        BudsCard { page: BudsPage::System, ..buds.clone() },
        BudsCard { b: BudsSnapshot { left: 68, right: 74, case: Some(60), noise: Some(NoiseControl::Anc), ..Default::default() }, ..Default::default() },
        BudsCard { b: BudsSnapshot { model: Some(314), place: [Place::Worn, Place::Worn], charging: Some(Charging { case: true, ..Default::default() }), ..buds2 }, ..buds.clone() },
        // Other generations: their renders, and the stem models' case.
        BudsCard { b: BudsSnapshot { model: Some(299), settings: None, ..buds2 }, ..buds.clone() },
        BudsCard { b: BudsSnapshot { model: Some(340), settings: None, ..buds2 }, ..buds.clone() },
        BudsCard { b: BudsSnapshot { model: Some(361), settings: None, ..buds2 }, ..buds.clone() },
        // The offer to connect: asking (a Buds2), connecting (a Buds3 Pro), failed.
        BudsCard { b: BudsSnapshot { model: Some(316), ..Default::default() }, page: BudsPage::Offer, offer: Some(Offer::Asking { since: 0 }), ..Default::default() },
        BudsCard { b: BudsSnapshot { model: Some(340), ..Default::default() }, page: BudsPage::Offer, offer: Some(Offer::Connecting { since: 0 }), ..Default::default() },
        BudsCard { b: BudsSnapshot { model: Some(316), ..Default::default() }, page: BudsPage::Offer, offer: Some(Offer::Failed { at: 0 }), ..Default::default() },
    ];

    // The output page with the devices of this PC, as the app would build it.
    let devices = list_outputs();
    let order = picker_order(&devices);
    let rows: Vec<OutputRow> = order
        .iter()
        .enumerate()
        .map(|(i, &d)| {
            let d = &devices[d];
            let is_buds = d.bus == OutputBus::Bluetooth && d.name.contains("Buds");
            let sub = if i == 0 && !is_buds { "Playing now".to_string() } else { output_subline(d.bus, is_buds.then_some(&buds.b)) };
            let tone = if i == 2 { SubTone::Busy } else { SubTone::Normal };
            OutputRow { name: d.name.clone(), kind: d.kind, earbuds: d.kind == OutputKind::Bluetooth && is_buds, sub, tone }
        })
        .collect();
    let volume = order.first().and_then(|&i| output_volume(&devices[i].id)).map(|v| v.min(0.62));
    let accent = [0xC6, 0x8F, 0x2E];
    let mut output = MediaCard::new(media(accent), 0, Some("SteelSeries Sonar - Gaming".into()), None, (0, 2), None);
    output.page = MediaPage::Output(Box::new(OutputPage { subtitle: "YouTube Music · HEAVENLY JUMPSTYLE".into(), rows, volume, muted: false, scroll: 0 }));
    let mut player = MediaCard::new(media(accent), 0, Some("SteelSeries Sonar - Gaming".into()), None, (0, 2), None);
    player.lyrics = Some(LyricsView { before: None, prev: None, current: None, next: None, progress: 1.0 });
    // Shuffle on and repeat on the one track: the buttons' "on" look.
    player.m.can.shuffle = true;
    player.m.can.repeat = true;
    player.m.shuffle = Some(true);
    player.m.repeat = Some(true);
    player.repeat_one = true;
    // The lyrics view: the line before, the one on (long enough to wrap), the next.
    let mut lyrics = MediaCard::new(media(accent), 0, Some("SteelSeries Sonar - Gaming".into()), None, (0, 2), None);
    lyrics.pinned = true;
    lyrics.lyrics = Some(LyricsView {
        prev: Some("We walked all night".into()),
        current: Some("Even as the city lights went out, our hands never parted".into()),
        next: Some("Sabah olunca".into()),
        before: None,
        progress: 1.0,
    });
    lyrics.show_lyrics = true;
    // The same, halfway through moving up to a new line.
    let mut moving = MediaCard::new(media(accent), 0, Some("SteelSeries Sonar - Gaming".into()), None, (0, 2), None);
    moving.lyrics = Some(LyricsView {
        before: Some("We walked all night".into()),
        prev: Some("Even as the city lights went out, our hands never parted".into()),
        current: Some("Sabah olunca".into()),
        next: Some("We were in the same place again".into()),
        progress: 0.4,
    });
    moving.show_lyrics = true;
    // Spotify: the heart (full) and the queue button, with the lyrics chip moved in; its queue.
    let mut liked = MediaCard::new(media([0x1E, 0x9E, 0x50]), 0, Some("SteelSeries Sonar - Gaming".into()), None, (0, 2), None);
    liked.m.app_name = "Spotify".into();
    liked.spotify = true;
    liked.liked = true;
    liked.app_volume = Some(0.64);
    liked.lyrics = Some(LyricsView { before: None, prev: None, current: None, next: None, progress: 1.0 });
    let mut volume = liked.clone();
    volume.volume_open = true;
    let mut queue = liked.clone();
    let rows = [("When Morning Comes", "Night Riders"), ("GEM DELÍRIO (Slowed)", "ZXVRF"), ("Even as the city lights went out, our hands never parted", "A Long Artist Name, Another One"), ("Midnight City", "M83"), ("A podcast episode", "A Show"), ("Sixth", "On scroll")];
    let rows = rows.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
    queue.page = MediaPage::Queue(Box::new(QueuePage { subtitle: "Spotify · HEAVENLY JUMPSTYLE".into(), rows, status: None, scroll: 0, search: None }));
    let mut queue_empty = liked.clone();
    queue_empty.page = MediaPage::Queue(Box::new(QueuePage {
        subtitle: "No Spotify link copied".into(),
        rows: vec![],
        status: Some("Nothing in the queue. Copy a song's link in Spotify, then press Add link.".into()),
        scroll: 0,
        search: None,
    }));
    // The queue page searching: what's typed with the caret, and the songs found.
    let mut found = liked.clone();
    let rows = [("Midnight City", "M83"), ("Midnight Train", "Dana Kay"), ("Midnight Rain", "Taylor Swift"), ("After Midnight", "Eric Clapton"), ("Midnight Sky", "Miley Cyrus"), ("Midnight Blue", "ELO")];
    found.page = MediaPage::Queue(Box::new(QueuePage { subtitle: String::new(), rows: rows.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(), status: None, scroll: 0, search: Some(("midnight".into(), true)) }));
    let mut search_empty = liked.clone();
    search_empty.page = MediaPage::Queue(Box::new(QueuePage { subtitle: String::new(), rows: vec![], status: Some("Type a song or an artist, then press Enter.".into()), scroll: 0, search: Some((String::new(), true)) }));
    let hour =|h: &str, s: &str, t: &str| (h.to_string(), s.to_string(), t.to_string());
    let weather = WeatherCard {
        city: "İstanbul".into(),
        symbol: "🌙".into(),
        temp: "18°".into(),
        summary: "Clear · Low 11° · High 21°".into(),
        hours: vec![hour("20:00", "🌙", "18°"), hour("21:00", "🌙", "17°"), hour("22:00", "⛅", "15°"), hour("23:00", "☁\u{FE0F}", "15°"), hour("00:00", "🌧\u{FE0F}", "14°"), hour("01:00", "🌫\u{FE0F}", "14°")],
        fx: pebbly::activities::weather::WeatherFx::ClearNight,
        alert: None,
    };
    let windy = WeatherCard {
        summary: "Overcast · Low 9° · High 14°".into(),
        symbol: "☁\u{FE0F}".into(),
        temp: "12°".into(),
        fx: pebbly::activities::weather::WeatherFx::Clouds,
        alert: Some((pebbly::activities::weather_alert::AlertKind::Wind, "Strong wind".into(), "65 km/sa · 21:00".into())),
        ..weather.clone()
    };
    let team = |code: &str, primary: [u8; 3], secondary: [u8; 3]| CardTeam { name: code.into(), code: code.into(), palette: pebbly::render::color::team_palette(primary, secondary), crest: None };
    let (fb, gs, efes) = (team("FB", [0x0B, 0x1E, 0x5B], [0xFF, 0xED, 0x00]), team("GS", [0xA9, 0x00, 0x32], [0xFD, 0xB9, 0x12]), team("EFS", [0x00, 0x2E, 0x6D], [0xE3, 0x1E, 0x24]));
    let cover = swatch(120, [0xE8, 0x6A, 0x3A], [0x8E, 0x2B, 0x5C]);
    let full = BriefCard {
        greeting: "Good morning, Ekin".into(),
        date: "Thursday, October 22".into(),
        weather: Some(BriefWeather {
            symbol: "⛅".into(),
            temp: "17°".into(),
            summary: "Partly cloudy · 11° / 21°".into(),
            hours: vec![hour("09:00", "⛅", "17°"), hour("10:00", "⛅", "18°"), hour("11:00", "☀\u{FE0F}", "19°"), hour("12:00", "☀\u{FE0F}", "20°"), hour("13:00", "☁\u{FE0F}", "20°"), hour("14:00", "🌧\u{FE0F}", "18°")],
            rain: Some("Rain around 14:00".into()),
            fx: pebbly::activities::weather::WeatherFx::Clouds,
        }),
        day: vec![],
        prayers: None,
        matches: vec![
            BriefMatchRow { home: efes.clone(), away: fb.clone(), status: "Q3 04:12 · Live".into(), live: true },
            BriefMatchRow { home: fb.clone(), away: gs.clone(), status: "20:00 · Süper Lig".into(), live: false },
            BriefMatchRow { home: gs.clone(), away: fb.clone(), status: "2–1 · Yesterday".into(), live: false },
        ],
        music: Some(BriefMusic { title: "GEM DELÍRIO (Slowed)".into(), artist: "ZXVRF".into(), art: Some(cover.px.clone()), art_size: cover.size, playing: false }),
        screen: None,
        away: Some((format!("{} · {}", "While you were away", pebbly::activities::away::count_text(4)), pebbly::activities::away::claude_done("pebbly"))),
    };
    let short = BriefCard {
        greeting: "Good evening".into(),
        date: "Pazar, 4 Ocak".into(),
        weather: None,
        day: vec![],
        prayers: None,
        matches: vec![],
        music: Some(BriefMusic { title: "Sabah olunca".into(), artist: "Night Riders".into(), art: None, art_size: (0, 0), playing: true }),
        screen: Some(("Screen time · 3 h 40 min".into(), "Today · VS Code 1 h 50 min".into())),
        away: None,
    };
    // A full day: the rows and the prayer times stay, the rest makes room for them.
    let day_row = |kind, head: &str, sub: &str| DayRow { kind, head: head.into(), sub: sub.into(), url: None };
    let prayers = |l| match prayer_card(l, false) {
        CardContent::Prayer(p) => Some(BriefPrayers { rtl: p.rtl, times: p.times }),
        _ => None,
    };
    let day = BriefCard {
        day: vec![
            day_row(DayKind::Meetings, "3 meetings today", "10:00 · Standup"),
            day_row(DayKind::Tasks, "5 open tasks", "PB-12 The sign-in window closes before the answer comes back"),
            day_row(DayKind::Mail, "4 unread emails", "Omar, GitHub, Jira"),
        ],
        prayers: prayers(SakinahLanguage::English),
        ..full.clone()
    };
    let free = BriefCard { day: vec![day_row(DayKind::Meetings, "No meetings today", "")], prayers: prayers(SakinahLanguage::Arabic), weather: None, ..full.clone() };
    let cards = [
        CardContent::Brief(Box::new(fit_brief(day, 570.0))),
        CardContent::Brief(Box::new(fit_brief(free, 570.0))),
        CardContent::Brief(Box::new(full)),
        CardContent::Brief(Box::new(short)),
        CardContent::Media(Box::new(player)),
        CardContent::Media(Box::new(lyrics)),
        CardContent::Media(Box::new(moving)),
        CardContent::Media(Box::new(output)),
        CardContent::Media(Box::new(liked)),
        CardContent::Media(Box::new(volume)),
        CardContent::Media(Box::new(queue)),
        CardContent::Media(Box::new(queue_empty)),
        CardContent::Media(Box::new(found)),
        CardContent::Media(Box::new(search_empty)),
        CardContent::Buds(buds_cards[0].clone()),
        CardContent::Buds(buds_cards[1].clone()),
        CardContent::Buds(buds_cards[2].clone()),
        CardContent::Buds(buds_cards[3].clone()),
        CardContent::Buds(buds_cards[4].clone()),
        CardContent::Buds(buds_cards[5].clone()),
        CardContent::Buds(buds_cards[6].clone()),
        CardContent::Buds(buds_cards[7].clone()),
        CardContent::Buds(buds_cards[8].clone()),
        CardContent::Buds(buds_cards[9].clone()),
        CardContent::Buds(buds_cards[10].clone()),
        CardContent::Buds(buds_cards[11].clone()),
        CardContent::Buds(buds_cards[12].clone()),
        CardContent::Buds(buds_cards[13].clone()),
        CardContent::Buds(buds_cards[14].clone()),
        CardContent::Buds(buds_cards[15].clone()),
        CardContent::Weather(Box::new(weather)),
        CardContent::Weather(Box::new(windy)),
        CardContent::Wellbeing(Box::new(WellbeingCard {
            total: "3 sa 40 dk".into(),
            caption: "Today · 25 min less than yesterday".into(),
            week: [0.62, 0.8, 0.45, 1.0, 0.7, 0.55, 0.68],
            days: ["Th", "Fr", "Sa", "Su", "Mo", "Tu", "We"],
            apps: [("VS Code", "1 sa 50 dk", 1.0), ("Brave", "52 dk", 0.47), ("Discord", "31 dk", 0.28), ("Fortnite", "20 dk", 0.18), ("File Explorer", "7 dk", 0.06)]
                .into_iter()
                .map(|(name, time, share)| WellbeingApp { name: name.into(), icon: None, time: time.into(), share })
                .collect(),
            music: Some(("This week's music · 6 h 20 min".into(), "Midnight Train · Dana Kay".into())),
        })),
        CardContent::Music(Box::new(MusicCard {
            total: "6 sa 20 dk".into(),
            caption: pebbly::activities::music::week_caption(142, Some("Dana Kay")),
            tracks: [
                ("Midnight Train", "Dana Kay", 14, (0x1D, 0xB9, 0x54)),
                ("Sabah Olunca", "Night Riders", 11, (0xE8, 0x6A, 0x3A)),
                ("Blue Doors", "Ekin & Lale", 9, (0x2F, 0x80, 0xED)),
                ("The Really Very Long Name of a Long Song (Acoustic Version)", "Dana Kay", 7, (0x9B, 0x6B, 0xFF)),
                ("Kuzey", "Lale", 1, (0x8A, 0x93, 0xB4)),
            ]
            .into_iter()
            .map(|(title, artist, plays, accent)| MusicRow { title: title.into(), artist: artist.into(), plays: pebbly::activities::music::plays_text(plays), accent })
            .collect(),
            artists: vec![("Dana Kay".into(), "2 sa 10 dk".into()), ("Night Riders".into(), "1 sa 5 dk".into()), ("Ekin".into(), "48 dk".into())],
            accent: (0x1D, 0xB9, 0x54),
        })),
        CardContent::Away(Box::new(away_card())),
        prayer_card(SakinahLanguage::English, true),
        prayer_card(SakinahLanguage::Arabic, true),
        prayer_card(SakinahLanguage::English, false),
        prayer_card(SakinahLanguage::Arabic, false),
        CardContent::Reminder(ReminderCard { id: 1, text: "call Omar".into(), when: "17:00".into() }),
        CardContent::Reminder(ReminderCard { id: 1, text: "send the signed contract to the landlord".into(), when: "17:00 · +2 more".into() }),
        remind("", "Say what and when: at 5, on 5 jan, every day at 9", 0, 0),
        remind("call Omar at 5", "Today 17:00 · call Omar", 2, 0),
        remind("team standup every weekday at 10 until 5 jan", "Every Sun–Thu 10:00 until 5 Jan, first Tomorrow · team standup", 1, 0),
        remind("call Omar", "Add when: at 5, on 5 jan, every day at 9", 5, 3),
        jira("My tasks", "Pick the one you're working on", JiraBody::Tasks { rows: jira_rows(), scroll: 0, note: String::new(), settings: false }),
        jira("My tasks", "Jira", JiraBody::Tasks { rows: Vec::new(), scroll: 0, note: "Sign in to Jira in Pebbly's settings to see your tasks.".into(), settings: true }),
        jira("PB-12", "Working on this", jira_task()),
        jira("PB-12", "Fix login after the session runs out", JiraBody::Focus { time: "15:47".into(), label: "9 min so far".into(), part: 0.37, paused: false }),
        jira("PB-12", "Fix login after the session runs out", JiraBody::Focus { time: "15:47".into(), label: "Paused · 9 min so far".into(), part: 0.37, paused: true }),
        jira("Move to", "PB-12 · now In Progress", JiraBody::Choices { rows: ["To Do", "In Review", "Done"].map(|n| (n.to_string(), false)).to_vec(), scroll: 0, note: String::new() }),
        jira("Priority", "PB-12", JiraBody::Choices { rows: ["Highest", "High", "Medium", "Low", "Lowest"].map(|n| (n.to_string(), n == "High")).to_vec(), scroll: 0, note: String::new() }),
        jira("Due date", "PB-12 · Enter to save", jira_text("2026-12-31", None, vec![("Today", JiraAction::DueIn(Some(0))), ("Tomorrow", JiraAction::DueIn(Some(1))), ("None", JiraAction::DueIn(None))])),
        jira("Comment", "PB-12 · Shift+Enter for a new line", jira_text("", Some(1), Vec::new())),
        jira("Description", "PB-12 · Shift+Enter for a new line", jira_text(&"The login page sends people back to the start when their session ran out.\n\nSteps:\nسجّل الدخول ثم انتظر ساعة\n".repeat(3), Some(14), Vec::new())),
        mail_card("Omar Adel", "Lunch tomorrow?", "Hi Ahmed,\n\nAre you free for lunch tomorrow at one? There is a new place near the office.\n\nOmar", (0, 3)),
        mail_card("عمر عادل", "موعد الاجتماع", "مرحبًا أحمد،\n\nتم نقل الاجتماع إلى الساعة العاشرة صباح الغد. هل يناسبك هذا الموعد؟\n\nعمر", (1, 3)),
        mail_card("GitHub", "[AhmedAyman22/pebbly] A long subject line that has to go on in a second line and then ends in an ellipsis", &"A long message goes on past the end of its card, and the wheel scrolls the rest of it into view. ".repeat(14), (0, 1)),
        question(QuestionShow::Idle, "", ""),
        question(QuestionShow::Thinking, "How do I reverse a Vec in Rust?", ""),
        question(
            QuestionShow::Answer,
            "How do I reverse a Vec in Rust?",
            "Use `v.reverse()` to reverse it **in place**.\n\nIf you want a new vector:\n- `v.iter().rev().cloned().collect::<Vec<_>>()`\n- or `v.into_iter().rev().collect()`",
        ),
        question(QuestionShow::Answer, &"A very long question shows its end when it outgrows the box, with the caret after it ".repeat(2), &"A long answer scrolls; the card grows to fourteen lines, the rest is read with the wheel. ".repeat(12)),
        question(QuestionShow::Problem, "merhaba", "Claude Code isn't signed in: type claude in a terminal and sign in once with /login."),
        game_card(Store::Steam, "THE FINALS", r"C:\Program Files (x86)\Steam\appcache\librarycache\2073850\6d9cfdeaea9f822d8f4af42d8f0dbd083e81f64e\library_capsule.jpg", "Downloading · 48%", "1.2 GB / 2.5 GB · 18 MB/s · ~2 min left", Some(0.48), &s),
        game_card(Store::Epic, "Fortnite", &epic("39cbca1529a42219a35ddece5acaf84f"), "Updating · 4:12", "Started 22:41", None, &s),
        game_card(Store::Epic, "Rocket League", "", "Oynuyor · 34 dk", "Started 21:10", None, &s),
        game_card(Store::Epic, "Arcade Paradise", &epic("060836f13d8973394299024e8a0df87a"), "Paused · 18%", "482 MB / 2,5 GB", Some(0.189), &s),
        CardContent::Shelf(shelf(1, None, &[], None)),
        CardContent::Shelf(shelf(5, Some(1), &[0], Some((ShelfOp::CopyText, "Copied")))),
        CardContent::Shelf(shelf(12, None, &[0, 8, 11], None)),
        CardContent::Shelf(shelf(12, Some(5), &[], None)),
        CardContent::Shelf(shelf(1, None, &[], Some((ShelfOp::CopyText, "Copied · no recognizer for this language")))),
        CardContent::Claude(Box::new(claude_card(LiveState::Run, true, false, false))),
        CardContent::Claude(Box::new(claude_card(LiveState::Run, false, false, true))),
        CardContent::Claude(Box::new(claude_card(LiveState::Wait, false, true, true))),
        CardContent::Claude(Box::new(claude_card(LiveState::Done, false, false, true))),
        CardContent::Live(LiveCard { key: 2, title: "cargo build --release".into(), text: "pebbly-settings derleniyor".into(), status: "40%".into(), progress: Some(40), claude: false, state: LiveState::Run }),
        app_card("Deploy ready", "Push main to staging? Tests passed, 3 commits.", "", None, Some(AppIcon::Glyph('\u{E8B7}')), &["No", "Send"], false),
        app_card("Backing up", "Documents folder", "40%", Some(40), Some(AppIcon::Image { id: 1, src: swatch(s.px(40.0) as u32, [0x2F, 0x80, 0xED], [0x56, 0xCC, 0xF2]) }), &["Stop"], false),
        app_card("Ekin", r"C:\Apps\Ekin\ekin.exe", "", None, Some(AppIcon::Image { id: 2, src: swatch(s.px(40.0) as u32, [0xF2, 0x99, 0x4A], [0xEB, 0x57, 0x57]) }), &[], true),
        app_card("Backup finished", &"12 files copied, 48 MB; three old backups deleted to free disk space. ".repeat(2), "", None, None, &[], false),
        // The worst a name, a path and labels can do: the exe and Sustur still show whole.
        app_card_from(&"W".repeat(32), "Uzun adlar", "Buttons and the name are cut when they don't fit.", "40%", Some(40), None, &["Remind me later", "Download now and"], false),
        app_card_from(&"W".repeat(32), &"W".repeat(32), r"C:\Users\Ekin\AppData\Local\Programs\A Long Folder Name\Another Subfolder\ekin.exe", "", None, None, &[], true),
    ];

    let text = TextKit::new()?;
    let pad = 24.0;
    let sizes: Vec<(f32, f32)> = cards.iter().map(card_size_dip).map(|(w, h)| (s.even_px(w), s.px(h))).collect();
    let (w, h) = (sizes.iter().map(|(w, _)| w + pad).sum::<f32>() + pad, sizes.iter().map(|(_, h)| *h).fold(0.0, f32::max) + 2.0 * pad);
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let bmp = wic.CreateBitmap(w as u32, h as u32, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad)?;
        // Factory7: its device contexts draw SVG (the Buds card's icons).
        let d2f: ID2D1Factory7 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        };
        let rt = d2f.CreateWicBitmapRenderTarget(&bmp, &props)?;
        let dc: ID2D1DeviceContext = rt.cast()?;
        dc.BeginDraw();
        dc.Clear(Some(&D2D1_COLOR_F { r: 0.12, g: 0.12, b: 0.14, a: 1.0 }));
        dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        dc.SetTextRenderingParams(&text.params);
        let ink = Ink { dc: &dc, text: &text };
        let mut x = pad;
        for (card, (cw, ch)) in cards.iter().zip(&sizes) {
            // Stand-in for the blurred material: the flat fallback plus the album tint.
            let radius = s.px(pebbly::render::card::card_radius_dip(card));
            ink.rrect(rect(x, pad, *cw, *ch), radius, [0.11, 0.11, 0.12, 0.96])?;
            if let Some((top, bottom)) = card_tint(card) {
                let c = |k: windows::UI::Color| [k.R as f32 / 255.0, k.G as f32 / 255.0, k.B as f32 / 255.0, k.A as f32 / 255.0];
                ink.vgradient(rect(x, pad, *cw, *ch), radius, c(top), c(bottom))?;
            }
            let mut saved = windows_numerics::Matrix3x2::default();
            dc.GetTransform(&mut saved);
            let moved = windows_numerics::Matrix3x2 { M31: saved.M31 + x, M32: saved.M32 + pad, ..saved };
            dc.SetTransform(&moved);
            paint_card(&ink, card, &s, *cw, *ch)?;
            dc.SetTransform(&saved);
            x += cw + pad;
        }
        dc.EndDraw(None, None)?;

        let stream = wic.CreateStream()?;
        stream.InitializeFromFilename(&HSTRING::from(out.as_str()), GENERIC_WRITE.0)?;
        let encoder = wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        encoder.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
        let frame = frame.expect("png frame");
        frame.Initialize(None)?;
        frame.SetSize(w as u32, h as u32)?;
        let mut format = GUID_WICPixelFormat32bppPBGRA;
        frame.SetPixelFormat(&mut format)?;
        frame.WriteSource(&bmp, std::ptr::null())?;
        frame.Commit()?;
        encoder.Commit()?;
    }
    println!("{out}");
    Ok(())
}
