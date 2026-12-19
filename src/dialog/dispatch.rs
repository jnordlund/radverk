use super::Dialog;
use crate::app::{
    Action::{self, *},
    App,
};

impl App {
    // An open dialog owns the action even if it ignores it. Only an explicit
    // handoff (e.g. a Help button) can dispatch to the workspace underneath.
    pub(crate) fn dispatch_dialog(&mut self, action: Action) -> bool {
        let Some(dialog) = &mut self.dialog else {
            return false;
        };

        // All panels using the SQL review widget share its navigation and
        // approval rules, even when the panel owns the rest of its actions.
        if let Some(review) = dialog.review() {
            match action {
                ScrollReview(delta) => {
                    review.top = review.top.saturating_add_signed(delta);
                    return true;
                }
                Confirm if !review.allows_approval() => return true,
                _ => {}
            }
        }

        match dialog {
            Dialog::ChangePassword(_) => self.change_action(action),
            Dialog::Layout(_) => self.layout_action(action),
            Dialog::Profiles(_) => self.profile_action(action),
            Dialog::Columns(_) => self.column_action(action),
            Dialog::Compare(_) => self.compare_action(action),
            Dialog::History(_) => self.history_action(action),
            Dialog::Objects(_) => self.object_search_action(action),
            Dialog::Palette(_) => self.palette_action(action),
            Dialog::QuickMenu(_) => self.quick_menu_action(action),
            Dialog::Library(_) => self.library_action(action),
            Dialog::Profiler(_) => self.profiler_action(action),
            Dialog::Database(_) => self.database_action(action),
            Dialog::Docker(_) => {
                if let DockerCommand(cmd) = action {
                    self.docker_action(cmd);
                }
            }
            Dialog::Project => {
                if let ProjectCommand(cmd) = action {
                    self.project_action(cmd);
                }
            }
            Dialog::NewCsv(_) => {
                if let CsvCommand(cmd) = action {
                    self.csv_action(cmd);
                }
            }
            Dialog::Designer(_) => {
                if let DesignCommand(cmd) = action {
                    self.design_action(cmd);
                }
            }
            Dialog::Schema(panel) => {
                if let SchemaCommand(cmd) = action
                    && panel.command(cmd)
                {
                    self.dialog = None;
                }
            }
            Dialog::Store(panel) => {
                if let StoreCommand(cmd) = action
                    && panel.command(cmd)
                {
                    self.dialog = None;
                }
            }
            Dialog::Plan(panel) => {
                if let PlanCommand(cmd) = action
                    && panel.command(cmd, &self.tabs, &self.sources, self.current)
                {
                    self.dialog = None;
                }
            }
            _ => self.shared_dialog_action(action),
        }
        true
    }

    fn shared_dialog_action(&mut self, action: Action) {
        let Some(dialog) = &mut self.dialog else {
            return;
        };
        match (dialog, action) {
            (Dialog::Help(panel), Shortcuts(cmd)) => panel.apply(cmd),
            (
                Dialog::Help(_),
                Open | OpenXel | Docker | Project | Save | SaveAs | Quit | History | Export
                | Library | Profiles,
            ) => {
                self.dialog = None;
                self.act(action);
            }
            (Dialog::Transactions, ReviewTransaction(tx)) => self.review_transaction(tx),
            (Dialog::Tools(_), EditorCommand(cmd)) => self.editor_command(cmd),
            (Dialog::Relations(_), RelationCommand(cmd)) => self.relation_command(cmd),
            (Dialog::Server(_), RuleCommand(cmd)) => self.rule_command(cmd),
            (Dialog::Scripts(_), Generate(script)) => self.generate_script(script),
            (Dialog::Insert(form), RowCommand(cmd)) => form.command(cmd),
            (Dialog::Cell(draft), RowCommand(cmd)) => draft.command(cmd),
            (Dialog::Metadata(panel), Clear) => {
                panel.filter.clear();
                panel.top = 0;
            }
            (Dialog::Metadata(panel), ScrollMetadata(delta)) => {
                panel.top = panel.top.saturating_add_signed(delta);
            }
            (_, Dismiss) => self.dialog = None,
            (_, Confirm) => self.confirm_dialog(),
            _ => {}
        }
    }

    fn confirm_dialog(&mut self) {
        let Some(dialog) = self.dialog.take() else {
            return;
        };
        match dialog {
            #[cfg(target_os = "linux")]
            Dialog::Password(prompt) => self.accept_password(prompt),
            Dialog::Transactions
            | Dialog::Summary(..)
            | Dialog::Quick(_)
            | Dialog::Sqlcmd(_)
            | Dialog::Syntax(_)
            | Dialog::SqlcmdError(_)
            | Dialog::Sql(_)
            | Dialog::Tools(_)
            | Dialog::Help(_)
            | Dialog::Checking(_)
            | Dialog::Metadata(_)
            | Dialog::Scripts(_) => {}
            Dialog::Export(path) => self.check_export(path),
            Dialog::Overwrite(dest) => self.save_export(dest),
            Dialog::Path(save, path) => self.submit_path(save, path),
            Dialog::FindDatabase(name) => self.find_database(&name),
            Dialog::Relations(p) => self.follow(p),
            Dialog::Server(d) => self.apply_rule(d, crate::browse::Change::Save),
            Dialog::Filter(s) => {
                self.active().grid.filter = s;
                self.active().grid.refresh()
            }
            Dialog::PreparingDelete(_) => {}
            Dialog::Insert(form) => self.review_insert(form),
            Dialog::Csv(form) => self.prepare_csv(form),
            Dialog::RowWrite(review) => self.write_row(*review),
            Dialog::Cell(draft) => self.review_cell(draft),
            Dialog::Write(review) => self.write_cell(*review),
            Dialog::Approve(review) => self.approve(*review),
            Dialog::Prod(sql) => self.execute_demo(sql),
            Dialog::Discard(quit) => self.close(quit),

            // These panels handle their own confirmations.
            Dialog::Agents
            | Dialog::Layout(_)
            | Dialog::ChangePassword(_)
            | Dialog::Columns(_)
            | Dialog::Compare(_)
            | Dialog::Profiles(_)
            | Dialog::History(_)
            | Dialog::Profiler(_)
            | Dialog::Database(_)
            | Dialog::Docker(_)
            | Dialog::Project
            | Dialog::NewCsv(_)
            | Dialog::Designer(_)
            | Dialog::Schema(_)
            | Dialog::Store(_)
            | Dialog::Plan(_)
            | Dialog::QuickMenu(_)
            | Dialog::Library(_)
            | Dialog::Objects(_)
            | Dialog::Palette(_) => self.dialog = Some(dialog),
        }
    }
}
