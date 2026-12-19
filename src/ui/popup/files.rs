use super::*;

impl Message {
    pub(super) fn export(app: &App, path: &str) -> Self {
        Self::new(
            " Export result ",
            format!(
                "{}\n\nPath    {path}▏\n\nUse .csv, .json or .xlsx. ~/ starts in your home folder.",
                app.export_scope()
            ),
            " Enter  Export ",
            if app.tab().grid.partial { GOLD } else { CYAN },
        )
    }

    pub(super) fn checking() -> Self {
        Self::new(
            " Export result ",
            "Checking destination…".into(),
            " Cancel ",
            CYAN,
        )
    }

    pub(super) fn overwrite(app: &App, dest: &radverk::export::Destination) -> Self {
        Self::new(
            " Replace existing file? ",
            format!(
                "{}\n\n{}\n\nThis will replace the file. Enter or Esc cancels.",
                app.export_scope(),
                dest.path.display()
            ),
            " y  Replace ",
            RED,
        )
    }

    pub(super) fn path(save: bool, s: &str) -> Self {
        Self::new(
            if save {
                " Save SQL as "
            } else {
                " Open UTF-8 SQL or .sqlproj "
            },
            format!("Path    {s}▏\n\nCtrl+U clears the path."),
            if save {
                " Enter  Save "
            } else {
                " Enter  Open "
            },
            CYAN,
        )
    }

    pub(super) fn discard(app: &App, quit: bool) -> Self {
        if app.tab().query.transaction || quit && app.tabs.iter().any(|t| t.query.transaction) {
            return Self::new(
                " Open transaction ",
                format!(
                    "{} will disconnect sessions with open transactions and discard unsaved changes. Review COMMIT or ROLLBACK first.",
                    if quit { "Quitting" } else { "Closing this tab" }
                ),
                " y  Disconnect ",
                RED,
            );
        }
        Self::new(
            " Discard unsaved SQL? ",
            if quit {
                "Quit and lose all edits?"
            } else {
                "Close this tab and lose its edits?"
            }
            .into(),
            " Y  Discard ",
            GOLD,
        )
    }
}
