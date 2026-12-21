use super::*;
use radverk::db::{
    Kind, Object,
    schema::{Catalog, Relation},
};

fn fixture(sql: &str) -> App {
    let mut app = query_fixture("PROD");
    let table = |schema: &str, name: &str, columns: &[&str]| Object {
        kind: Kind::Table,
        schema: schema.into(),
        name: name.into(),
        columns: columns
            .iter()
            .map(|&n| (n.into(), "int NOT NULL".into()))
            .collect(),
    };
    app.sources[0].install(Catalog {
        omitted_identifiers: false,
        objects: vec![
            table("odd]schema", "Main", &["tenant", "key"]),
            table("dbo", "Items", &["tenant", "owner]id", "étoile"]),
            table("archive", "Items", &["outdated"]),
        ],
        relations: vec![Relation {
            parent: 1,
            referenced: 0,
            protected: false,
            columns: vec![
                ("tenant".into(), "tenant".into()),
                ("owner]id".into(), "key".into()),
            ],
        }],
    });
    app.act(New);
    let (before, after) = sql.split_once('|').unwrap();
    let e = &mut app.active().editor;
    e.insert(&format!("{before}{after}"));
    for _ in after.chars() {
        e.key(KeyEvent::new(Left, Mods::empty()));
    }
    app.act(Suggest);
    app
}

#[test]
fn composite_join_uses_both_directions_quoted_names_and_explicit_prod_approval() {
    let mut app = fixture("SELECT * FROM [odd]]schema].[Main] AS [m]]1] LEFT JOIN It|");
    assert_eq!(app.tab().editor.choices[0].label, "JOIN dbo.Items");
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("JOIN dbo.Items"));
    click(&mut app, Complete(0));
    let sql = "SELECT * FROM [odd]]schema].[Main] AS [m]]1] LEFT JOIN [dbo].[Items] ON [m]]1].[tenant] = [Items].[tenant] AND [m]]1].[key] = [Items].[owner]]id]";
    assert_eq!(app.tab().editor.text(), sql);
    assert!(app.tab().query.session.is_none());
    ctrl(&mut app, 'z');
    assert!(app.tab().editor.text().ends_with("JOIN It"));
    ctrl(&mut app, 'y');
    key(&mut app, F(5));
    assert!(matches!(app.dialog, Some(Dialog::Approve(_))));
    assert!(app.tab().query.session.is_none());

    let mut app = fixture("SELECT * FROM dbo.Items i JOIN |");
    key(&mut app, Tab);
    assert!(app.tab().editor.text().ends_with("JOIN [odd]]schema].[Main] ON [i].[tenant] = [Main].[tenant] AND [i].[owner]]id] = [Main].[key]"));
}

#[test]
fn completion_scopes_aliases_and_replaces_the_whole_word() {
    let mut app = fixture(
        "SELECT a.ét|oile FROM dbo.Items AS a JOIN [odd]]schema].Main m ON a.tenant=m.tenant",
    );
    assert_eq!(app.tab().editor.choices.len(), 1);
    assert_eq!(app.tab().editor.choices[0].detail, "int NOT NULL");
    key(&mut app, Tab);
    assert!(app.tab().editor.text().starts_with("SELECT a.étoile FROM"));
    let mut app =
        fixture("SELECT o| FROM dbo.Items AS a JOIN [odd]]schema].Main m ON a.tenant=m.tenant");
    assert_eq!(app.tab().editor.choices[0].label, "a.owner]id");
    key(&mut app, Enter);
    assert!(
        app.tab()
            .editor
            .text()
            .starts_with("SELECT a.[owner]]id] FROM")
    );
    let mut app = fixture("SELECT * FROM dbo.Items a JOIN [odd]]schema].Main m ON m.k|");
    key(&mut app, Tab);
    assert!(app.tab().editor.text().ends_with("m.[key]"));
}

#[test]
fn completion_ignores_quoted_sql_comments_other_batches_and_ambiguous_sources() {
    for sql in [
        "SELECT 'text '' a.|' FROM dbo.Items a",
        "SELECT 1 -- a.|\nFROM dbo.Items a",
        "SELECT /* /* nested */ a.| */ 1 FROM dbo.Items a",
        "SELECT a.| FROM Items a",
        "SELECT a.| FROM other.dbo.Items a",
        "SELECT 'from dbo.Items a', a.|",
        "SELECT * FROM dbo.Items a; SELECT a.|",
        "SELECT * FROM dbo.Items a\n GO -- split\nSELECT a.|",
        "SELECT a.| WHERE EXISTS (SELECT 1 FROM dbo.Items a)",
    ] {
        assert!(fixture(sql).tab().editor.choices.is_empty(), "{sql}");
    }
}

