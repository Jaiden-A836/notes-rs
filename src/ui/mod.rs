use chrono::{DateTime, Datelike, Local};
use edtui::{EditorMode, EditorState, EditorTheme, EditorView};
use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Layout as RLayout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph, Widget, Wrap};

use crate::app::{
    App, Browser, ConfirmAction, DirRow, Layout, Menu, Overlay, Pane, PromptKind, SortMode,
    StatusKind, TreeRow,
};
use crate::config::{self, Dates, EditorKeys, TabNumbers};
use crate::index::Filter;
use crate::note::Note;

/// "Industrial Forge" palette, set once at startup from `config.toml` `[theme]`.
/// Semantic roles (background/surface/border/text/accent) so the look can be adjusted
/// from one place instead of hardcoded colors scattered through the UI modules.
pub mod theme {
    use std::sync::OnceLock;

    use ratatui::style::Color;

    #[derive(Debug, Clone, Copy)]
    pub struct Palette {
        /// Base app background (graphite).
        pub background: Color,
        /// Sidebar / list / dialog background (deep surface).
        pub surface: Color,
        /// Selected rows and raised chrome (dark slate).
        pub surface_raised: Color,
        /// Borders and separators (soft border).
        pub border: Color,
        /// Main foreground text (warm light).
        pub text_primary: Color,
        /// Secondary / muted text (steel blue-gray).
        pub muted: Color,
        /// Primary accent (burnt orange) — focus, selection, headings.
        pub accent: Color,
        /// Secondary accent (rust red) — used sparingly.
        pub accent2: Color,
        pub ok: Color,
        pub warn: Color,
        pub err: Color,
        /// Inline code / markdown code spans.
        pub code: Color,
        /// `#tag` highlighting.
        pub tag: Color,
    }

    impl Default for Palette {
        fn default() -> Self {
            Palette {
                background: Color::Rgb(0x17, 0x1B, 0x21),
                surface: Color::Rgb(0x22, 0x27, 0x2F),
                surface_raised: Color::Rgb(0x34, 0x3B, 0x46),
                border: Color::Rgb(0x48, 0x51, 0x5D),
                text_primary: Color::Rgb(0xE5, 0xE8, 0xEE),
                muted: Color::Rgb(0x8F, 0x9C, 0xAC),
                accent: Color::Rgb(0xD9, 0x78, 0x39),
                accent2: Color::Rgb(0xA9, 0x4E, 0x3B),
                ok: Color::Rgb(0x79, 0xB8, 0x9B),
                warn: Color::Rgb(0xD5, 0xA1, 0x5F),
                err: Color::Rgb(0xD1, 0x7B, 0x70),
                code: Color::Rgb(0xA5, 0xAD, 0xB9),
                tag: Color::Rgb(0xA9, 0x4E, 0x3B),
            }
        }
    }

    static PALETTE: OnceLock<Palette> = OnceLock::new();

    pub fn init(p: Palette) {
        let _ = PALETTE.set(p);
    }

    fn get() -> &'static Palette {
        PALETTE.get_or_init(Palette::default)
    }

    pub fn background() -> Color {
        get().background
    }
    pub fn surface() -> Color {
        get().surface
    }
    pub fn surface_raised() -> Color {
        get().surface_raised
    }
    pub fn border() -> Color {
        get().border
    }
    pub fn text_primary() -> Color {
        get().text_primary
    }
    pub fn muted() -> Color {
        get().muted
    }
    pub fn accent() -> Color {
        get().accent
    }
    pub fn accent2() -> Color {
        get().accent2
    }
    pub fn warn() -> Color {
        get().warn
    }
    pub fn err() -> Color {
        get().err
    }
    pub fn ok() -> Color {
        get().ok
    }
    pub fn code() -> Color {
        get().code
    }
    pub fn tag() -> Color {
        get().tag
    }
}
use theme::*;

mod editor;
mod navigator;
mod overlays;
mod settings;
mod status;
mod tabs;

use editor::{draw_editor, draw_popup};
use navigator::{centered_text, draw_navigator};
use overlays::{draw_backlinks, draw_browser, draw_confirm, draw_menu, draw_picker, draw_prompt};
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
    /// Wide layout: the separator line and the blank column left of it.
    pub separator: Rect,
    pub tree: Rect,
    pub tree_rows: Vec<Rect>,
    pub search: Rect,
    pub list: Rect,
    pub list_rows: Vec<Rect>,
    pub editor: Rect,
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

fn truncate(s: &str, width: usize) -> String {
    let n = s.chars().count();
    if n <= width {
        return s.to_string();
    }
    let mut out: String = s.chars().take(width.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn overlay_block(title: String, bottom: String) -> Block<'static> {
    Block::new()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(accent()))
        .style(Style::new().bg(surface()))
        .title(Line::from(Span::styled(title, Style::new().fg(muted()))))
        .title_bottom(Line::from(Span::styled(bottom, Style::new().fg(muted()))).centered())
}

fn centered(area: Rect, w: u16, h: u16) -> Rect {
    let w = w.min(area.width);
    let h = h.min(area.height);
    Rect::new(
        area.x + (area.width - w) / 2,
        area.y + (area.height - h) / 2,
        w,
        h,
    )
}

fn field_theme() -> EditorTheme<'static> {
    EditorTheme::default()
        .base(Style::reset())
        .cursor_style(Style::new().fg(background()).bg(accent()))
        .selection_style(Style::new().bg(surface_raised()))
        .hide_status_line()
}

fn render_field(f: &mut Frame, state: &mut EditorState, area: Rect) {
    EditorView::new(state)
        .wrap(false)
        .theme(field_theme())
        .render(area, f.buffer_mut());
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
    hits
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
    }
}
