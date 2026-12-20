use super::*;

#[test]
fn metadata_branches_follow_the_clicked_object_and_preserve_the_editor() {
    use radverk::db::{Kind, Object, metadata::Section};
    let mut app = query_fixture("DEV");
    app.input(Event::Paste("SELECT 123;".into()));
    ctrl(&mut app, 'a');
    let mut source = query_fixture("PROD").sources.remove(0);
    source.profile.database = "other".into();
    source.login = |p| {
        assert_eq!(p.database, "other");
        Err("Synthetic metadata denial".into())
    };
    source.install(
        vec![
            Object {
                schema: "dbo".into(),
                name: "Reports".into(),
                kind: Kind::View,
                columns: (0..5)
                    .map(|i| (format!("field{i}"), "int".into()))
                    .collect(),
            },
            Object {
                schema: "dbo".into(),
                name: "Routine".into(),
                kind: Kind::Procedure,
                columns: vec![],
            },
        ]
        .into(),
    );
    app.sources.push(source);
    app.select_target(1);
    app.act(Focus(Pane::Objects));
    paint(&mut app, 80, 24);
    key(&mut app, Char('/'));
    app.input(Event::Paste("field4".into()));
    key(&mut app, Enter);
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("field0") && screen.contains("field4"));
    key(&mut app, Down);
    key(&mut app, Char('t'));
    assert!(app.dialog.is_none() && app.notice.contains("table or view"));
    paint(&mut app, 80, 24);
    click(&mut app, Inspect(Section::Indexes, 1));
    settle(&mut app);
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("PROD · fixture / other · View dbo.Reports"));
    assert!(screen.contains("Synthetic metadata denial") && !screen.contains("No visible indexes"));
    click(&mut app, Dismiss);
    key(&mut app, Char('k'));
    assert!(app.dialog.is_none());
    key(&mut app, Char('t'));
    assert!(matches!(&app.dialog,Some(Dialog::Metadata(p)) if p.section==Section::Triggers));
    key(&mut app, Esc);
    app.tick();
    assert!(app.dialog.is_none() && !app.busy());
    assert_eq!(app.tab().target, 0);
    assert_eq!(app.tab().editor.selected().as_deref(), Some("SELECT 123;"));
    assert!(app.tab().query.session.is_none() && app.history.is_empty());
}

#[test]
fn metadata_paging_filter_and_resize_preserve_complete_entries() {
    use crate::{
        document::{Document, Format},
        metadata::{Entry, Panel, WIDTH},
    };
    let mut app = query_fixture("PROD");
    app.dialog = Some(Dialog::Metadata(Box::new(Panel {
        section: radverk::db::metadata::Section::Indexes,
        target: Document::plain("PROD · dbo.Items", WIDTH, Format::Heading),
        filter: String::new(),
        job: None,
        error: None,
        top: 0,
        page: 0,
        entries: (0..30)
            .map(|i| Entry::new(format!("[Åland{i}]\n  UNIQUE\n  Keys  [col{i}] ASC")))
            .collect(),
    })));
    assert!(paint(&mut app, 80, 24).contains("[Åland0]"));
    click(&mut app, ScrollMetadata(15));
    assert!(!paint(&mut app, 80, 24).contains("[Åland0]"));
    key(&mut app, End);
    assert!(paint(&mut app, 80, 24).contains("[col29] ASC"));
    key(&mut app, Home);
    assert!(paint(&mut app, 80, 24).contains("[Åland0]"));
    app.input(Event::Paste("åLAND19".into()));
    app.input(Event::Resize(120, 34));
    let screen = paint(&mut app, 120, 34);
    assert!(
        screen.contains("1 / 30") && screen.contains("[col19]") && !screen.contains("[Åland0]")
    );
    key(&mut app, Char('x'));
    assert!(paint(&mut app, 80, 24).contains("No matches"));
    click(&mut app, Clear);
    assert!(paint(&mut app, 80, 24).contains("30 / 30"));
    key(&mut app, Enter);
    assert!(app.dialog.is_none() && app.tab().query.session.is_none());
}
