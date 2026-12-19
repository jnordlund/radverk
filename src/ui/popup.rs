mod files;
mod query;
mod rows;

use super::*;
use crate::scripting;
use radverk::db::{execution::Transaction, script::Script};

impl Canvas<'_, '_> {
    pub(super) fn popup(&mut self, app: &mut App, r: Rect) {
        // Completions share the editor's mouse targets. A modal replaces them all.
        if app.dialog.is_some() {
            self.hits.clear();
        }
        let message = match app.dialog {
            None => return self.completions(app, r),
            Some(Dialog::Agents) => return app.agents.draw(self.f, r),
            Some(Dialog::ChangePassword(ref p)) => return self.change_password(p, r),
            #[cfg(target_os = "linux")]
            Some(Dialog::Password(ref p)) => Message::password(p, &app.sources[p.target].profile),
            Some(Dialog::Profiles(ref mut p)) => {
                return self.profiles(p, r, !app.sources.is_empty());
            }
            Some(Dialog::Transactions) => Message::transactions(app),
            Some(Dialog::Compare(ref p)) => return self.compare(p, r),
            Some(Dialog::Columns(ref p)) => return self.columns(&app.tab().grid, p, r),
            Some(Dialog::Summary(_, ref text)) => Message::summary(text),
            Some(Dialog::Palette(ref p)) => return self.palette(app, p, r),
            Some(Dialog::Docker(ref p)) => return self.docker(p, r),
            Some(Dialog::Project) => return self.project(app, r),
            Some(Dialog::NewCsv(ref mut p)) => return self.new_csv(p, r),
            Some(Dialog::Designer(ref mut p)) => return self.designer(p, r),
            Some(Dialog::Schema(ref mut p)) => return self.schema_compare(p, r),
            Some(Dialog::Store(ref mut p)) => return self.store(p, r),
            Some(Dialog::Plan(ref mut p)) => {
                return self.plan_tree(p, app.tabs[app.current].query.mode, r);
            }
            Some(Dialog::QuickMenu(ref menu)) => return self.quick_menu(app, menu, r),
            Some(Dialog::Library(ref p)) => return self.library(app, p, r),
            Some(Dialog::Layout(split)) => return self.layout_dialog(app, split, r),
            Some(Dialog::Tools(ref panel)) => return self.editor_tools(app, panel, r),
            Some(Dialog::Database(ref mut form)) => {
                return self.database(r, form, &mut app.dialog_scroll);
            }
            Some(Dialog::Csv(ref form)) => Message::csv(form),
            Some(Dialog::Insert(ref form)) => return self.insert_form(form, r),
            Some(Dialog::PreparingDelete(_)) => Message::preparing_delete(),
            Some(Dialog::RowWrite(ref mut review)) => return self.row_review(review, r),
            Some(Dialog::Cell(ref draft)) => Message::cell(draft),
            Some(Dialog::Write(ref change)) => Message::write(change),
            Some(Dialog::History(ref p)) => return self.history(app, r, p),
            Some(Dialog::Export(ref path)) => Message::export(app, path),
            Some(Dialog::Scripts(ref menu)) => {
                Message::scripts(menu, &app.sources[menu.target].profile)
            }
            Some(Dialog::Metadata(ref mut p)) => return self.metadata(p, r),
            Some(Dialog::Syntax(ref text)) => Message::syntax(text),
            Some(Dialog::Quick(ref p)) => Message::quick(p),
            Some(Dialog::Sqlcmd(_)) => Message::sqlcmd(),
            Some(Dialog::SqlcmdError(ref error)) => Message::sqlcmd_error(error),
            Some(Dialog::Sql(ref pending)) => Message::sql(pending),
            Some(Dialog::Checking(_)) => Message::checking(),
            Some(Dialog::Overwrite(ref dest)) => Message::overwrite(app, dest),
            Some(Dialog::Profiler(ref mut p)) => return self.profiler(r, p),
            Some(Dialog::Approve(ref mut review)) if review.snapshot.proposal.is_some() => {
                let prod = review.snapshot.mode != Mode::Estimate
                    && app.sources[app.tabs[app.current].target]
                        .profile
                        .environment
                        == "PROD";
                return self.agent_review(review, r, prod);
            }
            Some(Dialog::Approve(ref mut review)) => return self.query_review(review, r),
            Some(Dialog::Prod(ref sql)) => Message::demo_run(sql),
            Some(Dialog::Path(save, ref path)) => Message::path(save, path),
            Some(Dialog::Objects(ref p)) => return self.object_search(p, r),
            Some(Dialog::FindDatabase(ref name)) => Message::find_database(name),
            Some(Dialog::Relations(ref p)) => return self.relations(app, p, r),
            Some(Dialog::Server(ref d)) => return self.server_rules(app, d, r),
            Some(Dialog::Filter(ref text)) => Message::filter(text),
            Some(Dialog::Discard(quit)) => Message::discard(app, quit),
            Some(Dialog::Help(ref mut p)) => return self.help(p, r),
        };
        self.message(r, &mut app.dialog_scroll, message);
    }
}

