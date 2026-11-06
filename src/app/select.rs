//! Multi-selection and batch move, duplicate, export, delete, and creation.

use std::collections::HashSet;

use super::*;

impl App {
    pub(super) fn path_at(&self, row: usize) -> Option<PathBuf> {
        let idx = *self.visible.get(row)?;
        let notes = if self.filter == Filter::Trash {
            &self.store.trash
        } else {
            &self.store.notes
        };
        notes.get(idx).map(|n| n.path.clone())
    }

    /// Drop selections whose files are gone. Notes hidden by the folder or search stay selected.
    pub(super) fn prune_selection(&mut self) {
        self.sel_anchor = self.sel_anchor.min(self.visible.len().saturating_sub(1));
        if self.selected.is_empty() {
            return;
        }
        let keep: HashSet<PathBuf> = self
            .store
            .notes
            .iter()
            .chain(self.store.trash.iter())
            .map(|n| n.path.clone())
            .collect();
        self.selected.retain(|p| keep.contains(p));
    }

    /// Selected notes that still exist. Visible ones come first, then the rest in library order.
    pub(super) fn selected_in_order(&self) -> Vec<PathBuf> {
        if self.selected.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        let listed = if self.filter == Filter::Trash {
            &self.store.trash
        } else {
            &self.store.notes
        };
        for &i in &self.visible {
            if let Some(n) = listed.get(i)
                && self.selected.contains(&n.path)
                && seen.insert(n.path.clone())
            {
                out.push(n.path.clone());
            }
        }
        for n in self.store.notes.iter().chain(self.store.trash.iter()) {
            if self.selected.contains(&n.path) && seen.insert(n.path.clone()) {
                out.push(n.path.clone());
            }
        }
        out
    }

    /// Selection when it is non-empty, otherwise the note under the cursor.
    pub(super) fn paths_or_cursor(&self) -> Vec<PathBuf> {
        let picked = self.selected_in_order();
        if !picked.is_empty() {
            return picked;
        }
        self.path_at(self.list_sel).into_iter().collect()
    }

    pub(super) fn clear_selection(&mut self) {
        self.selected.clear();
    }

    pub(super) fn select_all_visible(&mut self) {
        let notes = if self.filter == Filter::Trash {
            &self.store.trash
        } else {
            &self.store.notes
        };
        let extra: Vec<PathBuf> = self
            .visible
            .iter()
            .filter_map(|&i| notes.get(i).map(|n| n.path.clone()))
            .collect();
        self.selected.extend(extra);
    }

    pub(super) fn toggle_selected(&mut self, row: usize) {
        let Some(path) = self.path_at(row) else {
            return;
        };
        if !self.selected.insert(path.clone()) {
            self.selected.remove(&path);
        }
        self.sel_anchor = row;
        self.list_sel = row;
        self.list_pinned = true;
        self.focus = Pane::List;
        self.show_note(path, false);
    }

    pub(super) fn extend_list(&mut self, delta: isize) {
        if self.visible.is_empty() {
            return;
        }
        let end = (self.list_sel as isize + delta).clamp(0, (self.visible.len() - 1) as isize);
        self.extend_to(end as usize);
    }

    pub(super) fn extend_to(&mut self, row: usize) {
        self.replace_range(row, false);
    }

    /// Shift-click replaces the selection with the anchor range.
    /// Ctrl/Cmd+Shift adds that range to the selection.
    pub(super) fn replace_range(&mut self, row: usize, add: bool) {
        if self.visible.is_empty() {
            return;
        }
        let row = row.min(self.visible.len() - 1);
        let anchor = self.sel_anchor.min(self.visible.len() - 1);
        self.sel_anchor = anchor;
        let (lo, hi) = if anchor <= row {
            (anchor, row)
        } else {
            (row, anchor)
        };
        let notes = if self.filter == Filter::Trash {
            &self.store.trash
        } else {
            &self.store.notes
        };
        let paths: Vec<PathBuf> = self.visible[lo..=hi]
            .iter()
            .filter_map(|&i| notes.get(i).map(|n| n.path.clone()))
            .collect();
        let cursor = notes
            .get(self.visible[row])
            .map(|n| n.path.clone())
            .unwrap_or_default();
        let listed: HashSet<PathBuf> = self
            .visible
            .iter()
            .filter_map(|&i| notes.get(i).map(|n| n.path.clone()))
            .collect();
        if add {
            self.selected.extend(paths);
        } else {
            // Replace the range inside this list and keep selections from other lists.
            self.selected.retain(|p| !listed.contains(p));
            self.selected.extend(paths);
        }
        self.list_sel = row;
        self.list_pinned = true;
        self.focus = Pane::List;
        if !cursor.is_empty() {
            self.show_note(cursor, false);
        }
    }

