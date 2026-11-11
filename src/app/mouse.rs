//! Mouse routing and hit-testing against `Hits`.

use std::path::PathBuf;

use ratatui::layout::Rect;

use super::*;

#[derive(Debug, Clone, PartialEq, Eq)]
enum DropTarget {
    Folder(PathBuf),
    Trash,
}

/// What a left click landed on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    PopupRow(usize),
    Tab(usize),
    TabClose,
    TabNew,
    PanelSwitch,
    StatusKeys,
    StatusHelp,
    StatusQuit,
    StatusSort,
    StatusFilter,
    StatusBacklinks,
    SettingsLink,
    TreeHeader,
    Tree,
    Search,
    ListRow(usize),
    Batch(BatchOp),
    Editor,
}

impl App {
    pub(super) fn on_mouse(&mut self, m: MouseEvent) {
        let pos = Position::new(m.column, m.row);
        let down = matches!(m.kind, MouseEventKind::Down(MouseButton::Left));
        match self.layer() {
            Layer::Overlay => return self.overlay_mouse(m, pos, down),
            Layer::Settings => {
                if down {
                    self.settings_click(pos);
                }
                return;
            }
            // Popup rows are hit-tested as `Target::PopupRow` in the main path.
            Layer::Popup | Layer::Main => {}
        }

        if matches!(m.kind, MouseEventKind::Down(MouseButton::Right)) {
            self.open_menu(pos);
            return;
        }

        let in_editor = self.hits.editor.contains(pos);
        let in_preview = self.hits.preview.contains(pos);
        let reading_only = self.tab_in_trash(self.active);
        if down && self.hits.separator.contains(pos) {
            // The sidebar starts `sidebar_width` columns left of the separator line.
            let start =
                (self.hits.separator.x + 1).saturating_sub(self.cfg.appearance.sidebar_width);
            self.sidebar_drag = Some(start);
            return;
        }
        if let Some(start) = self.sidebar_drag {
            match m.kind {
                MouseEventKind::Drag(MouseButton::Left) => {
                    self.cfg.appearance.sidebar_width = m.column.saturating_sub(start).clamp(
                        *config::SIDEBAR_WIDTH_RANGE.start(),
                        *config::SIDEBAR_WIDTH_RANGE.end(),
                    );
                }
                MouseEventKind::Up(MouseButton::Left) => {
                    self.sidebar_drag = None;
                    if let Err(e) = config::save(&self.cfg) {
                        self.fail("config save", e);
                    }
                }
                _ => {}
            }
            return;
        }
        if let Some(drag) = self.drag.as_mut() {
            drag.pos = pos;
        }
        if self.handle_item_drag(m, pos) {
            return;
        }
        match m.kind {
            // Horizontal scroll (trackpad / tilt wheel) over the tab strip.
            MouseEventKind::ScrollRight if self.hits.tabs_bar.contains(pos) => {
                self.scroll_tabs(1);
            }
            MouseEventKind::ScrollLeft if self.hits.tabs_bar.contains(pos) => {
                self.scroll_tabs(-1);
            }
            // Shift+vertical wheel is the usual mouse stand-in for horizontal scroll.
            MouseEventKind::ScrollDown
                if self.hits.tabs_bar.contains(pos)
                    && m.modifiers.contains(KeyModifiers::SHIFT) =>
            {
                self.scroll_tabs(1);
            }
            MouseEventKind::ScrollUp
                if self.hits.tabs_bar.contains(pos)
                    && m.modifiers.contains(KeyModifiers::SHIFT) =>
            {
                self.scroll_tabs(-1);
            }
            MouseEventKind::ScrollDown | MouseEventKind::ScrollUp => {
                let dir: isize = if m.kind == MouseEventKind::ScrollDown {
                    1
                } else {
                    -1
                };
                if self.hits.list.contains(pos) {
                    self.scroll_list(dir * WHEEL_STEP as isize);
                } else if self.hits.tree.contains(pos) {
                    self.scroll_tree(dir * WHEEL_STEP as isize);
                } else if in_preview || (reading_only && in_editor) {
                    self.scroll_preview(dir as i32 * WHEEL_STEP as i32);
                } else if in_editor && let Some(t) = self.tabs.get_mut(self.active) {
                    self.editor_handler.on_event(Event::Mouse(m), &mut t.editor);
                }
            }
            MouseEventKind::Down(MouseButton::Left) => match self.click_target(pos) {
                Some(Target::PopupRow(i)) => self.accept_popup(Some(i)),
                Some(Target::Tab(i)) => self.activate_tab(i),
                Some(Target::TabClose) => self.close_tab(self.active),
                Some(Target::TabNew) => self.new_note(),
                Some(Target::PanelSwitch) => self.toggle_sidebar(),
                Some(Target::StatusKeys) => self.toggle_editor_keys(),
                Some(Target::StatusHelp) => self.open_help(),
                Some(Target::StatusQuit) => self.quit = true,
                Some(Target::StatusSort) => self.cycle_sort(),
                Some(Target::StatusFilter) => self.reveal_filter(),
                Some(Target::StatusBacklinks) => {
                    if let Some(p) = self.active_tab().map(|t| t.path.clone()) {
                        self.open_backlinks(p);
                    }
                }
                Some(Target::SettingsLink) => self.open_settings(),
                Some(Target::TreeHeader) => {
                    self.tree_folded = !self.tree_folded;
                    self.persist_session();
                }
                Some(Target::Tree) => self.tree_click(pos),
                Some(Target::Search) => {
                    self.search_active = true;
                    self.focus = Pane::List;
                }
                Some(Target::ListRow(i)) => {
                    self.search_active = false;
                    self.focus = Pane::List;
                    let row = self.list_offset + i;
                    let toggle = m.modifiers.contains(KeyModifiers::CONTROL)
                        || m.modifiers.contains(KeyModifiers::SUPER)
                        || m.modifiers.contains(KeyModifiers::META);
                    let shift = m.modifiers.contains(KeyModifiers::SHIFT);
                    if toggle && shift {
                        self.replace_range(row, true);
                        return;
                    }
                    if toggle {
                        self.toggle_selected(row);
                        return;
                    }
                    if shift {
                        self.extend_to(row);
                        return;
                    }
                    self.clear_selection();
                    self.sel_anchor = row;
                    self.select_list(row);
                    // Double-click pins the tab and focuses the editor.
                    let now = Instant::now();
                    let double = self
                        .last_click
                        .is_some_and(|(r, t)| r == row && now.duration_since(t) < DOUBLE_CLICK);
                    self.last_click = Some((row, now));
                    if double || (self.layout == Layout::Narrow && !self.tabs.is_empty()) {
                        if double {
                            self.pin_active();
                        }
                        self.focus = Pane::Editor;
                    } else {
                        self.begin_drag(pos);
                    }
                }
                Some(Target::Batch(op)) => self.run_batch(op),
                Some(Target::Editor) => {
                    self.focus = Pane::Editor;
                    self.search_active = false;
                    self.popup = None;
                    if !reading_only && self.active < self.tabs.len() {
                        self.editor_mouse(m);
                        // Re-conceal live preview after the cursor moves by click.
                        if self.tabs[self.active].preview {
                            let mode = self.cfg.editor.highlight;
                            markdown::refresh(&mut self.tabs[self.active].editor, mode, true);
                        }
                        let t = &mut self.tabs[self.active];
                        let cur = t.editor.cursor;
                        let line = t.editor.lines.get(RowIndex::new(cur.row)).cloned();
                        // Clicking inside `[ ]` / `[x]` toggles the task.
                        let on_box = line
                            .as_deref()
                            .and_then(markdown::list_line)
                            .and_then(|it| it.checkbox)
                            .is_some_and(|b| (b..b + 3).contains(&cur.col));
                        // Ctrl+click: `[[link]]` opens the note, `#tag` filters the list.
                        let ctrl = m.modifiers.contains(KeyModifiers::CONTROL);
                        let link = ctrl
                            .then(|| line.as_deref().and_then(|l| markdown::link_at(l, cur.col)))
                            .flatten();
                        let tag = ctrl
                            .then(|| line.as_deref().and_then(|l| markdown::tag_at(l, cur.col)))
                            .flatten();
                        if on_box {
                            self.toggle_checkbox();
                        }
                        if let Some(t) = link {
                            let from = self.tabs[self.active].path.clone();
                            self.open_link(&t, &from);
                        } else if let Some(tag) = tag {
                            self.filter_by_tag(&tag);
                        }
                    }
                }
                None => {}
            },
            MouseEventKind::Drag(MouseButton::Left) | MouseEventKind::Up(MouseButton::Left)
                if self.focus == Pane::Editor && !reading_only && !self.tabs.is_empty() =>
            {
                self.editor_mouse(m);
            }
            _ => {}
        }
    }

