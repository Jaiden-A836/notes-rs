//! Key bindings: one table drives routing, the help overlay and `[keys]` in `config.toml`.
//!
//! Adapted from swift-dir: a single table with stable action names, default chords written
//! as text, and `[keys]` overrides. Shift is ignored unless a binding asks for it, so `F2`
//! still opens settings whatever the layout puts behind it.

use std::collections::BTreeMap;

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// Where a binding applies. `Global` bindings are routed by `App::on_key`; the others are
/// documentation for keys handled inside their pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Global,
    List,
    Tree,
    Editor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Quit,
    NewNote,
    TogglePreview,
    CloseTab,
    NextTab,
    PrevTab,
    ToggleSidebar,
    Help,
    Settings,
    NextPane,
    PrevPane,
    Copy,
    Cut,
    Paste,
    SelectAll,
    /// Replace the entire open note body via a confirmed prompt.
    ReplaceNote,
    CopyPath,
    /// Documentation-only entries (routed by the owning pane).
    Doc,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Chord {
    pub code: KeyCode,
    pub mods: KeyModifiers,
}

pub struct Binding {
    pub action: Action,
    /// Key used in `[keys]`; empty for documentation-only rows.
    pub name: &'static str,
    pub label: &'static str,
    /// Default chords, `·`-separated. Also the text shown when no override applies.
    pub default: &'static str,
    pub scope: Scope,
}

const fn bind(
    scope: Scope,
    action: Action,
    name: &'static str,
    default: &'static str,
    label: &'static str,
) -> Binding {
    Binding {
        action,
        name,
        label,
        default,
        scope,
    }
}

const fn doc(scope: Scope, keys: &'static str, label: &'static str) -> Binding {
    Binding {
        action: Action::Doc,
        name: "",
        label,
        default: keys,
        scope,
    }
}

use Scope::*;

pub const BINDINGS: &[Binding] = &[
    bind(Global, Action::NewNote, "new_note", "ctrl+t", "new note"),
    bind(
        Global,
        Action::TogglePreview,
        "toggle_preview",
        "ctrl+l",
        "live preview",
    ),
    bind(Global, Action::CloseTab, "close_tab", "ctrl+w", "close tab"),
    bind(
        Global,
        Action::NextTab,
        "next_tab",
        "ctrl+pgdn · alt+right · alt+.",
        "next tab",
    ),
    bind(
        Global,
        Action::PrevTab,
        "prev_tab",
        "ctrl+pgup · alt+left · alt+,",
        "previous tab",
    ),
    doc(Global, "1-9", "jump to tab (outside the editor)"),
    bind(
        Global,
        Action::ToggleSidebar,
        "toggle_sidebar",
        "ctrl+b",
        "sidebar / panel",
    ),
    bind(Global, Action::NextPane, "next_pane", "tab", "next pane"),
    bind(
        Global,
        Action::PrevPane,
        "prev_pane",
        "shift+tab",
        "previous pane",
    ),
    bind(
        Global,
        Action::Settings,
        "settings",
        "F2 · ctrl+comma",
        "settings",
    ),
    bind(Global, Action::Help, "help", "F1", "help"),
    bind(
        Global,
        Action::Copy,
        "copy",
        "ctrl+c",
        "copy note contents (or selection in the editor)",
    ),
    bind(Global, Action::Cut, "cut", "ctrl+x", "cut"),
    bind(Global, Action::Paste, "paste", "ctrl+v", "paste"),
    bind(
        Global,
        Action::SelectAll,
        "select_all",
        "ctrl+a",
        "select all (list · note)",
    ),
    bind(
        Global,
        Action::ReplaceNote,
        "replace_note",
        "ctrl+alt+r · F4",
        "replace all note text (confirms)",
    ),
    bind(
        Global,
        Action::CopyPath,
        "copy_path",
        "ctrl+y",
        "copy file path",
    ),
    bind(Global, Action::Quit, "quit", "ctrl+q", "quit"),
    doc(List, "q", "quit"),
    doc(List, "j/k ↑/↓", "move"),
    doc(List, "enter / l", "edit (pins the tab)"),
    doc(List, "/", "search"),
    doc(List, "d", "trash or delete (confirms)"),
    doc(List, "esc", "clear selection (search: then leave)"),
    doc(List, "u", "undo trash"),
    doc(List, "r", "restore (trash)"),
    doc(List, "R", "rename note"),
    doc(List, "m", "move to folder"),
    doc(List, "y", "duplicate"),
    doc(List, "ctrl+c", "copy note contents"),
    doc(List, "e", "export"),
    doc(List, "N", "new notes (one title per line)"),
    doc(List, "shift+↑/↓ J/K", "extend selection"),
    doc(List, "ctrl/cmd+click", "toggle note"),
    doc(List, "shift+click", "select a range"),
    doc(List, "s", "sort"),
    doc(List, "gg / G", "top / bottom"),
    doc(List, "? ,", "help / settings"),
    doc(
        List,
        "drag · drop on a folder",
        "move notes; drop on trash to delete",
    ),
    doc(Tree, "q", "quit"),
    doc(Tree, "enter", "filter"),
    doc(Tree, "space", "fold"),
    doc(Tree, "N / R / D", "new / rename / delete folder"),
    doc(Tree, "h / l", "list ← · filter → list"),
    doc(Editor, "ctrl+c", "copy the whole note, or the selection"),
    doc(Editor, "ctrl+a", "select all note text"),
    doc(Editor, "shift+←/→/↑/↓", "select text"),
    doc(
        Editor,
        "ctrl+alt+r · F4",
        "replace all note text (prompt + confirm)",
    ),
    doc(Editor, "ctrl+z", "undo"),
    doc(Editor, "esc", "back to list"),
    doc(Editor, "#… tab", "complete tag"),
    doc(Editor, "[[… tab", "complete link"),
    doc(Editor, "alt+enter", "follow [[link]] · backlinks"),
    doc(Editor, "enter", "continue list · empty item ends it"),
    doc(Editor, "alt+x", "toggle task (or click the box)"),
    doc(Editor, "tab / shift+tab", "nest / un-nest list item"),
    doc(Editor, "ctrl+click", "#tag → filter · [[link]] → open"),
];

