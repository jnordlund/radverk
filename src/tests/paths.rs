use super::*;
use std::fs;

const SEPARATORS: [&str; 4] = ["\t", "\n", "\r", "\r\n"];
const SQL: &str = "SELECT 111 AS Marker;";
const OTHER: &str = "SELECT 222 AS Marker;";

fn reject(app: &mut App, path: &str) {
    app.input(Event::Paste(path.into()));
    let screen = paint(app, 80, 24);
    assert!(screen.contains("Paste rejected"), "{screen}");
    assert!(!app.hits.iter().any(|(_, action)| *action == Confirm));
    key(app, Enter);
    assert!(paint(app, 80, 24).contains("Paste rejected"));
    assert!(!app.busy());
}

#[test]
fn rejected_path_paste_keeps_the_field_and_blocks_confirmation() {
    for action in [Open, SaveAs, Export] {
        let mut app = App::new();
        app.act(action);
        app.input(Event::Paste("~/Malmö ".into()));
        for separator in SEPARATORS
            .into_iter()
            .chain(["\0", "\x1b", "\u{85}", "\u{2028}", "\u{2029}"])
        {
            reject(&mut app, &format!("my{separator}file.sql"));
            app.act(Confirm);
            let screen = paint(&mut app, 80, 24);
            assert!(screen.contains("~/Malmö ▏"), "{screen}");
        }
        app.input(Event::Paste("copy".into()));
        let screen = paint(&mut app, 80, 24);
        assert!(screen.contains("~/Malmö copy▏") && !screen.contains("Paste rejected"));
        key(&mut app, Esc);
        assert!(app.dialog.is_none());
    }
}

#[test]
fn rejected_paths_never_redirect_open_save_as_or_export() {
    for separator in SEPARATORS {
        let dir = tempfile::tempdir().unwrap();
        let path = |name: &str| dir.path().join(name).to_str().unwrap().to_owned();
        let joined = path("myfile.sql");
        fs::write(&joined, OTHER).unwrap();
        let original = path(&format!("my{separator}file.sql"));
        fs::write(&original, SQL).unwrap();
        let mut app = App::new();
        app.open(original.clone().into());
        settle(&mut app);
        let tabs = app.tabs.len();
        ctrl(&mut app, 'o');
        reject(&mut app, &original);
        key(&mut app, Esc);
        assert_eq!(app.tabs.len(), tabs);
        assert_eq!(app.tab().editor.text(), SQL);

        ctrl(&mut app, 'g');
        reject(&mut app, &path(&format!("new{separator}file.sql")));
        ctrl(&mut app, 'u');
        let copy = path("Malmö copy.sql");
        app.input(Event::Paste(copy.clone()));
        key(&mut app, Enter);
        settle(&mut app);
        assert_eq!(fs::read_to_string(&copy).unwrap(), SQL);
        assert!(!dir.path().join("newfile.sql").exists());
        ctrl(&mut app, 'g');
        app.input(Event::Paste(joined.clone()));
        key(&mut app, Enter);
        settle(&mut app);
        assert!(app.notice.contains("already exists"), "{}", app.notice);
        assert_eq!(fs::read_to_string(&joined).unwrap(), OTHER);
        assert_eq!(fs::read_to_string(&original).unwrap(), SQL);

        let mut app = App::new();
        key(&mut app, Char('x'));
        reject(&mut app, &path(&format!("my{separator}file.json")));
        let export = path("Malmö rows.json");
        app.input(Event::Paste(export.clone()));
        key(&mut app, Enter);
        settle(&mut app);
        let rows: Vec<serde_json::Value> =
            serde_json::from_slice(&fs::read(&export).unwrap()).unwrap();
        assert_eq!(rows.len(), app.tab().grid.visible.len());
        assert!(!dir.path().join("myfile.json").exists());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 4);
    }
}

#[test]
#[ignore = "requires scripts/test-mssql.py"]
fn isolated_path_paste() {
    let dir = tempfile::tempdir().unwrap();
    let joined = dir.path().join("myfile.sql");
    fs::write(&joined, OTHER).unwrap();
    let mut app = isolated_sources();
    for separator in SEPARATORS {
        let original = dir.path().join(format!("my{separator}file.sql"));
        fs::write(&original, SQL).unwrap();
        app.open(original.clone());
        settle(&mut app);
        ctrl(&mut app, 'o');
        reject(&mut app, original.to_str().unwrap());
        key(&mut app, Esc);
        assert_eq!(app.tab().editor.text(), SQL);
        key(&mut app, F(5));
        settle_with_timeout(&mut app, Duration::from_secs(15));
        assert_eq!(app.tab().grid.rows[0][0].raw(), "111");
    }
    ctrl(&mut app, 'o');
    app.input(Event::Paste(joined.to_str().unwrap().into()));
    key(&mut app, Enter);
    settle(&mut app);
    assert_eq!(app.tab().editor.text(), OTHER);
    key(&mut app, F(5));
    settle_with_timeout(&mut app, Duration::from_secs(15));
    assert_eq!(app.tab().grid.rows[0][0].raw(), "222");
}

#[test]
fn interface_settings_error_identifies_the_operation_beside_an_open_script() {
    use std::os::unix::fs::PermissionsExt;
    with_temporary_config(|dir| {
        let config = dir.join("interface.json");
        let script = dir.join("one.sql");
        fs::write(&script, "SELECT 1;").unwrap();
        fs::write(&config, "private-content").unwrap();
        fs::set_permissions(&config, fs::Permissions::from_mode(0o000)).unwrap();
        // Privileged test runners can read files regardless of mode.
        if fs::File::open(&config).is_ok() {
            return;
        }
        let mut app = App::launch(parse_launch(&[
            "--file".into(),
            script.display().to_string(),
        ]));
        app.load_settings();
        settle(&mut app);
        let screen = paint(&mut app, 80, 24);
        assert!(screen.contains("SELECT 1;"));
        assert!(
            screen.contains("Permission denied. Cannot read interface settings."),
            "{screen}"
        );
        assert!(screen.contains("SIMULATED") && !screen.contains("LIVE SQL"));
        assert!(!screen.contains("private-content"));
        assert!(!screen.contains(dir.to_str().unwrap()));
    });
}