#[test]
fn completion_keyword_function_and_snippets_place_cursor_without_running_sql() {
    for (typed, expected) in [
        ("sel|", "SELECT * FROM X"),
        ("cnt|", "SELECT COUNT(*) FROM X"),
        ("top100|", "SELECT TOP (100) * FROM X"),
        (
            "cte|",
            "WITH cte AS (\n    SELECT * FROM X\n)\nSELECT * FROM cte;",
        ),
        ("SELECT coale|", "SELECT COALESCE(X)"),
        ("SELECT coale|(", "SELECT COALESCE(X"),
        (
            "SELECT * FROM dbo.Items WHER|",
            "SELECT * FROM dbo.Items WHEREX",
        ),
    ] {
        let mut app = fixture(typed);
        key(&mut app, Tab);
        key(&mut app, Char('X'));
        assert_eq!(app.tab().editor.text(), expected);
        assert!(app.tab().query.session.is_none());
    }
}

#[test]
fn completion_filters_typed_table_prefix_and_uses_matching_catalog_only() {
    let mut app = fixture("SELECT * FROM |");
    key(&mut app, Esc);
    for c in "dbo.It".chars() {
        key(&mut app, Char(c));
    }
    assert_eq!(app.tab().editor.choices.len(), 1);
    assert_eq!(app.tab().editor.choices[0].label, "Items");
    key(&mut app, Tab);
    assert_eq!(app.tab().editor.text(), "SELECT * FROM dbo.[Items]");
    let mut app = fixture("SELECT * FROM dbo.Items i JOIN |");
    app.active().query.database = Some("other_database".into());
    app.tabs[app.current].sync_catalog(&app.sources[0]);
    assert!(app.tab().editor.choices.is_empty());
    app.act(Suggest);
    assert!(app.tab().editor.choices.is_empty());
}

#[test]
fn nested_select_has_its_own_aliases_even_with_parenthesized_arguments() {
    let app =
        fixture("SELECT * FROM archive.Items a WHERE EXISTS (SELECT MAX(a.|) FROM dbo.Items AS a)");
    assert!(app.tab().editor.choices.iter().any(|c| c.label == "tenant"));
    assert!(
        !app.tab()
            .editor
            .choices
            .iter()
            .any(|c| c.label == "outdated")
    );
    let mut app = fixture("SELECT a.|owner FROM dbo.Items a");
    key(&mut app, Tab);
    assert_eq!(app.tab().editor.text(), "SELECT a.tenant FROM dbo.Items a");
}

#[test]
fn completion_wheel_over_results_moves_suggestions_and_click_accepts() {
    let mut app = App::new();
    app.act(New);
    app.input(Event::Paste("SELECT w FROM dbo.Wide w".into()));
    let e = &mut app.active().editor;
    e.click(8, 0, false);
    key(&mut app, Char('.'));
    paint(&mut app, 80, 24);
    let r = find(&app, Complete(5));
    for _ in 0..7 {
        mouse(&mut app, Mouse::ScrollDown, r.x, r.y);
        paint(&mut app, 80, 24);
    }
    assert_eq!(app.tab().editor.choice, 7);
    assert!(app.editing);
    click(&mut app, Complete(7));
    assert_eq!(app.tab().editor.text(), "SELECT w.Field08 FROM dbo.Wide w");
}

#[test]
fn typing_join_offers_relationships_without_a_manual_trigger() {
    let mut app = fixture("SELECT * FROM dbo.Items i |");
    key(&mut app, Esc);
    for c in "join ".chars() {
        key(&mut app, Char(c));
    }
    assert!(app.tab().editor.choices[0].label.starts_with("JOIN "));
    key(&mut app, Esc);
    assert!(app.editing && app.tab().query.session.is_none());
    assert!(app.tab().editor.text().ends_with("join "));
}

#[test]
fn alias_completion_is_modeless() {
    let mut a = App::new();
    a.act(New);
    a.input(Event::Paste("SELECT u FROM dbo.Users AS u".into()));
    a.active().editor.click(8, 0, false);
    key(&mut a, Char('.'));
    assert!(paint(&mut a, 120, 34).contains("FirstName"));
    key(&mut a, Down);
    key(&mut a, Tab);
    assert_eq!(
        a.tab().editor.text(),
        "SELECT u.FirstName FROM dbo.Users AS u"
    );
    key(&mut a, Char('q'));
    assert!(!a.quit);
}

#[test]
fn alias_selects_correct_fixture_in_a_join() {
    for (alias, expected) in [
        ("a", Some("Account")),
        ("u", Some("FirstName")),
        ("unknown", None),
    ] {
        let mut editor = crate::editor::Editor::new(&format!(
            "SELECT {alias}. FROM dbo.Users u JOIN [dbo].[Accounts] AS a ON a.Id=u.Id"
        ));
        editor.click(8 + alias.len(), 0, false);
        editor.suggest();
        if let Some(name) = expected {
            assert!(editor.choices.iter().any(|c| c.label == name));
        } else {
            assert!(editor.choices.is_empty());
        }
    }
}
