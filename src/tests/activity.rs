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
