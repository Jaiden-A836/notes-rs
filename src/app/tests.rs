//! Headless behaviour tests: drive `App` through `on_key`/`on_external` with a temp vault.
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Sender, channel};
use std::time::SystemTime;

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::*;
use crate::config::{Appearance, Config, Editor, EditorKeys};
use crate::store::Store;
use crate::ui::theme::Palette;
use std::collections::BTreeMap;

/// Temp vault + app. The `Sender` keeps the watch channel open; drop order is irrelevant.
pub(super) struct Fixture {
    pub app: App,
    pub dir: PathBuf,
    _tx: Sender<PathBuf>,
}

pub(super) fn config(dir: &Path) -> Config {
    Config {
        roots: vec![dir.to_path_buf()],
        roots_fixed: false,
        first_run: false,
        path: None,
        appearance: Appearance::default(),
        editor: Editor::default(),
        keys: BTreeMap::new(),
        theme: Palette::default(),
    }
}

pub(super) fn fixture(notes: &[(&str, &str)]) -> Fixture {
    let dir = std::env::temp_dir().join(format!(
        "notes-rs-app-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    for (name, text) in notes {
        fs::write(dir.join(name), text).unwrap();
    }
    let store = Store::load(std::slice::from_ref(&dir)).unwrap();
    let (tx, rx) = channel();
    let app = App::new(config(&dir), store, rx, Vec::new());
    Fixture { app, dir, _tx: tx }
}

pub(super) fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}
pub(super) fn ctrl(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
}
pub(super) fn alt(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::ALT)
}
pub(super) fn type_str(app: &mut App, s: &str) {
    for c in s.chars() {
        app.on_key(key(KeyCode::Char(c)));
    }
}

fn note_path(app: &App, name: &str) -> PathBuf {
    app.store
        .notes
        .iter()
        .map(|n| n.path.clone())
        .find(|p| p.file_name().is_some_and(|f| f == name))
        .unwrap_or_else(|| panic!("no note {name}"))
}

/// Visible-list index of the note called `name`.
fn list_index(app: &App, name: &str) -> usize {
    let p = note_path(app, name);
    app.visible
        .iter()
        .position(|&i| app.store.notes[i].path == p)
        .unwrap()
}

fn open_pinned(app: &mut App, name: &str) {
    app.focus = Pane::List;
    let i = list_index(app, name);
    app.select_list(i);
    app.on_key(key(KeyCode::Enter));
}

fn line(app: &App, row: usize) -> String {
    app.tabs[app.active]
        .editor
        .lines
        .get(RowIndex::new(row))
        .map(|l| l.iter().collect())
        .unwrap_or_default()
}

#[test]
fn enter_pins_the_preview_tab() {
    let mut f = fixture(&[("a.md", "# A\n"), ("b.md", "# B\n")]);
    let app = &mut f.app;
    app.focus = Pane::List;
    app.select_list(0);
    assert_eq!(app.tabs.len(), 1);
    assert!(!app.tabs[0].pinned);
    assert!(app.tabs[0].preview);
    app.on_key(key(KeyCode::Enter));
    assert!(app.tabs[0].pinned);
    assert_eq!(app.focus, Pane::Editor);
    assert!(app.tabs[0].preview);
}

#[test]
fn live_preview_stays_editable() {
    let mut f = fixture(&[("plan.md", "# Plan\n")]);
    let app = &mut f.app;
    open_pinned(app, "plan.md");
    assert!(app.tabs[0].preview);
    app.tabs[0].editor.cursor = Index2::new(0, 6);
    type_str(app, "!");
    assert_eq!(line(app, 0), "# Plan!");
    assert!(app.tabs[0].preview);
}

#[test]
fn ctrl_z_undoes_editor_edits() {
    let mut f = fixture(&[("plan.md", "# Plan\n")]);
    let app = &mut f.app;
    open_pinned(app, "plan.md");
    app.tabs[0].editor.cursor = Index2::new(0, 6);
    type_str(app, "!");
    assert_eq!(line(app, 0), "# Plan!");
    app.on_key(ctrl('z'));
    assert_eq!(line(app, 0), "# Plan");
}

#[test]
fn ctrl_c_in_the_editor_copies_the_whole_note() {
    let mut f = fixture(&[("sprint-plan.md", "# Weekly plan\nbody line\n")]);
    let app = &mut f.app;
    open_pinned(app, "sprint-plan.md");
    app.on_key(ctrl('c'));
    assert_eq!(app.status_text().map(|(_, t)| t), Some("note copied"));
    assert!(app.tabs[app.active].editor.selection.is_none());
}

#[test]
fn selecting_another_note_replaces_the_preview_tab() {
    let mut f = fixture(&[("a.md", "# A\n"), ("b.md", "# B\n")]);
    let app = &mut f.app;
    app.focus = Pane::List;
    app.select_list(0);
    app.select_list(1);
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(app.tabs[0].path, app.store.notes[app.visible[1]].path);
}

#[test]
fn editing_pins_and_autosave_keeps_the_file_name() {
    let mut f = fixture(&[("untitled.md", "# \n")]);
    let app = &mut f.app;
    open_pinned(app, "untitled.md");
    app.tabs[0].editor.cursor = Index2::new(0, 2);
    type_str(app, "Groceries");
    assert!(app.tabs[0].dirty && app.tabs[0].pinned);
    app.save_tab(0);
    assert_eq!(app.tabs[0].path, f.dir.join("untitled.md"));
    assert!(f.dir.join("untitled.md").exists());
    assert_eq!(app.store.notes[0].file_title(), "untitled");
}

#[test]
fn trash_after_title_change_uses_the_renamed_path() {
    let mut f = fixture(&[("untitled.md", "# \n")]);
    let app = &mut f.app;
    open_pinned(app, "untitled.md");
    app.tabs[0].editor.cursor = Index2::new(0, 2);
    type_str(app, "Groceries");
    app.focus = Pane::List;
    app.on_key(key(KeyCode::Char('d')));
    assert_eq!(app.store.notes.len(), 1);
    app.on_key(key(KeyCode::Char('y')));
    assert!(app.store.notes.is_empty());
    assert_eq!(app.store.trash.len(), 1);
    assert!(f.dir.join(".Trash/untitled.md").exists());
    assert!(app.tabs.is_empty());
}

