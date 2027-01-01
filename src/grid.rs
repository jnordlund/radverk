mod local;
mod search;
pub use local::{Layout, LocalOrder};
use std::{cmp::Ordering, sync::Arc};
use unicode_width::UnicodeWidthStr;

/// Keep the display form of a byte value, even in a mixed sql_variant column.
/// Only a value encoded from bytes can be emitted as an unquoted SQL literal.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Binary(String);

impl Binary {
    pub fn from_bytes(bytes: &[u8]) -> Self {
        use std::fmt::Write;
        let mut hex = String::with_capacity(2 + 2 * bytes.len());
        hex.push_str("0x");
        for b in bytes {
            write!(hex, "{b:02X}").unwrap();
        }
        Self(hex)
    }

    pub fn literal(&self) -> &str {
        &self.0
    }
}

#[derive(PartialEq, Debug)]
pub enum Value {
    Null,
    Bit(bool),
    Number(i64),
    Decimal { units: i128, scale: u8 },
    Real(f32),
    Float(f64),
    Instant(chrono::DateTime<chrono::FixedOffset>),
    Binary(Binary),
    Text(String),
}
pub type Row = Vec<Value>;

impl Value {
    /// Borrow variable-length cell data for display and size accounting.
    pub fn stored_text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            Self::Binary(bytes) => Some(bytes.literal()),
            _ => None,
        }
    }

    pub fn is_numeric(&self) -> bool {
        matches!(
            self,
            Self::Number(_) | Self::Decimal { .. } | Self::Real(_) | Self::Float(_)
        )
    }

    pub fn compare(&self, other: &Self) -> Ordering {
        use Value::*;
        match (self, other) {
            (Null, Null) => Ordering::Equal,
            (Null, _) => Ordering::Less,
            (_, Null) => Ordering::Greater,
            (Bit(a), Bit(b)) => a.cmp(b),
            (Bit(_), _) => Ordering::Less,
            (_, Bit(_)) => Ordering::Greater,
            (Number(a), Number(b)) => a.cmp(b),
            (
                Decimal {
                    units: a,
                    scale: sa,
                },
                Decimal {
                    units: b,
                    scale: sb,
                },
            ) => {
                // A result column normally has one fixed scale. Avoid rounding even
                // if values with different scales are brought together.
                match sa.cmp(sb) {
                    Ordering::Equal => a.cmp(b),
                    Ordering::Greater => other.compare(self).reverse(),
                    Ordering::Less => 10_i128
                        .checked_pow((sb - sa).into())
                        .and_then(|factor| a.checked_mul(factor))
                        .map_or_else(|| a.cmp(&0), |scaled| scaled.cmp(b)),
                }
            }
            (Real(a), Real(b)) => a.total_cmp(b),
            (Float(a), Float(b)) => a.total_cmp(b),
            (Instant(a), Instant(b)) => a.cmp(b),
            (Binary(a), Binary(b)) => a.cmp(b),
            (Text(a), Text(b)) => a.cmp(b),
            // Keep a consistent order even for mixed-type synthetic rows.
            (Number(_), _) => Ordering::Less,
            (_, Number(_)) => Ordering::Greater,
            (Decimal { .. }, _) => Ordering::Less,
            (_, Decimal { .. }) => Ordering::Greater,
            (Real(_), _) => Ordering::Less,
            (_, Real(_)) => Ordering::Greater,
            (Float(_), _) => Ordering::Less,
            (_, Float(_)) => Ordering::Greater,
            (Instant(_), _) => Ordering::Less,
            (_, Instant(_)) => Ordering::Greater,
            (Binary(_), Text(_)) => Ordering::Less,
            (Text(_), Binary(_)) => Ordering::Greater,
        }
    }

    // Result comparison keeps type changes visible. Only local sorting
    // treats equal numeric values of different types as ties.
    fn sort_cmp(&self, other: &Self) -> Ordering {
        use Value::*;
        match (self, other) {
            // A sql_variant column can mix bit, integral, fixed-point and
            // floating-point values. Keep their original export representations.
            (Bit(a), _) => Number(i64::from(*a)).sort_cmp(other),
            (_, Bit(b)) => self.sort_cmp(&Number(i64::from(*b))),
            (Number(a), Decimal { .. }) => Decimal {
                units: (*a).into(),
                scale: 0,
            }
            .sort_cmp(other),
            (Decimal { .. }, Number(_)) => other.sort_cmp(self).reverse(),
            (Real(a), _) => Float(f64::from(*a)).sort_cmp(other),
            (_, Real(b)) => self.sort_cmp(&Float(f64::from(*b))),
            (Float(a), Number(_) | Decimal { .. }) => {
                // Never narrow an integer or decimal to f64 for comparison.
                let Ok(left) = bigdecimal::BigDecimal::try_from(*a) else {
                    return a.total_cmp(&0.0);
                };
                if *a == 0.0 && a.is_sign_negative() && other.sort_cmp(&Number(0)).is_eq() {
                    return Ordering::Less;
                }
                let right = match other {
                    Number(b) => bigdecimal::BigDecimal::from(*b),
                    Decimal { units, scale } => {
                        bigdecimal::BigDecimal::new((*units).into(), (*scale).into())
                    }
                    _ => unreachable!(),
                };
                left.cmp(&right)
            }
            (Number(_) | Decimal { .. }, Float(_)) => other.sort_cmp(self).reverse(),
            _ => self.compare(other),
        }
    }

    pub fn raw(&self) -> String {
        match self {
            Self::Null => "NULL".into(),
            Self::Bit(b) => b.to_string(),
            Self::Number(n) => n.to_string(),
            Self::Decimal { units, scale } => {
                let scale = *scale as usize;
                let mut digits = format!("{:0width$}", units.unsigned_abs(), width = scale + 1);
                if scale > 0 {
                    digits.insert(digits.len() - scale, '.');
                }
                if *units < 0 {
                    digits.insert(0, '-');
                }
                digits
            }
            Self::Real(v) => v.to_string(),
            Self::Float(v) => v.to_string(),
            Self::Instant(v) => v.to_rfc3339(),
            Self::Binary(bytes) => bytes.literal().to_owned(),
            Self::Text(t) => t.clone(),
        }
    }
    pub fn label(&self) -> String {
        match self {
            Self::Text(t) if t.is_empty() => "\"\"".into(),
            Self::Text(t) if t == "NULL" => "\"NULL\"".into(),
            _ => self.raw(),
        }
    }
    fn matches_label(&self, needle: &str, scratch: &mut String) -> bool {
        use std::fmt::Write;
        scratch.clear();
        match self {
            Self::Number(n) => write!(scratch, "{n}").unwrap(),
            Self::Null => return "null".contains(needle),
            Self::Bit(true) => return "true".contains(needle),
            Self::Bit(false) => return "false".contains(needle),
            Self::Text(s) if s.is_empty() => return "\"\"".contains(needle),
            Self::Text(s) if s == "NULL" => return "\"null\"".contains(needle),
            Self::Binary(bytes) => {
                scratch.push_str(bytes.literal());
                scratch.make_ascii_lowercase();
            }
            Self::Text(s) if s.is_ascii() => {
                scratch.push_str(s);
                scratch.make_ascii_lowercase();
            }
            // Whole-string lowercasing preserves contextual mappings such as final sigma.
            Self::Text(s) => return s.to_lowercase().contains(needle),
            _ => return self.label().to_lowercase().contains(needle),
        }
        scratch.contains(needle)
    }

    pub fn detail(&self) -> String {
        match self {
            Self::Null => "SQL NULL".into(),
            Self::Text(t) if t.is_empty() => "\"\" (empty string)".into(),
            Self::Text(t) if t.trim().is_empty() => format!("{t:?} (whitespace)"),
            Self::Text(t) if t != "NULL" => pretty_json(t).unwrap_or_else(|| t.clone()),
            _ => self.label(),
        }
    }
}