    /// Forward a mouse event to the active editor. edtui enters `Visual` on drag (re-entering
    /// it would restart the selection, so it stays until the button is released) and falls
    /// back to `Normal` on the next click. The emacs keymap has no bindings in either mode,
    /// so under emacs keys the editor is put back into `Insert` on click and on release.
    /// Drag-highlights copy on release; keyboard select-all does not.
    fn editor_mouse(&mut self, m: MouseEvent) {
        let keys = self.keys;
        match m.kind {
            MouseEventKind::Down(MouseButton::Left) => self.editor_text_drag = false,
            MouseEventKind::Drag(MouseButton::Left) => self.editor_text_drag = true,
            _ => {}
        }
        let dragged = self.editor_text_drag;
        let Some(t) = self.tabs.get_mut(self.active) else {
            return;
        };
        self.editor_handler.on_event(Event::Mouse(m), &mut t.editor);
        let mut copied = false;
        match m.kind {
            MouseEventKind::Up(MouseButton::Left) => {
                if dragged && let Some(sel) = t.editor.selection.clone() {
                    t.editor.execute(CopySelection);
                    t.editor.selection = Some(sel);
                    copied = true;
                }
                if keys == EditorKeys::Emacs {
                    t.editor.mode = EditorMode::Insert;
                }
            }
            MouseEventKind::Down(MouseButton::Left) if keys == EditorKeys::Emacs => {
                t.editor.mode = EditorMode::Insert;
            }
            _ => {}
        }
        if matches!(m.kind, MouseEventKind::Up(MouseButton::Left)) {
            self.editor_text_drag = false;
        }
        if copied {
            self.set_status(StatusKind::Info, "copied to clipboard".into());
        }
    }

