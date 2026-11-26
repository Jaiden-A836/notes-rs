//! Keyboard routing by `App::layer`: overlay → settings → tag popup → global chords → pane.

use super::*;

impl App {
    pub(super) fn handle(&mut self, ev: Event) {
        match ev {
            Event::Key(k) if k.kind != KeyEventKind::Release => self.on_key(k),
            Event::Mouse(m) => self.on_mouse(m),
            // The settings page has no text field; a paste there must not reach the hidden editor.
            Event::Paste(_) if self.settings.is_some() => {}
            Event::Paste(text) => match &self.overlay {
                Overlay::Prompt(_) => {
                    self.query_handler.on_paste_event(text, &mut self.prompt);
                }
                Overlay::NewNotes(_) => self.new_notes_paste(text),
                Overlay::Picker(_) => {
                    self.query_handler
                        .on_paste_event(text, &mut self.picker_query);
                    self.refilter_picker();
                }
                Overlay::None if self.focus == Pane::Editor && !self.tab_in_trash(self.active) => {
                    if let Some(t) = self.tabs.get_mut(self.active) {
                        self.editor_handler.on_paste_event(text, &mut t.editor);
                        self.after_edit();
                        self.recompute_popup();
                    }
                }
                Overlay::None if self.search_active => {
                    self.query_handler.on_paste_event(text, &mut self.query);
                    self.on_query_changed();
                }
                _ => {}
            },
            _ => {}
        }
    }

    pub(super) fn on_key(&mut self, k: KeyEvent) {
        match self.layer() {
            Layer::Overlay => self.overlay_key(k),
            Layer::Settings => self.settings_key(k),
            Layer::Popup => {
                if !self.popup_key(k) {
                    self.main_key(k);
                }
            }
            Layer::Main => self.main_key(k),
        }
    }

    fn overlay_key(&mut self, k: KeyEvent) {
        if self.keymap.action(&k) == Some(keymap::Action::Quit) {
            self.quit = true;
            return;
        }
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        match self.overlay.clone() {
            Overlay::Confirm(action) => match k.code {
                KeyCode::Char('y') | KeyCode::Char('Y') | KeyCode::Enter => {
                    self.overlay = Overlay::None;
                    self.run_confirm(action);
                }
                KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc => {
                    self.overlay = Overlay::None;
                }
                _ => {}
            },
            Overlay::Prompt(kind) => {
                let replace = matches!(kind, PromptKind::ReplaceNote);
                let shift = k.modifiers.contains(KeyModifiers::SHIFT);
                // Replace: Enter submits (shift+enter = newline). Single-line: Enter submits.
                let submit = match k.code {
                    KeyCode::Enter if replace && !shift => true,
                    KeyCode::Enter if !replace => true,
                    KeyCode::Char('s' | 'S') if replace && ctrl => true,
                    _ => false,
                };
                match k.code {
                    KeyCode::Esc => self.dismiss_prompt(&kind),
                    KeyCode::Enter if replace && shift => {
                        let plain = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
                        self.query_handler
                            .on_event(Event::Key(plain), &mut self.prompt);
                    }
                    _ if submit => self.submit_prompt(kind),
                    _ => self.query_handler.on_event(Event::Key(k), &mut self.prompt),
                }
            }
            Overlay::NewNotes(batch) => self.new_notes_key(k, batch),
            Overlay::Picker(notes) => match (k.code, ctrl) {
                (KeyCode::Esc, _) => self.overlay = Overlay::None,
                (KeyCode::Enter, _) => self.submit_picker(notes),
                (KeyCode::Down, _) | (KeyCode::Char('j'), true) | (KeyCode::Char('n'), true) => {
                    self.picker_sel =
                        (self.picker_sel + 1).min(self.picker_rows.len().saturating_sub(1));
                }
                (KeyCode::Up, _) | (KeyCode::Char('k'), true) | (KeyCode::Char('p'), true) => {
                    self.picker_sel = self.picker_sel.saturating_sub(1);
                }
                _ => {
                    self.query_handler
                        .on_event(Event::Key(k), &mut self.picker_query);
                    self.refilter_picker();
                }
            },
            Overlay::Backlinks(_) => match (k.code, ctrl) {
                (KeyCode::Esc, _) => self.overlay = Overlay::None,
                (KeyCode::Enter, _) => self.open_backlink(self.backlink_sel),
                (KeyCode::Down, _) | (KeyCode::Char('j'), _) | (KeyCode::Char('n'), true) => {
                    self.backlink_sel =
                        (self.backlink_sel + 1).min(self.backlink_rows.len().saturating_sub(1));
                }
                (KeyCode::Up, _) | (KeyCode::Char('k'), _) | (KeyCode::Char('p'), true) => {
                    self.backlink_sel = self.backlink_sel.saturating_sub(1);
                }
                _ => {}
            },
            Overlay::Menu(menu) => self.menu_key(k, menu),
            Overlay::Browse => self.browser_key(k),
            Overlay::None => {}
        }
    }