// Validate without materializing a JSON tree. Change only whitespace so repeated
// keys, the original key order, escapes and exact number literals survive.
fn pretty_json(text: &str) -> Option<String> {
    if !text.trim_start().starts_with(['[', '{']) {
        return None;
    }
    serde_json::from_str::<serde::de::IgnoredAny>(text).ok()?;
    let mut out = String::with_capacity(text.len());
    let mut depth = 0usize;
    let mut quoted = false;
    let mut escape = false;
    let mut previous = ' ';
    for ch in text.chars() {
        if quoted {
            out.push(ch);
            if escape {
                escape = false;
            } else if ch == '\\' {
                escape = true;
            } else if ch == '"' {
                quoted = false;
            }
            continue;
        }
        if ch.is_ascii_whitespace() {
            continue;
        }
        let closing = matches!(ch, ']' | '}');
        if closing {
            depth = depth.checked_sub(1)?;
        }
        let opening = matches!(previous, '[' | '{');
        if previous == ',' || opening != closing {
            // Avoid unbounded indentation growth on deeply nested input.
            if depth > 128 || out.len() > text.len() + 8 * 1024 * 1024 {
                return None;
            }
            out.push('\n');
            out.extend(std::iter::repeat_n(' ', depth * 2));
        }
        out.push(ch);
        match ch {
            '"' => quoted = true,
            '[' | '{' => depth += 1,
            ':' => out.push(' '),
            _ => {}
        }
        previous = ch;
    }
    Some(out)
}

