//! Soft wrapping at word boundaries.
//!
//! tnotes patch: upstream edtui wraps at the last character that fits. Here a row is broken
//! after the last space that fits; a word longer than the width is still split hard.
//! `wrap_line` (mouse mapping), `wrap_spans` (rendering) and `row_count` (scrolling) all use
//! the same `break_points`, so screen rows agree everywhere.
//!
//! `hang` reserves columns on continuation rows so list items (and similar) keep a hanging
//! indent under the first-line marker/text start. The hang is applied at render/cursor time;
//! break points only shrink the content budget on those rows.

use crate::helper::char_width;
use ratatui_core::style::Style;
use ratatui_core::text::Span;

#[derive(Default)]
pub(crate) struct LineWrapper;

impl LineWrapper {
    /// Splits a given line width into multiple smaller widths, ensuring each width
    /// is no larger than the specified maximum width.
    pub(crate) fn determine_split(line_width: usize, max_width: usize) -> Vec<usize> {
        if line_width == 0 {
            return vec![0];
        }

        let mut remaining_width = line_width;
        let mut split_widths = Vec::new();

        while remaining_width > 0 {
            let current_chunk = std::cmp::min(remaining_width, max_width);
            split_widths.push(current_chunk);
            remaining_width = remaining_width.saturating_sub(max_width);
        }

        split_widths
    }

    /// Content width available on a visual row: full width on the first row, `max - hang`
    /// on continuations (at least 1 column so wrapping still progresses).
    fn row_budget(max_width: usize, hang: usize, first_row: bool) -> usize {
        let max_width = max_width.max(1);
        if first_row {
            max_width
        } else {
            max_width.saturating_sub(hang.min(max_width.saturating_sub(1))).max(1)
        }
    }

    /// Start index of every visual row of `line` (the first is always `0`).
    ///
    /// A row breaks after the last space that fits; the space stays at the end of the row
    /// so character counts add up to the line length (cursor mapping relies on that).
    /// `hang` shortens the budget on continuation rows for hanging indents.
    pub(crate) fn break_points(
        line: &[char],
        max_width: usize,
        tab_width: usize,
        hang: usize,
    ) -> Vec<usize> {
        let max_width = max_width.max(1);
        // Keep at least half the row for content so hanging indents never stall wrapping.
        let hang = hang.min(max_width.saturating_sub(1) / 2);
        let mut rows = vec![0];
        let mut row_start = 0;
        let mut width = 0;
        let mut last_space: Option<usize> = None;
        let mut first_row = true;

        for (i, &ch) in line.iter().enumerate() {
            let budget = Self::row_budget(max_width, hang, first_row);
            let w = char_width(ch, tab_width);
            if width + w > budget && i > row_start {
                if ch == ' ' {
                    // The overflowing space hangs at the end of this row. When it is the
                    // last char an empty row follows so the end-of-line cursor lands there.
                    let bp = i + 1;
                    rows.push(bp);
                    row_start = bp;
                    width = 0;
                    last_space = None;
                    first_row = false;
                    continue;
                }
                let bp = match last_space {
                    Some(sp) if sp >= row_start => sp + 1,
                    _ => i,
                };
                rows.push(bp);
                first_row = false;
                last_space = None;
                // Place `bp..=i` onto the new row, hard-splitting if the smaller
                // continuation budget cannot hold the carried chunk.
                let mut start = bp;
                loop {
                    let budget = Self::row_budget(max_width, hang, false);
                    let mut w = 0;
                    let mut end = start;
                    while end <= i {
                        let cw = char_width(line[end], tab_width);
                        if w + cw > budget && end > start {
                            break;
                        }
                        w += cw;
                        end += 1;
                    }
                    if end <= i {
                        start = end.max(start + 1);
                        rows.push(start);
                        continue;
                    }
                    row_start = start;
                    width = w;
                    break;
                }
                continue;
            }
            width += w;
            if ch == ' ' {
                last_space = Some(i);
            }
        }
        rows
    }

    /// Number of screen rows `line` occupies (at least 1).
    pub(crate) fn row_count(
        line: &[char],
        max_width: usize,
        tab_width: usize,
        hang: usize,
    ) -> usize {
        if line.is_empty() {
            return 1;
        }
        Self::break_points(line, max_width, tab_width, hang).len()
    }

    pub(crate) fn wrap_line(
        line: &[char],
        max_width: usize,
        tab_width: usize,
        hang: usize,
    ) -> Vec<Vec<char>> {
        if line.is_empty() {
            return Vec::new();
        }
        let bps = Self::break_points(line, max_width, tab_width, hang);
        bps.iter()
            .enumerate()
            .map(|(k, &start)| {
                let end = bps.get(k + 1).copied().unwrap_or(line.len());
                line[start..end].to_vec()
            })
            .collect()
    }

