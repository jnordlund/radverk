//! SQL regions that suppress keyword coloring and parenthesis matching.
//! Only the state at a line boundary survives scrolling.
#[derive(Clone, Copy, Default)]
pub(crate) enum State {
    #[default]
    Code,
    Block(usize),
    Quoted(char),
}

#[cfg_attr(test, derive(Clone, Copy, Debug, PartialEq))]
pub(crate) enum Region {
    Code,
    Comment,
    String,
    Name,
}

impl State {
    /// Consume a quoted or commented region, or one ordinary code character.
    pub fn next(&mut self, line: &[char], i: &mut usize) -> Region {
        if matches!(self, Self::Code) {
            let ch = line[*i];
            *i += 1;
            match ch {
                '-' if line.get(*i) == Some(&'-') => {
                    *i = line.len();
                    return Region::Comment;
                }
                '/' if line.get(*i) == Some(&'*') => {
                    *i += 1;
                    *self = Self::Block(1);
                }
                '[' => *self = Self::Quoted(']'),
                '"' | '\'' => *self = Self::Quoted(ch),
                _ => return Region::Code,
            }
        }
        match *self {
            Self::Block(mut depth) => {
                while *i < line.len() {
                    let c = line[*i];
                    *i += 1;
                    if c == '/' && line.get(*i) == Some(&'*') {
                        *i += 1;
                        depth += 1;
                    } else if c == '*' && line.get(*i) == Some(&'/') {
                        *i += 1;
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                }
                *self = if depth == 0 {
                    Self::Code
                } else {
                    Self::Block(depth)
                };
                Region::Comment
            }
            Self::Quoted(end) => {
                while *i < line.len() {
                    let c = line[*i];
                    *i += 1;
                    if c == end {
                        if line.get(*i) != Some(&end) {
                            *self = Self::Code;
                            break;
                        }
                        *i += 1;
                    }
                }
                if end == '\'' {
                    Region::String
                } else {
                    Region::Name
                }
            }
            Self::Code => unreachable!(),
        }
    }
}

#[derive(Default)]
pub(super) struct Lines(Vec<State>);

impl Lines {
    pub fn invalidate(&mut self, row: usize) {
        self.0.truncate(row);
    }

    pub fn start(&mut self, lines: &edtui::Lines, row: usize) -> State {
        // Lazily scan only the missing prefix, including any folded lines.
        let first = self.0.len();
        if first < row {
            let mut state = self.0.last().copied().unwrap_or_default();
            for line in lines.iter_row().skip(first).take(row - first) {
                let mut i = 0;
                while i < line.len() {
                    state.next(line, &mut i);
                }
                self.0.push(state);
            }
        }
        row.checked_sub(1).map(|r| self.0[r]).unwrap_or_default()
    }
}
