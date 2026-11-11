//! Editor pane, markdown preview and the tag popup.

use super::*;

use crate::app::markdown;

pub(super) fn draw_editor(f: &mut Frame, app: &mut App, area: Rect, hits: &mut Hits) {
    let focused = app.focus == Pane::Editor;
    let in_trash = app.tab_in_trash(app.active);
    if area.width < 4 || area.height < 2 {
        return;
    }
    // One blank row under the tab bar, padding on each side, then the text column
    // limited to `editor.width` and placed per `editor.align`.
    let m: u16 = if app.layout == Layout::Narrow { 1 } else { 2 };
    let full = Rect::new(area.x + m, area.y + 1, area.width - 2 * m, area.height - 1);
    let max = app.cfg.editor.width;
    let w = if max == 0 {
        full.width
    } else {
        full.width.min(max)
    };
    let x = match app.cfg.editor.align {
        config::Align::Left => full.x,
        config::Align::Center => full.x + (full.width - w) / 2,
    };
    let inner = Rect::new(x, full.y, w, full.height);

    if in_trash {
        hits.editor = Rect::default();
        hits.preview = inner;
        let Some(text) = app.current_note().map(|n| n.text.clone()) else {
            centered_text(f, inner, vec!["no open notes · ctrl+t to create".into()]);
            return;
        };
        let highlight = app.cfg.editor.highlight;
        draw_reading(f, app, inner, &text, highlight);
        return;
    }

    hits.preview = Rect::default();
    if app.current_note().is_none() {
        hits.editor = inner;
        centered_text(f, inner, vec!["no open notes · ctrl+t to create".into()]);
        return;
    }

    let wrap = app.cfg.editor.wrap;
    let native = app.cfg.editor.cursor != config::CursorShape::Drawn;
    let show_numbers = app.cfg.editor.line_numbers;
    let tab = app.active_tab_mut().expect("checked above");
    // Park the gutter in the left inset so numbers sit left of the prose column
    // instead of stealing width from it (matches edtui: digits + one gap cell).
    let gutter = if show_numbers {
        (tab.editor.lines.len().max(1).to_string().len() + 1) as u16
    } else {
        0
    };
    let start_x = inner.x.saturating_sub(gutter).max(area.x);
    let editor_area = Rect::new(
        start_x,
        inner.y,
        (inner.x + inner.width).saturating_sub(start_x),
        inner.height,
    );
    // Hit-testing matches edtui's text column (after the gutter).
    hits.editor = Rect::new(
        start_x + gutter,
        editor_area.y,
        editor_area.width.saturating_sub(gutter),
        editor_area.height,
    );
    let cursor = if focused && !native {
        emphasis_style()
    } else {
        Style::reset()
    };
    let mut view = EditorView::new(&mut tab.editor).wrap(wrap).theme(
        EditorTheme::default()
            .base(Style::new().fg(text_primary()))
            .cursor_style(cursor)
            .selection_style(
                Style::new()
                    .bg(surface_raised())
                    .add_modifier(highlight_mod()),
            )
            .line_numbers_style(Style::new().fg(muted()))
            .hide_status_line(),
    );
    if show_numbers {
        view = view.line_numbers(edtui::LineNumbers::Absolute);
    }
    view.render(editor_area, f.buffer_mut());
    if focused
        && native
        && let Some(pos) = tab.editor.cursor_screen_position()
    {
        f.set_cursor_position(pos);
    }
}

fn draw_reading(
    f: &mut Frame,
    app: &mut App,
    area: Rect,
    text: &str,
    highlight: config::Highlight,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let source = markdown::reading(text);
    // Fit tables to the pane; keep row dividers so grids stay aligned. Soft-wrapping
    // the resulting Text would reflow box-drawing rows, so wrap is left off — prose
    // that exceeds the width scrolls horizontally with the viewport instead of breaking
    // table layout (diagrams in fences are similarly preserved by the source).
    let md: Text = tui_markdown::from_str_with_options(
        &source,
        &tui_markdown::Options::new(MdStyle(highlight))
            .table_width(area.width)
            .table_row_dividers(true),
    );
    let paragraph = Paragraph::new(md);
    let rendered = paragraph.line_count(area.width);
    let tab = app.active_tab_mut().expect("preview tab");
    tab.preview_max = rendered.saturating_sub(area.height as usize) as u16;
    tab.preview_scroll = tab.preview_scroll.min(tab.preview_max);
    f.render_widget(paragraph.scroll((tab.preview_scroll, 0)), area);
}

