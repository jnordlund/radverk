//! Map display rows back to the original document. Neither wrapping nor folding
//! changes the input used for editing, execution, sharing, undo or file saves.
use super::{Editor, EditorMode, EditorState, Highlight, INDENT, Index2, Lines, context};
use ratatui::layout::{Position, Rect};
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

#[derive(Clone, Copy, Default)]
pub(super) struct Row {
    pub line: usize,
    pub start: usize,
    pub end: usize,
    last: bool,
}

impl Row {
    fn contains(self, point: Index2) -> bool {
        self.line == point.row
            && self.start <= point.col
            && (point.col < self.end || self.last && point.col == self.end)
    }
}

#[derive(Default)]
pub(super) struct View {
    pub wrap: bool,
    fold: Option<Range<usize>>,
    pub revision: u64,
    pub rows: Vec<Row>,
    pub cursor: Option<Position>,
    pub left: usize,
    before: Option<Row>,
    after: Option<Row>,
    size: Option<(u16, u16, bool)>,
}

impl View {
    pub fn folded(&self, revision: u64) -> bool {
        self.revision == revision && self.fold.is_some()
    }

    pub fn header(&self, line: usize) -> bool {
        self.fold
            .as_ref()
            .is_some_and(|fold| line + 1 == fold.start)
    }

    pub fn hidden(&self, line: usize) -> bool {
        self.fold.as_ref().is_some_and(|fold| fold.contains(&line))
    }

    pub fn locate(&self, point: Index2) -> Option<(usize, usize)> {
        let i = self.rows.iter().rposition(|r| r.contains(point))?;
        Some((i, self.rows[i].start + self.left))
    }

    pub fn vertical(&self, cursor: Index2, down: bool) -> Option<Index2> {
        let (i, _) = self.locate(cursor)?;
        let from = self.rows[i];
        let to = if down {
            self.rows.get(i + 1).copied().or(self.after)
        } else {
            i.checked_sub(1).map(|p| self.rows[p]).or(self.before)
        }?;
        let limit = to.end.saturating_sub(usize::from(!to.last));
        Some(Index2::new(
            to.line,
            (to.start + cursor.col - from.start).min(limit),
        ))
    }

    pub fn project(&self, state: &EditorState, colors: Vec<Highlight>) -> EditorState {
        let mut text = String::new();
        let mut projected = Vec::new();
        for (i, row) in self.rows.iter().enumerate() {
            if i > 0 {
                text.push('\n');
            }
            if let Some(line) = state.lines.iter_row().nth(row.line) {
                text.extend(&line[row.start..row.end]);
            }
            for h in colors.iter().filter(|h| h.start.row == row.line) {
                let start = h.start.col.max(row.start);
                let end = (h.end.col + 1).min(row.end);
                if start < end {
                    projected.push(Highlight::new(
                        Index2::new(i, start - row.start),
                        Index2::new(i, end - row.start - 1),
                        h.style,
                    ));
                }
            }
        }
        let mut view = EditorState::new(Lines::from(text));
        view.mode = EditorMode::Insert;
        let cur = state.cursor;
        if let Some(i) = self.rows.iter().rposition(|row| row.contains(cur)) {
            view.cursor = Index2::new(i, cur.col - self.rows[i].start);
        }
        view.set_viewport_offset(self.left, 0);
        view.set_highlights(projected);
        view
    }
}

fn segments(rows: &mut Vec<Row>, line: usize, chars: &[char], width: Option<usize>) {
    let mut start = 0;
    if let Some(width) = width
        && chars.len().saturating_mul(INDENT.len()) > width
    {
        let text: String = chars.iter().collect();
        let mut col = 0;
        let mut used = 0;
        for g in text.graphemes(true) {
            let w = if g == "\t" { INDENT.len() } else { g.width() };
            if used + w > width && col > start {
                rows.push(Row {
                    line,
                    start,
                    end: col,
                    last: false,
                });
                start = col;
                used = 0;
            }
            used += w;
            col += g.chars().count();
        }
    }
    rows.push(Row {
        line,
        start,
        end: chars.len(),
        last: true,
    });
}

