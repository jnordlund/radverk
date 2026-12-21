use super::*;

impl Modal for kind::Export {
    type State = String;
    type Screen = ();
    const SCREEN: ScreenKey<Self> = |_, _| ();
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Idle;
    const KEY: Key<Self> = |p, k, scroll| input::text_key(k, scroll, || Some(p));
    const PASTE: Paste<Self> = |p, text| input::paste_text(p, &text);
    const SUBMIT: fn(&mut App, Self::State) = App::check_export;
    const DRAW: Draw<Self> = |p, ui, app, r| {
        let message = Message::export(app, p);
        ui.message(r, &mut app.dialog_scroll, message);
    };
}

impl Modal for kind::Checking {
    type State = Option<crate::workspace::Job<radverk::export::Destination>>;
    type Screen = ();
    const SCREEN: ScreenKey<Self> = |_, _| ();
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::AfterTabs(|_| true, App::poll_destination);
    const KEY: Key<Self> = |_, k, _| (k.code == crossterm::event::KeyCode::Esc).then_some(Dismiss);
    const PASTE: Paste<Self> = |_, _| {};
    const DRAW: Draw<Self> = |_, ui, app, r| {
        let message = Message::checking();
        ui.message(r, &mut app.dialog_scroll, message);
    };
}

impl Modal for kind::Overwrite {
    type State = radverk::export::Destination;
    type Screen = ();
    const SCREEN: ScreenKey<Self> = |_, _| ();
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Idle;
    const KEY: Key<Self> = |_, k, scroll| input::confirmation_key(k, scroll);
    const PASTE: Paste<Self> = |_, _| {};
    const SUBMIT: fn(&mut App, Self::State) = App::save_export;
    const DRAW: Draw<Self> = |p, ui, app, r| {
        let message = Message::overwrite(app, p);
        ui.message(r, &mut app.dialog_scroll, message);
    };
}

impl Modal for kind::Path {
    type State = (bool, String);
    type Screen = bool;
    const SCREEN: ScreenKey<Self> = |p, _| p.0;
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Idle;
    const KEY: Key<Self> = |p, k, scroll| input::text_key(k, scroll, || Some(&mut p.1));
    const PASTE: Paste<Self> = |p, text| input::paste_text(&mut p.1, &text);
    const SUBMIT: fn(&mut App, Self::State) = |app, (save, path)| app.submit_path(save, path);
    const DRAW: Draw<Self> = |p, ui, app, r| {
        let message = Message::path(p.0, &p.1);
        ui.message(r, &mut app.dialog_scroll, message);
    };
}

impl Modal for kind::Discard {
    type State = bool;
    type Screen = bool;
    const SCREEN: ScreenKey<Self> = |quit, _| *quit;
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Idle;
    const KEY: Key<Self> = |_, k, scroll| input::confirmation_key(k, scroll);
    const PASTE: Paste<Self> = |_, _| {};
    const SUBMIT: fn(&mut App, Self::State) = App::close;
    const DRAW: Draw<Self> = |p, ui, app, r| {
        let message = Message::discard(app, *p);
        ui.message(r, &mut app.dialog_scroll, message);
    };
}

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
            format!("Path    {s}▏\n\n~/ starts in your home folder. Ctrl+U clears the path."),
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
