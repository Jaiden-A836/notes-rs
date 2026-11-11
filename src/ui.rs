use chrono::{DateTime, Datelike, Local};
use edtui::{EditorMode, EditorTheme, EditorView};
use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Layout as RLayout, Position, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph, Widget};

use crate::app::{
    App, BatchOp, Browser, ConfirmAction, DirRow, Layout, Menu, Overlay, Pane, PromptKind,
    SortMode, StatusKind, TreeRow,
};
use crate::config::{self, Dates, EditorKeys, TabNumbers};
use crate::index::Filter;
use crate::note::Note;

/// "Industrial Forge" palette, set once at startup from `config.toml` `[theme]`.
/// Semantic roles (background/surface/border/text/accent) so the look can be adjusted
/// from one place instead of hardcoded colors scattered through the UI modules.
pub mod theme {
    //! Shared Industrial Forge theme (see `forge-tui`).
    pub use forge_tui::theme::*;
}
use theme::*;

mod editor;
mod navigator;
mod overlays;
mod settings;
mod status;
mod tabs;
mod widgets;
pub(crate) use widgets::{
    PairButtons, centered, draw_pair_buttons, draw_prompt_buttons, overlay_block, render_field,
    render_field_wrap, truncate, wrap_text,
};

use editor::{draw_editor, draw_popup};
use navigator::{centered_text, draw_navigator};
use overlays::{
    draw_backlinks, draw_browser, draw_confirm, draw_menu, draw_new_notes, draw_picker, draw_prompt,
};
use settings::draw_settings_page;
use status::draw_status;
use tabs::draw_tabs;

const WIDE_MIN: u16 = 80;

const TREE_INDENT: u16 = 4;

/// Rects rendered by the last `draw`, used for mouse hit-testing.
#[derive(Debug, Default, Clone)]
pub struct Hits {
    /// `(tab index, rect)` for every tab visible in the bar.
    pub tabs: Vec<(usize, Rect)>,
    pub tab_close: Rect,
    pub tab_new: Rect,
    /// Overflow chevrons: `(tab index to activate, hit rect)`.
    pub tab_overflow_left: Option<(usize, Rect)>,
    pub tab_overflow_right: Option<(usize, Rect)>,
    /// Full tab strip (for hover wheel scrolling).
    pub tabs_bar: Rect,
    /// Wide layout: the separator line and the blank column left of it.
    pub separator: Rect,
    pub tree: Rect,
    pub tree_rows: Vec<Rect>,
    pub search: Rect,
    pub list: Rect,
    pub list_rows: Vec<Rect>,
    /// Selection-bar actions, present only while notes are selected.
    pub batch_ops: Vec<(BatchOp, Rect)>,
    pub editor: Rect,
    /// Live rendered markdown pane (empty when live preview is off).
    pub preview: Rect,
    pub popup_rows: Vec<Rect>,
    pub sidebar_toggle: Rect,
    pub settings_sections: Vec<Rect>,
    /// `(absolute row index, rect)`: rows scroll, so the index is stored explicitly.
    pub settings_rows: Vec<(usize, Rect)>,
    /// Settings page: `‹ back` header button and `esc back` in the footer.
    pub back: Rect,
    pub settings_back: Rect,
    /// `(row, control index, rect)` for option buttons, stepper arrows and `×`.
    pub settings_controls: Vec<(usize, usize, Rect)>,
    pub status_keys: Rect,
    pub status_help: Rect,
    pub status_quit: Rect,
    pub status_sort: Rect,
    pub status_filter: Rect,
    /// `↩ N` backlinks count of the active note.
    pub status_backlinks: Rect,
    pub settings_link: Rect,
    /// Narrow layout: fold header above the tree.
    pub tree_header: Rect,
    pub overlay: Rect,
    /// `(absolute row index, rect)`: overlay lists scroll, so the index is stored explicitly.
    pub overlay_rows: Vec<(usize, Rect)>,
    /// Folder browser breadcrumb segments.
    pub crumbs: Vec<Rect>,
}

impl Hits {
    /// Absolute index of the overlay row under `pos`.
    pub fn overlay_row(&self, pos: ratatui::layout::Position) -> Option<usize> {
        self.overlay_rows
            .iter()
            .find(|(_, r)| r.contains(pos))
            .map(|(i, _)| *i)
    }
}

/// Screen column of the fold glyph for a tree row at `depth` inside the tree rect.
pub fn tree_glyph_x(tree: Rect, depth: usize) -> u16 {
    tree.x + 1 + depth as u16 * TREE_INDENT
}

