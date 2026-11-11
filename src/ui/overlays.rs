//! Centered overlays: confirm, prompt, picker, backlinks, browser, context menu.

use super::*;

pub(super) fn draw_confirm(
    f: &mut Frame,
    app: &App,
    area: Rect,
    action: &ConfirmAction,
    hits: &mut Hits,
) {
    let question = match action {
        ConfirmAction::Purge(_) => "delete this note permanently?".to_string(),
        ConfirmAction::TrashNotes(p) => format!(
            "move {} {} to trash?",
            p.len(),
            if p.len() == 1 { "note" } else { "notes" }
        ),
        ConfirmAction::PurgeNotes(p) => format!(
            "delete {} {} permanently?",
            p.len(),
            if p.len() == 1 { "note" } else { "notes" }
        ),
        ConfirmAction::DeleteNotes { trash, purge } => format!(
            "move {} {} to trash and delete {} {} permanently?",
            trash.len(),
            if trash.len() == 1 { "note" } else { "notes" },
            purge.len(),
            if purge.len() == 1 { "note" } else { "notes" }
        ),
        ConfirmAction::DeleteFolder(d) => format!(
            "delete folder \"{}\" and move its notes to trash?",
            d.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        ),
        ConfirmAction::RemoveRoot(i) => format!(
            "remove \"{}\" from notes-rs? (files stay on disk)",
            app.store
                .roots
                .get(*i)
                .map(|r| r.name.clone())
                .unwrap_or_default()
        ),
        ConfirmAction::ClearNoteBody => {
            "clear the ENTIRE note body?\n(ctrl+z undoes after)".to_string()
        }
        ConfirmAction::ReplaceNoteBody(text) => {
            if text.is_empty() {
                "replace the ENTIRE note with nothing?\n(ctrl+z undoes after)".to_string()
            } else {
                let lines = text.lines().count().max(1);
                let chars = text.chars().count();
                format!(
                    "replace the ENTIRE note with:\n{lines} line{} · {chars} char{}\n(ctrl+z undoes after)",
                    if lines == 1 { "" } else { "s" },
                    if chars == 1 { "" } else { "s" },
                )
            }
        }
    };
    let yes = " enter / y · yes ";
    let no = " n / esc · no ";
    let w = area
        .width
        .min(56)
        .max(yes.len() as u16 + no.len() as u16 + 6);
    let wrap_w = (w as usize).saturating_sub(4).max(12);
    let lines = wrap_text(&question, wrap_w);
    let h = (lines.len() as u16 + 4).min(area.height);
    let rect = centered(area, w, h);
    f.render_widget(Clear, rect);
    let block = Block::new()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(err()))
        .style(Style::new().bg(surface()));
    let inner = block.inner(rect);
    f.render_widget(block, rect);
    hits.overlay = rect;
    hits.overlay_rows.clear();
    let text_h = inner.height.saturating_sub(2);
    let mut para = Vec::with_capacity(lines.len());
    for line in lines.iter().take(text_h as usize) {
        para.push(Line::from(Span::styled(
            format!(" {line}"),
            Style::new().fg(text_primary()),
        )));
    }
    f.render_widget(
        Paragraph::new(para),
        Rect::new(inner.x, inner.y, inner.width, text_h),
    );
    let by = inner.y + text_h;
    let foot = Rect::new(inner.x, by, inner.width, 1);
    draw_pair_buttons(
        f,
        foot,
        hits,
        PairButtons {
            accept: yes,
            cancel: no,
            accept_bg: err(),
            clear_rows: false,
        },
    );
}

