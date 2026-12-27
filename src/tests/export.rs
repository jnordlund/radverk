use super::*;

#[test]
fn export_warning_tracks_the_exported_result_even_after_switching() {
    use radverk::{
        db::execution::{Event as Sql, Outcome, Report, Session},
        export::Destination,
        grid::{Column, Value},
    };
    let mut app = query_fixture("DEV");
    app.active().query.session = Some(Session::with_login(app.sources[0].profile.clone(), |_| {
        panic!("Export must not connect")
    }));
    for n in [7, 8] {
        app.active()
            .apply_event(Sql::Columns(vec![Column::new("n", "int", 8)]));
        app.active()
            .apply_event(Sql::Rows(vec![vec![Value::Number(n)]]));
        if n == 7 {
            app.active().apply_event(Sql::Partial);
        }
    }
    app.active().apply_event(Sql::Finished(Report {
        diagnostics: vec![],
        origin: None,
        login_failed: false,
        errors: vec![],
        outcome: Outcome::Complete,
        database: "radverk_test".into(),
        transaction: false,
        partial: true,
        messages: String::new(),
    }));
    let dir = tempfile::tempdir().unwrap();
    let save = |app: &mut App, name: &str| {
        app.save_export(Destination::check(dir.path().join(name)).unwrap());
    };
    assert!(app.export_scope().contains("Result 1 of 2 · Partial"));
    assert!(app.export_scope().contains("Only loaded rows"));
    save(&mut app, "first.json");
    app.act(ChangeResult(1));
    settle(&mut app);
    assert_eq!(app.notice, "Exported 1 row · Partial");
    assert!(
        app.export_scope()
            .contains("Result 2 of 2 · Other results partial or omitted")
    );
    assert!(paint(&mut app, 80, 24).contains("Other results partial"));
    save(&mut app, "second.json");
    app.act(ChangeResult(-1));
    settle(&mut app);
    assert_eq!(app.notice, "Exported 1 row");
    for (name, n) in [("first.json", 7), ("second.json", 8)] {
        let bytes = std::fs::read(dir.path().join(name)).unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&bytes).unwrap(),
            serde_json::json!([{"n": n}])
        );
    }
    assert!(app.history.is_empty());
}

#[test]
fn export_matches_the_filtered_sorted_view_and_freezes_it() {
    use radverk::{
        export::{Destination, View},
        grid::{Column, Grid, Value::*},
    };
    let mut app = App::new();
    let mut grid = Grid::new(
        vec![
            Column::new("Id", "int", 8),
            Column::new("City", "nvarchar", 12),
        ],
        vec![
            vec![Number(3), Text("Malmö".into())],
            vec![Number(2), Text("Uppsala".into())],
            vec![Number(1), Text("Malmö".into())],
        ],
    );
    grid.cols[1].pinned = true;
    grid.filter = "malmö".into();
    grid.sort_by(0);
    grid.partial = true;
    grid.select(0, 1, false);
    grid.select(1, 0, true);
    assert_eq!(grid.copy().unwrap(), "Malmö\t1\nMalmö\t3");
    app.active().grid = grid;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("my city.csv");
    paint(&mut app, 80, 24);
    click(&mut app, Export);
    let screen = paint(&mut app, 80, 24);
    assert!(
        screen.contains("2 of 3 rows")
            && screen.contains("Partial")
            && screen.contains("filtered rows")
    );
    app.input(Event::Paste(path.to_string_lossy().into()));
    paint(&mut app, 80, 24);
    click(&mut app, Confirm);
    settle(&mut app);
    assert_eq!(
        std::fs::read_to_string(path).unwrap(),
        "\"City\",\"Id\"\r\n\"Malmö\",1\r\n\"Malmö\",3\r\n"
    );
    let empty = dir.path().join("empty.json");
    app.active().grid.filter = "no such city".into();
    app.active().grid.refresh();
    let snapshot = View::all(&app.tab().grid);
    app.act(Clear);
    Destination::check(empty.clone())
        .unwrap()
        .save(snapshot)
        .unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&std::fs::read(empty).unwrap()).unwrap(),
        serde_json::json!([])
    );
}

