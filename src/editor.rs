pub mod commands;
pub mod completion;
mod context;
pub(crate) use context::{Names, references};
mod endings;
pub(crate) mod highlight;
use highlight::{Role, Span};
pub(crate) mod lex;
mod parentheses;
pub(crate) mod reserved;
pub mod search;
mod view;
use crossterm::event::{KeyCode::*, KeyEvent, KeyModifiers as Mods};
use edtui::{EditorMode, EditorState, EditorTheme, EditorView, Highlight, Index2, Lines};
use endings::Endings;
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Style},
};
use std::collections::VecDeque;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

fn line_fits_with_caret(line: &[char], width: u16) -> bool {
    let mut remaining = usize::from(width);
    for &ch in line {
        let cells = if ch == '\t' {
            INDENT.len()
        } else {
            ch.width().unwrap_or(0)
        };
        if cells >= remaining {
            return false;
        }
        remaining -= cells;
    }
    remaining > 0
}

const INDENT: &str = "    ";
pub(crate) const KEYWORDS: &[&str] = &[
    "SELECT",
    "TOP",
    "FROM",
    "WHERE",
    "ORDER",
    "BY",
    "DESC",
    "ASC",
    "AS",
    "AND",
    "OR",
    "JOIN",
    "ON",
    "GROUP",
    "HAVING",
    "NULL",
    "UPDATE",
    "INSERT",
    "DELETE",
    "INTO",
    "VALUES",
    "SET",
    "LIKE",
    "DISTINCT",
    "ALL",
    "ALTER",
    "BEGIN",
    "BETWEEN",
    "CASE",
    "CREATE",
    "CROSS",
    "DECLARE",
    "DEFAULT",
    "DROP",
    "ELSE",
    "END",
    "EXCEPT",
    "EXEC",
    "EXISTS",
    "FETCH",
    "FULL",
    "GO",
    "IF",
    "IN",
    "INNER",
    "INTERSECT",
    "IS",
    "LEFT",
    "NOT",
    "OFFSET",
    "OUTER",
    "OVER",
    "PARTITION",
    "PROCEDURE",
    "RETURN",
    "RIGHT",
    "ROWS",
    "TABLE",
    "THEN",
    "TRUNCATE",
    "UNION",
    "USE",
    "VIEW",
    "WHEN",
    "WITH",
    "USER",
    "KEY",
    "INDEX",
    "PRIMARY",
    "FUNCTION",
    "APPLY",
    "MERGE",
    "OUTPUT",
    "FOR",
];

#[derive(Default)]
pub struct Overlays<'a> {
    pub hits: &'a [search::Hit],
    pub highlights: &'a [Span],
}

pub struct Editor {
    state: EditorState,
    view: Box<view::View>,
    anchor: Option<Index2>,
    original: String,
    dirty: std::cell::Cell<Option<bool>>,
    syntax: lex::Lines,
    pub catalog: Option<crate::workspace::Catalog>,
    endings: Endings,
    pub show_agent_change: bool,
    undo: VecDeque<Step>,
    redo: Vec<Step>,
    parentheses: Option<(u64, Index2, Option<[Index2; 2]>)>,
    pub document_id: uuid::Uuid,
    pub revision: u64,
    pub choices: Vec<completion::Suggestion>,
    pending_completion: Option<Box<completion::Plan>>,
    replacement: std::ops::Range<usize>,
    pub choice: usize,
    completion_rev: u64,
    pub inline_preview: bool,
    pub details: bool,
    pub details_scroll: u16,
    pub automatic: Option<u64>,
    pub due: Option<std::time::Instant>,
    pub hint: Option<String>,
    signature_active: bool,
    placeholders: VecDeque<std::ops::Range<usize>>,
    pub generation: u64,
}

// Keep edits, not snapshots. A snapshot of a large script per keystroke
// costs several bytes per character and stalls typing.
const UNDO_STEPS: usize = 100;
const UNDO_BYTES: usize = 64 * 1024 * 1024;

/// `old` from `start` was replaced by text that now ends at `end`. Reverting
/// restores the text, cursor and line endings from before the edit.
struct Step {
    group: Option<(uuid::Uuid, usize)>,
    anchor: Option<Index2>,
    start: Index2,
    old: String,
    end: Index2,
    cursor: Index2,
    endings: Endings,
}

pub(crate) fn end_of(start: Index2, s: &str) -> Index2 {
    match s.rfind('\n') {
        None => Index2::new(start.row, start.col + s.chars().count()),
        Some(i) => Index2::new(
            start.row + s.matches('\n').count(),
            s[i + 1..].chars().count(),
        ),
    }
}

fn index(text: &str) -> Index2 {
    Index2::new(
        text.matches('\n').count(),
        text.rsplit('\n').next().unwrap().chars().count(),
    )
}

fn at_char(text: &str, pos: usize) -> Option<usize> {
    text.char_indices()
        .map(|(i, _)| i)
        .chain([text.len()])
        .nth(pos)
}

/// Copy an editor revision in bounded slices. Joining the chunks and restoring
/// the original line endings happen on the recovery worker.
pub(crate) struct FileCopy {
    document: uuid::Uuid,
    revision: u64,
    endings: Endings,
    row: usize,
    col: usize,
    chunks: Vec<String>,
}

impl FileCopy {
    pub fn new(editor: &Editor) -> Self {
        Self {
            document: editor.document_id,
            revision: editor.revision,
            endings: editor.endings.clone(),
            row: 0,
            col: 0,
            chunks: Vec::new(),
        }
    }

    pub fn matches(&self, editor: &Editor) -> bool {
        self.document == editor.document_id && self.revision == editor.revision
    }

