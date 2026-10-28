//! Multi-selection and batch move, duplicate, export, delete, and creation.

use std::collections::HashSet;

use super::*;

impl App {
    fn path_at(&self, row: usize) -> Option<PathBuf> {
        let idx = *self.visible.get(row)?;
        let notes = if self.filter == Filter::Trash {
            &self.store.trash
        } else {
            &self.store.notes
        };
        notes.get(idx).map(|n| n.path.clone())
    }

    /// Drop selections that are no longer in the current list.
    pub(super) fn prune_selection(&mut self) {
        if self.selected.is_empty() {
            self.sel_anchor = self.sel_anchor.min(self.visible.len().saturating_sub(1));
            return;
        }
        let notes = if self.filter == Filter::Trash {
            &self.store.trash
        } else {
            &self.store.notes
        };
        let keep: HashSet<PathBuf> = self
            .visible
            .iter()
            .filter_map(|&i| notes.get(i).map(|n| n.path.clone()))
            .collect();
        self.selected.retain(|p| keep.contains(p));
        self.sel_anchor = self.sel_anchor.min(self.visible.len().saturating_sub(1));
    }

    /// Selected notes in list order. Empty when the user has not selected any.
    pub(super) fn selected_in_order(&self) -> Vec<PathBuf> {
        if self.selected.is_empty() {
            return Vec::new();
        }
        let notes = if self.filter == Filter::Trash {
            &self.store.trash
        } else {
            &self.store.notes
        };
        let picked = &self.selected;
        self.visible
            .iter()
            .filter_map(|&i| {
                let p = &notes.get(i)?.path;
                picked.contains(p).then(|| p.clone())
            })
            .collect()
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
        self.selected = self
            .visible
            .iter()
            .filter_map(|&i| notes.get(i).map(|n| n.path.clone()))
            .collect();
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
        if add {
            self.selected.extend(paths);
        } else {
            self.selected = paths.into_iter().collect();
        }
        self.list_sel = row;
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
        let paths = self.selected_in_order();
        if paths.is_empty() {
            return;
        }
        self.overlay = if self.filter == Filter::Trash {
            Overlay::Confirm(ConfirmAction::PurgeNotes(paths))
        } else {
            Overlay::Confirm(ConfirmAction::TrashNotes(paths))
        };
    }

    pub(super) fn duplicate_current(&mut self) {
        if self.filter == Filter::Trash {
            self.set_status(
                StatusKind::Info,
                "duplicate is not available in trash".into(),
            );
            return;
        }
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
            let Some(idx) = self.store.notes.iter().position(|n| n.path == path) else {
                failed.push(format!("{}: not in the library", file_name(&path)));
                continue;
            };
            match self.store.duplicate(idx) {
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
        let mut ok = 0usize;
        let mut failed = Vec::new();
        for path in &paths {
            match self.store.export_copy(path, dest) {
                Ok(written) => {
                    ok += 1;
                    let _ = self.store.reload_path(&written);
                }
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
            let Some(idx) = self.store.notes.iter().position(|n| n.path == path) else {
                failed.push(format!("{}: not in the library", file_name(&path)));
                continue;
            };
            match self.store.move_note(idx, dir) {
                Ok(()) => {
                    let new = self.store.notes[idx].path.clone();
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
        Ok(self.tabs[i].path.clone())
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
