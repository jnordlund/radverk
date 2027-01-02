use super::*;
use crate::object_search::Command::*;
use crate::object_search::{Hit, Panel};
use radverk::db::{
    Kind::{Function, Procedure, Table, View},
    Object,
};

pub(super) fn fixture() -> App {
    let mut app = query_fixture("DEV");
    app.sources[0].login = |_| Err("Unexpected read".into());
    let object = |schema: &str, name: &str, kind, columns| Object {
        schema: schema.into(),
        name: name.into(),
        kind,
        columns,
    };
    app.sources[0].install(
        vec![
            object(
                "dbo",
                "AccountLog",
                Table,
                vec![("OwnerId".into(), "int".into())],
            ),
            object(
                "dbo",
                "Accounts",
                Table,
                (0..25)
                    .map(|i| (format!("Field{i}"), "int".into()))
                    .collect(),
            ),
            object(
                "dbo",
                "List",
                Procedure,
                vec![("@owner".into(), "int".into())],
            ),
            object(
                "report",
                "Accounts",
                View,
                vec![("Owner".into(), "int".into())],
            ),
            object("report", "OwnerName", Function, vec![]),
        ]
        .into(),
    );
    app.focus(Pane::Objects);
    app.table = 1;
    paint(&mut app, 80, 24);
    app
}

fn panel(app: &App) -> &Panel {
    let Some(Dialog::Objects(panel)) = &app.dialog else {
        panic!("Expected object search")
    };
    panel
}

#[test]
fn exact_matches_precede_partial_names_and_filters_combine() {
    let mut a = fixture();
    key(&mut a, Char('/'));
    a.input(Event::Paste("OwNeR".into()));
    let hits = &panel(&a).hits;
    assert_eq!(hits.len(), 4);
    assert_eq!(
        hits[0],
        Hit {
            object: 3,
            column: Some(0)
        }
    );
    assert_eq!(hits[1].object, 4);
    ctrl(&mut a, 'u');
    a.input(Event::Paste("accounts".into()));
    let text = paint(&mut a, 80, 24);
    for label in [
        "Find object",
        "Schema",
        "Type",
        "Column / parameter",
        "1 of 2",
        "dbo.Accounts",
        "Enter Reveal",
    ] {
        assert!(text.contains(label), "{label}");
    }
    key(&mut a, Down);
    assert!(paint(&mut a, 80, 24).contains("report.Accounts"));
    key(&mut a, Tab);
    a.input(Event::Paste("REPORT".into()));
    assert_eq!(panel(&a).hits.len(), 1);
    key(&mut a, Right);
    assert!(paint(&mut a, 80, 24).contains("No matches"));
    key(&mut a, Enter);
    assert_eq!(a.table, 1);
    click(&mut a, SearchType(1));
    assert_eq!(panel(&a).filter.kind, Some(View));
    assert_eq!(panel(&a).hits.len(), 1);
    key(&mut a, Enter);
    assert_eq!(
        a.sources[0].object(a.table).unwrap().label(),
        "report.Accounts"
    );
    assert_eq!(a.expanded, None);
}

#[test]
fn later_pages_mouse_and_cancel_preserve_tree_state() {
    let mut a = fixture();
    click(&mut a, FindObject);
    a.input(Event::Paste("field".into()));
    key(&mut a, PageDown);
    assert_eq!(panel(&a).selected, 10);
    key(&mut a, End);
    mouse(&mut a, Mouse::ScrollUp, 22, 10);
    assert_eq!(panel(&a).selected, 23);
    paint(&mut a, 80, 24);
    click(
        &mut a,
        PickObject(Hit {
            object: 1,
            column: Some(23),
        }),
    );
    assert_eq!(a.column_offset, 20);
    assert!(paint(&mut a, 80, 24).contains("› Field23"));
    let state = (a.table, a.expanded, a.column_offset, a.sources[0].schema);
    key(&mut a, Char('/'));
    a.input(Event::Paste("report.Accounts".into()));
    assert_eq!(panel(&a).hits.len(), 1);
    key(&mut a, Esc);
    assert_eq!(
        state,
        (a.table, a.expanded, a.column_offset, a.sources[0].schema)
    );
    assert!(paint(&mut a, 80, 24).contains("› Field23"));
}