#[derive(Clone)]
pub struct Column {
    pub name: String,
    pub kind: String,
    pub width: u16,
    manual: bool,
    natural: u16,
    pub pinned: bool,
    pub hidden: bool,
}
impl Column {
    pub fn new(name: &str, kind: &str, width: u16) -> Self {
        Self {
            name: name.into(),
            kind: kind.into(),
            width,
            manual: false,
            natural: Self::header_width(name),
            pinned: false,
            hidden: false,
        }
    }

    // Reserve room for the pin and sort direction even before sorting.
    fn header_width(name: &str) -> u16 {
        (name.width() + 4).clamp(5, 60) as u16
    }

    pub fn set_width(&mut self, width: u16) {
        self.width = width.clamp(5, 60);
        self.manual = true;
    }

    fn measure(&mut self, value: &Value) {
        if self.natural == 60 {
            return;
        }
        let cells = match value {
            Value::Binary(bytes) => bytes.literal().len(),
            Value::Text(s) if s.len() > 512 => 60,
            Value::Text(s) if !s.is_empty() && s != "NULL" => s.width(),
            Value::Number(n) => {
                n.unsigned_abs().checked_ilog10().unwrap_or(0) as usize + 1 + usize::from(*n < 0)
            }
            _ => value.label().width(),
        };
        self.natural = self.natural.max((cells + 2).min(60) as u16);
    }

    fn compact(&self) -> u16 {
        if self.manual {
            self.width
        } else {
            self.natural.min(16)
        }
    }
}
#[derive(Default)]
pub struct Grid {
    pub cols: Vec<Column>,
    // Only this permutation changes. Source indices still address the original
    // row, table metadata, primary key and optimistic write checks.
    order: Vec<usize>,
    pub rows: Vec<Arc<Row>>,
    pub visible: Vec<usize>,
    pub row: usize,
    pub col: usize,
    pub top: usize,
    pub left: usize,
    pub anchor: Option<(usize, usize)>,
    pub sort: Option<(usize, bool)>,
    pub secondary: Vec<(usize, bool)>,
    pub raw_detail: bool,
    pub detail_pins: Vec<usize>,
    pub detail_max: bool,
    pub detail_search: String,
    pub hide_empty: bool,
    pub layouts: std::collections::BTreeMap<String, Layout>,
    pub filter: String,
    search: Option<search::Search>,
    pub filters: std::collections::BTreeMap<String, LocalOrder>,
    pub recent_filters: std::collections::VecDeque<LocalOrder>,
    pub hidden_match: bool,
    pub detail: bool,
    pub detail_needs_layout: bool,
    pub scroll: Option<usize>,
    pub messages: bool,
    pub partial: bool,
}

