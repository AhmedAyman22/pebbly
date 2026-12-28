//! A Gmail message as its card shows it: who it's from, the subject and the body as plain text,
//! read from the message as it came (RFC 5322 and MIME). The pure part; imap.rs talks to Gmail
//! and mail_worker.rs runs it.

/// Read of each message at most: the text comes first, attachments after it.
pub const FETCH_BYTES: usize = 128 * 1024;
/// Shown of a body at most; the rest is in Gmail.
const MAX_BODY: usize = 6000;
/// Multiparts inside multiparts, at most.
const MAX_DEPTH: usize = 8;
/// A new message leads the pill this long.
pub const MAIL_MOMENT_MS: u64 = 8000;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Mail {
    pub uid: u32,
    /// Gmail's id of its conversation, for the link.
    pub thread: u64,
    /// The sender's name, else the address.
    pub from: String,
    pub address: String,
    pub subject: String,
    pub body: String,
    /// When it came (unix seconds).
    pub at: i64,
}

/// The inbox's unread mail as a whole: how many, and the newest ones' senders.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Inbox {
    pub unread: usize,
    pub senders: Vec<String>,
}

/// The message in Gmail on the web, in the right account.
pub fn gmail_url(account: &str, thread: u64) -> String {
    let account: String = account.bytes().map(|b| if b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_') { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    if thread == 0 {
        return format!("https://mail.google.com/mail/u/?authuser={account}#inbox");
    }
    format!("https://mail.google.com/mail/u/?authuser={account}#all/{thread:x}")
}

/// An app password as Google shows it ("abcd efgh ijkl mnop"), without its spaces; `None` for
/// anything else, so a normal password is never sent.
pub fn app_password(typed: &str) -> Option<String> {
    let p: String = typed.chars().filter(|c| !c.is_whitespace()).collect();
    (p.len() == 16 && p.bytes().all(|b| b.is_ascii_alphabetic())).then(|| p.to_ascii_lowercase())
}

pub fn address_ok(a: &str) -> bool {
    a.split_once('@').is_some_and(|(user, host)| !user.is_empty() && host.contains('.')) && a.bytes().all(|b| b.is_ascii_graphic() && !matches!(b, b'"' | b'\\'))
}

/// Whether `s` reads from the right: its first letter is Arabic or Hebrew.
pub fn is_rtl(s: &str) -> bool {
    s.chars().find(|c| c.is_alphabetic()).is_some_and(|c| matches!(c as u32, 0x590..=0x8FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF))
}

/// The message's parts the card shows (`uid`, `thread` and `at` are the server's to say).
pub fn parse(raw: &[u8]) -> Mail {
    let (headers, body) = split_head(raw);
    let (name, address) = sender(&header(&headers, "from").map(|v| decode_words(&v)).unwrap_or_default());
    let subject = one_line(&header(&headers, "subject").map(|v| decode_words(&v)).unwrap_or_default());
    Mail {
        from: if name.is_empty() { address.clone() } else { name },
        address,
        subject: if subject.is_empty() { "(no subject)".into() } else { subject },
        body: text_of(&headers, body, 0).map(|(html, t)| tidy(&if html { html_text(&t) } else { t })).unwrap_or_default(),
        ..Mail::default()
    }
}

// ---- headers ------------------------------------------------------------------------------

type Headers = Vec<(String, String)>;

/// The headers (folded lines joined) and what follows the blank line.
fn split_head(raw: &[u8]) -> (Headers, &[u8]) {
    let mut headers: Headers = Vec::new();
    let mut at = 0;
    while at < raw.len() {
        let end = raw[at..].iter().position(|b| *b == b'\n').map_or(raw.len(), |i| at + i + 1);
        let line = String::from_utf8_lossy(&raw[at..end]);
        let line = line.trim_end_matches(['\r', '\n']);
        at = end;
        if line.is_empty() {
            break;
        }
        if line.starts_with([' ', '\t']) {
            if let Some((_, v)) = headers.last_mut() {
                v.push(' ');
                v.push_str(line.trim_start());
            }
        } else if let Some((k, v)) = line.split_once(':') {
            headers.push((k.trim().to_ascii_lowercase(), v.trim().to_string()));
        }
    }
    (headers, &raw[at..])
}

