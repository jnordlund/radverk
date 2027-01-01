use super::*;
use crate::grid::Value;
use std::{borrow::Cow, fmt::Write};

// Keep frame cost bounded even for multi-megabyte cells. The inspector,
// clipboard and exports still use the original value.
fn cell_label<'a>(value: &'a Value, width: u16, scratch: &'a mut String) -> Cow<'a, str> {
    if let Some(text) = value.stored_text()
        && !text.is_empty()
        && text != "NULL"
    {
        return text_label(text, width);
    }
    scratch.clear();
    let label = match value {
        Value::Null => "NULL",
        Value::Bit(true) => "true",
        Value::Bit(false) => "false",
        Value::Number(n) => {
            write!(scratch, "{n}").unwrap();
            scratch.as_str()
        }
        _ => {
            *scratch = value.label();
            scratch.as_str()
        }
    };
    if label.len() <= usize::from(width) {
        Cow::Borrowed(label)
    } else {
        Cow::Owned(clip(label, width))
    }
}

fn text_label(text: &str, width: u16) -> Cow<'_, str> {
    let (first, last) = if text.len() > 1024 {
        (
            &text[..text.floor_char_boundary(512)],
            &text[text.ceil_char_boundary(text.len() - 512)..],
        )
    } else {
        if !text.chars().any(char::is_control) && text.width() <= usize::from(width) {
            return Cow::Borrowed(text);
        }
        let clean = display_text(text);
        if clean.width() <= usize::from(width) {
            return Cow::Owned(clean);
        }
        (text, text)
    };
    let mut label = String::new();
    let mut left = usize::from(width / 2);
    for part in display_text(first).graphemes(true) {
        if part.width() > left {
            break;
        }
        left -= part.width();
        label.push_str(part);
    }
    let suffix = display_text(last);
    let mut right = usize::from(width).saturating_sub(label.width() + 1);
    let mut start = suffix.len();
    for (i, part) in suffix.grapheme_indices(true).rev() {
        if part.width() > right {
            break;
        }
        right -= part.width();
        start = i;
    }
    label.push('…');
    label.push_str(&suffix[start..]);
    Cow::Owned(label)
}