    fn overlay_mouse(&mut self, m: MouseEvent, pos: Position, down: bool) {
        match self.overlay.clone() {
            Overlay::Confirm(action) => {
                if down {
                    // Row 0 is `yes`, row 1 is `no`; click outside cancels.
                    match self.hits.overlay_row(pos) {
                        Some(0) => {
                            self.overlay = Overlay::None;
                            self.run_confirm(action);
                        }
                        Some(1) => self.overlay = Overlay::None,
                        _ if !self.hits.overlay.contains(pos) => self.overlay = Overlay::None,
                        _ => {}
                    }
                }
            }
            Overlay::Prompt(kind) => {
                if !down {
                    return;
                }
                // Row 0 is ok/replace/create, row 1 is cancel.
                match self.hits.overlay_row(pos) {
                    Some(0) => self.submit_prompt(kind),
                    Some(1) => self.dismiss_prompt(&kind),
                    _ if !self.hits.overlay.contains(pos) => self.dismiss_prompt(&kind),
                    _ => {}
                }
            }
            Overlay::Picker(notes) => {
                if !down {
                    return;
                }
                if let Some(i) = self.hits.overlay_row(pos) {
                    if self.picker_sel == i {
                        self.submit_picker(notes);
                    } else {
                        self.picker_sel = i;
                    }
                } else if !self.hits.overlay.contains(pos) {
                    self.overlay = Overlay::None;
                }
            }
            Overlay::Backlinks(_) => {
                if !down {
                    return;
                }
                if let Some(i) = self.hits.overlay_row(pos) {
                    self.open_backlink(i);
                } else if !self.hits.overlay.contains(pos) {
                    self.overlay = Overlay::None;
                }
            }
            Overlay::Menu(menu) => match m.kind {
                MouseEventKind::Down(MouseButton::Left) => {
                    if let Some(i) = self.hits.overlay_row(pos) {
                        self.run_menu(menu.items[i].action.clone());
                    } else {
                        self.overlay = Overlay::None;
                    }
                }
                MouseEventKind::Down(MouseButton::Right) => {
                    self.overlay = Overlay::None;
                    self.open_menu(pos);
                }
                MouseEventKind::Moved => {
                    if let Some(i) = self.hits.overlay_row(pos) {
                        let mut menu = menu;
                        menu.sel = i;
                        self.overlay = Overlay::Menu(menu);
                    }
                }
                _ => {}
            },
            Overlay::Browse => self.browser_mouse(m, pos),
            Overlay::NewNotes(batch) => {
                if !down {
                    return;
                }
                match self.hits.overlay_row(pos) {
                    Some(NEW_NOTES_CREATE) => self.submit_new_notes(batch),
                    Some(NEW_NOTES_CANCEL) => self.overlay = Overlay::None,
                    Some(NEW_NOTES_ADD) => self.new_notes_add_row(batch),
                    Some(i) if i < batch.rows.len() => {
                        let mut batch = batch;
                        batch.focus_row(i);
                        self.overlay = Overlay::NewNotes(batch);
                    }
                    _ if !self.hits.overlay.contains(pos) => self.overlay = Overlay::None,
                    _ => {}
                }
            }
            Overlay::None => {}
        }
    }