fn header(h: &Headers, name: &str) -> Option<String> {
    h.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone())
}

/// `name="value"` in a structured header.
fn param(value: &str, name: &str) -> Option<String> {
    // The `;` inside quotes separate nothing.
    let mut parts = vec![String::new()];
    let mut quoted = false;
    for c in value.chars() {
        match c {
            '"' => quoted = !quoted,
            ';' if !quoted => parts.push(String::new()),
            c => parts.last_mut()?.push(c),
        }
    }
    parts.iter().skip(1).filter_map(|p| p.split_once('=')).find(|(k, _)| k.trim().eq_ignore_ascii_case(name)).map(|(_, v)| v.trim().to_string())
}

/// RFC 2047: "=?utf-8?B?…?=" words as text; the space between two of them goes.
fn decode_words(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    // Neighbours in one charset are decoded together: a letter may be split between them.
    let mut run: Option<(String, Vec<u8>)> = None;
    let flush = |run: &mut Option<(String, Vec<u8>)>, out: &mut String| {
        if let Some((charset, bytes)) = run.take() {
            out.push_str(&decode_charset(&bytes, &charset));
        }
    };
    while let Some(start) = rest.find("=?") {
        let word = (|| {
            let mut f = rest[start + 2..].splitn(3, '?');
            let (charset, enc, tail) = (f.next()?, f.next()?, f.next()?);
            let end = tail.find("?=")?;
            let bytes = match enc {
                "B" | "b" => base64(&tail.as_bytes()[..end]),
                "Q" | "q" => quoted(tail[..end].replace('_', " ").as_bytes()),
                _ => return None,
            };
            Some((charset.split('*').next()?.to_ascii_lowercase(), bytes, &tail[end + 2..]))
        })();
        let before = &rest[..start];
        let Some((charset, bytes, tail)) = word else {
            flush(&mut run, &mut out);
            out.push_str(&rest[..start + 2]);
            rest = &rest[start + 2..];
            continue;
        };
        match &mut run {
            Some((c, b)) if before.trim().is_empty() && *c == charset => b.extend(bytes),
            _ => {
                let joined = run.is_some() && before.trim().is_empty();
                flush(&mut run, &mut out);
                if !joined {
                    out.push_str(before);
                }
                run = Some((charset, bytes));
            }
        }
        rest = tail;
    }
    flush(&mut run, &mut out);
    out + rest
}

/// `"Name" <address>`, `address (Name)` or a bare address: the name ("" without one) and the address.
fn sender(from: &str) -> (String, String) {
    let from = one_line(from);
    if let Some((name, rest)) = from.rsplit_once('<') {
        let name = name.trim().trim_matches('"').replace("\\\"", "\"").replace("\\\\", "\\");
        return (name.trim().to_string(), rest.split('>').next().unwrap_or_default().trim().to_string());
    }
    match from.split_once('(') {
        Some((address, name)) => (name.trim_end_matches(')').trim().to_string(), address.trim().to_string()),
        None => (String::new(), from),
    }
}

/// Without what could disguise it: controls, and the marks that turn the text's direction.
fn one_line(s: &str) -> String {
    let clean: String = s.chars().map(|c| if c.is_whitespace() { ' ' } else { c }).filter(|c| !c.is_control() && !turns(*c)).collect();
    clean.split(' ').filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}