    pub(super) fn run_batch(&mut self, op: BatchOp) {
        match op {
            BatchOp::Clear => self.clear_selection(),
            BatchOp::Move => self.open_picker(),
            BatchOp::Duplicate => self.duplicate_current(),
            BatchOp::Export => self.export_current(),
            BatchOp::Delete => self.confirm_delete_selected(),
        }
    }

    pub(super) fn confirm_delete_selected(&mut self) {
        let mut trash = Vec::new();
        let mut purge = Vec::new();
        for path in self.paths_or_cursor() {
            if self.store.notes.iter().any(|n| n.path == path) {
                trash.push(path);
            } else if self.store.trash.iter().any(|n| n.path == path) {
                purge.push(path);
            }
        }
        self.overlay = if !trash.is_empty() && !purge.is_empty() {
            Overlay::Confirm(ConfirmAction::DeleteNotes { trash, purge })
        } else if !trash.is_empty() {
            Overlay::Confirm(ConfirmAction::TrashNotes(trash))
        } else if !purge.is_empty() {
            Overlay::Confirm(ConfirmAction::PurgeNotes(purge))
        } else {
            return;
        };
    }

    pub(super) fn duplicate_current(&mut self) {
        self.duplicate_paths(self.paths_or_cursor());
    }

    pub(super) fn export_current(&mut self) {
        let paths = self.paths_or_cursor();
        if paths.is_empty() {
            return;
        }
        self.prompt = single_line("");
        self.overlay = Overlay::Prompt(PromptKind::Export(paths));
    }

    fn create_dir(&self) -> Option<PathBuf> {
        let first = self.store.roots.first().map(|r| r.dir.clone())?;
        Some(match &self.filter {
            Filter::Folder(d) => d.clone(),
            _ => first,
        })
    }

    pub(super) fn open_new_notes(&mut self, dir: Option<PathBuf>) {
        let Some(dir) = dir.or_else(|| self.create_dir()) else {
            self.open_first_run();
            return;
        };
        self.prompt = multi_line("");
        self.overlay = Overlay::Prompt(PromptKind::NewNotes(dir));
    }

    pub(super) fn create_titled_notes(&mut self, dir: PathBuf, text: &str) {
        let titles: Vec<&str> = text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        if titles.is_empty() {
            self.set_status(StatusKind::Info, "no titles to create".into());
            return;
        }
        let template = self.cfg.editor.template.clone();
        let mut ok = 0usize;
        let mut failed = Vec::new();
        let mut last = None;
        for title in titles {
            let body = note::with_title(&template, title);
            match self.store.create(&dir, &body) {
                Ok(idx) => {
                    last = Some(self.store.notes[idx].path.clone());
                    ok += 1;
                }
                Err(e) => failed.push(format!("{title}: {e}")),
            }
        }
        let keep = match &self.filter {
            Filter::Folder(d) => dir.starts_with(d),
            _ => false,
        };
        if !keep {
            self.filter = Filter::All;
        }
        self.search_active = false;
        self.query = single_line("");
        self.refresh();
        if let Some(path) = last {
            self.show_note(path, true);
            let col = self
                .active_tab()
                .and_then(|t| t.editor.lines.get(RowIndex::new(0)))
                .map(|l| l.len())
                .unwrap_or(0);
            if let Some(t) = self.active_tab_mut() {
                t.editor.cursor = Index2::new(0, col);
                t.editor.mode = EditorMode::Insert;
            }
            self.focus = Pane::Editor;
        }
        let summary = match ok {
            0 => "created 0 notes".to_string(),
            1 => "created 1 note".to_string(),
            n => format!("created {n} notes"),
        };
        self.batch_status(summary, ok, &failed, false);
    }

    pub(super) fn duplicate_paths(&mut self, paths: Vec<PathBuf>) {
        let mut ok = 0usize;
        let mut failed = Vec::new();
        let mut last = None;
        for path in paths {
            let path = match self.prepare_note(&path) {
                Ok(p) => p,
                Err(e) => {
                    failed.push(e);
                    continue;
                }
            };
            if let Some(idx) = self.store.notes.iter().position(|n| n.path == path) {
                match self.store.duplicate(idx) {
                    Ok(i) => {
                        last = Some(self.store.notes[i].path.clone());
                        ok += 1;
                    }
                    Err(e) => failed.push(format!("{}: {e}", file_name(&path))),
                }
                continue;
            }
            let Some(tidx) = self.store.trash.iter().position(|n| n.path == path) else {
                failed.push(format!("{}: not in the library", file_name(&path)));
                continue;
            };
            if !path.is_file() {
                failed.push(format!("{}: file is missing", file_name(&path)));
                continue;
            }
            let text = self.store.trash[tidx].text.clone();
            let dir = match &self.filter {
                Filter::Folder(d) => d.clone(),
                _ => self
                    .store
                    .restored_dir(&path)
                    .or_else(|| self.store.roots.first().map(|r| r.dir.clone()))
                    .unwrap_or_default(),
            };
            match self.store.create(&dir, &text) {
                Ok(i) => {
                    last = Some(self.store.notes[i].path.clone());
                    ok += 1;
                }
                Err(e) => failed.push(format!("{}: {e}", file_name(&path))),
            }
        }
        self.refresh();
        if let Some(path) = last {
            self.show_note(path, true);
            self.focus = Pane::Editor;
        }
        let summary = match ok {
            1 => "duplicated 1 note".to_string(),
            n => format!("duplicated {n} notes"),
        };
        self.batch_status(summary, ok, &failed, false);
    }

