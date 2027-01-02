use crate::app::{App, Dialog, Pane, Status};
use radverk::storage::Environment;

impl App {
    pub(super) fn toggle_sqlcmd(&mut self) {
        self.active().sqlcmd = !self.tab().sqlcmd;
        self.notice = if self.tab().sqlcmd {
            "SQLCMD on · F5 reviews expanded SQL"
        } else {
            "SQLCMD off"
        }
        .into();
    }

    pub(super) fn open_plan(&mut self) {
        self.focus(Pane::Results);
        self.dialog = Some(Dialog::Plan(Box::new(crate::plan::Panel::open(self.tab()))));
    }

    pub(super) fn run_demo(&mut self) {
        if self.tab().job.is_some() {
            return;
        }
        self.active().editor.cancel_choices();
        let tab = self.tab();
        let sql = tab.editor.sql_input();
        if sql.trim().is_empty() {
            self.notice = "No SQL to run".into()
        } else if self.environment(tab.target) == Environment::Prod {
            self.dialog = Some(Dialog::Prod(sql))
        } else {
            self.execute_demo(sql);
        }
    }

    pub(crate) fn execute_demo(&mut self, sql: String) {
        let tab = &mut self.tabs[self.current];
        tab.execute(sql);
        // Streaming results restore their layout in tick_tabs when the job finishes.
        if tab.status == Status::Unsupported {
            if self.maximized && self.focus != Pane::Results {
                self.notice = crate::demo::SAMPLE_HINT.into();
            }
        } else if !tab.query_running() && !self.result_layouts.data.is_empty() {
            crate::columns::recall(tab, &self.sources, &self.result_layouts.data);
        }
        self.remember();
    }

    pub(super) fn toggle_stats(&mut self) {
        if self.tab().query.can_monitor() && self.tab().status != Status::Cancelling {
            self.focus(Pane::Results);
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

    pub(super) fn cancel_query(&mut self) {
        self.cancel_tab_query(self.current)
    }
    pub(crate) fn cancel_tab_query(&mut self, i: usize) {
        let t = &mut self.tabs[i];
        t.query.stats = None;
        if let Some(run) = &t.query.run {
            run.cancel();
            t.status = Status::Cancelling
        } else if t.job.is_some() {
            self.stop_demo(i);
            let t = &self.tabs[i];
            self.inbox.finished(t.id, t.status, t.ms);
        }
    }
}
