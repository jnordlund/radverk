use radverk::{
    export::{Destination, View},
    grid::{Column, Grid, Value, Value::*},
};

fn column(values: Vec<Value>) -> Grid {
    Grid::new(
        vec![Column::new("v", "", 12)],
        values.into_iter().map(|v| vec![v]).collect(),
    )
}

#[test]
fn free_text_search_matches_display_labels_with_unicode_and_special_values() {
    let mut g = column(vec![
        Null,
        Text(String::new()),
        Text("NULL".into()),
        Text("NuLL".into()),
        Text("A\u{30a}東京🌍".into()),
        Text("ΟΣ".into()),
        Text("İSTANBUL".into()),
        Text(":City".into()),
        Number(i64::MIN),
        Bit(true),
        Bit(false),
        Decimal {
            units: -125,
            scale: 2,
        },
        Float(1.25),
    ]);
    for needle in [
        "NULL", "\"null\"", "\"\"", "a\u{30a}", "東京", "🌍", "ος", "i\u{307}", ":city", "-922",
        "TRUE", "false", "1.25", "absent",
    ] {
        let expected: Vec<_> = g
            .rows
            .iter()
            .enumerate()
            .filter(|(_, r)| r[0].label().to_lowercase().contains(&needle.to_lowercase()))
            .map(|(i, _)| i)
            .collect();
        g.filter = if needle.starts_with(':') {
            format!(":{needle}")
        } else {
            needle.into()
        };
        g.refresh();
        assert_eq!(g.visible, expected, "{needle}");
    }
}

#[test]
fn variant_sort_uses_numeric_values_and_exports_the_sorted_rows() {
    let mut grid = column(vec![
        Number(9),
        Decimal {
            units: -10,
            scale: 1,
        },
        Number(1),
        Decimal {
            units: -55000,
            scale: 4,
        },
        Real(1.7),
        Float(-0.1),
        Bit(false),
        Number(9007199254740993),
        Float(9007199254740992.0),
    ]);
    grid.sort_by(0);
    assert_eq!(grid.visible, [3, 1, 5, 6, 2, 4, 0, 8, 7]);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sorted.json");
    Destination::check(path.clone())
        .unwrap()
        .save(View::all(&grid))
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(json[0]["v"], "-5.5000");
    assert_eq!(json[8]["v"], 9007199254740993_i64);
    grid.sort_by(0);
    assert_eq!(grid.visible, [7, 8, 0, 4, 2, 6, 5, 1, 3]);
    let path = dir.path().join("sorted.csv");
    Destination::check(path.clone())
        .unwrap()
        .save(View::all(&grid))
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(path).unwrap(),
        "\"v\"\r\n9007199254740993\r\n\"9007199254740992\"\r\n9\r\n\"1.7\"\r\n1\r\n\"false\"\r\n\"-0.1\"\r\n\"-1.0\"\r\n\"-5.5000\"\r\n"
    );
}

#[test]
fn exact_decimals_keep_scale_and_selection_through_sort_and_streaming() {
    let max = 10_i128.pow(38) - 1;
    let decimal = |units, scale| Decimal { units, scale };
    let mut grid = column(vec![
        decimal(max, 4),
        decimal(max - 1, 4),
        decimal(-1, 38),
        decimal(10, 1),
        decimal(100, 2),
        Null,
    ]);
    grid.select(4, 0, false);
    grid.sort_by(0);
    assert_eq!(grid.visible, [5, 2, 3, 4, 1, 0]);
    assert_eq!(grid.copy().unwrap(), "1.00");
    grid.append(vec![vec![decimal(-max, 0)], vec![decimal(0, 2)]]);
    assert_eq!(grid.visible, [5, 6, 2, 7, 3, 4, 1, 0]);
    grid.sort_by(0);
    assert_eq!(grid.visible, [0, 1, 3, 4, 7, 2, 6, 5]);
    assert_eq!(grid.copy().unwrap(), "1.00");
    assert_eq!(grid.rows[2][0].raw(), format!("-0.{}1", "0".repeat(37)));
    grid.filter = "9999".into();
    grid.refresh();
    assert_eq!(grid.visible, [0, 1, 6]);
    assert_eq!(grid.row, 0);
    assert_eq!(grid.copy().unwrap(), format!("{}.9999", "9".repeat(34)));
}