    pub(crate) fn wrap_spans(
        spans: Vec<Span<'_>>,
        max_width: usize,
        tab_width: usize,
        hang: usize,
    ) -> Vec<Vec<Span<'_>>> {
        // Flatten to (char, style), wrap the chars, rebuild spans per row.
        let cells: Vec<(char, Style)> = spans
            .iter()
            .flat_map(|s| s.content.chars().map(move |c| (c, s.style)))
            .collect();
        let chars: Vec<char> = cells.iter().map(|(c, _)| *c).collect();
        if chars.is_empty() {
            return Vec::new();
        }
        let bps = Self::break_points(&chars, max_width, tab_width, hang);
        bps.iter()
            .enumerate()
            .map(|(k, &start)| {
                let end = bps.get(k + 1).copied().unwrap_or(cells.len());
                let mut row: Vec<Span<'_>> = Vec::new();
                let mut text = String::new();
                let mut style: Option<Style> = None;
                for &(c, st) in &cells[start..end] {
                    if style != Some(st) {
                        if let Some(s) = style {
                            row.push(Span::styled(std::mem::take(&mut text), s));
                        }
                        style = Some(st);
                    }
                    text.push(c);
                }
                if let Some(s) = style {
                    row.push(Span::styled(text, s));
                }
                row
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn break_points_invariants() {
        let samples = [
            "hello big world",
            "a b c d e f g h i j k l m n o p",
            "   leading spaces here",
            "trailing spaces   ",
            "x",
            "",
            "abcdefghijklmnopqrstuvwxyz",
            "ab cd ef gh ij kl mn op qr st",
            "wide 你好世界 chars 你好 mixed words here",
            "tab\there\tand\tmore",
            "a  b   c    d     e",
        ];
        for s in samples {
            let line: Vec<char> = s.chars().collect();
            for w in 1usize..12 {
                for hang in [0usize, 2, 4] {
                    let effective_hang = hang.min(w.saturating_sub(1) / 2);
                    let bps = LineWrapper::break_points(&line, w, 4, hang);
                    assert_eq!(bps[0], 0, "{s:?} w={w} hang={hang}");
                    for k in 1..bps.len() {
                        assert!(
                            bps[k] > bps[k - 1] && bps[k] <= line.len(),
                            "{s:?} w={w} hang={hang} bps={bps:?}"
                        );
                    }
                    let rows = LineWrapper::wrap_line(&line, w, 4, hang);
                    let total: usize = rows.iter().map(Vec::len).sum();
                    assert_eq!(total, line.len(), "{s:?} w={w} hang={hang}");
                    for (k, r) in rows.iter().enumerate() {
                        assert!(
                            !r.is_empty() || k + 1 == rows.len(),
                            "{s:?} w={w} hang={hang}"
                        );
                        let budget = LineWrapper::row_budget(w, effective_hang, k == 0);
                        let width: usize = r.iter().map(|&c| char_width(c, 4)).sum();
                        let hanging = r.last() == Some(&' ');
                        assert!(
                            width <= budget || r.len() == 1 || hanging,
                            "{s:?} w={w} hang={hang} row={:?}",
                            r.iter().collect::<String>()
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn wraps_at_spaces() {
        let line: Vec<char> = "hello big world".chars().collect();
        let rows = LineWrapper::wrap_line(&line, 9, 4, 0);
        let rows: Vec<String> = rows.iter().map(|r| r.iter().collect()).collect();
        assert_eq!(rows, vec!["hello big ", "world"]);
        assert_eq!(rows.iter().map(String::len).sum::<usize>(), line.len());
    }

    #[test]
    fn hang_shortens_continuation_budget() {
        // "1. hello world" with hang 3 → first row can use full width, next rows indent.
        let line: Vec<char> = "1. hello world".chars().collect();
        let rows = LineWrapper::wrap_line(&line, 10, 4, 3);
        let rows: Vec<String> = rows.iter().map(|r| r.iter().collect()).collect();
        assert_eq!(rows, vec!["1. hello ", "world"]);
        // Without hang, "world" would still fit differently; with hang=3 the
        // continuation budget is 7 so "world" is alone on the second row.
        assert_eq!(LineWrapper::row_count(&line, 10, 4, 3), 2);
    }

    #[test]
    fn splits_long_words_hard() {
        let line: Vec<char> = "abcdefghij".chars().collect();
        let rows = LineWrapper::wrap_line(&line, 4, 4, 0);
        let rows: Vec<String> = rows.iter().map(|r| r.iter().collect()).collect();
        assert_eq!(rows, vec!["abcd", "efgh", "ij"]);
    }

    #[test]
    fn spans_keep_styles() {
        let spans = vec![Span::raw("Hello "), Span::raw("World")];
        let wrapped = LineWrapper::wrap_spans(spans, 6, 0, 0);
        assert_eq!(wrapped[0], vec![Span::raw("Hello ")]);
        assert_eq!(wrapped[1], vec![Span::raw("World")]);
    }

    #[test]
    fn determine_split_counts() {
        assert_eq!(LineWrapper::determine_split(5, 3), vec![3, 2]);
        assert_eq!(LineWrapper::determine_split(6, 3), vec![3, 3]);
    }
}
