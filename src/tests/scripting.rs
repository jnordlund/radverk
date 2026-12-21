use super::*;

#[test]
fn script_menu_routes_to_a_new_target_bound_tab_with_prod_review() {
    use radverk::db::{Kind, Object, script::Script};
    let mut app = query_fixture("PROD");
    app.sources[0].login = |_| Err("Synthetic login error".into());
    app.sources[0].install(
        vec![Object {
            schema: "dbo".into(),
            name: "Report".into(),
            kind: Kind::Procedure,
            columns: vec![],
        }]
        .into(),
    );
    app.active().editor.insert("SELECT 42");
    app.active().query.database = Some("elsewhere".into());
    key(&mut app, Esc);
    key(&mut app, Char('2'));
    key(&mut app, Char('s'));
    assert!(app.dialog.is_none());
    key(&mut app, Down);
    assert!(paint(&mut app, 80, 24).contains("s Script as"));
    click(&mut app, Scripts);
    let menu = paint(&mut app, 80, 24);
    assert!(menu.contains("dbo.Report") && menu.contains("a  ALTER") && menu.contains("e  EXEC"));
    click(&mut app, Generate(Script::Exec));
    settle(&mut app);
    assert!(paint(&mut app, 80, 24).contains("Synthetic login error"));
    key(&mut app, Esc);
    assert_eq!(app.tabs.len(), 1);
    key(&mut app, Char('s'));
    key(&mut app, Char('d'));
    let sql = "DROP PROCEDURE [dbo].[Report];";
    let Some(Dialog::Scripts(menu)) = &mut app.dialog else {
        panic!()
    };
    assert_eq!(menu.action, Some(Script::Drop));
    menu.job = Some(crate::workspace::start(|| {
        Ok(radverk::db::script::Generated::Sql(sql.into()))
    }));
    settle(&mut app);
    assert_eq!(app.tabs.len(), 2);
    assert_eq!(app.tabs[0].editor.text(), "SELECT 42");
    assert!(app.tabs[0].editor.dirty());
    assert_eq!(app.tab().editor.text(), sql);
    assert!(app.tab().query.database.is_none());
    assert!(!app.tab().preview && app.history.is_empty() && !app.busy());
    key(&mut app, F(5));
    let page = paint(&mut app, 120, 34);
    assert!(page.contains(sql) && page.contains("radverk_test") && page.contains("Run SQL"));
    assert!(matches!(app.dialog, Some(Dialog::Approve(_))));
    key(&mut app, Enter);
    assert!(!app.busy() && app.dialog.is_none());
}

#[test]
fn table_script_menu_ignores_invalid_actions_and_late_results() {
    use radverk::db::{Kind, Object, script::Script};
    let mut app = query_fixture("DEV");
    app.sources[0].login = |_| Err("No connection".into());
    app.sources[0].install(
        vec![Object {
            schema: "dbo".into(),
            name: "A".into(),
            kind: Kind::Table,
            columns: vec![],
        }]
        .into(),
    );
    app.focus(Pane::Objects);
    app.table = 1;
    paint(&mut app, 80, 24);
    click(&mut app, Scripts);
    let page = paint(&mut app, 80, 24);
    assert!(page.contains("d  DROP") && !page.contains("a  ALTER") && !page.contains("e  EXEC"));
    for k in [Char('e'), Char('a'), F(5)] {
        key(&mut app, k);
    }
    assert!(!app.busy());
    click(&mut app, Generate(Script::Create));
    key(&mut app, Esc);
    app.tick();
    assert!(app.dialog.is_none() && !app.busy() && app.tabs.len() == 1);
}
