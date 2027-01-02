//! Every value has to survive the trip through the format it is exported to.
use super::*;
use crate::{db::value, grid::Column};
use proptest::{collection::vec, prelude::*, sample::select};
use std::collections::BTreeMap;

fn binary(bytes: Vec<u8>) -> Value {
    let row = mssql_rs::Row::from_tds(&[], vec![mssql_rs::ColumnValues::Bytes(bytes)]);
    value(&row, 0, usize::MAX).unwrap()
}

fn view(names: &[String], row: Row) -> View {
    let cols = names.iter().map(|name| Column::new(name, "sql_variant", 8));
    View::current_row(&Grid::new(cols.collect(), vec![row])).unwrap()
}

// Suffixes that a generated key could also produce make collisions likely.
fn alias() -> impl Strategy<Value = String> {
    prop_oneof![
        4 => select(vec![
            "", "column", "column_1", "column_2", "column_3", "column_2_2", "column_2_3", "Column",
        ])
        .prop_map(String::from),
        1 => any::<String>(),
    ]
}

#[derive(Clone, Debug, PartialEq)]
enum Literal {
    Null,
    Number(i64),
    Text(String),
    Bytes(Vec<u8>),
}

impl Literal {
    fn value(&self) -> Value {
        match self {
            Self::Null => Value::Null,
            Self::Number(n) => Value::Number(*n),
            Self::Text(s) => Value::Text(s.clone()),
            Self::Bytes(b) => binary(b.clone()),
        }
    }

    /// Read one literal the way SQL Server does and return the rest.
    fn read(sql: &str) -> (Self, &str) {
        if let Some(rest) = sql.strip_prefix("NULL") {
            return (Self::Null, rest);
        }
        if let Some(rest) = sql.strip_prefix("N'") {
            let (text, rest) = delimited(rest, '\'');
            return (Self::Text(text), rest);
        }
        if let Some(rest) = sql.strip_prefix("0x") {
            let end = rest.find(|c: char| !c.is_ascii_hexdigit()).unwrap();
            let bytes = (0..end)
                .step_by(2)
                .map(|i| u8::from_str_radix(&rest[i..i + 2], 16).unwrap());
            return (Self::Bytes(bytes.collect()), &rest[end..]);
        }
        let end = sql.find([',', ')']).unwrap();
        (Self::Number(sql[..end].parse().unwrap()), &sql[end..])
    }
}

/// Undo the doubling of `end` up to the first one that stands alone.
fn delimited(sql: &str, end: char) -> (String, &str) {
    let mut text = String::new();
    let mut chars = sql.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if c == end && chars.next_if(|&(_, next)| next == end).is_none() {
            return (text, &sql[i + c.len_utf8()..]);
        }
        text.push(c);
    }
    panic!("Unclosed {end} in {sql}");
}

fn literal() -> impl Strategy<Value = Literal> {
    let tricky = vec(
        select(vec![
            "'", "''", "0x", "00FF", "NULL", ",", ")", "å", "🦀", "\r\n",
        ]),
        0..6,
    );
    prop_oneof![
        Just(Literal::Null),
        any::<i64>().prop_map(Literal::Number),
        any::<String>().prop_map(Literal::Text),
        tricky.prop_map(|parts| Literal::Text(parts.concat())),
        vec(any::<u8>(), 0..12).prop_map(Literal::Bytes),
    ]
}

proptest! {
    /// #246
    #[test]
    fn json_keeps_every_column_under_its_own_key(names in vec(alias(), 1..12)) {
        let row = (0..names.len() as i64).map(Value::Number).collect();
        let json = view(&names, row).row_text(RowFormat::Json).unwrap();
        // Like most readers, this map silently keeps only the last duplicate.
        let rows: Vec<BTreeMap<String, usize>> = serde_json::from_str(&json).unwrap();
        let mut values: Vec<_> = rows[0].values().copied().collect();
        values.sort_unstable();
        prop_assert_eq!(values, (0..names.len()).collect::<Vec<_>>(), "{}", json);
        for (i, name) in names.iter().enumerate() {
            if !name.is_empty() && !names[..i].contains(name) {
                prop_assert_eq!(rows[0][name], i, "An explicit alias moved in {}", json);
            }
        }
    }

    /// #259
    #[test]
    fn insert_template_reads_back_as_the_same_names_and_values(
        cells in vec((any::<String>(), literal()), 1..8),
    ) {
        let names: Vec<_> = cells.iter().map(|(name, _)| name.clone()).collect();
        let row = cells.iter().map(|(_, v)| v.value()).collect();
        let sql = view(&names, row).row_text(RowFormat::Insert).unwrap();
        let mut rest = sql.strip_prefix("INSERT INTO [target_table] (").unwrap();
        for (i, expected) in names.iter().enumerate() {
            let (name, tail) = delimited(rest.strip_prefix('[').unwrap(), ']');
            prop_assert_eq!(&name, expected);
            rest = tail.strip_prefix(if i + 1 < names.len() { ", " } else { ") VALUES (" }).unwrap();
        }
        for (i, (_, expected)) in cells.iter().enumerate() {
            let (value, tail) = Literal::read(rest);
            prop_assert_eq!(&value, expected);
            rest = tail.strip_prefix(if i + 1 < cells.len() { ", " } else { ");" }).unwrap();
        }
        prop_assert_eq!(rest, "");
    }
}
