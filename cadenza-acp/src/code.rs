//! Colours code, in the colours Pi gives it.

use std::sync::LazyLock;

use ratatui::style::{Color, Style, Stylize as _};
use ratatui::text::{Line, Span};
use syntect::easy::HighlightLines;
use syntect::highlighting::{Color as Rgba, ScopeSelectors, StyleModifier, Theme, ThemeItem, ThemeSettings};
use syntect::parsing::SyntaxSet;

use crate::theme;

static SYNTAXES: LazyLock<SyntaxSet> = LazyLock::new(two_face::syntax::extra_no_newlines);

static COLORS: LazyLock<Theme> = LazyLock::new(|| {
    let scopes = [
        ("comment, punctuation, keyword.operator", theme::MUTED),
        ("keyword, storage", theme::LINK),
        ("entity.name.function, support.function, variable.function", theme::WARNING),
        ("variable", theme::VARIABLE),
        ("string, punctuation.definition.string", theme::STRING),
        ("constant", theme::SUCCESS),
        ("entity.name, entity.other.inherited-class, support.type, support.class", theme::ACCENT),
        ("comment punctuation", theme::MUTED),
    ];
    let scopes = scopes.into_iter().filter_map(|(scope, color)| {
        let style = StyleModifier { foreground: Some(rgba(color)?), ..StyleModifier::default() };
        Some(ThemeItem { scope: scope.parse::<ScopeSelectors>().ok()?, style })
    });
    let settings = ThemeSettings { foreground: Some(PLAIN), ..ThemeSettings::default() };
    Theme { settings, scopes: scopes.collect(), ..Theme::default() }
});

/// What has no colour of its own is in the terminal's.
const PLAIN: Rgba = Rgba { r: 0, g: 0, b: 0, a: 0 };

fn rgba(color: Color) -> Option<Rgba> {
    let Color::Rgb(r, g, b) = color else { return None };
    Some(Rgba { r, g, b, a: 255 })
}

/// The lines of `code` in `language`. In one that is not known they are all of one colour.
pub fn lines(code: &str, language: &str) -> Vec<Line<'static>> {
    let plain = |line: &str| Line::from(line.to_owned().fg(theme::SUCCESS));
    let Some(syntax) = SYNTAXES.find_syntax_by_token(language).filter(|_| !language.is_empty()) else {
        return code.lines().map(plain).collect();
    };
    let mut highlighter = HighlightLines::new(syntax, &COLORS);
    let lines = code.lines().map(|line| match highlighter.highlight_line(line, &SYNTAXES) {
        Ok(parts) => {
            parts.into_iter().map(|(style, part)| Span::styled(part.to_owned(), colored(style.foreground))).collect()
        }
        Err(_) => plain(line),
    });
    lines.collect()
}

fn colored(color: Rgba) -> Style {
    match color {
        PLAIN => Style::new(),
        Rgba { r, g, b, .. } => Style::new().fg(Color::Rgb(r, g, b)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_known_of_a_language_is_coloured_and_no_text_is_lost() {
        let code = "// It adds.\nfn add(a: u8) -> u8 {\n    a + 1\n}";
        let lines = lines(code, "rust");
        assert_eq!(lines.iter().map(ToString::to_string).collect::<Vec<_>>().join("\n"), code);
        let color = |line: usize, text: &str| {
            lines[line].spans.iter().find(|span| span.content.contains(text)).and_then(|span| span.style.fg)
        };
        assert_eq!(color(0, "It adds."), Some(theme::MUTED));
        assert_eq!(color(1, "fn"), Some(theme::LINK));
        assert_eq!(color(1, "add"), Some(theme::WARNING));
        assert_eq!(color(2, "1"), Some(theme::SUCCESS));
    }

    #[test]
    fn the_languages_agents_write_are_known() {
        for language in [
            "rust",
            "ts",
            "tsx",
            "typescript",
            "js",
            "json",
            "python",
            "bash",
            "sh",
            "toml",
            "yaml",
            "diff",
            "sql",
            "go",
        ] {
            assert!(SYNTAXES.find_syntax_by_token(language).is_some(), "{language}");
        }
        assert_eq!(lines("a\nb", "no such").len(), 2);
    }
}
