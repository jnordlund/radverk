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
        descriptions: Default::default(),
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
fn use_resolves_only_loaded_catalogs_from_the_tabs_profile() {
    let mut a = fixture("USE [other]]db]\nGO\nSELECT i| FROM dbo.Items i");
    let target = a.tab().target;
    let id = a.sources[target].profile.id.clone();
    let mut unrelated = query_fixture("DEV").sources.remove(0);
    unrelated.profile.database = "other]db".into();
    unrelated.install((*a.sources[target].catalog).clone());
    a.sources.push(unrelated);
    let other = a.database_target(&id, "other]db").unwrap();
    key(&mut a, Char('.'));
    assert!(labels(&a).is_empty());
    assert!(paint(&mut a, 80, 24).contains("Schema unavailable · USE other]db"));
    assert!(a.sources.iter().all(|s| s.job.is_none()));
    a.sources[other].install(Catalog::from(vec![Object {
        kind: Kind::Table,
        schema: "dbo".into(),
        name: "Items".into(),
        columns: vec![("other".into(), "int".into())],
    }]));
    ctrl(&mut a, ' ');
    assert_eq!(labels(&a), ["other"]);
    assert!(a.tab().editor.hint.is_none());
    key(&mut a, Backspace);
    key(&mut a, Char('.'));
    assert_eq!(labels(&a), ["other"]);
    a.sources[other].retired = true;
    a.act(Suggest);
    assert!(labels(&a).is_empty());
    assert_eq!(a.tab().target, target);
    assert!(a.tab().query.database.is_none() && a.tab().query.session.is_none());
}

