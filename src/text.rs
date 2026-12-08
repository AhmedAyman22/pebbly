//! Small text helpers for the interface: patterns with holes, percentages and decimals.

use std::fmt::Display;

/// "48%".
pub fn percent(v: impl Display) -> String {
    format!("{v}%")
}

/// The decimal separator.
pub fn decimal_sep() -> char {
    '.'
}

/// One decimal: "1.2".
pub fn decimal1(v: f64) -> String {
    format!("{v:.1}")
}

/// Fills a pattern's holes: each `{}` takes the next argument, `{0}`, `{1}`… a given one.
pub fn fill(pattern: &str, args: &[&dyn Display]) -> String {
    let mut out = String::new();
    let (mut at, mut next) = (0, 0);
    while at < pattern.len() {
        let rest = &pattern[at..];
        if rest.starts_with("{{") || rest.starts_with("}}") {
            out.push_str(&rest[..1]);
            at += 2;
            continue;
        }
        if let Some(end) = rest.strip_prefix('{').and_then(|r| r.find('}')) {
            let inner = &rest[1..=end];
            let index = if inner.is_empty() { Some(next) } else { inner.parse::<usize>().ok() };
            if let Some(i) = index {
                next += usize::from(inner.is_empty());
                match args.get(i) {
                    Some(a) => out.push_str(&a.to_string()),
                    None => out.push_str(&rest[..end + 2]),
                }
                at += end + 2;
                continue;
            }
        }
        let c = rest.chars().next().unwrap_or_default();
        out.push(c);
        at += c.len_utf8();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holes_are_filled_in_order_or_by_index() {
        assert_eq!(fill("{} min", &[&5]), "5 min");
        assert_eq!(fill("{}% · {}", &[&48, &"18 MB/s"]), "48% · 18 MB/s");
        assert_eq!(fill("{1}, {0}", &[&"a", &"b"]), "b, a");
        assert_eq!(fill("{} and {}", &[&1]), "1 and {}", "a hole without an argument stays");
        assert_eq!(fill("{{}} {}", &[&3]), "{} 3", "doubled braces are braces");
        assert_eq!(fill("none", &[&1]), "none");
    }

    #[test]
    fn numbers_read_the_english_way() {
        assert_eq!((percent(48), decimal1(1.23), decimal_sep()), ("48%".to_string(), "1.2".to_string(), '.'));
    }
}
