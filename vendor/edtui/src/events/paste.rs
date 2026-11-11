use crate::{actions::cpaste::paste_event_text, EditorState};

/// Handles a paste event.
#[derive(Clone, Debug, Default)]
pub(crate) struct PasteEventHandler {}
impl PasteEventHandler {
    pub(crate) fn on_event(text: String, state: &mut EditorState) {
        paste_event_text(state, text);
    }
}
