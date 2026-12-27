mod form;
mod progress;
mod review;

use super::*;
use crate::provision::{Form, Operation, Plan, State};

const CANCEL: &str = " Esc  Cancel ";

fn title(form: &Form) -> &'static str {
    match (&form.state, form.operation) {
        (State::Review { .. }, Operation::Backup) => " Confirm database backup ",
        (State::Review { .. }, Operation::Restore) => " Confirm database restore ",
        (State::Review { .. }, Operation::Extract) => " Confirm DACPAC export ",
        (State::Review { .. }, Operation::Compare) => " Confirm schema comparison ",
        (State::Review { .. }, Operation::Publish) => " Review DACPAC deployment ",
        (_, Operation::Publish) if form.selected.is_some() => {
            " Publish DACPAC · Update existing database "
        }
        (_, Operation::Publish) => " Publish DACPAC · Create new database ",
        (_, Operation::Extract) => " Export DACPAC ",
        (_, Operation::Compare) => " Schema Compare ",
        (_, Operation::Backup) => " Back up database ",
        (_, Operation::Restore) if form.sample.is_some() => " Install AdventureWorks · Docker ",
        (_, Operation::Restore) => " Restore database ",
        (State::Review { .. }, Operation::Rename) => " Confirm database rename ",
        (State::Review { .. }, Operation::Delete) => " Drop Database · SQL preview ",
        (_, Operation::Rename) => " Rename database ",
        (_, Operation::Delete) => " Drop Database ",
        (State::Review { .. }, Operation::Export) => " Confirm BACPAC export ",
        (State::Review { .. }, Operation::Import) => " Confirm BACPAC import ",
        (State::Review { .. }, Operation::Create) => " Confirm new database ",
        (_, Operation::Export) => " Export BACPAC ",
        (_, Operation::Import) => " Import BACPAC ",
        (_, Operation::Create) => " New database ",
    }
}

impl Modal for kind::Database {
    type State = Box<crate::provision::Form>;
    type Screen = (std::mem::Discriminant<State>, bool, bool, bool);
    const SCREEN: ScreenKey<Self> = |p, _| {
        (
            std::mem::discriminant(&p.state),
            p.show_activity,
            p.selected.is_some(),
            p.acknowledged || p.history.is_some() || p.inspector.is_some(),
        )
    };
    const APPROVAL: ApprovalHook<Self> = |p| Approval::Page {
        approval: &mut p.approval,
        can_approve: &mut p.can_approve,
        top: None,
    };
    const JOBS: Jobs<Self::State> = Jobs::Workspace(|p| p.running(), App::poll_database);
    const KEY: Key<Self> = |p, k, scroll| p.key(k, scroll);
    const PASTE: Paste<Self> = |p, text| p.paste(&text);
    const WHEEL: Wheel<Self> = |p, d, _, scroll| {
        if p.show_activity {
            Some(ScrollActivity(2 * d).into())
        } else {
            *scroll = scroll.saturating_add_signed(2 * d as i16);
            None
        }
    };
    const ACTION: Actions<Self::State> = Actions::Workspace(App::database_action);
    const DRAW: Draw<Self> = |p, ui, app, r| ui.database(r, p, &mut app.dialog_scroll);
}