    /// Completion popup keys; `true` when the key was consumed.
    fn popup_key(&mut self, k: KeyEvent) -> bool {
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        let n = self.popup.as_ref().map(|p| p.candidates.len()).unwrap_or(0);
        if matches!(k.code, KeyCode::Tab | KeyCode::Enter) && !k.modifiers.is_empty() {
            // `alt+enter` and friends belong to the editor, not the popup.
            return false;
        }
        match (k.code, ctrl) {
            (KeyCode::Esc, _) => {
                self.popup = None;
                true
            }
            (KeyCode::Down, _) | (KeyCode::Char('n'), true) => {
                if let Some(p) = &mut self.popup {
                    p.sel = (p.sel + 1) % n;
                }
                true
            }
            (KeyCode::Up, _) | (KeyCode::Char('p'), true) => {
                if let Some(p) = &mut self.popup {
                    p.sel = (p.sel + n - 1) % n;
                }
                true
            }
            (KeyCode::Tab, _) | (KeyCode::Enter, _) => {
                self.accept_popup(None);
                true
            }
            _ => false,
        }
    }

    /// Global chords, then the focused pane.
    fn main_key(&mut self, k: KeyEvent) {
        let in_editor = self.focus == Pane::Editor;
        if in_editor
            && matches!(k.code, KeyCode::Tab | KeyCode::BackTab)
            && self.indent_list(k.code == KeyCode::Tab)
        {
            return;
        }
        if k.code == KeyCode::Esc && self.drag.take().is_some() {
            self.set_status(StatusKind::Info, "drag cancelled".into());
            return;
        }
        if let Some(action) = self.keymap.action(&k) {
            self.run_action(action);
            return;
        }
        match k.code {
            KeyCode::Char('?') if !in_editor && !self.search_active => self.open_help(),
            KeyCode::Char(',') if !in_editor && !self.search_active => self.open_settings(),
            KeyCode::Char(c @ '1'..='9') if !in_editor && !self.search_active => {
                self.activate_tab(c as usize - '1' as usize);
            }
            _ => match self.focus {
                Pane::Editor => self.editor_key(k),
                Pane::List if self.search_active => self.search_key(k),
                Pane::List => self.list_key(k),
                Pane::Tree => self.tree_key(k),
            },
        }
    }

    /// Execute a global `keymap` action.
    pub(super) fn run_action(&mut self, action: keymap::Action) {
        use keymap::Action as A;
        match action {
            A::Quit => self.quit = true,
            A::NewNote => self.new_note(),
            A::TogglePreview => self.toggle_preview(),
            A::CloseTab => self.close_tab(self.active),
            A::NextTab => self.next_tab(),
            A::PrevTab => self.prev_tab(),
            A::ToggleSidebar => self.toggle_sidebar(),
            A::Help => self.open_help(),
            A::Settings => self.open_settings(),
            A::NextPane => self.cycle_focus(true),
            A::PrevPane => self.cycle_focus(false),
            A::Copy => self.copy_action(),
            A::Cut => self.cut_action(),
            A::Paste => self.paste_action(),
            A::SelectAll => self.select_all_action(),
            A::ReplaceNote => self.open_replace_note(),
            A::CopyPath => self.copy_current_path(),
            A::Doc => {}
        }
    }