#[test]
fn export_cause_is_visible_at_minimum_width() {
    use radverk::storage::Error;
    use std::io::ErrorKind;
    let mut app = App::new();
    for (kind, reason) in [
        (ErrorKind::PermissionDenied, "Permission denied"),
        (ErrorKind::NotFound, "File or directory not found"),
        (ErrorKind::AlreadyExists, "File already exists"),
        (ErrorKind::StorageFull, "Disk full"),
    ] {
        app.exporting = Some(crate::workspace::start(move || {
            Err(Error::Io {
                operation: "Cannot create temporary export file.",
                kind,
            })
        }));
        settle(&mut app);
        assert!(paint(&mut app, 80, 24).contains(reason));
    }
}

#[test]
fn overwrite_needs_explicit_consent_and_unchanged_destination() {
    use std::fs;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("my.json");
    fs::write(&path, "original").unwrap();
    let mut app = App::new();
    let export = |app: &mut App| {
        key(app, Char('x'));
        app.input(Event::Paste(path.to_string_lossy().into()));
        key(app, Enter);
        settle(app);
        assert!(paint(app, 80, 24).contains("Replace existing file?"));
    };
    export(&mut app);
    ctrl(&mut app, 'y');
    assert!(matches!(app.dialog, Some(Dialog::Overwrite(_))));
    key(&mut app, Enter);
    assert_eq!(fs::read_to_string(&path).unwrap(), "original");
    export(&mut app);
    fs::write(&path, "changed elsewhere").unwrap();
    key(&mut app, Char('y'));
    settle(&mut app);
    assert!(app.notice.contains("changed"));
    assert_eq!(fs::read_to_string(&path).unwrap(), "changed elsewhere");
    export(&mut app);
    click(&mut app, Confirm);
    settle(&mut app);
    let data: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(data.as_array().unwrap().len(), app.tab().grid.visible.len());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn export_selection_labels_each_dimension_and_visible_row_range() {
    for (row, col, dimensions, position) in [
        (1, 0, "1 row × 1 column", "Visible row 2"),
        (1, 1, "1 row × 2 columns", "Visible row 2"),
        (2, 0, "2 rows × 1 column", "Visible rows 2–3"),
        (2, 1, "2 rows × 2 columns", "Visible rows 2–3"),
    ] {
        let mut app = App::new();
        let grid = &mut app.active().grid;
        grid.select(1, 0, false);
        grid.select(row, col, true);
        app.act(Export);
        key(&mut app, F(2));
        let page = paint(&mut app, 120, 34);
        assert!(page.contains(&format!("Selection only · {dimensions} ·")));
        assert!(page.contains(&format!("{position} in current order")));
    }
}

#[test]
fn export_all_counts_total_rows_and_visible_columns_independently() {
    use radverk::grid::Value::Number;
    let mut app = App::new();
    app.active().grid = super::compare::grid(&["Id"], vec![vec![Number(1)]]);
    assert!(app.export_scope().contains("1 of 1 row · 1 column ·"));
    let mut grid = super::compare::grid(
        &["Id", "Other"],
        vec![vec![Number(1), Number(2)], vec![Number(3), Number(4)]],
    );
    grid.filter = "1".into();
    grid.toggle_column(1).unwrap();
    app.active().grid = grid;
    assert!(
        app.export_scope()
            .contains("1 of 2 rows · 1 column · 1 hidden excluded")
    );
}

#[test]
fn export_selection_keeps_partial_warning_and_spreadsheet_protection() {
    use radverk::grid::Value::*;
    let mut app = App::new();
    let mut g = super::compare::grid(
        &["ID", "Note"],
        vec![
            vec![Number(1), Text("other".into())],
            vec![Number(2), Text("=SUM(1)".into())],
            vec![Number(3), Text("=SUM(2)".into())],
        ],
    );
    g.partial = true;
    g.filter = "sum".into();
    g.sort_by(0);
    g.select(0, 1, false);
    app.active().grid = g;
    app.focus(Pane::Results);
    app.act(Export);
    key(&mut app, F(2));
    let page = paint(&mut app, 120, 34);
    assert!(
        page.contains("Selection only") && page.contains("Partial"),
        "{page}"
    );
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("one.csv");
    app.input(Event::Paste(path.display().to_string()));
    key(&mut app, Enter);
    settle(&mut app);
    assert_eq!(
        std::fs::read_to_string(path).unwrap(),
        "\"Note\"\r\n\"'=SUM(1)\"\r\n"
    );
}

#[test]
fn format_choices_keep_values_inert_and_cancellation_preserves_the_original() {
    use radverk::{
        export::{Destination, Progress, View},
        grid::Value::Text,
    };
    let mut app = App::new();
    app.active().grid = super::compare::grid(
        &["One", "Two"],
        vec![vec![Text("+1".into()), Text("x;y".into())]],
    );
    app.act(Export);
    let s = paint(&mut app, 80, 24);
    assert!(s.contains("Estimated data") && s.contains("F8 Save"), "{s}");
    click(&mut app, ExportOption(3));
    key(&mut app, F(4));
    key(&mut app, F(5));
    key(&mut app, F(6));
    let choices = app.formats.options;
    app.formats.presets.data[1] = Some(choices);
    key(&mut app, F(7));
    key(&mut app, F(3));
    key(&mut app, F(9));
    assert!(app.formats.options == choices);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("file.csv");
    app.input(Event::Paste(path.display().to_string()));
    key(&mut app, Enter);
    settle(&mut app);
    let csv = "\u{feff}\"'+1\";\"x;y\"\r\n";
    assert_eq!(std::fs::read_to_string(&path).unwrap(), csv);
    let save = |p, progress| {
        Destination::check(p)
            .unwrap()
            .save_with(View::all(&app.tab().grid), choices, progress)
    };
    let cancel = Progress::default();
    cancel.cancel();
    assert!(save(path.clone(), cancel).is_err());
    assert_eq!(std::fs::read_to_string(path).unwrap(), csv);
    let json = dir.path().join("file.json");
    save(json.clone(), Progress::default()).unwrap();
    assert_eq!(
        std::fs::read_to_string(json).unwrap(),
        r#"[{"One":"+1","Two":"x;y"}]"#
    );
}

#[test]
fn rapid_profile_saves_merge_slots_and_reject_stale_writes() {
    with_temporary_config(|_| {
        let mut app = App::new();
        let mut stale = App::new();
        let first = app.formats.options;
        app.format_option(8);
        app.format_option(7);
        app.format_option(3);
        let second = app.formats.options;
        app.format_option(8);
        settle(&mut app);
        stale.format_option(8);
        stale.format_option(7);
        stale.format_option(8);
        settle(&mut stale);
        assert!(stale.formats.presets.status.contains("changed on disk"));
        let mut reopened = App::new();
        reopened.formats.presets.load();
        assert!(reopened.formats.presets.data == [Some(first), Some(second), None]);
    });
}

#[test]
fn cancel_export_from_footer_or_keyboard_preserves_existing_file() {
    use radverk::export::{Destination, View};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("original.csv");
    std::fs::write(&path, "original").unwrap();
    for (width, height) in [(80, 24), (132, 40)] {
        for by_mouse in [true, false] {
            let mut app = App::new();
            app.focus(Pane::Results);
            let dest = Destination::check(path.clone()).unwrap();
            let view = View::all(&app.tab().grid);
            let progress = app.formats.progress.clone();
            // Hold the worker until input has arrived, even on a fast filesystem.
            let (send, wait) = std::sync::mpsc::channel();
            app.formats.running = true;
            app.exporting = Some(crate::workspace::start(move || {
                wait.recv().unwrap();
                dest.save_with(view, Default::default(), progress)?;
                Ok("Unexpected success".into())
            }));
            app.poll_transfer();
            if by_mouse {
                click_choice(&mut app, width, height, "Esc Cancel", 'C');
            } else {
                key(&mut app, Esc);
            }
            send.send(()).unwrap();
            settle(&mut app);
            assert_eq!(app.notice, "Export cancelled.");
            assert_eq!(std::fs::read_to_string(&path).unwrap(), "original");
            paint(&mut app, width, height);
            assert!(!app.formats.running);
        }
    }
}