#[test]
fn close_tab_keeps_the_active_note() {
    let mut f = fixture(&[("a.md", "# A\n"), ("b.md", "# B\n"), ("c.md", "# C\n")]);
    let app = &mut f.app;
    app.focus = Pane::List;
    for i in 0..3 {
        app.select_list(i);
        app.pin_active();
    }
    assert_eq!(app.tabs.len(), 3);
    assert_eq!(app.active, 2);
    let p = app.tabs[2].path.clone();
    app.close_tab(0);
    assert_eq!(app.tabs.len(), 2);
    assert_eq!(app.tabs[app.active].path, p);
}

#[test]
fn session_roundtrip_keeps_tab_order_and_pinning() {
    let mut f = fixture(&[("a.md", "# A\n"), ("b.md", "# B\n")]);
    let (a, b) = (note_path(&f.app, "a.md"), note_path(&f.app, "b.md"));
    let app = &mut f.app;
    app.push_tab(a.clone(), false);
    app.push_tab(b.clone(), true);
    app.active = 1;
    app.sort = SortMode::Title;
    app.collapsed.insert(TAGS_KEY.into());
    let s = app.session_snapshot();

    let store = Store::load(&[f.dir.clone()]).unwrap();
    let (_tx, rx) = channel();
    let mut app = App::new(config(&f.dir), store, rx, Vec::new());
    app.apply_session(s);
    assert_eq!(app.tabs.len(), 2);
    assert!(app.tabs[0].path == a && !app.tabs[0].pinned);
    assert!(app.tabs[1].path == b && app.tabs[1].pinned);
    assert_eq!(app.active, 1);
    assert_eq!(app.sort, SortMode::Title);
    assert!(app.collapsed.contains(TAGS_KEY));
}

#[test]
fn enter_continues_and_ends_lists() {
    let mut f = fixture(&[("t.md", "# T\n\n- item")]);
    let app = &mut f.app;
    open_pinned(app, "t.md");
    app.tabs[0].editor.cursor = Index2::new(2, 6);
    app.on_key(key(KeyCode::Enter));
    assert_eq!(line(app, 3), "- ");
    app.on_key(key(KeyCode::Enter));
    assert_eq!(line(app, 3), "");
    assert_eq!(app.tabs[0].editor.lines.len(), 4);
}

#[test]
fn alt_x_toggles_the_checkbox() {
    let mut f = fixture(&[("t.md", "- [ ] task")]);
    let app = &mut f.app;
    open_pinned(app, "t.md");
    app.tabs[0].editor.cursor = Index2::new(0, 0);
    app.on_key(alt(KeyCode::Char('x')));
    assert!(line(app, 0).starts_with("- [x] "));
    app.on_key(alt(KeyCode::Char('x')));
    assert!(line(app, 0).starts_with("- [ ] "));
}

#[test]
fn ctrl_t_from_editor_creates_a_note_in_the_current_folder() {
    let mut f = fixture(&[("a.md", "# A\n")]);
    let app = &mut f.app;
    open_pinned(app, "a.md");
    app.on_key(ctrl('t'));
    assert_eq!(app.store.notes.len(), 2);
    let tab = &app.tabs[app.active];
    assert!(tab.editor.lines.to_string().is_empty());
    assert_eq!(tab.path, f.dir.join("untitled.md"));
    assert_eq!(app.store.notes[0].file_title(), "untitled");
    assert!(tab.pinned);
    assert_eq!(app.focus, Pane::Editor);
    assert_eq!(tab.editor.cursor, Index2::new(0, 0));
}

#[test]
fn external_delete_of_a_dirty_tab_recreates_the_file() {
    let mut f = fixture(&[("a.md", "# A\n")]);
    let app = &mut f.app;
    open_pinned(app, "a.md");
    let path = app.tabs[0].path.clone();
    app.tabs[0].editor.cursor = Index2::new(0, 0);
    type_str(app, "x");
    assert!(app.tabs[0].dirty);
    fs::remove_file(&path).unwrap();
    app.on_external(path.clone());
    assert!(path.exists());
    assert!(fs::read_to_string(&path).unwrap().starts_with('x'));
    assert!(!app.tabs[0].dirty);
}

#[test]
fn confirm_overlay_swallows_pane_keys() {
    let mut f = fixture(&[("a.md", "# A\n"), ("b.md", "# B\n")]);
    let app = &mut f.app;
    app.focus = Pane::List;
    app.overlay = Overlay::Confirm(ConfirmAction::Purge(PathBuf::from("/nope")));
    app.on_key(key(KeyCode::Char('j')));
    assert!(matches!(app.overlay, Overlay::Confirm(_)));
    assert_eq!(app.list_sel, 0);
    app.on_key(key(KeyCode::Esc));
    assert_eq!(app.overlay, Overlay::None);
    app.on_key(key(KeyCode::Char('j')));
    assert_eq!(app.list_sel, 1);
}

#[test]
fn alt_period_switches_tabs_from_the_editor() {
    let mut f = fixture(&[("a.md", "# A\n"), ("b.md", "# B\n")]);
    let app = &mut f.app;
    app.focus = Pane::List;
    app.select_list(0);
    app.pin_active();
    app.select_list(1);
    app.pin_active();
    app.activate_tab(0);
    app.focus = Pane::Editor;
    app.on_key(alt(KeyCode::Char('.')));
    assert_eq!(app.active, 1);
    app.on_key(alt(KeyCode::Char(',')));
    assert_eq!(app.active, 0);
}

