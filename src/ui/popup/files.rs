use super::*;

impl Modal for kind::Export {
    type State = input::PathInput;
    type Screen = bool;
    const SCREEN: ScreenKey<Self> = |p, _| p.rejected;
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Idle;
    const KEY: Key<Self> = |p, k, s| {
        if k.code == crossterm::event::KeyCode::F(2) {
            Some(ToggleExportScope)
        } else {
            p.key(k, s)
        }
    };
    const PASTE: Paste<Self> = input::PathInput::paste;
    const ACTION: Actions<Self::State> = Actions::Workspace(|app, a| {
        if a == ToggleExportScope {
            if !app.tab().grid.visible.is_empty() {
                app.export_selection ^= true;
            }
        } else if !(a == Confirm && matches!(&app.dialog,Some(Dialog::Export(p)) if p.rejected)) {
            app.prompt_action(a);
        }
    });
    const SUBMIT: fn(&mut App, Self::State) = |app, p| app.check_export(p.value);
    const DRAW: Draw<Self> = |p, ui, app, r| {
        let message = Message::export(app, p);
        ui.message(r, &mut app.dialog_scroll, message);
        if !app.tab().grid.visible.is_empty() {
            ui.button(
                (r.width - 72) / 2,
                r.bottom() - 1,
                if app.export_selection {
                    " F2 All visible "
                } else {
                    " F2 Selection only "
                },
                ink(CYAN),
                ToggleExportScope,
            );
        }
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

impl Message {
    fn with_path_warning(mut self, path: &input::PathInput) -> Self {
        if path.rejected {
            self.title = " Paste rejected · Remove tabs, line breaks or other control characters ";
            self.color = RED;
            self.action = "";
        }
        self
    }

    fn export(app: &App, path: &input::PathInput) -> Self {
        Self::new(
            " Export result ",
            format!(
                "{}\n\nPath    {}▏\n\nUse .csv, .json or .xlsx. ~/ starts in your home folder.",
                app.export_scope(),
                path.value
            ),
            " Enter  Export ",
            if app.tab().grid.partial { GOLD } else { CYAN },
        )
        .with_path_warning(path)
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
}