    pub(super) fn editor_key(&mut self, k: KeyEvent) {
        if self.tabs.get(self.active).is_none() {
            if k.code == KeyCode::Esc {
                self.focus = Pane::List;
            }
            return;
        }
        if k.code == KeyCode::Enter && k.modifiers == KeyModifiers::ALT {
            self.follow_link_at_cursor();
            return;
        }
        if self.tab_in_trash(self.active) {
            self.preview_key(k);
            return;
        }
        if k.code == KeyCode::Esc {
            let mode = self.tabs[self.active].editor.mode;
            match self.keys {
                EditorKeys::Emacs if mode == EditorMode::Search => {
                    let cancel = KeyEvent::new(KeyCode::Char('g'), KeyModifiers::CONTROL);
                    let tab = &mut self.tabs[self.active];
                    self.editor_handler
                        .on_event(Event::Key(cancel), &mut tab.editor);
                }
                EditorKeys::Vim if mode != EditorMode::Normal => {
                    let tab = &mut self.tabs[self.active];
                    self.editor_handler.on_event(Event::Key(k), &mut tab.editor);
                }
                _ => self.focus = Pane::List,
            }
            return;
        }
        let insert = self.tabs[self.active].editor.mode == EditorMode::Insert;
        let plain = k.modifiers.is_empty();
        if insert && plain && k.code == KeyCode::Enter && self.continue_list() {
            return;
        }
        if k.code == KeyCode::Char('x') && k.modifiers == KeyModifiers::ALT {
            self.toggle_checkbox();
            return;
        }
        if self.shift_select(k) {
            return;
        }
        let keys = self.keys;
        let tab = &mut self.tabs[self.active];
        // Full-document selection: require an explicit confirm before wiping the note.
        let shift_only = k.modifiers.is_empty() || k.modifiers == KeyModifiers::SHIFT;
        let typing = shift_only && matches!(k.code, KeyCode::Char(_) | KeyCode::Enter);
        let wiping = typing || matches!(k.code, KeyCode::Backspace | KeyCode::Delete);
        if wiping && Self::selection_covers_note(&tab.editor) {
            self.overlay = Overlay::Confirm(ConfirmAction::ClearNoteBody);
            return;
        }
        // Emacs keys and Vim insert mode have no selection mode: a mouse or Shift+arrow
        // selection is deleted by Backspace/Delete or replaced by typed text, and dropped by
        // anything else.
        let plain_editing = keys == EditorKeys::Emacs || insert;
        if plain_editing && tab.editor.selection.is_some() {
            if typing || matches!(k.code, KeyCode::Backspace | KeyCode::Delete) {
                tab.editor.execute(DeleteSelection);
                if !typing {
                    self.after_edit();
                    return;
                }
            } else {
                tab.editor.selection = None;
            }
        }
        self.editor_handler.on_event(Event::Key(k), &mut tab.editor);
        self.after_edit();
        self.recompute_popup();
    }

