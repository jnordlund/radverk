pub mod commands;
mod completion;
mod context;
mod endings;
mod parentheses;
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
use unicode_width::UnicodeWidthStr;

const INDENT: &str = "    ";
const KEYWORDS: &[&str] = &[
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

pub struct Editor {
    state: EditorState,
    anchor: Option<Index2>,
    pub original: String,
    pub catalog: Option<crate::workspace::Catalog>,
    endings: Endings,
    undo: VecDeque<Step>,
    redo: Vec<Step>,
    parentheses: Option<(u64, Index2, Option<[Index2; 2]>)>,
    pub document_id: uuid::Uuid,
    pub revision: u64,
    pub choices: Vec<completion::Suggestion>,
    replacement: std::ops::Range<usize>,
    pub choice: usize,
}

// Keep edits, not snapshots. A snapshot of a large script per keystroke
// costs several bytes per character and stalls typing.
const UNDO_STEPS: usize = 100;
const UNDO_BYTES: usize = 64 * 1024 * 1024;

/// `old` from `start` was replaced by text that now ends at `end`. Reverting
/// restores the text, cursor and line endings from before the edit.
struct Step {
    start: Index2,
    old: String,
    end: Index2,
    cursor: Index2,
    endings: Endings,
}

fn end_of(start: Index2, s: &str) -> Index2 {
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

impl Editor {
    pub fn new(sql: &str) -> Self {
        let mut state = EditorState::new(Lines::from(sql.replace("\r\n", "\n")));
        state.mode = EditorMode::Insert;
        Self {
            state,
            anchor: None,
            original: sql.into(),
            catalog: None,
            endings: Endings::from_text(sql),
            undo: VecDeque::new(),
            redo: Vec::new(),
            parentheses: None,
            document_id: uuid::Uuid::new_v4(),
            revision: 0,
            choices: vec![],
            replacement: 0..0,
            choice: 0,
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
        self.file_text() != self.original
    }
    pub fn follows_preview(&self, sql: &str) -> bool {
        self.original == sql && self.redo.is_empty() && self.range() == (0..0) && !self.dirty()
    }
    pub fn has_selection(&self) -> bool {
        self.anchor.is_some_and(|p| p != self.state.cursor)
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
        const INVALID: &str = "Invalid SQL formatting result.";
        if formatted.trim().is_empty() {
            return Err(INVALID.into());
        }
        let mut text = self.text();
        let selected = self.has_selection();
        let (start, end) = if selected {
            let range = self.range();
            (
                at_char(&text, range.start).ok_or(INVALID)?,
                at_char(&text, range.end).ok_or(INVALID)?,
            )
        } else {
            (0, text.len())
        };
        if &text[start..end] == formatted {
            return Ok(false);
        }
        let pos = if selected {
            start + formatted.len()
        } else {
            at_char(formatted, cursor).ok_or(INVALID)?
        };
        self.capture(index(&text[..start]), &text[start..end], formatted);
        self.endings.replace(&text, start..end, formatted);
        text.replace_range(start..end, formatted);
        self.anchor = selected.then(|| index(&text[..start]));
        self.set_cursor(index(&text[..pos]), selected);
        self.state.lines = Lines::from(text);
        Ok(true)
    }

    pub fn selection_start(&self) -> Option<(usize, usize)> {
        if !self.has_selection() {
            return None;
        }
        let anchor = self.anchor?;
        let start = if self.offset(anchor) < self.offset(self.state.cursor) {
            anchor
        } else {
            self.state.cursor
        };
        Some((start.row + 1, start.col + 1))
    }
    pub fn selected(&self) -> Option<String> {
        let first_row = self.anchor?.row.min(self.state.cursor.row);
        let range = self.range();
        if range.is_empty() {
            return None;
        }
        // Cursor and ScriptDom offsets count CRLF as one character. Slice
        // before restoring the original separators for execution and copy.
        let text = self
            .text()
            .chars()
            .skip(range.start)
            .take(range.len())
            .collect();
        Some(self.endings.render(text, first_row))
    }
    fn set_cursor(&mut self, cursor: Index2, extend: bool) {
        if extend {
            self.anchor.get_or_insert(self.state.cursor);
        } else {
            self.anchor = None
        }
        self.state.cursor = cursor;
        self.choices.clear();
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
        let (left, top) = self.state.viewport_offset();
        let row = error.line.checked_sub(1)?;
        let y = row.checked_sub(top).filter(|&y| y < area.height as usize)? as u16 + area.y;
        let col = error.column.checked_sub(1)?;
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
        let (left, top) = self.state.viewport_offset();
        let row = (top + y).min(self.state.lines.len().saturating_sub(1));
        let line: String = self
            .state
            .lines
            .iter_row()
            .nth(row)
            .into_iter()
            .flatten()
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
        self.undo.push_back(Step {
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
        self.revision += 1;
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
        self.anchor = None;
        self.revision += 1;
        Some(Step {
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
        if suggesting {
            match key.code {
                Down => {
                    self.choice = (self.choice + 1) % self.choices.len();
                    return;
                }
                Up => {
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
                Char('a') => {
                    self.anchor = Some(Index2::new(0, 0));
                    self.state.cursor = index(&self.text())
                }
                Char('z') if let Some(step) = self.undo.pop_back() => match self.revert(step) {
                    Some(inverse) => self.redo.push(inverse),
                    None => self.redo.clear(),
                },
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
            Tab => self.insert(INDENT),
            Char(c) => {
                self.insert(&c.to_string());
                if c == '.' || (suggesting && context::word_char(c)) {
                    self.suggest();
                } else if context::word_char(c) {
                    self.complete(true);
                } else if c == ' ' && self.after_join() {
                    self.suggest();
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
    pub fn draw(&mut self, f: &mut Frame, area: Rect, active: bool, base: Style, accent: Color) {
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
        let mark = self.range();
        let mut offset = self.offset(Index2::new(first, 0));
        for (r, line) in self
            .state
            .lines
            .iter_row()
            .enumerate()
            .skip(first)
            .take(height)
        {
            let mut add = |a: usize, b: usize, color| {
                if a < b {
                    colors.push(Highlight::new(
                        Index2::new(r, a),
                        Index2::new(r, b - 1),
                        color,
                    ))
                }
            };
            add(
                mark.start.saturating_sub(offset),
                mark.end.saturating_sub(offset).min(line.len()),
                base.bg(Color::Rgb(45, 82, 117)),
            );
            offset += line.len() + 1;
            let mut i = 0;
            while i < line.len() {
                let start = i;
                let ch = line[i];
                i += 1;
                let color = if ch == '-' && line.get(i) == Some(&'-') {
                    i = line.len();
                    Color::Rgb(136, 158, 183)
                } else if ch == '\'' {
                    while i < line.len() {
                        i += 1;
                        if line[i - 1] == '\'' {
                            break;
                        }
                    }
                    accent
                } else if ch.is_alphanumeric() || ch == '_' {
                    while i < line.len() && (line[i].is_alphanumeric() || line[i] == '_') {
                        i += 1
                    }
                    let word: String = line[start..i].iter().collect();
                    if KEYWORDS.contains(&word.to_uppercase().as_str()) {
                        Color::Rgb(213, 150, 250)
                    } else if ch.is_ascii_digit() {
                        Color::Rgb(243, 216, 113)
                    } else {
                        continue;
                    }
                } else {
                    continue;
                };
                add(start, i, base.fg(color));
            }
        }
        self.state.set_highlights(colors);
        let theme = EditorTheme::default().hide_status_line().base(base);
        let theme = if active {
            theme.cursor_style(base.bg(accent).fg(Color::Black))
        } else {
            theme.hide_cursor()
        };
        f.render_widget(
            EditorView::new(&mut self.state)
                .tab_width(INDENT.len())
                .wrap(false)
                .theme(theme),
            area,
        );
        let top = self.state.viewport_offset().1;
        let visible = self
            .state
            .lines
            .len()
            .max(1)
            .saturating_sub(top)
            .min(area.height as usize);
        for y in 0..visible as u16 {
            let number = top + usize::from(y) + 1;
            let gutter = if number <= 9_999 {
                format!("{number:>4} │")
            } else if number <= 99_999 {
                format!("{number:>5}│")
            } else {
                format!("…{:04}│", number % 10_000)
            };
            f.buffer_mut().set_stringn(
                area.x - 6,
                area.y + y,
                gutter,
                6,
                base.fg(Color::Rgb(125, 146, 170)),
            );
        }
    }
    pub fn cursor(&self) -> Option<ratatui::layout::Position> {
        self.state.cursor_screen_position()
    }
}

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
    fn highlights_cover_only_rows_on_screen() {
        let mut editor = Editor::new(&large());
        let mut terminal = Terminal::new(TestBackend::new(80, 26)).unwrap();
        let mut draw = |editor: &mut Editor| {
            terminal
                .draw(|f| {
                    let area = Rect::new(6, 0, 74, 24);
                    editor.draw(f, area, true, Style::default(), Color::Cyan);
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