    /// Resolve a left click against the rects of the last frame, top-most first.
    fn click_target(&self, pos: Position) -> Option<Target> {
        let h = &self.hits;
        let row = |rects: &[Rect]| rects.iter().position(|r| r.contains(pos));
        if let Some(i) = row(&h.popup_rows) {
            return Some(Target::PopupRow(i));
        }
        if let Some(&(i, r)) = h.tab_overflow_left.as_ref()
            && r.contains(pos)
        {
            return Some(Target::Tab(i));
        }
        if let Some(&(i, r)) = h.tab_overflow_right.as_ref()
            && r.contains(pos)
        {
            return Some(Target::Tab(i));
        }
        if let Some(&(i, _)) = h.tabs.iter().find(|(_, r)| r.contains(pos)) {
            return Some(Target::Tab(i));
        }
        let flat: [(Rect, Target); 12] = [
            (h.tab_close, Target::TabClose),
            (h.tab_new, Target::TabNew),
            (h.sidebar_toggle, Target::PanelSwitch),
            (h.status_keys, Target::StatusKeys),
            (h.status_help, Target::StatusHelp),
            (h.status_quit, Target::StatusQuit),
            (h.status_sort, Target::StatusSort),
            (h.status_filter, Target::StatusFilter),
            (h.status_backlinks, Target::StatusBacklinks),
            (h.settings_link, Target::SettingsLink),
            (h.tree_header, Target::TreeHeader),
            (h.search, Target::Search),
        ];
        if let Some((_, t)) = flat.into_iter().find(|(r, _)| r.contains(pos)) {
            return Some(t);
        }
        if h.tree.contains(pos) {
            return Some(Target::Tree);
        }
        if let Some((op, _)) = h.batch_ops.iter().find(|(_, r)| r.contains(pos)) {
            return Some(Target::Batch(*op));
        }
        if h.list.contains(pos) {
            return row(&h.list_rows).map(Target::ListRow);
        }
        if h.editor.contains(pos) && !self.tabs.is_empty() {
            return Some(Target::Editor);
        }
        None
    }

    /// Show the sidebar and put the tree cursor on the current filter.
    fn reveal_filter(&mut self) {
        if !self.sidebar {
            self.toggle_sidebar();
        }
        self.focus = Pane::Tree;
        if let Some(i) = self
            .tree_rows
            .iter()
            .position(|r| r.filter().as_ref() == Some(&self.filter))
        {
            self.tree_sel = i;
            self.tree_pinned = true;
        }
    }
    pub(super) fn tree_click(&mut self, pos: Position) {
        let Some(i) = self.hits.tree_rows.iter().position(|r| r.contains(pos)) else {
            return;
        };
        let i = self.tree_offset + i;
        let Some(row) = self.tree_rows.get(i) else {
            return;
        };
        let glyph = match row {
            TreeRow::Folder(f) if f.has_children => Some(ui::tree_glyph_x(self.hits.tree, f.depth)),
            TreeRow::Tag(t) if t.has_children => Some(ui::tree_glyph_x(self.hits.tree, t.depth)),
            _ => None,
        };
        if !row.selectable() {
            return;
        }
        self.focus = Pane::Tree;
        self.search_active = false;
        if glyph == Some(pos.x) {
            self.tree_sel = i;
            self.tree_pinned = true;
            self.toggle_collapse(i);
        } else {
            self.apply_tree(i, false);
        }
    }