impl Grid {
    pub fn new(cols: Vec<Column>, rows: Vec<Row>) -> Self {
        let mut grid = Self {
            order: (0..cols.len()).collect(),
            cols,
            ..Self::default()
        };
        grid.append(rows);
        grid
    }
    pub fn columns(&self) -> Vec<usize> {
        let mut order = self.order.clone();
        order.sort_by_key(|&c| !self.cols[c].pinned);
        order
    }
    pub fn order(&self) -> Vec<usize> {
        let mut order = self.columns();
        order.retain(|&i| !self.cols[i].hidden);
        order
    }
    pub fn detail_visible(&self) -> bool {
        self.detail && !self.messages && !self.visible.is_empty()
    }
    pub fn detail_order(&self) -> Vec<usize> {
        let mut order = self.order();
        if self.detail_max {
            return vec![self.col];
        }
        order.sort_by_key(|i| !self.detail_pins.contains(i));
        if self.hide_empty
            && let Some(&id) = self.visible.get(self.row)
        {
            order.retain(|&i| {
                i == self.col
                    || !matches!(&self.rows[id][i], Value::Null)
                        && !matches!(&self.rows[id][i],Value::Text(s) if s.is_empty())
            });
        }
        order
    }
    pub fn inherit_columns(&mut self, old: &Self) {
        self.order.clone_from(&old.order);
        self.layouts.clone_from(&old.layouts);
        for (prev, new) in old.cols.iter().zip(&mut self.cols) {
            new.width = prev.width;
            new.manual = prev.manual;
            new.pinned = prev.pinned;
            new.hidden = prev.hidden;
        }
        self.left = old.left;
        self.col = old.col;
    }
    fn layout_changed(&mut self) {
        self.left = 0;
        self.anchor = None;
        self.scroll = None;
    }
    pub fn toggle_pin(&mut self, col: usize) {
        self.cols[col].pinned ^= true;
        self.layout_changed();
    }
    pub fn toggle_column(&mut self, col: usize) -> crate::storage::Result<()> {
        self.set_columns_hidden(&[col], !self.cols[col].hidden)
    }
    pub fn set_columns_hidden(&mut self, ids: &[usize], hide: bool) -> crate::storage::Result<()> {
        let mut hidden: Vec<_> = self.cols.iter().map(|c| c.hidden).collect();
        for &i in ids {
            hidden[i] = hide;
        }
        self.apply_visibility(hidden)
    }
    pub fn show_only(&mut self, ids: &[usize]) -> crate::storage::Result<()> {
        let mut hidden = vec![true; self.cols.len()];
        for &i in ids {
            hidden[i] = false;
        }
        self.apply_visibility(hidden)
    }
    fn apply_visibility(&mut self, hidden: Vec<bool>) -> crate::storage::Result<()> {
        if hidden.iter().all(|&h| h) {
            return Err("Keep at least one column visible.".into());
        }
        if self
            .cols
            .iter()
            .map(|c| c.hidden)
            .eq(hidden.iter().copied())
        {
            return Ok(());
        }
        if hidden[self.col] {
            let order = self.columns();
            let i = order.iter().position(|&c| c == self.col).unwrap();
            self.col = *order[i + 1..]
                .iter()
                .chain(order[..i].iter().rev())
                .find(|&&c| !hidden[c])
                .unwrap();
        }
        for (col, hide) in self.cols.iter_mut().zip(hidden) {
            col.hidden = hide;
        }
        self.refresh_visibility();
        self.layout_changed();
        Ok(())
    }
    fn refresh_visibility(&mut self) {
        // A search snapshots column visibility. Update the committed warning
        // for Esc, then restart the requested view against the new columns.
        let pending = self.pending_filter().cloned();
        if !self.cols.iter().any(|c| c.hidden) {
            self.hidden_match = false;
        } else if !self.filter.is_empty() {
            self.refresh();
        }
        if let Some(order) = pending {
            self.request_filter(order);
        }
    }
    pub fn move_column(&mut self, col: usize, right: bool) -> crate::storage::Result<()> {
        let i = self.order.iter().position(|&c| c == col).unwrap();
        let same_group = |&c: &usize| self.cols[c].pinned == self.cols[col].pinned;
        let other = if right {
            self.order[i + 1..]
                .iter()
                .position(same_group)
                .map(|j| i + 1 + j)
        } else {
            self.order[..i].iter().rposition(same_group)
        };
        let Some(j) = other else {
            return Err("Already at the edge of this pin group.".into());
        };
        self.order.swap(i, j);
        self.layout_changed();
        Ok(())
    }
    pub fn reset_columns(&mut self) {
        self.order = (0..self.cols.len()).collect();
        let reveal = self.cols.iter().any(|c| c.hidden);
        for c in &mut self.cols {
            c.hidden = false;
            c.manual = false;
        }
        if reveal {
            self.refresh_visibility();
        }
        self.layout_changed();
    }
    pub fn select(&mut self, row: usize, col: usize, extend: bool) {
        if extend {
            self.anchor.get_or_insert((self.row, self.col));
        } else {
            self.anchor = None
        }
        self.row = row.min(self.visible.len().saturating_sub(1));
        self.col = col;
        self.scroll = None;
    }
    pub fn step(&mut self, dx: isize, dy: isize, extend: bool) {
        let order = self.order();
        let pos = order.iter().position(|&i| i == self.col).unwrap();
        let next = pos.saturating_add_signed(dx).min(order.len() - 1);
        self.select(self.row.saturating_add_signed(dy), order[next], extend);
    }
    pub fn selection(&self) -> (std::ops::RangeInclusive<usize>, Vec<usize>) {
        let (r, c) = self.anchor.unwrap_or((self.row, self.col));
        let order = self.order();
        let pos = |col| order.iter().position(|&i| i == col).unwrap();
        let (a, b) = (pos(c), pos(self.col));
        (
            r.min(self.row)..=r.max(self.row),
            order[a.min(b)..=a.max(b)].to_vec(),
        )
    }
    pub fn copy(&self) -> Option<String> {
        let view = crate::export::View::selection(self)?;
        let mut bytes = vec![];
        view.clipboard(&mut bytes).ok()?;
        String::from_utf8(bytes).ok()
    }
    pub fn refresh(&mut self) {
        self.cancel_filter();
        let id = self.visible.get(self.row).copied();
        self.visible.clear();
        self.hidden_match = false;
        self.extend_visible(0, id, || false);
        self.anchor = None;
        self.scroll = None;
    }
    fn extend_visible(
        &mut self,
        start: usize,
        selected: Option<usize>,
        cancelled: impl Fn() -> bool,
    ) {
        let predicate = local::Predicate::parse(&self.filter, self.cols.len());
        let previous = self.visible.len();
        let needle = if self.filter.starts_with("::") {
            &self.filter[1..]
        } else {
            &self.filter
        }
        .to_lowercase();
        let mut scratch = String::new();
        let incoming = (start..self.rows.len()).take_while(|_| !cancelled());
        self.visible.extend(incoming.filter(|&id| {
            if let Some(p) = &predicate {
                return match p.row_match(&self.rows[id], &self.cols) {
                    local::RowMatch::None => false,
                    local::RowMatch::Visible => true,
                    local::RowMatch::Hidden => {
                        self.hidden_match = true;
                        true
                    }
                };
            }
            if needle.is_empty() {
                return true;
            }
            let mut hidden = false;
            for (col, value) in self.cols.iter().zip(self.rows[id].iter()) {
                if value.matches_label(&needle, &mut scratch) {
                    if !col.hidden {
                        return true;
                    }
                    hidden = true;
                }
            }
            self.hidden_match |= hidden;
            hidden
        }));
        if cancelled() {
            return;
        }
        if let Some((col, desc)) = self.sort {
            let compare = |&a: &usize, &b: &usize| {
                for (i, reverse) in
                    std::iter::once((col, desc)).chain(self.secondary.iter().copied())
                {
                    let cmp = self.rows[a][i].sort_cmp(&self.rows[b][i]);
                    if !cmp.is_eq() {
                        return if reverse { cmp.reverse() } else { cmp };
                    }
                }
                Ordering::Equal
            };
            let ids = &mut self.visible;
            ids[previous..].sort_by(compare);
            if previous > 0
                && previous < ids.len()
                && compare(&ids[previous - 1], &ids[previous]).is_gt()
            {
                // Merge backwards. Only the incoming indices need scratch space.
                // Insert after equal old keys to preserve arrival order across batches.
                let incoming = ids[previous..].to_vec();
                let mut end = previous;
                for (offset, id) in incoming.into_iter().enumerate().rev() {
                    let pos = ids[..end].partition_point(|old| !compare(old, &id).is_gt());
                    ids.copy_within(pos..end, pos + offset + 1);
                    ids[pos + offset] = id;
                    end = pos;
                }
            }
        }
        self.row = selected
            .and_then(|id| self.visible.iter().position(|&i| i == id))
            .unwrap_or(0);
    }
    pub fn append(&mut self, rows: Vec<Row>) {
        let start = self.rows.len();
        // Measure each incoming batch once, independently of the visible row order.
        for row in &rows {
            for (col, value) in self.cols.iter_mut().zip(row) {
                col.measure(value);
            }
        }
        self.rows.extend(rows.into_iter().map(Arc::new));
        if self.sort.is_none() && self.filter.is_empty() {
            self.visible.extend(start..self.rows.len())
        } else {
            let anchor = self
                .anchor
                .and_then(|(r, c)| self.visible.get(r).map(|&id| (id, c)));
            self.extend_visible(start, self.visible.get(self.row).copied(), || false);
            self.anchor = anchor
                .and_then(|(id, c)| self.visible.iter().position(|&i| i == id).map(|r| (r, c)));
        }
    }
    pub fn replace_preview_row(&mut self, id: usize, row: Arc<Row>) {
        self.rows[id] = row;
        // A preview page has at most 100 rows. The widest cell may have shrunk.
        for (i, col) in self.cols.iter_mut().enumerate() {
            col.natural = Column::header_width(&col.name);
            for row in &self.rows {
                col.measure(&row[i]);
            }
        }
        self.refresh();
    }