#[test]
fn link_popup_completes_file_names() {
    let mut f = fixture(&[("a.md", "# A\n\n"), ("plan.md", "# Weekly plan\n")]);
    let app = &mut f.app;
    open_pinned(app, "a.md");
    app.tabs[0].editor.cursor = Index2::new(1, 0);
    type_str(app, "[[pl");
    assert_eq!(
        app.popup.as_ref().map(|p| p.candidates.clone()),
        Some(vec!["plan".to_string()])
    );
    app.on_key(key(KeyCode::Tab));
    assert_eq!(line(app, 1), "[[plan]]");
    assert!(app.popup.is_none());
    assert_eq!(app.tabs[0].editor.cursor, Index2::new(1, 8));
    // Moving back into the finished link must not reopen the popup.
    app.tabs[0].editor.cursor = Index2::new(1, 5);
    app.after_edit();
    assert!(app.popup.is_none());
}

#[test]
fn alt_enter_follows_a_link_and_creates_a_missing_one() {
    let mut f = fixture(&[("a.md", "# A\n\n[[B]]\n"), ("b.md", "# B\n")]);
    let b = note_path(&f.app, "b.md");
    let app = &mut f.app;
    open_pinned(app, "a.md");
    app.tabs[0].editor.cursor = Index2::new(2, 2);
    app.on_key(alt(KeyCode::Enter));
    assert_eq!(app.tabs[app.active].path, b);

    let mut f = fixture(&[("a.md", "# A\n\n[[Zed]]\n")]);
    let app = &mut f.app;
    open_pinned(app, "a.md");
    app.tabs[0].editor.cursor = Index2::new(2, 3);
    app.on_key(alt(KeyCode::Enter));
    let zed = f.dir.join("zed.md");
    assert_eq!(app.store.notes.len(), 2);
    assert_eq!(fs::read_to_string(&zed).unwrap(), "# Zed\n");
    assert_eq!(app.tabs[app.active].path, zed);
    assert_eq!(app.tabs[app.active].editor.cursor, Index2::new(0, 5));
    assert_eq!(app.focus, Pane::Editor);
}

#[test]
fn renaming_from_the_list_changes_the_file_and_links() {
    let mut f = fixture(&[
        ("b.md", "# B\n"),
        ("a.md", "# A\n\n[[B]]\n"),
        ("c.md", "# C\n\n[[b]]\n"),
    ]);
    let (a, c) = (note_path(&f.app, "a.md"), note_path(&f.app, "c.md"));
    let app = &mut f.app;
    open_pinned(app, "c.md");
    app.tabs[app.active].editor.cursor = Index2::new(0, 3);
    type_str(app, "x");
    app.focus = Pane::List;
    let b = app
        .visible
        .iter()
        .position(|&i| app.store.notes[i].path.ends_with("b.md"))
        .unwrap();
    app.select_list(b);
    app.on_key(key(KeyCode::Char('R')));
    let Overlay::Prompt(PromptKind::RenameNote(path)) = app.overlay.clone() else {
        panic!("rename prompt");
    };
    assert_eq!(app.prompt.lines.to_string(), "b");
    app.prompt = single_line("bee.md");
    app.submit_prompt(PromptKind::RenameNote(path));
    assert!(f.dir.join("bee.md").exists());
    assert!(!f.dir.join("b.md").exists());
    assert_eq!(fs::read_to_string(&a).unwrap(), "# A\n\n[[bee]]\n");
    let ct = app.tabs.iter().find(|t| t.path == c).unwrap();
    assert!(ct.dirty);
    assert_eq!(ct.editor.lines.to_string(), "# Cx\n\n[[bee]]\n");
    assert_eq!(fs::read_to_string(&c).unwrap(), "# C\n\n[[b]]\n");
    let b_idx = app.store.resolve_link("bee").unwrap();
    assert_eq!(app.store.notes[b_idx].file_title(), "bee");
    assert_eq!(app.store.backlinks(b_idx).len(), 2);
    assert!(app.status.as_ref().unwrap().text.contains("renamed to bee"));
}

#[test]
fn backlinks_overlay_opens_the_source_note() {
    let mut f = fixture(&[("a.md", "# A\n\n[[B]]\n"), ("b.md", "# B\n")]);
    let (a, b) = (note_path(&f.app, "a.md"), note_path(&f.app, "b.md"));
    let app = &mut f.app;
    open_pinned(app, "b.md");
    app.tabs[app.active].editor.cursor = Index2::new(0, 1);
    app.on_key(alt(KeyCode::Enter));
    assert_eq!(app.overlay, Overlay::Backlinks(b.clone()));
    assert_eq!(app.backlink_rows, vec![a.clone()]);
    app.on_key(key(KeyCode::Enter));
    assert_eq!(app.overlay, Overlay::None);
    assert_eq!(app.tabs[app.active].path, a);
    assert_eq!(app.focus, Pane::Editor);

    app.on_key(alt(KeyCode::Enter));
    assert_eq!(app.overlay, Overlay::None);
    assert_eq!(app.status.as_ref().unwrap().text, "no backlinks");
}

/// Render once so the editor knows its screen area, then drag-select `cols` chars on
/// editor line `row` (emacs keys).
fn drag_select(app: &mut App, row: u16, cols: u16) {
    use ratatui::backend::TestBackend;
    use ratatui::crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
    let mut term = ratatui::Terminal::new(TestBackend::new(100, 20)).unwrap();
    term.draw(|fr| app.hits = crate::ui::draw(fr, app)).unwrap();
    let ev = |kind, col, row| MouseEvent {
        kind,
        column: col,
        row,
        modifiers: KeyModifiers::NONE,
    };
    let (x, y) = (app.hits.editor.x, app.hits.editor.y + row);
    app.on_mouse(ev(MouseEventKind::Down(MouseButton::Left), x, y));
    // Several drag events: each one must extend the selection, not restart it.
    app.on_mouse(ev(MouseEventKind::Drag(MouseButton::Left), x + 1, y));
    app.on_mouse(ev(MouseEventKind::Drag(MouseButton::Left), x + cols - 1, y));
    app.on_mouse(ev(MouseEventKind::Up(MouseButton::Left), x + cols - 1, y));
    let ed = &app.tabs[app.active].editor;
    let sel = ed.selection.as_ref().expect("selection");
    assert_eq!((sel.start().col, sel.end().col), (0, cols as usize - 1));
    assert_eq!(ed.mode, EditorMode::Insert);
}

