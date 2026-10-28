//! Move-note folder picker overlay.

use super::*;

impl App {
    pub(super) fn open_picker(&mut self) {
        if self.filter == Filter::Trash {
            if !self.selected.is_empty() {
                self.set_status(StatusKind::Info, "move is not available in trash".into());
            }
            return;
        }
        let paths = self.paths_or_cursor();
        if paths.is_empty() {
            return;
        }
        self.open_picker_for(paths);
    }

    pub(super) fn open_picker_for(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        self.picker_query = single_line("");
        self.picker_sel = 0;
        self.overlay = Overlay::Picker(paths);
        self.refilter_picker();
    }

    fn shared_parent(notes: &[PathBuf]) -> Option<PathBuf> {
        let first = notes.first()?.parent()?.to_path_buf();
        notes
            .iter()
            .all(|p| p.parent() == Some(first.as_path()))
            .then_some(first)
    }

    pub(super) fn refilter_picker(&mut self) {
        let Overlay::Picker(notes) = &self.overlay else {
            return;
        };
        let parent = Self::shared_parent(notes);
        let dirs: Vec<PathBuf> = self
            .store
            .roots
            .iter()
            .map(|r| r.dir.clone())
            .chain(self.store.folders.iter().cloned())
            .filter(|d| Some(d) != parent.as_ref())
            .collect();
        let query = self.picker_query.lines.to_string();
        let query = query.trim();
        if query.is_empty() {
            self.picker_rows = dirs;
        } else {
            let pattern = Pattern::parse(query, CaseMatching::Ignore, Normalization::Smart);
            let mut buf = Vec::new();
            let mut scored: Vec<(u32, PathBuf)> = dirs
                .into_iter()
                .filter_map(|d| {
                    let label = self.store.folder_label(&d);
                    pattern
                        .score(Utf32Str::new(&label, &mut buf), &mut self.matcher)
                        .map(|s| (s, d))
                })
                .collect();
            scored.sort_by_key(|(s, _)| std::cmp::Reverse(*s));
            self.picker_rows = scored.into_iter().map(|(_, d)| d).collect();
        }
        self.picker_sel = self
            .picker_sel
            .min(self.picker_rows.len().saturating_sub(1));
    }

    pub(super) fn submit_picker(&mut self, notes: Vec<PathBuf>) {
        let Some(dir) = self.picker_rows.get(self.picker_sel).cloned() else {
            return;
        };
        self.overlay = Overlay::None;
        self.move_paths(notes, &dir);
    }
}
