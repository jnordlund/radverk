//! Offline rehearsal shared by the physical mouse check and the Rex replay.
use super::{Action, App, Dialog, L, Mouse, Pane, query_fixture, ui};
use crate::{Capture, editor::Editor};
use crossterm::{
    event::{self, EnableBracketedPaste, EnableMouseCapture, Event, KeyCode, KeyModifiers},
    execute,
};
use ratatui::{DefaultTerminal, layout::Rect, style::Stylize, widgets::Paragraph};
use std::io::{self, IsTerminal};

const FIRST: &str = "SELECT 907 AS Chosen;";
const GRID: &str = "Erik\tEk\nSara\tDahl";

// Accept only the requested control. Stray clicks must never open a file,
// access the clipboard or approve a script. None means resize and inspect.
fn step(
    terminal: &mut DefaultTerminal,
    app: &mut App,
    prompt: &str,
    expected: Option<Action>,
) -> io::Result<()> {
    let original = terminal.size()?;
    let mut pressed = false;
    loop {
        let mut resized = false;
        terminal.draw(|frame| {
            ui::draw(frame, app);
            if !app.too_small {
                let area = frame.area();
                // The synthetic profile exercises the live dialog, but the
                // guide never connects. Replace the normal connection label.
                let full_height_dialog =
                    matches!(&app.dialog, Some(Dialog::Approve(r)) if r.snapshot.selection.is_none());
                if app.live() && !full_height_dialog {
                    frame.render_widget(
                        Paragraph::new("radverk · OFFLINE   ").cyan(),
                        Rect::new(area.width - 21, area.height - 2, 20, 1),
                    );
                }
                // Results hides the sidebar below 100 columns. Keep the
                // next four drag targets visible and leave room for each.
                let wide = area.width >= 100 && area.height >= 30;
                resized = expected.is_none() && area.as_size() != original
                    && (app.focus != Pane::Results || wide);
                let hint = if matches!(expected, Some(Action::Resize(_))) && !wide {
                    "Resize to at least 100 x 30"
                } else if resized {
                    "Check selection, then Enter"
                } else {
                    prompt
                };
                // Compare itself is on the last line of the footer.
                let offset = if expected == Some(Action::CompareData) { 2 } else { 1 };
                frame.render_widget(
                    Paragraph::new(format!(" OFFLINE | {hint} | Esc exits"))
                        .black()
                        .on_cyan(),
                    Rect::new(0, area.height - offset, area.width, 1),
                );
            }
        })?;
        match event::read()? {
            Event::Key(k)
                if matches!(k.code, KeyCode::Esc | KeyCode::Char('q'))
                    || (k.code == KeyCode::Char('c')
                        && k.modifiers.contains(KeyModifiers::CONTROL)) =>
            {
                return Err(io::Error::other("Mouse check cancelled"));
            }
            Event::Key(k) if resized && k.code == KeyCode::Enter => return Ok(()),
            e @ Event::Resize(..) => app.input(e),
            Event::Mouse(m) if !app.too_small || (pressed && m.kind == Mouse::Up(L)) => {
                match m.kind {
                    Mouse::Down(L) if expected.is_some() && !pressed => {
                        if app.hit(m.column, m.row).map(|(_, a)| a) != expected {
                            continue;
                        }
                        pressed = true;
                    }
                    Mouse::Drag(L) | Mouse::Up(L) if pressed => {}
                    _ => continue,
                }
                app.input(Event::Mouse(m));
                if m.kind == Mouse::Up(L) {
                    return Ok(());
                }
            }
            _ => {}
        }
    }
}

fn review(app: &App, sql: &str, selection: Option<(usize, usize)>) {
    let Some(Dialog::Approve(r)) = &app.dialog else {
        panic!("Expected a PROD confirmation");
    };
    assert_eq!(
        r.snapshot.target,
        "PROD · fixture · 127.0.0.1:1433 / radverk_test"
    );
    assert_eq!(r.snapshot.sql, sql);
    assert_eq!(r.snapshot.selection, selection);
    assert!(app.tab().query.session.is_none());
}

fn layout_steps(t: &mut DefaultTerminal, app: &mut App) -> io::Result<()> {
    use crate::layout::Split::*;
    for (split, hint) in [
        (
            Sidebar,
            "3/23 Drag the right edge of Objects a little right",
        ),
        (Query, "4/23 Drag the bottom edge of Query down"),
        (
            Connections,
            "5/23 Drag the bottom edge of Connections down one row",
        ),
        (Queries, "6/23 Drag the Queries title up"),
    ] {
        loop {
            let before = app.splits;
            step(t, app, hint, Some(Action::Resize(split)))?;
            if app.splits != before {
                break;
            }
        }
    }
    app.focus(Pane::Results);
    let sizes = app.splits;
    step(t, app, "7/23 Click Maximize", Some(Action::Maximize))?;
    assert!(app.maximized && app.focus == Pane::Results);
    step(
        t,
        app,
        "8/23 Check Results only, click Restore",
        Some(Action::Maximize),
    )?;
    assert!(!app.maximized && sizes == app.splits);
    assert_eq!(app.tab().grid.copy().as_deref(), Some(GRID));
    Ok(())
}

