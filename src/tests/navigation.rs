use super::*;

#[test]
#[ignore = "local latency measurement"]
fn input_to_buffer_latency() {
    let mut a = App::new();
    a.act(Switch(2));
    a.act(Focus(Pane::Results));
    a.act(Run);
    let mut t = Terminal::new(TestBackend::new(160, 46)).unwrap();
    let mut samples = vec![];
    std::thread::sleep(Duration::from_millis(100));
    for i in 0..70 {
        let now = Instant::now();
        key(&mut a, Char(if i % 2 == 0 { '+' } else { '-' }));
        a.tick();
        t.draw(|f| ui::draw(f, &mut a)).unwrap();
        samples.push(now.elapsed());
    }
    samples.sort();
    println!(
        "Input to TestBackend, 160x46, n=70, p95 {:?}, {} rows received",
        samples[66],
        a.tab().grid.rows.len()
    );
    key(&mut a, F(6));
    assert!(!a.busy());
}

#[test]
fn double_click_follows_a_table_when_another_branch_collapses() {
    let mut a = App::new();
    paint(&mut a, 120, 34);
    let at = find(&a, Table(3));
    click(&mut a, Table(3));
    paint(&mut a, 120, 34);
    assert_ne!(find(&a, Table(3)).y, at.y);
    mouse(&mut a, Mouse::Down(L), at.x, at.y);
    assert_eq!(a.tab().name, "Wide");
    assert_eq!(a.tab().grid.cols.len(), 50);
}

#[test]
#[ignore = "manual timing on a fixed demo without worker or network variability"]
fn navigation_render_distribution() {
    let mut measurements = Vec::new();
    for run in 0..33 {
        let mut app = App::new();
        app.focus(Pane::Results);
        app.active().ms = 12;
        let mut terminal = Terminal::new(TestBackend::new(120, 34)).unwrap();
        terminal.draw(|frame| ui::draw(frame, &mut app)).unwrap();
        for n in 0..200 {
            let start = Instant::now();
            key(&mut app, if n % 2 == 0 { Down } else { Up });
            terminal.draw(|frame| ui::draw(frame, &mut app)).unwrap();
            if run >= 3 {
                measurements.push(start.elapsed());
            }
        }
        assert_eq!(app.tab().grid.copy().unwrap(), "Sara");
    }
    measurements.sort_unstable();
    println!(
        "120x34 input to TestBackend, 30 x 200, median {:?}, p95 {:?}",
        measurements[2999], measurements[5699]
    );
}