    pub fn read_chunk(&mut self, editor: &Editor) -> bool {
        debug_assert!(self.matches(editor));
        // Count breaks too, so both a long line and a file of empty lines yield.
        let mut budget = 32 * 1024;
        let mut text = String::new();
        let lines = &editor.state.lines;
        for line in lines.iter_row().skip(self.row) {
            let count = budget.min(line.len() - self.col);
            text.extend(&line[self.col..self.col + count]);
            self.col += count;
            budget -= count;
            if budget == 0 && (self.col < line.len() || self.row + 1 < lines.len()) {
                break;
            }
            self.row += 1;
            self.col = 0;
            if self.row < lines.len() {
                text.push('\n');
                budget -= 1;
                if budget == 0 {
                    break;
                }
            }
        }
        self.chunks.push(text);
        self.row == lines.len()
    }

    pub fn finish(self) -> String {
        self.endings.render(self.chunks.concat(), 0)
    }
}

impl Editor {
    pub fn new(sql: &str) -> Self {
        let mut state = EditorState::new(Lines::from(sql.replace("\r\n", "\n")));
        state.mode = EditorMode::Insert;
        Self {
            state,
            view: Default::default(),
            anchor: None,
            original: sql.into(),
            dirty: Default::default(),
            syntax: Default::default(),
            catalog: None,
            endings: Endings::from_text(sql),
            show_agent_change: false,
            undo: VecDeque::new(),
            redo: Vec::new(),
            parentheses: None,
            document_id: uuid::Uuid::new_v4(),
            revision: 0,
            choices: vec![],
            pending_completion: None,
            replacement: 0..0,
            choice: 0,
            completion_rev: 0,
            inline_preview: false,
            details: false,
            details_scroll: 0,
            automatic: Some(0),
            due: None,
            hint: None,
            signature_active: false,
            placeholders: VecDeque::new(),
            generation: 0,
        }
    }
    pub fn text(&self) -> String {
        self.state.lines.to_string()
    }
    pub fn file_text(&self) -> String {
        self.endings.render(self.text(), 0)
    }
    pub fn sql_input(&self) -> String {
        self.selected().unwrap_or_else(|| self.file_text())
    }
    pub fn latest_change(&self) -> Option<(String, String)> {
        let step = self.undo.back()?;
        if step.old.len() > 65536 {
            return None;
        }
        Some((step.old.clone(), self.between(step.start, step.end)?))
    }

