use super::*;
use crate::project::{Command as C, build::Item};
use std::fs;

fn fixture() -> (tempfile::TempDir, App) {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let project = dir.join("Inventory.sqlproj");
    fs::write(
        &project,
        r#"<Project><Sdk Name="Microsoft.Build.Sql" Version="2.4.0"/></Project>"#,
    )
    .unwrap();
    fs::create_dir(dir.join("Views")).unwrap();
    fs::create_dir(dir.join("bin")).unwrap();
    fs::write(dir.join("bin/Old.sql"), "DROP TABLE dbo.Old;").unwrap();
    fs::write(dir.join("bin/Old.dacpac"), "old").unwrap();
    fs::write(
        dir.join("Views/Test.sql"),
        "CREATE VIEW dbo.Test AS\nSELECT Id FROM dbo.Missing;",
    )
    .unwrap();
    let mut app = App::launch(parse_launch(&[project.to_string_lossy().into()]));
    settle(&mut app);
    (temp, app)
}

#[test]
fn browse_without_building_or_running_and_preserve_changes() {
    let (temp, mut app) = fixture();
    let screen = paint(&mut app, 80, 24);
    assert!(
        screen.contains("Views/Test.sql")
            && screen.contains("Scripts (1)")
            && screen.contains("No build started"),
        "{screen}"
    );
    assert!(app.project.package.is_none() && !temp.path().join("obj").exists());
    ctrl(&mut app, 'b');
    assert!(!app.busy());
    click(&mut app, ProjectCommand(C::Open));
    settle(&mut app);
    let count = app.tabs.len();
    assert_eq!(app.tab().name, "Test.sql");
    assert!(app.tab().query.run.is_none() && app.tab().job.is_none());
    key(&mut app, Enter);
    app.input(Event::Paste("-- new".into()));
    ctrl(&mut app, 'b');
    key(&mut app, Char('b'));
    assert!(!app.busy() && app.project.status.contains("Save project scripts"));
    key(&mut app, Enter);
    settle(&mut app);
    assert_eq!(app.tabs.len(), count);
    assert!(app.tab().editor.text().contains("-- new"));
}

#[test]
fn diagnostic_opens_the_exact_line_and_column() {
    let (_temp, mut app) = fixture();
    let path = app.project.files.as_ref().unwrap().scripts[0].clone();
    app.project.issues.push(Item {
        text: "Test.sql:2:8 SQL71501".into(),
        location: Some((path, 2, 8)),
    });
    assert_no_modified_arrow_actions(&mut app, [Left, Right]);
    key(&mut app, Right);
    assert!(paint(&mut app, 80, 24).contains("SQL71501"));
    key(&mut app, Left);
    assert!(!app.project.diagnostics);
    key(&mut app, Tab);
    key(&mut app, Enter);
    settle(&mut app);
    let offset = "CREATE VIEW dbo.Test AS\nSELECT ".len();
    assert_eq!(app.tab().editor.range(), offset..offset);
    assert!(app.editing && !app.tab().editor.dirty());
    assert!(app.history.is_empty());
}

#[test]
fn unsupported_projects_do_not_start_builds() {
    let (temp, mut app) = fixture();
    key(&mut app, Esc);
    for xml in [
        "<Project ToolsVersion=\"15.0\"/>",
        "<Project Sdk=\"Microsoft.NET.Sdk\"/>",
        "<broken",
    ] {
        let path = temp.path().join("old.sqlproj");
        fs::write(&path, xml).unwrap();
        ctrl(&mut app, 'o');
        app.input(Event::Paste(path.to_string_lossy().into()));
        key(&mut app, Enter);
        settle(&mut app);
        assert!(app.project.files.is_none() && app.project.package.is_none());
        let screen = paint(&mut app, 80, 24);
        assert!(
            screen.contains("legacy SSDT") || screen.contains("Invalid project XML"),
            "{screen}"
        );
        key(&mut app, Esc);
    }
}

#[test]
fn build_and_analysis_require_separate_fresh_trust() {
    let (temp, mut app) = fixture();
    for c in ['b', 'a'] {
        key(&mut app, Char(c));
        assert!(paint(&mut app, 80, 24).contains("y Trust once"));
        key(&mut app, Enter);
        assert!(!app.project.busy());
        click(&mut app, ProjectCommand(C::Back));
        key(&mut app, Char('y'));
        assert!(!app.project.busy() && !temp.path().join("obj").exists());
    }
}
