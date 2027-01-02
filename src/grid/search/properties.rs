//! However a view was reached, it has to equal one built in a single step.
use super::*;
use crate::grid::{Column, Value};
use proptest::{collection::vec, prelude::*, sample::select};

const COLUMNS: usize = 4;

type Cells = Vec<Option<Result<i64, &'static str>>>;

fn values(row: &Cells) -> Vec<Value> {
    row.iter()
        .map(|cell| match cell {
            None => Value::Null,
            Some(Ok(n)) => Value::Number(*n),
            Some(Err(text)) => Value::Text((*text).into()),
        })
        .collect()
}

#[derive(Clone, Debug)]
enum Op {
    Filter(&'static str),
    Sort(usize),
    ExtendSort(usize),
    Toggle(usize),
    Reset,
    Append(Vec<Cells>),
    Poll,
    Cancel,
}

// Few distinct values give ties, which expose an unstable order.
fn row() -> impl Strategy<Value = Cells> {
    let cell = || {
        prop_oneof![
            Just(None),
            (0..4i64).prop_map(|n| Some(Ok(n))),
            select(vec!["", "a", "B", "ab"]).prop_map(|s| Some(Err(s))),
        ]
    };
    vec(cell(), COLUMNS)
}

fn op() -> impl Strategy<Value = Op> {
    let filters = vec![
        "",
        "a",
        "b",
        "zz",
        "::x",
        ":1 = 1",
        ":2 contains a || :3 null",
        ":4 > 1",
    ];
    prop_oneof![
        3 => select(filters).prop_map(Op::Filter),
        2 => (0..COLUMNS).prop_map(Op::Sort),
        1 => (0..COLUMNS).prop_map(Op::ExtendSort),
        2 => (0..COLUMNS).prop_map(Op::Toggle),
        1 => Just(Op::Reset),
        2 => vec(row(), 1..8).prop_map(Op::Append),
        2 => Just(Op::Poll),
        1 => Just(Op::Cancel),
    ]
}

fn columns() -> Vec<Column> {
    (1..=COLUMNS)
        .map(|i| Column::new(&format!("C{i}"), "sql_variant", 8))
        .collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// #251 and 74519a2: sorting or changing columns must not lose a pending filter.
    /// c252ada: rows merged while streaming keep the order of a full sort.
    #[test]
    fn interleaved_filters_sorts_and_rows_end_in_the_requested_view(
        first in vec(row(), 1..24),
        ops in vec(op(), 1..12),
    ) {
        // Repeat the rows until the grid moves its searches to a worker.
        let mut rows: Vec<_> = first.iter().cycle().take(8192 / COLUMNS).cloned().collect();
        let mut grid = Grid::new(columns(), rows.iter().map(values).collect());
        let mut requested = LocalOrder::default();
        for op in ops {
            match op {
                Op::Filter(text) => {
                    requested.text = text.into();
                    grid.request_filter(requested.clone());
                }
                Op::Sort(col) => {
                    let desc = requested.keys.first() == Some(&(col, false));
                    requested.keys = vec![(col, desc)];
                    grid.sort_by(col);
                }
                Op::ExtendSort(col) => {
                    match requested.keys.iter_mut().find(|(c, _)| *c == col) {
                        Some((_, desc)) => *desc = !*desc,
                        None => requested.keys.push((col, false)),
                    }
                    grid.extend_sort(col);
                }
                Op::Toggle(col) => {
                    let _ = grid.toggle_column(col);
                }
                Op::Reset => grid.reset_columns(),
                Op::Append(more) => {
                    grid.append(more.iter().map(values).collect());
                    rows.extend(more);
                }
                Op::Poll => {
                    grid.poll_filter();
                }
                Op::Cancel => {
                    grid.cancel_filter();
                    requested = grid.local_order();
                }
            }
            prop_assert!(grid.requested_order() == requested);
        }
        while grid.pending_filter().is_some() {
            grid.poll_filter();
            std::thread::yield_now();
        }
        let mut expected = Grid::new(columns(), rows.iter().map(values).collect());
        for (col, shown) in expected.cols.iter_mut().zip(&grid.cols) {
            col.hidden = shown.hidden;
        }
        expected.apply_order(requested);
        prop_assert!(grid.local_order() == expected.local_order());
        prop_assert_eq!(&grid.visible, &expected.visible);
        prop_assert_eq!(grid.hidden_match, expected.hidden_match);
    }
}