#[test]
fn menu_cut_removes_the_mouse_selection() {
    let mut f = fixture(&[("a.md", "# A\n\nline one here\n")]);
    let app = &mut f.app;
    app.sidebar = false;
    open_pinned(app, "a.md");
    drag_select(app, 2, 8);
    app.open_menu(Position::new(app.hits.editor.x + 5, app.hits.editor.y + 2));
    app.on_key(key(KeyCode::Char('x')));
    assert_eq!(line(app, 2), " here");
    assert!(app.tabs[0].dirty);
    // The editor is still usable afterwards.
    type_str(app, "Z");
    assert_eq!(line(app, 2), "Z here");
}

#[test]
fn typing_replaces_and_backspace_deletes_the_mouse_selection() {
    let mut f = fixture(&[("a.md", "# A\n\nline one here\n")]);
    let app = &mut f.app;
    app.sidebar = false;
    open_pinned(app, "a.md");
    drag_select(app, 2, 4);
    app.on_key(key(KeyCode::Backspace));
    assert_eq!(line(app, 2,), " one here");
    drag_select(app, 2, 4);
    type_str(app, "X");
    assert_eq!(line(app, 2), "X here");
    drag_select(app, 2, 1);
    app.on_key(key(KeyCode::Right));
    assert!(app.tabs[0].editor.selection.is_none());
    assert_eq!(line(app, 2), "X here");
}

#[test]
fn external_rename_retargets_a_clean_tab() {
    let mut f = fixture(&[("a.md", "# A\n")]);
    let (a, b) = (f.dir.join("a.md"), f.dir.join("b.md"));
    let app = &mut f.app;
    open_pinned(app, "a.md");
    fs::rename(&a, &b).unwrap();
    fs::write(&b, "# B\n").unwrap();
    app.on_external_batch(vec![a.clone(), b.clone()]);
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(app.tabs[0].path, b);
    assert_eq!(line(app, 0), "# B");
    assert!(!app.tabs[0].dirty);

    // A file that merely appeared in an earlier batch is not a rename target.
    fs::write(f.dir.join("c.md"), "# C\n").unwrap();
    app.on_external_batch(vec![f.dir.join("c.md")]);
    fs::remove_file(&b).unwrap();
    app.on_external_batch(vec![b.clone()]);
    assert!(app.tabs.is_empty());
}

#[test]
fn external_rename_of_a_dirty_tab_keeps_the_edits_as_a_conflict_copy() {
    let mut f = fixture(&[("a.md", "# A\n")]);
    let (a, b) = (f.dir.join("a.md"), f.dir.join("b.md"));
    let app = &mut f.app;
    open_pinned(app, "a.md");
    app.tabs[0].editor.cursor = Index2::new(0, 3);
    type_str(app, "x");
    fs::rename(&a, &b).unwrap();
    fs::write(&b, "# B\n").unwrap();
    app.on_external_batch(vec![a.clone(), b.clone()]);
    assert_eq!(app.tabs[0].path, b);
    assert_eq!(line(app, 0), "# B");
    assert!(!app.tabs[0].dirty);
    let copies: Vec<_> = fs::read_dir(&f.dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.contains("conflict"))
        .collect();
    assert_eq!(copies.len(), 1);
    assert_eq!(
        fs::read_to_string(f.dir.join(&copies[0])).unwrap(),
        "# Ax\n"
    );
    assert!(app.status.as_ref().unwrap().text.contains("conflict"));
}

#[test]
fn highlight_setting_switches_live() {
    use crate::app::settings::SettingId;
    use crate::ui::theme::{code, muted};
    let mut f = fixture(&[("a.md", "# A\n\n`c`\n")]);
    let app = &mut f.app;
    open_pinned(app, "a.md");
    let fg_at = |app: &App, row, col| {
        let at = Index2::new(row, col);
        app.tabs[0]
            .editor
            .highlights
            .iter()
            .find(|h| h.start <= at && at <= h.end)
            .unwrap_or_else(|| panic!("no highlight at {row}:{col}"))
            .style
            .fg
    };
    assert_eq!(fg_at(app, 2, 1), Some(code()));
    app.set_choice(SettingId::Highlight, 1);
    assert_eq!(fg_at(app, 2, 1), Some(muted()));
    app.set_choice(SettingId::Highlight, 0);
    assert_eq!(fg_at(app, 2, 1), Some(code()));
}

#[test]
fn dragging_the_separator_resizes_the_sidebar() {
    use ratatui::backend::TestBackend;
    use ratatui::crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
    let mut f = fixture(&[("a.md", "# A\n")]);
    let app = &mut f.app;
    let mut term = ratatui::Terminal::new(TestBackend::new(100, 20)).unwrap();
    term.draw(|fr| app.hits = crate::ui::draw(fr, app)).unwrap();
    let ev = |kind, col| MouseEvent {
        kind,
        column: col,
        row: 5,
        modifiers: KeyModifiers::NONE,
    };
    let sep = app.hits.separator.x + 1;
    assert_eq!(sep, 32);
    app.on_mouse(ev(MouseEventKind::Down(MouseButton::Left), sep));
    app.on_mouse(ev(MouseEventKind::Drag(MouseButton::Left), sep + 6));
    assert_eq!(app.cfg.appearance.sidebar_width, 38);
    // Redraw moves the separator; the next drag is still relative to the sidebar's left edge.
    term.draw(|fr| app.hits = crate::ui::draw(fr, app)).unwrap();
    assert_eq!(app.hits.separator.x + 1, 38);
    app.on_mouse(ev(MouseEventKind::Drag(MouseButton::Left), 90));
    assert_eq!(app.cfg.appearance.sidebar_width, 48);
    app.on_mouse(ev(MouseEventKind::Drag(MouseButton::Left), 3));
    assert_eq!(app.cfg.appearance.sidebar_width, 24);
    app.on_mouse(ev(MouseEventKind::Up(MouseButton::Left), 3));
    assert!(app.sidebar_drag.is_none());
    // Clicks off the separator do not start a drag.
    app.on_mouse(ev(MouseEventKind::Down(MouseButton::Left), 60));
    assert!(app.sidebar_drag.is_none());
}

