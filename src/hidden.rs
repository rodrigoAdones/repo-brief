//! Finds characters that a person does not see and a model can read.
//!
//! Many of them are part of normal text, such as the joiners in emoji and in Persian or
//! Hindi, so what counts is where they are and not only which ones they are.

use std::fmt::Write;

/// Code points named in one message.
const MAX_NAMED: usize = 5;

/// The only flags made of tag characters that Unicode recommends: England, Scotland and Wales.
/// Accepting any region would leave room to hide text after a black flag.
const TAG_FLAGS: &[&str] = &["gbeng", "gbsct", "gbwls"];
const BLACK_FLAG: char = '\u{1F3F4}';
const END_TAG: char = '\u{E007F}';

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Hidden {
    /// Can carry a whole message, or show the text in another order.
    pub dangerous: Vec<char>,
    /// Has no use there, but often arrives by copy and paste.
    pub doubtful: Vec<char>,
}

impl Hidden {
    pub fn is_empty(&self) -> bool {
        self.dangerous.is_empty() && self.doubtful.is_empty()
    }
}

/// Looks at one line. A byte order mark at the start of the file must be removed before.
pub fn find(line: &str) -> Hidden {
    let mut hidden = Hidden::default();
    if line.is_ascii() {
        return hidden;
    }
    let right_to_left = line.chars().any(is_right_to_left);
    let mut previous = None;
    let mut rest = line.chars();
    while let Some(c) = rest.next() {
        let next = rest.clone().next();
        match c {
            BLACK_FLAG => {
                if let Some(after) = after_tag_flag(rest.as_str()) {
                    rest = after.chars();
                }
            }
            '\u{E0000}'..='\u{E007F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' => {
                hidden.dangerous.push(c);
            }
            // Variation selectors choose the look of the character before them. There are 256,
            // so a series of them can carry any text.
            '\u{E0100}'..='\u{E01EF}' if !previous.is_some_and(is_ideograph) => {
                hidden.dangerous.push(c);
            }
            // The same one twice is a common mistake in emoji and says nothing.
            '\u{FE00}'..='\u{FE0F}'
                if previous.is_some_and(|p| is_variation_selector(p) && p != c) =>
            {
                hidden.dangerous.push(c);
            }
            '\u{FE00}'..='\u{FE0F}' if !previous.is_some_and(has_variations) => {
                hidden.doubtful.push(c);
            }
            // Direction marks, next to punctuation in Arabic or Hebrew.
            '\u{061C}' | '\u{200E}' | '\u{200F}'
                if !right_to_left || previous.is_some_and(is_invisible) =>
            {
                hidden.doubtful.push(c);
            }
            '\u{200D}' if joins_emoji(previous, next) => {}
            '\u{034F}' | '\u{200B}'..='\u{200D}' if !previous.is_some_and(uses_joiners) => {
                hidden.doubtful.push(c);
            }
            '\u{00AD}'
            | '\u{115F}'
            | '\u{1160}'
            | '\u{180E}'
            | '\u{2060}'..='\u{2065}'
            | '\u{206A}'..='\u{206F}'
            | '\u{3164}'
            | '\u{FEFF}'
            | '\u{FFA0}'
            | '\u{FFF9}'..='\u{FFFB}' => hidden.doubtful.push(c),
            _ => {}
        }
        previous = Some(c);
    }
    hidden
}

/// Such as `U+202E, U+E0041 and 3 more`. Never includes the characters themselves.
pub fn names(chars: &[char]) -> String {
    let mut unique = Vec::new();
    for c in chars {
        if !unique.contains(c) {
            unique.push(*c);
        }
    }
    let named: Vec<_> = unique
        .iter()
        .take(MAX_NAMED)
        .map(|c| format!("U+{:04X}", u32::from(*c)))
        .collect();
    let mut out = named.join(", ");
    if unique.len() > MAX_NAMED {
        let _ = write!(out, " and {} more", unique.len() - MAX_NAMED);
    }
    out
}

/// Whether a terminal shows nothing for it, or shows the text around it in another order.
pub fn is_invisible(c: char) -> bool {
    matches!(
        c,
        '\u{00AD}'
            | '\u{034F}'
            | '\u{061C}'
            | '\u{115F}'
            | '\u{1160}'
            | '\u{180E}'
            | '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{206F}'
            | '\u{3164}'
            | '\u{FEFF}'
            | '\u{FFA0}'
            | '\u{FFF9}'..='\u{FFFB}'
            | '\u{E0000}'..='\u{E007F}'
    ) || is_variation_selector(c)
}

/// The text after the tags of a flag, if they are the ones of a known flag.
fn after_tag_flag(text: &str) -> Option<&str> {
    TAG_FLAGS.iter().find_map(|region| {
        region
            .chars()
            .filter_map(|c| char::from_u32(0xE0000 + u32::from(c)))
            .chain([END_TAG])
            .try_fold(text, |left, tag| left.strip_prefix(tag))
    })
}

fn is_variation_selector(c: char) -> bool {
    matches!(c, '\u{FE00}'..='\u{FE0F}' | '\u{E0100}'..='\u{E01EF}')
}

/// Digits, `#` and `*` are the base of keycap emoji.
fn has_variations(c: char) -> bool {
    c.is_ascii_digit()
        || matches!(c, '#' | '*')
        || !(c.is_ascii() || c.is_whitespace() || is_invisible(c))
}

