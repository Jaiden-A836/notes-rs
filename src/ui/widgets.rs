//! Shared overlay/text widgets used by the UI panes.

use edtui::{EditorState, EditorTheme, EditorView};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::Span;
use ratatui::widgets::Widget;

use super::Hits;
use super::theme::*;

pub(crate) use forge_tui::widgets::{centered, overlay_block, truncate, wrap_text};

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