fn shift(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::SHIFT)
}

fn mouse_at(
    column: u16,
    row: u16,
    modifiers: KeyModifiers,
) -> ratatui::crossterm::event::MouseEvent {
    use ratatui::crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
    MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column,
        row,
        modifiers,
    }
}

fn arm_rows(app: &mut App) {
    use ratatui::layout::Rect;
    app.focus = Pane::List;
    app.list_offset = 0;
    let n = app.visible.len() as u16;
    app.hits.list = Rect::new(0, 0, 24, n.max(1));
    app.hits.list_rows = (0..n).map(|i| Rect::new(0, i, 24, 1)).collect();
}

#[test]
fn mouse_toggle_and_shift_range_and_plain_click_clears() {
    let mut f = fixture(&[("a.md", "# A\n"), ("b.md", "# B\n"), ("c.md", "# C\n")]);
    let app = &mut f.app;
    arm_rows(app);
    let before = app.store.notes.len();
    app.on_mouse(mouse_at(1, 0, KeyModifiers::CONTROL));
    app.on_mouse(mouse_at(1, 2, KeyModifiers::SUPER));
    assert_eq!(app.selected.len(), 2);
    assert_eq!(app.store.notes.len(), before);
    app.on_mouse(mouse_at(1, 0, KeyModifiers::NONE));
    assert!(app.selected.is_empty());
    app.on_mouse(mouse_at(1, 2, KeyModifiers::SHIFT));
    assert_eq!(app.selected.len(), 3);
}

#[test]
fn shift_arrow_and_select_all_and_escape() {
    let mut f = fixture(&[("a.md", "# A\n"), ("b.md", "# B\n"), ("c.md", "# C\n")]);
    let app = &mut f.app;
    app.focus = Pane::List;
    app.select_list(0);
    app.sel_anchor = 0;
    app.on_key(shift(KeyCode::Down));
    assert_eq!(app.selected.len(), 2);
    app.on_key(key(KeyCode::Char('J')));
    assert_eq!(app.selected.len(), 3);
    app.on_key(key(KeyCode::Down));
    assert_eq!(app.selected.len(), 3);
    app.on_key(key(KeyCode::Esc));
    assert!(app.selected.is_empty());
    app.on_key(ctrl('a'));
    assert_eq!(app.selected.len(), app.visible.len());
    app.on_key(key(KeyCode::Esc));
    assert!(app.selected.is_empty());
    assert_eq!(app.store.notes.len(), 3);
}

#[test]
fn selection_survives_search_and_folder_changes() {
    let mut f = fixture(&[("a.md", "# Alpha\n"), ("b.md", "# Beta\n")]);
    fs::create_dir(f.dir.join("work")).unwrap();
    fs::write(f.dir.join("work/a.md"), "# Alpha\n").unwrap();
    f.app.store.rescan().unwrap();
    f.app.refresh();
    let app = &mut f.app;
    app.focus = Pane::List;
    app.on_key(ctrl('a'));
    let all = app.selected.len();
    assert!(all >= 3);
    app.on_key(key(KeyCode::Char('/')));
    type_str(app, "Alpha");
    assert_eq!(app.selected.len(), all);
    assert!(app.search_active);
    app.on_key(key(KeyCode::Esc));
    assert!(app.selected.is_empty());
    assert!(app.search_active);
    app.on_key(key(KeyCode::Esc));
    assert!(!app.search_active);
    app.on_key(ctrl('a'));
    app.set_filter(Filter::Folder(f.dir.join("work")));
    assert_eq!(app.visible.len(), 1);
    assert_eq!(app.selected.len(), all);
}

#[test]
fn batch_delete_confirms_once_and_undo_restores_every_note() {
    let mut f = fixture(&[("a.md", "# A\n"), ("b.md", "# B\n"), ("c.md", "# C\n")]);
    let app = &mut f.app;
    app.focus = Pane::List;
    app.on_key(ctrl('a'));
    app.on_key(key(KeyCode::Char('d')));
    assert!(matches!(
        app.overlay,
        Overlay::Confirm(ConfirmAction::TrashNotes(ref p)) if p.len() == 3
    ));
    assert_eq!(app.store.notes.len(), 3);
    app.on_key(key(KeyCode::Char('y')));
    assert!(app.store.notes.is_empty());
    assert_eq!(app.store.trash.len(), 3);
    assert!(app.selected.is_empty());
    app.on_key(key(KeyCode::Char('u')));
    assert_eq!(app.store.notes.len(), 3);
    assert!(app.store.trash.is_empty());
}

#[test]
fn batch_trash_reports_a_missing_file_and_keeps_the_rest() {
    let mut f = fixture(&[("a.md", "# A\n"), ("b.md", "# B\n")]);
    let gone = note_path(&f.app, "a.md");
    fs::remove_file(&gone).unwrap();
    let app = &mut f.app;
    app.focus = Pane::List;
    app.on_key(ctrl('a'));
    app.on_key(key(KeyCode::Char('d')));
    app.on_key(key(KeyCode::Char('y')));
    assert_eq!(app.store.trash.len(), 1);
    assert_eq!(app.store.notes.len(), 1);
    assert!(app.status_text().unwrap().1.contains("failed"));
}