impl Editor {
    pub(super) fn toggle_fold(&mut self) -> &'static str {
        if self.view.folded(self.revision) {
            self.view.fold = None;
            self.view.size = None;
            return "SQL block expanded";
        }
        if self.has_selection() {
            return "Clear the selection before folding a SQL block.";
        }
        let row = self.state.cursor.row;
        let Some(end) = context::block_end(&self.text(), row) else {
            return "Place the cursor on a multiline BEGIN, CASE or opening parenthesis.";
        };
        self.view.size = None;
        self.view.fold = Some(row + 1..end);
        self.view.revision = self.revision;
        "Block folded · Hidden SQL is still part of the script"
    }

    pub(super) fn layout_rows(&mut self, area: Rect) {
        let cursor = self.state.cursor;
        let height = usize::from(area.height).max(1);
        let selection = self.selection_bounds();
        let view = &mut self.view;
        if view.revision != self.revision
            || view.hidden(cursor.row)
            || selection.is_some_and(|(a, b)| {
                view.fold
                    .as_ref()
                    .is_some_and(|f| a.row < f.end && b.row >= f.start)
            })
        {
            view.fold = None;
            view.size = None;
        }
        if !view.wrap && view.fold.is_none() {
            view.size = None;
            view.rows.clear();
            return;
        }
        let size = Some((area.width, area.height, view.wrap));
        if view.size == size && view.locate(cursor).is_some() {
            return;
        }
        view.size = size;
        view.revision = self.revision;
        let width = view
            .wrap
            .then_some(usize::from(area.width.saturating_sub(1)).max(1));
        if view.wrap {
            view.left = 0;
        }
        // Only lay out one screen on either side of the cursor. Jump across
        // the fold even if the whole block is taller than the viewport.
        let mut first = cursor.row.saturating_sub(height);
        if let Some(fold) = &view.fold
            && cursor.row >= fold.end
            && first < fold.end
        {
            first = first.saturating_sub(fold.len());
        }
        let mut rows = Vec::new();
        for (i, line) in self
            .state
            .lines
            .iter_row()
            .enumerate()
            .skip(first)
            .filter(|(r, _)| !view.hidden(*r))
            .take(2 * height + 1)
        {
            segments(&mut rows, i, line, width);
        }
        let at = rows.iter().rposition(|r| r.contains(cursor)).unwrap_or(0);
        let old = view.rows.first().map_or_else(
            || Index2::new(self.state.viewport_offset().1, 0),
            |r| Index2::new(r.line, r.start),
        );
        let top = rows
            .iter()
            .rposition(|r| r.contains(old))
            .unwrap_or(0)
            .clamp((at + 1).saturating_sub(height), at);
        view.before = top.checked_sub(1).map(|i| rows[i]);
        view.after = rows.get(top + height).copied();
        view.rows = rows.into_iter().skip(top).take(height).collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{KeyCode::*, KeyEvent};
    #[test]
    fn wraps_keep_graphemes_tabs_and_syntax_positions_on_their_source_line() {
        let mut ed = Editor::new("e\u{301}好\tabcdefghijk\nend");
        ed.view.wrap = true;
        let area = Rect::new(0, 0, 9, 3);
        ed.layout_rows(area);
        assert_eq!(ed.view.locate(Index2::new(0, 5)), Some((1, 5)));
        ed.click(3, 0, false);
        assert_eq!(ed.caret(), Index2::new(0, 3));
        ed.click(1, 1, false);
        assert_eq!(ed.caret(), Index2::new(0, 6));
        ed.key(KeyEvent::from(Down));
        assert_eq!(ed.caret(), Index2::new(0, 14));
        ed.key(KeyEvent::from(Down));
        assert_eq!(ed.caret(), Index2::new(1, 1));
        ed.layout_rows(area);
        assert_eq!(ed.view.rows[0].start, 5);
        ed.key(KeyEvent::from(Up));
        assert_eq!(ed.caret(), Index2::new(0, 14));
    }

    #[test]
    fn clicks_before_redraw_cannot_target_a_removed_source_line() {
        let mut ed = Editor::new("one\ntwo\nthree");
        ed.view.wrap = true;
        let area = Rect::new(0, 0, 12, 4);
        ed.layout_rows(area);
        ed.select_all();
        ed.insert("new");
        ed.click(0, 2, false);
        assert_eq!(ed.caret(), Index2::new(0, 3));
        ed.layout_rows(area);
        ed.click(1, 0, false);
        assert_eq!(ed.caret(), Index2::new(0, 1));
    }

    #[test]
    fn nested_blocks_ignore_transactions_literals_and_comments_and_stop_at_go() {
        for (sql, end) in [
            ("BEGIN TRAN\nSELECT 1\nEND", None),
            ("BEGIN\nSELECT 1\nGO -- split\nEND", None),
            (
                "BEGIN\nBEGIN TRAN\nSELECT CASE WHEN x=1 THEN 'END' END\nEND",
                Some(3),
            ),
            (
                "WITH a AS (\nSELECT [)] /* ) */\n) SELECT * FROM a",
                Some(2),
            ),
            ("SELECT CASE\n WHEN x=1 THEN 1\n END", Some(2)),
        ] {
            assert_eq!(context::block_end(sql, 0), end, "{sql}");
        }
    }
}