impl Canvas<'_, '_> {
    pub(super) fn grid(&mut self, r: Rect, g: &mut Grid, live: bool, server_filter: bool) {
        let h = (r.height - 2) as usize;
        g.top = g
            .top
            .min(g.row)
            .max((g.row + 1).saturating_sub(h))
            .min(g.visible.len().saturating_sub(h));
        // Keep the six-cell gutter through the supported SQL result limits.
        let digits = g.visible.len().checked_ilog10().unwrap_or(0) as u16 + 1;
        let gutter = digits.max(6);
        let (cols, hidden) = g.layout(r.width.saturating_sub(gutter));
        let (rows, selection) = g.selection();
        self.put(
            r.x,
            r.y + 1,
            r.width,
            &"─".repeat(r.width as usize),
            ink(LINE),
        );
        self.put(r.x, r.y, 6, "    # ", ink(DIM));
        for i in g.top..g.visible.len().min(g.top + h) {
            let y = r.y + 2 + (i - g.top) as u16;
            let bg = if i == g.row { ROW } else { BG };
            self.f
                .buffer_mut()
                .set_style(Rect::new(r.x, y, r.width, 1), ink(FG).bg(bg));
            let alignment = if gutter == 6 { 5 } else { gutter as usize };
            self.put(
                r.x,
                y,
                gutter,
                &format!("{:>alignment$}", i + 1),
                ink(DIM).bg(bg),
            );
        }
        let mut x = r.x + gutter;
        let mut scratch = String::new();
        for (c, w) in cols {
            let col = &g.cols[c];
            let dir = g
                .sort
                .into_iter()
                .chain(g.secondary.iter().copied())
                .enumerate()
                .find(|(_, (i, _))| *i == c)
                .map(|(index, (_, down))| {
                    let arrow = if down { "↓" } else { "↑" };
                    if g.secondary.is_empty() {
                        format!(" {arrow}")
                    } else {
                        format!("{arrow}{}", index + 1)
                    }
                })
                .unwrap_or_default();
            let prefix = if col.pinned { "◆" } else { " " };
            let label = format!(
                "{prefix}{}{dir}",
                clip(
                    &display_text(&col.name),
                    w.saturating_sub(1 + dir.width() as u16)
                )
            );
            self.put(x, r.y, w, &label, ink(CYAN).bold());
            self.hits.push((Rect::new(x, r.y, w, 1), Sort(c)));
            for (i, &id) in g.visible.iter().enumerate().skip(g.top).take(h) {
                let y = r.y + 2 + (i - g.top) as u16;
                let v = &g.rows[id][c];
                let mut style = match v {
                    v if v.is_numeric() => ink(GOLD),
                    Value::Null => ink(DIM).italic(),
                    _ => ink(FG),
                };
                if i == g.row && c == g.col {
                    style = style.fg(BG).bg(MINT).bold()
                } else if rows.contains(&i) && selection.contains(&c) {
                    style = style.bg(RANGE).underlined()
                } else if i == g.row {
                    style = style.bg(ROW)
                }
                let cell = Rect::new(x, y, w, 1);
                self.f.buffer_mut().set_style(cell, style);
                let label = cell_label(v, w.saturating_sub(2), &mut scratch);
                let at = if v.is_numeric() {
                    x + w - 1 - label.width() as u16
                } else {
                    x + 1
                };
                self.put(at, y, w, &label, style);
                self.hits.push((cell, Cell(i, c)));
            }
            x += w;
            if x + 1 == r.right() && g.cols[c].width > w {
                break;
            }
            for y in r.y..r.bottom() {
                self.put(x, y, 1, if y == r.y + 1 { "┼" } else { "│" }, ink(LINE))
            }
            self.hits.push((Rect::new(x, r.y, 1, r.height), Divider(c)));
            x += 1;
        }
        // Show the full range even when some cells are off screen. The label
        // takes precedence over any column dividers it covers.
        if !g.visible.is_empty() && (rows.start() != rows.end() || selection.len() > 1) {
            let height = rows.end() - rows.start() + 1;
            self.button(
                r.x + 1,
                r.y + 1,
                &format!(" {height} × {} selected ", selection.len()),
                ink(MINT).bold(),
                Focus(Pane::Results),
            );
        }
        if hidden > 0 {
            self.put(
                r.x + 1,
                r.bottom(),
                24,
                &format!(" {hidden} pins hidden "),
                ink(GOLD),
            )
        }
        if g.visible.is_empty() {
            if g.rows.is_empty() && server_filter {
                self.button(
                    r.x + 2,
                    r.y + 3,
                    "No matching rows · f Server filter",
                    ink(GOLD),
                    ServerFilter,
                )
            } else if g.filter.is_empty() {
                self.put(
                    r.x + 2,
                    r.y + 3,
                    r.width - 3,
                    if live {
                        "No rows"
                    } else {
                        "No rows · F5 to simulate"
                    },
                    ink(DIM),
                )
            } else {
                self.button(
                    r.x + 2,
                    r.y + 3,
                    "No matching rows · Clear filter",
                    ink(GOLD),
                    Action::Clear,
                )
            }
        }
    }

