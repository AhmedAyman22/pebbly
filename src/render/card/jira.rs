//! The Jira card: the open tasks, the one being worked on with its details, the pages that
//! change one of them.

use super::*;
use crate::activities::jira::{Category, VISIBLE_ROWS};
use crate::render::pill::{JIRA_ACCENT, JIRA_ICON};

/// What the card's page asks the app for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JiraAction {
    Back,
    /// The list's task (its row): the one being worked on from now.
    Pick(usize),
    /// Starts a focus session on the task, or shows the one there is.
    Focus,
    /// Pauses or goes on.
    FocusToggle,
    FocusMore,
    /// Ends it; its time is logged.
    FocusFinish,
    /// Asks before its time is thrown away.
    FocusDiscard,
    /// Time Jira didn't take.
    Unlogged,
    Status,
    Priority,
    Title,
    Description,
    Due,
    Comment,
    /// The open choice list's row.
    Choose(usize),
    /// A due date this many days from today; `None`: no date.
    DueIn(Option<i64>),
    Save,
    /// No task is being worked on any more.
    PutDown,
    Browse,
    Settings,
}

/// A page, ready to paint.
#[derive(Clone, Debug, PartialEq)]
pub struct JiraCard {
    pub title: String,
    pub sub: String,
    /// `sub` is a problem.
    pub wrong: bool,
    pub back: bool,
    pub body: JiraBody,
}

