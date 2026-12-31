//! Sparse display lines shared by row inspection and SQL review.
use crate::grid::{Row, Value};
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

fn plain_value(text: &str, raw: bool) -> bool {
    if text.is_empty() || text == "NULL" {
        return false;
    }
    let trimmed = text.trim_start();
    raw || (!trimmed.is_empty() && !trimmed.starts_with(['[', '{']))
}

impl Document {
    pub fn plain(text: &str, width: u16, format: Format) -> Self {
        let mut doc = Self::default();
        doc.wrap(text, width, format);
        doc
    }

    pub fn new(row: &Row, headings: Vec<(usize, String)>, width: u16) -> Self {
        Self::inspect(row, headings, width, false)
    }
    pub fn inspect(row: &Row, headings: Vec<(usize, String)>, width: u16, raw: bool) -> Self {
        Self::inspect_until(row, headings, width, raw, || false).unwrap()
    }

    pub fn inspect_until(
        row: &Row,
        headings: Vec<(usize, String)>,
        width: u16,
        raw: bool,
        cancelled: impl Fn() -> bool,
    ) -> Option<Self> {
        let mut doc = Self::default();
        for (i, heading) in headings {
            if cancelled() {
                return None;
            }
            if doc.lines > 0 {
                doc.newline();
            }
            doc.headings.push(doc.lines);
            doc.wrap(&heading, width, Format::Heading);
            let owned;
            let text = match &row[i] {
                Value::Binary(bytes) => bytes.literal(),
                Value::Text(s) if plain_value(s, raw) => s.as_str(),
                v if raw && matches!(v, Value::Text(s) if !s.is_empty()) => {
                    owned = v.label();
                    &owned
                }
                v => {
                    owned = v.detail();
                    &owned
                }
            };
            doc.wrap_until(text, width, Format::Value, &cancelled)?;
        }
        Some(doc)
    }

    // Only preview a field whose representation is known from a bounded
    // prefix. JSON and whitespace may need the complete value to format.
    pub fn preview(heading: &str, value: &Value, width: u16, raw: bool) -> Option<Self> {
        let text = value.stored_text()?;
        let end = text.floor_char_boundary(16 * 1024);
        let mut prefix = &text[..end];
        if end < text.len() {
            // The final grapheme can continue beyond the byte limit.
            let (last, _) = prefix.grapheme_indices(true).next_back()?;
            prefix = &prefix[..last];
        }
        if !plain_value(prefix, raw) {
            return None;
        }
        let mut doc = Self::default();
        doc.headings.push(0);
        doc.wrap(heading, width, Format::Heading);
        doc.wrap(prefix, width, Format::Value);
        Some(doc)
    }

    fn newline(&mut self) {
        self.text.push('\n');
        self.lines += 1;
        if self.lines.is_multiple_of(STRIDE) {
            self.blocks.push(self.text.len());
        }
    }

    fn wrap(&mut self, text: &str, width: u16, format: Format) {
        self.wrap_until(text, width, format, || false).unwrap();
    }

