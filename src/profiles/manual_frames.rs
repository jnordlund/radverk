use crate::profiles::*;

#[test]
#[ignore = "scripts/manual/check.py runs these in an isolated process"]
fn manual_frames_setup() {
    crate::tests::manual_frames::isolated();

    use crate::tests::{key, manual_frames::snap, query_fixture, settle};

    use crate::grid::{Column, Grid, Value::*};
    let mut app = App::new();
    app.dialog = Some(Dialog::Profiles(Box::new(Panel::welcome(
        Default::default(),
    ))));
    snap(&mut app, "setup-welcome");
    key(&mut app, Enter);
    let Some(Dialog::Profiles(panel)) = &mut app.dialog else {
        panic!()
    };
    let f = panel.form.as_mut().unwrap();
    f.fields[NAME] = "lab".into();
    f.fields[HOST] = "sql.example.test".into();
    f.fields[USER] = "reader".into();
    f.environment = Environment::Dev;
    f.secret = Secret::new("synthetic".into());
    f.field = DATABASE;
    snap(&mut app, "setup-form");
    let Some(Dialog::Profiles(panel)) = &mut app.dialog else {
        panic!()
    };
    panel.job = Some(start(|| {
        Ok(Update::Databases(
            vec![
                "Archive".into(),
                "Billing".into(),
                "Sample".into(),
                "Warehouse".into(),
            ],
            None,
        ))
    }));
    settle(&mut app);
    key(&mut app, Char('s'));
    key(&mut app, Char('a'));
    snap(&mut app, "setup-databases");
    key(&mut app, Enter);
    let Some(Dialog::Profiles(panel)) = &mut app.dialog else {
        panic!()
    };
    let p = panel.form.as_ref().unwrap().profile().unwrap();
    let target = p.clone();
    panel.job = Some(start(move || Ok(Update::Connected(Box::new(p)))));
    settle(&mut app);
    snap(&mut app, "setup-verified");
    let mut app = query_fixture("DEV");
    app.sources[0].profile = target.clone();
    app.sources[0].job = Some(crate::workspace::start_schema(|_, _| {
        Ok(["Customers", "Orders", "Products"]
            .iter()
            .map(|name| radverk::db::Object {
                schema: "dbo".into(),
                name: name.to_string(),
                kind: radverk::db::Kind::Table,
                columns: vec![
                    ("Id".into(), "int".into()),
                    ("Name".into(), "nvarchar".into()),
                ],
            })
            .collect::<Vec<_>>()
            .into())
    }));
    settle(&mut app);
    app.table = app.sources[0].fixture_row("Customers");
    key(&mut app, Esc);
    key(&mut app, Char('2'));
    app.init_recovery();
    snap(&mut app, "setup-objects");
    crate::tests::click(&mut app, crate::app::Action::RestoreWorkspace);
    snap(&mut app, "setup-recovery");
    key(&mut app, Char('k'));
    settle(&mut app);
    key(&mut app, Esc);
    let sql = "SELECT TOP (100) *\nFROM [dbo].[Customers];";
    let mut tab = app.blank(0, "Customers", sql);
    tab.grid = Grid::new(
        vec![
            Column::new("Id", "int", 8),
            Column::new("Name", "nvarchar", 24),
        ],
        vec![
            vec![Number(1), Text("Northwind".into())],
            vec![Number(2), Text("Alpine".into())],
            vec![Number(3), Text("Contoso".into())],
        ],
    );
    let mut o = radverk::db::execution::Origin::new(&target, "Sample");
    o.sets.push("Sample".into());
    tab.query.origin = Some(Box::new(o));
    tab.query.outcome = Some(radverk::db::execution::Outcome::Complete);
    tab.query.document = Some(tab.editor.document_id);
    tab.query.revision = tab.editor.revision;
    tab.sqlcmd = false;
    tab.preview = true;
    tab.last_sql = sql.into();
    tab.status = crate::app::Status::TablePreview;
    tab.ms = 8;
    app.tabs[0] = tab;
    app.focus(crate::app::Pane::Results);
    snap(&mut app, "setup-preview");
    let mut profile = target;
    profile.kerberos = true;
    profile.user.clear();
    let mut panel = Panel::welcome(Profiles {
        profiles: vec![profile],
        ..Default::default()
    });
    panel.setup = false;
    panel.fail("Kerberos ticket missing or expired. Check klist and run kinit.");
    let mut app = App::new();
    app.dialog = Some(Dialog::Profiles(Box::new(panel)));
    snap(&mut app, "diagnostics-0");
    let Some(Dialog::Profiles(panel)) = &mut app.dialog else {
        panic!()
    };
    panel.diagnostics = radverk::diagnostics::Diagnostics::new(true);
    assert!(radverk::db::kerberos::local_status(&panel.diagnostics).is_err());
    snap(&mut app, "diagnostics-1");
}