/// Parse one chord such as `ctrl+alt+x`, `F5`, `shift+delete`, `/`.
pub fn parse_chord(text: &str) -> Option<Chord> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let mut mods = KeyModifiers::NONE;
    let mut rest = text;
    loop {
        let lower = rest.to_lowercase();
        let (m, len) = if lower.starts_with("ctrl+") {
            (KeyModifiers::CONTROL, 5)
        } else if lower.starts_with("alt+") {
            (KeyModifiers::ALT, 4)
        } else if lower.starts_with("shift+") {
            (KeyModifiers::SHIFT, 6)
        } else {
            break;
        };
        if rest.len() == len {
            break;
        }
        mods |= m;
        rest = &rest[len..];
    }
    let key = rest.to_lowercase();
    let code = match key.as_str() {
        "space" => KeyCode::Char(' '),
        "enter" | "return" => KeyCode::Enter,
        "esc" | "escape" => KeyCode::Esc,
        "tab" => KeyCode::Tab,
        "backtab" => KeyCode::BackTab,
        "backspace" => KeyCode::Backspace,
        "delete" | "del" => KeyCode::Delete,
        "insert" | "ins" => KeyCode::Insert,
        "home" => KeyCode::Home,
        "end" => KeyCode::End,
        "pgup" | "pageup" => KeyCode::PageUp,
        "pgdn" | "pagedown" => KeyCode::PageDown,
        "up" => KeyCode::Up,
        "down" => KeyCode::Down,
        "left" => KeyCode::Left,
        "right" => KeyCode::Right,
        "period" | "dot" => KeyCode::Char('.'),
        "comma" => KeyCode::Char(','),
        "slash" => KeyCode::Char('/'),
        f if f.len() >= 2 && f.starts_with('f') && f[1..].chars().all(|c| c.is_ascii_digit()) => {
            KeyCode::F(f[1..].parse().ok()?)
        }
        _ => {
            let mut chars = rest.chars();
            let c = chars.next()?;
            if chars.next().is_some() {
                return None;
            }
            KeyCode::Char(c)
        }
    };
    if code == KeyCode::Tab && mods.contains(KeyModifiers::SHIFT) {
        return Some(Chord {
            code: KeyCode::BackTab,
            mods: mods - KeyModifiers::SHIFT,
        });
    }
    Some(Chord { code, mods })
}

fn parse_chords(text: &str) -> Vec<Chord> {
    // Split on `·` and on `, ` so `alt+,` stays one chord while `ctrl+e, ctrl+t` still
    // lists two.
    text.split('·')
        .flat_map(|part| part.split(", "))
        .filter_map(parse_chord)
        .collect::<Vec<_>>()
}