fn turns(c: char) -> bool {
    matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

// ---- the body -----------------------------------------------------------------------------

/// The part to read, plain text before HTML, and whether it's HTML. Attachments are skipped.
fn text_of(headers: &Headers, body: &[u8], depth: usize) -> Option<(bool, String)> {
    if header(headers, "content-disposition").is_some_and(|d| d.trim_start().to_ascii_lowercase().starts_with("attachment")) {
        return None;
    }
    let ctype = header(headers, "content-type").unwrap_or_else(|| "text/plain".into());
    let kind = ctype.split(';').next().unwrap_or_default().trim().to_ascii_lowercase();
    if kind.starts_with("multipart/") {
        let boundary = param(&ctype, "boundary").filter(|b| !b.is_empty() && depth < MAX_DEPTH)?;
        let mut html = None;
        for part in parts(body, &boundary) {
            let (h, b) = split_head(part);
            match text_of(&h, b, depth + 1) {
                Some((false, t)) if !t.trim().is_empty() => return Some((false, t)),
                Some((true, t)) if html.is_none() => html = Some((true, t)),
                _ => {}
            }
        }
        return html;
    }
    if kind != "text/plain" && kind != "text/html" {
        return None;
    }
    let bytes = match header(headers, "content-transfer-encoding").unwrap_or_default().trim().to_ascii_lowercase().as_str() {
        "base64" => base64(body),
        "quoted-printable" => quoted(body),
        _ => body.to_vec(),
    };
    let text = decode_charset(&bytes, &param(&ctype, "charset").unwrap_or_default());
    let flowed = param(&ctype, "format").is_some_and(|f| f.eq_ignore_ascii_case("flowed"));
    Some((kind == "text/html", if flowed { unflow(&text) } else { text }))
}

/// The parts between a multipart's boundary lines (the last one as far as it was read).
fn parts<'a>(body: &'a [u8], boundary: &str) -> Vec<&'a [u8]> {
    let mark = format!("--{boundary}");
    let (mut out, mut open, mut at) = (Vec::new(), None, 0);
    while at < body.len() {
        let end = body[at..].iter().position(|b| *b == b'\n').map_or(body.len(), |i| at + i + 1);
        if let Some(tail) = body[at..end].strip_prefix(mark.as_bytes()) {
            let closes = tail.starts_with(b"--");
            if closes || tail.trim_ascii().is_empty() {
                if let Some(from) = open.take() {
                    out.push(&body[from..at]);
                }
                if closes {
                    return out;
                }
                open = Some(end);
            }
        }
        at = end;
    }
    out.extend(open.map(|from| &body[from..]));
    out
}

/// format=flowed (RFC 3676): a line ending in a space goes on in the next one.
fn unflow(text: &str) -> String {
    let mut out = String::new();
    for line in text.lines() {
        let line = line.strip_prefix(' ').unwrap_or(line);
        out.push_str(line);
        if !line.ends_with(' ') || line == "-- " {
            out.push('\n');
        }
    }
    out
}

/// What isn't of the alphabet is skipped; a cut end gives what it holds.
fn base64(s: &[u8]) -> Vec<u8> {
    let (mut out, mut acc, mut bits) = (Vec::with_capacity(s.len() * 3 / 4), 0u32, 0);
    for b in s {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            _ => continue,
        };
        acc = acc << 6 | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    out
}

fn quoted(s: &[u8]) -> Vec<u8> {
    let hex = |b: Option<&u8>| b.and_then(|b| (*b as char).to_digit(16)).map(|d| d as u8);
    let (mut out, mut i) = (Vec::with_capacity(s.len()), 0);
    while i < s.len() {
        if s[i] != b'=' {
            out.push(s[i]);
            i += 1;
        } else if let (Some(a), Some(b)) = (hex(s.get(i + 1)), hex(s.get(i + 2))) {
            out.push(a << 4 | b);
            i += 3;
        } else {
            // "=" at a line's end joins it with the next.
            i += match (s.get(i + 1), s.get(i + 2)) {
                (Some(b'\r'), Some(b'\n')) => 3,
                (Some(b'\n'), _) => 2,
                _ => {
                    out.push(b'=');
                    1
                }
            };
        }
    }
    out
}

/// Windows' code page for a charset that isn't UTF-8.
fn code_page(charset: &str) -> Option<u32> {
    let c = charset.trim().to_ascii_lowercase();
    let number = |p: &str| c.strip_prefix(p).and_then(|n| n.parse::<u32>().ok());
    if let Some(n) = number("windows-").or_else(|| number("cp")) {
        return Some(n);
    }
    // A bare "iso-8859-1" is Windows' 1252 in practice, as in browsers.
    if let Some(n) = number("iso-8859-") {
        return Some(if n == 1 { 1252 } else { 28590 + n });
    }
    Some(match c.as_str() {
        "latin1" => 1252,
        "koi8-r" => 20866,
        "koi8-u" => 21866,
        "gb2312" | "gbk" => 936,
        "gb18030" => 54936,
        "big5" => 950,
        "shift_jis" | "shift-jis" => 932,
        "euc-jp" => 20932,
        "iso-2022-jp" => 50220,
        "euc-kr" | "ks_c_5601-1987" => 949,
        _ => return None,
    })
}