    pub fn fit(&mut self, c: usize) {
        let col = &mut self.cols[c];
        col.set_width(col.natural);
    }

    // Reserve room for the cursor even when the pinned columns exceed the viewport.
    pub fn layout(&mut self, width: u16) -> (Vec<(usize, u16)>, usize) {
        let order = self.order();
        let count = order.iter().take_while(|&&i| self.cols[i].pinned).count();
        let (pins, free) = order.split_at(count);
        let mut out = vec![];
        let mut remaining = width;
        let size = |c: usize| self.cols[c].compact() + 1;
        let reserve = size(self.col).min(width.saturating_sub(6).max(width / 2));
        for &c in pins {
            let w = if c == self.col {
                size(c).min(remaining)
            } else {
                size(c)
            };
            let keep = if out.iter().any(|&(i, _)| i == self.col) || c == self.col {
                0
            } else {
                reserve
            };
            if w <= remaining.saturating_sub(keep) && w >= 4 {
                out.push((c, w - 1));
                remaining -= w;
            }
        }
        let hidden = count - out.len();
        if free.iter().map(|&c| usize::from(size(c))).sum::<usize>() <= usize::from(remaining) {
            self.left = 0;
        }
        self.left = self.left.min(free.len().saturating_sub(1));
        if let Some(pos) = free.iter().position(|&i| i == self.col) {
            self.left = visible_left(self.left, pos, remaining, |i| size(free[i]));
        }
        for &c in &free[self.left..] {
            if remaining < 5 {
                break;
            }
            let w = size(c).min(remaining);
            out.push((c, w - 1));
            remaining -= w;
        }
        // Share spare cells only between clipped automatic columns. Stop once
        // everything fits, leaving unused space to the right of short results.
        while remaining > 0 {
            let before = remaining;
            for (i, width) in &mut out {
                let col = &self.cols[*i];
                if !col.manual && *width < col.natural {
                    *width += 1;
                    remaining -= 1;
                    if remaining == 0 {
                        break;
                    }
                }
            }
            if remaining == before {
                break;
            }
        }
        for &(i, width) in &out {
            if !self.cols[i].manual {
                self.cols[i].width = width;
            }
        }
        (out, hidden)
    }
}