#[test]
fn batch_move_skips_a_note_already_in_the_folder() {
    let mut f = fixture(&[("a.md", "# A\n"), ("b.md", "# B\n")]);
    let work = f.dir.join("work");
    f.app.store.create_folder(&f.dir, "work").unwrap();
    let idx = f.app.visible[0];
    f.app.store.move_note(idx, &work).unwrap();
    f.app.refresh();
    let app = &mut f.app;
    app.focus = Pane::List;
    app.on_key(ctrl('a'));
    app.on_key(key(KeyCode::Char('m')));
    let i = app
        .picker_rows
        .iter()
        .position(|p| p == &work)
        .expect("work folder");
    app.picker_sel = i;
    let Overlay::Picker(notes) = app.overlay.clone() else {
        panic!("picker");
    };
    app.submit_picker(notes);
    assert_eq!(
        app.store
            .notes
            .iter()
            .filter(|n| n.path.starts_with(&work))
            .count(),
        2
    );
    assert!(app.status_text().unwrap().1.contains("failed"));
}

#[test]
fn batch_duplicate_and_export_keep_originals() {
    let mut f = fixture(&[("a.md", "# Plan\n\nbody\n"), ("b.md", "# Other\n")]);
    let app = &mut f.app;
    app.focus = Pane::List;
    app.on_key(ctrl('a'));
    app.on_key(key(KeyCode::Char('y')));
    assert_eq!(app.store.notes.len(), 4);
    assert_eq!(
        fs::read_to_string(f.dir.join("a.md")).unwrap(),
        "# Plan\n\nbody\n"
    );
    assert_eq!(fs::read_to_string(f.dir.join("b.md")).unwrap(), "# Other\n");
    let copies: Vec<_> = app
        .store
        .notes
        .iter()
        .filter(|n| {
            let name = n.path.file_name().unwrap();
            name != "a.md" && name != "b.md"
        })
        .map(|n| n.text.clone())
        .collect();
    assert!(copies.iter().any(|t| t.contains("Plan")));
    assert!(copies.iter().any(|t| t.contains("Other")));
    assert_eq!(app.focus, Pane::Editor);
    let before = app.store.notes.len();
    let inside = f.dir.join("out");
    let paths: Vec<_> = app
        .store
        .notes
        .iter()
        .take(2)
        .map(|n| n.path.clone())
        .collect();
    app.export_paths(paths.clone(), &inside);
    assert_eq!(app.store.notes.len(), before);
    assert!(!inside.exists());
    assert!(app.status_text().unwrap().1.contains("library"));
    let dest = std::env::temp_dir().join(format!(
        "notes-rs-export-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    app.export_paths(paths.clone(), &dest);
    assert_eq!(dest.read_dir().unwrap().count(), 2);
    assert_eq!(app.store.notes.len(), before);
    for p in &paths {
        assert!(p.exists());
    }
    fs::remove_file(&paths[0]).unwrap();
    app.export_paths(paths, &dest);
    assert!(app.status_text().unwrap().1.contains("failed"));
    fs::remove_dir_all(&dest).unwrap();
}

#[test]
fn trash_notes_can_be_moved_and_duplicated() {
    let mut f = fixture(&[("a.md", "# Plan\n\nbody\n"), ("b.md", "# Other\n")]);
    let app = &mut f.app;
    let a = note_path(app, "a.md");
    let idx = app.store.notes.iter().position(|n| n.path == a).unwrap();
    app.store.trash(idx).unwrap();
    app.refresh();
    app.set_filter(Filter::Trash);
    app.focus = Pane::List;
    app.on_key(key(KeyCode::Char('y')));
    assert_eq!(app.store.trash.len(), 1);
    assert!(
        app.store
            .notes
            .iter()
            .any(|n| n.text.contains("Plan") && n.path.parent() == Some(f.dir.as_path()))
    );
    let work = f.dir.join("work");
    app.store.create_folder(&f.dir, "work").unwrap();
    app.focus = Pane::List;
    app.on_key(key(KeyCode::Char('m')));
    let i = app.picker_rows.iter().position(|p| p == &work).unwrap();
    app.picker_sel = i;
    let Overlay::Picker(notes) = app.overlay.clone() else {
        panic!("picker");
    };
    app.submit_picker(notes);
    assert!(app.store.trash.is_empty());
    assert!(
        app.store
            .notes
            .iter()
            .any(|n| n.path.starts_with(&work) && n.text.contains("Plan"))
    );
}

#[test]
fn batch_create_duplicate_titles_and_focuses_the_editor() {
    let mut f = fixture(&[]);
    let app = &mut f.app;
    app.focus = Pane::List;
    let batch = NotesBatch {
        dir: f.dir.clone(),
        rows: vec!["Homework".into(), "Homework".into(), "Research".into()],
        row: 0,
        cursor: 0,
        error: None,
    };
    app.submit_new_notes(batch);
    let mut names: Vec<_> = app
        .store
        .notes
        .iter()
        .map(|n| n.file_title().into_owned())
        .collect();
    names.sort();
    assert_eq!(names, ["Homework", "Homework-2", "Research"]);
    assert!(f.dir.join("Homework.md").exists());
    assert!(f.dir.join("Homework-2.md").exists());
    assert!(f.dir.join("Research.md").exists());
    assert!(app.store.notes.iter().all(|n| n.text.is_empty()));
    assert_eq!(app.focus, Pane::Editor);
    assert!(!app.tabs.is_empty());
}

#[test]
fn new_notes_dialog_creates_named_empty_notes() {
    let mut f = fixture(&[]);
    let app = &mut f.app;
    app.focus = Pane::List;
    app.on_key(key(KeyCode::Char('N')));
    assert!(matches!(app.overlay, Overlay::NewNotes(_)));
    type_str(app, "Meeting");
    app.on_key(key(KeyCode::Enter));
    type_str(app, "Ideas");
    app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL));
    let mut names: Vec<_> = app
        .store
        .notes
        .iter()
        .map(|n| n.file_title().into_owned())
        .collect();
    names.sort();
    assert_eq!(names, ["Ideas", "Meeting"]);
    assert!(app.store.notes.iter().all(|n| n.text.is_empty()));
    assert_eq!(app.focus, Pane::Editor);
}