#[test]
fn use_obeys_the_cursor_and_ignores_literals_comments_and_query_hints() {
    for sql in [
        "USE missing; use /* db */ radverk_test\nSELECT i.te| FROM dbo.Items i",
        "USE \"radverk_test\"; SELECT i.te| FROM dbo.Items i; USE missing;",
        "SELECT 'USE missing;', [USE] FROM t; -- USE missing\nSELECT i.te| FROM dbo.Items i",
        "SELECT 1 OPTION (USE HINT ('x')); SELECT i.te| FROM dbo.Items i",
    ] {
        assert_eq!(labels(&fixture(sql)), ["tenant"], "{sql}");
    }
    let a = fixture("DECLARE @i int = 0\nUSE missing\nSELECT i.| FROM dbo.Items i");
    assert!(labels(&a).is_empty());
    let a = fixture("USE missing; WITH c AS (SELECT 1 AS Answer) SELECT c.| FROM c");
    assert_eq!(labels(&a), ["Answer"]);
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

#[test]
fn local_columns_fuzzy_aliases_and_signature() {
    for sql in [
        "WITH q AS (SELECT value AS label FROM dbo.Items) SELECT q.la| FROM q",
        "WITH q(label) AS (SELECT tenant FROM dbo.Items) SELECT x.la| FROM q x",
        "CREATE TABLE #t(label nvarchar(10), other int); SELECT x.la| FROM #t AS x",
        "SELECT x.la| FROM (SELECT tenant AS label FROM dbo.Items) x",
    ] {
        let mut a = fixture(sql);
        assert_eq!(a.tab().editor.choices[0].label, "label", "{sql}");
        key(&mut a, Tab);
        assert!(a.tab().editor.text().contains(".label FROM"));
    }
    let a = fixture("SELECT * FROM itm|");
    assert!(
        a.tab()
            .editor
            .choices
            .iter()
            .any(|s| s.label == "dbo.Items" && s.detail == "Fuzzy match")
    );
    let a = fixture("SELECT * FROM dbo.Items i JOIN It|");
    assert!(
        a.tab()
            .editor
            .choices
            .iter()
            .any(|s| s.label == "dbo.Items AS i2")
    );
    let mut a = fixture("SELECT SUBSTRING(|");
    key(&mut a, Esc);
    key(&mut a, Char('x'));
    key(&mut a, Char(','));
    assert!(paint(&mut a, 80, 24).contains("argument 2"));
}
#[test]
fn two_edge_joins_show_both_predicates_before_one_undo() {
    let mut a = fixture("SELECT * FROM [odd]]schema].Main m JOIN |");
    let e = &mut a.active().editor;
    let c = std::sync::Arc::make_mut(e.catalog.as_mut().unwrap());
    c.relations.push(Relation {
        parent: 1,
        referenced: 2,
        protected: false,
        columns: vec![("tenant".into(), "outdated".into())],
    });
    e.suggest();
    let i = e
        .choices
        .iter()
        .position(|v| v.label.contains("via Items"))
        .unwrap();
    assert!(e.choices[0].label == "JOIN dbo.Items");
    e.choice = i;
    let preview = paint(&mut a, 120, 34);
    assert!(preview.contains("Two foreign keys") && preview.contains("outdated"));
    key(&mut a, Tab);
    let text = a.tab().editor.text();
    assert_eq!(text.matches(" ON ").count(), 2);
    assert!(text.contains(" AND "));
    ctrl(&mut a, 'z');
    assert!(a.tab().editor.text().ends_with("JOIN "));
}
#[test]
fn delayed_library_completion_never_follows_a_tab_or_revision() {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("snippets")).unwrap();
    std::fs::write(
        root.path().join("snippets/local.sql"),
        "SELECT ${1:col} FROM ${2:tbl}",
    )
    .unwrap();
    let mut a = fixture("loc|");
    a.library_root = Ok(root.path().into());
    a.act(Suggest);
    let old = a.current;
    a.act(New);
    settle(&mut a);
    assert!(a.tab().editor.choices.is_empty() && a.tab().editor.text().is_empty());
    a.act(Switch(old));
    a.act(Editor);
    a.act(Suggest);
    a.active().editor.insert("x");
    settle(&mut a);
    assert!(a.tab().editor.choices.is_empty());
    ctrl(&mut a, 'z');
    a.act(Suggest);
    settle(&mut a);
    let i = a
        .tab()
        .editor
        .choices
        .iter()
        .position(|s| s.label == "local.sql")
        .unwrap();
    a.act(Complete(i));
    assert_eq!(a.tab().editor.selected().as_deref(), Some("col"));
    a.input(Event::Paste("fält".into()));
    key(&mut a, Tab);
    assert_eq!(a.tab().editor.selected().as_deref(), Some("tbl"));
    a.input(Event::Paste("items".into()));
    assert_eq!(a.tab().editor.text(), "SELECT fält FROM items");
    assert!(a.history.is_empty() && a.tab().query.session.is_none());
}

#[test]
#[ignore = "requires scripts/test-mssql.py"]
fn isolated_completion_metadata() {
    let mut a = isolated_app();
    a.act(New);
    a.active().editor.insert("SELECT p. FROM dbo.Probe AS p");
    a.active().editor.click(9, 0, false);
    a.act(Suggest);
    let list = &a.tab().editor.choices;
    assert!(list.iter().any(|v| v.label == "value"
        && v.detail.contains("Fixture quantity")
        && v.detail.contains("int NOT NULL")));
    assert!(
        list.iter()
            .any(|v| v.label == "id" && v.detail.contains(" PK"))
    );
    let i = list
        .iter()
        .position(|v| v.label == "All columns · p")
        .unwrap();
    a.act(Complete(i));
    assert_eq!(
        a.tab().editor.text(),
        "SELECT p.id, p.value FROM dbo.Probe AS p"
    );
    assert!(a.history.is_empty() && a.tab().query.session.is_none());

    a.act(New);
    a.active()
        .editor
        .insert("USE radverk_alt;\nSELECT p. FROM dbo.Probe p");
    a.active().editor.click(9, 1, false);
    a.act(Suggest);
    assert!(labels(&a).is_empty());
    let id = a.sources[a.tab().target].profile.id.clone();
    let other = a.database_target(&id, "radverk_alt").unwrap();
    a.sources[other].refresh();
    settle_with_timeout(&mut a, Duration::from_secs(30));
    a.act(Suggest);
    assert!(labels(&a).contains(&"other"), "{}", a.sources[other].status);
    assert!(!labels(&a).contains(&"value"));
    assert!(a.history.is_empty() && a.tab().query.session.is_none());
}