    /// `Enter` inside a list item: continue the list (or leave it when the item is empty).
    /// Returns `false` when the line is not a list item so the key is forwarded as usual.
    fn continue_list(&mut self) -> bool {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return false;
        };
        let row = tab.editor.cursor.row;
        let col = tab.editor.cursor.col;
        let Some(line) = tab.editor.lines.get(RowIndex::new(row)).cloned() else {
            return false;
        };
        let Some(item) = markdown::list_line(&line) else {
            return false;
        };
        if col < item.text_start {
            return false;
        }
        if line.len() == item.text_start {
            // Empty item: drop the marker and stay on the (now blank) line.
            if let Some(l) = tab.editor.lines.get_mut(RowIndex::new(row)) {
                l.clear();
            }
            tab.editor.cursor.col = 0;
        } else {
            let marker = markdown::next_marker(&item);
            self.editor_handler
                .on_event(Event::Key(KeyEvent::from(KeyCode::Enter)), &mut tab.editor);
            for c in marker.chars() {
                tab.editor.execute(InsertChar(c));
            }
        }
        self.after_edit();
        true
    }

    /// `Tab` / `Shift+Tab` on a list item: nest / un-nest by two spaces.
    /// Returns `false` when the cursor line is not a list item.
    fn indent_list(&mut self, deeper: bool) -> bool {
        if self.tab_in_trash(self.active) {
            return false;
        }
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return false;
        };
        if tab.editor.mode != EditorMode::Insert {
            return false;
        }
        let row = tab.editor.cursor.row;
        let Some(line) = tab.editor.lines.get_mut(RowIndex::new(row)) else {
            return false;
        };
        if markdown::list_line(line).is_none() {
            return false;
        }
        if deeper {
            line.insert(0, ' ');
            line.insert(0, ' ');
            tab.editor.cursor.col += 2;
        } else {
            let strip = line.iter().take(2).take_while(|c| **c == ' ').count();
            if strip == 0 {
                return true;
            }
            line.drain(..strip);
            tab.editor.cursor.col = tab.editor.cursor.col.saturating_sub(strip);
        }
        self.after_edit();
        true
    }

    /// Toggle `[ ]` ↔ `[x]` on the cursor line.
    pub(super) fn toggle_checkbox(&mut self) {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        let row = tab.editor.cursor.row;
        let Some(line) = tab.editor.lines.get_mut(RowIndex::new(row)) else {
            return;
        };
        let Some(item) = markdown::list_line(line) else {
            return;
        };
        let Some(b) = item.checkbox else { return };
        line[b + 1] = if item.done { ' ' } else { 'x' };
        self.after_edit();
    }

    pub(super) fn preview_key(&mut self, k: KeyEvent) {
        let g = std::mem::take(&mut self.pending_g);
        match k.code {
            KeyCode::Char('j') | KeyCode::Down => self.scroll_preview(1),
            KeyCode::Char('k') | KeyCode::Up => self.scroll_preview(-1),
            KeyCode::PageDown => self.scroll_preview(10),
            KeyCode::PageUp => self.scroll_preview(-10),
            KeyCode::Char('g') if g => self.scroll_preview(i32::MIN / 2),
            KeyCode::Char('g') => self.pending_g = true,
            KeyCode::Char('G') => self.scroll_preview(i32::MAX / 2),
            KeyCode::Esc => self.focus = Pane::List,
            _ => {}
        }
    }

    pub(super) fn search_key(&mut self, k: KeyEvent) {
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        match (k.code, ctrl) {
            (KeyCode::Esc, _) => {
                if !self.selected.is_empty() {
                    self.clear_selection();
                    return;
                }
                self.query = single_line("");
                self.search_active = false;
                self.on_query_changed();
            }
            (KeyCode::Enter, _) => self.search_active = false,
            (KeyCode::Down, _) | (KeyCode::Char('j'), true) => self.move_list(1),
            (KeyCode::Up, _) | (KeyCode::Char('k'), true) => self.move_list(-1),
            _ => {
                self.query_handler.on_event(Event::Key(k), &mut self.query);
                self.on_query_changed();
            }
        }
    }

    pub(super) fn on_query_changed(&mut self) {
        self.list_sel = 0;
        self.list_offset = 0;
        self.list_pinned = true;
        self.refresh();
        self.list_sel = 0;
        self.sel_anchor = 0;
    }

    pub(super) fn list_key(&mut self, k: KeyEvent) {
        let g = std::mem::take(&mut self.pending_g);
        if let Some((delta, extend)) = list_step(&k) {
            if extend {
                self.extend_list(delta);
            } else {
                self.move_list(delta);
                self.sel_anchor = self.list_sel;
            }
            return;
        }
        match k.code {
            KeyCode::Char('g') if g => {
                self.select_list(0);
                self.sel_anchor = self.list_sel;
            }
            KeyCode::Char('g') => self.pending_g = true,
            KeyCode::Char('G') => {
                self.select_list(usize::MAX);
                self.sel_anchor = self.list_sel;
            }
            KeyCode::Enter | KeyCode::Char('l') | KeyCode::Right => {
                if !self.visible.is_empty() {
                    self.select_list(self.list_sel);
                    self.pin_active();
                    self.focus = Pane::Editor;
                }
            }
            KeyCode::Char('h') | KeyCode::Left => self.focus = Pane::Tree,
            KeyCode::Char('/') => self.search_active = true,
            KeyCode::Esc => self.clear_selection(),
            KeyCode::Char('d') => self.confirm_delete_selected(),
            KeyCode::Char('u') => self.undo_trash(),
            KeyCode::Char('r') => self.restore_selected(),
            KeyCode::Char('R') => {
                if let Some(path) = self.path_at(self.list_sel) {
                    self.prompt_rename_note(path);
                }
            }
            KeyCode::Char('m') => self.open_picker(),
            KeyCode::Char('y') => self.duplicate_current(),
            KeyCode::Char('e') => self.export_current(),
            KeyCode::Char('N') => self.open_new_notes(None),
            KeyCode::Char('s') => self.cycle_sort(),
            KeyCode::Char('q') => self.quit = true,
            _ => {}
        }
    }

    fn copy_action(&mut self) {
        if self.search_active && self.focus == Pane::List {
            let text = self.query_text();
            if !text.is_empty() {
                self.copy_to_clipboard(&text);
            }
            return;
        }
        if self.focus == Pane::Editor {
            self.editor_clipboard(menu::MenuAction::Copy);
            return;
        }
        let paths = self.paths_or_cursor();
        self.copy_notes_contents(&paths);
    }

    /// Clipboard text for a note: open-tab buffer when present, else the store body.
    pub(super) fn note_contents(&self, path: &Path) -> Option<String> {
        if let Some(tab) = self.tabs.iter().find(|t| t.path == path) {
            return Some(tab.editor.lines.to_string());
        }
        self.note_by_path(path).map(|(n, _)| n.text.clone())
    }

    pub(super) fn copy_notes_contents(&mut self, paths: &[PathBuf]) {
        let bodies: Vec<String> = paths.iter().filter_map(|p| self.note_contents(p)).collect();
        if bodies.is_empty() {
            return;
        }
        let text = bodies.join("\n\n");
        self.copy_to_clipboard(&text);
        if bodies.len() == 1 {
            self.set_status(StatusKind::Info, "note copied".into());
        }
    }

    fn cut_action(&mut self) {
        if self.focus == Pane::Editor {
            self.editor_clipboard(menu::MenuAction::Cut);
        }
    }

    fn paste_action(&mut self) {
        if self.search_active && self.focus == Pane::List {
            if let Some(text) = menu::clipboard_text() {
                self.query_handler.on_paste_event(text, &mut self.query);
                self.on_query_changed();
            }
            return;
        }
        if self.focus == Pane::Editor {
            self.editor_clipboard(menu::MenuAction::Paste);
        }
    }

    fn select_all_action(&mut self) {
        if self.focus == Pane::Editor {
            self.select_editor_all();
            return;
        }
        self.select_all_visible();
    }

    /// Select every character of the open note. Does not copy; use ctrl+c or drag-select.
    pub(super) fn select_editor_all(&mut self) {
        if self.tab_in_trash(self.active) {
            return;
        }
        self.editor_text_drag = false;
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        let last_row = tab.editor.lines.len().saturating_sub(1);
        let last_col = tab
            .editor
            .lines
            .len_col(last_row)
            .unwrap_or(0)
            .saturating_sub(1);
        tab.editor.selection = Some(edtui::Selection::new(
            Index2::new(0, 0),
            Index2::new(last_row, last_col),
        ));
        tab.editor.cursor = Index2::new(last_row, last_col);
        self.set_status(
            StatusKind::Info,
            "all text selected · typing needs confirm · ctrl+alt+r / F4 replaces safely".into(),
        );
    }

    /// `Shift+←/→/↑/↓`: move the cursor and grow or shrink the selection from a fixed anchor,
    /// the way a standard text field does. Under Vim keys a selection made from normal mode
    /// enters visual mode so `y`/`d`/`Esc` act on it. Search mode keeps its own keys.
    /// Returns `false` when the key is not a Shift+arrow so it is forwarded as usual.
    fn shift_select(&mut self, k: KeyEvent) -> bool {
        let arrow = matches!(
            k.code,
            KeyCode::Left | KeyCode::Right | KeyCode::Up | KeyCode::Down
        );
        if !arrow || k.modifiers != KeyModifiers::SHIFT {
            return false;
        }
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return false;
        };
        let editor = &mut tab.editor;
        if editor.mode == EditorMode::Search {
            return false;
        }
        let anchor = match &editor.selection {
            Some(sel) => sel.anchor.unwrap_or(sel.start),
            None => editor.cursor,
        };
        let cursor = step_cursor(&editor.lines, editor.cursor, k.code);
        editor.cursor = cursor;
        editor.selection = span_selection(&editor.lines, anchor, cursor);
        if self.keys == EditorKeys::Vim {
            editor.mode = match (editor.mode, editor.selection.is_some()) {
                (EditorMode::Normal, true) => EditorMode::Visual,
                (EditorMode::Visual, false) => EditorMode::Normal,
                (mode, _) => mode,
            };
        }
        self.editor_text_drag = false;
        true
    }

    /// True when the editor selection spans the whole buffer.
    pub(super) fn selection_covers_note(editor: &EditorState) -> bool {
        let Some(sel) = editor.selection.as_ref() else {
            return false;
        };
        let last_row = editor.lines.len().saturating_sub(1);
        let last_col = editor
            .lines
            .len_col(last_row)
            .unwrap_or(0)
            .saturating_sub(1);
        sel.start() == Index2::new(0, 0) && sel.end() == Index2::new(last_row, last_col)
    }

    /// Open the replace-all prompt for the active editable note.
    pub(super) fn open_replace_note(&mut self) {
        if self.focus != Pane::Editor || self.tabs.is_empty() || self.tab_in_trash(self.active) {
            self.set_status(
                StatusKind::Info,
                "open a note in the editor to replace its text".into(),
            );
            return;
        }
        self.prompt = multi_line("");
        self.overlay = Overlay::Prompt(PromptKind::ReplaceNote);
    }

    /// Replace the active note body, keeping one undo snapshot.
    pub(super) fn apply_note_body(&mut self, text: &str) {
        if self.tab_in_trash(self.active) {
            return;
        }
        let mode = self.cfg.editor.highlight;
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        let live = tab.preview;
        tab.editor.capture();
        Self::set_lines(&mut tab.editor, text, mode, live);
        tab.editor.cursor = Index2::new(0, 0);
        self.after_edit();
        self.set_status(
            StatusKind::Info,
            "note text replaced · ctrl+z undoes".into(),
        );
    }

    fn copy_current_path(&mut self) {
        if let Some(p) = self.paths_or_cursor().first() {
            self.copy_to_clipboard(&p.display().to_string());
        }
    }

    fn editor_clipboard(&mut self, action: menu::MenuAction) {
        self.focus = Pane::Editor;
        self.run_menu(action);
    }

    pub(super) fn tree_key(&mut self, k: KeyEvent) {
        match k.code {
            KeyCode::Char('j') | KeyCode::Down => self.move_tree(1),
            KeyCode::Char('k') | KeyCode::Up => self.move_tree(-1),
            KeyCode::Enter | KeyCode::Char('l') | KeyCode::Right => {
                self.apply_tree(self.tree_sel, true)
            }
            KeyCode::Char(' ') => self.toggle_collapse(self.tree_sel),
            KeyCode::Char('N') => {
                if let Some(d) = self.tree_folder() {
                    self.prompt_new_folder(d);
                }
            }
            KeyCode::Char('R') => {
                if let Some(d) = self.tree_folder() {
                    self.prompt_rename_folder(d);
                }
            }
            KeyCode::Char('D') => {
                if let Some(d) = self.tree_folder() {
                    self.confirm_delete_folder(d);
                }
            }
            KeyCode::Char('h') | KeyCode::Left => self.focus = Pane::Editor,
            KeyCode::Esc => self.focus = Pane::List,
            KeyCode::Char('/') => {
                self.search_active = true;
                self.focus = Pane::List;
            }
            KeyCode::Char('u') => self.undo_trash(),
            KeyCode::Char('q') => self.quit = true,
            _ => {}
        }
    }
}