fn decode_charset(bytes: &[u8], charset: &str) -> String {
    let wide = code_page(charset).filter(|_| !bytes.is_empty()).map(|page| unsafe {
        use windows::Win32::Globalization::{MultiByteToWideChar, MULTI_BYTE_TO_WIDE_CHAR_FLAGS};
        let n = MultiByteToWideChar(page, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), bytes, None);
        let mut buf = vec![0u16; n.max(0) as usize];
        let n = MultiByteToWideChar(page, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), bytes, Some(&mut buf));
        buf.truncate(n.max(0) as usize);
        buf
    });
    match wide {
        Some(w) if !w.is_empty() => String::from_utf16_lossy(&w),
        _ => String::from_utf8_lossy(bytes).into_owned(),
    }
}

/// An HTML mail's words: its blocks on their own lines, without its styles and scripts.
fn html_text(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    while let Some(i) = rest.find(['<', '&']) {
        push_words(&mut out, &rest[..i]);
        rest = &rest[i..];
        if rest.starts_with('&') {
            let end = rest.char_indices().take(12).find(|(_, c)| *c == ';').map(|(i, _)| i);
            match end.and_then(|e| Some((entity(&rest[1..e])?, e))) {
                Some((c, e)) => {
                    out.push(c);
                    rest = &rest[e + 1..];
                }
                None => {
                    out.push('&');
                    rest = &rest[1..];
                }
            }
            continue;
        }
        if let Some(comment) = rest.strip_prefix("<!--") {
            rest = comment.find("-->").map_or("", |e| &comment[e + 3..]);
            continue;
        }
        let tag: String = rest[1..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '/').collect::<String>().to_ascii_lowercase();
        if tag.is_empty() && !rest.starts_with("<!") && !rest.starts_with("<?") {
            // "a < b"
            out.push('<');
            rest = &rest[1..];
            continue;
        }
        // Cut inside a tag: nothing more to show.
        rest = tag_end(rest).map_or("", |e| &rest[e..]);
        let name = tag.trim_matches('/');
        match name {
            "style" | "script" | "title" | "head" if !tag.starts_with('/') && !tag.ends_with('/') => {
                let close = format!("</{name}");
                let end = rest.as_bytes().windows(close.len()).position(|w| w.eq_ignore_ascii_case(close.as_bytes()));
                rest = end.map_or("", |e| &rest[e..]);
            }
            "p" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "ul" | "ol" | "blockquote" => out.push_str("\n\n"),
            "br" | "div" | "tr" | "table" | "hr" | "section" | "article" | "header" | "footer" => out.push('\n'),
            "li" if !tag.starts_with('/') => out.push_str("\n• "),
            "td" | "th" => out.push(' '),
            _ => {}
        }
    }
    push_words(&mut out, rest);
    out
}

/// Past the tag's `>` (one inside a quoted attribute doesn't end it).
fn tag_end(s: &str) -> Option<usize> {
    let mut quote = None;
    for (i, b) in s.bytes().enumerate() {
        match (quote, b) {
            (None, b'>') => return Some(i + 1),
            (None, b'"' | b'\'') => quote = Some(b),
            (Some(q), b) if q == b => quote = None,
            _ => {}
        }
    }
    None
}

/// Line breaks in HTML's source are spaces.
fn push_words(out: &mut String, s: &str) {
    out.extend(s.chars().map(|c| if matches!(c, '\r' | '\n' | '\t') { ' ' } else { c }));
}

fn entity(name: &str) -> Option<char> {
    if let Some(n) = name.strip_prefix('#') {
        let code = match n.strip_prefix(['x', 'X']) {
            Some(h) => u32::from_str_radix(h, 16).ok()?,
            None => n.parse().ok()?,
        };
        return char::from_u32(code);
    }
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" | "ensp" | "emsp" | "thinsp" => ' ',
        "copy" => '©',
        "reg" => '®',
        "trade" => '™',
        "hellip" => '…',
        "mdash" => '—',
        "ndash" => '–',
        "lsquo" => '‘',
        "rsquo" => '’',
        "ldquo" => '“',
        "rdquo" => '”',
        "laquo" => '«',
        "raquo" => '»',
        "bull" => '•',
        "middot" => '·',
        "euro" => '€',
        "pound" => '£',
        "zwnj" => '\u{200C}',
        "zwj" => '\u{200D}',
        "shy" => '\u{AD}',
        _ => return None,
    })
}