#[test]
fn batch_bar_delete_is_clickable() {
    use ratatui::layout::Rect;
    let mut f = fixture(&[("a.md", "# A\n"), ("b.md", "# B\n")]);
    let app = &mut f.app;
    app.focus = Pane::List;
    app.on_key(ctrl('a'));
    app.hits.batch_ops = vec![(BatchOp::Delete, Rect::new(0, 3, 6, 1))];
    app.on_mouse(mouse_at(1, 3, KeyModifiers::NONE));
    assert!(matches!(
        app.overlay,
        Overlay::Confirm(ConfirmAction::TrashNotes(ref p)) if p.len() == 2
    ));
    app.on_key(key(KeyCode::Char('n')));
    assert_eq!(app.store.notes.len(), 2);
}

#[test]
fn ctrl_c_copies_and_does_not_quit() {
    let mut f = fixture(&[("a.md", "# A\n")]);
    let app = &mut f.app;
    app.focus = Pane::List;
    app.on_key(ctrl('c'));
    assert!(!app.quit);
    assert_eq!(app.status_text().map(|(_, t)| t), Some("note copied"));
    app.on_key(ctrl('q'));
    assert!(app.quit);
}

#[test]
fn tab_menu_copies_note_contents() {
    use ratatui::backend::TestBackend;

    let mut f = fixture(&[("plan.md", "# Plan\nbody\n")]);
    let app = &mut f.app;
    open_pinned(app, "plan.md");
    let mut term = ratatui::Terminal::new(TestBackend::new(100, 20)).unwrap();
    term.draw(|fr| app.hits = crate::ui::draw(fr, app)).unwrap();
    let (_, rect) = app.hits.tabs[0];
    app.open_menu(Position::new(rect.x, rect.y));
    let Overlay::Menu(menu) = &app.overlay else {
        panic!("tab menu did not open");
    };
    assert!(menu.items.iter().any(|i| i.label == "copy note contents"));
    assert!(menu.items.iter().any(|i| i.label == "replace all text…"));
    assert!(menu.items.iter().any(|i| i.label == "backlinks"));
    app.on_key(key(KeyCode::Char('c')));
    assert_eq!(app.status_text().map(|(_, t)| t), Some("note copied"));
}

#[test]
fn list_ctrl_c_and_menu_copy_note_contents() {
    let mut f = fixture(&[("plan.md", "# Plan\nbody\n")]);
    let app = &mut f.app;
    app.focus = Pane::List;
    app.list_sel = list_index(app, "plan.md");
    app.on_key(ctrl('c'));
    assert_eq!(app.status_text().map(|(_, t)| t), Some("note copied"));
    app.run_menu(menu::MenuAction::CopyNotes(vec![note_path(app, "plan.md")]));
    assert_eq!(app.status_text().map(|(_, t)| t), Some("note copied"));
}

#[test]
fn wheel_scrolls_the_list_without_opening_notes() {
    use ratatui::crossterm::event::{MouseEvent, MouseEventKind};
    use ratatui::layout::Rect;

    let mut f = fixture(&[
        ("a.md", "# A\n"),
        ("b.md", "# B\n"),
        ("c.md", "# C\n"),
        ("d.md", "# D\n"),
        ("e.md", "# E\n"),
        ("f.md", "# F\n"),
    ]);
    let app = &mut f.app;
    app.hits.list = Rect::new(0, 0, 20, 4);
    let sel = app.list_sel;
    let tabs = app.tabs.len();
    app.on_mouse(MouseEvent {
        kind: MouseEventKind::ScrollDown,
        column: 2,
        row: 1,
        modifiers: KeyModifiers::NONE,
    });
    assert_eq!(app.list_sel, sel);
    assert_eq!(app.tabs.len(), tabs);
    assert_eq!(app.list_offset, forge_ui::scroll::WHEEL_STEP);
    assert!(!app.list_pinned);
    app.move_list(1);
    assert!(app.list_pinned);
}

#[test]
fn dest_allowed_rejects_the_same_folder() {
    let file = PathBuf::from("/tmp/notes/a.md");
    let folder = PathBuf::from("/tmp/notes");
    assert!(!dest_allowed(std::slice::from_ref(&file), &folder));
    assert!(dest_allowed(
        std::slice::from_ref(&file),
        Path::new("/tmp/other")
    ));
}

fn ctrl_alt(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL | KeyModifiers::ALT)
}

#[test]
fn ctrl_a_selects_all_note_text_in_emacs() {
    let mut f = fixture(&[("plan.md", "# Plan\nbody\n")]);
    let app = &mut f.app;
    open_pinned(app, "plan.md");
    assert_eq!(app.keys, EditorKeys::Emacs);
    app.on_key(ctrl('a'));
    assert!(App::selection_covers_note(&app.tabs[0].editor));
    let sel = app.tabs[0].editor.selection.as_ref().expect("selection");
    assert_eq!(sel.start(), Index2::new(0, 0));
    assert_ne!(
        app.status_text().map(|(_, t)| t),
        Some("copied to clipboard")
    );
}

#[test]
fn select_all_mouse_up_without_drag_does_not_copy() {
    use ratatui::backend::TestBackend;
    use ratatui::crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
    let mut f = fixture(&[("plan.md", "# Plan\nbody\n")]);
    let app = &mut f.app;
    app.sidebar = false;
    open_pinned(app, "plan.md");
    let mut term = ratatui::Terminal::new(TestBackend::new(100, 20)).unwrap();
    term.draw(|fr| app.hits = crate::ui::draw(fr, app)).unwrap();
    app.on_key(ctrl('a'));
    assert!(App::selection_covers_note(&app.tabs[0].editor));
    let (x, y) = (app.hits.editor.x + 1, app.hits.editor.y);
    app.on_mouse(MouseEvent {
        kind: MouseEventKind::Up(MouseButton::Left),
        column: x,
        row: y,
        modifiers: KeyModifiers::NONE,
    });
    assert!(App::selection_covers_note(&app.tabs[0].editor));
    assert_ne!(
        app.status_text().map(|(_, t)| t),
        Some("copied to clipboard")
    );
}

#[test]
fn drag_select_copies_on_release() {
    let mut f = fixture(&[("a.md", "# A\n\nline one here\n")]);
    let app = &mut f.app;
    app.sidebar = false;
    open_pinned(app, "a.md");
    drag_select(app, 2, 8);
    assert_eq!(
        app.status_text().map(|(_, t)| t),
        Some("copied to clipboard")
    );
}