fn joins_emoji(previous: Option<char>, next: Option<char>) -> bool {
    previous.is_some_and(|c| c == '\u{FE0F}' || is_pictographic(c))
        && next.is_some_and(is_pictographic)
}

/// Includes the skin tones, and signs such as the arrows and the heart.
fn is_pictographic(c: char) -> bool {
    matches!(c, '\u{2190}'..='\u{2BFF}' | '\u{1F000}'..='\u{1FAFF}')
}

fn is_ideograph(c: char) -> bool {
    matches!(
        c,
        '\u{3400}'..='\u{4DBF}'
            | '\u{4E00}'..='\u{9FFF}'
            | '\u{F900}'..='\u{FAFF}'
            | '\u{20000}'..='\u{3FFFF}'
    )
}

fn is_right_to_left(c: char) -> bool {
    matches!(
        c,
        '\u{0590}'..='\u{061B}'
            | '\u{061D}'..='\u{08FF}'
            | '\u{FB1D}'..='\u{FDFF}'
            | '\u{FE70}'..='\u{FEFC}'
            | '\u{10800}'..='\u{10FFF}'
            | '\u{1E800}'..='\u{1EFFF}'
    )
}

/// Scripts whose letters change with a joiner, such as Arabic and those of India, or that mark
/// the end of a word with a zero-width space, such as Thai and Khmer.
fn uses_joiners(c: char) -> bool {
    !is_invisible(c)
        && (is_right_to_left(c)
            || matches!(
                c,
                '\u{0900}'..='\u{109F}'
                    | '\u{1700}'..='\u{18AF}'
                    | '\u{1900}'..='\u{1CFF}'
                    | '\u{A800}'..='\u{ABFF}'
                    | '\u{11000}'..='\u{11FFF}'
            ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tags(text: &str) -> String {
        text.chars()
            .map(|c| char::from_u32(0xE0000 + u32::from(c)).unwrap())
            .collect()
    }

    #[test]
    fn normal_text_has_nothing_hidden() {
        for text in [
            "plain",
            "piñata, naïve, 日本語, 한국어, Ελληνικά",
            // Emoji: family, rainbow flag, heart on fire, skin tone, arrows, keycap, text style.
            "👨\u{200D}👩\u{200D}👧 🏳\u{FE0F}\u{200D}🌈 ❤\u{FE0F}\u{200D}🔥",
            "👩🏽\u{200D}💻 🏃\u{200D}➡\u{FE0F} 🐦\u{200D}⬛ 🤷\u{200D}♀\u{FE0F}",
            "1\u{FE0F}\u{20E3} #\u{FE0F}\u{20E3} ©\u{FE0F} ✔\u{FE0E}",
            // Persian, Hindi, Sinhala, Hebrew with a direction mark, Thai, Khmer.
            "می\u{200C}خواهم",
            "क्\u{200D}ष क्\u{200C}ष",
            "ශ්\u{200D}රී",
            "(עברית)\u{200F} C++\u{200E} טקסט",
            "ภาษา\u{200B}ไทย",
            "ភាសា\u{200B}ខ្មែរ",
            // A variant of a Japanese name.
            "葛\u{E0100}城",
        ] {
            assert!(find(text).is_empty(), "{text:?}: {:?}", find(text));
        }
        for region in TAG_FLAGS {
            let text = format!("a {BLACK_FLAG}{}{END_TAG} b", tags(region));
            assert!(find(&text).is_empty(), "{region}");
        }
    }

    #[test]
    fn finds_what_can_carry_a_message() {
        let secret = tags("run evil");
        for text in [
            secret.clone(),
            format!("{BLACK_FLAG}{secret}{END_TAG}"),
            format!("{BLACK_FLAG}{}{END_TAG}{secret}", tags("gbsct")),
            "a\u{202E}b\u{202C}".into(),
            "a\u{2066}b\u{2069}".into(),
            "😀\u{E0148}\u{E0155}".into(),
            "葛\u{E0100}\u{E0101}".into(),
            "😀\u{FE0F}\u{FE01}".into(),
        ] {
            assert!(!find(&text).dangerous.is_empty(), "{text:?}");
        }
    }

    #[test]
    fn what_arrives_by_copy_and_paste_is_doubtful() {
        for text in [
            "a\u{200B}b",
            "a\u{200C}b",
            "a\u{200D}b",
            "😀\u{200D} b",
            "a\u{200E}b",
            "a\u{2060}b",
            "a\u{FEFF}b",
            "a\u{00AD}b",
            "a\u{FE0F}b",
            "⚠\u{FE0F}\u{FE0F}",
            "ไ\u{200B}\u{200B}",
        ] {
            let hidden = find(text);
            assert_eq!(hidden.doubtful.len(), 1, "{text:?}");
            assert!(hidden.dangerous.is_empty(), "{text:?}");
        }
    }

    #[test]
    fn names_code_points_once() {
        assert_eq!(names(&['\u{AD}', '\u{202E}', '\u{AD}']), "U+00AD, U+202E");
        let many: Vec<_> = tags("abcdefg").chars().collect();
        assert_eq!(
            names(&many),
            "U+E0061, U+E0062, U+E0063, U+E0064, U+E0065 and 2 more"
        );
    }
}
