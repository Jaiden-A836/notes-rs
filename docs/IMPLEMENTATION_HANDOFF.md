# notes-rs — Stage 1 Implementation Handoff

Stage 1 integrated an upstream Rust TUI notes app as the foundation for
`notes-rs`. This document orients the Stage 2 implementer.

## Upstream provenance

- **Primary base: tnotes** — https://github.com/0x1ocean/tnotes
  commit `0c403a84269eeb53e762a18f04e5c28c6e29d669`, MIT license.
  `src/`, `vendor/edtui/`, and `tests/` are adapted from this project.
- **Vendored editor: edtui-tnotes** (fork of `edtui`), at `vendor/edtui/`,
  MIT license, Copyright (c) 2023 Philipp Reiter.
- **Reference only: deez-notes** — https://github.com/BaLaurent/deez-notes
  commit `bb98ffa0e356fba5317f9251f23edc2f0d4c9102`. Inspected for folder
  trees, fuzzy search, tagging, and theming; tnotes already covers all of
  this, so nothing was copied from it.

Full license texts are in `THIRD_PARTY_NOTICES.md`.

## What changed from upstream

- Package/binary renamed `tnotes` → `notes-rs` in `Cargo.toml` (`[[bin]]`
  added since package and crate name diverge from a bare `cargo new`
  convention is not needed — name matches, binary name matches).
- `description` set to the project's GitHub description; version reset to
  `0.1.0`; `homepage`/upstream `repository` URL removed/replaced.
- User-facing strings and on-disk paths renamed from `tnotes` to
  `notes-rs`: config file now `$XDG_CONFIG_HOME/notes-rs/config.toml`,
  session state `.../notes-rs/state.toml` (see `src/config.rs:247`,
  `src/session.rs:31`), menu/overlay copy, and the "folder not configured"
  CLI error message.
- No functional/architectural changes beyond the rename.

## Architecture (as inherited)

```
src/main.rs      — entry point: clap parsing, config load, TUI bootstrap
src/config.rs    — Config struct, TOML load/save, roots resolution,
                    platform config dir via `dirs::config_dir()`
src/store.rs     — Store: in-memory index of notes loaded from root dirs
src/note.rs      — Note model (title, tags, links, path, mtime)
src/index.rs     — tag tree + fuzzy search (nucleo-matcher) indexing
src/session.rs   — persisted UI session state (open tabs, scroll, etc.)
src/watch.rs     — filesystem watcher (notify crate) → change events
src/cli/         — headless subcommands (ls, search, cat, new, write,
                    append, trash, restore), with --json output
src/app/         — TUI application state and update logic
  mod.rs         — App struct, the main event loop (`App::run`, line 365)
  keys.rs/keymap.rs — keyboard handling, Emacs/Vim keymaps
  mouse.rs       — mouse event handling (click, drag, scroll, resize)
  navigate.rs, browser.rs, folders.rs, tabs.rs — sidebar/tab navigation
  notes.rs, persist.rs, links.rs, sync.rs — note CRUD, disk sync, [[links]]
  markdown.rs    — markdown tag/link parsing
  menu.rs, popup.rs, picker.rs, settings/ — overlay UI state
src/ui/          — ratatui rendering
  mod.rs         — top-level layout + `pub mod theme` (theme/palette types)
  editor.rs, navigator.rs, status.rs, tabs.rs, overlays.rs, settings.rs
vendor/edtui/    — vendored fork of the `edtui` text-editing widget,
                    packaged as `edtui-tnotes`; provides the built-in
                    Markdown editor widget with mouse support (features
                    `mouse-support`, `arboard` for clipboard)
tests/cli.rs     — black-box CLI integration tests (spawns the built
                    binary via `env!("CARGO_BIN_EXE_notes-rs")`)
```

## Editor integration

The built-in editor is `edtui` (vendored as `edtui-tnotes` at
`vendor/edtui/`, path-dependency in `Cargo.toml`). It is wired into
`src/ui/editor.rs` / `src/app/mod.rs`. It was kept as-is; no alternative
(`tui-textarea`, `ratatui-textarea`) was evaluated since no blocker was
found.

## TUI event loop & mouse handling

- Event loop: `App::run` in `src/app/mod.rs:365`. Standard ratatui
  draw/poll-event loop; dispatches to keyboard (`src/app/keys.rs`) and
  mouse (`src/app/mouse.rs`) handlers, plus filesystem-watch events from
  `src/watch.rs`.
