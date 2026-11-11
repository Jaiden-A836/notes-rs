use chrono::{DateTime, Datelike, Local};
use edtui::{EditorMode, EditorState, EditorTheme, EditorView};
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
    use std::sync::OnceLock;

    use ratatui::style::{Color, Modifier, Style};

    /// Color capability of the attached terminal, detected conservatively from environment
    /// variables (never assumed from `TERM` alone, never forced when unsupported).
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum ColorMode {
        TrueColor,
        Ansi256,
        Basic,
        /// `NO_COLOR` is set, or the terminal reports no color support at all.
        NoColor,
    }

    impl ColorMode {
        pub fn label(self) -> &'static str {
            match self {
                ColorMode::TrueColor => "truecolor (24-bit)",
                ColorMode::Ansi256 => "256-color",
                ColorMode::Basic => "basic (16-color) ANSI",
                ColorMode::NoColor => "no color",
            }
        }
    }

    /// Reads `NO_COLOR`, `COLORTERM` and `TERM` to pick a rendering mode. `COLORTERM` is the
    /// de-facto signal for truecolor support; `TERM` alone is only trusted for the common
    /// `*256color*` and `dumb` cases, never assumed to imply truecolor.
    pub fn detect_color_mode() -> ColorMode {
        if std::env::var_os("NO_COLOR").is_some() {
            return ColorMode::NoColor;
        }
        let term = std::env::var("TERM").unwrap_or_default();
        if term == "dumb" || term.is_empty() {
            return ColorMode::NoColor;
        }
        let colorterm = std::env::var("COLORTERM")
            .unwrap_or_default()
            .to_lowercase();
        if colorterm.contains("truecolor") || colorterm.contains("24bit") {
            return ColorMode::TrueColor;
        }
        if term.contains("256color") {
            return ColorMode::Ansi256;
        }
        ColorMode::Basic
    }

    static MODE: OnceLock<ColorMode> = OnceLock::new();

    /// The color mode selected for this run (detected once, on first use).
    pub fn mode() -> ColorMode {
        *MODE.get_or_init(detect_color_mode)
    }

    /// Nearest xterm 256-color palette index for an RGB triple (6x6x6 cube plus the 24-step
    /// greyscale ramp), used to downgrade the truecolor theme when truecolor isn't available.
    fn nearest_256(r: u8, g: u8, b: u8) -> u8 {
        const LEVELS: [i32; 6] = [0, 95, 135, 175, 215, 255];
        let level_index = |v: u8| -> usize {
            LEVELS
                .iter()
                .enumerate()
                .min_by_key(|&(_, &l)| (l - v as i32).abs())
                .map(|(i, _)| i)
                .unwrap()
        };
        let dist = |a: (i32, i32, i32), b: (i32, i32, i32)| {
            let (dr, dg, db) = (a.0 - b.0, a.1 - b.1, a.2 - b.2);
            dr * dr + dg * dg + db * db
        };
        let (ri, gi, bi) = (level_index(r), level_index(g), level_index(b));
        let cube_rgb = (LEVELS[ri], LEVELS[gi], LEVELS[bi]);
        let cube_index = 16 + 36 * ri + 6 * gi + bi;
        let cube_dist = dist(cube_rgb, (r as i32, g as i32, b as i32));

        let gray = (r as i32 + g as i32 + b as i32) / 3;
        let gray_step = (((gray - 8).max(0)) / 10).min(23);
        let gray_val = 8 + 10 * gray_step;
        let gray_index = 232 + gray_step;
        let gray_dist = dist(
            (gray_val, gray_val, gray_val),
            (r as i32, g as i32, b as i32),
        );

        if gray_dist < cube_dist {
            gray_index as u8
        } else {
            cube_index as u8
        }
    }

    fn downgrade(c: Color, mode: ColorMode) -> Color {
        match mode {
            ColorMode::TrueColor => c,
            ColorMode::Ansi256 => match c {
                Color::Rgb(r, g, b) => Color::Indexed(nearest_256(r, g, b)),
                other => other,
            },
            ColorMode::Basic | ColorMode::NoColor => c,
        }
    }

    /// Adapts a (truecolor) theme palette to the given rendering capability. Truecolor passes
    /// through unchanged; 256-color maps every RGB value to its nearest palette index; basic
    /// ANSI swaps in a restrained, high-contrast 16-color set that keeps semantic roles
    /// distinguishable; no-color clears every role to the terminal default and leans on
    /// [`highlight_mod`]/[`emphasis_style`] (modifiers, not colors) for emphasis.
    pub fn adapt(p: Palette, mode: ColorMode) -> Palette {
        match mode {
            ColorMode::TrueColor => p,
            ColorMode::Ansi256 => Palette {
                background: downgrade(p.background, mode),
                surface: downgrade(p.surface, mode),
                surface_raised: downgrade(p.surface_raised, mode),
                border: downgrade(p.border, mode),
                text_primary: downgrade(p.text_primary, mode),
                muted: downgrade(p.muted, mode),
                accent: downgrade(p.accent, mode),
                accent2: downgrade(p.accent2, mode),
                ok: downgrade(p.ok, mode),
                warn: downgrade(p.warn, mode),
                err: downgrade(p.err, mode),
                code: downgrade(p.code, mode),
                tag: downgrade(p.tag, mode),
            },
            ColorMode::Basic => Palette {
                background: Color::Black,
                surface: Color::Black,
                surface_raised: Color::DarkGray,
                border: Color::DarkGray,
                text_primary: Color::White,
                muted: Color::Gray,
                accent: Color::Yellow,
                accent2: Color::Red,
                ok: Color::Green,
                warn: Color::Yellow,
                err: Color::Red,
                code: Color::Cyan,
                tag: Color::Red,
            },
            ColorMode::NoColor => Palette {
                background: Color::Reset,
                surface: Color::Reset,
                surface_raised: Color::Reset,
                border: Color::Reset,
                text_primary: Color::Reset,
                muted: Color::Reset,
                accent: Color::Reset,
                accent2: Color::Reset,
                ok: Color::Reset,
                warn: Color::Reset,
                err: Color::Reset,
                code: Color::Reset,
                tag: Color::Reset,
            },
        }
    }

    /// Modifier-based emphasis for rows/spans that would otherwise rely purely on a background
    /// color change (selection highlights). In [`ColorMode::NoColor`] there is no background
    /// color to lean on, so selection falls back to reverse video; other modes already get
    /// enough contrast from color and add nothing extra here.
    pub fn highlight_mod() -> Modifier {
        if mode() == ColorMode::NoColor {
            Modifier::REVERSED
        } else {
            Modifier::empty()
        }
    }

    /// Style for the one strong "inverted" emphasis spot in the UI (the drawn cursor block).
    /// Normally accent-on-background; in [`ColorMode::NoColor`] that degrades to reverse video
    /// so the cursor stays visible without emitting any color codes.
    pub fn emphasis_style() -> Style {
        if mode() == ColorMode::NoColor {
            Style::new().add_modifier(Modifier::REVERSED)
        } else {
            Style::new().fg(background()).bg(accent())
        }
    }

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
        /// Inline code. Steel blue-gray, the cool contrast against warm text.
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
                muted: Color::Rgb(0xA5, 0xAD, 0xB9),
                accent: Color::Rgb(0xD9, 0x78, 0x39),
                accent2: Color::Rgb(0xA9, 0x4E, 0x3B),
                ok: Color::Rgb(0x79, 0xB8, 0x9B),
                warn: Color::Rgb(0xD5, 0xA1, 0x5F),
                err: Color::Rgb(0xD1, 0x7B, 0x70),
                code: Color::Rgb(0x8F, 0x9C, 0xAC),
                tag: Color::Rgb(0xA9, 0x4E, 0x3B),
            }
        }
    }

    static PALETTE: OnceLock<Palette> = OnceLock::new();

    /// Detects terminal color capability and resolves `p` (the configured or default
    /// truecolor theme) down to whatever that terminal can actually render.
    pub fn init(p: Palette) {
        let m = mode();
        let _ = PALETTE.set(adapt(p, m));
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
    render_field_wrap(f, state, area, false);
}