pub(super) fn draw_popup(f: &mut Frame, app: &App, area: Rect, hits: &mut Hits) {
    let Some(popup) = &app.popup else { return };
    let Some(pos) = app
        .active_tab()
        .and_then(|t| t.editor.cursor_screen_position())
    else {
        return;
    };
    let longest = popup
        .candidates
        .iter()
        .map(|c| c.chars().count())
        .max()
        .unwrap_or(0);
    let w = (longest as u16 + 3).min(area.width);
    let h = popup.candidates.len() as u16 + 2;
    let x = pos.x.min(area.right().saturating_sub(w));
    let y = if pos.y + 1 + h <= area.bottom() {
        pos.y + 1
    } else {
        pos.y.saturating_sub(h)
    };
    let rect = Rect::new(x, y, w, h.min(area.height));
    f.render_widget(Clear, rect);
    let block = Block::new()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(border()))
        .style(Style::new().bg(surface()));
    let inner = block.inner(rect);
    f.render_widget(block, rect);
    let lines: Vec<Line> = popup
        .candidates
        .iter()
        .enumerate()
        .map(|(i, c)| {
            if i == popup.sel {
                Line::from(vec![
                    Span::styled("▎", Style::new().fg(accent())),
                    Span::styled(c.clone(), Style::new().fg(text_primary())),
                ])
            } else {
                Line::from(Span::styled(format!(" {c}"), Style::new().fg(muted())))
            }
        })
        .collect();
    hits.popup_rows = (0..popup.candidates.len() as u16)
        .map(|i| Rect::new(inner.x, inner.y + i, inner.width, 1))
        .collect();
    f.render_widget(Paragraph::new(lines), inner);
}

/// Markdown preview styles: the same colours as the editor's `markdown::Scheme` for the
/// given highlight mode.
#[derive(Clone, Copy, Debug)]
struct MdStyle(config::Highlight);

impl tui_markdown::StyleSheet for MdStyle {
    fn heading(&self, level: u8) -> Style {
        match (self.0, level) {
            (config::Highlight::Mono, _) => Style::new().add_modifier(Modifier::BOLD),
            (_, 1) => Style::new().fg(accent()).add_modifier(Modifier::BOLD),
            (_, 2) => Style::new().fg(warn()).add_modifier(Modifier::BOLD),
            _ => Style::new().fg(accent2()).add_modifier(Modifier::BOLD),
        }
    }
    fn heading_marker(&self, _level: u8) -> &str {
        ""
    }
    fn code_block_fence(&self) -> &str {
        ""
    }
    fn code(&self) -> Style {
        match self.0 {
            config::Highlight::Color => Style::new().fg(code()).bg(surface_raised()),
            config::Highlight::Mono => Style::new().fg(muted()),
        }
    }
    fn link(&self) -> Style {
        let s = Style::new().add_modifier(Modifier::UNDERLINED);
        match self.0 {
            config::Highlight::Color => s.fg(accent()),
            config::Highlight::Mono => s,
        }
    }
    fn blockquote(&self) -> Style {
        let s = Style::new().add_modifier(Modifier::ITALIC);
        match self.0 {
            config::Highlight::Color => s.fg(muted()),
            config::Highlight::Mono => s,
        }
    }
    fn metadata_block(&self) -> Style {
        Style::new().fg(muted())
    }
    fn math_inline(&self) -> Style {
        Style::new().fg(accent2()).add_modifier(Modifier::ITALIC)
    }
    fn math_display(&self) -> Style {
        Style::new().fg(accent2())
    }
    fn table_header(&self) -> Style {
        match self.0 {
            config::Highlight::Color => Style::new().fg(accent()).add_modifier(Modifier::BOLD),
            config::Highlight::Mono => Style::new().add_modifier(Modifier::BOLD),
        }
    }
    fn table_cell(&self) -> Style {
        Style::new().fg(text_primary())
    }
    fn table_border(&self) -> Style {
        Style::new().fg(border())
    }
    fn list_marker(&self) -> Style {
        match self.0 {
            config::Highlight::Color => Style::new().fg(accent2()),
            config::Highlight::Mono => Style::new().fg(muted()),
        }
    }
    fn alert(&self, kind: tui_markdown::AlertKind) -> Style {
        use tui_markdown::AlertKind;
        match (self.0, kind) {
            (config::Highlight::Mono, _) => Style::new().add_modifier(Modifier::BOLD),
            (_, AlertKind::Note) => Style::new().fg(code()),
            (_, AlertKind::Tip) => Style::new().fg(ok()),
            (_, AlertKind::Important) => Style::new().fg(accent()),
            (_, AlertKind::Warning) => Style::new().fg(warn()),
            (_, AlertKind::Caution) => Style::new().fg(err()),
        }
    }

    fn alert_icon(&self, kind: tui_markdown::AlertKind) -> &str {
        use tui_markdown::AlertKind;
        match kind {
            AlertKind::Note => "●",
            AlertKind::Tip => "+",
            AlertKind::Important => "!",
            AlertKind::Warning => "!",
            AlertKind::Caution => "x",
        }
    }
}