#[test]
fn manual_completion_survives_disabled_auto_and_delayed_results_cancel() {
    let mut a = fixture("SELECT * FROM dbo.Items i JOIN|");
    a.active().editor.cancel_choices();
    a.active().editor.automatic = Some(350);
    key(&mut a, Char(' '));
    assert!(a.tab().editor.due.is_some());
    key(&mut a, Esc);
    assert!(a.tab().editor.due.is_none() && a.editing);
    a.active().editor.automatic = None;
    key(&mut a, Char('M'));
    assert!(a.tab().editor.choices.is_empty());
    ctrl(&mut a, ' ');
    assert!(a.tab().editor.choices[0].label.starts_with("JOIN"));
    paint(&mut a, 80, 24);
    let before = a.tab().editor.details;
    click(&mut a, CompletionDetails);
    assert_ne!(a.tab().editor.details, before);
    key(&mut a, F(2));
    assert_eq!(a.tab().editor.details, before);
    assert!(a.dialog.is_none() && a.tab().query.session.is_none());
}

#[test]
fn inline_preview_only_adds_a_visual_suffix_at_the_end_of_the_line() {
    let mut a = fixture("SELECT COALE|");
    paint(&mut a, 80, 24);
    click(&mut a, CompletionInline);
    assert_eq!(a.tab().editor.inline_text(), Some("SCE()"));
    assert_eq!(a.tab().editor.text(), "SELECT COALE");
    key(&mut a, F(3));
    assert!(a.tab().editor.inline_text().is_none());
    let mut b = fixture("SELECT COALE| FROM dbo.Items");
    key(&mut b, F(3));
    assert!(b.tab().editor.inline_text().is_none());
}

#[test]
fn pending_column_suggestions_cannot_follow_a_switch_to_another_database() {
    let mut a = fixture("SELECT i| FROM dbo.Items i");
    let source = a.current;
    a.act(New);
    let other = a.current;
    a.active().query.database = Some("other_database".into());
    a.tabs[other].sync_catalog(&a.sources[0]);
    a.active().editor.insert("SELECT i. FROM dbo.Items i");
    a.active().editor.click(9, 0, false);
    a.act(Switch(source));
    a.act(Editor);
    a.active().editor.automatic = Some(350);
    key(&mut a, Char('.'));
    assert!(a.tab().editor.due.is_some());
    a.tabs[source].editor.due = Some(std::time::Instant::now());
    a.act(Switch(other));
    a.act(Editor);
    a.poll_completions();
    assert!(a.tab().editor.choices.is_empty());
    a.act(Suggest);
    assert!(a.tab().editor.choices.is_empty());
    a.act(Complete(0));
    assert_eq!(a.tab().editor.text(), "SELECT i. FROM dbo.Items i");
    a.act(Switch(source));
    a.act(Editor);
    a.act(Suggest);
    assert!(a.tab().editor.choices.iter().any(|c| c.label == "étoile"));
    assert!(a.history.is_empty() && a.tabs.iter().all(|t| t.query.session.is_none()));
}

fn accepted_column(name: &str, qualified: bool) -> String {
    let (prefix, source) = if qualified {
        ("i.", "dbo.Items AS i")
    } else {
        ("", "dbo.Items")
    };
    let mut editor = crate::editor::Editor::new(&format!("SELECT {prefix} FROM {source}"));
    editor.catalog = Some(std::sync::Arc::new(Catalog::from(vec![Object {
        schema: "dbo".into(),
        name: "Items".into(),
        kind: Kind::Table,
        columns: vec![(name.into(), "int".into())],
    }])));
    editor.click(7 + prefix.len(), 0, false);
    editor.suggest();
    let index = editor
        .choices
        .iter()
        .position(|c| c.label == name && c.detail == "int")
        .unwrap();
    editor.accept(index);
    editor
        .text()
        .strip_prefix("SELECT ")
        .unwrap()
        .strip_suffix(&format!(" FROM {source}"))
        .unwrap()
        .into()
}

