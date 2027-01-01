/// Text from a model or the clipboard, without characters that hide or reorder what is shown.
pub fn clean(s: &str) -> String {
    let hidden = |c: char| {
        (c.is_control() && c != '\n')
            || matches!(c, '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}')
            || matches!(c, '\u{e0000}'..='\u{e007f}')
    };
    s.replace("\r\n", "\n")
        .replace('\t', " ")
        .chars()
        .filter(|c| !hidden(*c))
        .collect::<String>()
        .trim()
        .to_owned()
}

/// Words only, for comparing.
fn words(s: &str) -> String {
    s.to_lowercase()
        .split(|c: char| c.is_ascii_punctuation() || c.is_whitespace() || c == '।')
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Whether the quote is in the text, apart from case, spaces and punctuation.
pub fn quoted(text: &str, quote: &str) -> bool {
    let quote = words(quote);
    !quote.is_empty() && format!(" {} ", words(text)).contains(&format!(" {quote} "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_characters_go_and_hindi_stays() {
        assert_eq!(clean(" a\u{202e}b\u{0}\r\nकल मीटिंग\u{e0041} "), "ab\nकल मीटिंग");
        // Joiners change how Hindi is written.
        assert_eq!(clean("क्\u{200d}ष"), "क्\u{200d}ष");
    }

    #[test]
    fn a_quote_is_whole_words() {
        assert!(quoted("Kal, bijli ka bill bharna hai", "bijli ka BILL"));
        assert!(!quoted("billing", "bill"));
        assert!(!quoted("x", "..."));
    }
}
