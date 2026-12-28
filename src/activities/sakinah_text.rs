//! Sakinah's words in English and Arabic, and what the prayer card quotes about praying on time.
//! The Quran's Arabic is the Tanzil project's Uthmani text (tanzil.net), its English Pickthall's of
//! 1930 (public domain); both are quoted exactly, whole or to a full sentence, with their place.
//! The two hadiths' Arabic is quoted from their books; their English is Pebbly's own.

use super::sakinah::{AdhkarSet, Prayer};
use crate::settings::{PrayerText, SakinahLanguage as Language};

const NAMES: [(&str, &str); 5] = [("Fajr", "الفجر"), ("Dhuhr", "الظهر"), ("Asr", "العصر"), ("Maghrib", "المغرب"), ("Isha", "العشاء")];

fn pick<'a>(l: Language, (en, ar): (&'a str, &'a str)) -> &'a str {
    if l == Language::Arabic { ar } else { en }
}

pub fn name(p: Prayer, l: Language) -> &'static str {
    pick(l, NAMES[p as usize])
}

pub fn sunrise(l: Language) -> &'static str {
    pick(l, ("Sunrise", "الشروق"))
}

/// "Fajr Prayer".
pub fn heading(p: Prayer, l: Language) -> String {
    match l {
        Language::English => format!("{} Prayer", name(p, l)),
        Language::Arabic => format!("صلاة {}", name(p, l)),
    }
}

/// A number in the language's digits.
fn digits(s: &str, l: Language) -> String {
    match l {
        Language::English => s.to_string(),
        Language::Arabic => s.chars().map(|c| c.to_digit(10).and_then(|d| char::from_u32(0x0660 + d)).unwrap_or(c)).collect(),
    }
}

/// "5:03 pm" (or "17:03") of a local unix time.
pub fn clock(local: i64, h24: bool, l: Language) -> String {
    let min = local.rem_euclid(86_400) / 60;
    let (h, m) = (min / 60, min % 60);
    if h24 {
        return digits(&format!("{h:02}:{m:02}"), l);
    }
    let half = if h < 12 { pick(l, ("am", "ص")) } else { pick(l, ("pm", "م")) };
    format!("{} {half}", digits(&format!("{}:{m:02}", if h % 12 == 0 { 12 } else { h % 12 }), l))
}

/// A count with its Arabic noun, after a preposition: one, two, 3 to 10, more.
fn counted(n: i64, [one, two, few, many]: [&str; 4]) -> String {
    match n {
        1 => one.to_string(),
        2 => two.to_string(),
        3..=10 => format!("{} {few}", digits(&n.to_string(), Language::Arabic)),
        _ => format!("{} {many}", digits(&n.to_string(), Language::Arabic)),
    }
}

/// "2 h 14 min"; whole minutes, at least one.
fn span(min: i64, l: Language) -> String {
    let (h, m) = (min.max(1) / 60, min.max(1) % 60);
    let parts = match l {
        Language::English => [format!("{h} h"), format!("{m} min")],
        Language::Arabic => [counted(h, ["ساعة", "ساعتين", "ساعات", "ساعة"]), counted(m, ["دقيقة", "دقيقتين", "دقائق", "دقيقة"])],
    };
    match (h, m, l) {
        (0, _, _) => parts[1].clone(),
        (_, 0, _) => parts[0].clone(),
        (_, _, Language::English) => parts.join(" "),
        (_, _, Language::Arabic) => parts.join(" و"),
    }
}

/// "in 10 min", a part of a minute counted whole.
pub fn time_left(s: i64, l: Language) -> String {
    format!("{} {}", pick(l, ("in", "بعد")), span((s + 59) / 60, l))
}

/// "began 40 min ago".
pub fn began(s: i64, l: Language) -> String {
    match l {
        Language::English => format!("began {} ago", span(s / 60, l)),
        Language::Arabic => format!("منذ {}", span(s / 60, l)),
    }
}

/// "until 5:03 pm".
pub fn until(clock: &str, l: Language) -> String {
    format!("{} {clock}", pick(l, ("until", "حتى")))
}

pub fn prayed(l: Language) -> &'static str {
    pick(l, ("Prayed", "صلّيت"))
}