    pub(super) fn detail(
        &mut self,
        r: Rect,
        g: &mut Grid,
        inspector: &mut crate::inspector::Inspector,
    ) {
        self.hits.push((r, Inspector));
        for y in r.y..r.bottom() {
            self.put(r.x, y, 1, "│", ink(EDGE))
        }
        self.put(r.x + 2, r.y, r.width - 6, "Row detail", ink(CYAN).bold());
        self.button(r.right() - 4, r.y, " × ", ink(MINT), Detail);
        self.put(
            r.x + 1,
            r.y + 1,
            r.width - 1,
            &"─".repeat(r.width as usize),
            ink(LINE),
        );
        if r.width >= 26 {
            use crate::inspector::Tool::*;
            self.button(
                r.x + 1,
                r.y + 1,
                if g.detail_pins.contains(&g.col) {
                    "P Unpin"
                } else {
                    "P Pin"
                },
                ink(CYAN),
                FieldTool(PinField),
            );
            self.button(
                r.x + 10,
                r.y + 1,
                if g.detail_max { "Z Back" } else { "Z Max" },
                ink(CYAN),
                FieldTool(MaxValue),
            );
            self.button(r.x + 18, r.y + 1, "G Find", ink(CYAN), FieldTool(Find));
        }
        if (30..54).contains(&r.width) {
            self.button(r.x + 25, r.y + 1, "R", ink(CYAN), RawDetail);
            self.button(r.x + 27, r.y + 1, "H", ink(CYAN), HideEmpty);
        }
        if r.width >= 54 {
            self.button(
                r.x + 27,
                r.y + 1,
                if g.raw_detail {
                    " R Pretty "
                } else {
                    " R Raw "
                },
                ink(CYAN),
                RawDetail,
            );
            self.button(
                r.x + 38,
                r.y + 1,
                if g.hide_empty {
                    " H Show empty "
                } else {
                    " H Hide empty "
                },
                ink(CYAN),
                HideEmpty,
            );
        }
        let body = Rect::new(r.x + 2, r.y + 2, r.width - 3, r.height - 2);
        let height = body.height as usize;
        let Some(doc) = inspector.prepare(g, body.width) else {
            let column = &g.cols[g.col];
            let value = &g.rows[g.visible[g.row]][g.col];
            if g.scroll.is_none()
                && let Some(page) = crate::document::Document::preview(
                    &format!("{}  {}", column.name, column.kind),
                    value,
                    body.width,
                    g.raw_detail,
                )
            {
                for (i, (heading, line)) in page.page(0, height).enumerate() {
                    let style = if heading.is_some() {
                        ink(MINT).bold()
                    } else {
                        ink(FG)
                    };
                    self.put(body.x, body.y + i as u16, body.width, line, style);
                }
            } else {
                self.put(body.x, body.y, body.width, "Preparing row…", ink(DIM));
            }
            return;
        };
        let order = g.detail_order();
        let active = order.iter().position(|&c| c == g.col).unwrap();
        let last = doc.lines.saturating_sub(height);
        let top = g
            .scroll
            .unwrap_or_else(|| doc.initial(active, height))
            .min(last);
        g.scroll = Some(top);
        if let Some(thumb) = (top * (height - 1)).checked_div(last) {
            self.button(
                r.right() - 15,
                r.y,
                " Top ",
                ink(CYAN),
                ScrollDetail(isize::MIN),
            );
            self.button(
                r.right() - 10,
                r.y,
                " End ",
                ink(CYAN),
                ScrollDetail(isize::MAX),
            );
            self.put(r.right() - 1, body.y + thumb as u16, 1, "┃", ink(MINT));
        }
        for (i, (header, line)) in doc.page(top, height).enumerate() {
            let y = body.y + i as u16;
            let style = match header {
                Some(c) if c == active => ink(MINT).bold(),
                Some(_) => ink(CYAN).bold(),
                None => ink(FG),
            };
            self.put(body.x, y, body.width, line, style);
            if let Some(c) = header {
                self.hits
                    .push((Rect::new(body.x, y, body.width, 1), Cell(g.row, order[c])));
                let kind = &g.cols[order[c]].kind;
                if let Some(name) = line.strip_suffix(kind) {
                    let offset = name.width() as u16;
                    self.put(body.x + offset, y, body.width - offset, kind, ink(DIM));
                }
            }
        }
    }
}

#[test]
fn reused_labels_preserve_special_values_and_clipping() {
    use Value::*;
    let mut scratch = String::new();
    for width in [2, 4, 8, 24] {
        for value in [
            Number(i64::MIN),
            Number(2),
            Null,
            Bit(true),
            Bit(false),
            Text(String::new()),
            Text("NULL".into()),
            Decimal {
                units: -125,
                scale: 2,
            },
            Float(4.5),
        ] {
            assert_eq!(
                cell_label(&value, width, &mut scratch),
                clip(&value.label(), width)
            );
        }
    }
    assert!(matches!(
        cell_label(&Text("東京".into()), 4, &mut scratch),
        Cow::Borrowed("東京")
    ));
    assert_eq!(
        cell_label(&Text("one\ntwo".into()), 8, &mut scratch),
        "one�two"
    );
    assert_eq!(
        cell_label(&Text("a👩‍💻long東京".into()), 6, &mut scratch),
        "a👩‍💻…京"
    );
}