#[test]
fn changed_catalog_or_database_cannot_reuse_a_hit() {
    let mut a = fixture();
    a.act(FindObject);
    key(&mut a, End);
    let mut objects = a.sources[0].catalog.objects.clone();
    objects[4].name = "Replacement".into();
    a.sources[0].install(objects.into());
    key(&mut a, Enter);
    assert!(a.notice.contains("changed"));
    assert_eq!(a.table, 1);
    a.act(FindObject);
    let mut other = query_fixture("DEV").sources.remove(0);
    other.profile.database = "Other".into();
    other.install(
        vec![Object {
            schema: "archive".into(),
            name: "Past".into(),
            kind: Table,
            columns: vec![],
        }]
        .into(),
    );
    a.sources.push(other);
    a.select_target(1);
    key(&mut a, Enter);
    assert_eq!(a.table, 0);
    a.act(FindObject);
    assert_eq!(panel(&a).database, "Other");
    assert_eq!(panel(&a).hits.len(), 1);
    key(&mut a, Enter);
    assert_eq!(a.sources[1].object(a.table).unwrap().name, "Past");
}

#[test]
fn opening_during_catalog_load_keeps_the_query() {
    let mut a = fixture();
    let catalog = (*a.sources[0].catalog).clone();
    a.sources[0].install(Default::default());
    a.sources[0].job = Some(crate::workspace::start_schema(move |_, _| Ok(catalog)));
    a.act(FindObject);
    a.input(Event::Paste("@owner".into()));
    assert!(paint(&mut a, 80, 24).contains("Loading catalog"));
    settle(&mut a);
    assert_eq!(panel(&a).hits.len(), 1);
    key(&mut a, Enter);
    assert!(paint(&mut a, 80, 24).contains("› @owner"));
}

#[test]
fn large_catalog_coalesces_edits_and_drops_cancelled_results() {
    let mut a = fixture();
    let objects = (0..2000)
        .map(|i| Object {
            schema: "dbo".into(),
            name: format!("Table{i}"),
            kind: Table,
            columns: (0..20)
                .map(|j| (format!("Key{i}_{j}"), "int".into()))
                .collect(),
        })
        .collect::<Vec<_>>();
    a.sources[0].install(objects.into());
    a.act(FindObject);
    a.input(Event::Paste("key".into()));
    assert!(a.busy());
    key(&mut a, Enter);
    key(&mut a, Esc);
    assert_eq!(a.table, 1);
    a.act(FindObject);
    a.input(Event::Paste("key1999_".into()));
    key(&mut a, Char('1'));
    key(&mut a, Char('9'));
    key(&mut a, Enter);
    settle(&mut a);
    assert!(a.dialog.is_none());
    assert_eq!(a.sources[0].object(a.table).unwrap().name, "Table1999");
    assert!(paint(&mut a, 80, 24).contains("› Key1999_19"));
}

fn database_picker(loading: bool) -> App {
    database_list(&["radverk_test", "radverk_alt"], loading)
}

fn database_list(names: &[&str], loading: bool) -> App {
    let mut a = fixture();
    let entries = names
        .iter()
        .map(|&name| radverk::db::Database {
            name: name.into(),
            accessible: true,
            change_key: None,
            owner: String::new(),
            status: "ONLINE".into(),
        })
        .collect();
    let (entries, job) = if loading {
        (
            vec![],
            Some(crate::workspace::start_schema(move |_, _| Ok(entries))),
        )
    } else {
        (entries, None)
    };
    a.databases = Some(crate::workspace::Databases {
        entries,
        status: "Loading databases…",
        job,
    });
    a.table = 0;
    key(&mut a, Char('/'));
    a
}

#[test]
fn database_picker_keeps_its_own_name_search() {
    let mut a = database_picker(false);
    assert!(paint(&mut a, 80, 24).contains("Find database"));
    a.input(Event::Paste("ALT".into()));
    key(&mut a, Enter);
    assert_eq!(a.table, 1);
    assert!(a.databases.is_some());
    assert!(a.dialog.is_none());
}