/// "Prayed Asr", on the card of the day's times.
pub fn prayed_one(p: Prayer, l: Language) -> String {
    format!("{} {}", prayed(l), name(p, l))
}

pub fn close(l: Language) -> &'static str {
    pick(l, ("Close", "إغلاق"))
}

pub fn adhkar(set: AdhkarSet, l: Language) -> &'static str {
    match set {
        AdhkarSet::Morning => pick(l, ("Morning adhkar", "أذكار الصباح")),
        AdhkarSet::Evening => pick(l, ("Evening adhkar", "أذكار المساء")),
    }
}

/// Beside the adhkar's name in the pill.
pub fn their_time(l: Language) -> &'static str {
    pick(l, ("it's their time", "حان وقتها"))
}

/// Over a short dhikr's card.
pub fn dhikr(l: Language) -> &'static str {
    pick(l, ("Dhikr", "ذِكر"))
}

/// "3 of 15 · 3 times".
pub fn place_in(at: usize, len: usize, times: u32, l: Language) -> String {
    let place = digits(&format!("{} {} {len}", at + 1, pick(l, ("of", "من"))), l);
    match (times, l) {
        (1, _) => place,
        (_, Language::English) => format!("{place} · {times} times"),
        (_, Language::Arabic) => format!("{place} · {}", counted(times as i64, ["مرة", "مرتين", "مرات", "مرة"])),
    }
}

/// The chip that counts: "1 / 3", or the way on for what is said once.
pub fn say(said: u32, times: u32, last: bool, l: Language) -> String {
    match (times, last) {
        (1, true) => pick(l, ("Done", "تم")).into(),
        (1, false) => pick(l, ("Next", "التالي")).into(),
        _ => format!("{} {}", pick(l, ("Said", "قلتها")), digits(&format!("{said}/{times}"), l)),
    }
}

pub fn skip(l: Language) -> &'static str {
    pick(l, ("Skip", "تخطي"))
}

pub fn back(l: Language) -> &'static str {
    pick(l, ("Back", "السابق"))
}

/// What the card quotes: who says it (if it isn't in the text), the words, and where they are from.
#[derive(Clone, Debug, PartialEq)]
pub struct Quote {
    pub lead: String,
    pub text: String,
    pub source: String,
}

struct Text {
    quran: bool,
    lead: (&'static str, &'static str),
    words: (&'static str, &'static str),
    source: (&'static str, &'static str),
}

/// Each about keeping prayer to its time. 107:4 is never shown without 107:5, which completes it.
const TEXTS: [Text; 6] = [
    Text {
        quran: true,
        lead: ("", ""),
        words: ("Worship at fixed hours hath been enjoined on the believers.", "إِنَّ ٱلصَّلَوٰةَ كَانَتْ عَلَى ٱلْمُؤْمِنِينَ كِتَٰبًا مَّوْقُوتًا"),
        source: ("Quran 4:103", "النساء ١٠٣"),
    },
    Text {
        quran: false,
        lead: ("Asked which deed Allah loves most, the Prophet ﷺ said:", ""),
        words: ("Prayer at its proper time.", "سَأَلْتُ النَّبِيَّ ﷺ أَىُّ الْعَمَلِ أَحَبُّ إِلَى اللَّهِ قَالَ «الصَّلاَةُ عَلَى وَقْتِهَا»"),
        source: ("Sahih al-Bukhari 527", "عن ابن مسعود · صحيح البخاري ٥٢٧"),
    },
    Text {
        quran: true,
        lead: ("", ""),
        words: ("Be guardians of your prayers, and of the midmost prayer, and stand up with devotion to Allah.", "حَٰفِظُوا۟ عَلَى ٱلصَّلَوَٰتِ وَٱلصَّلَوٰةِ ٱلْوُسْطَىٰ وَقُومُوا۟ لِلَّهِ قَٰنِتِينَ"),
        source: ("Quran 2:238", "البقرة ٢٣٨"),
    },
    Text {
        quran: false,
        lead: ("The Prophet ﷺ told Abu Dharr:", "قال النبي ﷺ لأبي ذر:"),
        words: ("Pray the prayer at its time.", "«صَلِّ الصَّلاَةَ لِوَقْتِهَا»"),
        source: ("Sahih Muslim 648", "صحيح مسلم ٦٤٨"),
    },
    Text {
        quran: true,
        lead: ("", ""),
        words: ("And who pay heed to their prayers.", "وَٱلَّذِينَ هُمْ عَلَىٰ صَلَوَٰتِهِمْ يُحَافِظُونَ"),
        source: ("Quran 23:9, of the believers who succeed", "المؤمنون ٩"),
    },
    Text {
        quran: true,
        lead: ("", ""),
        words: ("Ah, woe unto worshippers who are heedless of their prayer.", "فَوَيْلٌ لِّلْمُصَلِّينَ ۝ ٱلَّذِينَ هُمْ عَن صَلَاتِهِمْ سَاهُونَ"),
        source: ("Quran 107:4–5", "الماعون ٤–٥"),
    },
];

