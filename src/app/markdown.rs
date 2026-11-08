//! Live markdown highlighting for the editor, expressed as edtui `Highlight` ranges.
//!
//! edtui applies the *first* matching range to a cell, so inner elements (code, tags, emphasis)
//! are pushed before line-level styles (headings, quotes, done tasks).

use edtui::{EditorState, Highlight, Index2, Lines};
use ratatui::style::{Modifier, Style};

use crate::config;
use crate::note::{self, is_tag_char};
use crate::ui::theme::{
    accent, accent2, background, border, code, err, muted, ok, surface_raised, tag, warn,
};

/// Styles for one highlight mode; `highlights` never builds a `Style` itself.
#[derive(Clone, Copy)]
pub struct Scheme {
    pub h1: Style,
    pub h2: Style,
    pub h3: Style,
    pub code: Style,
    pub link: Style,
    pub tag: Style,
    pub quote: Style,
    pub task: Style,
    pub dim: Style,
    /// List markers (`- `, `1. `) and checkboxes — always kept visible in live preview.
    pub list: Style,
    /// Table pipe / rule chrome.
    pub table: Style,
    /// Markdown chrome hidden on inactive live-preview lines.
    pub conceal: Style,
    /// `==highlight==` marker.
    pub mark: Style,
    /// `~~struck~~` text.
    pub strike: Style,
    /// `%%comment%%` text.
    pub comment: Style,
    colored: bool,
}

impl Scheme {
    /// Invisible chrome via background-matching foreground.
    ///
    /// Avoids `Modifier::HIDDEN` (SGR 8): support varies by terminal, and hiding list
    /// markers that way leaves confusing gaps and breaks editing cues.
    fn conceal_style() -> Style {
        Style::new().fg(background())
    }

    pub fn mono() -> Scheme {
        let dim = Style::new().fg(muted());
        let bold = Style::new().add_modifier(Modifier::BOLD);
        Scheme {
            h1: bold,
            h2: bold,
            h3: bold,
            code: dim,
            link: Style::new().add_modifier(Modifier::UNDERLINED),
            tag: dim,
            quote: Style::new().add_modifier(Modifier::ITALIC),
            task: dim,
            dim,
            list: dim,
            table: dim,
            conceal: Self::conceal_style(),
            mark: Style::new().add_modifier(Modifier::REVERSED),
            strike: Style::new().add_modifier(Modifier::CROSSED_OUT),
            comment: dim.add_modifier(Modifier::ITALIC),
            colored: false,
        }
    }

    pub fn color() -> Scheme {
        let dim = Style::new().fg(muted());
        let accent = Style::new().fg(accent());
        Scheme {
            h1: accent.add_modifier(Modifier::BOLD),
            h2: Style::new().fg(warn()),
            h3: Style::new().fg(accent2()),
            code: Style::new().fg(code()).bg(surface_raised()),
            link: accent.add_modifier(Modifier::UNDERLINED),
            tag: Style::new().fg(tag()),
            quote: dim.add_modifier(Modifier::ITALIC),
            task: accent,
            dim,
            list: Style::new().fg(accent2()),
            table: Style::new().fg(border()),
            conceal: Self::conceal_style(),
            mark: Style::new().fg(background()).bg(warn()),
            strike: dim.add_modifier(Modifier::CROSSED_OUT),
            comment: dim.add_modifier(Modifier::ITALIC),
            colored: true,
        }
    }

    pub fn for_mode(m: config::Highlight) -> Scheme {
        match m {
            config::Highlight::Color => Scheme::color(),
            config::Highlight::Mono => Scheme::mono(),
        }
    }

    /// Obsidian-style live preview: hide chrome on lines that are not focused.
    /// List markers and table structure stay visible so lists/tables remain readable.
    fn for_live_line(self, focused: bool) -> Scheme {
        if focused {
            self
        } else {
            Scheme {
                dim: self.conceal,
                comment: self.conceal,
                ..self
            }
        }
    }
}

/// `(marker end, checkbox range)` for a list line: `  - [x] text` → marker `  - ` and box `[x]`.
pub struct ListLine {
    /// Column where the item text starts (after marker and checkbox).
    pub text_start: usize,
    /// Marker text as typed (`- `, `* `, `3. `), without indentation.
    pub marker: String,
    pub indent: usize,
    /// Column of `[` when the item has a checkbox.
    pub checkbox: Option<usize>,
    pub done: bool,
}