// Walk back from the cursor. Stop at the old viewport edge or the first
// column that does not fit, even when the cursor itself needs clipping.
fn visible_left(
    left: usize,
    pos: usize,
    mut room: u16,
    mut size: impl FnMut(usize) -> u16,
) -> usize {
    if left >= pos {
        return pos;
    }
    for i in (left..=pos).rev() {
        let Some(rest) = room.checked_sub(size(i)) else {
            return (i + 1).min(pos);
        };
        room = rest;
    }
    left
}

#[test]
fn jumps_match_repeated_width_sums_and_visit_each_column_at_most_once() {
    for count in [250, 500, 1000] {
        let mut visits = 0;
        assert_eq!(
            visible_left(0, count - 1, 112, |_| {
                visits += 1;
                7
            }),
            count - 16
        );
        assert_eq!(visits, 17);
        visits = 0;
        assert_eq!(
            visible_left(0, count - 1, u16::MAX, |_| {
                visits += 1;
                7
            }),
            0
        );
        assert_eq!(visits, count);
    }
    let widths = [6, 12, 61, 8, 24, 9];
    for room in 0..=128 {
        for left in 0..widths.len() {
            for pos in 0..widths.len() {
                let mut expected = left.min(pos);
                while expected < pos && widths[expected..=pos].iter().sum::<u16>() > room {
                    expected += 1;
                }
                assert_eq!(visible_left(left, pos, room, |i| widths[i]), expected);
            }
        }
    }
}
