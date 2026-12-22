//! Web addresses: which are found in a text, and how a terminal is told of one.

use std::ops::Range;

/// The longest address a terminal is asked to open.
const MAX_BYTES: usize = 2048;

/// Whether the terminal is taken to follow links. All that Apple says of its own is that it opens
/// the addresses that are written out.
pub fn are_followed() -> bool {
    std::env::var_os("TERM_PROGRAM").is_none_or(|program| program != "Apple_Terminal")
}

/// `written` as an address a terminal may open, none when it is no web address. It goes out within
/// an escape sequence, so nothing is left in it that could end one.
pub fn address(written: &str) -> Option<String> {
    let rest = ["https://", "http://"].iter().find_map(|scheme| {
        written.get(..scheme.len()).filter(|start| start.eq_ignore_ascii_case(scheme)).map(|_| &written[scheme.len()..])
    });
    if rest?.is_empty() || written.contains(|c: char| c.is_control() || c.is_whitespace()) {
        return None;
    }
    let address: String = written
        .chars()
        .map(|c| match c {
            '!'..='~' => c.to_string(),
            _ => c.to_string().bytes().map(|byte| format!("%{byte:02X}")).collect(),
        })
        .collect();
    (address.len() <= MAX_BYTES).then_some(address)
}

/// Where in `text` web addresses stand, without the punctuation of the sentence around them.
pub fn find(text: &str) -> Vec<(Range<usize>, String)> {
    let mut found: Vec<(Range<usize>, String)> = Vec::new();
    for (scheme, _) in text.match_indices("://") {
        let Some(start) =
            ["https", "http"].iter().find_map(|name| text[..scheme].ends_with(name).then(|| scheme - name.len()))
        else {
            continue;
        };
        let is_within = found.last().is_some_and(|(last, _)| last.end > start);
        if is_within || text[..start].ends_with(|c: char| c.is_alphanumeric()) {
            continue;
        }
        let end = text[start..].find(|c: char| c.is_whitespace() || "<>\"`|│".contains(c));
        let written = trimmed(&text[start..end.map_or(text.len(), |end| start + end)]);
        if let Some(address) = address(written) {
            found.push((start..start + written.len(), address));
        }
    }
    found
}

fn trimmed(mut written: &str) -> &str {
    while let Some(last) = written.chars().last() {
        let is_open = |open: char| written.matches(open).count() >= written.matches(last).count();
        let is_part = match last {
            '.' | ',' | ';' | ':' | '!' | '?' | '\'' | '*' | '_' | '…' => false,
            ')' => is_open('('),
            ']' => is_open('['),
            '}' => is_open('{'),
            _ => true,
        };
        if is_part {
            break;
        }
        written = &written[..written.len() - last.len_utf8()];
    }
    written
}

/// `shown` as a link to `address`, by OSC 8. Each piece of a link is told of on its own, so that
/// one drawn again alone still leads there; the id makes them one link.
pub fn sequence(shown: &str, address: &str) -> String {
    format!("\x1b]8;id=cadenza;{address}\x1b\\{shown}\x1b]8;;\x1b\\")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_web_address_is_one_and_it_cannot_end_the_sequence() {
        assert_eq!(address("HTTPS://a.ro/ș").as_deref(), Some("HTTPS://a.ro/%C8%99"));
        for no in ["", "https://", "file:///etc/passwd", "javascript:alert(1)", "src/main.rs", "é"] {
            assert_eq!(address(no), None, "{no}");
        }
        for hostile in ["https://a\x1b]7501;state=error\x07", "https://a\u{9c}", "https://a b", "https://a\n"] {
            assert_eq!(address(hostile), None, "{hostile:?}");
        }
        assert_eq!(address(&format!("https://{}", "a".repeat(MAX_BYTES))), None);
    }

    #[test]
    fn an_address_is_found_without_the_sentence_around_it() {
        let found = |text: &str| find(text).into_iter().map(|(at, _)| text[at].to_owned()).collect::<Vec<_>>();
        assert_eq!(found("See https://a.ro/b, or (http://c.ro/d_(e))."), ["https://a.ro/b", "http://c.ro/d_(e)"]);
        assert_eq!(found("**https://a.ro/?to=https://b.ro**"), ["https://a.ro/?to=https://b.ro"]);
        assert_eq!(found("xhttps://a.ro https:// ftp://a.ro"), Vec::<String>::new());
    }
}
