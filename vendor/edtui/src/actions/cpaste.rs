use std::cmp::min;

use jagged::{index::RowIndex, Index2};

use crate::{
    clipboard::ClipboardTrait,
    helper::{append_str, insert_str, insert_str_advance, max_row, normalize_paste},
    EditorMode, EditorState,
};

use super::{delete::delete_selection, Execute};

/// Flatten newlines when the editor is single-line.
fn for_view(single_line: bool, text: &str) -> String {
    if single_line {
        text.replace('\n', " ")
    } else {
        text.to_string()
    }
}

/// Clipboard text ready for paste: normalized, and flattened in single-line mode.
fn clipboard_paste_text(state: &mut EditorState) -> String {
    let raw = normalize_paste(&state.clip.get_text());
    for_view(state.view.single_line, &raw)
}

/// Insert-mode paste: insert at the cursor (like typing), replace any selection,
/// and leave the cursor after the pasted text. Skips Vim linewise/`p` quirks.
fn insert_mode_paste_str(state: &mut EditorState, text: &str) {
    let s = for_view(state.view.single_line, text);
    if s.is_empty() {
        return;
    }

    state.capture();
    state.clamp_column();
    if let Some(selection) = state.selection.take() {
        let _ = delete_selection(state, &selection);
    }
    insert_str_advance(&mut state.lines, &mut state.cursor, &s);
}

/// Pastes `text` relative to the cursor (Vim `p` / `P` when not in insert mode).
fn paste_str(state: &mut EditorState, text: &str, before: bool) {
    if state.mode == EditorMode::Insert {
        insert_mode_paste_str(state, text);
        return;
    }

    let s = for_view(state.view.single_line, text);
    if s.is_empty() {
        return;
    }

    state.capture();
    state.clamp_column();

    if state.view.single_line {
        if before {
            insert_str(&mut state.lines, &mut state.cursor, &s);
        } else {
            append_str(&mut state.lines, &mut state.cursor, &s);
        }
        return;
    }

    if let Some(stripped) = s.strip_prefix('\n') {
        let row = if before {
            state.cursor.row
        } else {
            min(max_row(state), state.cursor.row + 1)
        };
        state.cursor = Index2::new(row, 0);
        state.lines.insert(RowIndex::new(row), vec![]);
        append_str(&mut state.lines, &mut state.cursor, stripped);
    } else if before {
        insert_str(&mut state.lines, &mut state.cursor, &s);
    } else {
        append_str(&mut state.lines, &mut state.cursor, &s);
    }
}

/// Paste `text` over the current selection (visual mode / replace).
fn paste_over_str(state: &mut EditorState, text: &str) {
    let Some(selection) = state.selection.take() else {
        return;
    };
    let s = for_view(state.view.single_line, text);
    state.capture();
    state.clamp_column();
    let _ = delete_selection(state, &selection);
    insert_str_advance(&mut state.lines, &mut state.cursor, &s);
}

/// Paste bracketed-paste / external text without round-tripping the system clipboard.
pub(crate) fn paste_event_text(state: &mut EditorState, text: String) {
    let text = normalize_paste(&text);
    // Best-effort sync so a later yank/paste still sees what arrived.
    state.clip.set_text(text.clone());
    match state.mode {
        EditorMode::Insert | EditorMode::Normal => paste_str(state, &text, false),
        EditorMode::Visual => paste_over_str(state, &text),
        EditorMode::Search => {}
    }
}

/// Pastes the clipboard contents relative to the cursor.
///
/// With `before` set, characterwise text is inserted in front of the cursor
/// and linewise text (clipboard starting with `\n`) opens a new line *above*
/// the current one (mirroring Vim's `P`). Otherwise the text is pasted after
/// the cursor / on the line below, matching Vim's `p`.
///
/// In [`EditorMode::Insert`], paste always inserts at the cursor instead.
fn paste(state: &mut EditorState, before: bool) {
    let s = clipboard_paste_text(state);
    paste_str(state, &s, before);
}

#[derive(Clone, Debug)]
pub struct Paste;

impl Execute for Paste {
    fn execute(&mut self, state: &mut EditorState) {
        paste(state, false);
    }

    fn is_repeatable(&self) -> bool {
        true
    }
}

#[derive(Clone, Debug)]
pub struct PasteBefore;

impl Execute for PasteBefore {
    fn execute(&mut self, state: &mut EditorState) {
        paste(state, true);
    }

    fn is_repeatable(&self) -> bool {
        true
    }
}

#[derive(Clone, Debug)]
pub struct PasteOverSelection;

impl Execute for PasteOverSelection {
    fn execute(&mut self, state: &mut EditorState) {
        let text = clipboard_paste_text(state);
        paste_over_str(state, &text);
    }

    fn is_repeatable(&self) -> bool {
        true
    }
}

#[derive(Clone, Debug)]
pub struct CopySelection;

impl Execute for CopySelection {
    fn execute(&mut self, state: &mut EditorState) {
        if let Some(s) = &state.selection {
            state.clip.set_text(s.copy_from(&state.lines).into());
            state.selection = None;
        }
    }
}