pub(super) fn draw_prompt(
    f: &mut Frame,
    app: &mut App,
    area: Rect,
    kind: &PromptKind,
    hits: &mut Hits,
) {
    let name = |p: &std::path::Path| {
        p.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    let title = match kind {
        PromptKind::NewFolder(d) => format!(" new folder in {} ", app.store.folder_label(d)),
        PromptKind::RenameFolder(d) => format!(" rename {} ", name(d)),
        PromptKind::NewRoot(p) => format!(" new folder in {} ", config::contract_tilde(p)),
        PromptKind::Template => " new note template (\\n for newline) ".to_string(),
        PromptKind::RenameNote(_) => " rename note ".to_string(),
        PromptKind::Export(p) => format!(
            " export {} {} to ",
            p.len(),
            if p.len() == 1 { "note" } else { "notes" }
        ),
        PromptKind::ReplaceNote => " REPLACE ALL TEXT · then confirms ".to_string(),
    };
    let replace = matches!(kind, PromptKind::ReplaceNote);
    let (ok_label, hint) = if replace {
        (
            "replace",
            " enter replace · shift+enter newline · or click ",
        )
    } else {
        ("ok", " enter ok · esc cancel · or click ")
    };
    let rect = centered(
        area,
        if replace { 72 } else { 60 },
        if replace { 16 } else { 5 },
    );
    f.render_widget(Clear, rect);
    let block = overlay_block(title, hint.into());
    let inner = block.inner(rect);
    f.render_widget(block, rect);
    hits.overlay = rect;
    if inner.width < 3 || inner.height < 2 {
        return;
    }
    let field_h = if replace {
        inner.height.saturating_sub(2)
    } else {
        1
    };
    let field = Rect::new(inner.x + 1, inner.y, inner.width.saturating_sub(2), field_h);
    render_field_wrap(f, &mut app.prompt, field, replace);
    draw_prompt_buttons(f, inner, hits, ok_label);
}

pub(super) fn draw_new_notes(
    f: &mut Frame,
    app: &App,
    area: Rect,
    batch: &crate::app::NotesBatch,
    hits: &mut Hits,
) {
    use crate::app::{NEW_NOTES_ADD, NEW_NOTES_CANCEL, NEW_NOTES_CREATE};
    let ready = batch.rows.iter().filter(|r| !r.trim().is_empty()).count();
    let title = format!(
        " new notes in {} · {ready} ready ",
        app.store.folder_label(&batch.dir)
    );
    let hint = " enter new row · ctrl+s create · esc cancel ";
    let h = (batch.rows.len() as u16 + 6).clamp(8, 20).min(area.height);
    let rect = centered(area, 56.min(area.width), h);
    f.render_widget(Clear, rect);
    let block = overlay_block(title, hint.into());
    let inner = block.inner(rect);
    f.render_widget(block, rect);
    hits.overlay = rect;
    hits.overlay_rows.clear();
    if inner.width < 8 || inner.height < 4 {
        return;
    }
    let foot_h = 2u16;
    let add_h = 1u16;
    let list_h = inner.height.saturating_sub(foot_h + add_h).max(1);
    let room = list_h as usize;
    let start = batch.row.saturating_sub(room / 2);
    for (y, (i, name)) in (inner.y..).zip(batch.rows.iter().enumerate().skip(start).take(room)) {
        if y >= inner.y + list_h {
            break;
        }
        let on = i == batch.row;
        let num = format!("{:>2}. ", i + 1);
        let row = Rect::new(inner.x + 1, y, inner.width.saturating_sub(2), 1);
        hits.overlay_rows.push((i, row));
        f.render_widget(
            Span::styled(&num, Style::new().fg(if on { accent() } else { muted() })),
            Rect::new(row.x, row.y, num.len() as u16, 1),
        );
        let field_x = row.x + num.len() as u16;
        let field_w = row.width.saturating_sub(num.len() as u16);
        let field = Rect::new(field_x, row.y, field_w, 1);
        if on {
            let chars: Vec<char> = name.chars().collect();
            let cursor = batch.cursor.min(chars.len());
            let before: String = chars[..cursor].iter().collect();
            let at = chars.get(cursor).copied().unwrap_or(' ');
            let after: String = if cursor < chars.len() {
                chars[cursor + 1..].iter().collect()
            } else {
                String::new()
            };
            let mut spans = vec![Span::styled(
                truncate(&before, field_w as usize),
                Style::new().fg(text_primary()),
            )];
            let used = before.chars().count().min(field_w as usize);
            if used < field_w as usize {
                spans.push(Span::styled(
                    at.to_string(),
                    Style::new().fg(background()).bg(accent()),
                ));
                let rest = field_w as usize - used - 1;
                if rest > 0 {
                    spans.push(Span::styled(
                        truncate(&after, rest),
                        Style::new().fg(text_primary()),
                    ));
                }
            }
            f.render_widget(Line::from(spans), field);
        } else {
            let placeholder = if name.is_empty() {
                "name…"
            } else {
                name.as_str()
            };
            f.render_widget(
                Span::styled(
                    truncate(placeholder, field_w as usize),
                    Style::new().fg(if name.is_empty() {
                        muted()
                    } else {
                        text_primary()
                    }),
                ),
                field,
            );
        }
    }
    let add = Rect::new(
        inner.x + 1,
        inner.y + list_h,
        10.min(inner.width.saturating_sub(2)),
        1,
    );
    f.render_widget(Span::styled(" + add row ", Style::new().fg(muted())), add);
    hits.overlay_rows.push((NEW_NOTES_ADD, add));
    let foot = Rect::new(inner.x, inner.bottom().saturating_sub(1), inner.width, 1);
    let create = " create ";
    let cancel = " cancel ";
    let ok_rect = Rect::new(foot.x + 1, foot.y, create.len() as u16, 1);
    let cancel_rect = Rect::new(ok_rect.right() + 2, foot.y, cancel.len() as u16, 1);
    f.render_widget(
        Span::styled(
            create,
            Style::new()
                .bg(accent())
                .fg(background())
                .add_modifier(Modifier::BOLD),
        ),
        ok_rect,
    );
    f.render_widget(
        Span::styled(cancel, Style::new().bg(surface_raised())),
        cancel_rect,
    );
    hits.overlay_rows.push((NEW_NOTES_CREATE, ok_rect));
    hits.overlay_rows.push((NEW_NOTES_CANCEL, cancel_rect));
    if let Some(message) = &batch.error {
        let err_y = foot.y.saturating_sub(1);
        if err_y > inner.y {
            f.render_widget(
                Span::styled(
                    truncate(&format!(" {message}"), inner.width as usize),
                    Style::new().fg(err()),
                ),
                Rect::new(inner.x, err_y, inner.width, 1),
            );
        }
    }
}

pub(super) fn draw_picker(
    f: &mut Frame,
    app: &mut App,
    area: Rect,
    notes: &[std::path::PathBuf],
    hits: &mut Hits,
) {
    let title = if notes.len() == 1 {
        app.note_by_path(&notes[0])
            .map(|(n, _)| format!(" move \"{}\" to ", truncate(&n.file_title(), 40)))
            .unwrap_or_else(|| " move note to ".to_string())
    } else {
        format!(" move {} notes to ", notes.len())
    };
    let rect = centered(area, 60, 14);
    f.render_widget(Clear, rect);
    let block = overlay_block(title, " enter move · esc cancel ".into());
    let inner = block.inner(rect);
    f.render_widget(block, rect);
    hits.overlay = rect;
    hits.overlay_rows.clear();
    if inner.width < 5 || inner.height < 2 {
        return;
    }
    f.render_widget(
        Span::styled(" / ", Style::new().fg(accent())),
        Rect::new(inner.x, inner.y, 3, 1),
    );
    render_field(
        f,
        &mut app.picker_query,
        Rect::new(inner.x + 3, inner.y, inner.width - 3, 1),
    );
    let body = Rect::new(inner.x, inner.y + 1, inner.width, inner.height - 1);
    let cap = body.height as usize;
    let offset = app.picker_sel.saturating_sub(cap - 1);
    let mut lines = Vec::with_capacity(cap);
    for (i, dir) in app.picker_rows.iter().enumerate().skip(offset).take(cap) {
        let label = truncate(&app.store.folder_label(dir), inner.width as usize - 2);
        if i == app.picker_sel {
            lines.push(Line::from(vec![
                Span::styled(" ▎", Style::new().fg(accent())),
                Span::styled(
                    label,
                    Style::new().fg(accent()).add_modifier(Modifier::BOLD),
                ),
            ]));
        } else {
            lines.push(Line::from(Span::raw(format!("  {label}"))));
        }
        hits.overlay_rows.push((
            i,
            Rect::new(body.x, body.y + (i - offset) as u16, body.width, 1),
        ));
    }
    if app.picker_rows.is_empty() {
        lines.push(Line::from(Span::styled(
            "  no other folders",
            Style::new().fg(muted()),
        )));
    }
    f.render_widget(Paragraph::new(lines), body);
}

/// Notes linking to `path`; enter opens the selected one.
pub(super) fn draw_backlinks(
    f: &mut Frame,
    app: &App,
    area: Rect,
    path: &std::path::Path,
    hits: &mut Hits,
) {
    let title = app
        .note_by_path(path)
        .map(|(n, _)| n.file_title().into_owned())
        .unwrap_or_else(|| {
            path.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        });
    let h = (app.backlink_rows.len() as u16 + 2).clamp(3, 14);
    let rect = centered(area, 60, h);
    f.render_widget(Clear, rect);
    let block = overlay_block(
        format!(" ↩ links to \"{}\" ", truncate(&title, 40)),
        " enter open · esc close ".into(),
    );
    let inner = block.inner(rect);
    f.render_widget(block, rect);
    hits.overlay = rect;
    hits.overlay_rows.clear();
    if inner.width < 5 || inner.height < 1 {
        return;
    }
    let cap = inner.height as usize;
    let offset = app.backlink_sel.saturating_sub(cap - 1);
    let mut lines = Vec::with_capacity(cap);
    for (i, p) in app.backlink_rows.iter().enumerate().skip(offset).take(cap) {
        let note_title = app
            .note_by_path(p)
            .map(|(n, _)| n.file_title().into_owned())
            .unwrap_or_default();
        let folder = p
            .parent()
            .map(|d| app.store.folder_label(d))
            .unwrap_or_default();
        let w = inner.width as usize - 2;
        let label = truncate(&note_title, w.saturating_sub(folder.chars().count() + 2));
        let (marker, style) = if i == app.backlink_sel {
            (" ▎", Style::new().fg(accent()).add_modifier(Modifier::BOLD))
        } else {
            ("  ", Style::new())
        };
        lines.push(Line::from(vec![
            Span::styled(marker, Style::new().fg(accent())),
            Span::styled(label, style),
            Span::styled(format!("  {folder}"), Style::new().fg(muted())),
        ]));
        hits.overlay_rows.push((
            i,
            Rect::new(inner.x, inner.y + (i - offset) as u16, inner.width, 1),
        ));
    }
    f.render_widget(Paragraph::new(lines), inner);
}

pub(super) fn draw_menu(f: &mut Frame, area: Rect, menu: &Menu, hits: &mut Hits) {
    let label_w = menu
        .items
        .iter()
        .map(|i| i.label.chars().count())
        .max()
        .unwrap_or(0);
    let has_keys = menu.items.iter().any(|i| i.key.is_some());
    // " label   k " + borders
    let inner_w = label_w + 2 + if has_keys { 4 } else { 0 };
    let w = (inner_w as u16 + 2).min(area.width);
    let h = (menu.items.len() as u16 + 2).min(area.height);
    let x = menu.at.x.min(area.right().saturating_sub(w));
    let y = if menu.at.y + 1 + h <= area.bottom() {
        menu.at.y + 1
    } else {
        menu.at.y.saturating_sub(h)
    };
    let rect = Rect::new(x, y.max(area.y), w, h);
    f.render_widget(Clear, rect);
    let block = Block::new()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(border()))
        .style(Style::new().bg(surface()));
    let inner = block.inner(rect);
    f.render_widget(block, rect);
    hits.overlay = rect;
    hits.overlay_rows.clear();
    let lines: Vec<Line> = menu
        .items
        .iter()
        .enumerate()
        .map(|(i, it)| {
            let selected = i == menu.sel;
            let base = if selected {
                Style::new().bg(surface_raised()).fg(accent())
            } else {
                Style::new()
            };
            let key = it
                .key
                .map(|k| {
                    if k == ' ' {
                        "␣".to_string()
                    } else {
                        k.to_string()
                    }
                })
                .unwrap_or_default();
            let pad = label_w.saturating_sub(it.label.chars().count());
            let mut spans = vec![Span::styled(
                format!(" {}{} ", it.label, " ".repeat(pad)),
                base,
            )];
            if has_keys {
                let key_style = if selected {
                    base
                } else {
                    Style::new().fg(muted())
                };
                spans.push(Span::styled(format!("{key:>3} "), key_style));
            }
            hits.overlay_rows
                .push((i, Rect::new(inner.x, inner.y + i as u16, inner.width, 1)));
            Line::from(spans)
        })
        .collect();
    f.render_widget(Paragraph::new(lines), inner);
}