#[test]
fn reserved_columns_are_quoted_without_expanding_keyword_suggestions() {
    use crate::editor::{KEYWORDS, reserved::WORDS};
    assert_eq!(WORDS.len(), 185);
    assert!(WORDS.windows(2).all(|pair| pair[0] < pair[1]));
    for name in WORDS
        .iter()
        .copied()
        .chain(["Percent", "Plan", "File", "Schema", "pRiNt"])
    {
        assert_eq!(accepted_column(name, false), format!("[{name}]"));
        assert_eq!(accepted_column(name, true), format!("i.[{name}]"));
    }
    for name in ["Name", "Status"] {
        assert_eq!(accepted_column(name, false), name);
        assert_eq!(accepted_column(name, true), format!("i.{name}"));
    }
    assert_eq!(accepted_column("a]b", true), "i.[a]]b]");
    let app = fixture("SELECT |");
    let keywords = app
        .tab()
        .editor
        .choices
        .iter()
        .filter(|c| c.detail == "Keyword")
        .map(|c| c.label.as_str())
        .collect::<Vec<_>>();
    assert_eq!(keywords, KEYWORDS);
}

#[test]
fn reserved_words_after_tables_do_not_replace_the_source_name() {
    for suffix in ["OPTION (RECOMPILE);", "commit", "PRINT 'done'"] {
        let mut app = fixture(&format!(
            "SELECT | FROM dbo.A CROSS JOIN dbo.Items {suffix}"
        ));
        let i = app
            .tab()
            .editor
            .choices
            .iter()
            .position(|c| c.label == "Items.tenant")
            .unwrap();
        app.act(Complete(i));
        assert_eq!(
            app.tab().editor.text(),
            format!("SELECT Items.tenant FROM dbo.A CROSS JOIN dbo.Items {suffix}")
        );
    }
    let mut app = fixture("SELECT | FROM dbo.A CROSS JOIN dbo.Items AS [Plan]");
    let i = app
        .tab()
        .editor
        .choices
        .iter()
        .position(|c| c.label == "Plan.tenant")
        .unwrap();
    app.act(Complete(i));
    assert!(
        app.tab()
            .editor
            .text()
            .starts_with("SELECT [Plan].tenant FROM")
    );
}

#[test]
#[ignore = "requires scripts/test-mssql.py"]
fn isolated_reserved_completions() {
    use crate::editor::reserved::WORDS;
    let columns = WORDS
        .iter()
        .flat_map(|name| [accepted_column(name, false), accepted_column(name, true)])
        .collect::<Vec<_>>()
        .join(", ");
    let source = WORDS
        .iter()
        .map(|name| format!("id AS [{name}]"))
        .collect::<Vec<_>>()
        .join(", ");
    let sql = format!(
        "SELECT TOP (1) {columns} FROM (SELECT {source} FROM dbo.Probe) AS i JOIN dbo.Probe AS [Plan] ON [Plan].id = i.[ADD];"
    );
    let mut app = isolated_sources();
    app.act(New);
    app.active().editor.insert(&sql);
    key(&mut app, F(5));
    settle_with_timeout(&mut app, Duration::from_secs(20));
    assert_eq!(
        app.tab().status,
        Status::Done,
        "{}",
        app.tab().query.messages
    );
    assert_eq!(app.tab().grid.rows[0].len(), WORDS.len() * 2);
    app.focus(Pane::Editor);
    key(&mut app, F(9));
    settle_with_timeout(&mut app, Duration::from_secs(20));
    assert!(app.tab().has_plan(), "{}", app.tab().query.messages);
}

const TOTALS: &str = "DECLARE @Minimum decimal(12, 2) = 100.00;
CREATE TABLE #Orders (CustomerId int, Amount decimal(12, 2));
WITH Totals AS (
    SELECT CustomerId, SUM(Amount) AS Total
    FROM #Orders
    GROUP BY CustomerId
)
SELECT t.|
FROM Totals AS t
WHERE t.Total >= @Minimum;";

