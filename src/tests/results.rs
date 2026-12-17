use super::*;
use crate::columns::Command as C;

#[test]
fn arrange_with_mouse_and_keys_then_sum_in_a_narrow_terminal() {
    let mut app = App::new();
    key(&mut app, Char('5'));
    paint(&mut app, 80, 24);
    click(&mut app, Columns);
    assert!(paint(&mut app, 80, 24).contains("Result columns"));
    click(&mut app, ColumnCommand(C::Toggle(1)));
    assert_eq!(app.tab().grid.copy().unwrap(), "Dahl");
    key(&mut app, Down);
    key(&mut app, Left);
    key(&mut app, Left);
    key(&mut app, Enter);
    assert_eq!(app.tab().grid.order(), [2, 0, 3]);
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("1 hidden") && !screen.contains("Sara"));
    key(&mut app, Right);
    key(&mut app, Char('='));
    settle(&mut app);
    assert!(paint(&mut app, 80, 24).contains("1 cell selected · 1 numeric"));
    key(&mut app, Enter);
    key(&mut app, Char('v'));
    key(&mut app, Char('r'));
    key(&mut app, Esc);
    assert_eq!(app.tab().grid.order(), [0, 1, 2, 3]);
}

#[test]
fn large_run_always_reviews_the_selection_and_rejects_a_changed_snapshot() {
    for env in ["DEV", "PROD"] {
        let mut app = query_fixture(env);
        app.sources[0].login = |_| Err("Unexpected SQL request");
        app.active().editor.insert("SELECT 78;");
        ctrl(&mut app, 'a');
        key(&mut app, F(11));
        key(&mut app, Char('y'));
        let screen = paint(&mut app, 80, 24);
        assert!(screen.contains("100,000 rows/set") && screen.contains("SELECT 78;"));
        app.active().editor.insert("SELECT 79;");
        key(&mut app, Char('y'));
        assert!(app.notice.contains("SQL changed"));
        assert!(app.tab().query.run.is_none());
    }
}