#[derive(Clone, Debug, PartialEq)]
pub enum JiraBody {
    /// `note`: what stands in an empty list's place; `settings`: with a button to the settings.
    Tasks { rows: Vec<JiraRow>, scroll: usize, note: String, settings: bool },
    /// Label, value, and what a click changes (`None`: Jira doesn't let it).
    Task { rows: Vec<(&'static str, String, Option<JiraAction>)> },
    /// A focus session: the time left, what it says under it, how much is done (0 to 1).
    Focus { time: String, label: String, part: f32, paused: bool },
    /// Names, the one it is now ticked.
    Choices { rows: Vec<(String, bool)>, scroll: usize, note: String },
    /// `lines`: a box of this many lines, else one line. `chips` stand beside "Save".
    Text { text: String, placeholder: &'static str, caret: bool, lines: Option<usize>, chips: Vec<(&'static str, JiraAction)>, busy: bool },
}

#[derive(Clone, Debug, PartialEq)]
pub struct JiraRow {
    pub key: String,
    pub title: String,
    pub status: String,
    pub category: Category,
    /// The one being worked on.
    pub current: bool,
}

// The parts (DIP): the header, a task's row and a choice's, the empty list's line, a line of the
// text box, the footer with the gap above it.
const HEADER: f32 = 64.0;
const TASK_ROW: f32 = 54.0;
const ROW: f32 = 42.0;
const NOTE: f32 = 72.0;
const LINE: f32 = 19.0;
const FOOTER: f32 = 46.0;
/// The focus session's panel.
const FOCUS: f32 = 104.0;
/// The text box grows to this many lines; a longer text shows its end.
const MAX_LINES: usize = 10;

pub fn jira_height_dip(c: &JiraCard) -> f32 {
    let list = |rows: usize, row: f32| if rows == 0 { NOTE } else { rows.min(VISIBLE_ROWS) as f32 * row };
    let body = match &c.body {
        JiraBody::Tasks { rows, settings, .. } => list(rows.len(), TASK_ROW) + if *settings { FOOTER } else { 0.0 },
        JiraBody::Task { rows } => rows.len() as f32 * ROW + 8.0 + FOOTER,
        JiraBody::Focus { .. } => FOCUS + FOOTER,
        JiraBody::Choices { rows, .. } => list(rows.len(), ROW + 4.0),
        JiraBody::Text { lines, .. } => lines.map_or(40.0, |n| n.clamp(3, MAX_LINES) as f32 * LINE + 24.0) + FOOTER,
    };
    HEADER + body + 12.0
}

impl Painter<'_, '_> {
    pub(super) fn jira(&mut self, c: &JiraCard) -> Result<()> {
        let d = |v: f32| v * self.s.0;
        let (r, g, b) = JIRA_ACCENT;
        let accent = rgba(r, g, b, 1.0);
        let glyphs = |size: f32, a: f32| TextStyle::new(Face::Icons, Weight::Regular, d(size), white(a)).centered();
        let mark = rect(d(16.0), d(16.0), d(36.0), d(36.0));
        if c.back {
            self.ink.rrect(mark, d(18.0), white(0.12))?;
            self.ink.text(&glyph(Icon::Back).to_string(), mark, &glyphs(15.0, 1.0))?;
            self.hits.push((mark, CardAction::Jira(JiraAction::Back)));
        } else {
            self.ink.rrect(mark, d(18.0), accent)?;
            self.ink.svg(JIRA_ICON, mark, white(1.0))?;
        }
        let task = matches!(c.body, JiraBody::Task { .. });
        let text_w = self.w - d(62.0) - d(if task { 60.0 } else { 20.0 });
        let title = TextStyle::new(Face::Text, Weight::SemiBold, d(16.0), white(1.0)).top().ellipsis();
        self.ink.text(&c.title, rect(d(62.0), d(15.0), text_w, d(22.0)), &title)?;
        let tone = if c.wrong { rgba(0xFF, 0x8A, 0x80, 1.0) } else { white(0.65) };
        let sub = TextStyle::new(Face::Text, Weight::Regular, d(12.0), tone).top().ellipsis();
        self.ink.text(&c.sub, rect(d(62.0), d(37.0), text_w, d(16.0)), &sub)?;
        if task {
            let close = rect(self.w - d(54.0), d(14.0), d(40.0), d(40.0));
            self.ink.text(&glyph(Icon::Close).to_string(), close, &glyphs(14.0, 0.8))?;
            self.hits.push((close, CardAction::Jira(JiraAction::PutDown)));
        }

        let footer = self.h - d(12.0 + 34.0);
        match &c.body {
            JiraBody::Tasks { rows, scroll, note, settings } => {
                if rows.is_empty() {
                    self.jira_note(note)?;
                }
                for (i, row) in rows.iter().enumerate().skip(*scroll).take(VISIBLE_ROWS) {
                    let area = rect(d(12.0), d(HEADER + (i - scroll) as f32 * TASK_ROW), self.w - d(24.0), d(TASK_ROW - 3.0));
                    self.ink.rrect(area, d(20.0), if row.current { rgba(r, g, b, 0.38) } else { white(0.05) })?;
                    let status = TextStyle::new(Face::Text, Weight::SemiBold, d(11.5), white(0.95)).centered().ellipsis();
                    let sw = (self.ink.measure(&row.status, &status)? + d(20.0)).min(d(110.0));
                    let tag = rect(area.right - d(12.0) - sw, area.top + d(14.0), sw, d(23.0));
                    self.ink.rrect(tag, d(11.5), status_fill(row.category))?;
                    self.ink.text(&row.status, D2D_RECT_F { left: tag.left + d(6.0), right: tag.right - d(6.0), ..tag }, &status)?;
                    let w = tag.left - d(10.0) - area.left - d(14.0);
                    let name = TextStyle::new(Face::Text, Weight::Medium, d(14.0), white(1.0)).top().ellipsis();
                    self.ink.text(&row.title, rect(area.left + d(14.0), area.top + d(7.0), w, d(19.0)), &name)?;
                    let key = TextStyle::new(Face::Text, Weight::Regular, d(12.0), white(0.6)).top().ellipsis();
                    self.ink.text(&row.key, rect(area.left + d(14.0), area.top + d(27.0), w, d(16.0)), &key)?;
                    self.hits.push((area, CardAction::Jira(JiraAction::Pick(i))));
                }
                self.jira_more(rows.len(), *scroll, TASK_ROW)?;
                if *settings {
                    self.chip(rect(d(16.0), footer, self.w - d(32.0), d(34.0)), "Open Jira's settings", accent, CardAction::Jira(JiraAction::Settings))?;
                }
            }
            JiraBody::Task { rows } => {
                let panel = rect(d(12.0), d(HEADER), self.w - d(24.0), d(rows.len() as f32 * ROW));
                self.ink.rrect(panel, d(22.0), white(0.06))?;
                for (i, (label, value, action)) in rows.iter().enumerate() {
                    let area = rect(panel.left, panel.top + d(i as f32 * ROW), panel.right - panel.left, d(ROW));
                    if i > 0 {
                        self.ink.rrect(rect(area.left + d(16.0), area.top, area.right - area.left - d(32.0), d(1.0).round()), 0.0, white(0.07))?;
                    }
                    self.ink.text(label, rect(area.left + d(16.0), area.top, d(84.0), d(ROW)), &TextStyle::new(Face::Text, Weight::Regular, d(12.5), white(0.6)))?;
                    let words = TextStyle::new(Face::Text, Weight::Medium, d(13.5), white(if action.is_some() { 1.0 } else { 0.7 })).ellipsis();
                    let x = area.left + d(104.0);
                    self.ink.text(value, rect(x, area.top, area.right - d(34.0) - x, d(ROW)), &words)?;
                    if let Some(action) = action {
                        self.ink.text(&glyph(Icon::ChevronRight).to_string(), rect(area.right - d(32.0), area.top, d(20.0), d(ROW)), &glyphs(10.0, 0.5))?;
                        self.hits.push((area, CardAction::Jira(*action)));
                    }
                }
                let half = (self.w - d(32.0 + 8.0)) / 2.0;
                self.chip(rect(d(16.0), footer, half, d(34.0)), "Comment", white(0.12), CardAction::Jira(JiraAction::Comment))?;
                self.chip(rect(d(24.0) + half, footer, half, d(34.0)), "Open in Jira", white(0.12), CardAction::Jira(JiraAction::Browse))?;
            }
            JiraBody::Focus { time, label, part, paused } => {
                let panel = rect(d(12.0), d(HEADER), self.w - d(24.0), d(FOCUS));
                self.ink.rrect(panel, d(22.0), white(0.06))?;
                let big = TextStyle::new(Face::Display, Weight::Medium, d(38.0), white(if *paused { 0.6 } else { 1.0 })).tabular().centered();
                self.ink.text(time, rect(panel.left, panel.top + d(8.0), panel.right - panel.left, d(48.0)), &big)?;
                let small = TextStyle::new(Face::Text, Weight::Regular, d(12.5), white(0.65)).centered().ellipsis();
                self.ink.text(label, rect(panel.left + d(16.0), panel.top + d(56.0), panel.right - panel.left - d(32.0), d(18.0)), &small)?;
                let bar = rect(panel.left + d(20.0), panel.top + d(84.0), panel.right - panel.left - d(40.0), d(6.0));
                self.ink.rrect(bar, d(3.0), white(0.14))?;
                let done = ((bar.right - bar.left) * part.clamp(0.0, 1.0)).max(d(6.0));
                self.ink.rrect(D2D_RECT_F { right: bar.left + done, ..bar }, d(3.0), accent)?;
                let chips = [
                    (if *paused { "Resume" } else { "Pause" }, white(0.12), JiraAction::FocusToggle),
                    ("+5 min", white(0.12), JiraAction::FocusMore),
                    ("Discard", white(0.12), JiraAction::FocusDiscard),
                    ("Finish", accent, JiraAction::FocusFinish),
                ];
                let w = (self.w - d(32.0 + 18.0)) / 4.0;
                for (i, (name, fill, action)) in chips.into_iter().enumerate() {
                    self.chip(rect(d(16.0) + i as f32 * (w + d(6.0)), footer, w, d(34.0)), name, fill, CardAction::Jira(action))?;
                }
            }
            JiraBody::Choices { rows, scroll, note } => {
                if rows.is_empty() {
                    self.jira_note(note)?;
                }
                for (i, (name, now)) in rows.iter().enumerate().skip(*scroll).take(VISIBLE_ROWS) {
                    let area = rect(d(12.0), d(HEADER + (i - scroll) as f32 * (ROW + 4.0)), self.w - d(24.0), d(ROW));
                    self.ink.rrect(area, d(20.0), if *now { rgba(r, g, b, 0.38) } else { white(0.05) })?;
                    self.ink.text(name, rect(area.left + d(16.0), area.top, area.right - area.left - d(56.0), d(ROW)), &TextStyle::new(Face::Text, Weight::Medium, d(14.0), white(1.0)).ellipsis())?;
                    if *now {
                        self.ink.text(&glyph(Icon::Check).to_string(), rect(area.right - d(36.0), area.top, d(20.0), d(ROW)), &glyphs(13.0, 1.0))?;
                    }
                    self.hits.push((area, CardAction::Jira(JiraAction::Choose(i))));
                }
                self.jira_more(rows.len(), *scroll, ROW + 4.0)?;
            }
            JiraBody::Text { text, placeholder, caret, lines, chips, busy } => {
                match lines {
                    None => self.field(rect(d(12.0), d(HEADER), self.w - d(24.0), d(40.0)), d(16.0), text, placeholder, *caret, accent)?,
                    Some(_) => self.text_box(rect(d(12.0), d(HEADER), self.w - d(24.0), footer - d(12.0) - d(HEADER)), text, placeholder, *caret)?,
                }
                let mut x = d(16.0);
                for (label, action) in chips {
                    let w = self.ink.measure(label, &TextStyle::new(Face::Text, Weight::SemiBold, d(13.5), white(1.0)))? + d(24.0);
                    self.chip(rect(x, footer, w, d(34.0)), label, white(0.12), CardAction::Jira(*action))?;
                    x += w + d(6.0);
                }
                let save = rect(self.w - d(16.0 + 76.0), footer, d(76.0), d(34.0));
                if *busy {
                    self.ink.rrect(save, d(17.0), rgba(r, g, b, 0.45))?;
                    self.ink.text("Saving…", save, &TextStyle::new(Face::Text, Weight::SemiBold, d(13.5), white(0.8)).centered())?;
                } else {
                    self.chip(save, "Save", accent, CardAction::Jira(JiraAction::Save))?;
                }
            }
        }
        Ok(())
    }

