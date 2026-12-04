//! Answers arrive as markdown. A color terminal shows them styled; plain output
//! (pipes, NO_COLOR) keeps the markdown exactly as written.

use crate::table::{is_table, is_table_row, table_lines};
use crate::theme::{ColorDepth, Theme, Tone};
use crate::width::wrap_words;

/// Styles one line at a time, remembering whether it is inside a code block.
pub struct MarkdownStyler {
    theme: Theme,
    width: Option<usize>,
    in_code: bool,
    held: Vec<String>,
}

impl MarkdownStyler {
    /// A styler for `theme`; with a `width`, long lines wrap between words.
    pub fn new(theme: Theme, width: Option<usize>) -> Self {
        MarkdownStyler { theme, width, in_code: false, held: Vec::new() }
    }

    /// Forget the code block and the table in progress.
    pub fn reset(&mut self) {
        self.in_code = false;
        self.held.clear();
    }

    /// What is still held, at the end of an answer: a table, or lines that looked like one.
    pub fn flush(&mut self) -> Vec<String> {
        let rows = std::mem::take(&mut self.held);
        if is_table(&rows) {
            let theme = self.theme;
            return table_lines(&rows, &|cell| style_inline(cell, theme), self.width.unwrap_or(100));
        }
        rows.iter().map(|row| style_line(row, self.theme, self.width)).collect()
    }

    /// The lines now ready to show: none for a code fence or a table row (a table
    /// is held until it is complete), several when a table has ended.
    pub fn line(&mut self, text: &str) -> Vec<String> {
        if self.theme.depth == ColorDepth::None {
            return vec![text.to_string()];
        }
        if text.trim_start().starts_with("```") {
            self.in_code = !self.in_code;
            return self.flush();
        }
        if self.in_code {
            return vec![text.to_string()];
        }
        if is_table_row(text) {
            self.held.push(text.to_string());
            return Vec::new();
        }
        let mut lines = self.flush();
        lines.push(style_line(text, self.theme, self.width));
        lines
    }
}

/// Style headings, lists, quotes, bold, italics, inline code, links and tables for a color terminal.
pub fn style_markdown(text: &str, theme: Theme, width: Option<usize>) -> String {
    if theme.depth == ColorDepth::None {
        return text.to_string();
    }
    let mut styler = MarkdownStyler::new(theme, width);
    let mut lines: Vec<String> = text.split('\n').flat_map(|line| styler.line(line)).collect();
    lines.extend(styler.flush());
    lines.join("\n")
}

/// `## Title` as (2, "Title").
fn heading(line: &str) -> Option<(usize, &str)> {
    let level = line.chars().take_while(|character| *character == '#').count();
    let rest = &line[level..];
    let fits = (1..=6).contains(&level) && rest.starts_with(char::is_whitespace);
    fits.then(|| (level, rest.trim_start()))
}

/// `  - item` as ("  ", "item"); a star works as the bullet too.
fn bullet(line: &str) -> Option<(&str, &str)> {
    let body = line.trim_start();
    let rest = body.strip_prefix(['-', '*'])?;
    let fits = rest.starts_with(char::is_whitespace);
    fits.then(|| (&line[..line.len() - body.len()], rest.trim_start()))
}

/// How many characters `  12. ` takes at the start of a numbered item; 0 when it is none.
fn numbered(line: &str) -> usize {
    let body = line.trim_start();
    let digits = body.chars().take_while(char::is_ascii_digit).count();
    let rest = &body[digits..];
    let Some(after) = rest.strip_prefix(['.', ')']) else { return 0 };
    let text = after.trim_start();
    if digits == 0 || text.len() == after.len() { 0 } else { line.len() - text.len() }
}

/// Paint `text` with `tone`, re-applying `tone` after any inner reset followed by more text.
fn paint_keeping(theme: Theme, tone: Tone, text: &str) -> String {
    let painted = theme.paint(tone, text);
    if painted == text {
        return painted;
    }
    let reset = "\u{1b}[0m";
    let code = &painted[..painted.len() - text.len() - reset.len()];
    let mut out = String::from(code);
    let mut rest = text;
    while let Some(at) = rest.find(reset) {
        let after = &rest[at + reset.len()..];
        out.push_str(&rest[..at + reset.len()]);
        if !after.trim_start_matches(reset).is_empty() {
            out.push_str(code);
        }
        rest = after;
    }
    out.push_str(rest);
    out + reset
}

/// Wrapped lines of a list item line up under its text, not under its bullet.
fn style_line(line: &str, theme: Theme, width: Option<usize>) -> String {
    if let Some((level, text)) = heading(line) {
        let bold = paint_keeping(theme, Tone::Bold, &style_inline(text, theme));
        return if level == 1 { paint_keeping(theme, Tone::Italic, &bold) } else { bold };
    }
    if let Some(quote) = line.trim_start().strip_prefix('>') {
        let quote = quote.strip_prefix(char::is_whitespace).unwrap_or(quote);
        return format!("▎ {}", paint_keeping(theme, Tone::Italic, &style_inline(quote, theme)));
    }
    let lead = line.len() - line.trim_start().len();
    let item = bullet(line);
    let styled = match item {
        Some((indent, text)) => format!("{indent}- {}", style_inline(text, theme)),
        None => style_inline(line, theme),
    };
    let Some(width) = width else { return styled };
    let hang = if item.is_some() { lead + 2 } else { numbered(line).max(lead) };
    wrap_words(&styled, width.saturating_sub(1), hang)
}