pub fn chord_label(c: &Chord) -> String {
    let key = match c.code {
        KeyCode::Char(' ') => "space".to_string(),
        KeyCode::Char(ch) => ch.to_string(),
        KeyCode::Tab => "tab".to_string(),
        KeyCode::BackTab => "shift+tab".to_string(),
        KeyCode::F(n) => format!("F{n}"),
        KeyCode::Left => "←".to_string(),
        KeyCode::Right => "→".to_string(),
        KeyCode::Up => "↑".to_string(),
        KeyCode::Down => "↓".to_string(),
        KeyCode::PageUp => "pgup".to_string(),
        KeyCode::PageDown => "pgdn".to_string(),
        KeyCode::Enter => "enter".to_string(),
        KeyCode::Esc => "esc".to_string(),
        KeyCode::Backspace => "backspace".to_string(),
        KeyCode::Delete => "delete".to_string(),
        other => format!("{other:?}").to_lowercase(),
    };
    let mut out = String::new();
    if c.mods.contains(KeyModifiers::CONTROL) {
        out.push_str("ctrl+");
    }
    if c.mods.contains(KeyModifiers::ALT) {
        out.push_str("alt+");
    }
    if c.mods.contains(KeyModifiers::SHIFT) && !matches!(c.code, KeyCode::Char(_)) {
        out.push_str("shift+");
    }
    out.push_str(&key);
    out
}

/// One resolved row: the action, the chords that trigger it and the text help shows.
pub struct Entry {
    pub action: Action,
    pub scope: Scope,
    pub label: &'static str,
    pub chords: Vec<Chord>,
    pub keys: String,
}

pub struct Keymap {
    entries: Vec<Entry>,
    /// Override strings that could not be parsed, reported once at startup.
    pub warnings: Vec<String>,
}

impl Keymap {
    /// Build the table, applying `[keys]` overrides by action name. An unparsable or
    /// unknown override is reported and the default is kept.
    pub fn resolve(overrides: &BTreeMap<String, String>) -> Keymap {
        let mut warnings = Vec::new();
        let known: Vec<&str> = BINDINGS.iter().map(|b| b.name).collect();
        for name in overrides.keys() {
            if !known.contains(&name.as_str()) {
                warnings.push(format!("unknown key action {name:?}"));
            }
        }
        let entries = BINDINGS
            .iter()
            .map(|b| {
                let text = overrides
                    .get(b.name)
                    .filter(|_| !b.name.is_empty())
                    .map(String::as_str);
                let (chords, keys) = match text {
                    Some(t) => {
                        let chords = parse_chords(t);
                        if chords.is_empty() {
                            warnings.push(format!("unusable chord for {:?}: {t:?}", b.name));
                            (parse_chords(b.default), b.default.to_string())
                        } else {
                            let keys = chords
                                .iter()
                                .map(chord_label)
                                .collect::<Vec<_>>()
                                .join(" · ");
                            (chords, keys)
                        }
                    }
                    None => (parse_chords(b.default), b.default.to_string()),
                };
                Entry {
                    action: b.action,
                    scope: b.scope,
                    label: b.label,
                    chords: if b.action == Action::Doc {
                        Vec::new()
                    } else {
                        chords
                    },
                    keys,
                }
            })
            .collect();
        Keymap { entries, warnings }
    }

    /// Global action for a key event, if any.
    ///
    /// A binding that asks for Shift explicitly wins over one that does not. Otherwise Shift
    /// is ignored, so `F2` works whatever the layout puts behind it. Letters match
    /// case-insensitively so `ctrl+alt+r` still fires when the terminal reports `R`.
    pub fn action(&self, k: &KeyEvent) -> Option<Action> {
        let mask = KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SHIFT;
        let mods = k.modifiers & mask;
        let global = || {
            self.entries
                .iter()
                .filter(|e| e.scope == Scope::Global && e.action != Action::Doc)
        };
        let code_eq = |a: KeyCode, b: KeyCode| match (a, b) {
            (KeyCode::Char(x), KeyCode::Char(y)) => x.eq_ignore_ascii_case(&y),
            _ => a == b,
        };
        let exact = global()
            .find(|e| {
                e.chords
                    .iter()
                    .any(|c| code_eq(c.code, k.code) && c.mods == mods)
            })
            .map(|e| e.action);
        if exact.is_some() {
            return exact;
        }
        let relevant = mods - KeyModifiers::SHIFT;
        global()
            .find(|e| {
                e.chords
                    .iter()
                    .any(|c| code_eq(c.code, k.code) && c.mods == relevant)
            })
            .map(|e| e.action)
    }

    pub fn in_scope(&self, scope: Scope) -> impl Iterator<Item = &Entry> {
        self.entries.iter().filter(move |e| e.scope == scope)
    }
}