fn labels(app: &App) -> Vec<&str> {
    app.tab()
        .editor
        .choices
        .iter()
        .map(|c| c.label.as_str())
        .collect()
}

#[test]
fn local_names_work_before_analysis_and_only_edit_the_target() {
    let mut a = fixture(TOTALS);
    assert_eq!(labels(&a), ["CustomerId", "Total"]);
    key(&mut a, Down);
    key(&mut a, Tab);
    assert_eq!(a.tab().editor.text(), TOTALS.replace('|', "Total"));
    ctrl(&mut a, 'z');
    assert_eq!(a.tab().editor.text(), TOTALS.replace('|', ""));
    let sql = TOTALS.replace("t.|", "t.Total");
    let a = fixture(&sql.replace("FROM #Orders", "FROM #|"));
    assert_eq!(labels(&a), ["#Orders"]);
    let a = fixture(&sql.replace("SELECT CustomerId", "SELECT |"));
    assert_eq!(&labels(&a)[..2], ["CustomerId", "Amount"]);
    let mut a = fixture(&sql.replace(">= @Minimum", ">= @Mi|"));
    assert_eq!(labels(&a), ["@Minimum"]);
    assert!(a.tab().editor.choices[0].detail.contains("decimal(12, 2)"));
    key(&mut a, Enter);
    assert_eq!(a.tab().editor.text(), sql);
    assert!(a.history.is_empty() && a.tab().query.session.is_none());
}

#[test]
fn local_declarations_obey_batch_and_statement_lifetimes() {
    for sql in [
        "DECLARE @old int;\nGO -- next\nSELECT @o|",
        "SELECT @f|; DECLARE @future int;",
        "SELECT 'DECLARE @fake int'; SELECT @f|",
        "DECLARE @x int; SELECT 'hello @x|'",
        "DECLARE @x int; SELECT /* @x| */ 1",
        "DECLARE @x int; SELECT 1 -- @x|",
        "CREATE TABLE #t(id int); DROP TABLE IF EXISTS #t; SELECT * FROM #|",
        "WITH q AS (SELECT 1 AS one) SELECT * FROM q; SELECT q.| FROM q",
        "WITH q AS (SELECT 1 AS one) SELECT * FROM q\nSELECT q.| FROM q",
        "WITH q AS (SELECT 1 AS one) SELECT * FROM q\nDELETE FROM q WHERE q.|",
        "SELECT i.tenant FROM dbo.Items i UNION ALL SELECT i.| FROM archive.Items a",
        "WITH q AS (SELECT * FROM f|), future AS (SELECT 1 AS id) SELECT * FROM q",
        "SELECT d.| FROM (SELECT a+b, 1, COUNT(*) FROM dbo.Items) d",
        "SELECT d.| FROM (SELECT a AS x, b AS x FROM dbo.Items) d",
        "SELECT x.| FROM dbo.Items x JOIN (SELECT 1 AS n) x ON 1=1",
        "SELECT * FROM dbo.Items i JOIN (SELECT i.|) d ON 1=1",
    ] {
        let a = fixture(sql);
        assert!(labels(&a).is_empty(), "{sql}: {:?}", labels(&a));
    }
    let a = fixture("DECLARE @one AS int = COALESCE(1,2), @two nvarchar(10); SELECT @|");
    assert_eq!(labels(&a), ["@one", "@two"]);
    let a = fixture("CREATE TABLE #t(a int);\nGO\nSELECT z.| FROM #t z");
    assert_eq!(labels(&a), ["a"]);
    let a = fixture("WITH q AS (SELECT 1 AS one) SELECT * FROM q UNION ALL SELECT i.| FROM q i");
    assert_eq!(labels(&a), ["one"]);
    let a = fixture(
        "CREATE TABLE #t(a int); DROP TABLE #t; CREATE TABLE #t(b int, CONSTRAINT pk PRIMARY KEY(b)); SELECT z.| FROM #t z",
    );
    assert_eq!(labels(&a), ["b"]);
}