#[test]
fn database_search_waits_for_the_list_and_selects_without_opening() {
    let mut a = database_picker(true);
    a.input(Event::Paste("ALT".into()));
    key(&mut a, Enter);
    assert!(paint(&mut a, 80, 24).contains("Loading databases"));
    key(&mut a, Enter);
    assert!(matches!(a.dialog, Some(Dialog::FindDatabase(_))));
    assert_eq!(a.table, 0);
    settle(&mut a);
    assert!(a.databases.is_some());
    assert!(a.dialog.is_none());
    assert_eq!(a.table, 1);
}

#[test]
fn database_search_keeps_misses_editable_and_never_opens_the_first_row() {
    let mut a = database_picker(true);
    a.input(Event::Paste("missing".into()));
    key(&mut a, Enter);
    settle(&mut a);
    for _ in 0..2 {
        key(&mut a, Enter);
        let screen = paint(&mut a, 80, 24);
        assert!(screen.contains("No matching database") && screen.contains("missing"));
        assert!(a.databases.is_some());
    }
    ctrl(&mut a, 'u');
    key(&mut a, Enter);
    assert!(matches!(a.dialog, Some(Dialog::FindDatabase(_))));
    a.input(Event::Paste("alt".into()));
    assert!(!paint(&mut a, 80, 24).contains("No matching database"));
    click(&mut a, Confirm);
    assert!(a.dialog.is_none());
    assert_eq!(a.table, 1);
}

#[test]
fn editing_or_dismissing_cancels_the_pending_database_search() {
    for event in [
        Event::Paste("t".into()),
        Event::Key(KeyEvent::new(Backspace, Mods::empty())),
        Event::Key(KeyEvent::new(Esc, Mods::empty())),
    ] {
        let mut a = database_picker(true);
        a.input(Event::Paste("al".into()));
        key(&mut a, Enter);
        let dismissed = matches!(event, Event::Key(k) if k.code == Esc);
        a.input(event);
        settle(&mut a);
        assert_eq!(a.table, 0);
        assert_eq!(a.dialog.is_none(), dismissed);
    }
}

#[test]
fn database_search_reports_a_failed_load_without_selecting_anything() {
    let mut a = database_picker(false);
    let dbs = a.databases.as_mut().unwrap();
    dbs.entries.clear();
    dbs.job = Some(crate::workspace::start_schema(|_, _| {
        Err("Test denied".into())
    }));
    a.input(Event::Paste("alt".into()));
    key(&mut a, Enter);
    settle(&mut a);
    let screen = paint(&mut a, 80, 24);
    assert!(screen.contains("Test denied") && screen.contains("Find database"));
    assert!(!screen.contains("No matching database"));
    key(&mut a, Esc);
    assert!(a.dialog.is_none());
}

#[test]
#[ignore = "Rex replay with synthetic metadata and no connection"]
fn interactive() {
    crate::run_ui(fixture()).unwrap();
}

mod properties {
    use super::*;
    use proptest::{
        prelude::*,
        sample::{select, subsequence},
    };

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(32))]

        /// #280: a fast user gets the same database as one who waits for the list.
        #[test]
        fn submitting_a_database_search_early_selects_what_it_selects_later(
            names in subsequence(vec!["master", "lab", "lab_alt", "Report", "report_alt"], 1..=5)
                .prop_shuffle(),
            query in select(vec!["lab", "LAB_ALT", "alt", "report", "master", "zz"]),
        ) {
            let [early, late] = [true, false].map(|loading| {
                let mut a = database_list(&names, loading);
                a.input(Event::Paste(query.into()));
                key(&mut a, Enter);
                settle(&mut a);
                let missed = paint(&mut a, 80, 24).contains("No matching database");
                (a.table, a.dialog.is_some(), missed)
            });
            prop_assert_eq!(early, late);
            let found = names.iter().any(|n| n.to_lowercase().contains(&query.to_lowercase()));
            prop_assert_eq!(early.2, !found);
            if found {
                prop_assert!(names[early.0].to_lowercase().contains(&query.to_lowercase()));
            }
        }
    }
}
