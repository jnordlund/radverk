use super::{Action, App, Dialog, Tab};
use crate::{
    demo,
    workspace::{Databases, Node, start},
};
use radverk::db;

impl App {
    pub fn act(&mut self, a: Action) {
        use Action::*;
        self.notice.clear();
        if matches!(self.dialog, Some(Dialog::ChangePassword(_))) {
            self.change_action(a);
            return;
        }
        if matches!(self.dialog, Some(Dialog::Layout(_))) {
            self.layout_action(a);
            return;
        }
        if matches!(self.dialog, Some(Dialog::Docker(_))) {
            if let DockerCommand(cmd) = a {
                self.docker_action(cmd);
            }
            return;
        }
        if matches!(self.dialog, Some(Dialog::Project)) {
            if let ProjectCommand(cmd) = a {
                self.project_action(cmd);
            }
            return;
        }
        if matches!(self.dialog, Some(Dialog::NewCsv(_))) {
            if let CsvCommand(cmd) = a {
                self.csv_action(cmd);
            }
            return;
        }
        if matches!(self.dialog, Some(Dialog::Designer(_))) {
            if let DesignCommand(cmd) = a {
                self.design_action(cmd);
            }
            return;
        }
        if let Some(Dialog::Schema(p)) = &mut self.dialog {
            if let SchemaCommand(cmd) = a
                && p.command(cmd)
            {
                self.dialog = None;
            }
            return;
        }
        if let Some(Dialog::Store(panel)) = &mut self.dialog {
            if let StoreCommand(cmd) = a
                && panel.command(cmd)
            {
                self.dialog = None;
            }
            return;
        }
        if let Some(Dialog::Plan(panel)) = &mut self.dialog {
            if let PlanCommand(cmd) = a
                && panel.command(cmd, &self.tabs, &self.sources, self.current)
            {
                self.dialog = None;
            }
            return;
        }
        if matches!(self.dialog, Some(Dialog::Profiles(_))) {
            self.profile_action(a);
            return;
        }
        if matches!(self.dialog, Some(Dialog::Columns(_))) {
            self.column_action(a);
            return;
        }
        if matches!(self.dialog, Some(Dialog::Compare(_))) {
            self.compare_action(a);
            return;
        }
        if matches!(self.dialog, Some(Dialog::History(_))) {
            self.history_action(a);
            return;
        }
        if matches!(self.dialog, Some(Dialog::Objects(_))) {
            self.object_search_action(a);
            return;
        }
        if matches!(self.dialog, Some(Dialog::Palette(_))) {
            self.palette_action(a);
            return;
        }
        if matches!(self.dialog, Some(Dialog::QuickMenu(_))) {
            self.quick_menu_action(a);
            return;
        }
        if matches!(self.dialog, Some(Dialog::Library(_))) {
            self.library_action(a);
            return;
        }
        if matches!(self.dialog, Some(Dialog::Profiler(_))) {
            self.profiler_action(a);
            return;
        }
        if matches!(self.dialog, Some(Dialog::Database(_))) {
            self.database_action(a);
            return;
        }
        if self.dialog.is_some() {
            if matches!(
                a,
                Open | OpenXel
                    | Docker
                    | Project
                    | Save
                    | SaveAs
                    | Quit
                    | History
                    | Export
                    | Library
                    | Profiles
            ) && matches!(self.dialog, Some(Dialog::Help(_)))
            {
                self.dialog = None;
                self.act(a);
                return;
            }
            match a {
                ReviewTransaction(action) if matches!(self.dialog, Some(Dialog::Transactions)) => {
                    self.review_transaction(action)
                }
                EditorCommand(c) if matches!(self.dialog, Some(Dialog::Tools(_))) => {
                    self.editor_command(c)
                }
                Dismiss => self.dialog = None,
                SelectRelation(delta) if let Some(Dialog::Relations(p)) = &mut self.dialog => {
                    p.selected = p.selected.saturating_add_signed(delta).min(p.len() - 1);
                    p.error = "";
                }
                FollowRelation(i)
                    if let Some(Dialog::Relations(p)) = &mut self.dialog
                        && i < p.len() =>
                {
                    p.selected = i;
                    self.act(Confirm);
                }
                Shortcuts(command) if let Some(Dialog::Help(panel)) = &mut self.dialog => {
                    panel.apply(command);
                }
                FilterOperator(_) | SortDirection(_) | PickRule(_) | StepRule(_) | AddFilter => {
                    self.edit_rule(a)
                }
                RemoveRule | ClearRules if matches!(self.dialog, Some(Dialog::Server(_))) => {
                    if let Some(Dialog::Server(d)) = self.dialog.take() {
                        self.apply_rule(d, a);
                    }
                }
                Generate(action) => self.generate_script(action),
                Clear if let Some(Dialog::Metadata(panel)) = &mut self.dialog => {
                    panel.filter.clear();
                    panel.top = 0;
                }
                ScrollMetadata(delta) => {
                    if let Some(Dialog::Metadata(panel)) = &mut self.dialog {
                        panel.top = panel.top.saturating_add_signed(delta);
                    }
                }
                ScrollReview(delta) => {
                    if let Some(review) = self.dialog.as_mut().and_then(Dialog::review) {
                        review.top = review.top.saturating_add_signed(delta);
                    }
                }
                // Only a painted SQL page can be approved, including after resize.
                Confirm
                    if self
                        .dialog
                        .as_mut()
                        .and_then(Dialog::review)
                        .is_some_and(|r| !r.can_approve) => {}
                RowField(delta) if let Some(Dialog::Insert(form)) = &mut self.dialog => {
                    form.select(delta)
                }
                ToggleNull | ClearValue | DefaultValue
                    if let Some(Dialog::Insert(form)) = &mut self.dialog =>
                {
                    use db::edit::Input;
                    form.set(match a {
                        ToggleNull => Input::Null,
                        ClearValue => Input::Text(String::new()),
                        _ => Input::Default,
                    });
                }
                ToggleNull | ClearValue => {
                    if let Some(Dialog::Cell(d)) = &mut self.dialog {
                        d.error = "";
                        d.null = a == ToggleNull && !d.null;
                        if a == ClearValue {
                            d.text.clear();
                        }
                    }
                }
                Confirm => match self.dialog.take().unwrap() {
                    #[cfg(target_os = "linux")]
                    Dialog::Password(prompt) => self.accept_password(prompt),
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
                    | Dialog::Palette(_) => {
                        unreachable!()
                    }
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
                    Dialog::Path(save, path) => {
                        if path.is_empty() {
                            self.notice = "A file path is required".into()
                        } else if save {
                            self.active().save(path.into(), None);
                        } else {
                            self.open(path.into());
                        }
                    }
                    Dialog::FindDatabase(s) => {
                        let needle = s.to_lowercase();
                        if let Some(dbs) = &self.databases {
                            if let Some(row) = dbs
                                .entries
                                .iter()
                                .position(|d| d.name.to_lowercase().contains(&needle))
                            {
                                self.table = row;
                            } else {
                                self.notice = "No matching database".into();
                            }
                        }
                        self.last_click = None;
                    }
                    Dialog::Relations(p) => self.follow(p),
                    Dialog::Server(d) => self.apply_rule(d, Confirm),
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
                    Dialog::Prod(sql) => {
                        self.active().execute(sql);
                        self.remember();
                    }
                    Dialog::Discard(quit) => self.close(quit),
                },
                _ => {}
            }
            return;
        }
        self.dialog_scroll = 0;
        if self.sources.get(self.target).is_some_and(|s| s.retired)
            && matches!(a, New | ListDatabases | Refresh | Target(_) | Open)
        {
            self.act(Profiles);
            return;
        }
        #[cfg(target_os = "linux")]
        if self.live()
            && matches!(a, Refresh | ListDatabases | SessionPassword)
            && self.prompt_password(self.target, Some(a))
        {
            return;
        }
        match a {
            #[cfg(target_os = "linux")]
            SessionPassword => {}
            ScrollTabs(delta) => {
                self.tab_cursor = self
                    .tab_cursor
                    .saturating_add_signed(delta)
                    .min(self.tabs.len() - 1);
                self.focus = 2;
                self.editing = false;
            }
            Copy => self.copy(),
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
            EditGroup | Branch(_) | ProfileCommand(_) | PasswordField(_) => {}
            QuickQuery(slot) => {
                if let Err(e) = self.quick_query(slot) {
                    self.notice = e.into();
                }
            }
            Library => self.open_library(self.focus == 1),
            LibraryCommand(crate::library::Command::Section(
                crate::library::Section::Favorites,
            )) => self.open_library(true),
            LibraryCommand(_) => {}
            History => self.dialog = Some(Dialog::History(crate::history::Panel::new(self))),
            PickHistory(_) | ClearHistory => {}
            Export => self.begin_export(),
            Focus(i) => self.focus(i),
            Open => self.dialog = Some(Dialog::Path(false, String::new())),
            Save | SaveAs => {
                if self.tab().saving.is_some() {
                    return;
                }
                if a == Save
                    && let Some(doc) = &self.tab().file
                {
                    let path = doc.path.clone();
                    let original = doc.original.clone();
                    self.active().save(path, Some(original))
                } else {
                    self.dialog = Some(Dialog::Path(true, String::new()))
                }
            }
            Scripts => self.scripts(),
            Generate(_) => {}
            Inspect(section, row) => self.inspect_metadata(section, row),
            ScrollMetadata(_) => {}
            CreateDatabase | PublishDacpac | ImportBacpac | ExportBacpac(_) | ExtractDacpac(_)
            | CompareSchema(_) | BackupDatabase(_) | RestoreDatabase | RenameDatabase(_)
            | DeleteDatabase(_) => self.begin_database(a),
            TogglePublishMode | DatabaseField(_) | ScrollActivity(_) | ToggleActivity
            | ToggleDisconnect | ToggleHistoryCleanup | DeleteOptions | AcknowledgeDrop
            | PreviewDrop | DropFocus(_) => {}
            Project => {
                self.dialog = Some(if self.project.files.is_some() {
                    Dialog::Project
                } else {
                    Dialog::Path(false, String::new())
                });
            }
            Docker => {
                self.dialog = Some(Dialog::Docker(Box::new(crate::containers::Panel::open())))
            }
            DockerCommand(_) | ProjectCommand(_) => {}
            NewCsv => self.new_csv(),
            CsvCommand(_) => {}
            Designer => self.designer(),
            DesignCommand(_) => {}
            CompareDatabases => self.compare_databases(),
            SchemaCommand(_) => {}
            QueryStore => self.open_store(),
            StoreCommand(_) => {}
            LiveProfiler => self.profiler(),
            OpenXel => self.open_xel(),
            ProfilerCommand(_) => {}
            ListDatabases => {
                if !self.live() {
                    return;
                }
                self.focus(1);
                self.expanded = None;
                self.last_click = None;
                self.table = 0;
                if self.databases.take().is_none() {
                    self.databases = Some(Databases::load(&self.sources[self.target]));
                }
            }
            FindObject if self.live() => {
                self.focus(1);
                self.dialog = Some(if self.databases.is_some() {
                    Dialog::FindDatabase(String::new())
                } else {
                    Dialog::Objects(Box::new(crate::object_search::Panel::new(self)))
                })
            }
            MoreColumns if self.live() && self.expanded.is_some() => {
                self.focus(1);
                self.sources[self.target].found_column = None;
                self.table = self.expanded.unwrap();
                let size = self.column_page(self.table);
                let Some(object) = self.sources[self.target].object(self.table) else {
                    return;
                };
                let count = object.columns.len();
                self.column_offset += size;
                if self.column_offset >= count || count <= size + 1 {
                    self.column_offset = 0;
                }
            }
            FindObject | MoreColumns => {}
            Refresh => {
                if self.live() {
                    self.table = 0;
                    self.expanded = None;
                    self.last_click = None;
                    if self.databases.is_some() {
                        self.databases = Some(Databases::load(&self.sources[self.target]));
                        return;
                    }
                    self.sources[self.target].refresh();
                    for t in self.tabs.iter_mut().filter(|t| t.target == self.target) {
                        t.sync_catalog(&self.sources[self.target]);
                    }
                }
            }
            Browse(d) => {
                self.focus(0);
                if self.live() {
                    self.browse_connections(d);
                } else {
                    self.select_target(
                        self.target
                            .saturating_add_signed(d)
                            .min(demo::ENV.len() - 1),
                    );
                }
            }
            ScrollObjects(d) => {
                self.focus(1);
                self.table = self
                    .table
                    .saturating_add_signed(d)
                    .min(self.table_count().saturating_sub(1));
            }
            Target(i) => {
                self.focus(0);
                self.select_target(i);
                if self.live() {
                    self.act(Refresh);
                    self.focus(1);
                }
            }
            Table(i) => {
                if self.live() && self.databases.is_none() && self.table_count() == 0 {
                    self.act(Refresh);
                    return;
                }
                if i >= self.table_count() {
                    return;
                }
                self.focus(1);
                self.table = i;
                if let Some(source) = self.sources.get_mut(self.target) {
                    source.found_column = None;
                }
                self.column_offset = 0;
                if let Some(dbs) = &self.databases {
                    self.last_click = None;
                    if !dbs.entries[i].accessible {
                        self.notice = "No access to this database".into();
                        return;
                    }
                    let name = dbs.entries[i].name.clone();
                    let id = self.sources[self.target].profile.id.clone();
                    if let Some(target) = self.database_target(&id, &name) {
                        self.act(Target(target));
                    }
                    return;
                }
                if self.live()
                    && let Node::Schema(first) = self.sources[self.target].nodes[i]
                {
                    let source = &mut self.sources[self.target];
                    source.toggle(first);
                    self.table = source
                        .nodes
                        .iter()
                        .position(|n| *n == Node::Schema(first))
                        .unwrap();
                    self.expanded = None;
                    self.last_click = None;
                    return;
                }
                self.expanded = if self.expanded == Some(i) {
                    None
                } else {
                    Some(i)
                }
            }
            Relations => self.relations(),
            BackToSource => self.back_to_source(),
            FollowRelation(_) | SelectRelation(_) => {}
            Reload => self.reload_preview(),
            Page(_) | ServerFilter | ServerSort => self.browse(a),
            FilterOperator(_) | SortDirection(_) | PickRule(_) | StepRule(_) | AddFilter
            | RemoveRule | ClearRules => {}
            Preview(i) => {
                if i >= self.table_count() {
                    return;
                }
                let mut tab = if let Some(source) = self.sources.get(self.target) {
                    if self.databases.is_some() {
                        return;
                    }
                    let Some(obj) = source.object(i).cloned() else {
                        return;
                    };
                    let Ok(sql) = obj.preview_sql() else {
                        self.notice = "Only tables and views support previews".into();
                        return;
                    };
                    let mut tab = self.blank(self.target, &obj.label(), &sql);
                    tab.load_preview(source, obj);
                    tab
                } else {
                    Tab::new(demo::TABLES[i], self.target, &demo::preview(i), i, 100)
                };
                tab.preview = true;
                self.tabs.push(tab);
                self.current = self.tabs.len() - 1;
                self.tab_cursor = self.current;
                self.focus(4);
            }
            Switch(i) => {
                self.current = i;
                self.focus(2)
            }
            New => {
                self.tabs.push(self.blank(self.target, "untitled", ""));
                self.current = self.tabs.len() - 1;
                self.tab_cursor = self.current;
                self.act(Editor)
            }
            Close | Quit => {
                let quit = a == Quit;
                if self.tab().cell.pending.is_some()
                    || quit && self.tabs.iter().any(|t| t.cell.pending.is_some())
                {
                    self.notice = "Wait for the write to finish.".into();
                    return;
                }
                if quit && (self.exporting.is_some() || self.clipboard.is_some()) {
                    self.notice = "Wait for the export or copy to finish".into();
                    return;
                }
                if self.tab().query.run.is_some()
                    || quit && self.tabs.iter().any(|t| t.query.run.is_some())
                {
                    self.notice = "Query running. Cancel with F6 before closing.".into();
                    return;
                }
                if self.tab().saving.is_some()
                    || quit && self.tabs.iter().any(|t| t.saving.is_some())
                {
                    self.notice = "Saving file. Wait before closing.".into();
                    return;
                }
                let confirm = |t: &Tab| t.editor.dirty() || t.query.transaction;
                if confirm(self.tab()) || quit && self.tabs.iter().any(confirm) {
                    if !self.too_small {
                        self.dialog = Some(Dialog::Discard(quit));
                    }
                } else {
                    self.close(quit)
                }
            }
            Editor => {
                self.focus(3);
                self.editing = true
            }
            EditorCommand(c) => self.editor_command(c),
            Complete(i) => self.active().editor.accept(i),
            Suggest => self.active().editor.suggest(),
            Undo | Redo => self.active().editor.key(crossterm::event::KeyEvent::new(
                crossterm::event::KeyCode::Char(if a == Undo { 'z' } else { 'y' }),
                crossterm::event::KeyModifiers::CONTROL,
            )),
            ToggleSyntax | SyntaxStep(_) | SyntaxJump(_) | SyntaxDetails => self.syntax_action(a),
            ToggleSqlcmd => {
                if self.live() {
                    self.active().sqlcmd = !self.tab().sqlcmd;
                    self.notice = if self.tab().sqlcmd {
                        "SQLCMD on · F5 reviews expanded SQL"
                    } else {
                        "SQLCMD off"
                    }
                    .into();
                }
            }
            FormatSql | RunStatement => self.sql_tool(a == FormatSql),
            Transactions => {
                if self.live() {
                    self.dialog_scroll = 0;
                    self.dialog = Some(Dialog::Transactions);
                }
            }
            ReviewTransaction(action) => self.review_transaction(action),
            PlanTree if self.tab().has_plan() => {
                self.focus(4);
                self.dialog = Some(Dialog::Plan(Box::new(crate::plan::Panel::open(self.tab()))));
            }
            PlanTree | PlanCommand(_) => {}
            Estimate | ProfileQuery => {
                if self.live() {
                    use db::execution::Mode;
                    self.run_editor(if a == Estimate {
                        Mode::Estimate
                    } else {
                        Mode::Profile
                    });
                }
            }
            RunLarge => {
                if self.live() {
                    self.run_large();
                }
            }
            Run => {
                if self.live() {
                    self.run_editor(db::execution::Mode::Run);
                    return;
                }
                if self.tab().job.is_some() {
                    return;
                }
                self.active().editor.choices.clear();
                let tab = self.tab();
                let sql = tab.editor.selected().unwrap_or_else(|| tab.editor.text());
                if sql.trim().is_empty() {
                    self.notice = "No SQL to run".into()
                } else if tab.target == 3 {
                    self.dialog = Some(Dialog::Prod(sql))
                } else {
                    self.active().execute(sql);
                    self.remember();
                }
            }
            LiveStats => {
                if self.tab().query.can_monitor() && self.tab().status != "Cancelling" {
                    self.focus(4);
                    let tab = &mut self.tabs[self.current];
                    let source = &self.sources[tab.target];
                    let q = &mut tab.query;
                    if q.stats.take().is_none() {
                        q.stats_top = 0;
                        q.stats = Some(
                            q.run
                                .as_ref()
                                .unwrap()
                                .monitor(source.profile.clone(), source.login),
                        );
                    }
                }
            }
            ScrollStats(delta) => {
                let q = &mut self.active().query;
                q.stats_top = q.stats_top.saturating_add_signed(delta);
            }
            Cancel => {
                self.active().query.stats = None;
                if let Some(run) = &self.tab().query.run {
                    run.cancel();
                    self.active().status = "Cancelling"
                } else {
                    self.stop_demo(self.current);
                }
            }
            Agents => self.dialog = Some(Dialog::Agents),
            Palette => self.dialog = Some(Dialog::Palette(crate::palette::Panel::new(self))),
            PickCommand(_) | SearchSchema(_) | SearchType(_) | PickObject(_) => {}
            Help => self.dialog = Some(Dialog::Help(crate::help::Panel::new(self))),
            Shortcuts(_) => {}
            Filter => {
                self.focus(4);
                self.dialog = Some(Dialog::Filter(self.tab().grid.filter.clone()))
            }
            Clear => {
                let g = &mut self.active().grid;
                g.filter.clear();
                g.refresh()
            }
            ChangeResult(delta) => {
                self.focus(4);
                self.active().change_result(delta)
            }
            ScrollMessages(delta) => {
                let q = &mut self.active().query;
                q.scroll = q.scroll.saturating_add_signed(delta);
            }
            Results | Messages => {
                self.active().query.stats = None;
                self.focus(4);
                self.active().grid.messages = a == Messages
            }
            Columns if self.tab().can_arrange() => {
                self.focus(4);
                self.dialog = Some(Dialog::Columns(crate::columns::Panel {
                    column: self.tab().grid.col,
                    message: "",
                }));
            }
            Columns => self.notice = "Select a finished result grid first.".into(),
            CompareData => self.open_comparison(),
            ColumnCommand(_) | CompareCommand(_) => {}
            Sum => {
                if !self.tab().grid.messages
                    && let Some(view) = radverk::export::View::selection(&self.tab().grid)
                {
                    self.dialog_scroll = 0;
                    self.dialog = Some(Dialog::Summary(
                        Some(start(move || view.sum())),
                        "Summing selection…".into(),
                    ));
                } else {
                    self.notice = "Select cells in Results first.".into();
                }
            }
            Sort(i) => self.active().grid.sort_by(i),
            Fit(i) => self.active().grid.fit(i),
            Pin => {
                let g = &mut self.active().grid;
                g.toggle_pin(g.col)
            }
            Width(n) => {
                let g = &mut self.active().grid;
                let w = &mut g.cols[g.col].width;
                *w = w.saturating_add_signed(n).clamp(5, 60)
            }
            Cell(r, c) => {
                self.focus(4);
                self.active().grid.select(r, c, false)
            }
            Detail => {
                self.focus(4);
                let g = &mut self.active().grid;
                g.detail = !g.detail && !g.visible.is_empty();
                g.scroll = None
            }
            ScrollDetail(delta) => {
                let g = &mut self.active().grid;
                if g.detail {
                    g.scroll = Some(g.scroll.unwrap_or(0).saturating_add_signed(delta));
                }
            }
            Move(x, y) => self.active().grid.step(x, y, false),
            Edit => self.edit_cell(),
            InsertRow => self.insert_row(),
            ImportCsv => self.import_csv(),
            DeleteRow => self.delete_row(),
            RowField(_) | DefaultValue => {}
            ToggleNull | ClearValue => {}
            Layout | Maximize | ResetLayout => self.layout_action(a),
            Resize(_) | Adjust(..) | Divider(_) | Inspector | Dismiss | Confirm
            | ScrollReview(_) => {}
        }
    }
}

#[cfg(test)]
mod tests;