/// The quote for a day's prayer: the texts take turns, so each prayer has another one every day.
pub fn quote(day: i64, p: Prayer, which: PrayerText, l: Language) -> Option<Quote> {
    let fits = |t: &&Text| match which {
        PrayerText::Both => true,
        PrayerText::Quran => t.quran,
        PrayerText::Hadith => !t.quran,
        PrayerText::None => false,
    };
    let texts: Vec<&Text> = TEXTS.iter().filter(fits).collect();
    let i = (day * 5 + p as i64).rem_euclid(texts.len().max(1) as i64) as usize;
    let t = texts.get(i)?;
    let words = pick(l, t.words);
    let text = match (t.quran, l) {
        (true, Language::Arabic) => format!("﴿{words}﴾"),
        (false, Language::Arabic) => words.to_string(),
        _ => format!("“{words}”"),
    };
    Some(Quote { lead: pick(l, t.lead).to_string(), text, source: pick(l, t.source).to_string() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activities::sakinah::PRAYERS;
    use Language::{Arabic, English};

    #[test]
    fn times_read_in_both_languages() {
        let t = 17 * 3600 + 3 * 60;
        assert_eq!((clock(t, false, English), clock(t, true, English)), ("5:03 pm".into(), "17:03".into()));
        assert_eq!((clock(t, false, Arabic), clock(0, false, Arabic)), ("٥:٠٣ م".into(), "١٢:٠٠ ص".into()));
    }

    #[test]
    fn spans_count_as_each_language_does() {
        assert_eq!(time_left(600, English), "in 10 min");
        assert_eq!(time_left(2 * 3600 + 14 * 60 - 30, English), "in 2 h 14 min");
        assert_eq!(time_left(3600, English), "in 1 h");
        assert_eq!(began(20, English), "began 1 min ago");
        let ar = |min: i64| time_left(min * 60, Arabic);
        assert_eq!([ar(1), ar(2), ar(10), ar(11), ar(60)], ["بعد دقيقة", "بعد دقيقتين", "بعد ١٠ دقائق", "بعد ١١ دقيقة", "بعد ساعة"]);
        assert_eq!([ar(134), ar(185)], ["بعد ساعتين و١٤ دقيقة", "بعد ٣ ساعات و٥ دقائق"]);
    }

    #[test]
    fn the_quotes_follow_the_setting_and_take_turns() {
        let day = |d, which| PRAYERS.map(|p| quote(d, p, which, English).unwrap().source);
        let one = day(20_815, PrayerText::Both);
        assert!((1..5).all(|i| !one[..i].contains(&one[i])), "five prayers, five texts: {one:?}");
        assert_ne!(one[0], day(20_816, PrayerText::Both)[0]);
        assert!(day(20_815, PrayerText::Quran).iter().all(|s| s.starts_with("Quran")));
        assert!(day(20_815, PrayerText::Hadith).iter().all(|s| s.starts_with("Sahih")));
        assert_eq!(quote(20_815, Prayer::Asr, PrayerText::None, English), None);
    }

    #[test]
    fn woe_to_the_worshippers_never_stands_alone() {
        let woe = TEXTS.iter().find(|t| t.source.0.starts_with("Quran 107")).unwrap();
        assert!(woe.words.1.contains('۝') && woe.words.0.contains("heedless"));
    }
}
