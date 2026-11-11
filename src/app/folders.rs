//! Folder prompts and confirmations.

use super::*;

impl App {
    pub(super) fn prompt_new_folder(&mut self, dir: PathBuf) {
        self.prompt = single_line("");
        self.overlay = Overlay::Prompt(PromptKind::NewFolder(dir));
    }

    pub(super) fn prompt_rename_note(&mut self, path: PathBuf) {
        let Some((note, _)) = self.note_by_path(&path) else {
            return;
        };
        self.prompt = single_line(&note.file_title());
        self.overlay = Overlay::Prompt(PromptKind::RenameNote(path));
    }

    pub(super) fn prompt_rename_folder(&mut self, dir: PathBuf) {
        if self.is_root(&dir) {
            self.set_status(
                StatusKind::Info,
                "root folders are managed in settings".into(),
            );
            return;
        }
        self.prompt = single_line(&file_name(&dir));
        self.overlay = Overlay::Prompt(PromptKind::RenameFolder(dir));
    }

    pub(super) fn confirm_delete_folder(&mut self, dir: PathBuf) {
        if self.is_root(&dir) {
            self.set_status(
                StatusKind::Info,
                "root folders are managed in settings".into(),
            );
            return;
        }
        self.overlay = Overlay::Confirm(ConfirmAction::DeleteFolder(dir));
    }

    fn finish_rename_note(&mut self, path: PathBuf, text: &str) {
        if text.is_empty() {
            self.set_status(StatusKind::Info, "rename cancelled".into());
            return;
        }
        let old_stem = self
            .note_by_path(&path)
            .map(|(n, _)| n.file_title().into_owned())
            .unwrap_or_default();
        let new = match self.store.rename_path(&path, text) {
            Ok(path) => path,
            Err(e) => {
                self.fail("rename", e);
                return;
            }
        };
        self.retarget_path(&path, &new);
        let new_stem = self
            .note_by_path(&new)
            .map(|(n, _)| n.file_title().into_owned())
            .unwrap_or_else(|| text.to_string());
        if note::link_key(&old_stem) != note::link_key(&new_stem) {
            self.relink(&old_stem, &new_stem, &new);
        }
        let links = self
            .status
            .as_ref()
            .map(|s| s.text.clone())
            .filter(|t| t.contains("updated links"))
            .unwrap_or_default();
        let message = if links.is_empty() {
            format!("renamed to {new_stem}")
        } else {
            format!("renamed to {new_stem} · {links}")
        };
        self.set_status(StatusKind::Info, message);
        self.refresh();
        self.persist_session();
    }

    fn retarget_path(&mut self, old: &Path, new: &Path) {
        if old == new {
            return;
        }
        for tab in &mut self.tabs {
            if tab.path == old {
                tab.path = new.to_path_buf();
            }
        }
        if self.selected.remove(old) {
            self.selected.insert(new.to_path_buf());
        }
        if let Some(drag) = &mut self.drag {
            for source in &mut drag.sources {
                if source == old {
                    *source = new.to_path_buf();
                }
            }
        }
        for row in &mut self.backlink_rows {
            if row == old {
                *row = new.to_path_buf();
            }
        }
    }

