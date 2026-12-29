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
            && matches!(
                action,
                New | ListDatabases | Refresh | Target(_) | Open | QuickOpen
            )
        {
            self.act(Profiles);
            return;
        }
        let needs_login = matches!(action, Refresh | ListDatabases);
        #[cfg(target_os = "linux")]
        let needs_login = needs_login || action == SessionPassword;
        if self.live() && needs_login && self.prompt_password(self.target, Some(action)) {
            return;
        }
        self.workspace_action(action);
    }

    fn workspace_action(&mut self, action: Action) {
        match action {
            Focus(pane) => self.focus(pane),
            About => self.dialog = Some(Dialog::About(Default::default())),
            CheckVersion | ReleaseScroll(_) => {}
            JobsPanel => self.dialog = Some(Dialog::Jobs(Default::default())),
            JobFilter(filter) => {
                self.dialog = Some(Dialog::Jobs(Box::new(crate::jobs::Panel {
                    filter,
                    ..Default::default()
                })))
            }
            JobCommand(_) => {}
            Settings => self.open_settings(),
            Preference(_) => {}
            Layout | Maximize | ResetLayout | ToggleSidebar | PinSidebar | SetPreset(_) => {
                self.layout_action(action)
            }
            Agents => self.open_agents(),
            AgentInbox => self.open_inbox(),
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            ManageAgent(recipient) => self.manage_rex(recipient),
            ReviewRerun => self.review_rerun(),
            TargetDetails => self.dialog = Some(Dialog::TargetDetails(())),
            DatabaseBlocked(reason) => self.notice = reason.into(),
            ResumeBacpac => self.resume_bacpac(),
            ContextMenu => self.open_context_menu(None),
            Palette => {
                self.dialog = Some(Dialog::Palette(Box::new(crate::palette::Panel::new(self))))
            }
            Help => self.dialog = Some(Dialog::Help(crate::help::Panel::new(self))),

            #[cfg(target_os = "linux")]
            SessionPassword => {}
            Connect => self.start_setup(),
            Sidebar(cmd) => self.sidebar(cmd),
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
            SelectTarget(i) => {
                self.focus(Pane::Connections);
                self.select_target(i);
            }
            Target(i) => self.activate_target(i),
            ListDatabases => self.toggle_databases(),
            Refresh => self.refresh_objects(),
            Certificate(_) | Identity(_) => {}
            RetrySchema(i) => {
                if i == self.target
                    && self.databases.is_none()
                    && self.sources.get(i).is_some_and(|s| s.retry_credentials())
                {
                    self.act(Refresh);
                }
            }
            CopyStoppedSql(id) => {
                if self.tab().id == id
                    && self.tab().query.credential_failed
                    && !self.tab().query_running()
                {
                    self.copy_sql_tab(self.current);
                }
            }
            FindObject => self.find_object(),
            MoreColumns => self.next_columns(),
            ScrollObjects(delta) => self.scroll_objects(delta),
            Table(i) => self.select_object(i),
            Preview(i) => self.open_preview(i),
            ExecuteProcedure => self.open_procedure(),
            Explore(view) => self.explore(view),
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
            ComparePlans => {
                self.dialog = Some(Dialog::Plan(Box::new(crate::plan::Panel::offline())))
            }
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
            Open | QuickOpen => self.picker(false, action == QuickOpen, None),
            RestoreWorkspace => self.review_recovery(),
            PickFile(_) | Recover(_) => {}
            Save | SaveAs => self.save_document(action == SaveAs),
            SaveAll => self.save_all((0..self.tabs.len()).collect()),
            Closing(_) => {}
            Close | Quit => self.request_close(action == Quit),
            Project => self.open_project(),
            History => self.dialog = Some(Dialog::History(crate::history::Panel::new(self))),
            ScriptReview(_) | QuickField(_) | QuickOpenSlot(_) => {}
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
            Suggest => self.request_completions(),
            CompletionInline => self.active().editor.inline_preview ^= true,
            CompletionDetails => {
                let e = &mut self.active().editor;
                e.details ^= true;
                e.details_scroll = 0;
            }
            CompletionPage(d) => {
                let e = &mut self.active().editor;
                e.details_scroll = e.details_scroll.saturating_add_signed(d as i16);
            }
            Undo | Redo => self.document_undo(action == Redo),
            SyntaxCommand(cmd) => self.syntax_action(cmd),
            ReviewFormat => self.open_sql_review(false),
            SqlReview(_) => {}
            FormatSql | RunStatement | SelectStatement => self.sql_tool(action),
            ReviewAgentChange => self.review_agent_change(),
            Run if self.live() => self.run_editor(Mode::Run),
            Run => self.run_demo(),
            RunLarge if self.live() => self.run_large(),
            Estimate if self.live() => self.run_editor(Mode::Estimate),
            ProfileQuery if self.live() => self.run_editor(Mode::Profile),
            ToggleSqlcmd if self.live() => self.toggle_sqlcmd(),
            Transactions if self.live() => self.dialog = Some(Dialog::Transactions(())),
            RunLarge | Estimate | ProfileQuery | ToggleSqlcmd | Transactions | TxStep(_)
            | TxCopy | TxOpen => {}
            ReviewTransaction(tx) => self.review_transaction(tx),
            PlanTree if self.tab().has_plan() => self.open_plan(),
            PlanTree => {}
            LiveStats => self.toggle_stats(),
            FreezeStats | StepStats(_) | CopyStats => {
                if let Some(stats) = self.active().query.stats.as_mut() {
                    match action {
                        FreezeStats => stats.freeze(),
                        StepStats(forward) => stats.step(forward),
                        _ => {
                            let export = stats.series();
                            self.copy_report(export);
                        }
                    }
                }
            }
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
                self.dialog = Some(Dialog::Filter(crate::columns::FilterPanel::new(
                    &self.tab().grid,
                )));
            }
            LocalFilter(_) => {}
            FilterValue(op) => self.filter_value(op),
            RemoveColumnFilter => {
                let grid = &self.tab().grid;
                if let Some(text) = grid.filter_without_column(grid.col) {
                    let mut draft = crate::columns::FilterPanel::new(grid);
                    draft.order.text = text;
                    draft.status =
                        format!("Remove rules for column {} · Enter applies", grid.col + 1);
                    self.dialog = Some(Dialog::Filter(draft));
                }
            }
            Clear if self.tab().grid.pending_filter().is_some() => {
                self.active().grid.cancel_filter()
            }
            Clear => {
                self.active().grid.remember_order();
                let grid = &mut self.active().grid;
                grid.filter.clear();
                grid.refresh();
            }
            ChangeResult(delta) => {
                self.focus(Pane::Results);
                self.active().change_result(delta);
            }
            MessageCommand(cmd) => self.message_action(cmd),
            ScrollMessages(delta) => {
                let q = &mut self.active().query;
                q.scroll = q.scroll.saturating_add_signed(delta);
            }
            Results | Messages => self.show_results(action == Messages),
            Columns if self.tab().can_arrange() => self.open_columns(),
            Columns => self.notice = "Select a finished result grid first.".into(),
            CompareData => self.open_comparison(),
            Sum => self.sum_selection(),
            HideCurrent if self.tab().can_arrange() => {
                let g = &mut self.active().grid;
                if let Err(e) = g.toggle_column(g.col) {
                    self.notice = e.into()
                }
            }
            CopyColumn | HideCurrent => {
                if action == CopyColumn
                    && let Some(c) = self.tab().grid.cols.get(self.tab().grid.col)
                {
                    self.copy_name(c.name.clone())
                }
            }
            FieldTool(cmd) => self.field_tool(cmd),
            RawDetail | HideEmpty => {
                let g = &mut self.active().grid;
                if action == RawDetail {
                    g.raw_detail ^= true
                } else {
                    g.hide_empty ^= true
                }
                g.scroll = None;
            }
            Sort(i) | AddSort(i) => {
                self.active().grid.remember_order();
                if action == Sort(i) {
                    self.active().grid.sort_by(i)
                } else {
                    self.active().grid.extend_sort(i)
                }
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
            CancelExport => {
                if self.export_active() {
                    self.formats.progress.cancel();
                    self.notice = "Cancelling export…".into();
                }
            }
            ToggleExportScope | ExportOption(_) => {}
            Edit => self.edit_cell(),
            InsertRow => self.insert_row(false),
            DuplicateRow if self.live() => self.insert_row(true),
            DuplicateRow | RowTemplate => {}
            ImportCsv => self.import_csv(),
            DeleteRow => self.delete_row(),

            // Only a matching dialog or mouse gesture can consume these actions.
            ProfileCommand(_) | PasswordStep(_) | PasswordField(_) | SearchCommand(_)
            | DatabaseCommand(_) | Generate(_) | ScrollMetadata(_) | DockerCommand(_)
            | ProjectCommand(_) | CsvCommand(_) | DesignCommand(_) | SchemaCommand(_)
            | ProcedureCommand(_) | InspectionCommand(_) | StoreCommand(_) | ProfilerCommand(_)
            | LibraryCommand(_) | HistoryCommand(_) | PlanCommand(_) | Locate(_)
            | PickCommand(_) | Shortcuts(_) | RelationCommand(_) | RuleCommand(_)
            | RowCommand(_) | ColumnCommand(_) | CompareCommand(_) | Resize(_) | Adjust(..)
            | Divider(_) | Inspector | Dismiss | Confirm | ScrollReview(_) => {}
        }
    }
}