/// The body as the card shows it: no runs of spaces or blank lines, long links as their site.
fn tidy(text: &str) -> String {
    let mut out = String::new();
    let mut blank = 0;
    for line in text.lines() {
        // Newsletters pad their preview with invisible characters.
        let line: String = line.chars().filter(|c| !matches!(c, '\u{AD}' | '\u{34F}' | '\u{200B}' | '\u{2060}' | '\u{FEFF}') && !turns(*c) && (*c == '\t' || !c.is_control())).collect();
        let words: Vec<String> = line.split_whitespace().filter(|w| !w.chars().all(|c| matches!(c, '\u{200C}'..='\u{200F}'))).map(short_link).collect();
        if words.is_empty() {
            blank += 1;
            continue;
        }
        if !out.is_empty() {
            out.push_str(if blank > 0 { "\n\n" } else { "\n" });
        }
        blank = 0;
        out.push_str(&words.join(" "));
        if out.len() > MAX_BODY * 4 {
            break;
        }
    }
    match out.char_indices().nth(MAX_BODY) {
        Some((i, _)) => format!("{}…", out[..i].trim_end()),
        None => out,
    }
}

fn short_link(word: &str) -> String {
    let Some(at) = word.find("https://").or_else(|| word.find("http://")).filter(|_| word.chars().count() > 60) else { return word.to_string() };
    let link = &word[at..];
    let host = link.split_once("://").map_or(link, |(_, r)| r).split(['/', '?', '#']).next().unwrap_or_default();
    let close = ['>', ')', ']'].iter().find(|c| word.ends_with(**c)).map(char::to_string).unwrap_or_default();
    format!("{}{host}/…{close}", &word[..at])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_message() {
        let m = parse(b"From: \"Omar Adel\" <omar@example.com>\r\nSubject: Lunch\r\n  tomorrow?\r\n\r\nHi,\r\n\r\n\r\n\r\nAre you   free?\r\n");
        assert_eq!((m.from.as_str(), m.address.as_str(), m.subject.as_str()), ("Omar Adel", "omar@example.com", "Lunch tomorrow?"));
        assert_eq!(m.body, "Hi,\n\nAre you free?");
    }

    #[test]
    fn encoded_words_join_even_when_a_letter_is_split() {
        // "سلام" in UTF-8, cut in the middle of a letter.
        assert_eq!(decode_words("=?UTF-8?B?2LPZ?=\r\n =?utf-8?B?hNin2YU=?="), "سلام");
        assert_eq!(decode_words("Re: =?iso-8859-1?Q?Caf=E9_au_lait?= !"), "Re: Café au lait !");
        assert_eq!(decode_words("=?windows-1256?Q?=C7=E1?="), "ال");
        assert_eq!(decode_words("a =? b"), "a =? b");
    }

    #[test]
    fn senders_in_every_form() {
        assert_eq!(sender("omar@example.com"), (String::new(), "omar@example.com".into()));
        assert_eq!(sender("omar@example.com (Omar)"), ("Omar".into(), "omar@example.com".into()));
        assert_eq!(sender("<omar@example.com>"), (String::new(), "omar@example.com".into()));
        assert_eq!(parse(b"From: <omar@example.com>\n\n").from, "omar@example.com", "the address stands in for a name");
        assert_eq!(one_line("safe\u{202E}gpj.exe\n x"), "safegpj.exe x", "no reversed text");
    }

    #[test]
    fn plain_text_wins_over_html_and_attachments_are_skipped() {
        let raw = b"Content-Type: multipart/mixed; boundary=\"o;1\"\r\n\r\npreamble\r\n--o;1\r\nContent-Type: text/plain\r\nContent-Disposition: attachment; filename=a.txt\r\n\r\nattached\r\n--o;1\r\nContent-Type: multipart/alternative; boundary=in\r\n\r\n--in\r\nContent-Type: text/html\r\n\r\n<b>html</b>\r\n--in\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\nGr=C3=BC=\r\n=C3=9Fe =3D ok\r\n--in--\r\n--o;1--\r\nepilogue";
        assert_eq!(parse(raw).body, "Grüße = ok");
    }

    #[test]
    fn an_html_message_cut_short_still_reads() {
        let raw = b"Content-Type: multipart/alternative; boundary=b\n\n--b\nContent-Type: text/plain\n\n  \n--b\nContent-Type: text/html; charset=utf-8\n\n<html><head><title>T</title><style>p{color:red}</style></head><body><!-- x --><p>Hello&nbsp;<b>Ahmed</b> &amp; co</p><div>Line<br>two</div><ul><li>one<li>two</ul><a title=\"a>b\" href=\"x\">go</a> 1 < 2 <img src=\"cut";
        assert_eq!(parse(raw).body, "Hello Ahmed & co\n\nLine\ntwo\n\n• one\n• two\n\ngo 1 < 2");
    }

    #[test]
    fn base64_bodies_and_other_charsets() {
        let raw = b"Content-Type: text/plain; charset=windows-1256\nContent-Transfer-Encoding: base64\n\n483Myew=\n";
        let body = parse(raw).body;
        assert!(is_rtl(&body), "{body}");
        assert_eq!(base64(b"aGVs\r\nbG8="), b"hello");
        assert_eq!(base64(b"aGVsbG"), b"hell", "cut short");
    }

    #[test]
    fn flowed_lines_join() {
        assert_eq!(unflow("one \ntwo\nthree\n-- \nme"), "one two\nthree\n-- \nme\n");
    }

    #[test]
    fn the_body_is_tidy_and_ends() {
        assert_eq!(tidy("a\u{200C} \u{34F}\u{AD} b\n\u{200B}\n\nc"), "a\u{200C} b\n\nc");
        let link = format!("<https://click.example.com/{}>", "x".repeat(80));
        assert_eq!(tidy(&link), "<click.example.com/…>");
        let long = tidy(&"word ".repeat(5000));
        assert!(long.ends_with('…') && long.chars().count() <= MAX_BODY + 1);
    }

    #[test]
    fn hostile_messages_do_no_harm() {
        let mut nested = Vec::new();
        for _ in 0..50 {
            nested.extend_from_slice(b"Content-Type: multipart/mixed; boundary=b\n\n--b\n");
        }
        assert_eq!(parse(&nested).body, "");
        for raw in [&b""[..], b"\n", b"=?", b"From:\nSubject: =?utf-8?Q?=\n\n&#x110000; &", b"Content-Type: multipart/mixed; boundary=\n\n--", b"Content-Type: text/html\n\n<", "Content-Type: text/html\n\n&éééééééééééééé".as_bytes()] {
            parse(raw);
        }
    }

    #[test]
    fn only_an_app_password_is_taken() {
        assert_eq!(app_password(" abcd efgh ijkl mnop ").as_deref(), Some("abcdefghijklmnop"));
        assert_eq!(app_password("my normal password"), Some("mynormalpassword".into()), "16 letters: Gmail says no to it");
        assert_eq!(app_password("hunter2"), None);
        assert_eq!(app_password("abcdefghijklmno1"), None);
        assert!(address_ok("a.b+c@gmail.com"));
        assert!(!address_ok("a@gmail.com\r\nx") && !address_ok("a\"b@gmail.com") && !address_ok("ahmed"));
    }

    #[test]
    fn the_link_opens_the_right_account() {
        assert_eq!(gmail_url("a+b@gmail.com", 0x18f2a), "https://mail.google.com/mail/u/?authuser=a%2Bb%40gmail.com#all/18f2a");
        assert!(gmail_url("a@gmail.com", 0).ends_with("#inbox"));
    }

    #[test]
    fn arabic_reads_from_the_right() {
        assert!(is_rtl("  «مرحبا» Ahmed"));
        assert!(!is_rtl("Hi مرحبا"));
        assert!(!is_rtl("123"));
    }
}
