use super::*;
use crate::{
    provision::{Activity, State},
    workspace::Databases,
};
use radverk::db::provision::progress::{Kind, Progress, Update};
use std::sync::mpsc;

fn fixture() -> (App, Progress) {
    let mut app = query_fixture("LOCAL");
    app.sources[0].login = |_| Err("Offline".into());
    app.databases = Some(Databases {
        entries: vec![],
        status: "",
        job: None,
    });
    app.act(ImportBacpac);
    let Some(Dialog::Database(form)) = &mut app.dialog else {
        panic!()
    };
    form.name = "sample_import".into();
    let mut log = Activity::new("Starting import…");
    log.start -= Duration::from_secs(923);
    log.entries[0].at = log.start;
    form.activity = Some(log);
    form.show_activity = true;
    let (tx, updates) = mpsc::sync_channel(500);
    form.state = State::Running {
        job: None,
        stop: Default::default(),
        updates,
    };
    tx.send(Update::new(Kind::Phase, "Importing schema and data…"))
        .unwrap();
    (app, tx)
}

fn send(tx: &Progress, n: usize) {
    tx.send(Update::new(
        Kind::Completed,
        format!("Process table · dbo.Sample{n:03}"),
    ))
    .unwrap();
}

#[test]
fn follows_then_preserves_position_through_resize_and_finish() {
    let (mut app, tx) = fixture();
    for i in 1..=30 {
        send(&tx, i);
    }
    app.tick();
    let screen = paint(&mut app, 80, 24);
    assert!(
        screen.contains("15m 23s") && screen.contains("Sample030") && screen.contains("● LIVE")
    );
    mouse(&mut app, Mouse::ScrollUp, 15, 13);
    send(&tx, 31);
    app.tick();
    let screen = paint(&mut app, 80, 24);
    assert!(
        screen.contains("Paused") && screen.contains("Sample028") && !screen.contains("Sample029")
    );
    key(&mut app, Home);
    assert!(paint(&mut app, 120, 34).contains("00:00:00"));
    click(&mut app, ScrollActivity(isize::MAX));
    assert!(paint(&mut app, 120, 34).contains("Sample031"));
    key(&mut app, PageUp);
    assert!(!paint(&mut app, 120, 34).contains("Sample031"));
    key(&mut app, End);
    key(&mut app, F(6));
    key(&mut app, F(6));
    let Some(Dialog::Database(form)) = &mut app.dialog else {
        panic!()
    };
    let State::Running { job, stop, .. } = &mut form.state else {
        panic!()
    };
    assert!(stop.is_cancelled());
    let (done, rx) = mpsc::channel();
    *job = Some(rx);
    send(&tx, 32);
    done.send(Err("Outcome unknown.".into())).unwrap();
    app.tick();
    let screen = paint(&mut app, 80, 24);
    assert!(
        screen.contains("Outcome unknown.")
            && screen.contains("Sample032")
            && screen.contains("Enter  Close")
    );
    assert_eq!(screen.matches("Cancellation requested").count(), 1);
    key(&mut app, Home);
    assert!(paint(&mut app, 80, 24).contains("Starting import"));
    key(&mut app, Enter);
    assert!(app.dialog.is_none());
}

#[test]
fn rolling_buffer_keeps_the_same_first_visible_event_until_evicted() {
    let mut log = Activity::new("Testing");
    log.page = 10;
    for i in 1..500 {
        log.push(Update::new(Kind::Info, i.to_string()));
    }
    log.scroll(-5);
    for i in 500..600 {
        log.push(Update::new(Kind::Info, i.to_string()));
    }
    assert_eq!(log.entries.len(), 500);
    assert_eq!(log.entries[log.top()].text, "485");
    log.scroll(isize::MAX);
    assert_eq!(log.entries[log.top()].text, "590");
    log.finish(Ok(()));
    let elapsed = log.seconds();
    log.start -= Duration::from_secs(60);
    assert_eq!(elapsed, log.seconds());
}

#[test]
fn compare_keeps_report_and_activity_independently_scrollable() {
    let (mut app, _) = fixture();
    let Some(Dialog::Database(form)) = &mut app.dialog else {
        panic!()
    };
    form.operation = crate::provision::Operation::Compare;
    let State::Running { job, .. } = &mut form.state else {
        panic!()
    };
    *job = Some(crate::workspace::start(|| {
        Ok(crate::provision::Output::Report(
            crate::document::Document::plain("Differences: 1", 65, crate::document::Format::Value),
        ))
    }));
    settle(&mut app);
    assert!(paint(&mut app, 80, 24).contains("Differences: 1"));
    click(&mut app, ToggleActivity);
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("Finished") && screen.contains("Comparison complete"));
    key(&mut app, Tab);
    assert!(paint(&mut app, 80, 24).contains("Differences: 1"));
}

