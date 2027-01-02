use super::*;

#[test]
fn stream_limit_and_cancel_are_isolated_by_tab() {
    let mut a = App::new();
    a.act(Switch(2));
    a.act(Run);
    std::thread::sleep(Duration::from_millis(100));
    a.act(Width(4));
    a.act(Cancel);
    assert!(a.tab().job.is_none());
    assert_eq!(a.tab().grid.cols[0].width, 11);
    a.act(Run);
    a.act(Switch(0));
    let start = Instant::now();
    while a.busy() && start.elapsed() < Duration::from_secs(8) {
        a.tick();
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(!a.busy());
    assert_eq!(a.tabs[2].grid.rows.len(), demo::LIMIT);
    assert_eq!(a.tabs[2].status, Status::Partial);
    assert_eq!(a.current, 0);
}

#[test]
fn cancellation_releases_a_full_queue() {
    use std::sync::mpsc::{TrySendError, sync_channel};
    let mut a = App::new();
    let (tx, rx) = sync_channel(1);
    a.active().job = Some(rx);
    tx.try_send(demo::rows(0, 0..1)).unwrap();
    assert!(matches!(tx.try_send(vec![]), Err(TrySendError::Full(_))));
    key(&mut a, F(6));
    assert!(matches!(
        tx.try_send(vec![]),
        Err(TrySendError::Disconnected(_))
    ));
    assert!(!a.busy());
}