pub(super) fn draw_browser(f: &mut Frame, app: &mut App, area: Rect, hits: &mut Hits) {
    let dim_s = Style::new().fg(muted());
    let rect = centered(area, 66, 20);
    f.render_widget(Clear, rect);
    let title = if app.browser.first_run {
        " where are your notes? "
    } else {
        " add folder "
    };
    let block = overlay_block(
        title.into(),
        " enter open · tab add this folder · alt+. hidden · esc ".into(),
    );
    let inner = block.inner(rect);
    f.render_widget(block, rect);
    hits.overlay = rect;
    hits.overlay_rows.clear();
    hits.crumbs.clear();
    if inner.width < 10 || inner.height < 4 {
        return;
    }

    // Breadcrumb: ` / › home › roma › Documents `, each segment clickable.
    let mut spans: Vec<Span> = Vec::new();
    let mut x = inner.x + 1;
    let crumbs = app.browser.crumbs.clone();
    for (i, p) in crumbs.iter().enumerate() {
        let label = Browser::crumb_label(p);
        let last = i + 1 == crumbs.len();
        let style = if last {
            Style::new().add_modifier(Modifier::BOLD)
        } else {
            dim_s
        };
        let w = label.chars().count() as u16;
        hits.crumbs.push(Rect::new(x, inner.y, w, 1));
        spans.push(Span::styled(label, style));
        x += w;
        if !last {
            spans.push(Span::styled(" › ", dim_s));
            x += 3;
        }
    }
    f.render_widget(
        Line::from(spans),
        Rect::new(inner.x + 1, inner.y, inner.width - 2, 1),
    );

    // Filter field.
    let field_y = inner.y + 1;
    f.render_widget(
        Span::styled(" / ", dim_s),
        Rect::new(inner.x, field_y, 3, 1),
    );
    render_field(
        f,
        &mut app.browser.query,
        Rect::new(inner.x + 3, field_y, inner.width - 3, 1),
    );

    // Rows.
    let body = Rect::new(inner.x, inner.y + 2, inner.width, inner.height - 2);
    let cap = body.height as usize;
    let sel = app.browser.sel;
    let offset = sel.saturating_sub(cap - 1);
    let rows = app.browser.rows.clone();
    let here = config::contract_tilde(&app.browser.dir);
    let w = body.width as usize;
    let mut lines: Vec<Line> = Vec::with_capacity(cap);
    for (i, row) in rows.iter().enumerate().skip(offset).take(cap) {
        let base = if i == sel {
            Style::new().bg(surface_raised()).fg(accent())
        } else {
            Style::new()
        };
        let marker = Span::styled(
            if i == sel { "▎" } else { " " },
            if i == sel {
                Style::new().fg(accent())
            } else {
                dim_s
            },
        );
        let line = match row {
            DirRow::AddHere => {
                let text = format!(
                    " add this folder  {}",
                    truncate(&here, w.saturating_sub(20))
                );
                Line::from(vec![
                    marker,
                    Span::styled(
                        format!("{text:<w$}", w = w - 1),
                        base.add_modifier(Modifier::BOLD),
                    ),
                ])
            }
            DirRow::Up => Line::from(vec![
                marker,
                Span::styled(format!("{:<w$}", " ..", w = w - 1), base),
            ]),
            DirRow::Dir(d) => {
                let name = d
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let count = Browser::count_label(app.browser.count(d));
                let name_w = w.saturating_sub(count.chars().count() + 3);
                let name = truncate(&name, name_w);
                let pad = name_w.saturating_sub(name.chars().count());
                Line::from(vec![
                    marker,
                    Span::styled(format!(" {name}{}", " ".repeat(pad)), base),
                    Span::styled(format!("{count} "), if i == sel { base } else { dim_s }),
                ])
            }
            DirRow::CreateDefault => {
                let text = format!(
                    " create {}  (recommended)",
                    config::contract_tilde(&config::default_notes_dir())
                );
                Line::from(vec![
                    marker,
                    Span::styled(
                        format!("{text:<w$}", w = w - 1),
                        base.add_modifier(Modifier::BOLD),
                    ),
                ])
            }
            DirRow::NewFolder => Line::from(vec![
                marker,
                Span::styled(
                    format!("{:<w$}", " + new folder here…", w = w - 1),
                    if i == sel { base } else { dim_s },
                ),
            ]),
        };
        lines.push(line);
        hits.overlay_rows.push((
            i,
            Rect::new(body.x, body.y + (i - offset) as u16, body.width, 1),
        ));
    }
    f.render_widget(Paragraph::new(lines), body);
}