#[test]
fn arranged_columns_keep_source_identity_and_follow_filtered_rows() {
    let cols = || {
        ["key", "dup", "dup", "last"]
            .map(|s| Column::new(s, "int", 9))
            .into()
    };
    let mut grid = Grid::new(
        cols(),
        vec![
            vec![Number(2), Number(20), Number(200), Number(222)],
            vec![Number(1), Number(10), Number(100), Number(111)],
        ],
    );
    grid.toggle_pin(3);
    assert!(grid.move_column(3, true).is_err());
    grid.move_column(2, false).unwrap();
    grid.sort_by(0);
    grid.select(0, 0, false);
    grid.toggle_column(0).unwrap();
    assert_eq!(grid.col, 2);
    assert_eq!(grid.copy().unwrap(), "100");
    grid.filter = "10".into();
    grid.refresh();
    grid.toggle_column(1).unwrap();
    assert_eq!(grid.order(), [3, 2]);
    grid.select(0, 3, true);
    assert_eq!(grid.copy().unwrap(), "111\t100");
    let view = View::all(&grid);
    let mut next = Grid::new(cols(), vec![]);
    next.inherit_columns(&grid);
    assert_eq!(next.order(), [3, 2]);
    assert_eq!(next.col, 3);
    grid.toggle_column(2).unwrap();
    assert!(grid.toggle_column(3).is_err());
    assert!(grid.anchor.is_none());
    grid.reset_columns();
    assert_eq!(grid.order(), [3, 0, 1, 2]);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("visible.json");
    Destination::check(path.clone())
        .unwrap()
        .save(view)
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(json, serde_json::json!([{"last":111,"dup":100}]));
}

#[test]
fn selection_sum_handles_overflow_scale_null_text_and_floating_point() {
    let max = 10_i128.pow(38) - 1;
    let mut grid = column(vec![
        Decimal {
            units: max,
            scale: 2,
        },
        Decimal {
            units: max,
            scale: 2,
        },
        Number(-1),
        Null,
        Text("42".into()),
        Real(1.5),
        Float(-0.1),
    ]);
    grid.select(4, 0, true);
    let summary = View::selection(&grid).unwrap().sum().unwrap();
    assert!(
        summary.contains(&format!("Sum   1{}8.98", "9".repeat(35))),
        "{summary}"
    );
    assert!(summary.contains("5 cells selected · 3 numeric"));
    assert!(summary.contains("1 NULL · 1 non-numeric"));
    grid.select(3, 0, false);
    grid.select(4, 0, true);
    assert!(
        View::selection(&grid)
            .unwrap()
            .sum()
            .unwrap()
            .contains("No numeric values")
    );
    grid.select(6, 0, true);
    assert!(
        View::selection(&grid)
            .unwrap()
            .sum()
            .unwrap()
            .contains("≈ 1.4")
    );
}

#[test]
fn floats_sort_numerically_and_numeric_looking_text_stays_text() {
    for values in [
        vec![Float(10.0), Float(-2.5), Float(2.0), Float(-10.0)],
        vec![Real(10.0), Real(-2.5), Real(2.0), Real(-10.0)],
    ] {
        let mut grid = column(values);
        grid.sort_by(0);
        assert_eq!(grid.visible, [3, 1, 2, 0]);
    }
    let mut text = column(vec![Text("10".into()), Text("2".into())]);
    text.sort_by(0);
    assert_eq!(text.visible, [0, 1]);
}

#[test]
fn instants_sort_by_time_but_keep_their_offsets_in_exports() {
    let stamps = [
        "2026-01-02T00:00:00+00:00",
        "2026-01-02T01:00:00+02:00",
        "2026-01-01T23:00:00+00:00",
    ];
    let mut grid = column(stamps.map(|s| Instant(s.parse().unwrap())).into());
    grid.sort_by(0);
    assert_eq!(grid.visible, [1, 2, 0]);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("times.json");
    Destination::check(path.clone())
        .unwrap()
        .save(View::all(&grid))
        .unwrap();
    let data: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(data[0]["v"], stamps[1]);
    assert_eq!(data[1]["v"], stamps[2]);
}

#[test]
fn detail_formats_json_without_changing_tokens_or_cell_text() {
    let raw = " \t\r\n[ { \"z\":123456789012345678901234567890.0001,\"a\":[],\"z\":\"x \\\"{ , }\\\" \\\\\" },null,{}] ";
    let value = Text(raw.into());
    assert_eq!(
        value.detail(),
        r#"[
  {
    "z": 123456789012345678901234567890.0001,
    "a": [],
    "z": "x \"{ , }\" \\"
  },
  null,
  {}
]"#
    );
    assert_eq!(value.raw(), raw);
    assert_eq!(column(vec![value]).copy().unwrap(), raw);
    assert_eq!(
        Text(" \n {\"a\": [1e-5]}".into()).detail(),
        "{\n  \"a\": [\n    1e-5\n  ]\n}"
    );
    for invalid in ["  [1,]", "{bad}", "[] extra", " [unclosed", "Malmö"] {
        assert_eq!(Text(invalid.into()).detail(), invalid);
    }
    let deep = format!("{}0{}", "[".repeat(500), "]".repeat(500));
    assert_eq!(Text(deep.clone()).detail(), deep);
}

