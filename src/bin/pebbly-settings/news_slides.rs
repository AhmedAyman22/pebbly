//! The news as the window's slides; the dev sheet (settingsheet) draws them too.

use pebbly::news::{slides, Slide};
use pebbly::update::Version;
use pebbly_ui::{NewsSlide, NewsWindow};
use slint::{ModelRc, SharedString, VecModel};

fn texts(all: &[&'static str]) -> ModelRc<SharedString> {
    ModelRc::new(VecModel::from(all.iter().map(|t| SharedString::from(*t)).collect::<Vec<_>>()))
}

fn slide(s: &Slide) -> NewsSlide {
    NewsSlide {
        title: s.title.into(),
        text: s.text.into(),
        page: s.page as i32,
        tint: slint::Color::from_rgb_u8(s.tint.0, s.tint.1, s.tint.2),
        icon: s.icon.into(),
        pill_head: s.pill.0.into(),
        pill_sub: s.pill.1.into(),
        card: s.card.into(),
        rows: texts(s.rows),
        chips: texts(s.chips),
    }
}

/// Sets the window's slides: the news since `since`, or the newest release's.
pub fn fill(ui: &NewsWindow, since: Option<Version>) {
    ui.set_slides(ModelRc::new(VecModel::from(slides(since).into_iter().map(slide).collect::<Vec<_>>())));
}
