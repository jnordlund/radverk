//! Replay manual walkthroughs on an isolated terminal with synthetic data.
use super::*;
use serde_json::json;
use std::{fs, path::PathBuf};

pub(crate) fn isolated() {
    let dir =
        PathBuf::from(std::env::var_os("RADVERK_MANUAL_DIR").expect("Use scripts/manual/check.py"));
    assert_eq!(
        dir.parent().unwrap(),
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/manual")
    );
    assert_eq!(
        std::env::var_os("RADVERK_CONFIG_DIR").unwrap(),
        dir.join("config")
    );
    fs::create_dir(dir.join("config")).unwrap();
}

pub(crate) fn snap(a: &mut App, n: &str) {
    let (w, h) = (120u16, 40u16);
    // A resize would reset column paging and revoke pending edits.
    let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
    // The width of the elapsed time also affects the length of the results border.
    let elapsed = a.tab().ms;
    if a.tab().status == Status::Simulated {
        a.active().ms = 0;
    }
    t.draw(|f| ui::draw(f, a)).unwrap();
    a.active().ms = elapsed;
    let mut text = String::new();
    let mut rows = vec![];
    for row in t.backend().buffer().content.chunks_exact(w as usize) {
        let mut items = vec![];
        for c in row {
            text.push_str(c.symbol());
            items.push(json!([
                c.symbol(),
                format!("{:?}", c.fg),
                format!("{:?}", c.bg),
                format!("{:?}", c.modifier)
            ]));
        }
        text.push('\n');
        rows.push(items);
    }
    let frames = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/manual/frames");
    fs::write(frames.join(format!("{n}.json")), json!(rows).to_string()).unwrap();
    fs::write(frames.join(format!("{n}.txt")), text).unwrap();
}

pub(crate) fn seq(a: &mut App, group: &str, start: usize, steps: &[&str]) {
    paint(a, 120, 40);
    for (i, s) in steps.iter().enumerate() {
        match *s {
            "" => {}
            "enter" => key(a, Enter),
            "end" => key(a, End),
            "up" => key(a, Up),
            "down" => key(a, Down),
            "right" => key(a, Right),
            "esc" => key(a, Esc),
            "tab" => key(a, Tab),
            "back" => key(a, BackTab),
            "shift" => a.input(Event::Key(KeyEvent::new(Down, Mods::SHIFT))),
            "F3" => key(a, F(3)),
            "F5" => key(a, F(5)),
            s if s.starts_with('^') => ctrl(a, s.chars().nth(1).unwrap()),
            s if s.starts_with('~') => a.input(Event::Paste(s[1..].into())),
            s => {
                for ch in s.chars() {
                    key(a, Char(ch))
                }
            }
        }
        settle(a);
        snap(a, &format!("{group}-{}", i + start));
    }
}

#[test]
#[ignore = "scripts/manual/check.py runs these in an isolated process"]
fn manual_frames_demo() {
    isolated();
    let mut a = App::new();
    seq(&mut a, "tour", 0, &["", "2", "v", "down", "enter"]);
    seq(
        &mut App::new(),
        "filter",
        1,
        &["esc", "/", "Stockholm", "enter"],
    );
    let mut a = App::new();
    seq(&mut a, "browse", 1, &["2", "down", "v", "z"]);
    key(&mut a, Char('z'));
    seq(&mut a, "sum", 4, &["right", "right", "shift", "shift", "="]);
    let mut a = App::new();
    seq(&mut a, "columns", 1, &["esc", "v", "down", " ", "esc"]);
    let mut a = App::new();
    seq(
        &mut a,
        "changes",
        1,
        &[
            "4",
            "enter",
            "^a",
            "~SELECT TOP (3) Id, FirstName, LastName, City FROM dbo.Users;",
            "esc",
            "5",
            "shift",
            "m",
            "m",
        ],
    );
    let mut a = App::new();
    seq(
        &mut a,
        "query",
        1,
        &["4", "enter", "^a", "~SELECT 42 AS Answer;", "F5"],
    );
    let mut a = App::new();
    seq(
        &mut a,
        "complete",
        1,
        &["4", "enter", "^a", "sel", "^ ", "tab"],
    );
    seq(
        &mut App::new(),
        "tabs",
        1,
        &["3", "down", "enter", "4", "z"],
    );
    seq(
        &mut App::new(),
        "auth",
        1,
        &["1", "p", "a", "back", "right", " ", " "],
    );
    seq(&mut App::new(), "help", 1, &["?", "/", "export"]);
    seq(
        &mut App::new(),
        "palette",
        1,
        &["^p", "layout", "enter", "down", "right"],
    );
    let old = std::env::current_dir().unwrap();
    std::env::set_current_dir("examples").unwrap();
    seq(
        &mut App::new(),
        "project",
        1,
        &["^o", "~Store/Store.sqlproj", "enter", "down", "enter", "^b"],
    );
    std::env::set_current_dir(old).unwrap();
    seq(
        &mut object_search::fixture(),
        "find",
        1,
        &["/", "accounts", "tab", "report", "enter"],
    );
    seq(
        &mut object_search::fixture(),
        "column",
        1,
        &["/", "field23", "enter"],
    );
    let mut app = plan::pair();
    for tab in &mut app.tabs {
        let mut origin = radverk::db::execution::Origin::new(&app.sources[0].profile, "Shop");
        origin.sets = vec!["Shop".into(), "Shop".into()];
        tab.query.origin = Some(Box::new(origin));
        tab.last_sql = "SELECT o.Id FROM Orders o JOIN Items i ON o.Id = i.OrderId".into();
        tab.editor = crate::editor::Editor::new(&tab.last_sql);
        tab.query.document = Some(tab.editor.document_id);
        tab.query.revision = tab.editor.revision;
    }
    seq(&mut app, "plan", 1, &["t", "down", "down", "enter"]);
    key(&mut app, Esc);
    seq(
        &mut app,
        "compare",
        2,
        &["c", "enter", "enter", "down", "enter", "right"],
    );
    seq(
        &mut store::comparison(),
        "store",
        0,
        &["", "down", "down", "down"],
    );
    let (mut a, _dir) = library::fixture();
    a.sources[0].profile.name = "Northwind".into();
    a.sources[0].profile.database = "Operations".into();
    library::seed(
        &mut a,
        "Active sessions.sql",
        "SELECT session_id, status FROM sys.dm_exec_sessions WHERE is_user_process = 1;",
    );
    library::bind(&mut a, "Active sessions", '1');
    seq(
        &mut a,
        "bind",
        1,
        &["F3", "^k", "4", "enter", "esc", " ", "4", "esc"],
    );
}
