//! System clipboard helpers (arboard, with OSC 52 fallback for remote terminals).

use super::*;

pub(super) fn clipboard_text() -> Option<String> {
    arboard::Clipboard::new()
        .and_then(|mut c| c.get_text())
        .ok()
        .filter(|s| !s.is_empty())
}

impl App {
    /// Copy `text` and set status to `ok` on success (`"copied"` when `ok` is empty).
    pub(super) fn copy_to_clipboard_msg(&mut self, text: &str, ok: &str) {
        let msg = if ok.is_empty() { "copied" } else { ok };
        if arboard::Clipboard::new()
            .and_then(|mut c| c.set_text(text.to_string()))
            .is_ok()
        {
            self.set_status(StatusKind::Info, msg.into());
            return;
        }
        use std::io::Write;
        let encoded = base64(text.as_bytes());
        let mut out = std::io::stdout();
        match out
            .write_all(format!("\x1b]52;c;{encoded}\x07").as_bytes())
            .and_then(|()| out.flush())
        {
            Ok(()) => self.set_status(StatusKind::Info, msg.into()),
            Err(e) => self.fail("copy", e),
        }
    }

    pub(super) fn copy_to_clipboard(&mut self, text: &str) {
        self.copy_to_clipboard_msg(text, "copied");
    }
}
