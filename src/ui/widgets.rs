//! Shared overlay/text widgets used by the UI panes.

use edtui::{EditorState, EditorTheme, EditorView};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Widget};

use super::Hits;
use super::theme::*;

pub(crate) fn truncate(s: &str, width: usize) -> String {
    let n = s.chars().count();
    if n <= width {
        return s.to_string();
    }
    let mut out: String = s.chars().take(width.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// Soft-wrap `s` to `width` columns on word boundaries.
pub(crate) fn wrap_text(s: &str, width: usize) -> Vec<String> {
    if width == 0 {
        return vec![String::new()];
    }
    let mut lines = Vec::new();
    for para in s.split('\n') {
        if para.is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut cur = String::new();
        for word in para.split_whitespace() {
            if cur.is_empty() {
                if word.chars().count() <= width {
                    cur = word.to_string();
                } else {
                    let mut chunk = String::new();
                    for ch in word.chars() {
                        if chunk.chars().count() >= width {
                            lines.push(std::mem::take(&mut chunk));
                        }
                        chunk.push(ch);
                    }
                    cur = chunk;
                }
            } else if cur.chars().count() + 1 + word.chars().count() <= width {
                cur.push(' ');
                cur.push_str(word);
            } else {
                lines.push(std::mem::take(&mut cur));
                if word.chars().count() <= width {
                    cur = word.to_string();
                } else {
                    let mut chunk = String::new();
                    for ch in word.chars() {
                        if chunk.chars().count() >= width {
                            lines.push(std::mem::take(&mut chunk));
                        }
                        chunk.push(ch);
                    }
                    cur = chunk;
                }
            }
        }
        if !cur.is_empty() {
            lines.push(cur);
        }
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

pub(crate) fn overlay_block(title: String, bottom: String) -> Block<'static> {
    Block::new()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(accent()))
        .style(Style::new().bg(surface()))
        .title(Line::from(Span::styled(title, Style::new().fg(muted()))))
        .title_bottom(Line::from(Span::styled(bottom, Style::new().fg(muted()))).centered())
}

pub(crate) fn centered(area: Rect, w: u16, h: u16) -> Rect {
    let w = w.min(area.width);
    let h = h.min(area.height);
    Rect::new(
        area.x + (area.width - w) / 2,
        area.y + (area.height - h) / 2,
        w,
        h,
    )
}

pub(crate) fn field_theme() -> EditorTheme<'static> {
    EditorTheme::default()
        .base(Style::reset())
        .cursor_style(Style::new().fg(background()).bg(accent()))
        .selection_style(Style::new().bg(surface_raised()))
        .hide_status_line()
}

pub(crate) fn render_field(f: &mut Frame, state: &mut EditorState, area: Rect) {
    render_field_wrap(f, state, area, false);
}

pub(crate) fn render_field_wrap(f: &mut Frame, state: &mut EditorState, area: Rect, wrap: bool) {
    EditorView::new(state)
        .wrap(wrap)
        .theme(field_theme())
        .render(area, f.buffer_mut());
}

/// Accept/cancel button styles for overlay footers (row 0 = accept, row 1 = cancel).
pub(crate) struct PairButtons<'a> {
    pub accept: &'a str,
    pub cancel: &'a str,
    pub accept_bg: ratatui::style::Color,
    pub clear_rows: bool,
}

/// Draw a two-button footer and register hit rows `(0, accept)` / `(1, cancel)`.
pub(crate) fn draw_pair_buttons(
    f: &mut Frame,
    inner: Rect,
    hits: &mut Hits,
    buttons: PairButtons<'_>,
) {
    if buttons.clear_rows {
        hits.overlay_rows.clear();
    }
    if inner.height == 0 || inner.width < 8 {
        return;
    }
    let by = inner.y + inner.height.saturating_sub(1);
    let ok_rect = Rect::new(inner.x + 1, by, buttons.accept.len() as u16, 1);
    let cancel_rect = Rect::new(ok_rect.right() + 2, by, buttons.cancel.len() as u16, 1);
    f.render_widget(
        Span::styled(
            buttons.accept,
            Style::new()
                .bg(buttons.accept_bg)
                .fg(background())
                .add_modifier(Modifier::BOLD),
        ),
        ok_rect,
    );
    f.render_widget(
        Span::styled(buttons.cancel, Style::new().bg(surface_raised())),
        cancel_rect,
    );
    hits.overlay_rows.push((0, ok_rect));
    hits.overlay_rows.push((1, cancel_rect));
}

/// Clickable ` ok ` / ` cancel ` row used by prompt overlays.
pub(crate) fn draw_prompt_buttons(f: &mut Frame, inner: Rect, hits: &mut Hits, ok_label: &str) {
    let ok = format!(" {ok_label} ");
    draw_pair_buttons(
        f,
        inner,
        hits,
        PairButtons {
            accept: &ok,
            cancel: " cancel ",
            accept_bg: accent(),
            clear_rows: true,
        },
    );
}