    pub fn undo_change(&mut self) -> bool {
        let Some(step) = self.undo.pop_back() else {
            return false;
        };
        if let Some(inverse) = self.revert(step) {
            self.redo.push(inverse);
            true
        } else {
            self.redo.clear();
            false
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    pub fn has_sql_input(&self) -> bool {
        let range = if self.has_selection() {
            self.range()
        } else {
            0..usize::MAX
        };
        self.state
            .lines
            .iter_row()
            .flat_map(|row| row.iter().copied().chain(std::iter::once('\n')))
            .skip(range.start)
            .take(range.len())
            .any(|c| !c.is_whitespace())
    }
    pub fn dirty(&self) -> bool {
        if let Some(value) = self.dirty.get() {
            return value;
        }
        let value = !self.matches_file(&self.original);
        self.dirty.set(Some(value));
        value
    }

    pub(crate) fn matches_file(&self, sql: &str) -> bool {
        self.endings.matches(&self.state.lines, sql)
    }

    pub fn original(&self) -> &str {
        &self.original
    }

    pub fn set_original(&mut self, sql: &str) {
        // A background save may finish after another edit.
        sql.clone_into(&mut self.original);
        self.dirty.set(None);
    }

    fn changed(&mut self, row: usize) {
        self.revision += 1;
        self.dirty.set(None);
        self.syntax.invalidate(row);
    }
    pub fn follows_preview(&self, sql: &str) -> bool {
        self.original == sql && self.redo.is_empty() && self.range() == (0..0) && !self.dirty()
    }
    pub fn has_selection(&self) -> bool {
        self.selection_bounds().is_some()
    }
    fn offset(&self, p: Index2) -> usize {
        self.state
            .lines
            .iter_row()
            .take(p.row)
            .map(|r| r.len() + 1)
            .sum::<usize>()
            + p.col
    }
    pub fn range(&self) -> std::ops::Range<usize> {
        let pos = self.offset(self.state.cursor);
        let start = self.anchor.map_or(pos, |p| self.offset(p));
        start.min(pos)..start.max(pos)
    }
    pub fn select_all(&mut self) {
        self.cancel_choices();
        self.anchor = Some(Index2::new(0, 0));
        self.state.cursor = index(&self.text());
    }

    pub fn select_statement(&mut self, span: std::ops::Range<usize>) -> bool {
        let text = self.text();
        if span.is_empty() || !(span.start..=span.end).contains(&self.range().start) {
            return false;
        }
        let Some(end) = at_char(&text, span.end) else {
            return false;
        };
        let start = at_char(&text, span.start).unwrap();
        if text[start..end].trim().is_empty() {
            return false;
        }
        self.anchor = Some(index(&text[..start]));
        self.set_cursor(index(&text[..end]), true);
        true
    }

    pub fn apply_format(
        &mut self,
        formatted: &str,
        cursor: usize,
    ) -> radverk::storage::Result<bool> {
        let selected = self.has_selection();
        let range = if selected {
            self.range()
        } else {
            0..self.text().chars().count()
        };
        self.apply_span(range, formatted, cursor, selected)
    }

    pub fn caret_offset(&self) -> usize {
        self.offset(self.state.cursor)
    }

    pub fn apply_span(
        &mut self,
        range: std::ops::Range<usize>,
        formatted: &str,
        cursor: usize,
        selected: bool,
    ) -> radverk::storage::Result<bool> {
        const INVALID: &str = "Invalid SQL formatting result.";
        if formatted.trim().is_empty() {
            return Err(INVALID.into());
        }
        let mut text = self.text();
        if range.is_empty() {
            return Err(INVALID.into());
        }
        let start = at_char(&text, range.start).ok_or(INVALID)?;
        let end = at_char(&text, range.end).ok_or(INVALID)?;
        if &text[start..end] == formatted {
            return Ok(false);
        }
        let backwards = selected && self.caret_offset() == range.start;
        let pos = if backwards {
            start
        } else if selected {
            start + formatted.len()
        } else {
            start + at_char(formatted, cursor).ok_or(INVALID)?
        };
        self.capture(index(&text[..start]), &text[start..end], formatted);
        self.endings.replace(&text, start..end, formatted);
        text.replace_range(start..end, formatted);
        self.anchor = selected.then(|| {
            index(
                &text[..if backwards {
                    start + formatted.len()
                } else {
                    start
                }],
            )
        });
        self.set_cursor(index(&text[..pos]), selected);
        self.state.lines = Lines::from(text);
        Ok(true)
    }

    pub fn remove_separator(&mut self, position: usize) -> bool {
        let text = self.text();
        let Some(at) = at_char(&text, position) else {
            return false;
        };
        if text.as_bytes().get(at) != Some(&b',') {
            return false;
        }
        let start = index(&text[..at]);
        self.capture(start, ",", "");
        self.splice(start, index(&text[..at + 1]), "");
        self.set_cursor(start, false);
        true
    }

    pub fn position(&self) -> [usize; 4] {
        let (x, y) = self.state.viewport_offset();
        let pos = self.caret();
        [pos.row, pos.col, x, y]
    }
    pub fn restore_position(&mut self, [row, col, x, y]: [usize; 4]) {
        if let Some(len) = self.state.lines.iter_row().nth(row).map(|l| l.len()) {
            self.set_cursor(Index2::new(row, col.min(len)), false);
            self.state
                .set_viewport_offset(x.min(col).min(len), y.min(row));
        }
    }

    pub fn caret(&self) -> Index2 {
        self.state.cursor
    }

    // Ordered, half-open editor positions. Reading the header must not walk the script.
    pub fn selection_bounds(&self) -> Option<(Index2, Index2)> {
        let a = self.anchor?;
        let b = self.state.cursor;
        match (a.row, a.col).cmp(&(b.row, b.col)) {
            std::cmp::Ordering::Less => Some((a, b)),
            std::cmp::Ordering::Greater => Some((b, a)),
            std::cmp::Ordering::Equal => None,
        }
    }

    pub fn selection_start(&self) -> Option<(usize, usize)> {
        let (start, _) = self.selection_bounds()?;
        Some((start.row + 1, start.col + 1))
    }

    pub fn selected(&self) -> Option<String> {
        let (start, end) = self.selection_bounds()?;
        // Slice the selected rows before restoring their original separators.
        Some(self.endings.render(self.between(start, end)?, start.row))
    }
    fn set_cursor(&mut self, cursor: Index2, extend: bool) {
        if extend {
            self.anchor.get_or_insert(self.state.cursor);
        } else {
            self.anchor = None
        }
        self.state.cursor = cursor;
        self.cancel_choices();
    }
    pub fn cancel_choices(&mut self) {
        self.pending_completion = None;
        self.choices.clear();
        self.due = None;
        self.generation = self.generation.wrapping_add(1);
        self.hint = None;
    }
    pub fn jump_to_syntax(&mut self, error: &crate::syntax::Diagnostic) {
        self.jump_to_location(error.line, error.column);
    }
    pub fn jump_to_location(&mut self, line: usize, column: usize) {
        let row = line.saturating_sub(1);
        let col = column.saturating_sub(1);
        if self
            .state
            .lines
            .iter_row()
            .nth(row)
            .is_some_and(|line| col <= line.len())
        {
            self.set_cursor(Index2::new(row, col), false);
        }
    }

    pub fn mark_syntax(
        &self,
        f: &mut Frame,
        area: Rect,
        error: &crate::syntax::Diagnostic,
        color: Color,
    ) -> Option<u16> {
        let row = error.line.checked_sub(1)?;
        let col = error.column.checked_sub(1)?;
        let (y, left) = if self.view.rows.is_empty() {
            let (left, top) = self.state.viewport_offset();
            (
                row.checked_sub(top)
                    .filter(|&y| y < usize::from(area.height))?,
                left,
            )
        } else {
            self.view.locate(Index2::new(row, col))?
        };
        let y = area.y + y as u16;
        if col >= left {
            let text: String = self
                .state
                .lines
                .iter_row()
                .nth(row)?
                .iter()
                .skip(left)
                .take(col - left)
                .collect();
            let width = text.replace('\t', INDENT).width();
            if width < area.width as usize {
                let cell = &mut f.buffer_mut()[(area.x + width as u16, y)];
                cell.set_fg(color);
                cell.modifier.insert(ratatui::style::Modifier::UNDERLINED);
            }
        }
        Some(y)
    }

    pub fn click(&mut self, x: usize, y: usize, extend: bool) {
        // A queued click still describes the last painted document.
        if !self.view.rows.is_empty() && self.view.revision != self.revision {
            return;
        }
        let (left, top) = self.state.viewport_offset();
        let (row, left, end) = if let Some(visual) = self.view.rows.get(y).or(self.view.rows.last())
        {
            (visual.line, visual.start + self.view.left, visual.end)
        } else {
            (
                (top + y).min(self.state.lines.len().saturating_sub(1)),
                left,
                usize::MAX,
            )
        };
        let line: String = self
            .state
            .lines
            .iter_row()
            .nth(row)
            .into_iter()
            .flatten()
            .take(end)
            .collect();
        let mut col = left.min(line.chars().count());
        let tail: String = line.chars().skip(col).collect();
        let mut width = 0;
        for g in tail.graphemes(true) {
            width += if g == "\t" { INDENT.len() } else { g.width() };
            if width > x {
                break;
            }
            col += g.chars().count();
        }
        self.set_cursor(Index2::new(row, col), extend)
    }
    /// Record an edit before applying it: `old` starting at `start` becomes `new`.
    fn capture(&mut self, start: Index2, old: &str, new: &str) {
        if let Some(first) = self.placeholders.front() {
            let at = self.offset(start);
            let removed = old.chars().count();
            if at + removed <= first.start {
                let delta = new.chars().count() as isize - removed as isize;
                for r in &mut self.placeholders {
                    *r = r.start.saturating_add_signed(delta)..r.end.saturating_add_signed(delta)
                }
            } else {
                self.placeholders.clear()
            }
        }
        self.cancel_choices();
        self.undo.push_back(Step {
            group: None,
            anchor: self.anchor,
            start,
            old: old.into(),
            end: end_of(start, new),
            cursor: self.state.cursor,
            endings: self.endings.clone(),
        });
        let mut bytes: usize = self.undo.iter().map(|s| s.old.len()).sum();
        while self.undo.len() > UNDO_STEPS || (bytes > UNDO_BYTES && self.undo.len() > 1) {
            bytes -= self.undo.pop_front().map_or(0, |s| s.old.len());
        }
        self.redo.clear();
        self.changed(start.row);
    }

    /// Record the smallest single range that turns `before` into `after`.
    fn capture_change(&mut self, before: &str, after: &str) {
        let (a, b) = (before.as_bytes(), after.as_bytes());
        let mut prefix = a.iter().zip(b).take_while(|(x, y)| x == y).count();
        while !before.is_char_boundary(prefix) {
            prefix -= 1;
        }
        let limit = a.len().min(b.len()) - prefix;
        let mut suffix = a
            .iter()
            .rev()
            .zip(b.iter().rev())
            .take(limit)
            .take_while(|(x, y)| x == y)
            .count();
        while !before.is_char_boundary(a.len() - suffix) {
            suffix -= 1;
        }
        self.capture(
            index(&before[..prefix]),
            &before[prefix..a.len() - suffix],
            &after[prefix..b.len() - suffix],
        );
    }

    /// Apply a step and return the step that reverses it.
    fn revert(&mut self, step: Step) -> Option<Step> {
        let current = self.between(step.start, step.end)?;
        let cursor = self.state.cursor;
        self.splice(step.start, step.end, &step.old);
        self.state.cursor = step.cursor;
        self.anchor = step.anchor;
        self.cancel_choices();
        self.placeholders.clear();
        self.changed(step.start.row);
        Some(Step {
            group: step.group,
            anchor: None,
            start: step.start,
            end: end_of(step.start, &step.old),
            old: current,
            cursor,
            endings: std::mem::replace(&mut self.endings, step.endings),
        })
    }

    fn valid(&self, p: Index2) -> bool {
        let lines = &self.state.lines;
        lines.len_col(p.row).is_some_and(|len| p.col <= len)
            || (lines.is_empty() && p == Index2::new(0, 0))
    }

    /// The text from `a` up to `b`, if both are positions in the document.
    fn between(&self, a: Index2, b: Index2) -> Option<String> {
        if !self.valid(a) || !self.valid(b) || (b.row, b.col) < (a.row, a.col) {
            return None;
        }
        let mut out = String::new();
        for (row, line) in self.state.lines.iter_row().enumerate().skip(a.row) {
            let from = if row == a.row { a.col } else { 0 };
            let to = if row == b.row { b.col } else { line.len() };
            out.extend(&line[from..to]);
            if row == b.row {
                break;
            }
            out.push('\n');
        }
        Some(out)
    }

    /// Replace the text between two valid positions, `a` first, touching
    /// only the affected rows.
    fn splice(&mut self, a: Index2, b: Index2, s: &str) {
        let mut rows = std::mem::take(&mut self.state.lines).into_vecs();
        if rows.is_empty() {
            rows.push(Vec::new());
        }
        let mut new: Vec<Vec<char>> = s.split('\n').map(|l| l.chars().collect()).collect();
        new[0].splice(0..0, rows[a.row][..a.col].iter().copied());
        new.last_mut()
            .unwrap()
            .extend_from_slice(&rows[b.row][b.col..]);
        rows.splice(a.row..=b.row, new);
        self.state.lines = Lines::new(rows);
    }

    pub fn insert(&mut self, input: &str) {
        let (s, breaks) = self.endings.normalize_input(input);
        // Typing must not copy the whole script. Edit rows in place unless
        // mixed line endings need the full text to track each break.
        let cursor = self.state.cursor;
        let anchor = self.anchor.unwrap_or(cursor);
        let (a, b) = if (anchor.row, anchor.col) <= (cursor.row, cursor.col) {
            (anchor, cursor)
        } else {
            (cursor, anchor)
        };
        if self.endings.keeps(&breaks)
            && let Some(old) = self.between(a, b)
        {
            if old != s {
                self.capture(a, &old, &s);
                self.splice(a, b, &s);
            }
            self.set_cursor(end_of(a, &s), false);
            return;
        }
        let range = self.range();
        let mut text = self.text();
        let start = at_char(&text, range.start).unwrap();
        let end = at_char(&text, range.end).unwrap();
        let endings = self
            .endings
            .with_inserted_breaks(&text, start..end, &breaks);
        if text[start..end] != s || endings.is_some() {
            self.capture(index(&text[..start]), &text[start..end], &s);
            if let Some(endings) = endings {
                self.endings = endings;
            }
            text.replace_range(start..end, &s);
            self.state.lines = Lines::from(text.as_str());
        }
        let pos = index(&text[..start + s.len()]);
        self.set_cursor(pos, false);
    }
    fn move_cursor(&mut self, key: crossterm::event::KeyCode, extend: bool) {
        let p = self.state.cursor;
        let mut q = p;
        let end = |r| self.state.lines.len_col(r).unwrap_or(0);
        match key {
            Up | Down => {
                if let Some(visual) = self.view.vertical(p, key == Down)
                    && self.view.revision == self.revision
                {
                    self.set_cursor(visual, extend);
                    return;
                }
                q.row = p
                    .row
                    .saturating_add_signed(if key == Up { -1 } else { 1 })
                    .min(self.state.lines.len().saturating_sub(1));
                q.col = p.col.min(end(q.row));
            }
            Left if p.col == 0 && p.row > 0 => {
                q.row -= 1;
                q.col = end(q.row)
            }
            Left => q.col = p.col.saturating_sub(1),
            Right if p.col < end(p.row) => q.col += 1,
            Right if p.row + 1 < self.state.lines.len() => {
                q.row += 1;
                q.col = 0
            }
            Home => q.col = 0,
            End => q.col = end(p.row),
            _ => {}
        }
        self.set_cursor(q, extend)
    }
    pub fn key(&mut self, key: KeyEvent) {
        let suggesting = !self.choices.is_empty();
        self.due = None;
        if suggesting {
            match key.code {
                Down => {
                    self.details_scroll = 0;
                    self.choice = (self.choice + 1) % self.choices.len();
                    return;
                }
                Up => {
                    self.details_scroll = 0;
                    self.choice = (self.choice + self.choices.len() - 1) % self.choices.len();
                    return;
                }
                Tab | Enter => {
                    self.accept(self.choice);
                    return;
                }
                _ => self.choices.clear(),
            }
        }
        if key.modifiers.contains(Mods::CONTROL) {
            match key.code {
                Char('a') => self.select_all(),
                Char('z') => {
                    self.undo_change();
                }
                Char('y') if let Some(step) = self.redo.pop() => match self.revert(step) {
                    Some(inverse) => self.undo.push_back(inverse),
                    None => self.undo.clear(),
                },
                Char(' ') | Null => self.suggest(),
                _ => {}
            }
            return;
        }
        match key.code {
            Left | Right | Up | Down | Home | End => {
                self.move_cursor(key.code, key.modifiers.contains(Mods::SHIFT))
            }
            Null => self.suggest(),
            Enter => self.newline(),
            Tab if !self.placeholders.is_empty() => self.next_placeholder(),
            Tab => self.insert(INDENT),
            Char(c) => {
                self.insert(&c.to_string());
                if suggesting && context::word_char(c) {
                    self.suggest();
                } else if self.automatic.is_some() && self.placeholders.is_empty() {
                    if c == '.' || c == ' ' && self.after_join() {
                        self.trigger(false)
                    } else if context::word_char(c) {
                        self.trigger(true)
                    }
                }
                if matches!(c, '(' | ',' | ')') || self.signature_active {
                    self.parameter_hint()
                }
            }
            Backspace | Delete => {
                if !self.has_selection() {
                    self.move_cursor(if key.code == Delete { Right } else { Left }, true)
                }
                self.insert("");
                if suggesting && key.code == Backspace {
                    self.suggest();
                }
            }
            _ => {}
        }
    }
    // Matching scans from the top of the script. Repeat it only after an
    // edit or cursor move, not on every frame.
    fn matching_parentheses(&mut self) -> Option<[Index2; 2]> {
        let key = (self.revision, self.state.cursor);
        match self.parentheses {
            Some((revision, cursor, pair)) if (revision, cursor) == key => pair,
            _ => {
                let pair = self.parentheses();
                self.parentheses = Some((key.0, key.1, pair));
                pair
            }
        }
    }
    pub fn draw(
        &mut self,
        f: &mut Frame,
        area: Rect,
        active: bool,
        base: Style,
        accent: Color,
        Overlays { hits, highlights }: Overlays<'_>,
    ) {
        let mut colors = vec![];
        if active
            && !self.has_selection()
            && let Some(pair) = self.matching_parentheses()
        {
            for pos in pair {
                colors.push(Highlight::new(
                    pos,
                    pos,
                    base.bg(Color::Rgb(243, 216, 113)).fg(Color::Black).bold(),
                ));
            }
        }
        // Highlight only the rows this render shows. edtui checks every
        // highlight for each drawn cell. Mirror its scrolling without wrap:
        // just far enough to keep the cursor visible.
        let height = area.height as usize;
        let row = self.state.cursor.row;
        let mut first = self.state.viewport_offset().1;
        let last = first + height.saturating_sub(1);
        if row < first {
            first = row;
        } else if row >= last {
            first += row - last;
        }
        self.layout_rows(area);
        if let Some(top) = self.view.rows.first() {
            first = top.line;
        }
        let selected = self.selection_bounds();
        let other_word = selected
            .filter(|(a, b)| a.row == b.row && b.col - a.col <= 128)
            .and_then(|_| self.selected())
            .filter(|s| s.chars().all(|c| c.is_alphanumeric() || c == '_'));
        // edtui checks every highlight for every character, including the
        // off-screen suffix. Bound highlights to a screen either side of the
        // caret. Count nonzero cells so combining marks cannot hide a token.
        let width = usize::from(area.width);
        let cursor = self.state.cursor;
        let left = self
            .state
            .lines
            .iter_row()
            .nth(cursor.row)
            .map_or(0, |line| {
                line.iter()
                    .take(cursor.col)
                    .enumerate()
                    .rev()
                    .filter(|(_, c)| c.width().unwrap_or(1) > 0)
                    .nth(width)
                    .map_or(0, |(col, _)| col)
            });
        let mut remaining = 256;
        for (r, line) in self
            .state
            .lines
            .iter_row()
            .enumerate()
            .skip(first)
            .filter(|(r, _)| !self.view.hidden(*r))
            .take(height)
        {
            let (start_col, end_col) = if self.view.wrap {
                let mut rows = self.view.rows.iter().filter(|row| row.line == r);
                let Some(top) = rows.next() else { continue };
                (top.start, rows.next_back().unwrap_or(top).end)
            } else {
                let right = if line.len() <= cursor.col + width {
                    line.len()
                } else {
                    line.iter()
                        .enumerate()
                        .skip(cursor.col)
                        .filter(|(_, c)| c.width().unwrap_or(1) > 0)
                        .nth(width)
                        .map_or(line.len(), |(col, _)| col)
                };
                (left, right)
            };
            let mut add = |a: usize, b: usize, color| {
                if a < b && a < end_col && b > start_col {
                    colors.push(Highlight::new(
                        Index2::new(r, a),
                        Index2::new(r, b - 1),
                        color,
                    ))
                }
            };
            if let Some((a, b)) = selected
                && (a.row..=b.row).contains(&r)
            {
                add(
                    if a.row == r { a.col } else { 0 },
                    if b.row == r { b.col } else { line.len() },
                    base.bg(Color::Rgb(45, 82, 117)),
                );
            }
            for h in hits[hits.partition_point(|h| h.row < r)..]
                .iter()
                .take_while(|h| h.row == r)
            {
                add(h.col, h.end, base.bg(Color::Rgb(102, 74, 24)));
            }
            if highlights.is_empty() || other_word.is_some() {
                let mut state = self.syntax.start(&self.state.lines, r);

                let mut i = 0;
                // Selected word matches take precedence over either source of colors.
                while i < end_col {
                    let start = i;
                    let ch = line[i];
                    let role = match state.next(line, &mut i) {
                        lex::Region::Comment => Role::Comment,
                        lex::Region::String => Role::String,
                        lex::Region::Name => continue,
                        lex::Region::Code if ch.is_alphanumeric() || ch == '_' => {
                            while i < line.len() && (line[i].is_alphanumeric() || line[i] == '_') {
                                i += 1
                            }
                            if i <= start_col && other_word.is_none() {
                                continue;
                            }
                            let word: String = line[start..i].iter().collect();
                            if remaining > 0
                                && other_word
                                    .as_ref()
                                    .is_some_and(|s| word.eq_ignore_ascii_case(s))
                                && !selected.is_some_and(|(a, _)| a.row == r && a.col == start)
                            {
                                remaining -= 1;
                                add(start, i, base.bg(Color::Rgb(39, 77, 74)));
                                continue;
                            }
                            if KEYWORDS.contains(&word.to_uppercase().as_str()) {
                                Role::Keyword
                            } else if ch.is_ascii_digit() {
                                Role::Number
                            } else {
                                continue;
                            }
                        }
                        lex::Region::Code => continue,
                    };
                    if highlights.is_empty() {
                        add(start, i, base.fg(role.color(accent)));
                    }
                }
            }
            // ScriptDom returns ordered, non-overlapping, line-local ranges.
            let first =
                highlights.partition_point(|Span(row, _, end, _)| (*row, *end) <= (r, start_col));
            for Span(row, start, end, role) in &highlights[first..] {
                if *row != r || *start >= end_col {
                    break;
                }
                add(*start, (*end).min(line.len()), base.fg(role.color(accent)));
            }
        }
        let mut projected;
        let state = if self.view.rows.is_empty() {
            self.state.set_highlights(colors);
            &mut self.state
        } else {
            projected = self.view.project(&self.state, colors);
            &mut projected
        };
        // edtui can scroll left just far enough to show the caret alone
        // after a replacement. Show the whole line when it fits with the caret.
        let (left, top) = state.viewport_offset();
        if left > 0
            && let Some(line) = state.lines.get(edtui::RowIndex::new(state.cursor.row))
            && line_fits_with_caret(line, area.width)
        {
            state.set_viewport_offset(0, top);
        }
        let theme = EditorTheme::default().hide_status_line().base(base);
        let theme = if active {
            theme.cursor_style(base.bg(accent).fg(Color::Black))
        } else {
            theme.hide_cursor()
        };
        f.render_widget(
            EditorView::new(&mut *state)
                .tab_width(INDENT.len())
                .wrap(false)
                .theme(theme),
            area,
        );
        let (left, top) = state.viewport_offset();
        self.view.cursor = state.cursor_screen_position();
        self.view.left = left;
        let visible = state
            .lines
            .len()
            .max(1)
            .saturating_sub(top)
            .min(area.height as usize);
        for y in 0..visible as u16 {
            let pos = top + usize::from(y);
            let projected = self.view.rows.get(pos);
            let number = projected.map_or(pos, |r| r.line) + 1;
            let gutter = if projected.is_some_and(|r| r.start > 0) {
                "   ↪ │".into()
            } else if self.view.header(number - 1) {
                format!("{:>4}▶│", number % 10_000)
            } else if number <= 9_999 {
                format!("{number:>4} │")
            } else if number <= 99_999 {
                format!("{number:>5}│")
            } else {
                format!("…{:04}│", number % 10_000)
            };
            // The ending caret at column one excludes that line. Keep the
            // selected line numbers visible even when the text scrolls sideways.
            let line = number - 1;
            let style =
                if selected.is_some_and(|(a, b)| line >= a.row && (line, 0) < (b.row, b.col)) {
                    base.bg(Color::Rgb(45, 82, 117)).bold()
                } else if active && line == self.state.cursor.row {
                    base.fg(accent).bold()
                } else {
                    base.fg(Color::Rgb(125, 146, 170))
                };
            f.buffer_mut()
                .set_stringn(area.x - 6, area.y + y, gutter, 6, style);
            if self.show_agent_change
                && self.undo.back().is_some_and(|s| {
                    line == s.start.row
                        || (line > s.start.row && (line, 0) < (s.end.row, s.end.col))
                })
            {
                f.buffer_mut()
                    .set_string(area.x - 1, area.y + y, "▌", base.fg(Color::Yellow));
            }
        }
    }
    pub fn inline_text(&self) -> Option<&str> {
        let p = self.state.cursor;
        if !self.inline_preview || self.state.lines.len_col(p.row)? != p.col {
            return None;
        }
        let item = self.choices.get(self.choice)?;
        if item.template {
            return None;
        }
        let prefix = self.replacement.len();
        // Only suggest a suffix when the typed prefix really matches. Quoting
        // or rewriting an identifier is shown in the details panel instead.
        let head = item.text.get(..prefix)?;
        let line = self.state.lines.iter_row().nth(p.row)?;
        let n = head.chars().count();
        let typed = line.get(p.col.checked_sub(n)?..p.col)?;
        if !head
            .chars()
            .zip(typed)
            .all(|(a, b)| a.eq_ignore_ascii_case(b))
        {
            return None;
        }
        item.text.get(prefix..)?.lines().next()
    }
    pub fn cursor(&self) -> Option<ratatui::layout::Position> {
        self.view.cursor
    }
}

#[cfg(test)]
mod properties;

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::KeyEvent;
    use ratatui::{Terminal, backend::TestBackend};

    fn ctrl(editor: &mut Editor, c: char) {
        editor.key(KeyEvent::new(Char(c), Mods::CONTROL));
    }

    fn large() -> String {
        (0..20_000)
            .map(|i| format!("SELECT {i}, N'é{i}' FROM dbo.Users; -- row\n"))
            .collect()
    }

    #[test]
    fn undo_keeps_edits_not_copies_of_a_large_script() {
        let sql = large();
        let mut editor = Editor::new(&sql);
        editor.set_cursor(Index2::new(10_000, 7), false);
        for c in "abc".chars() {
            editor.insert(&c.to_string());
        }
        editor.insert("\nx");
        editor.anchor = Some(Index2::new(9_999, 3));
        editor.set_cursor(Index2::new(10_001, 2), true);
        editor.insert("é");
        let edited = editor.text();
        assert_eq!(editor.undo.len(), 5);
        assert!(editor.undo.iter().map(|s| s.old.len()).sum::<usize>() < 200);
        for _ in 0..5 {
            ctrl(&mut editor, 'z');
        }
        assert_eq!(editor.text(), sql);
        assert_eq!(editor.state.cursor, Index2::new(10_000, 7));
        for _ in 0..5 {
            ctrl(&mut editor, 'y');
        }
        assert_eq!(editor.text(), edited);
        assert_eq!(editor.state.cursor, Index2::new(9_999, 4));
        for _ in 0..150 {
            editor.insert("x");
        }
        assert_eq!(editor.undo.len(), UNDO_STEPS);
    }

    #[test]
    fn undo_restores_whole_text_changes_and_mixed_line_endings() {
        let mut editor = Editor::new("SELECT 1\r\nFROM a\nWHERE b");
        editor.set_cursor(Index2::new(1, 6), false);
        editor.insert("\r\n-- x");
        editor.capture_change(&editor.text(), "SELECT 2\nFROM a\n-- x\nWHERE c");
        editor.state.lines = Lines::from("SELECT 2\nFROM a\n-- x\nWHERE c");
        ctrl(&mut editor, 'z');
        assert_eq!(editor.file_text(), "SELECT 1\r\nFROM a\r\n-- x\nWHERE b");
        ctrl(&mut editor, 'z');
        assert_eq!(editor.file_text(), "SELECT 1\r\nFROM a\nWHERE b");
        ctrl(&mut editor, 'y');
        ctrl(&mut editor, 'y');
        assert_eq!(editor.text(), "SELECT 2\nFROM a\n-- x\nWHERE c");
    }

    #[test]
    fn empty_editor_accepts_typing_and_undo() {
        let mut editor = Editor::new("");
        editor.insert("a\nb");
        assert_eq!(editor.text(), "a\nb");
        ctrl(&mut editor, 'z');
        assert_eq!(editor.text(), "");
    }

    #[test]
    fn matching_words_and_agent_marks_use_source_rows() {
        let mut editor = Editor::new("");
        editor.insert("City city CityId\nCity");
        editor.show_agent_change = true;
        editor.set_cursor(Index2::new(0, 0), false);
        editor.set_cursor(Index2::new(0, 4), true);
        let mut terminal = Terminal::new(TestBackend::new(80, 26)).unwrap();
        let frame = terminal
            .draw(|f| {
                editor.draw(
                    f,
                    Rect::new(6, 0, 74, 24),
                    true,
                    Style::default(),
                    Color::Cyan,
                    Overlays::default(),
                )
            })
            .unwrap();
        assert_eq!(frame.buffer[(5, 1)].symbol(), "▌");
        assert_eq!(frame.buffer[(11, 0)].bg, Color::Rgb(39, 77, 74));
        assert_ne!(frame.buffer[(16, 0)].bg, Color::Rgb(39, 77, 74));
        assert_eq!(frame.buffer[(6, 1)].bg, Color::Rgb(39, 77, 74));
    }

    #[test]
    fn line_fit_counts_display_cells_and_reserves_the_end_caret() {
        let line = ['\t', '東', 'a', '\u{301}'];
        assert!(!line_fits_with_caret(&line, 7));
        assert!(line_fits_with_caret(&line, 8));
    }

    #[test]
    fn replacing_a_scrolled_selection_shows_the_whole_short_query() {
        let original = "-".repeat(600);
        let sql = "SELECT 41267 AS SyntheticProof;";
        let mut editor = Editor::new(&original);
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        let mut draw = |editor: &mut Editor| {
            let frame = terminal
                .draw(|f| {
                    editor.draw(
                        f,
                        Rect::new(6, 0, 74, 24),
                        true,
                        Style::default(),
                        Color::Cyan,
                        Overlays::default(),
                    );
                })
                .unwrap();
            (6..80)
                .map(|x| frame.buffer[(x, 0)].symbol())
                .collect::<String>()
        };
        ctrl(&mut editor, 'a');
        draw(&mut editor);
        assert!(editor.position()[2] > 0);
        editor.insert(sql);
        for redo in [false, true] {
            if redo {
                ctrl(&mut editor, 'z');
                assert_eq!(editor.text(), original);
                draw(&mut editor);
                ctrl(&mut editor, 'y');
            }
            assert!(draw(&mut editor).starts_with(sql));
            assert_eq!(editor.position(), [0, sql.len(), 0, 0]);
            assert_eq!(editor.cursor().unwrap().x, 6 + sql.len() as u16);
            assert_eq!(editor.text(), sql);
            assert!(!editor.has_selection());
        }
    }

    #[test]
    fn dirty_tracks_content_and_completed_saves_independently() {
        let mut editor = Editor::new("one\r\ntwo");
        assert!(!editor.dirty());
        editor.select_all();
        editor.insert("one\ntwo");
        assert!(editor.dirty());
        ctrl(&mut editor, 'z');
        assert!(!editor.dirty());
        ctrl(&mut editor, 'y');
        assert!(editor.dirty());
        editor.set_original("one\ntwo");
        assert!(!editor.dirty());
        editor.apply_format("ONE\ntwo", 0).unwrap();
        assert!(editor.dirty());
        let saving = editor.file_text();
        editor.insert("x");
        editor.set_original(&saving);
        assert!(editor.dirty());
        ctrl(&mut editor, 'z');
        assert!(!editor.dirty());
        editor.set_original("");
        assert!(editor.dirty());
    }

    fn draw_sql(editor: &mut Editor, height: u16) {
        let mut term = Terminal::new(TestBackend::new(80, height)).unwrap();
        term.draw(|f| {
            editor.draw(
                f,
                Rect::new(6, 0, 74, height),
                true,
                Style::default(),
                Color::Cyan,
                Overlays::default(),
            )
        })
        .unwrap();
    }

    #[test]
    fn syntax_resumes_above_the_viewport_and_follows_undo() {
        let mut ed = Editor::new(
            "/* Don't\n/* SELECT */\nSELECT */ SELECT 'a''\nSELECT' [a]]\nSELECT] \"x\"\"\nSELECT\" SELECT",
        );
        let fg = |ed: &Editor, row, col| {
            ed.state
                .highlights
                .iter()
                .find(|h| h.start.row == row && h.start.col <= col && h.end.col >= col)
                .and_then(|h| h.style.fg)
        };
        let keyword = Some(Color::Rgb(213, 150, 250));
        ed.set_cursor(Index2::new(2, 0), false);
        draw_sql(&mut ed, 1);
        assert_eq!(fg(&ed, 2, 1), Some(Color::Rgb(136, 158, 183)));
        assert_eq!(fg(&ed, 2, 11), keyword);
        ed.set_cursor(Index2::new(5, 0), false);
        draw_sql(&mut ed, 3);
        assert_eq!(fg(&ed, 3, 1), Some(Color::Cyan));
        assert_eq!(fg(&ed, 4, 1), None);
        assert_eq!(fg(&ed, 5, 1), None);
        assert_eq!(fg(&ed, 5, 9), keyword);

        let mut ed = Editor::new("header\nSELECT 1");
        let is_code = |ed: &mut Editor| {
            draw_sql(ed, 2);
            fg(ed, 1, 0) == keyword
        };
        assert!(is_code(&mut ed));
        ed.insert("/*");
        assert!(!is_code(&mut ed));
        ctrl(&mut ed, 'z');
        assert!(is_code(&mut ed));
        ctrl(&mut ed, 'y');
        assert!(!is_code(&mut ed));
    }

    #[test]
    fn long_line_highlights_stay_near_the_viewport() {
        let sql = format!("SELECT 1 WHERE 1 IN ({}1)", "123456, ".repeat(10_000));
        let mut ed = Editor::new(&sql);
        for col in [0, 40_023, sql.len()] {
            ed.set_cursor(Index2::new(0, col), false);
            draw_sql(&mut ed, 2);
            assert!(ed.state.highlights.len() < 30);
            let left = ed.state.viewport_offset().0;
            assert!(ed.state.highlights.iter().any(|h| h.start.col >= left
                && h.start.col < left + 74
                && h.style.fg == Some(Color::Rgb(243, 216, 113))));
        }
        assert!(
            ed.state
                .highlights
                .iter()
                .any(|h| h.start.col == sql.len() - 1 && h.style.bg.is_some())
        );
        let mut ed = Editor::new(&format!("{}\t好 SELECT 42", "x".repeat(300)));
        ed.set_cursor(Index2::new(0, 311), false);
        draw_sql(&mut ed, 2);
        assert!(ed.state.highlights.iter().any(|h| h.start.col == 303));
        ed.set_cursor(Index2::new(0, 303), true);
        draw_sql(&mut ed, 2);
        assert!(
            ed.state
                .highlights
                .iter()
                .any(|h| h.start.col == 303 && h.style.bg.is_some())
        );
    }

    #[test]
    fn highlights_cover_only_rows_on_screen() {
        let mut editor = Editor::new(&large());
        let mut terminal = Terminal::new(TestBackend::new(80, 26)).unwrap();
        let mut draw = |editor: &mut Editor| {
            terminal
                .draw(|f| {
                    let area = Rect::new(6, 0, 74, 24);
                    editor.draw(
                        f,
                        area,
                        true,
                        Style::default(),
                        Color::Cyan,
                        Overlays::default(),
                    );
                })
                .unwrap();
        };
        for row in [0, 19_999, 100] {
            editor.set_cursor(Index2::new(row, 0), false);
            draw(&mut editor);
            let top = editor.state.viewport_offset().1;
            assert!(top <= row && row < top + 24);
            let rows: Vec<_> = editor
                .state
                .highlights
                .iter()
                .map(|h| h.start.row)
                .collect();
            assert!(rows.iter().all(|r| (top..top + 24).contains(r)), "{row}");
            assert!(rows.contains(&row) && rows.contains(&(top + 23).min(20_000)));
        }
    }
}
