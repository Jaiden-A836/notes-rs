//! Right-click context menu: building, running, key handling.
//!
//! Note-target menus (tab, list row, editor) compose from shared builders so a
//! new note action is added once and appears everywhere that targets a note.

use super::*;

pub(super) fn clipboard_text() -> Option<String> {
    arboard::Clipboard::new()
        .and_then(|mut c| c.get_text())
        .ok()
        .filter(|s| !s.is_empty())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuAction {
    OpenPinned(PathBuf),
    MoveNote(PathBuf),
    DuplicateNote(PathBuf),
    MoveSelected,
    DuplicateSelected,
    ExportSelected,
    TrashSelected,
    ClearSelection,
    NewNotes(Option<PathBuf>),
    TrashNote(PathBuf),
    RestoreNote(PathBuf),
    PurgeNote(PathBuf),
    CopyPath(PathBuf),
    /// Copy the full body of each note (open-tab buffer when present).
    CopyNotes(Vec<PathBuf>),
    NewNoteIn(Option<PathBuf>),
    NewNoteTag(String),
    NewFolder(PathBuf),
    RenameFolder(PathBuf),
    RenameNote(PathBuf),
    DeleteFolder(PathBuf),
    RemoveRoot(usize),
    ToggleFold(usize),
    CloseTab(usize),
    CloseOthers(usize),
    CloseAll,
    TogglePin(usize),
    Cut,
    Copy,
    Paste,
    SelectAll,
    ReplaceNote(PathBuf),
    TogglePreview,
    Backlinks(PathBuf),
    InsertTag,
    SortBy(SortMode),
    Settings,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuItem {
    pub label: String,
    /// Hotkey shown on the right; pressing it runs the item.
    pub key: Option<char>,
    pub action: MenuAction,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Menu {
    pub items: Vec<MenuItem>,
    pub sel: usize,
    /// Screen position of the right-click.
    pub at: Position,
}

fn item(label: &str, key: Option<char>, action: MenuAction) -> MenuItem {
    MenuItem {
        label: label.to_string(),
        key,
        action,
    }
}

/// Which shared note actions to include for a note target.
#[derive(Clone, Copy)]
struct NoteMenu {
    /// `open in new tab`
    open: bool,
    /// rename / move / duplicate / trash-or-restore
    manage: bool,
    /// `replace all text…` (skipped for trash notes)
    replace: bool,
    /// `copy note contents` (editor selection-copy already covers this)
    copy_contents: bool,
    /// `copy file path`
    copy_path: bool,
    /// `backlinks`
    backlinks: bool,
}

impl NoteMenu {
    const TAB: Self = Self {
        open: false,
        manage: true,
        replace: true,
        copy_contents: true,
        copy_path: true,
        backlinks: true,
    };

    const LIST: Self = Self {
        open: true,
        manage: true,
        replace: true,
        copy_contents: true,
        copy_path: true,
        backlinks: true,
    };

    const EDITOR: Self = Self {
        open: false,
        manage: true,
        replace: true,
        copy_contents: false,
        copy_path: true,
        backlinks: true,
    };
}

/// Shared note-target actions. Tab / list / editor menus all call this.
fn note_items(path: PathBuf, trash: bool, which: NoteMenu) -> Vec<MenuItem> {
    use MenuAction as A;
    let mut items = Vec::new();
    if which.open && !trash {
        items.push(item(
            "open in new tab",
            Some('o'),
            A::OpenPinned(path.clone()),
        ));
    }
    if which.replace && !trash {
        items.push(item(
            "replace all text…",
            Some('R'),
            A::ReplaceNote(path.clone()),
        ));
    }
    if which.manage {
        items.push(item("rename…", None, A::RenameNote(path.clone())));
        items.push(item(
            "move to folder…",
            Some('m'),
            A::MoveNote(path.clone()),
        ));
        items.push(item("duplicate", Some('u'), A::DuplicateNote(path.clone())));
        if trash {
            items.push(item("restore", Some('r'), A::RestoreNote(path.clone())));
            items.push(item(
                "delete permanently…",
                Some('d'),
                A::PurgeNote(path.clone()),
            ));
        } else {
            items.push(item("trash", Some('d'), A::TrashNote(path.clone())));
        }
    }
    if which.copy_contents {
        items.push(item(
            "copy note contents",
            Some('c'),
            A::CopyNotes(vec![path.clone()]),
        ));
    }
    if which.copy_path {
        items.push(item("copy file path", Some('y'), A::CopyPath(path.clone())));
    }
    if which.backlinks {
        items.push(item("backlinks", Some('b'), A::Backlinks(path)));
    }
    items
}

fn editor_edit_items(live: bool) -> Vec<MenuItem> {
    use MenuAction as A;
    vec![
        item("cut", Some('x'), A::Cut),
        item("copy", Some('c'), A::Copy),
        item("paste", Some('v'), A::Paste),
        item("select all", Some('a'), A::SelectAll),
        item("insert tag…", Some('#'), A::InsertTag),
        item(
            if live { "source mode" } else { "live preview" },
            Some('l'),
            A::TogglePreview,
        ),
    ]
}

fn tab_chrome_items(i: usize, pinned: bool) -> Vec<MenuItem> {
    use MenuAction as A;
    vec![
        item("close", Some('w'), A::CloseTab(i)),
        item("close others", None, A::CloseOthers(i)),
        item("close all", None, A::CloseAll),
        item(
            if pinned {
                "unpin (make preview)"
            } else {
                "pin"
            },
            Some('p'),
            A::TogglePin(i),
        ),
    ]
}

impl App {
    /// Build the right-click menu for whatever is under `pos`.
    pub(super) fn menu_at(&self, pos: Position) -> Vec<MenuItem> {
        use MenuAction as A;
        if let Some(&(i, _)) = self.hits.tabs.iter().find(|(_, r)| r.contains(pos)) {
            let tab = &self.tabs[i];
            let trash = self.tab_in_trash(i);
            let mut items = tab_chrome_items(i, tab.pinned);
            items.extend(note_items(tab.path.clone(), trash, NoteMenu::TAB));
            return items;
        }
        if let Some(i) = self.hits.tree_rows.iter().position(|r| r.contains(pos)) {
            return match self.tree_rows.get(self.tree_offset + i) {
                Some(TreeRow::Folder(f)) if self.is_root(&f.dir) => vec![
                    item(
                        "new note here",
                        Some('n'),
                        A::NewNoteIn(Some(f.dir.clone())),
                    ),
                    item("new notes…", Some('B'), A::NewNotes(Some(f.dir.clone()))),
                    item("new subfolder…", Some('N'), A::NewFolder(f.dir.clone())),
                    item("remove from notes-rs…", Some('D'), A::RemoveRoot(f.root)),
                    item(
                        if f.has_children {
                            "collapse / expand"
                        } else {
                            ""
                        },
                        Some(' '),
                        A::ToggleFold(self.tree_offset + i),
                    ),
                ],
                Some(TreeRow::Folder(f)) => vec![
                    item(
                        "new note here",
                        Some('n'),
                        A::NewNoteIn(Some(f.dir.clone())),
                    ),
                    item("new notes…", Some('B'), A::NewNotes(Some(f.dir.clone()))),
                    item("new subfolder…", Some('N'), A::NewFolder(f.dir.clone())),
                    item("rename…", Some('R'), A::RenameFolder(f.dir.clone())),
                    item("delete", Some('D'), A::DeleteFolder(f.dir.clone())),
                    item(
                        if f.has_children {
                            "collapse / expand"
                        } else {
                            ""
                        },
                        Some(' '),
                        A::ToggleFold(self.tree_offset + i),
                    ),
                ],
                Some(TreeRow::Tag(t)) => vec![
                    item(
                        &format!("new note with #{}", t.path),
                        Some('n'),
                        A::NewNoteTag(t.path.clone()),
                    ),
                    item(
                        if t.has_children {
                            "collapse / expand"
                        } else {
                            ""
                        },
                        Some(' '),
                        A::ToggleFold(self.tree_offset + i),
                    ),
                ],
                Some(TreeRow::All) => vec![item("new note", Some('n'), A::NewNoteIn(None))],
                _ => Vec::new(),
            };
        }
        if let Some(i) = self.hits.list_rows.iter().position(|r| r.contains(pos)) {
            let Some(&idx) = self.visible.get(self.list_offset + i) else {
                return Vec::new();
            };
            let path = self.active_notes()[idx].path.clone();
            if self.selected.len() > 1 && self.selected.contains(&path) {
                let n = self.selected.len();
                let only_trash = self
                    .selected
                    .iter()
                    .all(|p| self.store.trash.iter().any(|note| note.path == *p));
                let delete = if only_trash {
                    format!("delete {n} permanently")
                } else {
                    format!("trash {n}")
                };
                let mut items = vec![
                    item(&format!("move {n}"), Some('m'), A::MoveSelected),
                    item(&format!("duplicate {n}"), Some('u'), A::DuplicateSelected),
                    item(&format!("export {n}"), Some('e'), A::ExportSelected),
                    item(
                        &format!("copy {n} notes' contents"),
                        Some('c'),
                        A::CopyNotes(self.selected_in_order()),
                    ),
                    item(&delete, Some('d'), A::TrashSelected),
                ];
                items.push(item("clear selection", None, A::ClearSelection));
                return items;
            }
            let trash = self.filter == Filter::Trash;
            return note_items(path, trash, NoteMenu::LIST);
        }
        if self.hits.editor.contains(pos) && !self.tabs.is_empty() {
            let live = self.active_tab().is_some_and(|t| t.preview);
            let reading_only = self.tab_in_trash(self.active);
            let path = self.tabs[self.active].path.clone();
            let mut items = Vec::new();
            if !reading_only {
                items.extend(editor_edit_items(live));
            }
            items.extend(note_items(path, reading_only, NoteMenu::EDITOR));
            return items;
        }
        // Empty space: list body, tab bar, status bar.
        let mut items = vec![
            item("new note", Some('n'), A::NewNoteIn(None)),
            item("new notes…", Some('B'), A::NewNotes(None)),
        ];
        for (mode, key) in [
            (SortMode::Modified, '1'),
            (SortMode::Title, '2'),
            (SortMode::Created, '3'),
        ] {
            let mark = if self.sort == mode { "▎" } else { " " };
            items.push(item(
                &format!("{mark}sort by {}", mode.name()),
                Some(key),
                A::SortBy(mode),
            ));
        }
        items.push(item("settings", Some(','), A::Settings));
        items
    }

    pub(super) fn open_menu(&mut self, pos: Position) {
        let items: Vec<MenuItem> = self
            .menu_at(pos)
            .into_iter()
            .filter(|i| !i.label.is_empty())
            .collect();
        if items.is_empty() {
            self.overlay = Overlay::None;
            return;
        }
        self.popup = None;
        self.overlay = Overlay::Menu(Menu {
            items,
            sel: 0,
            at: pos,
        });
    }

    pub(super) fn run_menu(&mut self, action: MenuAction) {
        use MenuAction as A;
        self.overlay = Overlay::None;
        match action {
            A::OpenPinned(p) => {
                self.show_note(p, true);
                self.focus = Pane::Editor;
            }
            A::MoveNote(p) => self.open_picker_for(vec![p]),
            A::DuplicateNote(p) => self.duplicate_paths(vec![p]),
            A::MoveSelected => self.open_picker(),
            A::DuplicateSelected => self.duplicate_current(),
            A::ExportSelected => self.export_current(),
            A::TrashSelected => self.confirm_delete_selected(),
            A::ClearSelection => self.clear_selection(),
            A::NewNotes(d) => self.open_new_notes(d),
            A::TrashNote(p) => self.overlay = Overlay::Confirm(ConfirmAction::TrashNotes(vec![p])),
            A::RestoreNote(p) => {
                if let Some(t) = self.store.trash.iter().position(|n| n.path == p) {
                    match self.store.restore(t) {
                        Ok(()) => {
                            if let Some(i) = self.tabs.iter().position(|t| t.path == p) {
                                self.tabs[i].dirty = false;
                                self.close_tab(i);
                            }
                            self.refresh();
                            self.set_status(StatusKind::Info, "restored".into());
                        }
                        Err(e) => self.fail("restore", e),
                    }
                }
            }
            A::PurgeNote(p) => self.overlay = Overlay::Confirm(ConfirmAction::Purge(p)),
            A::CopyPath(p) => self.copy_to_clipboard(&p.display().to_string()),
            A::CopyNotes(paths) => self.copy_notes_contents(&paths),
            A::NewNoteIn(d) => self.new_note_in(d, None),
            A::NewNoteTag(t) => self.new_note_in(None, Some(t)),
            A::NewFolder(d) => self.prompt_new_folder(d),
            A::RenameFolder(d) => self.prompt_rename_folder(d),
            A::RenameNote(p) => self.prompt_rename_note(p),
            A::DeleteFolder(d) => self.confirm_delete_folder(d),
            A::RemoveRoot(i) => {
                if self.cfg.roots_fixed {
                    self.set_status(StatusKind::Info, "folders are fixed by --dir".into());
                } else if self.cfg.roots.len() <= 1 {
                    self.set_status(StatusKind::Info, "keep at least one folder".into());
                } else {
                    self.overlay = Overlay::Confirm(ConfirmAction::RemoveRoot(i));
                }
            }
            A::ToggleFold(i) => self.toggle_collapse(i),
            A::CloseTab(i) => self.close_tab(i),
            A::CloseOthers(i) => {
                let mut j = 0;
                while j < self.tabs.len() {
                    if j == i {
                        j += 1;
                    } else {
                        self.close_tab(j);
                        if j < i {
                            // `i` shifted left after removing an earlier tab.
                            return self.run_menu(A::CloseOthers(i - 1));
                        }
                    }
                }
            }
            A::CloseAll => {
                while !self.tabs.is_empty() {
                    self.close_tab(0);
                }
                if self.sidebar {
                    self.focus = Pane::List;
                }
            }
            A::TogglePin(i) => {
                // Only one preview tab may exist: unpinning pins any other preview tab.
                let make_preview = self.tabs.get(i).is_some_and(|t| t.pinned);
                if make_preview {
                    for t in &mut self.tabs {
                        t.pinned = true;
                    }
                }
                if let Some(t) = self.tabs.get_mut(i) {
                    t.pinned = !make_preview;
                }
                self.persist_session();
            }
            A::SelectAll => {
                self.focus = Pane::Editor;
                self.select_editor_all();
            }
            A::ReplaceNote(p) => {
                self.show_note(p, true);
                self.focus = Pane::Editor;
                self.open_replace_note();
            }
            A::Cut | A::Copy | A::Paste => {
                self.focus = Pane::Editor;
                let keys = self.keys;
                let whole = self.tabs.get(self.active).and_then(|tab| {
                    (matches!(action, A::Copy) && tab.editor.selection.is_none())
                        .then(|| tab.editor.lines.to_string())
                });
                if let Some(text) = whole {
                    self.copy_to_clipboard(&text);
                    self.set_status(StatusKind::Info, "note copied".into());
                    return;
                }
                let Some(tab) = self.tabs.get_mut(self.active) else {
                    return;
                };
                let has_sel = tab.editor.selection.is_some();
                let msg = match action {
                    A::Copy if has_sel => {
                        tab.editor.execute(CopySelection);
                        "copied to clipboard"
                    }
                    A::Copy => {
                        tab.editor.execute(CopyLine);
                        "line copied to clipboard"
                    }
                    // `DeleteSelection` copies the removed text itself.
                    A::Cut if has_sel => {
                        tab.editor.execute(DeleteSelection);
                        "cut to clipboard"
                    }
                    A::Cut => {
                        tab.editor.execute(CopyLine);
                        tab.editor.execute(DeleteLine(1));
                        "line cut to clipboard"
                    }
                    _ => {
                        tab.editor.execute(Paste);
                        ""
                    }
                };
                if keys == EditorKeys::Emacs {
                    tab.editor.mode = EditorMode::Insert;
                }
                self.after_edit();
                if !msg.is_empty() {
                    self.set_status(StatusKind::Info, msg.into());
                }
            }
            A::TogglePreview => {
                self.focus = Pane::Editor;
                self.toggle_preview();
            }
            A::Backlinks(p) => self.open_backlinks(p),
            A::InsertTag => {
                self.focus = Pane::Editor;
                if let Some(tab) = self.tabs.get_mut(self.active) {
                    tab.editor.mode = EditorMode::Insert;
                    tab.editor.execute(InsertChar('#'));
                }
                self.after_edit();
                self.recompute_popup();
            }
            A::SortBy(m) => {
                self.sort = m;
                self.refresh();
                self.persist_session();
            }
            A::Settings => self.open_settings(),
        }
    }

    pub(super) fn copy_to_clipboard(&mut self, text: &str) {
        if arboard::Clipboard::new()
            .and_then(|mut c| c.set_text(text.to_string()))
            .is_ok()
        {
            self.set_status(StatusKind::Info, "copied".into());
            return;
        }
        use std::io::Write;
        let encoded = base64(text.as_bytes());
        let mut out = std::io::stdout();
        match out
            .write_all(format!("\x1b]52;c;{encoded}\x07").as_bytes())
            .and_then(|()| out.flush())
        {
            Ok(()) => self.set_status(StatusKind::Info, "copied".into()),
            Err(e) => self.fail("copy", e),
        }
    }

    pub(super) fn menu_key(&mut self, k: KeyEvent, mut menu: Menu) {
        let n = menu.items.len();
        match k.code {
            KeyCode::Esc => self.overlay = Overlay::None,
            KeyCode::Enter => self.run_menu(menu.items[menu.sel].action.clone()),
            KeyCode::Char('j') | KeyCode::Down => {
                menu.sel = (menu.sel + 1) % n;
                self.overlay = Overlay::Menu(menu);
            }
            KeyCode::Char('k') | KeyCode::Up => {
                menu.sel = (menu.sel + n - 1) % n;
                self.overlay = Overlay::Menu(menu);
            }
            KeyCode::Char(c) => {
                if let Some(it) = menu.items.iter().find(|i| i.key == Some(c)) {
                    self.run_menu(it.action.clone());
                }
            }
            _ => {}
        }
    }
}