/// Parse a list item line; `None` when the line is not a list item.
pub fn list_line(line: &[char]) -> Option<ListLine> {
    let indent = line.iter().take_while(|c| **c == ' ').count();
    let rest = &line[indent..];
    let marker_len = match rest {
        ['-' | '*' | '+', ' ', ..] => 2,
        _ => {
            let digits = rest.iter().take_while(|c| c.is_ascii_digit()).count();
            if digits > 0 && rest.get(digits) == Some(&'.') && rest.get(digits + 1) == Some(&' ') {
                digits + 2
            } else {
                return None;
            }
        }
    };
    let marker: String = rest[..marker_len].iter().collect();
    let after = &rest[marker_len..];
    let (checkbox, done, text_start) = match after {
        ['[', m, ']', ' ', ..] | ['[', m, ']'] if matches!(m, ' ' | 'x' | 'X') => (
            Some(indent + marker_len),
            *m != ' ',
            indent + marker_len + 4.min(after.len()),
        ),
        _ => (None, false, indent + marker_len),
    };
    Some(ListLine {
        text_start,
        marker,
        indent,
        checkbox,
        done,
    })
}

/// Tag under column `col` (`#work/project` → `work/project`), if any.
pub fn tag_at(line: &[char], col: usize) -> Option<String> {
    let mut i = 0;
    while i < line.len() {
        if line[i] == '#' && (i == 0 || line[i - 1].is_whitespace()) {
            let body = line[i + 1..]
                .iter()
                .take_while(|c| is_tag_char(**c))
                .count();
            if body > 0 && (i..=i + body).contains(&col) {
                let tag: String = line[i + 1..i + 1 + body].iter().collect();
                let tag = tag.trim_end_matches(['/', '-']).to_lowercase();
                return (!tag.is_empty() && !tag.chars().all(|c| c.is_ascii_digit()))
                    .then_some(tag);
            }
            i += body + 1;
            continue;
        }
        i += 1;
    }
    None
}

/// `[[target]]` opening at `i`: the closing `]]` index `j` and the trimmed inner range
/// `(start, end_inclusive)`; same acceptance rule as `note::links_of`.
fn wikilink(line: &[char], i: usize) -> Option<(usize, usize, usize)> {
    if line.get(i) != Some(&'[') || line.get(i + 1) != Some(&'[') {
        return None;
    }
    let j =
        (i + 2..line.len().saturating_sub(1)).find(|&j| line[j] == ']' && line[j + 1] == ']')?;
    if line[i + 2..j].iter().any(|&c| c == '[' || c == ']') {
        return None;
    }
    let start = (i + 2..j).find(|&k| !line[k].is_whitespace())?;
    let end = (i + 2..j).rev().find(|&k| !line[k].is_whitespace())?;
    Some((j, start, end))
}

/// `[[target]]` under column `col` → trimmed target.
pub fn link_at(line: &[char], col: usize) -> Option<String> {
    let mut i = 0;
    while i + 1 < line.len() {
        if let Some((j, start, end)) = wikilink(line, i) {
            if (i..=j + 1).contains(&col) {
                let inner: String = line[start..=end].iter().collect();
                let target = note::link_note(&inner);
                return (!target.is_empty()).then(|| target.to_string());
            }
            i = j + 2;
            continue;
        }
        i += 1;
    }
    None
}

/// Marker for the line that follows `line` when Enter is pressed: `1. ` → `2. `.
pub fn next_marker(l: &ListLine) -> String {
    let mut out = " ".repeat(l.indent);
    if let Ok(n) = l.marker.trim_end_matches(". ").parse::<u32>() {
        out.push_str(&format!("{}. ", n + 1));
    } else {
        out.push_str(&l.marker);
    }
    if l.checkbox.is_some() {
        out.push_str("[ ] ");
    }
    out
}

struct Sink<'a> {
    row: usize,
    out: &'a mut Vec<Highlight>,
}

impl Sink<'_> {
    fn push(&mut self, start: usize, end_inclusive: usize, style: Style) {
        if end_inclusive >= start {
            self.out.push(Highlight::new(
                Index2::new(self.row, start),
                Index2::new(self.row, end_inclusive),
                style,
            ));
        }
    }
}

fn is_word(c: Option<&char>) -> bool {
    c.is_some_and(|c| c.is_alphanumeric())
}