const RECURSIVE_CTE_CASES: &[(&str, &[&str])] = &[
    (
        "WITH q(id) AS (SELECT 1 UNION ALL SELECT q.| FROM q WHERE id < 10) SELECT * FROM q",
        &["id"],
    ),
    (
        "WITH q(id) AS (SELECT 1 UNION ALL (SELECT r.| FROM q r)) SELECT * FROM q",
        &["id"],
    ),
    (
        "WITH q(id) AS (SELECT 1 UNION ALL SELECT r.| FROM q r UNION ALL SELECT id FROM q) SELECT * FROM q",
        &["id"],
    ),
    (
        "WITH p(n) AS (SELECT 1), q(id) AS (SELECT n FROM p UNION ALL SELECT p.| FROM q JOIN p ON p.n=q.id) SELECT * FROM q",
        &["n"],
    ),
    (
        "WITH q(id) AS (SELECT 1 UNION ALL SELECT later.| FROM later), later(n) AS (SELECT 2) SELECT * FROM q",
        &[],
    ),
    (
        "WITH q(id) AS (SELECT 1 UNION SELECT q.| FROM q) SELECT * FROM q",
        &[],
    ),
    (
        "WITH q(id) AS (SELECT q.| FROM q UNION ALL SELECT id FROM q) SELECT * FROM q",
        &[],
    ),
    (
        "WITH q(id) AS (SELECT d.n FROM (SELECT 1 AS n UNION ALL SELECT 2) d JOIN q ON d.n=q.|) SELECT * FROM q",
        &[],
    ),
];

#[test]
fn recursive_cte_columns_are_visible_in_recursive_members() {
    for &(sql, expected) in RECURSIVE_CTE_CASES {
        assert_eq!(labels(&fixture(sql)), expected, "{sql}");
    }
}

#[test]
fn derived_lists_correlated_aliases_and_shadowing() {
    for sql in [
        "WITH q([Order], [odd]]name]) AS (SELECT a, b FROM dbo.Items) SELECT d.| FROM q AS d",
        "SELECT d.| FROM (SELECT a,b FROM dbo.Items) AS d([Order], [odd]]name])",
        "SELECT d.| FROM (SELECT [Order] = 1, b AS [odd]]name] FROM dbo.Items) AS d",
    ] {
        let mut a = fixture(sql);
        assert_eq!(labels(&a), ["Order", "odd]name"], "{sql}");
        paint(&mut a, 120, 34);
        click(&mut a, Complete(1));
        assert_eq!(a.tab().editor.text(), sql.replace('|', "[odd]]name]"));
    }
    let a = fixture("SELECT * FROM dbo.Items i WHERE EXISTS (SELECT i.| FROM archive.Items a)");
    assert!(labels(&a).contains(&"tenant"));
    let a =
        fixture("SELECT * FROM dbo.Items i WHERE EXISTS (SELECT i.| FROM (SELECT 1 AS innerId) i)");
    assert_eq!(labels(&a), ["innerId"]);
    let a = fixture(
        "SELECT * FROM (SELECT 1 AS outerId) i WHERE EXISTS (SELECT i.| FROM archive.Items a)",
    );
    assert_eq!(labels(&a), ["outerId"]);
    let a = fixture(
        "WITH q AS (SELECT 1 AS x) SELECT * FROM q i WHERE EXISTS (SELECT i.| FROM dbo.Items i)",
    );
    assert!(labels(&a).contains(&"tenant") && !labels(&a).contains(&"x"));
}

#[test]
fn typing_a_dot_offers_projection_even_without_the_helper() {
    let mut a = fixture("SELECT d| FROM (SELECT 42 AS Answer) d");
    a.syntax.disabled = true;
    a.active().editor.cancel_choices();
    key(&mut a, Char('.'));
    assert_eq!(labels(&a), ["Answer"]);
    key(&mut a, Tab);
    assert_eq!(
        a.tab().editor.text(),
        "SELECT d.Answer FROM (SELECT 42 AS Answer) d"
    );
}