    /// A box of several lines, its end in view, the caret after the last letter.
    fn text_box(&mut self, area: D2D_RECT_F, text: &str, placeholder: &str, caret: bool) -> Result<()> {
        let d = |v: f32| v * self.s.0;
        self.ink.rrect(area, d(20.0), white(0.08))?;
        let inner = D2D_RECT_F { left: area.left + d(16.0), top: area.top + d(12.0), right: area.right - d(16.0), bottom: area.bottom - d(12.0) };
        let (w, h) = (inner.right - inner.left, inner.bottom - inner.top);
        let style = |a: f32| TextStyle::new(Face::Text, Weight::Regular, d(13.5), white(a)).top().wrap();
        if text.is_empty() {
            self.ink.text(placeholder, inner, &style(0.45))?;
        }
        // The caret is a letter of the text: the layout finds its place.
        let shown = if caret { format!("{text}|") } else { text.to_string() };
        let tall = self.ink.text_height(&format!("{text}|"), w, &style(1.0))?;
        unsafe { self.ink.dc.PushAxisAlignedClip(&inner, windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_ALIASED) };
        let drawn = self.ink.text(&shown, rect(inner.left, inner.top - (tall - h).max(0.0), w, tall + d(2.0)), &style(1.0));
        unsafe { self.ink.dc.PopAxisAlignedClip() };
        drawn
    }