/// Index of the first character of a two-character closer (`==`, `~~`, `%%`).
fn closer(line: &[char], from: usize, until: usize, ch: char) -> Option<usize> {
    let mut i = from;
    while i + 1 < until {
        if line[i] == ch && line[i + 1] == ch {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// Inline elements: code spans, links, bold/italic, tags, highlights, strike, comments.
fn inline(line: &[char], from: usize, until: usize, s: &mut Sink, sc: &Scheme) {
    let dim_s = sc.dim;
    let n = until.min(line.len());
    let mut i = from;
    while i < n {
        let c = line[i];
        match c {
            '`' => {
                if let Some(j) = (i + 1..n).find(|&j| line[j] == '`') {
                    s.push(i, i, dim_s);
                    if j > i + 1 {
                        s.push(i + 1, j - 1, sc.code);
                    }
                    s.push(j, j, dim_s);
                    i = j + 1;
                    continue;
                }
            }
            '=' | '~' | '%' => {
                let mate = line.get(i + 1) == Some(&c);
                let doubled = line.get(i.wrapping_sub(1)) == Some(&c);
                if mate
                    && !doubled
                    && let Some(j) = closer(line, i + 2, n, c)
                {
                    if j > i + 2 {
                        let style = match c {
                            '=' => sc.mark,
                            '~' => sc.strike,
                            _ => sc.comment,
                        };
                        s.push(i, i + 1, dim_s);
                        s.push(j, j + 1, dim_s);
                        s.push(i + 2, j - 1, style);
                    }
                    i = j + 2;
                    continue;
                }
            }
            '[' => {
                // [[wikilink]]. Text after `|` is the alias Obsidian shows.
                if let Some((j, start, end)) = wikilink(line, i) {
                    s.push(i, i + 1, dim_s);
                    if let Some(bar) = line[start..=end].iter().position(|&ch| ch == '|') {
                        let bar = start + bar;
                        s.push(start, bar, dim_s);
                        if bar < end {
                            s.push(bar + 1, end, sc.link);
                        }
                    } else {
                        s.push(start, end, sc.link);
                    }
                    s.push(j, j + 1, dim_s);
                    i = j + 2;
                    continue;
                }
                // [text](url)
                if let Some(close) = (i + 1..n).find(|&j| line[j] == ']')
                    && line.get(close + 1) == Some(&'(')
                    && let Some(end) = (close + 2..n).find(|&j| line[j] == ')')
                {
                    s.push(i, i, dim_s);
                    s.push(i + 1, close - 1, sc.link);
                    s.push(close, end, dim_s);
                    i = end + 1;
                    continue;
                }
            }
            '*' | '_' => {
                let double = line.get(i + 1) == Some(&c);
                let len = if double { 2 } else { 1 };
                let opens = !is_word(line.get(i.wrapping_sub(1))) && is_word(line.get(i + len));
                if opens {
                    let mut j = i + len;
                    let mut found = None;
                    while j + len <= n {
                        if line[j..j + len].iter().all(|&x| x == c) && is_word(line.get(j - 1)) {
                            found = Some(j);
                            break;
                        }
                        j += 1;
                    }
                    if let Some(j) = found {
                        let style = if double {
                            Style::new().add_modifier(Modifier::BOLD)
                        } else {
                            Style::new().add_modifier(Modifier::ITALIC)
                        };
                        s.push(i, i + len - 1, dim_s);
                        s.push(i + len, j - 1, style);
                        s.push(j, j + len - 1, dim_s);
                        i = j + len;
                        continue;
                    }
                }
            }
            '#' => {
                let at_boundary = i == 0 || line[i - 1].is_whitespace();
                let body = line[i + 1..]
                    .iter()
                    .take_while(|c| is_tag_char(**c))
                    .count();
                if at_boundary
                    && body > 0
                    && !line[i + 1..i + 1 + body].iter().all(|c| c.is_ascii_digit())
                {
                    s.push(i, i + body, sc.tag);
                    i += body + 1;
                    continue;
                }
            }
            _ => {}
        }
        i += 1;
    }
}

struct CalloutLine {
    bracket: usize,
    /// Inclusive end of `[!type]` and a trailing `+` or `-` fold marker.
    chrome_end: usize,
    name: String,
    title: usize,
}

/// `> [!type] title`, with the fold marker either inside (`[!type-]`) or just after (`[!type]-`).
fn callout_line(line: &[char], indent: usize) -> Option<CalloutLine> {
    let mut i = indent + 1;
    if line.get(i) == Some(&' ') {
        i += 1;
    }
    if line.get(i) != Some(&'[') || line.get(i + 1) != Some(&'!') {
        return None;
    }
    let name_at = i + 2;
    let close = (name_at..line.len()).find(|&k| line[k] == ']')?;
    let mut name: String = line[name_at..close].iter().collect();
    if name.len() > 1 && (name.ends_with('+') || name.ends_with('-')) {
        name.pop();
    }
    if name.is_empty()
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return None;
    }
    let mut chrome_end = close;
    if matches!(line.get(close + 1), Some('+' | '-')) {
        chrome_end = close + 1;
    }
    let mut title = chrome_end + 1;
    if line.get(title) == Some(&' ') {
        title += 1;
    }
    Some(CalloutLine {
        bracket: i,
        chrome_end,
        name,
        title,
    })
}

fn callout_style(name: &str, colored: bool) -> (Style, Style) {
    if !colored {
        return (
            Style::new().add_modifier(Modifier::BOLD),
            Style::new().fg(muted()).add_modifier(Modifier::ITALIC),
        );
    }
    let fg = match name.to_ascii_lowercase().as_str() {
        "success" | "check" | "done" | "tip" | "hint" => ok(),
        "important" | "example" => accent(),
        "question" | "help" | "faq" | "warning" | "caution" | "attention" => warn(),
        "failure" | "fail" | "missing" | "danger" | "error" | "bug" => err(),
        "quote" | "cite" => muted(),
        _ => code(),
    };
    (
        Style::new().fg(fg).add_modifier(Modifier::BOLD),
        Style::new().fg(fg),
    )
}

fn line_starts_with(line: &[char], prefix: &str) -> bool {
    line.iter()
        .skip_while(|c| c.is_whitespace())
        .copied()
        .take(prefix.chars().count())
        .eq(prefix.chars())
}

/// GFM table row or separator (`| a | b |`, `|---|---|`, `---|---`).
pub fn table_line(line: &[char]) -> bool {
    let start = line.iter().take_while(|c| c.is_whitespace()).count();
    let rest = &line[start..];
    if rest.is_empty() {
        return false;
    }
    let pipes = rest.iter().filter(|&&c| c == '|').count();
    if rest[0] == '|' {
        return pipes >= 2;
    }
    pipes >= 1 && rest.contains(&'-') && rest.iter().all(|&c| matches!(c, '-' | ':' | '|' | ' '))
}

/// Rows that must not soft-wrap: fenced code (ASCII graphs/diagrams) and table lines.
pub fn nowrap_rows(lines: &Lines) -> Vec<bool> {
    let mut out = Vec::with_capacity(lines.len());
    let mut in_fence = false;
    for line in lines.iter_row() {
        let line: &[char] = line;
        if line_starts_with(line, "```") || line_starts_with(line, "~~~") {
            in_fence = !in_fence;
            out.push(true);
            continue;
        }
        if in_fence {
            out.push(true);
            continue;
        }
        out.push(table_line(line));
    }
    out
}

/// Soft-wrap hanging indent per row: list item text column so wrapped lines align under the text.
pub fn hang_rows(lines: &Lines) -> Vec<usize> {
    lines
        .iter_row()
        .map(|line| list_line(line).map(|item| item.text_start).unwrap_or(0))
        .collect()
}

fn style_table_line(line: &[char], s: &mut Sink<'_>, sc: &Scheme) {
    let n = line.len();
    if n == 0 {
        return;
    }
    let sep = line.iter().all(|&c| matches!(c, '-' | ':' | '|' | ' '));
    if sep {
        s.push(0, n - 1, sc.table);
        return;
    }
    let mut i = 0;
    while i < n {
        if line[i] == '|' {
            s.push(i, i, sc.table);
            i += 1;
            continue;
        }
        let start = i;
        while i < n && line[i] != '|' {
            i += 1;
        }
        if i > start {
            inline(line, start, i, s, sc);
        }
    }
}

/// Compute highlights for the whole buffer.
///
/// When `focus_row` is `Some`, Obsidian-style live preview hides markdown chrome on every
/// line except that row (the line under the cursor stays fully editable source).
pub fn highlights(lines: &Lines, sc: &Scheme, focus_row: Option<usize>) -> Vec<Highlight> {
    let mut out = Vec::new();
    let mut in_fence = false;
    let mut callout: Option<Style> = None;
    for (row, line) in lines.iter_row().enumerate() {
        let line: &[char] = line;
        let n = line.len();
        if n == 0 {
            callout = None;
            continue;
        }
        let focused = focus_row.is_none_or(|r| r == row);
        let sc = sc.for_live_line(focused);
        let dim_s = sc.dim;
        let mut s = Sink { row, out: &mut out };
        if line_starts_with(line, "```") || line_starts_with(line, "~~~") {
            s.push(0, n - 1, dim_s);
            in_fence = !in_fence;
            callout = None;
            continue;
        }
        if in_fence {
            s.push(0, n - 1, sc.code);
            continue;
        }
        // Headings: `#`s dim/hidden, text by level. Only explicit `#` headings — never
        // auto-style the first line as a title.
        let hashes = line.iter().take_while(|c| **c == '#').count();
        if (1..=6).contains(&hashes) && line.get(hashes) == Some(&' ') {
            s.push(0, hashes, dim_s);
            inline(line, hashes + 1, line.len(), &mut s, &sc);
            let style = match hashes {
                1 => sc.h1,
                2 => sc.h2,
                _ => sc.h3,
            };
            s.push(hashes + 1, n - 1, style);
            continue;
        }
        // Horizontal rule (not a table separator).
        if n >= 3
            && !table_line(line)
            && (line.iter().all(|&c| c == '-') || line.iter().all(|&c| c == '*'))
        {
            s.push(0, n - 1, dim_s);
            continue;
        }
        // Blockquote. `> [!type] title` is an Obsidian callout; following `>` lines keep its color.
        let indent = line.iter().take_while(|c| **c == ' ').count();
        if line.get(indent) == Some(&'>') {
            if let Some(head) = callout_line(line, indent) {
                let (title_style, body) = callout_style(&head.name, sc.colored);
                callout = Some(body);
                s.push(indent, indent, title_style);
                if head.title < n {
                    s.push(head.bracket, head.chrome_end, dim_s);
                    inline(line, head.title, n, &mut s, &sc);
                    s.push(head.title, n - 1, title_style);
                } else {
                    s.push(head.bracket, n - 1, title_style);
                }
                continue;
            }
            if let Some(body) = callout {
                s.push(indent, indent, body.add_modifier(Modifier::BOLD));
                inline(line, indent + 1, n, &mut s, &sc);
                if indent + 1 < n {
                    s.push(indent + 1, n - 1, body);
                }
                continue;
            }
            s.push(indent, indent, dim_s);
            inline(line, indent + 1, n, &mut s, &sc);
            if indent + 1 < n {
                s.push(indent + 1, n - 1, sc.quote);
            }
            continue;
        }
        callout = None;
        // Tables keep pipes visible; soft-wrap is disabled via `nowrap_rows`.
        if table_line(line) {
            style_table_line(line, &mut s, &sc);
            continue;
        }
        // List item: markers stay visible (`list`); open checkbox `task`; done items muted.
        if let Some(item) = list_line(line) {
            if item.done {
                s.push(0, n - 1, sc.list.add_modifier(Modifier::CROSSED_OUT));
                continue;
            }
            match item.checkbox {
                Some(b) => {
                    s.push(indent, b.saturating_sub(1), sc.list);
                    s.push(b, b + 2, sc.task);
                }
                None => s.push(indent, item.text_start.saturating_sub(1), sc.list),
            }
            inline(line, item.text_start, n, &mut s, &sc);
            continue;
        }
        inline(line, 0, n, &mut s, &sc);
    }
    out
}

/// Refresh editor highlights. `live` enables Obsidian-style chrome concealment away from the cursor.
pub fn refresh(editor: &mut EditorState, mode: config::Highlight, live: bool) {
    let focus = live.then_some(editor.cursor.row);
    editor.highlights = highlights(&editor.lines, &Scheme::for_mode(mode), focus);
    editor.nowrap_rows = nowrap_rows(&editor.lines);
    editor.wrap_hang = hang_rows(&editor.lines);
}

/// Reading-view source. Callouts become GitHub alerts, `==marks==` become bold,
/// `%%comments%%` drop out, and wikilinks show their alias or note name.
pub fn reading(text: &str) -> String {
    let mut out = String::new();
    let mut in_fence = false;
    let mut in_comment = false;
    let mut hide_callout = false;
    for line in text.split_inclusive('\n') {
        let nl = if line.ends_with('\n') { "\n" } else { "" };
        let body = line.strip_suffix('\n').unwrap_or(line);
        if in_comment {
            if let Some(end) = body.find("%%") {
                in_comment = false;
                out.push_str(&take_inline(&body[end + 2..], &mut in_comment));
                out.push_str(nl);
            }
            continue;
        }
        if body.trim_start().starts_with("```") {
            in_fence = !in_fence;
            hide_callout = false;
            out.push_str(line);
            continue;
        }
        if in_fence {
            out.push_str(line);
            continue;
        }
        if let Some((indent, quote)) = quote_rest(body) {
            if let Some((name, closed, title)) = parse_callout(quote) {
                hide_callout = closed;
                out.push_str(indent);
                out.push_str("> [!");
                out.push_str(gfm_kind(name));
                out.push(']');
                out.push_str(nl);
                if !title.is_empty() {
                    let title = take_inline(title, &mut in_comment);
                    out.push_str(indent);
                    out.push_str("> ");
                    out.push_str(&emphasize(title));
                    out.push_str(nl);
                }
                continue;
            }
            if hide_callout {
                continue;
            }
            out.push_str(indent);
            out.push_str("> ");
            out.push_str(&take_inline(quote, &mut in_comment));
            out.push_str(nl);
            continue;
        }
        hide_callout = false;
        out.push_str(&take_inline(body, &mut in_comment));
        out.push_str(nl);
    }
    out
}

fn quote_rest(line: &str) -> Option<(&str, &str)> {
    let trimmed = line.trim_start();
    let rest = trimmed.strip_prefix('>')?;
    let indent_len = line.len() - trimmed.len();
    Some((&line[..indent_len], rest.strip_prefix(' ').unwrap_or(rest)))
}

/// `(type, collapsed, title)`.
fn parse_callout(body: &str) -> Option<(&str, bool, &str)> {
    let body = body.strip_prefix("[!")?;
    let close = body.find(']')?;
    let mut name = &body[..close];
    let mut closed = false;
    if let Some(stripped) = name.strip_suffix('-').filter(|n| !n.is_empty()) {
        name = stripped;
        closed = true;
    } else if let Some(stripped) = name.strip_suffix('+').filter(|n| !n.is_empty()) {
        name = stripped;
    }
    if name.is_empty()
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return None;
    }
    let mut after = &body[close + 1..];
    if let Some(rest) = after.strip_prefix('-') {
        closed = true;
        after = rest;
    } else if let Some(rest) = after.strip_prefix('+') {
        after = rest;
    }
    Some((name, closed, after.trim()))
}

fn gfm_kind(name: &str) -> &'static str {
    match name.to_ascii_lowercase().as_str() {
        "tip" | "hint" | "success" | "check" | "done" => "TIP",
        "important" | "example" => "IMPORTANT",
        "warning" | "attention" | "question" | "help" | "faq" => "WARNING",
        "caution" | "failure" | "fail" | "missing" | "danger" | "error" | "bug" => "CAUTION",
        _ => "NOTE",
    }
}