    pub(super) fn export_paths(&mut self, paths: Vec<PathBuf>, dest: &Path) {
        if self
            .store
            .roots
            .iter()
            .any(|r| crate::store::Store::encloses(&r.dir, dest))
        {
            self.set_status(
                StatusKind::Failed,
                "export folder is inside the library".into(),
            );
            return;
        }
        let mut ok = 0usize;
        let mut failed = Vec::new();
        for path in &paths {
            match self.store.export_copy(path, dest) {
                Ok(_) => ok += 1,
                Err(e) => failed.push(format!("{}: {e}", file_name(path))),
            }
        }
        self.refresh();
        let summary = match ok {
            1 => "exported 1 note".to_string(),
            n => format!("exported {n} notes"),
        };
        self.batch_status(summary, ok, &failed, false);
    }

    pub(super) fn move_paths(&mut self, paths: Vec<PathBuf>, dir: &Path) {
        let mut ok = 0usize;
        let mut failed = Vec::new();
        for mut path in paths {
            path = match self.prepare_note(&path) {
                Ok(p) => p,
                Err(e) => {
                    failed.push(e);
                    continue;
                }
            };
            let moved = if let Some(idx) = self.store.notes.iter().position(|n| n.path == path) {
                self.store.move_note(idx, dir).map(|()| idx)
            } else if let Some(tidx) = self.store.trash.iter().position(|n| n.path == path) {
                self.store.restore_into(tidx, dir)
            } else {
                failed.push(format!("{}: not in the library", file_name(&path)));
                continue;
            };
            match moved {
                Ok(idx) => {
                    let new = self.store.notes[idx].path.clone();
                    if self.selected.remove(&path) {
                        self.selected.insert(new.clone());
                    }
                    if let Some(t) = self.tabs.iter_mut().find(|t| t.path == path) {
                        t.path = new;
                    }
                    ok += 1;
                }
                Err(e) => failed.push(format!("{}: {e}", file_name(&path))),
            }
        }
        self.refresh();
        self.persist_session();
        let label = self.store.folder_label(dir);
        let summary = match ok {
            1 => format!("moved 1 note to {label}"),
            n => format!("moved {n} notes to {label}"),
        };
        self.batch_status(summary, ok, &failed, false);
    }

    /// Save a dirty tab before a batch step. A failed save leaves the note untouched.
    pub(super) fn prepare_note(&mut self, path: &Path) -> Result<PathBuf, String> {
        let Some(i) = self.tabs.iter().position(|t| t.path == path) else {
            return Ok(path.to_path_buf());
        };
        self.save_tab(i);
        if self.tabs[i].dirty {
            return Err(format!(
                "{}: unsaved edits could not be saved",
                file_name(path)
            ));
        }
        let updated = self.tabs[i].path.clone();
        if updated.as_path() != path && self.selected.remove(path) {
            self.selected.insert(updated.clone());
        }
        Ok(updated)
    }

    pub(super) fn batch_status(
        &mut self,
        summary: String,
        ok: usize,
        failed: &[String],
        undo: bool,
    ) {
        let kind = if failed.is_empty() {
            StatusKind::Info
        } else {
            StatusKind::Failed
        };
        let mut text = if ok == 0 {
            match failed.first() {
                Some(e) => format!("{summary}: {e}"),
                None => summary,
            }
        } else if let Some(e) = failed.first() {
            if failed.len() == 1 {
                format!("{summary}, 1 failed: {e}")
            } else {
                format!("{summary}, {} failed: {e}", failed.len())
            }
        } else {
            summary
        };
        if undo && ok > 0 {
            text.push_str(" · u undo");
        }
        let ttl = if undo && ok > 0 {
            UNDO_TRASH_WINDOW
        } else {
            STATUS_TTL
        };
        self.set_status_ttl(kind, text, ttl);
    }
}