#[derive(Clone, Debug)]
pub struct CopyLine;

impl Execute for CopyLine {
    fn execute(&mut self, state: &mut EditorState) {
        if let Some(line) = state.lines.get(RowIndex::new(state.cursor.row)) {
            let text = String::from('\n') + &line.iter().collect::<String>();
            state.clip.set_text(text);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::actions::Undo;
    use crate::clipboard::InternalClipboard;
    use crate::helper::normalize_paste;
    use crate::state::selection::Selection;
    use crate::Index2;
    use crate::Lines;

    use super::*;
    fn test_state() -> EditorState {
        let mut state = EditorState::new(Lines::from("Hello World!\n\n123."));
        state.set_clipboard(InternalClipboard::default());
        state
    }

    #[test]
    fn test_copy_paste() {
        let mut state = test_state();
        let selection = Selection::new(Index2::new(0, 0), Index2::new(0, 2));
        state.selection = Some(selection);

        CopySelection.execute(&mut state);
        Paste.execute(&mut state);

        assert_eq!(state.cursor, Index2::new(0, 3));
        assert_eq!(state.lines, Lines::from("HHelello World!\n\n123."));
    }

    #[test]
    fn test_paste_before_characterwise() {
        let mut state = test_state();
        state.selection = Some(Selection::new(Index2::new(0, 0), Index2::new(0, 2)));

        CopySelection.execute(&mut state);
        PasteBefore.execute(&mut state);

        // `P` inserts in front of the cursor, landing on the last pasted char.
        assert_eq!(state.cursor, Index2::new(0, 2));
        assert_eq!(state.lines, Lines::from("HelHello World!\n\n123."));
    }

    #[test]
    fn test_paste_before_linewise() {
        let mut state = test_state();
        state.cursor = Index2::new(2, 1);
        state.clip.set_text(String::from("\nnew line"));

        PasteBefore.execute(&mut state);

        // Linewise `P` opens a new line above the current row.
        assert_eq!(state.cursor, Index2::new(2, 7));
        assert_eq!(state.lines, Lines::from("Hello World!\n\nnew line\n123."));
    }

    #[test]
    fn test_paste_with_newline_into_empty_buffer() {
        let mut state = EditorState::default();
        state.set_clipboard(InternalClipboard::default());
        state.clip.set_text("\ntext".to_string());

        Paste.execute(&mut state);

        assert_eq!(state.cursor, Index2::new(0, 3));
        assert_eq!(state.lines, Lines::from("text"));
    }

    #[test]
    fn test_paste_over_selection() {
        let mut state = test_state();
        state.selection = Some(Selection::new(Index2::new(0, 6), Index2::new(0, 10)));
        state.clip.set_text(String::from("Earth"));
        state.mode = EditorMode::Visual;

        PasteOverSelection.execute(&mut state);

        assert_eq!(state.lines, Lines::from("Hello Earth!\n\n123."));
        // Insert-style advance: cursor sits after the last pasted character.
        assert_eq!(state.cursor, Index2::new(0, 11));
        assert_eq!(state.mode, EditorMode::Visual);

        Undo.execute(&mut state);

        assert_eq!(state.lines, Lines::from("Hello World!\n\n123."));
        assert_eq!(state.mode, EditorMode::Visual);
    }

    #[test]
    fn test_normalize_paste_crlf_and_controls() {
        assert_eq!(
            normalize_paste("a\r\nb\rc\u{2028}d\u{0000}e\tf"),
            "a\nb\nc\nde\tf"
        );
        assert_eq!(normalize_paste("\u{FEFF}hi"), "hi");
    }

    #[test]
    fn test_insert_mode_paste_at_cursor_preserves_multiline() {
        let mut state = test_state();
        state.mode = EditorMode::Insert;
        state.cursor = Index2::new(0, 5);
        state.clip.set_text("X\r\nY\r\nZ".into());

        Paste.execute(&mut state);

        assert_eq!(state.lines, Lines::from("HelloX\nY\nZ World!\n\n123."));
        assert_eq!(state.cursor, Index2::new(2, 1));
    }

    #[test]
    fn test_insert_mode_paste_replaces_selection() {
        let mut state = test_state();
        state.mode = EditorMode::Insert;
        state.selection = Some(Selection::new(Index2::new(0, 6), Index2::new(0, 10)));
        state.clip.set_text("Earth".into());

        Paste.execute(&mut state);

        assert!(state.selection.is_none());
        assert_eq!(state.lines, Lines::from("Hello Earth!\n\n123."));
        assert_eq!(state.cursor, Index2::new(0, 11));
    }

    #[test]
    fn test_paste_event_text_bypasses_clipboard_roundtrip() {
        let mut state = test_state();
        state.mode = EditorMode::Insert;
        state.cursor = Index2::new(0, 5);
        // Poison the clipboard: event paste must use the event payload, not this.
        state.clip.set_text("WRONG".into());

        paste_event_text(&mut state, "X\r\nY".into());

        assert_eq!(state.lines, Lines::from("HelloX\nY World!\n\n123."));
        assert_eq!(state.cursor, Index2::new(1, 1));
    }
}
