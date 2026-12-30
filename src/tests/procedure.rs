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
    wait(&mut a);
    assert!(paint(&mut a, 80, 24).contains("Amount"));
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
    let alter = |sql: &'static str| {
        db::read_using(&profile, login, async |db| {
            db.simple_query(sql).await.unwrap();
            Ok(())
        })
        .unwrap();
    };
    alter(
        "ALTER PROCEDURE changes.RecordCall
             @label nvarchar(60), @amount decimal(10,2), @when date,
             @counter int OUTPUT, @optional int=73
             AS BEGIN SET NOCOUNT ON;
             INSERT changes.Invocations VALUES(@label,@optional);
             SELECT @label,@amount,@when,@counter,@optional, 'new body';
             END",
    );
    open(&mut a, "RecordCall");
    let expected = vec![
        Input::Value(text.into()),
        Input::Value("11.12".into()),
        Input::Value("2024-02-29".into()),
        Input::Value("6".into()),
        Input::Default,
    ];
    assert!(panel(&mut a).inputs == expected);
    assert!(panel(&mut a).review.is_none());
    key(&mut a, F(3));
    wait(&mut a);
    assert!(!paint(&mut a, 80, 24).contains("Needs review"));
    key(&mut a, Enter);
    wait(&mut a);
    assert!(
        panel(&mut a).inputs
            == [
                Input::Missing,
                expected[1].clone(),
                Input::Missing,
                Input::Missing,
                Input::Missing
            ]
    );
    key(&mut a, Esc);
    open(&mut a, "RecordCall");
    assert!(panel(&mut a).inputs == expected);
    key(&mut a, Down);
    key(&mut a, Backspace);
    paste(&mut a, "8");
    approve(&mut a);
    assert_eq!(count(), 2);
    let row = &a.tab().grid.rows[0];
    assert_eq!(row[0].raw(), text);
    assert_eq!(row[1].raw(), "11.18");
    assert_eq!(row[2].raw(), "2024-02-29");
    assert_eq!(row[3].raw(), "6");
    assert_eq!(row[4].raw(), "73");
    assert_eq!(row[5].raw(), "new body");

    open(&mut a, "RecordCall");
    key(&mut a, F(7));
    a.act(C::Select(2));
    key(&mut a, Right);
    a.act(C::Select(4));
    key(&mut a, Left);
    approve(&mut a);
    assert_eq!(count(), 3);
    assert_eq!(
        a.tab().grid.rows[0][0],
        radverk::grid::Value::Text(String::new())
    );
    assert_eq!(a.tab().grid.rows[0][2], radverk::grid::Value::Null);
    assert_eq!(a.tab().grid.rows[0][4], radverk::grid::Value::Null);
    open(&mut a, "RecordCall");
    assert!(panel(&mut a).inputs[0] == Input::Value(String::new()));
    assert!(panel(&mut a).inputs[2] == Input::Null);
    key(&mut a, F(5));
    wait(&mut a);
    alter(
        "ALTER PROCEDURE changes.RecordCall
             @label nvarchar(60), @amount decimal(10,2), @when date,
             @counter int OUTPUT, @optional int=73
             AS INSERT changes.Invocations VALUES(@label,@optional)",
    );
    key(&mut a, End);
    paint(&mut a, 80, 24);
    click(&mut a, Confirm);
    wait(&mut a);
    assert!(
        a.tab().query.messages.contains("Reopen and review"),
        "{}",
        a.tab().query.messages
    );
    assert_eq!(count(), 3);
    open(&mut a, "RecordCall");
    key(&mut a, F(5));
    wait(&mut a);
    alter(
        "ALTER PROCEDURE changes.RecordCall
             @amount decimal(11,2), @renamed nvarchar(60), @counter int,
             @new int, @when datetime2(2)
             AS INSERT changes.Invocations VALUES('changed',1)",
    );
    key(&mut a, End);
    paint(&mut a, 80, 24);
    click(&mut a, Confirm);
    wait(&mut a);
    assert!(
        a.tab().query.messages.contains("Reopen and review"),
        "{}",
        a.tab().query.messages
    );
    assert_eq!(count(), 3);
    open(&mut a, "RecordCall");
    assert!(panel(&mut a).inputs[0] == Input::Value("11.18".into()));
    assert!(
        panel(&mut a).inputs[1..]
            .iter()
            .all(|v| *v == Input::Missing)
    );
    assert_eq!(panel(&mut a).needs_review, [false, true, true, true, true]);
    assert!(paint(&mut a, 80, 24).contains("unset · review"));
    key(&mut a, F(3));
    wait(&mut a);
    assert!(paint(&mut a, 80, 24).contains("Needs review"));
    click(&mut a, C::Select(0));
    key(&mut a, Enter);
    wait(&mut a);
    assert!(panel(&mut a).inputs[0] == expected[1]);
    assert!(
        panel(&mut a).inputs[1..]
            .iter()
            .all(|v| *v == Input::Missing)
    );
    a.act(C::Select(0));
    key(&mut a, Backspace);
    paste(&mut a, "9");
    key(&mut a, F(4));
    key(&mut a, F(3));
    wait(&mut a);
    key(&mut a, F(2));
    assert!(paint(&mut a, 80, 24).contains("Replace saved"));
    key(&mut a, Esc);
    key(&mut a, Delete);
    assert!(paint(&mut a, 80, 24).contains("Delete saved"));
    key(&mut a, Esc);
    key(&mut a, Enter);
    wait(&mut a);
    assert!(panel(&mut a).inputs[0] == expected[1]);
    a.act(C::Select(0));
    key(&mut a, Backspace);
    paste(&mut a, "9");
    key(&mut a, F(4));
    key(&mut a, F(3));
    wait(&mut a);
    paint(&mut a, 80, 24);
    click(&mut a, C::Replace);
    paint(&mut a, 80, 24);
    click(&mut a, C::Apply);
    wait(&mut a);
    assert!(panel(&mut a).message.contains("saved"));
    key(&mut a, Esc);
    let mut restarted = isolated_sources();
    restarted.sources[1].profile = profile.clone();
    open(&mut restarted, "RecordCall");
    assert!(
        panel(&mut restarted)
            .inputs
            .iter()
            .all(|v| *v == Input::Missing)
    );
    key(&mut restarted, F(3));
    wait(&mut restarted);
    assert!(!paint(&mut restarted, 80, 24).contains("Needs review"));
    key(&mut restarted, Enter);
    wait(&mut restarted);
    assert!(panel(&mut restarted).inputs[0] == Input::Value("11.19".into()));
    alter("ALTER PROCEDURE changes.RecordCall @amount decimal(10,1) AS SELECT @amount");
    open(&mut a, "RecordCall");
    assert!(panel(&mut a).inputs[0] == Input::Missing && panel(&mut a).needs_review[0]);
    key(&mut a, F(3));
    wait(&mut a);
    assert!(paint(&mut a, 80, 24).contains("Needs review"));
    click(&mut a, C::DeleteSet);
    paint(&mut a, 80, 24);
    click(&mut a, C::Apply);
    wait(&mut a);
    assert!(panel(&mut a).sets.is_empty());
    key(&mut a, Esc);
    paste(&mut a, "2.1");
    key(&mut a, F(4));
    key(&mut a, F(2));
    paste(&mut a, "Amount");
    key(&mut a, Enter);
    wait(&mut a);
    assert!(panel(&mut a).message.contains("saved"));
    key(&mut a, Esc);
    a.sources[1].profile.id = uuid::Uuid::new_v4().to_string();
    open(&mut a, "RecordCall");
    assert!(panel(&mut a).inputs[0] == Input::Missing);
    key(&mut a, F(3));
    wait(&mut a);
    assert!(panel(&mut a).sets.is_empty());
    key(&mut a, Esc);
    key(&mut a, Esc);
    a.sources[1].profile = profile.clone();
    assert_eq!(count(), 3);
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
    assert_eq!(count(), 3);
    open(&mut a, "TypedCall");
    let valid = [
        "1753-01-01 00:00:00.003",
        "0001-01-01T00:00:00.0000001",
        "-922337203685477.5808",
        "1.7976931348623157e308",
        "23:59:59.9999999",
        "-1.25e2",
    ];
    for (i, value) in valid.iter().enumerate() {
        a.act(C::Select(i));
        paste(&mut a, value);
    }
    for (i, bad) in [
        "1752-12-31 23:59:59",
        "2025-02-29 12:00:00",
        "922337203685477.5808",
        "1e309",
        "24:00:00",
        "1e40",
    ]
    .iter()
    .enumerate()
    {
        a.act(C::Select(i));
        key(&mut a, Delete);
        paste(&mut a, bad);
        key(&mut a, F(5));
        assert!(panel(&mut a).review.is_none());
        assert_eq!(panel(&mut a).selected, i);
        key(&mut a, Delete);
        paste(&mut a, valid[i]);
    }
    assert_eq!(count(), 3);
    key(&mut a, F(5));
    let err = paint(&mut a, 80, 24);
    assert!(
        err.contains("@payload xml") && err.contains("Cannot bind") && err.contains("F8"),
        "{err}"
    );
    key(&mut a, Left);
    approve(&mut a);
    assert_eq!(count(), 4, "{}", a.tab().query.messages);
    let row = &a.tab().grid.rows[0];
    assert_eq!(row[0].raw(), valid[0]);
    assert_eq!(row[1].raw(), valid[1].replace('T', " "));
    assert_eq!(row[2].raw(), valid[2]);
    assert_eq!(row[3].raw().parse::<f64>().unwrap(), f64::MAX);
    assert_eq!(row[4].raw(), valid[4]);
    assert_eq!(row[5].raw().parse::<f32>().unwrap(), -125.0);
    assert_eq!(row[6].raw(), "<default/>");
    open(&mut a, "TypedCall");
    assert!(panel(&mut a).inputs[6] == Input::Default);
    key(&mut a, F(8));
    wait(&mut a);
    assert!(a.tab().editor.text().contains("EXEC") && a.tab().editor.text().contains("@payload"));
    assert_eq!(count(), 4);
}
