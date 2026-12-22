//! Canonical spelling for Latin Uzbek Oʻ / Gʻ in recognized speech.
//! The recognizer does not return a language ID in auto mode. Use local
//! evidence from this segment only and leave ambiguous utterances alone.
use std::borrow::Cow;

fn mark(c: char) -> bool {
    matches!(c, '\'' | '\u{2018}' | '\u{2019}' | '\u{02bc}' | '\u{02bb}')
}

fn context(s: &str) -> bool {
    let mut suffixes = 0;
    for word in s.split_whitespace() {
        let word = word
            .trim_matches(|c: char| c.is_ascii_punctuation())
            .to_ascii_lowercase();
        if matches!(
            word.as_str(),
            "bilan"
                | "uchun"
                | "chunki"
                | "hamda"
                | "biroq"
                | "lekin"
                | "qaysi"
                | "qanday"
                | "kerak"
                | "bugun"
                | "barcha"
                | "shuning"
                | "siz"
                | "yoki"
                | "emas"
                | "yaxshi"
                | "rahmat"
                | "hamma"
                | "bizning"
        ) {
            return true;
        }
        if word.len() >= 6
            && [
                "dagi", "lar", "lari", "larini", "ning", "imiz", "ingiz", "moqda", "gan", "iladi",
            ]
            .iter()
            .any(|end| word.ends_with(end))
        {
            suffixes += 1;
            if suffixes >= 2 {
                return true;
            }
        }
    }
    false
}

pub(crate) fn normalize<'a>(s: &'a str, language: &str) -> Cow<'a, str> {
    if !matches!(language, "uz" | "auto")
        || !s.chars().any(mark)
        || (language == "auto" && !context(s))
    {
        return Cow::Borrowed(s);
    }
    let mut out = String::new();
    let mut offset = 0;
    let mut copied = 0;
    for token in s.split_inclusive(char::is_whitespace) {
        let start = offset;
        offset += token.len();
        // Do not rewrite addresses, identifiers or hyphenated/code-like tokens.
        let word = token.trim_end().trim_matches(|c: char| {
            matches!(
                c,
                '.' | ','
                    | ':'
                    | ';'
                    | '?'
                    | '!'
                    | '('
                    | ')'
                    | '['
                    | ']'
                    | '"'
                    | '“'
                    | '”'
                    | '«'
                    | '»'
            )
        });
        if !word.chars().all(|c| c.is_ascii_alphabetic() || mark(c)) {
            continue;
        }
        let mut prev = None;
        for (i, c) in token.char_indices() {
            let after = &token[i + c.len_utf8()..];
            let before = prev;
            prev = Some(c);
            if !mark(c) || c == '\u{02bb}' || !matches!(before, Some('o' | 'O' | 'g' | 'G')) {
                continue;
            }
            // A proper name (O'Neill), terminal quotation mark or an English
            // contraction/possessive is not a safe candidate.
            let tail = after
                .split(|c: char| !c.is_ascii_alphabetic())
                .next()
                .unwrap_or("");
            if !tail.starts_with(|c: char| c.is_ascii_lowercase())
                || matches!(
                    tail,
                    "s" | "d" | "ll" | "ve" | "re" | "m" | "t" | "clock" | "er" | "day"
                )
            {
                continue;
            }
            let pos = start + i;
            out.push_str(&s[copied..pos]);
            out.push('\u{02bb}');
            copied = pos + c.len_utf8();
        }
    }
    if copied == 0 {
        return Cow::Borrowed(s);
    }
    out.push_str(&s[copied..]);
    Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonicalizes_only_inside_letters() {
        let input = "O'zbek, g‘isht. G’alla, oʼrik, oʻt, to'g'ri! Ma'no, e'lon.";
        let expected = "Oʻzbek, gʻisht. Gʻalla, oʻrik, oʻt, toʻgʻri! Ma'no, e'lon.";
        assert_eq!(normalize(input, "uz"), expected);
        assert_eq!(normalize(expected, "uz"), expected);
    }

    #[test]
    fn auto_requires_context() {
        assert_eq!(
            normalize("Bugun o'rik gulladi.", "auto"),
            "Bugun oʻrik gulladi."
        );
        assert_eq!(
            normalize("Bolalar maktabdagi o'yin.", "auto"),
            "Bolalar maktabdagi oʻyin."
        );
        for s in [
            "O'rik",
            "G'isht",
            "Chicago's O'Connor",
            "We met O'Neill at two o'clock.",
            "G'day!",
            "dog's toy",
            "текст o'yin",
        ] {
            assert_eq!(normalize(s, "auto"), s);
        }
    }

    #[test]
    fn keep_other_languages_and_protected_text() {
        for code in "ru en kk ky be fr es ba ka hy ro tk az tg de it nl pl pt tt".split_whitespace()
        {
            let s = "Bugun O'zbek, G'alla!";
            assert_eq!(normalize(s, code), s);
        }
        for code in ["auto", "uz"] {
            let s = "Bugun  O'Neill dog's Chicago’s  o'clock G'day o'  'go' \nwww.o'yin.uz x@o'yin.uz O'Brien";
            assert_eq!(normalize(s, code), s);
            assert_eq!(
                normalize("Bugun\t«O'zbek»!\nBiz g'alla.", code),
                "Bugun\t«Oʻzbek»!\nBiz gʻalla."
            );
        }
    }
}