/// Inline code first, so stars inside it are never read as bold or italics.
fn style_inline(text: &str, theme: Theme) -> String {
    let mut out = String::new();
    let (mut plain_from, mut scan) = (0, 0);
    while let Some(open) = text[scan..].find('`').map(|at| scan + at) {
        let Some(close) = text[open + 1..].find('`').map(|at| open + 1 + at) else { break };
        scan = close + 1;
        if close == open + 1 {
            scan = close;
            continue;
        }
        out.push_str(&style_plain(&text[plain_from..open], theme));
        out.push_str(&theme.paint(Tone::Info, &text[open + 1..close]));
        plain_from = scan;
    }
    out + &style_plain(&text[plain_from..], theme)
}

/// Links, bold and emphasis in text that holds no inline code.
fn style_plain(text: &str, theme: Theme) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some((open, label, address, end)) = next_link(rest) {
        out.push_str(&style_marks(&rest[..open], theme));
        let shown = if label == address { address.to_string() } else { format!("{} ({address})", style_marks(label, theme)) };
        out.push_str(&shown);
        rest = &rest[open + end..];
    }
    out + &style_marks(rest, theme)
}

/// Bold and emphasis outside links and inline code.
fn style_marks(text: &str, theme: Theme) -> String {
    let bold = replace_pairs(text, "**", |inner| paint_keeping(theme, Tone::Bold, &emphasize(inner, theme)));
    emphasize(&bold, theme)
}

/// The first markdown link in `text`: its start offset, label, address and byte length.
fn next_link(text: &str) -> Option<(usize, &str, &str, usize)> {
    let mut scan = 0;
    while let Some(at) = text[scan..].find('[') {
        let open = scan + at;
        if let Some((label, address, end)) = link_at(&text[open..]) {
            return Some((open, label, address, end));
        }
        scan = open + 1;
    }
    None
}

/// The link starting at the `[` that opens `text`: its label, its address and its length.
fn link_at(text: &str) -> Option<(&str, &str, usize)> {
    let close = text.find(']')?;
    let label = &text[1..close];
    let after = text[close + 1..].strip_prefix('(')?;
    let end = after.find(')')?;
    let address = &after[..end];
    let web = address.starts_with("http:") || address.starts_with("https:");
    let fits = !label.is_empty() && web && !address.contains(char::is_whitespace);
    fits.then_some((label, address, close + 2 + end + 1))
}

/// Replace `<mark>inner<mark>` where the inner text touches both marks and holds no star.
fn replace_pairs(text: &str, mark: &str, paint: impl Fn(&str) -> String) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(open) = rest.find(mark) {
        let body = &rest[open + mark.len()..];
        let inner = body.find(mark).map(|close| &body[..close]);
        match inner.filter(|inner| touches(inner) && !inner.contains('*')) {
            Some(inner) => {
                out.push_str(&rest[..open]);
                out.push_str(&paint(inner));
                rest = &body[inner.len() + mark.len()..];
            }
            None => {
                let step = open + rest[open..].chars().next().map_or(1, char::len_utf8);
                out.push_str(&rest[..step]);
                rest = &rest[step..];
            }
        }
    }
    out + rest
}

/// True when the text is not empty and neither starts nor ends with a space.
fn touches(inner: &str) -> bool {
    !inner.is_empty() && !inner.starts_with(char::is_whitespace) && !inner.ends_with(char::is_whitespace)
}

fn is_word(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

/// `*text*` or `_text_` standing on its own. A mark inside a word (my_file_name,
/// a*b*c) or beside a space (2 * 3) is not emphasis and is left as written.
fn emphasize(text: &str, theme: Theme) -> String {
    let characters: Vec<char> = text.chars().collect();
    let (mut out, mut index, mut free_from) = (String::new(), 0, 0);
    while index < characters.len() {
        match emphasis_at(&characters, index, free_from) {
            Some(close) => {
                let inner: String = characters[index + 1..close].iter().collect();
                out.push_str(&paint_keeping(theme, Tone::Italic, &inner));
                (index, free_from) = (close + 1, close + 2);
            }
            None => {
                out.push(characters[index]);
                index += 1;
            }
        }
    }
    out
}

/// Where the emphasis opening at `open` closes, when one does. The character
/// before it must be free: not part of the emphasis before.
fn emphasis_at(characters: &[char], open: usize, free_from: usize) -> Option<usize> {
    let mark = characters[open];
    let before = open.checked_sub(1).map(|at| characters[at]);
    let stands_alone = match before {
        None => open == 0 && free_from == 0,
        Some(before) => open >= free_from && before != '*' && !is_word(before),
    };
    if !(mark == '*' || mark == '_') || !stands_alone {
        return None;
    }
    let close = open + 1 + characters[open + 1..].iter().position(|character| *character == mark)?;
    let inner = &characters[open + 1..close];
    let touches = |character: &char| !character.is_whitespace() && *character != mark;
    let after = characters.get(close + 1).copied();
    let ends = !after.is_some_and(is_word) && (mark == '_' || after != Some('*'));
    (inner.first().is_some_and(touches) && inner.last().is_some_and(touches) && ends).then_some(close)
}