struct Message {
    title: &'static str,
    body: String,
    action: &'static str,
    color: Color,
    buttons: Buttons,
}

enum Buttons {
    Cancel,
    Close,
    // Keep Review and the following confirmation at different click positions.
    OffsetConfirm,
    Cell { null: bool },
    Transactions(&'static [Transaction]),
    Scripts(&'static [Script]),
}

impl Message {
    fn new(title: &'static str, body: String, action: &'static str, color: Color) -> Self {
        Self {
            title,
            body,
            action,
            color,
            buttons: Buttons::Cancel,
        }
    }

    fn with_buttons(mut self, buttons: Buttons) -> Self {
        self.buttons = buttons;
        self
    }
}

impl Canvas<'_, '_> {
    fn message(&mut self, r: Rect, scroll: &mut u16, message: Message) {
        let Message {
            title,
            body,
            action,
            color,
            buttons,
        } = message;
        let w = (r.width - 6).min(76);
        let p = Paragraph::new(body)
            .wrap(Wrap { trim: false })
            .style(ink(FG));
        let lines = p.line_count(w - 6);
        let h = (lines + 6).min((r.height - 2) as usize) as u16;
        let b = Rect::new((r.width - w) / 2, (r.height - h) / 2, w, h);
        self.f.render_widget(Clear, b);
        self.f.render_widget(
            Block::bordered()
                .style(ink(FG))
                .border_style(ink(color))
                .title(title),
            b,
        );
        *scroll = (*scroll).min(lines.saturating_sub((h - 6) as usize) as u16);
        self.f.render_widget(
            p.scroll((*scroll, 0)),
            Rect::new(b.x + 3, b.y + 2, w - 6, h - 6),
        );
        let y = b.bottom() - 3;
        let x = if matches!(buttons, Buttons::OffsetConfirm) {
            b.x + 26
        } else {
            b.right() - 3 - action.width() as u16
        };
        self.button(x, y, action, ink(color).bold(), Confirm);
        self.message_buttons(b.x + 3, y, buttons);
    }

    fn message_buttons(&mut self, mut x: u16, y: u16, buttons: Buttons) {
        match buttons {
            Buttons::Transactions(actions) => {
                for &action in actions {
                    let label = match action {
                        Transaction::Begin => " b Begin ",
                        Transaction::Commit => " c Commit ",
                        Transaction::Rollback => " r Rollback ",
                    };
                    self.button(x, y, label, ink(CYAN).bold(), ReviewTransaction(action));
                    x += label.len() as u16 + 2;
                }
            }
            Buttons::Scripts(actions) => {
                for &action in actions {
                    let label = format!(
                        " {}  {} ",
                        scripting::Menu::shortcut(action),
                        action.label()
                    );
                    let color = if action == Script::Drop { RED } else { CYAN };
                    self.button(x, y, &label, ink(color).bold(), Generate(action));
                    x += label.len() as u16 + 2;
                }
            }
            Buttons::Close => self.button(x, y, " Esc Close ", selected(), Dismiss),
            Buttons::Cancel | Buttons::OffsetConfirm | Buttons::Cell { .. } => {
                self.button(x, y, " Esc  Cancel ", selected(), Dismiss);
                if let Buttons::Cell { null } = buttons {
                    self.button(x + 17, y, " Clear ", ink(CYAN), ClearValue);
                    self.button(
                        x + 26,
                        y,
                        if null { " Use value " } else { " Set NULL " },
                        ink(CYAN),
                        ToggleNull,
                    );
                }
            }
        }
    }
}