impl Canvas<'_, '_> {
    pub(super) fn database(&mut self, r: Rect, form: &mut Form, scroll: &mut u16) {
        let (area, target) = self.database_frame(r, form);
        form.can_approve = false;
        if let (
            State::Review {
                plan: Plan::Publish(plan),
            },
            Some(view),
        ) = (&form.state, &form.inspector)
        {
            use crate::provision::Inspector;
            let (title, body) = match view {
                Inspector::Filter(term) => (
                    format!("Filter report · {term}▏"),
                    plan.filtered_report(term),
                ),
                Inspector::Sql => (
                    "SQL preview · read only · DacFx regenerates during deployment".into(),
                    plan.preview_sql()
                        .unwrap_or("Unavailable for blocked, oversized or older reports.")
                        .to_owned(),
                ),
            };
            self.put(
                area.x,
                area.y + 2,
                area.width,
                &clip(&title, area.width),
                ink(CYAN),
            );
            let page = Rect::new(area.x, area.y + 4, area.width, area.height - 5);
            let text = Paragraph::new(body)
                .wrap(Wrap { trim: false })
                .style(ink(FG));
            *scroll = (*scroll).min(
                text.line_count(area.width)
                    .saturating_sub(page.height as usize)
                    .min(u16::MAX as usize) as u16,
            );
            self.f.render_widget(text.scroll((*scroll, 0)), page);
            self.button(
                area.x,
                area.bottom(),
                " Esc Full report ",
                selected(),
                FullReport,
            );
            return;
        }
        if let Some(history) = &form.history {
            let view = Rect::new(area.x, area.y + 4, area.width, area.height - 5);
            let text = Paragraph::new(history.as_str())
                .wrap(Wrap { trim: false })
                .style(ink(FG));
            let max = text
                .line_count(area.width)
                .saturating_sub(view.height as usize);
            *scroll = (*scroll).min(max.min(u16::MAX as usize) as u16);
            self.put(
                area.x,
                area.y + 2,
                area.width,
                if form.operation == Operation::Backup {
                    "Backup history · Selected database"
                } else {
                    "Publication history · all targets · this session"
                },
                ink(MINT),
            );
            self.f.render_widget(text.scroll((*scroll, 0)), view);
            self.button(
                area.x,
                area.bottom(),
                " Esc Back ",
                selected(),
                PublicationHistory,
            );
            return;
        }
        if form.editing_delete() {
            let details = Rect::new(area.x, area.y + 2, area.width, area.height);
            return self.drop_database(form, details, &target, scroll);
        }
        if matches!(
            form.state,
            State::Review {
                plan: Plan::Publish(_)
            }
        ) {
            self.button(area.x, area.y + 1, " F4 Filter ", ink(CYAN), ReportFilter);
            self.button(area.x + 12, area.y + 1, " F5 SQL ", ink(CYAN), ReportSql);
            if form.selected.is_some() {
                self.button(
                    area.x + 21,
                    area.y + 1,
                    " F8 Compare ",
                    ink(CYAN),
                    BeforeCompare,
                );
            }
            let label = if form.diagnostics.enabled() {
                " F2 [x] Diagnostics "
            } else {
                " F2 [ ] Diagnostics "
            };
            self.button(
                area.right() - 21,
                area.y + 1,
                label,
                ink(CYAN),
                ToggleDiagnostics,
            );
        } else if form.diagnostics.enabled() && !matches!(form.state, State::Edit) {
            self.put(
                area.right() - 20,
                area.y + 1,
                20,
                "Diagnostics on",
                ink(MINT),
            );
        }
        self.database_activity(form, area);
        match &form.state {
            State::Edit => self.database_form(form, area),
            State::Inspecting(_, start) => {
                self.put(
                    area.x,
                    area.y + 4,
                    area.width,
                    &format!(
                        "Reading backup header from SQL Server…   {}",
                        elapsed(start.elapsed().as_secs())
                    ),
                    ink(MINT),
                );
                self.button(area.x, area.bottom(), CANCEL, selected(), Dismiss);
            }
            State::Review { plan } => {
                form.can_approve = self.database_review(form, plan, area, &target, scroll);
            }
            State::Running { stop, .. } => self.database_running(form, area, stop.is_cancelled()),
            State::Report(report) => self.database_report(form, report, area, scroll),
            State::Done(result) => self.database_done(form, *result, area),
        }
    }

    // The target starts at the top of the content area. The footer sits just below it.
    fn database_frame(&mut self, r: Rect, form: &Form) -> (Rect, String) {
        let p = &form.profile;
        let w = (r.width - 6).min(if form.editing_delete() { 96 } else { 82 });
        let h = (r.height - 2).min(if form.activity.is_some() {
            30
        } else if matches!(form.operation, Operation::Delete | Operation::Publish) {
            24
        } else {
            19
        });
        let b = Rect::new((r.width - w) / 2, (r.height - h) / 2, w, h);
        let x = b.x + 3;
        let y = b.y + if form.editing_delete() { 1 } else { 2 };
        let width = w - 6;
        let bottom = b.bottom() - 3;
        let color = env_color(p.environment);
        self.f.render_widget(Clear, b);
        self.f.render_widget(
            Block::bordered()
                .style(ink(FG))
                .border_style(ink(if form.editing_delete() { RED } else { color }))
                .title(title(form)),
            b,
        );
        let target = format!(
            "{} · {} · {} · {}",
            p.environment,
            p.name,
            p.endpoint(),
            p.login_label()
        );
        self.put(x, y, width, &clip(&target, width), ink(color).bold());
        if p.trust_server_certificate {
            self.put(x, y + 1, width, "TLS certificate unchecked", ink(GOLD));
        }
        (Rect::new(x, y, width, bottom - y), target)
    }
}
