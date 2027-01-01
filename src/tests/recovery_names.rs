use super::*;
use crate::recovery::Draft;
use std::path::PathBuf;

fn drafts(files: impl IntoIterator<Item = Option<PathBuf>>) -> App {
    let mut app = query_fixture("DEV");
    for (index, file) in files.into_iter().enumerate() {
        app.recovery.store.copies.push((
            PathBuf::from(format!("{index}.json")),
            Draft {
                profile: app.sources[0].profile.id.clone(),
                database: "radverk_test".into(),
                file,
                sql: format!("SELECT {index} AS DraftText"),
                time: "2026-12-31T12:34:56.123456789+00:00".into(),
                position: [0; 4],
            },
        ));
    }
    app.review_recovery();
    settle(&mut app);
    app
}

#[test]
fn recovery_names_and_parent_directories_survive_a_long_shared_path() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("shared-folder/".repeat(12));
    let mut app = drafts([
        Some(root.join("north/payment-alpha.sql")),
        Some(root.join("north/payment-beta.sql")),
        Some(root.join("south/payment-beta.sql")),
    ]);
    for (w, h) in [(80, 24), (180, 46)] {
        let screen = paint(&mut app, w, h);
        assert!(screen.contains("payment-alpha.sql"), "{screen}");
        assert_eq!(screen.matches("payment-beta.sql").count(), 2, "{screen}");
        assert!(
            screen.contains("/north") && screen.contains("/south"),
            "{screen}"
        );
        assert!(screen.contains("fixture / radverk_test"), "{screen}");
        assert!(screen.contains("Enter Full path"), "{screen}");
    }
    key(&mut app, Enter);
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("Source path") && screen.contains("Enter SQL"));
    assert!(!screen.contains("DraftText"));
    assert!(screen.matches("shared-folder").count() >= 9);
    click(&mut app, Confirm);
    assert!(paint(&mut app, 80, 24).contains("DraftText"));
}

#[test]
fn recovery_full_path_scrolls_and_is_reset_on_selection_change() {
    // Keep wrapping independent of the test runner's temporary directory.
    let path = PathBuf::from("/synthetic")
        .join("deep/".repeat(230))
        .join("final/long.sql");
    let mut app = drafts([Some(path), None]);
    key(&mut app, Char('d'));
    assert!(paint(&mut app, 80, 24).contains("Confirm deletion"));
    key(&mut app, Enter);
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("PgUp/PgDn Scroll"));
    assert!(!screen.contains("final/long.sql"));
    assert!(!screen.contains("Confirm deletion"));
    for _ in 0..24 {
        key(&mut app, PageDown);
    }
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("final/long.sql"), "{screen}");
    key(&mut app, Down);
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("Untitled") && screen.contains("SELECT 1 AS DraftText"));
    assert!(!screen.contains("Source path") && !screen.contains("Enter Full path"));
    key(&mut app, Up);
    settle(&mut app);
    assert!(paint(&mut app, 80, 24).contains("SELECT 0 AS DraftText"));
    assert_eq!(app.recovery.store.copies.len(), 2);
}

#[test]
fn long_unicode_filenames_retain_their_distinct_suffixes() {
    let root = tempfile::tempdir().unwrap();
    let prefix = "日本語-".repeat(15);
    let mut app = drafts(
        ["north", "south"].map(|area| Some(root.path().join(format!("{prefix}{area}.sql")))),
    );
    let screen = paint(&mut app, 80, 24);
    assert!(
        screen.contains("north.sql") && screen.contains("south.sql"),
        "{screen}"
    );
    assert!(screen.contains("Enter Full path"));
}