impl Default for Keymap {
    fn default() -> Self {
        Keymap::resolve(&BTreeMap::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(code: KeyCode, mods: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, mods)
    }

    #[test]
    fn chords_parse() {
        assert_eq!(
            parse_chord("ctrl+t"),
            Some(Chord {
                code: KeyCode::Char('t'),
                mods: KeyModifiers::CONTROL
            })
        );
        assert_eq!(
            parse_chord("F2"),
            Some(Chord {
                code: KeyCode::F(2),
                mods: KeyModifiers::NONE
            })
        );
        assert_eq!(
            parse_chord("shift+tab"),
            Some(Chord {
                code: KeyCode::BackTab,
                mods: KeyModifiers::NONE
            })
        );
        assert!(parse_chord("ctrl+nosuchkey").is_none());
        assert!(parse_chord("").is_none());
    }

    #[test]
    fn defaults_route_global_actions() {
        let km = Keymap::default();
        assert_eq!(
            km.action(&ev(KeyCode::Char('t'), KeyModifiers::CONTROL)),
            Some(Action::NewNote)
        );
        assert_eq!(
            km.action(&ev(KeyCode::Char('c'), KeyModifiers::CONTROL)),
            Some(Action::Copy)
        );
        assert_eq!(
            km.action(&ev(KeyCode::Char('q'), KeyModifiers::CONTROL)),
            Some(Action::Quit)
        );
        assert_eq!(
            km.action(&ev(KeyCode::Char('c'), KeyModifiers::CONTROL)),
            Some(Action::Copy)
        );
        assert_ne!(
            km.action(&ev(KeyCode::Char('c'), KeyModifiers::CONTROL)),
            Some(Action::Quit)
        );
        assert_eq!(km.action(&ev(KeyCode::Char('q'), KeyModifiers::NONE)), None);
        assert_eq!(
            km.action(&ev(KeyCode::F(2), KeyModifiers::SHIFT)),
            Some(Action::Settings)
        );
        assert_eq!(
            km.action(&ev(KeyCode::PageDown, KeyModifiers::CONTROL)),
            Some(Action::NextTab)
        );
        assert_eq!(
            km.action(&ev(KeyCode::Char(','), KeyModifiers::ALT)),
            Some(Action::PrevTab)
        );
        assert_eq!(
            km.action(&ev(
                KeyCode::Char('r'),
                KeyModifiers::CONTROL | KeyModifiers::ALT
            )),
            Some(Action::ReplaceNote)
        );
        assert_eq!(
            km.action(&ev(KeyCode::F(4), KeyModifiers::NONE)),
            Some(Action::ReplaceNote)
        );
        assert_eq!(km.action(&ev(KeyCode::Char('t'), KeyModifiers::NONE)), None);
    }

    #[test]
    fn overrides_replace_defaults_and_report_mistakes() {
        let mut o = BTreeMap::new();
        o.insert("new_note".to_string(), "ctrl+e".to_string());
        o.insert("quit".to_string(), "".to_string());
        o.insert("nope".to_string(), "ctrl+e".to_string());
        let km = Keymap::resolve(&o);
        assert_eq!(
            km.action(&ev(KeyCode::Char('e'), KeyModifiers::CONTROL)),
            Some(Action::NewNote)
        );
        assert_eq!(
            km.action(&ev(KeyCode::Char('t'), KeyModifiers::CONTROL)),
            None
        );
        assert_eq!(
            km.action(&ev(KeyCode::Char('q'), KeyModifiers::CONTROL)),
            Some(Action::Quit)
        );
        assert_eq!(km.warnings.len(), 2);
    }

    #[test]
    fn every_bound_action_has_at_least_one_chord() {
        let km = Keymap::default();
        for e in km.entries.iter().filter(|e| e.action != Action::Doc) {
            assert!(!e.chords.is_empty(), "{:?} has no chord", e.action);
        }
    }

    #[test]
    fn default_chords_do_not_collide() {
        let km = Keymap::default();
        let mut seen: Vec<(Chord, Action)> = Vec::new();
        for e in km.entries.iter().filter(|e| e.scope == Scope::Global) {
            for c in &e.chords {
                if let Some((_, other)) = seen.iter().find(|(s, _)| s == c) {
                    panic!(
                        "{} is bound to both {:?} and {:?}",
                        chord_label(c),
                        other,
                        e.action
                    );
                }
                seen.push((*c, e.action));
            }
        }
    }

    #[test]
    fn binding_names_are_unique() {
        let mut names: Vec<&str> = BINDINGS
            .iter()
            .map(|b| b.name)
            .filter(|n| !n.is_empty())
            .collect();
        names.sort_unstable();
        let before = names.len();
        names.dedup();
        assert_eq!(before, names.len());
    }
}