#[test]
fn automatic_widths_share_only_needed_space_across_streaming_and_resize() {
    let mut grid = Grid::new(
        ["A", "B", "N"].map(|s| Column::new(s, "", 16)).into(),
        vec![vec![Text("x".into()), Null, Number(-1)]],
    );
    assert_eq!(grid.layout(90).0, [(0, 5), (1, 6), (2, 5)]);
    grid.append(vec![vec![
        Text("山".repeat(17)),
        Text("b".repeat(40)),
        Number(7),
    ]]);
    assert_eq!(grid.layout(48).0, [(0, 20), (1, 20), (2, 5)]);
    assert_eq!(grid.layout(110).0, [(0, 36), (1, 42), (2, 5)]);
    grid.cols[0].set_width(13);
    grid.toggle_pin(0);
    grid.filter = "x".into();
    grid.sort_by(1);
    grid.append(vec![vec![Text("x".repeat(500)), Null, Number(i64::MIN)]]);
    assert_eq!(grid.layout(110).0, [(0, 13), (1, 42), (2, 22)]);
    grid.reset_columns();
    assert_eq!(grid.layout(160).0, [(0, 60), (1, 42), (2, 22)]);
    assert!(grid.cols[0].pinned);
}

#[test]
fn hybrid_grid_keeps_the_cursor_and_manual_width_across_preview_pages() {
    let columns = || vec![Column::new("Name", "", 16), Column::new("Id", "", 16)];
    let mut grid = Grid::new(columns(), vec![vec![Text("a".repeat(80)), Number(1)]]);
    grid.cols[0].set_width(44);
    grid.toggle_pin(0);
    grid.select(0, 1, false);
    assert_eq!(grid.layout(34), (vec![(1, 6)], 1));
    let mut next = Grid::new(columns(), vec![vec![Text("short".into()), Number(123456)]]);
    next.inherit_columns(&grid);
    assert_eq!(next.layout(80).0, [(0, 44), (1, 8)]);
    next.replace_preview_row(0, vec![Text("short".into()), Number(2)].into());
    assert_eq!(next.layout(80).0, [(0, 44), (1, 6)]);
}

#[test]
fn streaming_sort_matches_a_fresh_stable_sort_after_every_delivery() {
    for chunk in [128, 640, 1024, 2048] {
        for descending in [false, true] {
            let mut grid = Grid::new(
                vec![
                    Column::new("group", "", 8),
                    Column::new("key", "", 8),
                    Column::new("keep", "", 8),
                ],
                vec![],
            );
            grid.filter = ":3 = 1".into();
            grid.sort = Some((0, descending));
            grid.secondary.push((1, !descending));
            for start in (0..8195).step_by(chunk) {
                let selected = grid.visible.get(grid.row).copied();
                let anchor = grid.anchor.map(|(r, c)| (grid.visible[r], c));
                let rows = (start..(start + chunk).min(8195))
                    .map(|i| {
                        vec![
                            if i % 7 == 0 {
                                Null
                            } else {
                                Number((i % 5) as i64)
                            },
                            Number((i % 11) as i64),
                            Number(i64::from(i % 3 != 0)),
                        ]
                    })
                    .collect();
                grid.append(rows);
                let mut expected: Vec<_> = (0..grid.rows.len()).filter(|i| i % 3 != 0).collect();
                expected.sort_by(|&a, &b| {
                    let cmp = grid.rows[a][0]
                        .compare(&grid.rows[b][0])
                        .then_with(|| grid.rows[b][1].compare(&grid.rows[a][1]));
                    if descending { cmp.reverse() } else { cmp }
                });
                assert_eq!(grid.visible, expected);
                if let Some(id) = selected {
                    assert_eq!(grid.visible[grid.row], id);
                    assert_eq!(grid.anchor.map(|(r, c)| (grid.visible[r], c)), anchor);
                } else {
                    grid.select(11, 0, false);
                    grid.select(21, 1, true);
                }
            }
        }
    }
}

#[test]
fn streaming_sort_handles_empty_ordered_and_interleaved_deliveries() {
    let mut grid = column(vec![Number(2), Number(1)]);
    grid.sort_by(0);
    grid.append(vec![]);
    grid.append(vec![vec![Number(2)], vec![Number(3)]]);
    assert_eq!(grid.visible, [1, 0, 2, 3]);
    grid.append(vec![vec![Number(2)], vec![Null], vec![Number(1)]]);
    assert_eq!(grid.visible, [5, 1, 6, 0, 2, 4, 3]);
}
