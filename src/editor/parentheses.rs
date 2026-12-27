use super::{Editor, Index2, lex};

impl Editor {
    // Prefer the parenthesis under the cursor to the one immediately before it.
    pub(super) fn parentheses(&self) -> Option<[Index2; 2]> {
        let mut target = self.state.cursor;
        let line = self.state.lines.iter_row().nth(target.row)?;
        if !matches!(line.get(target.col), Some('(' | ')')) {
            target.col = target.col.checked_sub(1)?;
            if !matches!(line.get(target.col), Some('(' | ')')) {
                return None;
            }
        }
        let mut stack = Vec::new();
        let mut state = lex::State::default();
        for (row, line) in self.state.lines.iter_row().enumerate() {
            let mut i = 0;
            while i < line.len() {
                let col = i;
                if !matches!(state.next(line, &mut i), lex::Region::Code) {
                    continue;
                }
                let pos = Index2::new(row, col);
                let c = line[col];
                if c == '(' {
                    stack.push(pos);
                } else if c == ')'
                    && let Some(open) = stack.pop()
                    && (open == target || pos == target)
                {
                    return Some([open, pos]);
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairs_skip_sql_literals_identifiers_and_nested_comments() {
        let mut editor = Editor::new("å( '((''(', [x]](], \"(\", /* ( /* ) */ \n(( */ (x) -- (\n)");
        editor.set_cursor(Index2::new(0, 1), false);
        assert_eq!(
            editor.parentheses(),
            Some([Index2::new(0, 1), Index2::new(2, 0)])
        );
        editor.set_cursor(Index2::new(2, 1), false);
        assert_eq!(editor.parentheses().unwrap()[0], Index2::new(0, 1));
        editor.set_cursor(Index2::new(1, 6), false);
        assert_eq!(editor.parentheses().unwrap()[1], Index2::new(1, 8));
        editor.set_cursor(Index2::new(0, 4), false);
        assert_eq!(editor.parentheses(), None);
        editor.set_cursor(Index2::new(1, 0), false);
        assert_eq!(editor.parentheses(), None);
        assert_eq!(Editor::new("(").parentheses(), None);
    }
}
