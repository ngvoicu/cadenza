//! Text that came from an agent, made safe to show: a terminal must never act on it.

use agent_client_protocol::v1::schema::{ContentBlock, EmbeddedResource, EmbeddedResourceResource};

/// One line of it: every run of whitespace is one space, and nothing in it is a control.
pub fn line(raw: &str) -> String {
    let shown: String = raw.chars().map(|c| if c.is_whitespace() { ' ' } else { c }).filter(|c| is_shown(*c)).collect();
    shown.split(' ').filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ")
}

/// A block of it, whose line breaks stand. Safe to call on each piece of a stream.
pub fn block(raw: &str) -> String {
    raw.replace('\t', "    ").chars().filter(|c| *c == '\n' || is_shown(*c)).collect()
}

/// What a piece of content says. What is no text is named.
pub fn content(content: &ContentBlock) -> String {
    match content {
        ContentBlock::Text(content) => block(&content.text),
        ContentBlock::Image(_) => "[image]".to_owned(),
        ContentBlock::Audio(_) => "[audio]".to_owned(),
        ContentBlock::ResourceLink(link) => format!("[{}]", line(&link.uri)),
        ContentBlock::Resource(EmbeddedResource {
            resource: EmbeddedResourceResource::TextResourceContents(resource),
            ..
        }) => block(&resource.text),
        _ => "[resource]".to_owned(),
    }
}

/// `text`, or as much of it as `max` bytes hold with an ellipsis at its end.
pub fn cut(text: &str, max: usize) -> String {
    const ELLIPSIS: &str = "…";
    if text.len() <= max {
        return text.to_owned();
    }
    let kept = text.floor_char_boundary(max.saturating_sub(ELLIPSIS.len()));
    format!("{}{ELLIPSIS}", text[..kept].trim_end())
}

/// Whether a character shows as itself. Controls do not, nor what reorders or hides the text
/// around it. The joiners do: emoji and several scripts are written with them.
fn is_shown(c: char) -> bool {
    !c.is_control()
        && !matches!(c, '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_has_no_control_and_keeps_its_words_apart() {
        assert_eq!(line("  one\r\n\ttwo\u{85}three  "), "one two three");
        assert_eq!(line("\x1b]7501;state=error\x07ok\u{9b}31m"), "]7501;state=errorok31m");
        assert_eq!(line("safe\u{202e}txt.exe"), "safetxt.exe");
        assert_eq!(line("👩\u{200d}💻"), "👩\u{200d}💻");
    }

    #[test]
    fn a_block_keeps_its_line_breaks() {
        assert_eq!(block("fn a() {\r\n\tb\x1b[31m\n}"), "fn a() {\n    b[31m\n}");
    }

    #[test]
    fn a_cut_is_within_its_bytes_and_on_a_character() {
        assert_eq!(cut("short", 5), "short");
        assert_eq!(cut("îîîî", 7), "îî…");
        assert!(cut(&"é".repeat(3000), 2048).len() <= 2048);
    }
}