fn emphasize(text: String) -> String {
    if text.contains(['*', '_', '`']) {
        text
    } else {
        format!("**{text}**")
    }
}

fn take_inline(line: &str, in_comment: &mut bool) -> String {
    match transform_inline(line) {
        Inline::Text(text) => text,
        Inline::OpenComment(text) => {
            *in_comment = true;
            text
        }
    }
}

enum Inline {
    Text(String),
    OpenComment(String),
}

fn transform_inline(line: &str) -> Inline {
    let chars: Vec<char> = line.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '`' {
            let start = i;
            i += 1;
            while i < chars.len() && chars[i] != '`' {
                i += 1;
            }
            if i < chars.len() {
                i += 1;
            }
            out.extend(chars[start..i].iter());
            continue;
        }
        if chars.get(i) == Some(&'%') && chars.get(i + 1) == Some(&'%') {
            match closer(&chars, i + 2, chars.len(), '%') {
                Some(j) => i = j + 2,
                None => return Inline::OpenComment(out),
            }
            continue;
        }
        if chars.get(i) == Some(&'=')
            && chars.get(i + 1) == Some(&'=')
            && let Some(j) = closer(&chars, i + 2, chars.len(), '=')
        {
            let inner: String = chars[i + 2..j].iter().collect();
            if inner.is_empty() {
                out.push('=');
                out.push('=');
                i += 2;
                continue;
            }
            out.push_str(&emphasize(inner));
            i = j + 2;
            continue;
        }
        if chars.get(i) == Some(&'[')
            && chars.get(i + 1) == Some(&'[')
            && let Some(rel) = chars[i + 2..].windows(2).position(|w| w == [']', ']'])
        {
            let inner: String = chars[i + 2..i + 2 + rel].iter().collect();
            if !inner.is_empty() && !inner.contains(['[', ']']) {
                let shown = display_link(&inner);
                if shown.is_empty() {
                    out.extend(chars[i..i + 2 + rel + 2].iter());
                } else {
                    out.push_str(&shown);
                }
                i += rel + 4;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    Inline::Text(out)
}

fn display_link(inner: &str) -> String {
    let trimmed = inner.trim();
    match trimmed.split_once('|') {
        Some((_, alias)) if !alias.trim().is_empty() => alias.trim().to_string(),
        _ => note::link_note(trimmed).to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chars(s: &str) -> Vec<char> {
        s.chars().collect()
    }

    #[test]
    fn list_line_parses_markers_and_checkboxes() {
        let l = list_line(&chars("  - [x] done")).unwrap();
        assert_eq!(l.indent, 2);
        assert_eq!(l.marker, "- ");
        assert_eq!(l.checkbox, Some(4));
        assert!(l.done);
        assert_eq!(l.text_start, 8);

        let l = list_line(&chars("3. third")).unwrap();
        assert_eq!(l.marker, "3. ");
        assert_eq!(l.checkbox, None);
        assert_eq!(l.text_start, 3);

        assert!(list_line(&chars("-x")).is_none());
        assert_eq!(list_line(&chars("- ")).unwrap().text_start, 2);
    }

    #[test]
    fn next_marker_increments_numbers_and_keeps_checkboxes() {
        assert_eq!(next_marker(&list_line(&chars("3. ")).unwrap()), "4. ");
        assert_eq!(
            next_marker(&list_line(&chars("  - [ ] a")).unwrap()),
            "  - [ ] "
        );
    }

    #[test]
    fn tag_at_finds_tags_under_the_cursor() {
        let l = chars("see #work/x and #123");
        assert_eq!(tag_at(&l, 5).as_deref(), Some("work/x"));
        assert_eq!(tag_at(&l, 16), None);
        assert_eq!(tag_at(&l, 1), None);
        assert_eq!(tag_at(&chars("a#b"), 2), None);
    }

    #[test]
    fn highlights_mark_headings_tags_and_done_tasks() {
        let lines = Lines::from("# Title #tag\n- [x] done\n");
        let hl = highlights(&lines, &Scheme::mono(), None);
        let at = |row, start, end| {
            hl.iter()
                .find(|h| h.start == Index2::new(row, start) && h.end == Index2::new(row, end))
                .unwrap_or_else(|| panic!("no range {row}:{start}..={end}"))
        };
        assert_eq!(at(0, 8, 11).style.fg, Some(muted()));
        assert!(at(0, 2, 11).style.add_modifier.contains(Modifier::BOLD));
        assert!(
            at(1, 0, 9)
                .style
                .add_modifier
                .contains(Modifier::CROSSED_OUT)
        );
    }

    #[test]
    fn link_at_finds_wikilinks() {
        let l = chars("go [[Weekly plan]] now");
        assert_eq!(link_at(&l, 3).as_deref(), Some("Weekly plan"));
        assert_eq!(link_at(&l, 17).as_deref(), Some("Weekly plan"));
        assert_eq!(link_at(&l, 18), None);
        assert_eq!(link_at(&chars("[[]]"), 1), None);
        assert_eq!(link_at(&chars("[[ a ]]"), 2).as_deref(), Some("a"));
        assert_eq!(link_at(&chars("[[a[b]]"), 2), None);
        assert_eq!(
            link_at(&chars("[[Plan#today|later]]"), 4).as_deref(),
            Some("Plan")
        );
    }

    #[test]
    fn highlights_underline_wikilinks() {
        let lines = Lines::from("see [[B]]\n");
        let hl = highlights(&lines, &Scheme::mono(), None);
        let at = |start, end| {
            hl.iter()
                .find(|h| h.start == Index2::new(0, start) && h.end == Index2::new(0, end))
                .unwrap_or_else(|| panic!("no range {start}..={end}"))
        };
        assert_eq!(at(4, 5).style.fg, Some(muted()));
        assert!(at(6, 6).style.add_modifier.contains(Modifier::UNDERLINED));
        assert_eq!(at(7, 8).style.fg, Some(muted()));
    }

    #[test]
    fn color_scheme_uses_theme_tokens() {
        let lines = Lines::from("# T `c` #x [[L]]\n- [ ] t\n");
        let hl = highlights(&lines, &Scheme::color(), None);
        let at = |row, start, end| {
            hl.iter()
                .find(|h| h.start == Index2::new(row, start) && h.end == Index2::new(row, end))
                .unwrap_or_else(|| panic!("no range {row}:{start}..={end}"))
        };
        let title = at(0, 2, 15).style;
        assert_eq!(title.fg, Some(accent()));
        assert!(title.add_modifier.contains(Modifier::BOLD));
        assert_eq!(at(0, 5, 5).style.fg, Some(code()));
        assert_eq!(at(0, 8, 9).style.fg, Some(tag()));
        let link = at(0, 13, 13).style;
        assert_eq!(link.fg, Some(accent()));
        assert!(link.add_modifier.contains(Modifier::UNDERLINED));
        assert_eq!(at(1, 0, 1).style.fg, Some(accent2()));
        assert_eq!(at(1, 2, 4).style.fg, Some(accent()));
    }

    #[test]
    fn first_line_is_not_auto_styled_as_heading() {
        let lines = Lines::from("plain title\nbody\n");
        let hl = highlights(&lines, &Scheme::color(), None);
        assert!(!hl.iter().any(|h| {
            h.start == Index2::new(0, 0)
                && h.end == Index2::new(0, 10)
                && h.style.fg == Some(accent())
                && h.style.add_modifier.contains(Modifier::BOLD)
        }));
    }

    #[test]
    fn live_preview_keeps_list_markers_visible() {
        let lines = Lines::from("# Title\n- one\n2. two\n");
        let hl = highlights(&lines, &Scheme::color(), Some(0));
        let dash = hl
            .iter()
            .find(|h| h.start == Index2::new(1, 0) && h.end == Index2::new(1, 1))
            .expect("list dash");
        assert_eq!(dash.style.fg, Some(accent2()));
        assert_ne!(dash.style.fg, Some(background()));
        let num = hl
            .iter()
            .find(|h| h.start == Index2::new(2, 0) && h.end == Index2::new(2, 2))
            .expect("ordered marker");
        assert_eq!(num.style.fg, Some(accent2()));
    }

    #[test]
    fn nowrap_marks_tables_and_fenced_graphs() {
        let lines =
            Lines::from("intro\n| a | b |\n| --- | --- |\n| 1 | 2 |\n```\nA-->B\n```\n- list\n");
        assert_eq!(
            nowrap_rows(&lines),
            vec![false, true, true, true, true, true, true, false, false]
        );
        assert!(table_line(&chars("| a | b |")));
        assert!(table_line(&chars("---|---")));
        assert!(!table_line(&chars("- list")));
    }

    #[test]
    fn hang_rows_uses_list_text_column() {
        let lines = Lines::from("plain\n- item\n  - nest\n1. one\n");
        assert_eq!(hang_rows(&lines), vec![0, 2, 4, 3, 0]);
    }

    #[test]
    fn fenced_code_body_is_code_style() {
        let lines = Lines::from("```\nx\n```\n");
        let hl = highlights(&lines, &Scheme::color(), None);
        let body = hl
            .iter()
            .find(|h| h.start == Index2::new(1, 0))
            .expect("fenced body range");
        assert_eq!(body.style, Scheme::color().code);
    }

    #[test]
    fn highlights_mark_obsidian_inline_syntax() {
        let lines = Lines::from("==hot== ~~old~~ %%no%% [[Plan|today]]\n");
        let hl = highlights(&lines, &Scheme::color(), None);
        let at = |start, end| {
            hl.iter()
                .find(|h| h.start == Index2::new(0, start) && h.end == Index2::new(0, end))
                .unwrap_or_else(|| panic!("no range {start}..={end}"))
        };
        assert_eq!(at(2, 4).style.bg, Some(warn()));
        assert!(
            at(10, 12)
                .style
                .add_modifier
                .contains(Modifier::CROSSED_OUT)
        );
        assert!(at(18, 19).style.add_modifier.contains(Modifier::ITALIC));
        assert_eq!(at(30, 34).style.fg, Some(accent()));
        assert_eq!(at(25, 29).style.fg, Some(muted()));
    }

    #[test]
    fn highlights_color_callouts_and_their_body() {
        let lines = Lines::from("> [!warning] Careful\n> mind the edge\nplain\n");
        let hl = highlights(&lines, &Scheme::color(), None);
        let row = |row, start| {
            hl.iter()
                .find(|h| h.start == Index2::new(row, start))
                .unwrap_or_else(|| panic!("no range on {row}:{start}"))
        };
        assert_eq!(row(0, 2).style.fg, Some(muted()));
        assert_eq!(row(0, 13).style.fg, Some(warn()));
        assert!(row(0, 13).style.add_modifier.contains(Modifier::BOLD));
        assert_eq!(row(1, 1).style.fg, Some(warn()));
        assert!(hl.iter().all(|h| h.start.row != 2));
    }

    #[test]
    fn live_preview_conceals_chrome_away_from_cursor() {
        let lines = Lines::from("# Title\n**bold**\n");
        let sc = Scheme::color();
        let hl = highlights(&lines, &sc, Some(1));
        let hash = hl
            .iter()
            .find(|h| h.start == Index2::new(0, 0) && h.end == Index2::new(0, 1))
            .expect("heading hashes");
        assert_eq!(hash.style.fg, Some(background()));
        let stars = hl
            .iter()
            .find(|h| h.start == Index2::new(1, 0) && h.end == Index2::new(1, 1))
            .expect("bold markers on focused line");
        assert_ne!(stars.style.fg, Some(background()));
        assert_eq!(stars.style.fg, Some(muted()));
    }

    #[test]
    fn reading_hides_comments_and_renders_callouts() {
        let src = "see [[Plan|today]] ==now== %%hide%%\n> [!warning]- Later\n> secret\n> [!tip] Go\n> do it\n";
        assert_eq!(
            reading(src),
            "see today **now** \n> [!WARNING]\n> **Later**\n> [!TIP]\n> **Go**\n> do it\n"
        );
    }
}