#[test]
#[ignore = "requires the current ScriptDom helper"]
fn scriptdom_completion_refines_incomplete_queries_and_preserves_input() {
    for &(sql, expected) in RECURSIVE_CTE_CASES {
        let mut a = fixture(sql);
        settle_with_timeout(&mut a, Duration::from_secs(15));
        assert_eq!(labels(&a), expected, "{sql}");
    }
    for (sql, expected) in [
        (TOTALS, vec!["CustomerId", "Total"]),
        (
            "CREATE TABLE #t(id int); UPDATE z SET id=z.| FROM #t AS z",
            vec!["id"],
        ),
        (
            "SELECT N'🌳', v.| FROM (VALUES (1,2)) AS v([Order], cost)",
            vec!["Order", "cost"],
        ),
        (
            "SELECT d.| FROM (SELECT 1 AS 'Display name') d",
            vec!["Display name"],
        ),
        (
            "SELECT * FROM dbo.Items i WHERE EXISTS (SELECT i.te| FROM archive.Items a)",
            vec!["tenant"],
        ),
        (
            "DECLARE @one decimal(12,2);\nGO\nDECLARE @two int; SELECT @|",
            vec!["@two"],
        ),
        (
            "CREATE TABLE #t(id int); DROP TABLE #t; SELECT * FROM #|",
            vec![],
        ),
    ] {
        let mut a = fixture(sql);
        settle_with_timeout(&mut a, Duration::from_secs(15));
        assert_eq!(labels(&a), expected, "{sql}");
        assert_eq!(a.tab().editor.text(), sql.replace('|', ""));
        assert!(a.history.is_empty() && a.tab().query.session.is_none());
    }
}

#[test]
#[ignore = "requires the current ScriptDom helper"]
fn scriptdom_completion_and_highlights_share_the_same_worker() {
    let sql = "WITH totals AS (SELECT 1 AS Amount) SELECT t.A|mount FROM totals t";
    let mut app = fixture(sql);
    let now = Instant::now();
    app.poll_syntax(now);
    let ready = now + Duration::from_secs(1);
    app.poll_syntax(ready);
    while app.syntax.timeout(ready) != Duration::MAX || app.busy() {
        assert!(now.elapsed() < Duration::from_secs(15));
        app.poll_syntax(ready);
        app.tick();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(labels(&app), ["Amount"]);
    assert!(!app.syntax.highlights(app.tab()).is_empty());
    assert!(app.syntax.errors.is_empty());
    assert_eq!(app.tab().editor.text(), sql.replace('|', ""));
    assert!(app.history.is_empty() && app.tab().query.session.is_none());
}

mod properties {
    use super::*;
    use crate::editor::reserved::WORDS;
    use proptest::{prelude::*, sample::select};

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(128))]

        /// #173: an accepted name must refer to the column it was offered for.
        #[test]
        fn accepted_columns_read_back_as_the_same_name(
            name in prop_oneof![
                "\\PC{1,12}",
                "[a-zA-Z_#@][a-zA-Z0-9_#@$]{0,8}",
                "[0-9$][a-z0-9]{0,4}",
                (select(WORDS), any::<bool>())
                    .prop_map(|(word, lower)| if lower { word.to_lowercase() } else { word.into() }),
            ],
            qualified in any::<bool>(),
        ) {
            let sql = accepted_column(&name, qualified);
            let sql = if qualified { sql.strip_prefix("i.").unwrap() } else { &sql };
            if let Some(quoted) = sql.strip_prefix('[') {
                let quoted = quoted.strip_suffix(']').unwrap();
                prop_assert!(!quoted.replace("]]", "").contains(']'), "{}", sql);
                prop_assert_eq!(quoted.replace("]]", "]"), name);
            } else {
                prop_assert_eq!(sql, &name);
                prop_assert!(!WORDS.contains(&name.to_uppercase().as_str()), "{}", sql);
                prop_assert!(name.starts_with(|c: char| c.is_alphabetic() || "_#".contains(c)), "{}", sql);
                prop_assert!(name.chars().all(|c| c.is_alphanumeric() || "_#@$".contains(c)), "{}", sql);
            }
        }
    }
}