pub fn draw(f: &mut Frame, app: &mut App) -> Hits {
    let area = f.area();
    f.render_widget(
        Block::new().style(Style::new().bg(background()).fg(text_primary())),
        area,
    );
    let layout = if area.width >= WIDE_MIN {
        Layout::Wide
    } else {
        Layout::Narrow
    };
    app.layout = layout;
    let [top, status] = RLayout::vertical([Constraint::Min(1), Constraint::Length(1)]).areas(area);
    let mut hits = Hits::default();

    // Sidebar toggle (or "back" on the settings page) at the bottom-left of the status bar.
    let toggle = Rect::new(status.x, status.y, 4.min(status.width), 1);
    hits.sidebar_toggle = toggle;

    if app.settings.is_some() {
        draw_settings_page(f, app, top, status, &mut hits);
        draw_overlays(f, app, area, &mut hits);
        return hits;
    }

    let nav_focused = matches!(app.focus, Pane::Tree | Pane::List);
    let show_nav = app.sidebar && (layout == Layout::Wide || nav_focused);
    let show_editor = layout == Layout::Wide || !show_nav;

    let mut editor_col = top;
    if show_nav {
        let nav_w = if show_editor {
            app.cfg.appearance.sidebar_width.min(top.width)
        } else {
            top.width
        };
        let nav = if show_editor {
            // One blank column before the separator so text never touches it.
            Rect::new(top.x, top.y + 1, nav_w - 1, top.height - 1)
        } else {
            top
        };
        draw_navigator(f, app, nav, &mut hits);
        if show_editor {
            let sep_x = top.x + nav_w;
            hits.separator = Rect::new(sep_x - 1, top.y, 2, top.height);
            draw_vline(f, sep_x, top.y, top.height, app.sidebar_drag.is_some());
            editor_col = Rect::new(sep_x + 1, top.y, top.width - nav_w - 1, top.height);
        }
    }
    if show_editor {
        let [tabbar, ed] =
            RLayout::vertical([Constraint::Length(1), Constraint::Min(1)]).areas(editor_col);
        draw_tabs(f, app, tabbar, &mut hits);
        draw_editor(f, app, ed, &mut hits);
    }
    draw_status(f, app, status, &mut hits);
    if app.overlay == Overlay::None && app.focus == Pane::Editor {
        draw_popup(f, app, area, &mut hits);
    }

    draw_overlays(f, app, area, &mut hits);
    draw_drag_ghost(f, app, area);
    hits
}

fn ghost_rect(area: Rect, pos: Position, w: u16) -> Rect {
    let mut x = pos.x.saturating_add(1);
    let right = area.x.saturating_add(area.width);
    if x < area.x {
        x = area.x;
    }
    if x.saturating_add(w) > right {
        x = right.saturating_sub(w);
    }
    let mut y = pos.y.max(area.y);
    let bottom = area.y.saturating_add(area.height);
    if y >= bottom {
        y = bottom.saturating_sub(1);
    }
    Rect::new(x, y, w, 1)
}

fn draw_drag_ghost(f: &mut Frame, app: &App, area: Rect) {
    let Some(drag) = app.drag.as_ref().filter(|d| d.active) else {
        return;
    };
    let text = drag.ghost_text();
    let width = (text.chars().count() as u16).min(area.width);
    if width == 0 {
        return;
    }
    let rect = ghost_rect(area, drag.pos, width);
    if rect.width == 0 {
        return;
    }
    f.render_widget(Clear, rect);
    let style = if app.drop_ok() {
        Style::new()
            .bg(surface_raised())
            .fg(accent())
            .add_modifier(Modifier::BOLD)
    } else {
        Style::new().bg(surface_raised()).fg(err())
    };
    f.render_widget(Block::new().style(style), rect);
    f.render_widget(Paragraph::new(Line::from(Span::styled(text, style))), rect);
}

fn draw_vline(f: &mut Frame, x: u16, y: u16, height: u16, active: bool) {
    let style = Style::new().fg(if active { accent() } else { border() });
    for row in y..y + height {
        f.render_widget(Span::styled("│", style), Rect::new(x, row, 1, 1));
    }
}

fn draw_overlays(f: &mut Frame, app: &mut App, area: Rect, hits: &mut Hits) {
    match app.overlay.clone() {
        Overlay::None => {}
        Overlay::Confirm(a) => draw_confirm(f, app, area, &a, hits),
        Overlay::Prompt(k) => draw_prompt(f, app, area, &k, hits),
        Overlay::Picker(p) => draw_picker(f, app, area, &p, hits),
        Overlay::Backlinks(p) => draw_backlinks(f, app, area, &p, hits),
        Overlay::Menu(m) => draw_menu(f, area, &m, hits),
        Overlay::Browse => draw_browser(f, app, area, hits),
        Overlay::NewNotes(batch) => draw_new_notes(f, app, area, &batch, hits),
    }
}