fn render_field_wrap(f: &mut Frame, state: &mut EditorState, area: Rect, wrap: bool) {
    EditorView::new(state)
        .wrap(wrap)
        .theme(field_theme())
        .render(area, f.buffer_mut());
}

/// Clickable ` ok ` / ` cancel ` row used by prompt overlays.
fn draw_prompt_buttons(f: &mut Frame, inner: Rect, hits: &mut Hits, ok_label: &str) {
    hits.overlay_rows.clear();
    if inner.height == 0 || inner.width < 8 {
        return;
    }
    let ok = format!(" {ok_label} ");
    let cancel = " cancel ";
    let by = inner.y + inner.height.saturating_sub(1);
    let ok_rect = Rect::new(inner.x + 1, by, ok.len() as u16, 1);
    let cancel_rect = Rect::new(ok_rect.right() + 2, by, cancel.len() as u16, 1);
    f.render_widget(
        Span::styled(
            ok,
            Style::new()
                .bg(accent())
                .fg(background())
                .add_modifier(Modifier::BOLD),
        ),
        ok_rect,
    );
    f.render_widget(
        Span::styled(cancel, Style::new().bg(surface_raised())),
        cancel_rect,
    );
    hits.overlay_rows.push((0, ok_rect));
    hits.overlay_rows.push((1, cancel_rect));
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
    }
}
