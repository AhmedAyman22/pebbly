//! Breaks the adhkar window's Arabic into lines that fit it.

use pebbly_ui::AdhkarWindow;
use slint::{ModelRc, SharedString, VecModel};

/// Lines of whole words up to `width`, as `measure` has them; a verse's end mark stays with its
/// verse.
pub fn wrap(text: &str, width: f32, measure: impl Fn(&str) -> f32) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.lines() {
        let mut words: Vec<String> = Vec::new();
        for w in paragraph.split_whitespace() {
            match words.last_mut() {
                Some(last) if w == "\u{6DD}" => *last = format!("{last} {w}"),
                _ => words.push(w.into()),
            }
        }
        let mut line = String::new();
        for w in words {
            let longer = if line.is_empty() { w.clone() } else { format!("{line} {w}") };
            if !line.is_empty() && measure(&longer) > width {
                lines.push(std::mem::replace(&mut line, w));
            } else {
                line = longer;
            }
        }
        lines.push(line);
    }
    lines
}

/// Sets the window's lines for the width it has.
pub fn rewrap(ui: &AdhkarWindow) {
    let lines = wrap(&ui.get_arabic(), ui.get_line_width(), |l| ui.invoke_measure(l.into()));
    ui.set_lines(ModelRc::new(VecModel::from(lines.into_iter().map(SharedString::from).collect::<Vec<_>>())));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_fit_and_lose_no_word() {
        let text = "aa bb cc \u{6DD} dd\neeeeeeeee ff";
        let lines = wrap(text, 5.0, |l| l.chars().count() as f32);
        assert_eq!(lines, ["aa bb", "cc \u{6DD}", "dd", "eeeeeeeee", "ff"]);
    }
}