    pub(super) fn submit_prompt(&mut self, kind: PromptKind) {
        let text = self.prompt.lines.to_string().trim().to_string();
        self.overlay = Overlay::None;
        match kind {
            PromptKind::NewFolder(parent) => match self.store.create_folder(&parent, &text) {
                Ok(dir) => {
                    self.collapsed.remove(&dir_key(&parent));
                    self.refresh();
                    self.set_status(
                        StatusKind::Info,
                        format!("created {}", self.store.folder_label(&dir)),
                    );
                }
                Err(e) => self.fail("new folder", e),
            },
            PromptKind::RenameNote(path) => self.finish_rename_note(path, &text),
            PromptKind::RenameFolder(dir) => match self.store.rename_folder(&dir, &text) {
                Ok(new) => {
                    if let Some(TreeRow::Folder(f)) = self.tree_rows.get_mut(self.tree_sel)
                        && f.dir == dir
                    {
                        f.dir = new.clone();
                    }
                    for t in &mut self.tabs {
                        if let Ok(rest) = t.path.strip_prefix(&dir) {
                            t.path = new.join(rest);
                        }
                    }
                    if let Filter::Folder(f) = &self.filter
                        && let Ok(rest) = f.strip_prefix(&dir)
                    {
                        self.filter = Filter::Folder(new.join(rest));
                    }
                    self.refresh();
                    self.persist_session();
                }
                Err(e) => self.fail("rename", e),
            },
            PromptKind::NewRoot(parent) => self.add_new_root(&parent, &text),
            PromptKind::Template => self.set_template(&text),
            PromptKind::Export(paths) => {
                if text.is_empty() {
                    self.set_status(StatusKind::Info, "export cancelled".into());
                    return;
                }
                let dest = config::expand_tilde(&text);
                self.export_paths(paths, &dest);
            }
            PromptKind::ReplaceNote => {
                // Keep the typed body as-is (including blank) and require a second confirm.
                let body = self.prompt.lines.to_string();
                self.overlay = Overlay::Confirm(ConfirmAction::ReplaceNoteBody(body));
            }
        }
    }

    /// Leave a prompt: NewRoot returns to the folder browser, others clear the overlay.
    pub(super) fn dismiss_prompt(&mut self, kind: &PromptKind) {
        self.overlay = if matches!(kind, PromptKind::NewRoot(_)) {
            Overlay::Browse
        } else {
            Overlay::None
        };
    }

    pub(super) fn run_confirm(&mut self, action: ConfirmAction) {
        match action {
            ConfirmAction::Purge(p) => self.purge(p),
            ConfirmAction::TrashNotes(paths) => self.trash_paths(paths),
            ConfirmAction::PurgeNotes(paths) => self.purge_paths(paths),
            ConfirmAction::DeleteNotes { trash, purge } => self.delete_paths(trash, purge),
            ConfirmAction::ClearNoteBody => self.apply_note_body(""),
            ConfirmAction::ReplaceNoteBody(text) => self.apply_note_body(&text),
            ConfirmAction::DeleteFolder(dir) => {
                for i in 0..self.tabs.len() {
                    if self.tabs[i].path.starts_with(&dir) {
                        self.save_tab(i);
                        if self.tabs[i].dirty {
                            return; // a save failed; do not delete what holds unsaved text
                        }
                    }
                }
                match self.store.delete_folder(&dir) {
                    Ok(()) => {
                        let mut i = 0;
                        while i < self.tabs.len() {
                            if self.tabs[i].path.starts_with(&dir) {
                                self.tabs[i].dirty = false;
                                self.close_tab(i);
                            } else {
                                i += 1;
                            }
                        }
                        if matches!(&self.filter, Filter::Folder(f) if f.starts_with(&dir)) {
                            self.filter = Filter::All;
                        }
                        if let Some(TreeRow::Folder(f)) = self.tree_rows.get_mut(self.tree_sel)
                            && f.dir == dir
                        {
                            f.dir = dir.parent().map(Path::to_path_buf).unwrap_or_default();
                        }
                        self.refresh();
                        self.set_status(
                            StatusKind::Info,
                            format!("deleted folder {}", file_name(&dir)),
                        );
                    }
                    Err(e) => self.fail("delete folder", e),
                }
            }
            ConfirmAction::RemoveRoot(i) => {
                if i < self.cfg.roots.len() && self.cfg.roots.len() > 1 {
                    self.cfg.roots.remove(i);
                    if let Err(e) = config::save(&self.cfg) {
                        self.fail("config save", e);
                    }
                    self.reload_store();
                }
                if let Some(p) = &mut self.settings {
                    p.row = i.min(self.cfg.roots.len().saturating_sub(1));
                }
            }
        }
    }
}