    pub fn drop_ok(&self) -> bool {
        let Some(drag) = self.drag.as_ref().filter(|d| d.active) else {
            return false;
        };
        match self.drop_target_at(drag.pos) {
            Some(DropTarget::Folder(p)) => dest_allowed(&drag.sources, &p),
            Some(DropTarget::Trash) => true,
            None => false,
        }
    }

    fn drop_target_at(&self, pos: Position) -> Option<DropTarget> {
        let i = self.hits.tree_rows.iter().position(|r| r.contains(pos))?;
        let i = self.tree_offset + i;
        match self.tree_rows.get(i) {
            Some(TreeRow::Folder(f)) => Some(DropTarget::Folder(f.dir.clone())),
            Some(TreeRow::Trash) => Some(DropTarget::Trash),
            _ => None,
        }
    }

    fn handle_item_drag(&mut self, m: MouseEvent, pos: Position) -> bool {
        match m.kind {
            MouseEventKind::Drag(MouseButton::Left) | MouseEventKind::Moved => {
                let Some(drag) = self.drag.as_mut() else {
                    return false;
                };
                drag.pos = pos;
                if !drag.active {
                    let dx = (pos.x as i32 - drag.start.x as i32).abs();
                    let dy = (pos.y as i32 - drag.start.y as i32).abs();
                    if dx >= 2 || dy >= 1 {
                        drag.active = true;
                    }
                }
                matches!(m.kind, MouseEventKind::Drag(_)) || drag.active
            }
            MouseEventKind::Up(MouseButton::Left) => {
                let Some(drag) = self.drag.take() else {
                    return false;
                };
                if drag.active {
                    self.finish_drop(drag, pos);
                    return true;
                }
                false
            }
            _ => false,
        }
    }

    fn begin_drag(&mut self, pos: Position) {
        let sources = self.paths_or_cursor();
        if sources.is_empty() {
            return;
        }
        let label = self
            .note_by_path(&sources[0])
            .map(|(n, _)| n.file_title().into_owned())
            .unwrap_or_else(|| file_name(&sources[0]));
        self.drag = Some(Drag {
            sources,
            start: pos,
            pos,
            active: false,
            label,
        });
    }

    #[cfg(test)]
    pub(super) fn begin_drag_for_test(&mut self, src: PathBuf) {
        let label = self
            .note_by_path(&src)
            .map(|(n, _)| n.file_title().into_owned())
            .unwrap_or_else(|| file_name(&src));
        self.drag = Some(Drag {
            sources: vec![src],
            start: Position::new(0, 0),
            pos: Position::new(0, 0),
            active: true,
            label,
        });
    }

    #[cfg(test)]
    pub(super) fn finish_drop_for_test(&mut self, dest: PathBuf) {
        let Some(drag) = self.drag.take() else {
            return;
        };
        self.move_paths(drag.sources, &dest);
    }

    fn finish_drop(&mut self, drag: Drag, pos: Position) {
        match self.drop_target_at(pos) {
            Some(DropTarget::Folder(dir)) => {
                if !dest_allowed(&drag.sources, &dir) {
                    self.set_status(StatusKind::Info, "already there".into());
                    return;
                }
                self.move_paths(drag.sources, &dir);
            }
            Some(DropTarget::Trash) => {
                self.overlay = Overlay::Confirm(ConfirmAction::TrashNotes(drag.sources));
            }
            None => {
                self.set_status(StatusKind::Info, "drop cancelled".into());
            }
        }
    }
}