- Mouse: `crossterm`'s `EnableMouseCapture` is turned on in `main.rs`;
  `src/app/mouse.rs` handles clicks on the sidebar/tabs/separator, drag to
  resize the sidebar, and scroll.

## Storage layout

- Notes: plain `.md` files under one or more configured root folders
  (`cfg.roots`, `Vec<PathBuf>`). Folders in the UI are real directories.
  No database; search/tag/link indexes are rebuilt in memory from disk at
  startup and on file-watch events — nothing is cached to disk.
- Trash: `<root>/.Trash/`.
- Config: `dirs::config_dir()/notes-rs/config.toml` (TOML, `src/config.rs`).
- Session state: `dirs::config_dir()/notes-rs/state.toml` (open tabs,
  per-note scroll/cursor, collapsed tag nodes).
- `--dir <path>` (CLI flag) overrides configured roots for the session
  without writing to config (`roots_fixed`).
- First run with no config and no `--dir`: `roots` stays empty and the UI
  is expected to ask the user where notes live (see `config::load`).

## Theme / customization points for Stage 2

`src/ui/mod.rs:18`, `pub mod theme` — holds `Palette` and theme init
(`ui::theme::init(cfg.theme)` called from `main.rs`). This is the
integration point for the planned "Industrial Forge" theme; it is
**not implemented in Stage 1** per the mission brief. `Config::Appearance`
(`src/config.rs`) holds display options (compact mode, sidebar width, tab
numbering, date format) that any new theme/appearance work should extend
rather than replace.

## Build & run

```
cargo build              # debug build
cargo run -- --help      # headless CLI help
cargo run -- <folder>    # launch TUI on a folder
cargo test                # 74 tests, all passing
cargo clippy --all-targets   # clean, no warnings
```

Binary name: `notes-rs` (`target/debug/notes-rs` /
`target/release/notes-rs`).

## Verified in Stage 1

- `cargo check` / `cargo build`: pass.
- `cargo test`: 74/74 pass (some CLI tests are timing-sensitive under full
  parallel runs and may rarely need a retry — this is a pre-existing
  characteristic of the upstream test harness, not a regression).
- `cargo clippy --all-targets`: no warnings or errors.
- Headless CLI smoke test: `new`, `ls`, `cat` round-trip verified manually.
- TUI bootstrap: `ratatui::init()`/`restore()` and mouse-capture
  enable/disable sequences were confirmed to fire correctly. A full
  interactive keyboard/mouse session was **not** verified in this
  environment — the sandboxed shell has no attached real TTY, so
  crossterm's raw-mode input reader fails to initialize
  (`Error: Failed to initialize input reader`). This is an environment
  limitation, not an application defect (unmodified upstream code path).
  **Stage 2 should do a real interactive smoke test in an actual
  terminal before relying on this further.**

## Known gap: formatting

`cargo fmt --all -- --check` reports diffs inside `vendor/edtui/` and a
couple of `src/app/` files. This reproduces identically against a
pristine, unmodified upstream `tnotes` checkout at the pinned commit —
it is a pre-existing formatting drift against the locally installed
`rustfmt` version, not something introduced during integration. Per the
brief's "do not restyle a mature component for stylistic consistency"
guidance, this was left as-is rather than reformatted. Stage 2 can decide
whether to pin a `rustfmt.toml`/toolchain version or accept the drift.

## Missing / Stage 2 scope

- Industrial Forge theme (full implementation).
- `notes-rs` branding beyond CLI/config strings (no README.md yet —
  intentionally not written in Stage 1 to avoid scope creep; add one
  before `cargo publish`).
- Any new product requirements from the Stage 2 brief not already present
  in the inherited tnotes feature set (folders, tags, `[[links]]`, fuzzy
  search, JSON CLI, Markdown editor, mouse support, file-watch sync,
  trash/restore are already implemented upstream).
- Windows: builds use only cross-platform crates (`dirs`, `notify`,
  `crossterm` via `ratatui`), but no actual Windows build/test has been
  performed — only macOS has been verified in this environment.

## Platform limitations

- Verified on macOS (Darwin) only; Linux/Windows builds are expected to
  work given the cross-platform dependency set but are unverified.
