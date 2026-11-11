//! Note actions: create, trash/undo, restore, purge.

use super::*;

impl App {
    pub(super) fn new_note(&mut self) {
        self.new_note_in(None, None);
    }

    /// Create an `untitled` note in `dir` (default: current folder filter or first root),
    /// optionally pre-filled with `#tag` below any configured template body.
    pub(super) fn new_note_in(&mut self, dir: Option<PathBuf>, tag: Option<String>) {
        let Some(first) = self.store.roots.first().map(|r| r.dir.clone()) else {
            self.open_first_run();
            return;
        };
        let dir = dir.unwrap_or_else(|| match &self.filter {
            Filter::Folder(d) => d.clone(),
            _ => first,
        });
        let template = self.cfg.editor.template.clone();
        match self.store.create_named(&dir, "untitled", &template) {
            Ok(idx) => {
                let path = self.store.notes[idx].path.clone();
                let keep = match &self.filter {
                    Filter::Folder(d) => dir.starts_with(d),
                    Filter::Tag(t) => tag.as_deref() == Some(t.as_str()),
                    _ => false,
                };
                if !keep {
                    self.filter = Filter::All;
                }
                self.search_active = false;
                self.query = single_line("");
                self.refresh();
                self.show_note(path, true);
                if let Some(tag) = tag {
                    let text = if template.trim().is_empty() {
                        format!("#{tag}\n")
                    } else {
                        format!("{}\n\n#{tag}\n", template.trim_end_matches('\n'))
                    };
                    if let Some(t) = self.active_tab_mut() {
                        t.editor = EditorState::new(Lines::from(text.as_str()));
                        t.editor.mode = EditorMode::Insert;
                    }
                    self.after_edit();
                }
                let col = template
                    .lines()
                    .next()
                    .map(|l| l.chars().count())
                    .unwrap_or(0);
                if let Some(t) = self.active_tab_mut() {
                    t.editor.cursor = Index2::new(0, col);
                }
                self.focus = Pane::Editor;
                self.overlay = Overlay::None;
            }
            Err(e) => self.fail("create", e),
        }
    }

    pub(super) fn trash_paths(&mut self, paths: Vec<PathBuf>) {
        self.delete_paths(paths, Vec::new());
    }

    pub(super) fn purge_paths(&mut self, paths: Vec<PathBuf>) {
        self.delete_paths(Vec::new(), paths);
    }

    pub(super) fn delete_paths(&mut self, trash: Vec<PathBuf>, purge: Vec<PathBuf>) {
        let (trashed, mut failed) = self.collect_trash(trash);
        let (purged, purge_failed) = self.collect_purge(purge);
        failed.extend(purge_failed);
        self.refresh();
        let ok = trashed + purged;
        let summary = match (trashed, purged) {
            (t, 0) => match t {
                1 => "moved 1 note to trash".to_string(),
                n => format!("moved {n} notes to trash"),
            },
            (0, p) => match p {
                1 => "deleted 1 note permanently".to_string(),
                n => format!("deleted {n} notes permanently"),
            },
            (t, p) => format!("moved {t} to trash and deleted {p} permanently"),
        };
        self.batch_status(summary, ok, &failed, trashed > 0);
    }

    fn collect_trash(&mut self, paths: Vec<PathBuf>) -> (usize, Vec<String>) {
        let mut trashed = Vec::new();
        let mut failed = Vec::new();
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
            match self.store.trash(idx) {
                Ok(()) => {
                    let trash_path = self.store.trash[0].path.clone();
                    if let Some(i) = self.tabs.iter().position(|t| t.path == path) {
                        self.tabs[i].dirty = false;
                        self.close_tab(i);
                    }
                    trashed.push(trash_path);
                }
                Err(e) => failed.push(format!("{}: {e}", file_name(&path))),
            }
        }
        let ok = trashed.len();
        if ok > 0 {
            self.last_trash = Some((trashed, Instant::now()));
        }
        (ok, failed)
    }

    fn collect_purge(&mut self, paths: Vec<PathBuf>) -> (usize, Vec<String>) {
        let mut ok = 0usize;
        let mut failed = Vec::new();
        for path in paths {
            let Some(tidx) = self.store.trash.iter().position(|n| n.path == path) else {
                failed.push(format!("{}: not in trash", file_name(&path)));
                continue;
            };
            match self.store.purge(tidx) {
                Ok(()) => {
                    if let Some(i) = self.tabs.iter().position(|t| t.path == path) {
                        self.tabs[i].dirty = false;
                        self.close_tab(i);
                    }
                    ok += 1;
                }
                Err(e) => failed.push(format!("{}: {e}", file_name(&path))),
            }
        }
        (ok, failed)
    }

    pub(super) fn undo_trash(&mut self) {
        let Some((paths, at)) = self.last_trash.take() else {
            return;
        };
        if at.elapsed() > UNDO_TRASH_WINDOW {
            return;
        }
        let mut ok = 0usize;
        let mut failed = Vec::new();
        let mut left = Vec::new();
        for path in paths {
            let Some(tidx) = self.store.trash.iter().position(|n| n.path == path) else {
                failed.push(format!("{}: not in trash", file_name(&path)));
                continue;
            };
            match self.store.restore(tidx) {
                Ok(()) => ok += 1,
                Err(e) => {
                    failed.push(format!("{}: {e}", file_name(&path)));
                    left.push(path);
                }
            }
        }
        if !left.is_empty() {
            self.last_trash = Some((left, Instant::now()));
        }
        self.refresh();
        let summary = match ok {
            1 => "restored 1 note".to_string(),
            n => format!("restored {n} notes"),
        };
        self.batch_status(summary, ok, &failed, false);
    }

    pub(super) fn restore_selected(&mut self) {
        if self.filter != Filter::Trash {
            return;
        }
        let Some(&idx) = self.visible.get(self.list_sel) else {
            return;
        };
        let path = self.store.trash[idx].path.clone();
        match self.store.restore(idx) {
            Ok(()) => {
                if let Some(i) = self.tabs.iter().position(|t| t.path == path) {
                    self.tabs[i].dirty = false;
                    self.close_tab(i);
                }
                self.refresh();
                self.set_status(StatusKind::Info, "restored".into());
            }
            Err(e) => self.fail("restore", e),
        }
    }

    pub(super) fn purge(&mut self, path: PathBuf) {
        // Resolve by path at confirm time: the trash may have shifted meanwhile.
        let Some(tidx) = self.store.trash.iter().position(|n| n.path == path) else {
            return;
        };
        match self.store.purge(tidx) {
            Ok(()) => {
                if let Some(i) = self.tabs.iter().position(|t| t.path == path) {
                    self.tabs[i].dirty = false;
                    self.close_tab(i);
                }
                self.refresh();
                self.set_status(StatusKind::Info, "deleted permanently".into());
            }
            Err(e) => self.fail("delete", e),
        }
    }
}
