mod catalog;
mod query;
mod results;
mod tabs;
#[cfg(test)]
mod tests;

use super::{
    Action::{self, *},
    App, Dialog, Pane,
};
use radverk::db::execution::Mode;

impl App {
    pub fn act(&mut self, action: impl Into<Action>) {
        self.update_dialog(|app| app.dispatch(action.into()));
    }

    fn dispatch(&mut self, action: Action) {
        self.notice.clear();
        if self.dispatch_dialog(action) {
            return;
        }

        self.dialog_scroll = 0;
        if self.sources.get(self.target).is_some_and(|s| s.retired)
            && matches!(action, New | ListDatabases | Refresh | Target(_) | Open)
        {
            self.act(Profiles);
            return;
        }
        #[cfg(target_os = "linux")]
        if self.live()
            && matches!(action, Refresh | ListDatabases | SessionPassword)
            && self.prompt_password(self.target, Some(action))
        {
            return;
        }
        self.workspace_action(action);
    }

    fn workspace_action(&mut self, action: Action) {
        match action {
            Focus(pane) => self.focus(pane),
            Layout | Maximize | ResetLayout => self.layout_action(action),
            Agents => self.open_agents(),
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            ManageAgent => self.manage_rex(),
            Palette => self.dialog = Some(Dialog::Palette(crate::palette::Panel::new(self))),
            Help => self.dialog = Some(Dialog::Help(crate::help::Panel::new(self))),

            #[cfg(target_os = "linux")]
            SessionPassword => {}
            Connect => self.start_setup(),
            Profiles => {
                self.dialog = Some(Dialog::Profiles(Box::new(crate::profiles::Panel::open())))
            }
            ToggleGroup(i) => self.toggle_group(i),
            Branch(expand) if self.live() => self.branch(expand),
            EditGroup if let Some(path) = &self.connections.group => {
                let mut panel = crate::profiles::Panel::open();
                panel.edit_group = Some(path.clone());
                self.dialog = Some(Dialog::Profiles(Box::new(panel)));
            }
            EditGroup | Branch(_) => {}
            Browse(delta) => self.step_target(delta),
            Target(i) => self.activate_target(i),
            ListDatabases => self.toggle_databases(),
            Refresh => self.refresh_objects(),
            FindObject => self.find_object(),
            MoreColumns => self.next_columns(),
            ScrollObjects(delta) => self.scroll_objects(delta),
            Table(i) => self.select_object(i),
            Preview(i) => self.open_preview(i),
            Scripts => self.scripts(),
            Inspect(section, row) => self.inspect_metadata(section, row),
            CreateDatabase | PublishDacpac | ImportBacpac | ExportBacpac(_) | ExtractDacpac(_)
            | CompareSchema(_) | BackupDatabase(_) | RestoreDatabase | RenameDatabase(_)
            | DeleteDatabase(_) => self.begin_database(action),
            Docker => {
                self.dialog = Some(Dialog::Docker(Box::new(crate::containers::Panel::open())))
            }
            NewCsv => self.new_csv(),
            Designer => self.designer(),
            CompareDatabases => self.compare_databases(),
            QueryStore => self.open_store(),
            LiveProfiler => self.profiler(),
            OpenXel => self.open_xel(),

            ScrollTabs(delta) => self.scroll_tabs(delta),
            Switch(i) => {
                if i != self.current {
                    self.agents.cancel_edit();
                }
                self.current = i;
                self.focus(Pane::Queries);
            }
            New => self.new_tab(),
            Open => self.dialog = Some(Dialog::Path((false, Default::default()))),
            Save | SaveAs => self.save_document(action == SaveAs),
            Close | Quit => self.request_close(action == Quit),
            Project => self.open_project(),
            History => self.dialog = Some(Dialog::History(crate::history::Panel::new(self))),
            QuickQuery(slot) => {
                if let Err(e) = self.quick_query(slot) {
                    self.notice = e.into();
                }
            }
            Library => self.open_library(self.focus == Pane::Objects),
            LibraryCommand(crate::library::Command::Section(
                crate::library::Section::Favorites,
            )) => self.open_library(true),

            Editor => {
                self.focus(Pane::Editor);
                self.editing = true;
            }
            EditorCommand(cmd) => self.editor_command(cmd),
            Complete(i) => self.active().editor.accept(i),
            Suggest => self.active().editor.suggest(),
            Undo | Redo => self.active().editor.key(crossterm::event::KeyEvent::new(
                crossterm::event::KeyCode::Char(if action == Undo { 'z' } else { 'y' }),
                crossterm::event::KeyModifiers::CONTROL,
            )),
            SyntaxCommand(cmd) => self.syntax_action(cmd),
            FormatSql | RunStatement => self.sql_tool(action == FormatSql),
            Run if self.live() => self.run_editor(Mode::Run),
            Run => self.run_demo(),
            RunLarge if self.live() => self.run_large(),
            Estimate if self.live() => self.run_editor(Mode::Estimate),
            ProfileQuery if self.live() => self.run_editor(Mode::Profile),
            ToggleSqlcmd if self.live() => self.toggle_sqlcmd(),
            Transactions if self.live() => self.dialog = Some(Dialog::Transactions(())),
            RunLarge | Estimate | ProfileQuery | ToggleSqlcmd | Transactions => {}
            ReviewTransaction(tx) => self.review_transaction(tx),
            PlanTree if self.tab().has_plan() => self.open_plan(),
            PlanTree => {}
            LiveStats => self.toggle_stats(),
            ScrollStats(delta) => {
                let q = &mut self.active().query;
                q.stats_top = q.stats_top.saturating_add_signed(delta);
            }
            Cancel => self.cancel_query(),

            Relations => self.relations(),
            BackToSource => self.back_to_source(),
            Reload => self.reload_preview(),
            Page(_) | ServerFilter | ServerSort => self.browse(action),
            Filter => {
                self.focus(Pane::Results);
                self.dialog = Some(Dialog::Filter(self.tab().grid.filter.clone()));
            }
            Clear => {
                let grid = &mut self.active().grid;
                grid.filter.clear();
                grid.refresh();
            }
            ChangeResult(delta) => {
                self.focus(Pane::Results);
                self.active().change_result(delta);
            }
            ScrollMessages(delta) => {
                let q = &mut self.active().query;
                q.scroll = q.scroll.saturating_add_signed(delta);
            }
            Results | Messages => self.show_results(action == Messages),
            Columns if self.tab().can_arrange() => self.open_columns(),
            Columns => self.notice = "Select a finished result grid first.".into(),
            CompareData => self.open_comparison(),
            Sum => self.sum_selection(),
            Sort(i) => {
                self.active().grid.sort_by(i);
                self.notice = if self.live() && self.tab().preview {
                    "Local sort · o for SQL Server order"
                } else {
                    "Local sort · Use ORDER BY for SQL Server order"
                }
                .into();
            }
            Fit(i) => self.active().grid.fit(i),
            Pin => self.toggle_pin(),
            Width(n) => self.adjust_width(n),
            Cell(r, c) => {
                self.focus(Pane::Results);
                self.active().grid.select(r, c, false);
            }
            Detail => self.toggle_detail(),
            ScrollDetail(delta) => self.scroll_detail(delta),
            Move(x, y) => self.active().grid.step(x, y, false),
            Copy => self.copy(),
            Export => self.begin_export(),
            Edit => self.edit_cell(),
            InsertRow => self.insert_row(),
            ImportCsv => self.import_csv(),
            DeleteRow => self.delete_row(),

            // Only a matching dialog or mouse gesture can consume these actions.
            ProfileCommand(_) | PasswordField(_) | SearchCommand(_) | DatabaseCommand(_)
            | Generate(_) | ScrollMetadata(_) | DockerCommand(_) | ProjectCommand(_)
            | CsvCommand(_) | DesignCommand(_) | SchemaCommand(_) | StoreCommand(_)
            | ProfilerCommand(_) | LibraryCommand(_) | HistoryCommand(_) | PlanCommand(_)
            | PickCommand(_) | Shortcuts(_) | RelationCommand(_) | RuleCommand(_)
            | RowCommand(_) | ColumnCommand(_) | CompareCommand(_) | Resize(_) | Adjust(..)
            | Divider(_) | Inspector | Dismiss | Confirm | ScrollReview(_) => {}
        }
    }
}
