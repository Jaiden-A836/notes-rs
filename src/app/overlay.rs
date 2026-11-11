//! Overlay, confirm, prompt, and batch-op types for the notes TUI.

use std::path::PathBuf;

use super::Menu;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfirmAction {
    Purge(PathBuf),
    /// Move these notes to trash. Deletion happens only after the user confirms.
    TrashNotes(Vec<PathBuf>),
    /// Permanently delete these trashed notes after one confirmation.
    PurgeNotes(Vec<PathBuf>),
    /// Trash live notes and permanently delete trashed ones, after one confirmation.
    DeleteNotes {
        trash: Vec<PathBuf>,
        purge: Vec<PathBuf>,
    },
    DeleteFolder(PathBuf),
    RemoveRoot(usize),
    /// Wipe the open note body after a full selection delete/type attempt.
    ClearNoteBody,
    /// Replace the open note body with this text after an explicit replace prompt.
    ReplaceNoteBody(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PromptKind {
    NewFolder(PathBuf),
    RenameFolder(PathBuf),
    /// Create `parent/<name>` from the folder browser and add it as a root.
    NewRoot(PathBuf),
    /// New-note template (settings page).
    Template,
    /// Rename this note's file. The prompt shows the name without `.md`.
    RenameNote(PathBuf),
    /// Copy these notes into a directory the user types.
    Export(Vec<PathBuf>),
    /// Type a full replacement body for the open note (confirmed on submit).
    ReplaceNote,
}

/// Row-based batch create: name each new note, then create empty files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotesBatch {
    pub dir: PathBuf,
    pub rows: Vec<String>,
    pub row: usize,
    pub cursor: usize,
    pub error: Option<String>,
}

impl NotesBatch {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            rows: vec![String::new()],
            row: 0,
            cursor: 0,
            error: None,
        }
    }

    pub fn focus_row(&mut self, i: usize) {
        if i >= self.rows.len() {
            return;
        }
        self.row = i;
        self.cursor = self.rows[i].chars().count();
        self.error = None;
    }

    pub fn current_mut(&mut self) -> &mut String {
        if self.row >= self.rows.len() {
            self.row = self.rows.len().saturating_sub(1);
        }
        &mut self.rows[self.row]
    }
}

/// Overlay hit indices for create / cancel on the batch-create form.
pub const NEW_NOTES_CREATE: usize = 1 << 20;
pub const NEW_NOTES_CANCEL: usize = (1 << 20) + 1;
pub const NEW_NOTES_ADD: usize = (1 << 20) + 2;

/// Action on the selection bar. Shown only while notes are selected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatchOp {
    Move,
    Duplicate,
    Export,
    Delete,
    Clear,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Overlay {
    None,
    Confirm(ConfirmAction),
    Prompt(PromptKind),
    /// Move-note picker for these notes.
    Picker(Vec<PathBuf>),
    /// Notes linking to this path.
    Backlinks(PathBuf),
    Menu(Menu),
    /// Folder browser (add root).
    Browse,
    /// Batch-create notes by name in a folder.
    NewNotes(NotesBatch),
}
