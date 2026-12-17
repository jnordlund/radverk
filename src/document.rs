//! Sparse display lines shared by row inspection and SQL review.
use crate::grid::Row;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

// Index every 64th display line. A cell containing millions of line breaks
// must not allocate a String or a widget for every line.
const STRIDE: usize = 64;

pub enum Format {
    Heading,
    Value,
    Sql,
}

#[derive(Default)]
pub struct Document {
    text: String,
    blocks: Vec<usize>,
    headings: Vec<usize>,
    pub lines: usize,
}

impl Document {
    pub fn plain(text: &str, width: u16, format: Format) -> Self {
        let mut doc = Self::default();
        doc.wrap(text, width, format);
        doc
    }

    pub fn new(row: &Row, headings: Vec<(usize, String)>, width: u16) -> Self {
        let mut doc = Self::default();
        for (i, heading) in headings {
            if doc.lines > 0 {
                doc.newline();
            }
            doc.headings.push(doc.lines);
            doc.wrap(&heading, width, Format::Heading);
            doc.wrap(&row[i].detail(), width, Format::Value);
        }
        doc
    }

    fn newline(&mut self) {
        self.text.push('\n');
        self.lines += 1;
        if self.lines.is_multiple_of(STRIDE) {
            self.blocks.push(self.text.len());
        }
    }

    fn wrap(&mut self, text: &str, width: u16, format: Format) {
        let mut used = 0;
        for g in text.graphemes(true) {
            if !matches!(format, Format::Heading) && matches!(g, "\n" | "\r\n") {
                self.newline();
                used = 0;
                continue;
            }
            let g = match g {
                "\t" => "⇥",
                "\r" => "␍",
                _ if g.starts_with(char::is_control) => "�",
                _ => g,
            };
            let cells = g.width();
            if used + cells > width as usize {
                self.newline();
                used = 0;
                if matches!(format, Format::Sql) {
                    self.text.push_str("↳ ");
                    used = 2;
                }
            }
            self.text.push_str(g);
            used += cells;
        }
        self.newline();
    }

    pub fn initial(&self, col: usize, height: usize) -> usize {
        let end = self.headings.get(col + 1).map_or(self.lines, |n| n - 1);
        if end <= height { 0 } else { self.headings[col] }
    }

    pub fn page(&self, top: usize, height: usize) -> impl Iterator<Item = (Option<usize>, &str)> {
        let block = top / STRIDE;
        let offset = if block == 0 {
            0
        } else {
            self.blocks[block - 1]
        };
        self.text[offset..]
            .split_terminator('\n')
            .skip(top % STRIDE)
            .take(height)
            .enumerate()
            .map(move |(i, line)| (self.headings.binary_search(&(top + i)).ok(), line))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::Value;

    #[test]
    fn wrapping_and_paging_preserve_graphemes_and_long_unbroken_text() {
        let value = "ÅA\u{30a}東京🦀".repeat(1000);
        let doc = Document::new(
            &vec![Value::Text(value.clone())],
            vec![(0, "Data".into())],
            27,
        );
        let mut joined = String::new();
        for top in (1..doc.lines).step_by(11) {
            for (heading, line) in doc.page(top, 11) {
                assert!(heading.is_none());
                assert!(line.width() <= 27);
                assert!(!line.starts_with('\u{30a}'));
                joined.push_str(line);
            }
        }
        assert_eq!(joined, value);
    }
}
