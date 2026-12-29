use super::*;
use crate::procedure::Command as C;
use radverk::db::{self, procedure::Input};

fn open(a: &mut App, name: &str) {
    let object = db::Object {
        schema: "changes".into(),
        name: name.into(),
        kind: db::Kind::Procedure,
        columns: vec![],
    };
    a.sources[1].install(vec![object].into());
    a.target = 1;
    a.table = 1;
    a.act(Focus(Pane::Objects));
    key(a, Char('E'));
    wait(a);
    assert!(panel(a).signature.is_some(), "{name} {}", panel(a).message);
}
fn panel(a: &mut App) -> &mut crate::procedure::Panel {
    let Some(Dialog::Procedure(p)) = &mut a.dialog else {
        panic!("No procedure dialog")
    };
    p
}
fn wait(a: &mut App) {
    settle_with_timeout(a, Duration::from_secs(12))
}
fn paste(a: &mut App, text: &str) {
    a.input(Event::Paste(text.into()))
}
fn approve(a: &mut App) {
    key(a, F(5));
    wait(a);
    assert!(panel(a).review.is_some(), "{}", panel(a).message);
    key(a, End);
    paint(a, 80, 24);
    click(a, Confirm);
    a.act(Confirm);
    wait(a)
}

#[test]
#[ignore = "requires scripts/test-mssql.py"]
fn isolated_procedure() {
    let mut a = isolated_sources();
    let profile = &mut a.sources[1].profile;
    profile.database = "radverk_inspect".into();
    profile.user = "radverk_live".into();
    let profile = profile.clone();
    let login = a.sources[1].login;
    let count = || {
        db::read_using(&profile, login, async |db| {
            let row = db
                .simple_query("SELECT COUNT(*) FROM changes.Invocations")
                .await
                .unwrap()
                .into_first_result()
                .pop()
                .unwrap();
            Ok(row.get::<i32, _>(0).unwrap())
        })
        .unwrap()
    };
    a.active().editor.insert("SELECT 42;");
    open(&mut a, "RecordCall");
    key(&mut a, F(8));
    wait(&mut a);
    assert!(a.dialog.is_none());
    assert!(a.tab().editor.text().contains("EXEC"));
    assert_eq!(a.tab().target, 1);
    assert_eq!(count(), 0);
    open(&mut a, "RecordCall");
    let text = "Öresund '); SELECT 3;--";
    paste(&mut a, text);
    key(&mut a, Down);
    paste(&mut a, "11.123");
    key(&mut a, F(5));
    assert!(panel(&mut a).message.contains("precision"));
    key(&mut a, Backspace);
    key(&mut a, F(4));
    key(&mut a, F(2));
    paste(&mut a, "Amount");
    key(&mut a, Enter);
    wait(&mut a);
    assert!(
        panel(&mut a).message.contains("saved"),
        "{}",
        panel(&mut a).message
    );
    key(&mut a, Up);
    key(&mut a, Right);
    key(&mut a, F(3));
    paste(&mut a, "Amount");
    key(&mut a, Enter);
    wait(&mut a);
    assert!(matches!(panel(&mut a).inputs[0], Input::Missing));
    assert!(matches!(&panel(&mut a).inputs[1],Input::Value(s) if s=="11.12"));
    key(&mut a, Right);
    key(&mut a, Left);
    assert!(matches!(panel(&mut a).inputs[0], Input::Missing));
    paste(&mut a, text);
    key(&mut a, Down);
    key(&mut a, Down);
    paste(&mut a, "2024-02-29");
    key(&mut a, Down);
    paste(&mut a, "6");
    key(&mut a, Down);
    key(&mut a, Left);
    key(&mut a, F(5));
    wait(&mut a);
    let review = paint(&mut a, 80, 24);
    assert!(
        review.contains("PROD") && review.contains("Öresund"),
        "{review}"
    );
    key(&mut a, Char('y'));
    assert!(matches!(a.dialog, Some(Dialog::Procedure(_))));
    key(&mut a, Esc);
    assert_eq!(count(), 0);
    approve(&mut a);
    let t = a.tab();
    assert_eq!(t.target, 1);
    assert_eq!(a.tabs[0].editor.text(), "SELECT 42;");
    assert_eq!(t.query.sets.len(), 3, "{}", t.query.messages);
    assert!(t.query.messages.contains("Recorded one invocation"));
    assert_eq!(t.grid.rows[0][0].raw(), text);
    assert_eq!(t.grid.rows[0][1].raw(), "11.12");
    assert_eq!(t.grid.rows[0][2].raw(), "2024-02-29");
    assert_eq!(t.query.sets[1].rows[0][0].raw(), "73");
    assert_eq!(t.query.sets[2].rows[0][0].raw(), "17");
    assert_eq!(t.query.sets[2].rows[0][1].raw(), "7");
    assert_eq!(count(), 1);
    assert!(!t.last_sql.contains(text));
    assert!(!a.can_rerun());
    open(&mut a, "NoArgs");
    approve(&mut a);
    assert_eq!(a.tab().query.sets.len(), 2, "{}", a.tab().query.messages);
    assert_eq!(a.tab().grid.rows[0][0].raw(), "42");
    open(&mut a, "RecordCall");
    for i in 0..5 {
        a.act(C::Select(i));
        a.act(C::Mode(1));
    }
    a.act(C::Select(0));
    key(&mut a, F(7));
    approve(&mut a);
    assert_eq!(
        a.tab().grid.rows[0][0],
        radverk::grid::Value::Text(String::new())
    );
    assert_eq!(count(), 2);
    assert_eq!(a.tab().query.sets[1].rows[0][0], radverk::grid::Value::Null);
    open(&mut a, "RecordCall");
    for i in 0..5 {
        a.act(C::Select(i));
        a.act(C::Mode(1));
    }
    key(&mut a, F(5));
    wait(&mut a);
    db::read_using(&profile, login, async |db| {
        db.simple_query(
            "ALTER PROCEDURE changes.RecordCall
             @label nvarchar(60), @amount decimal(11,2), @when date,
             @counter int OUTPUT, @optional int=73
             AS INSERT changes.Invocations VALUES(@label,@optional)",
        )
        .await
        .unwrap();
        Ok(())
    })
    .unwrap();
    key(&mut a, End);
    paint(&mut a, 80, 24);
    click(&mut a, Confirm);
    wait(&mut a);
    assert!(
        a.tab().query.messages.contains("Reopen and review"),
        "{}",
        a.tab().query.messages
    );
    assert_eq!(count(), 2);
    open(&mut a, "RecordCall");
    key(&mut a, F(3));
    paste(&mut a, "Amount");
    key(&mut a, Enter);
    wait(&mut a);
    assert!(panel(&mut a).message.contains("stale"));
    key(&mut a, Esc);
    key(&mut a, Esc);
    open(&mut a, "SlowCall");
    key(&mut a, F(5));
    wait(&mut a);
    key(&mut a, End);
    paint(&mut a, 80, 24);
    key(&mut a, Char('y'));
    std::thread::sleep(Duration::from_millis(250));
    key(&mut a, F(6));
    wait(&mut a);
    assert_eq!(
        a.tab().query.outcome,
        Some(db::execution::Outcome::Cancelled)
    );
    assert_eq!(count(), 2);
}