/// List cursor motion. `J`/`K` extend the selection when a terminal drops the Shift flag.
fn list_step(k: &KeyEvent) -> Option<(isize, bool)> {
    let shift = k.modifiers.contains(KeyModifiers::SHIFT);
    match k.code {
        KeyCode::Down => Some((1, shift)),
        KeyCode::Up => Some((-1, shift)),
        KeyCode::Char('j') => Some((1, shift)),
        KeyCode::Char('k') => Some((-1, shift)),
        KeyCode::Char('J') => Some((1, true)),
        KeyCode::Char('K') => Some((-1, true)),
        KeyCode::PageDown => Some((10, shift)),
        KeyCode::PageUp => Some((-10, shift)),
        _ => None,
    }
}

/// Cursor after one Shift+arrow step. The cursor sits between characters, so it may rest at
/// a line's end; Left/Right wrap across line breaks and Up/Down past the edge go to the
/// start or end of the note.
fn step_cursor(lines: &Lines, at: Index2, code: KeyCode) -> Index2 {
    let last_row = lines.len().saturating_sub(1);
    let row_len = |row: usize| lines.len_col(row).unwrap_or(0);
    let row = at.row.min(last_row);
    let col = at.col.min(row_len(row));
    match code {
        KeyCode::Left if col > 0 => Index2::new(row, col - 1),
        KeyCode::Left if row > 0 => Index2::new(row - 1, row_len(row - 1)),
        KeyCode::Right if col < row_len(row) => Index2::new(row, col + 1),
        KeyCode::Right if row < last_row => Index2::new(row + 1, 0),
        KeyCode::Up if row > 0 => Index2::new(row - 1, col.min(row_len(row - 1))),
        KeyCode::Up => Index2::new(0, 0),
        KeyCode::Down if row < last_row => Index2::new(row + 1, col.min(row_len(row + 1))),
        KeyCode::Down => Index2::new(last_row, row_len(last_row)),
        _ => Index2::new(row, col),
    }
}

/// Selection covering the characters between `anchor` and `cursor`, or `None` when they
/// meet. edtui ranges include their end, so the end is pulled back one character; a column
/// equal to the line length stands for that line's break. The anchor is kept so later steps
/// grow or shrink from the same place.
fn span_selection(lines: &Lines, anchor: Index2, cursor: Index2) -> Option<edtui::Selection> {
    let (lo, hi) = match anchor.partial_cmp(&cursor)? {
        std::cmp::Ordering::Equal => return None,
        std::cmp::Ordering::Less => (anchor, cursor),
        std::cmp::Ordering::Greater => (cursor, anchor),
    };
    let end = if hi.col > 0 {
        Index2::new(hi.row, hi.col - 1)
    } else {
        let row = hi.row - 1;
        Index2::new(row, lines.len_col(row).unwrap_or(0))
    };
    let mut sel = edtui::Selection::new(lo, end);
    sel.anchor = Some(anchor);
    Some(sel)
}
