use crate::app::{App, Dialog, Pane};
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
        self.active().editor.choices.clear();
        let tab = self.tab();
        let sql = tab.editor.selected().unwrap_or_else(|| tab.editor.text());
        if sql.trim().is_empty() {
            self.notice = "No SQL to run".into()
        } else if self.environment(tab.target) == Environment::Prod {
            self.dialog = Some(Dialog::Prod(sql))
        } else {
            self.execute_demo(sql);
        }
    }

    pub(crate) fn execute_demo(&mut self, sql: String) {
        self.active().execute(sql);
        self.remember();
    }

    pub(super) fn toggle_stats(&mut self) {
        if self.tab().query.can_monitor() && self.tab().status != "Cancelling" {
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
        self.active().query.stats = None;
        if let Some(run) = &self.tab().query.run {
            run.cancel();
            self.active().status = "Cancelling"
        } else {
            self.stop_demo(self.current);
        }
    }
}