    fn wrap_until(
        &mut self,
        text: &str,
        width: u16,
        format: Format,
        cancelled: impl Fn() -> bool,
    ) -> Option<()> {
        let mut used = 0;
        for (index, g) in text.graphemes(true).enumerate() {
            if index.is_multiple_of(1024) && cancelled() {
                return None;
            }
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
        Some(())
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

/// Word-wrapped row counts for each source line of a scrolling paragraph.
/// Messages show the whole script after a run. Wrapping it again on every
/// frame stalls the event loop, so keep counts until the text or width changes.
#[derive(Default)]
pub struct Wrapped {
    text: String,
    width: u16,
    // Byte offset where each line starts, and the first display row of each
    // line plus the total.
    starts: Vec<usize>,
    rows: Vec<usize>,
}

fn wrapped_rows(line: &str, width: u16) -> usize {
    let line = line.strip_suffix('\n').unwrap_or(line);
    let line = line.strip_suffix('\r').unwrap_or(line);
    ratatui::widgets::Paragraph::new(ratatui::text::Line::raw(line))
        .wrap(ratatui::widgets::Wrap { trim: false })
        .line_count(width)
}

impl Wrapped {
    pub fn update(&mut self, text: &str, width: u16) {
        if self.width == width && self.text == text {
            return;
        }
        // While a script runs, the header and messages change above SQL
        // that stays the same. Keep the counts of identical trailing lines:
        // `text[keep..]` equals `self.text[old..]` and both start a line.
        let (old, new) = (self.text.as_bytes(), text.as_bytes());
        let mut keep = new.len();
        if self.width == width {
            let same = old
                .iter()
                .rev()
                .zip(new.iter().rev())
                .take_while(|(a, b)| a == b)
                .count();
            keep -= same;
            let starts_line = |bytes: &[u8], k: usize| k == 0 || bytes[k - 1] == b'\n';
            while keep < new.len()
                && !(starts_line(new, keep) && starts_line(old, old.len() - (new.len() - keep)))
            {
                keep += 1;
            }
        }
        let old_keep = old.len() - (new.len() - keep);
        let first = self.starts.partition_point(|&s| s < old_keep);
        let mut starts = Vec::new();
        let mut rows = vec![0];
        let mut at = 0;
        for line in text[..keep].split_inclusive('\n') {
            starts.push(at);
            at += line.len();
            rows.push(rows[rows.len() - 1] + wrapped_rows(line, width));
        }
        if keep < new.len() {
            for k in first..self.starts.len() {
                starts.push(self.starts[k] - old_keep + keep);
                rows.push(rows[rows.len() - 1] + self.rows[k + 1] - self.rows[k]);
            }
        }
        self.text = text.into();
        self.width = width;
        self.starts = starts;
        self.rows = rows;
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn total(&self) -> usize {
        *self.rows.last().unwrap_or(&0)
    }

    /// The display row where the line containing `byte` starts.
    pub fn row_of(&self, byte: usize) -> usize {
        let line = self
            .starts
            .partition_point(|&s| s <= byte)
            .saturating_sub(1);
        self.rows.get(line).copied().unwrap_or(0)
    }

    /// The source lines that cover rows `top..top + height`, and how many
    /// display rows of the first line lie above `top`.
    pub fn window(&self, top: usize, height: usize) -> (&str, usize) {
        let first = self.rows.partition_point(|&r| r <= top).saturating_sub(1);
        let last = self.rows[..self.starts.len()].partition_point(|&r| r < top + height);
        if first >= self.starts.len() || last <= first {
            return ("", 0);
        }
        let end = self.starts.get(last).copied().unwrap_or(self.text.len());
        (&self.text[self.starts[first]..end], top - self.rows[first])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::Value;

    fn whole(text: &str, width: u16) -> usize {
        ratatui::widgets::Paragraph::new(text)
            .wrap(ratatui::widgets::Wrap { trim: false })
            .line_count(width)
    }

    #[test]
    fn wrapped_counts_match_the_paragraph_and_survive_changes_above() {
        let sql = "SELECT  a,\r\n\n  b FROM dbo.Långtnamn WHERE x = 'ett två tre fyra fem sex'\n"
            .repeat(50)
            + "-- slut";
        let mut wrapped = Wrapped::default();
        for (header, messages) in [
            ("Running · 1 ms", ""),
            ("Running · 12 ms", "(1 row affected)\n"),
            (
                "Done · 3 s",
                "(1 row affected)\nMsg 208, line 3\nInvalid object name.\n",
            ),
            ("Done · 3 s", ""),
        ] {
            for width in [17, 80, 17] {
                let text = format!("{header}\n{messages}\n{sql}");
                wrapped.update(&text, width);
                assert_eq!(wrapped.total(), whole(&text, width), "{header} {width}");
                let mut fresh = Wrapped::default();
                fresh.update(&text, width);
                assert_eq!(
                    (&wrapped.starts, &wrapped.rows),
                    (&fresh.starts, &fresh.rows)
                );
                let line = text.find("Invalid").unwrap_or(text.len() - 7);
                assert_eq!(wrapped.row_of(line), whole(&text[..line], width));
                for top in [0, 1, 5, wrapped.total() - 3] {
                    let (slice, skip) = wrapped.window(top, 6);
                    let rows = whole(slice, width);
                    assert!(skip < rows && rows - skip >= 6.min(wrapped.total() - top));
                }
            }
        }
    }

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

#[test]
fn preview_uses_complete_graphemes_and_matches_the_full_index() {
    let row = vec![Value::Text("A\u{30a}🌍東京ö👩‍💻abc ".repeat(2_000))];
    for width in [9, 33, 75] {
        let doc = Document::new(&row, vec![(0, "field".into())], width);
        let preview = Document::preview("field", &row[0], width, false).unwrap();
        assert!(preview.lines > 24);
        assert!(preview.page(0, 24).eq(doc.page(0, 24)));
        assert!(doc.text.starts_with(preview.text.trim_end_matches('\n')));
    }
    for text in ["  ", "[1,2]", "NULL", ""] {
        assert!(Document::preview("field", &Value::Text(text.into()), 12, false).is_none());
    }
}