    fn jira_note(&mut self, note: &str) -> Result<()> {
        let d = |v: f32| v * self.s.0;
        let st = TextStyle::new(Face::Text, Weight::Regular, d(13.0), white(0.7)).centered().wrap();
        self.ink.text(note, rect(d(28.0), d(HEADER), self.w - d(56.0), d(NOTE)), &st)
    }

    /// "+3" over the last row: more below.
    fn jira_more(&mut self, rows: usize, scroll: usize, row: f32) -> Result<()> {
        let d = |v: f32| v * self.s.0;
        let hidden = rows.saturating_sub(scroll + VISIBLE_ROWS);
        if hidden == 0 {
            return Ok(());
        }
        let capsule = rect((self.w - d(40.0)) / 2.0, d(HEADER + VISIBLE_ROWS as f32 * row) - d(14.0), d(40.0), d(20.0));
        self.ink.rrect(capsule, d(10.0), rgba(0x3A, 0x3A, 0x3E, 1.0))?;
        self.ink.text(&format!("+{hidden}"), capsule, &TextStyle::new(Face::Text, Weight::SemiBold, d(11.5), white(0.9)).centered())
    }
}

/// A status' colour by its column, as Jira's own: grey, blue, green.
fn status_fill(c: Category) -> [f32; 4] {
    match c {
        Category::ToDo => white(0.16),
        Category::Doing => rgba(0x1D, 0x6A, 0xE5, 1.0),
        Category::Done => rgba(0x1F, 0x84, 0x5A, 1.0),
    }
}
