//! Deterministic demo frames. Regeneration is a separate, ignored test and only
//! writes candidates under target. Review changes before replacing references.
use super::*;
use sha2::{Digest, Sha256};
use std::fmt::Write;

fn frames() -> (String, String) {
    let mut report = String::new();
    let mut images = String::new();
    for (w, h) in [
        (80, 24),
        (99, 25),
        (99, 30),
        (100, 24),
        (100, 30),
        (120, 34),
        (132, 40),
        (160, 46),
    ] {
        for view in ["demo", "edit", "layout", "jobs", "light"] {
            let mut a = App::new();
            a.active().ms = 12;
            a.input(Event::Resize(w, h));
            match view {
                "edit" => {
                    a.focus(Pane::Editor);
                    key(&mut a, Enter);
                    a.input(Event::Paste("-- Åäö 漢字".into()));
                }
                "layout" => a.act(Layout),
                "jobs" => a.act(JobsPanel),
                "light" => {
                    use crate::settings::{Command as C, Item};
                    a.act(Settings);
                    if let Some(Dialog::Settings(p)) = &mut a.dialog {
                        p.search = "theme".into();
                    }
                    a.act(Preference(C::Select(Item::Theme)));
                    a.act(Preference(C::Next));
                    assert!(a.light_theme());
                }
                _ => {}
            }
            let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
            t.draw(|f| ui::draw(f, &mut a)).unwrap();
            let mut text = String::new();
            let mut styles = String::new();
            for row in t.backend().buffer().content.chunks_exact(w as usize) {
                for cell in row {
                    text.push_str(cell.symbol());
                    write!(styles, "{:?}|", cell.style()).unwrap();
                }
                text.push('\n');
            }
            let mut hits = String::new();
            for (area, action) in &a.hits {
                assert!(area.right() <= w && area.bottom() <= h);
                writeln!(hits, "{area:?} {action:?}").unwrap();
            }
            let cursor = a.tab().editor.cursor();
            let digest = |data: &str| format!("{:x}", Sha256::digest(data.as_bytes()));
            writeln!(
                report,
                "{w}x{h} {view} {cursor:?} {} {} {}",
                digest(&text),
                digest(&styles),
                digest(&hits)
            )
            .unwrap();
            writeln!(images, "{w}x{h} {view}\n{text}{hits}").unwrap();
        }
    }
    (report, images)
}

#[test]
#[ignore = "write review candidates under target"]
fn export_demo_frames() {
    let (report, images) = frames();
    std::fs::write("target/demo-frames.sha256", report).unwrap();
    std::fs::write("target/demo-frames.txt", images).unwrap();
}

#[test]
fn demo_layout_styles_cursor_and_hit_targets() {
    assert_eq!(frames().0, include_str!("demo-frames.sha256"));
}
