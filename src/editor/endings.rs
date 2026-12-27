//! The editor counts every line break as one character. Keep the on-disk
//! separators alongside the text so editing a line cannot shift later CRLFs.
use std::{ops::Range, sync::Arc};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Ending {
    Lf,
    CrLf,
}

#[derive(Clone)]
pub(super) struct Endings {
    default: Ending,
    // Only mixed files need a map. The final unterminated line gets a
    // placeholder so line moves and duplicates can use the same row indices.
    mixed: Option<Arc<Vec<Ending>>>,
}

impl Endings {
    pub fn from_text(text: &str) -> Self {
        let breaks = text
            .split_inclusive('\n')
            .filter(|line| line.ends_with('\n'))
            .map(|line| {
                if line.ends_with("\r\n") {
                    Ending::CrLf
                } else {
                    Ending::Lf
                }
            });
        let default = breaks.clone().next().unwrap_or(Ending::Lf);
        let mixed = breaks
            .clone()
            .any(|e| e != default)
            .then(|| Arc::new(breaks.chain([default]).collect()));
        Self { default, mixed }
    }

    /// Whether inserting these breaks leaves every line ending as it is.
    pub fn keeps(&self, breaks: &[Ending]) -> bool {
        self.mixed.is_none() && breaks.iter().all(|&e| e == self.default)
    }

    pub fn rows_mut(&mut self) -> Option<&mut Vec<Ending>> {
        self.mixed.as_mut().map(Arc::make_mut)
    }

    pub fn newline(&self) -> &'static str {
        match self.default {
            Ending::Lf => "\n",
            Ending::CrLf => "\r\n",
        }
    }

    pub fn normalize_input(&self, input: &str) -> (String, Vec<Ending>) {
        let mut text = String::with_capacity(input.len());
        let mut breaks = Vec::new();
        let mut chars = input.chars().peekable();
        while let Some(c) = chars.next() {
            let ending = match c {
                '\r' if chars.next_if_eq(&'\n').is_some() => Ending::CrLf,
                '\r' => self.default,
                '\n' => Ending::Lf,
                _ => {
                    if c == '\t' || !c.is_control() {
                        text.push(c);
                    }
                    continue;
                }
            };
            breaks.push(ending);
            text.push('\n');
        }
        (text, breaks)
    }

    // Pasted SQL supplies its own breaks, even when the visible text is
    // unchanged. Keep the document default for subsequent Enter presses.
    pub fn with_inserted_breaks(
        &self,
        text: &str,
        range: Range<usize>,
        breaks: &[Ending],
    ) -> Option<Self> {
        if (breaks.is_empty() && !text[range.clone()].contains('\n'))
            || (self.mixed.is_none() && breaks.iter().all(|&e| e == self.default))
        {
            return None;
        }
        let start = text[..range.start].matches('\n').count();
        let end = start + text[range].matches('\n').count();
        if let Some(rows) = &self.mixed
            && &rows[start..end] == breaks
        {
            return None;
        }
        let mut rows = self
            .mixed
            .as_deref()
            .cloned()
            .unwrap_or_else(|| vec![self.default; text.matches('\n').count() + 1]);
        rows.splice(start..end, breaks.iter().copied());
        Some(Self {
            default: self.default,
            mixed: Some(Arc::new(rows)),
        })
    }

    pub fn replace(&mut self, text: &str, range: Range<usize>, replacement: &str) {
        let Some(rows) = &mut self.mixed else {
            return;
        };
        let old = &text[range.clone()];
        if !old.contains('\n') && !replacement.contains('\n') {
            return;
        }
        let start = text[..range.start].matches('\n').count();
        let end = start + old.matches('\n').count();
        let rows = Arc::make_mut(rows);
        // ScriptDom changes spacing and keyword case but preserves tokens.
        // Match breaks by the number of non-space characters before them,
        // so new layout lines cannot displace a break inside a SQL literal.
        let mut previous = break_positions(old)
            .zip(rows[start..end].iter().copied())
            .peekable();
        let updated: Vec<_> = break_positions(replacement)
            .map(|pos| {
                while previous.next_if(|&(at, _)| at < pos).is_some() {}
                previous
                    .next_if(|&(at, _)| at == pos)
                    .map_or(self.default, |(_, e)| e)
            })
            .collect();
        rows.splice(start..end, updated);
    }

    /// Compare the on-disk representation without rebuilding the script.
    pub fn matches(&self, lines: &edtui::Lines, original: &str) -> bool {
        let mut chars = original.chars();
        for (i, line) in lines.iter_row().enumerate() {
            if i > 0 {
                let ending = self.mixed.as_ref().map_or(self.default, |rows| rows[i - 1]);
                if ending == Ending::CrLf && chars.next() != Some('\r') {
                    return false;
                }
                if chars.next() != Some('\n') {
                    return false;
                }
            }
            if line.iter().any(|&c| chars.next() != Some(c)) {
                return false;
            }
        }
        chars.next().is_none()
    }

    pub fn render(&self, text: String, first_row: usize) -> String {
        let Some(rows) = &self.mixed else {
            return match self.default {
                Ending::Lf => text,
                Ending::CrLf => text.replace('\n', "\r\n"),
            };
        };
        let mut out = String::with_capacity(text.len());
        for (i, line) in text.split_inclusive('\n').enumerate() {
            if rows[first_row + i] == Ending::CrLf
                && let Some(body) = line.strip_suffix('\n')
            {
                out.push_str(body);
                out.push_str("\r\n");
            } else {
                out.push_str(line);
            }
        }
        out
    }
}

fn break_positions(text: &str) -> impl Iterator<Item = usize> + '_ {
    let mut pos = 0;
    text.chars().filter_map(move |c| {
        if !c.is_whitespace() {
            pos += 1;
        }
        (c == '\n').then_some(pos)
    })
}