fn compare_steps(t: &mut DefaultTerminal) -> io::Result<()> {
    use super::compare::{grid, pair};
    use crate::{compare::Command, grid::Value::Number};
    let result = |qty| grid(&["Id", "Qty"], vec![vec![Number(1), Number(qty)]]);
    let mut app = pair(result(7), result(9));
    app.sources[0].login = |_| Err("Offline mouse check".into());
    step(
        t,
        &mut app,
        "9/23 Click Compare below",
        Some(Action::CompareData),
    )?;
    step(t, &mut app, "10/23 Click Enter Keys", Some(Action::Confirm))?;
    step(
        t,
        &mut app,
        "11/23 Check Id, click Enter Compare",
        Some(Action::Confirm),
    )?;
    super::settle(&mut app);
    let Some(Dialog::Compare(panel)) = &app.dialog else {
        panic!("Missing comparison")
    };
    assert_eq!(panel.report.as_ref().unwrap().stats.changed, 1);
    step(
        t,
        &mut app,
        "12/23 Click the changed row Id=1",
        Some(Action::CompareCommand(Command::Select(0))),
    )?;
    super::settle(&mut app);
    assert!(matches!(&app.dialog, Some(Dialog::Compare(panel)) if panel.detail.is_some()));
    step(
        t,
        &mut app,
        "13/23 Check 7 and 9, click q Close",
        Some(Action::Dismiss),
    )?;
    assert!(app.dialog.is_none() && app.tab().query.session.is_none());
    Ok(())
}

fn script_steps(t: &mut DefaultTerminal) -> io::Result<()> {
    use radverk::db::{Kind, Object, script::Script};
    let mut app = query_fixture("PROD");
    app.sources[0].login = |_| Err("Offline mouse check".into());
    app.sources[0].install(
        vec![Object {
            schema: "dbo".into(),
            name: "Report".into(),
            kind: Kind::Procedure,
            columns: vec![],
        }]
        .into(),
    );
    app.focus(Pane::Objects);
    app.table = 1;
    step(t, &mut app, "14/23 Click Script as", Some(Action::Scripts))?;
    step(
        t,
        &mut app,
        "15/23 Click DROP to open a script",
        Some(Action::Generate(Script::Drop)),
    )?;
    // Replace only the metadata response. Use the normal tab-opening path.
    let Some(Dialog::Scripts(menu)) = &mut app.dialog else {
        panic!("Missing script menu")
    };
    assert_eq!(menu.action, Some(Script::Drop));
    const DROP: &str = "DROP PROCEDURE [dbo].[Report];";
    menu.job = Some(crate::workspace::start(|| {
        Ok(radverk::db::script::Generated::Sql(DROP.into()))
    }));
    super::settle(&mut app);
    assert_eq!(app.tabs.len(), 2);
    assert_eq!(app.tab().editor.text(), DROP);
    assert!(app.history.is_empty() && app.tabs.iter().all(|tab| tab.query.session.is_none()));
    step(
        t,
        &mut app,
        "16/23 Check new tab, click DROP in the editor",
        Some(Action::Editor),
    )?;
    assert!(app.editing && app.tab().query.session.is_none());
    Ok(())
}

#[test]
#[ignore = "interactive mouse check in Rex"]
fn guided() -> io::Result<()> {
    use Action::{Cell, Confirm, Dismiss, Run, ScrollReview};
    assert!(io::stdin().is_terminal() && io::stdout().is_terminal());
    let sizes = ratatui::run(|t| -> io::Result<_> {
        let _capture = Capture;
        execute!(io::stdout(), EnableMouseCapture, EnableBracketedPaste)?;
        let mut app = App::new();
        app.active().grid.detail = false;
        loop {
            app.focus(Pane::Connections);
            app.last_click = None;
            step(t, &mut app, "1/23 Drag from Erik to Dahl", Some(Cell(0, 1)))?;
            if app.tab().grid.copy().as_deref() == Some(GRID) {
                break;
            }
        }
        let initial = t.size()?;
        step(t, &mut app, "2/23 Resize to at least 100 x 30", None)?;
        assert_eq!(app.focus, Pane::Results);
        assert_eq!(app.tab().grid.copy().as_deref(), Some(GRID));

        let wide = t.size()?;
        layout_steps(t, &mut app)?;
        compare_steps(t)?;
        script_steps(t)?;

        let mut app = query_fixture("PROD");
        app.sources[0].login = |_| Err("Offline mouse check".into());
        let script = format!("{FIRST}\n{}SELECT 908 AS Tail;", "-- review\n".repeat(300));
        app.active().editor = Editor::new(&script);
        app.focus(Pane::Connections);
        step(t, &mut app, "17/23 Click Run", Some(Run))?;
        review(&app, &script, None);
        step(
            t,
            &mut app,
            "18/23 Check target and script, click End",
            Some(ScrollReview(isize::MAX)),
        )?;
        review(&app, &script, None);
        step(
            t,
            &mut app,
            "19/23 Check 908 and target, click Cancel",
            Some(Dismiss),
        )?;
        assert!(app.dialog.is_none() && app.tab().query.session.is_none());
        loop {
            app.focus(Pane::Connections);
            step(
                t,
                &mut app,
                "20/23 Drag from first S to just past the semicolon",
                Some(Action::Editor),
            )?;
            if app.tab().editor.selected().as_deref() == Some(FIRST) {
                break;
            }
        }
        step(
            t,
            &mut app,
            "21/23 Resize the window (at least 80 x 24)",
            None,
        )?;
        assert!(app.editing && app.focus == Pane::Editor);
        assert_eq!(app.tab().editor.selected().as_deref(), Some(FIRST));
        step(t, &mut app, "22/23 Click Run selection", Some(Run))?;
        review(&app, FIRST, Some((1, 1)));
        step(
            t,
            &mut app,
            "23/23 Check only 907, click Run SQL",
            Some(Confirm),
        )?;
        assert!(app.dialog.is_none() && app.tab().query.run.is_some());
        assert_eq!(app.tab().last_sql, FIRST);
        Ok([initial, wide, t.size()?])
    })?;
    println!(
        "Windows: {}",
        sizes
            .map(|s| format!("{}x{}", s.width, s.height))
            .join(" -> ")
    );
    Ok(())
}