#[test]
fn typing_over_full_selection_requires_confirm() {
    let mut f = fixture(&[("plan.md", "# Plan\nkeep me\n")]);
    let app = &mut f.app;
    open_pinned(app, "plan.md");
    app.on_key(ctrl('a'));
    app.on_key(key(KeyCode::Char('x')));
    assert!(matches!(
        app.overlay,
        Overlay::Confirm(ConfirmAction::ClearNoteBody)
    ));
    assert_eq!(line(app, 0), "# Plan");
    app.on_key(key(KeyCode::Esc));
    assert_eq!(app.overlay, Overlay::None);
    assert_eq!(line(app, 0), "# Plan");
    app.on_key(ctrl('a'));
    app.on_key(key(KeyCode::Backspace));
    assert!(matches!(
        app.overlay,
        Overlay::Confirm(ConfirmAction::ClearNoteBody)
    ));
    app.on_key(key(KeyCode::Char('y')));
    assert_eq!(app.tabs[0].editor.lines.to_string(), "");
    app.on_key(ctrl('z'));
    assert!(app.tabs[0].editor.lines.to_string().contains("# Plan"));
}

#[test]
fn external_paste_keeps_crlf_multiline_formatting() {
    use edtui::Index2;
    use ratatui::crossterm::event::Event;

    let mut f = fixture(&[("a.md", "# A\n\n")]);
    let app = &mut f.app;
    open_pinned(app, "a.md");
    app.focus = Pane::Editor;
    app.tabs[0].editor.mode = EditorMode::Insert;
    app.tabs[0].editor.cursor = Index2::new(2, 0);
    app.handle(Event::Paste("one\r\ntwo\r\n\tthree".into()));
    assert_eq!(
        app.tabs[0].editor.lines.to_string(),
        "# A\n\none\ntwo\n\tthree"
    );
    assert_eq!(app.tabs[0].editor.cursor, Index2::new(4, 6));
}

#[test]
fn replace_note_prompt_confirms_before_replacing() {
    let mut f = fixture(&[("plan.md", "# Plan\nold\n")]);
    let app = &mut f.app;
    open_pinned(app, "plan.md");
    app.on_key(ctrl_alt('r'));
    assert!(matches!(
        app.overlay,
        Overlay::Prompt(PromptKind::ReplaceNote)
    ));
    app.prompt = multi_line("# New\nbody");
    app.on_key(key(KeyCode::Enter));
    let Overlay::Confirm(ConfirmAction::ReplaceNoteBody(text)) = app.overlay.clone() else {
        panic!("expected replace confirm");
    };
    assert!(text.contains("# New"));
    app.on_key(key(KeyCode::Esc));
    assert_eq!(line(app, 0), "# Plan");
    app.on_key(key(KeyCode::F(4)));
    app.prompt = multi_line("# New\nbody");
    app.on_key(key(KeyCode::Enter));
    app.on_key(key(KeyCode::Enter));
    assert_eq!(line(app, 0), "# New");
    assert_eq!(line(app, 1), "body");
    app.on_key(ctrl('z'));
    assert_eq!(line(app, 0), "# Plan");
}

#[test]
fn dropping_a_note_on_a_folder_moves_it() {
    let mut f = fixture(&[("a.md", "# A\n")]);
    let dest = f.dir.join("work");
    fs::create_dir_all(&dest).unwrap();
    f.app.store = Store::load(std::slice::from_ref(&f.dir)).unwrap();
    f.app.refresh();
    let src = note_path(&f.app, "a.md");
    f.app.begin_drag_for_test(src.clone());
    f.app.finish_drop_for_test(dest.clone());
    assert!(dest.join("a.md").exists());
    assert!(!src.exists());
}

fn selected_text(app: &App) -> Option<String> {
    let editor = &app.tabs[app.active].editor;
    let sel = editor.selection.as_ref()?;
    Some(sel.copy_from(&editor.lines).to_string())
}

#[test]
fn shift_arrows_grow_and_shrink_the_editor_selection() {
    let mut f = fixture(&[("grow.md", "hello\nworld\n")]);
    let app = &mut f.app;
    open_pinned(app, "grow.md");
    app.tabs[0].editor.cursor = Index2::new(0, 1);
    app.on_key(shift(KeyCode::Right));
    app.on_key(shift(KeyCode::Right));
    assert_eq!(selected_text(app).as_deref(), Some("el"));
    app.on_key(shift(KeyCode::Left));
    assert_eq!(selected_text(app).as_deref(), Some("e"));
    app.on_key(shift(KeyCode::Left));
    assert_eq!(selected_text(app), None);
    app.on_key(shift(KeyCode::Left));
    assert_eq!(selected_text(app).as_deref(), Some("h"));
}

#[test]
fn shift_down_selects_across_lines_and_typing_replaces_it() {
    let mut f = fixture(&[("lines.md", "hello\nworld\n")]);
    let app = &mut f.app;
    open_pinned(app, "lines.md");
    app.tabs[0].editor.cursor = Index2::new(0, 2);
    app.on_key(shift(KeyCode::Down));
    assert_eq!(selected_text(app).as_deref(), Some("llo\nwo"));
    type_str(app, "X");
    assert_eq!(line(app, 0), "heXrld");
    assert!(app.tabs[0].editor.selection.is_none());
}

#[test]
fn shift_right_at_line_end_selects_the_line_break() {
    let mut f = fixture(&[("linebreak.md", "ab\ncd\n")]);
    let app = &mut f.app;
    open_pinned(app, "linebreak.md");
    app.tabs[0].editor.cursor = Index2::new(0, 1);
    app.on_key(shift(KeyCode::Right));
    app.on_key(shift(KeyCode::Right));
    assert_eq!(selected_text(app).as_deref(), Some("b\n"));
    assert_eq!(app.tabs[0].editor.cursor, Index2::new(1, 0));
}
