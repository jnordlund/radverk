//! Excel export of the same immutable view used by CSV and JSON.
use super::*;
use rust_xlsxwriter::{Format, Workbook, XlsxError};
use unicode_width::UnicodeWidthStr;

impl View {
    pub(super) fn excel(&self, out: &mut (impl Write + Send)) -> Result<()> {
        if self.cols.is_empty() || self.cols.len() > 16_384 || self.rows.len() >= 1_048_576 {
            return Err("Result exceeds Excel sheet limits or has no columns.".into());
        }
        self.write_book(out).map_err(|err| match err {
            XlsxError::IoError(e) => crate::storage::Error::io("Cannot write Excel workbook.", e),
            XlsxError::MaxStringLengthExceeded => {
                "Excel cell exceeds 32,767 characters. Try CSV or JSON.".into()
            }
            _ => "Cannot write Excel workbook.".into(),
        })
    }

    fn write_book(&self, out: &mut (impl Write + Send)) -> std::result::Result<(), XlsxError> {
        let mut book = Workbook::new();
        let sheet = book.add_worksheet_with_constant_memory()?;
        sheet.set_name("Results")?.set_freeze_panes(1, 0)?;
        let heading = Format::new()
            .set_bold()
            .set_background_color(0x173B4E)
            .set_font_color(0xFFFFFF);
        let null = Format::new().set_background_color(0xE8EDF2);
        let empty = Format::new().set_num_format("@");
        sheet.set_row_height(0, 22)?;
        for (i, name) in self.names.iter().enumerate() {
            let col = i as u16;
            let widest = self
                .rows
                .iter()
                .take(32)
                .map(|row| {
                    row[self.cols[i]]
                        .stored_text()
                        .map_or(16, |s| s.chars().take(48).count())
                })
                .max()
                .unwrap_or_default();
            sheet.set_column_width(col, (name.width().max(widest) + 5).clamp(18, 48) as f64)?;
            sheet.write_string_with_format(0, col, name, &heading)?;
        }
        if !self.rows.is_empty() {
            sheet.autofilter(0, 0, self.rows.len() as u32, self.cols.len() as u16 - 1)?;
        }
        for (i, row) in self.rows.iter().enumerate() {
            self.progress.check(i)?;
            let r = i as u32 + 1;
            for (j, &source) in self.cols.iter().enumerate() {
                let c = j as u16;
                match &row[source] {
                    Value::Null => sheet.write_blank(r, c, &null)?,
                    Value::Text(text) if text.is_empty() => sheet.write_blank(r, c, &empty)?,
                    // Preserve larger integers and exact decimals as text.
                    Value::Number(n) if n.unsigned_abs() < 1_000_000_000_000_000 => {
                        sheet.write_number(r, c, *n as f64)?
                    }
                    // Explicit strings keep formulas and URLs inert.
                    Value::Text(text) => sheet.write_string(r, c, text)?,
                    Value::Binary(bytes) => sheet.write_string(r, c, bytes.literal())?,
                    v => sheet.write_string(r, c, v.raw())?,
                };
            }
        }
        book.save_to_writer(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::Column;
    use std::io::Read;

    #[test]
    fn excel_preserves_order_precision_and_literal_strings() {
        let mut grid = Grid::new(
            ["id", "=name", "amount", "missing", "big", "omit"]
                .map(|n| Column::new(n, "", 10))
                .into(),
            vec![
                vec![
                    Value::Number(42),
                    Value::Text("=Malmö & <x>".into()),
                    Value::Decimal {
                        units: 1234567890123456789,
                        scale: 2,
                    },
                    Value::Null,
                    Value::Number(i64::MAX),
                    Value::Text("excluded".into()),
                ],
                vec![
                    Value::Number(3),
                    Value::Text("hidden".into()),
                    Value::Null,
                    Value::Null,
                    Value::Null,
                    Value::Null,
                ],
            ],
        );
        grid.cols[1].pinned = true;
        grid.toggle_column(5).unwrap();
        grid.move_column(0, true).unwrap();
        grid.filter = "malmö".into();
        grid.refresh();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("data.XLSX");
        assert_eq!(
            Destination::check(path.clone())
                .unwrap()
                .save(View::all(&grid))
                .unwrap(),
            1
        );
        let mut zip = zip::ZipArchive::new(fs::File::open(path).unwrap()).unwrap();
        let mut xml = String::new();
        zip.by_name("xl/worksheets/sheet1.xml")
            .unwrap()
            .read_to_string(&mut xml)
            .unwrap();
        assert!(
            xml.contains("=Malmö &amp; &lt;x&gt;")
                && !xml.contains("<f>")
                && !xml.contains("hidden")
                && !xml.contains("omit")
                && !xml.contains("excluded")
        );
        assert!(xml.contains("12345678901234567.89") && xml.contains("9223372036854775807"));
        assert!(xml.contains("r=\"C2\"><v>42</v>") && xml.contains("r=\"D2\""));
        assert!(xml.contains("A1:E2") && xml.contains("frozen"));
    }

    #[test]
    fn excel_rejects_oversize_text_without_replacing_a_file() {
        let grid = Grid::new(
            vec![Column::new("name", "", 10)],
            vec![vec![Value::Text("x".repeat(32768))]],
        );
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("existing.xlsx");
        fs::write(&path, b"original").unwrap();
        assert!(
            Destination::check(path.clone())
                .unwrap()
                .save(View::all(&grid))
                .unwrap_err()
                .to_string()
                .contains("32,767")
        );
        assert_eq!(fs::read(path).unwrap(), b"original");
    }
}