#[test]
#[ignore = "Rex replay with synthetic progress and no SQL connection"]
fn interactive() {
    let (mut app, tx) = fixture();
    let Some(Dialog::Database(form)) = &mut app.dialog else {
        panic!()
    };
    let State::Running { job, stop, .. } = &mut form.state else {
        panic!()
    };
    let cancel = stop.clone();
    *job = Some(crate::workspace::start(move || {
        for i in 1..=300 {
            if cancel.is_cancelled() {
                return Err("Import cancelled. Check for a partially created database.".into());
            }
            send(&tx, i);
            std::thread::sleep(Duration::from_millis(100));
        }
        Ok(crate::provision::Output::Done)
    }));
    crate::run_ui(app).unwrap();
}

#[test]
fn overlapping_steps_keep_independent_times_across_log_rollover() {
    let mut log = Activity::new("Reading");
    let mut event = |kind, label: &str, millis| {
        let mut entry = Update::new(kind, label);
        entry.at = log.start + Duration::from_millis(millis);
        log.push(entry);
    };
    event(Kind::Started, "Update database", 500);
    for _ in 0..501 {
        event(Kind::Info, "Create table", 800);
    }
    event(Kind::Started, "Process table · dbo.A", 1000);
    event(Kind::Started, "Process table · dbo.B", 1100);
    event(Kind::Completed, "Process table · dbo.A", 1123);
    assert_eq!(
        log.entries.back().unwrap().duration,
        Some(Duration::from_millis(123))
    );
    assert_eq!(log.current().0, "Process table · dbo.B");
    let mut done = Update::new(Kind::Completed, "Update database");
    done.at = log.start + Duration::from_secs(5);
    log.push(done);
    assert_eq!(
        log.entries.back().unwrap().duration,
        Some(Duration::from_millis(4500))
    );
}

#[test]
fn quiet_import_preserves_log_position_and_expires_sql_samples() {
    let (mut app, tx) = fixture();
    let mut step = Update::new(Kind::Started, "Update database");
    step.at -= Duration::from_secs(99);
    let mut done = Update::new(Kind::Completed, "Import data");
    done.at -= Duration::from_secs(94);
    tx.send(step).unwrap();
    tx.send(done).unwrap();
    app.tick();
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("Log position 4 / 4") && screen.contains("Last event 1m 34s ago"));
    assert!(screen.contains("SQL Server · Unavailable") && screen.contains("1m 39s"));
    tx.send(Update::new(Kind::Server, "Alter table · Lock wait"))
        .unwrap();
    app.tick();
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("Log position 4 / 4") && screen.contains("Alter table · Lock wait"));
    let mut stale = Update::new(Kind::Server, "Select · No wait");
    stale.at -= Duration::from_secs(6);
    tx.send(stale).unwrap();
    app.tick();
    assert!(paint(&mut app, 80, 24).contains("SQL Server · Unavailable"));
    tx.send(Update::new(Kind::Completed, "Update database"))
        .unwrap();
    app.tick();
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("Log position 5 / 5") && !screen.contains("Last event"));
    assert!(
        screen
            .lines()
            .any(|row| row.contains("✓ Update database") && row.contains("1m 39s"))
    );
}

#[test]
fn minimized_import_preserves_cancel_and_partial_outcome_on_its_original_target() {
    let (mut app, tx) = fixture();
    let (done, rx) = mpsc::channel();
    let Some(Dialog::Database(form)) = &mut app.dialog else {
        panic!()
    };
    let State::Running { job, stop, .. } = &mut form.state else {
        panic!()
    };
    let token = stop.clone();
    *job = Some(rx);
    paint(&mut app, 80, 24);
    click(&mut app, crate::provision::Command::Minimize);
    assert!(app.dialog.is_none() && app.busy());
    app.act(Editor);
    app.input(Event::Paste("-- local".into()));
    send(&tx, 11);
    app.tick();
    assert!(app.editing && app.dialog.is_none());
    paint(&mut app, 120, 34);
    click(&mut app, ResumeBacpac);
    assert!(paint(&mut app, 80, 24).contains("Sample011"));
    key(&mut app, F(6));
    assert!(token.is_cancelled());
    key(&mut app, Char('m'));
    assert!(app.dialog.is_none());
    send(&tx, 12);
    done.send(Err("Outcome unknown.".into())).unwrap();
    app.tick();
    assert!(app.dialog.is_none());
    app.act(Quit);
    assert!(!app.quit);
    let screen = paint(&mut app, 80, 24);
    assert!(
        screen.contains("Outcome unknown.")
            && screen.contains("Sample012")
            && screen.contains("sample_import"),
        "{screen}"
    );
    let Some(Dialog::Database(form)) = &app.dialog else {
        panic!()
    };
    let report = form.activity.as_ref().unwrap().report();
    assert!(report.contains("Cancellation requested") && report.contains("Outcome unknown."));
    assert!(app.tab().editor.text().contains("-- local"));
}
