use super::{Command::*, DROP_CHOICES, Form, Operation, State};
use crate::{
    app::Action::{self, *},
    dialog::input,
};
use crossterm::event::{KeyCode::*, KeyEvent, KeyEventKind, KeyModifiers as Mods};

impl Form {
    pub fn paste(&mut self, text: &str) {
        if let Some(view) = &mut self.inspector {
            if let super::Inspector::Filter(term) = view
                && !text.chars().any(char::is_control)
                && term.len() + text.len() <= 256
            {
                term.push_str(text);
            }
            return;
        }
        if self.history.is_some() {
            return;
        }
        if self.operation != Operation::Delete && text.chars().any(char::is_control) {
            self.error = "Paste a single line without tabs.";
        } else if let Some(field) = self.field() {
            field.push_str(text);
        }
    }

    pub fn key(&mut self, k: KeyEvent, scroll: &mut u16) -> Option<Action> {
        let press = k.kind == KeyEventKind::Press;
        if let Some(view) = &mut self.inspector {
            match k.code {
                Esc | Enter => return Some(FullReport.into()),
                Home => *scroll = 0,
                End => *scroll = u16::MAX,
                PageUp => *scroll = scroll.saturating_sub(8),
                PageDown => *scroll = scroll.saturating_add(8),
                Char(_) | Backspace => {
                    if let super::Inspector::Filter(term) = view {
                        *scroll = 0;
                        if term.len() < 256
                            || k.code == Backspace
                            || k.modifiers.contains(Mods::CONTROL)
                        {
                            return input::text_key(k, scroll, || Some(term));
                        }
                    }
                }
                _ => return input::message_key(k, scroll),
            }
            return None;
        }
        if press
            && matches!(
                self.state,
                State::Review {
                    plan: super::Plan::Publish(_)
                }
            )
        {
            match k.code {
                F(4) => return Some(ReportFilter.into()),
                F(5) => return Some(ReportSql.into()),
                F(8) if self.selected.is_some() => return Some(BeforeCompare.into()),
                _ => {}
            }
        }
        if self.history.is_some() {
            return match k.code {
                F(4) | Esc => Some(PublicationHistory.into()),
                Enter => None,
                _ => input::message_key(k, scroll),
            };
        }
        let publish =
            press && matches!(self.state, State::Edit) && self.operation == Operation::Publish;
        let command = match k.code {
            F(4) if press
                && self.operation == Operation::Compare
                && matches!(self.state, State::Edit) =>
            {
                InteractiveCompare
            }
            F(3) | F(4)
                if press
                    && self.operation == Operation::Backup
                    && matches!(self.state, State::Edit) =>
            {
                if k.code == F(3) {
                    BackupFilename
                } else {
                    PublicationHistory
                }
            }
            F(4) if publish => PublicationHistory,
            F(7) if publish && self.selected.is_some() => BeforeBackup,
            F(8) if publish && self.selected.is_some() => BeforeCompare,
            Char('m')
                if press
                    && k.modifiers.is_empty()
                    && matches!(self.state, State::Running { .. }) =>
            {
                Minimize
            }
            Char('y')
                if press
                    && k.modifiers.is_empty()
                    && self.activity.is_some()
                    && matches!(self.state, State::Running { .. } | State::Done(_)) =>
            {
                CopyActivity
            }
            Tab | BackTab if self.editing_delete() => {
                let back = k.code == BackTab || k.modifiers.contains(Mods::SHIFT);
                DropFocus(if back { -1 } else { 1 })
            }
            Char(' ' | 's') if self.editing_delete() && press && k.modifiers.is_empty() => {
                if k.code == Char('s') {
                    PreviewDrop
                } else {
                    DROP_CHOICES[self.drop_focus]
                }
            }
            F(2) if press
                && self.package_operation()
                && matches!(
                    self.state,
                    State::Edit
                        | State::Review {
                            plan: super::Plan::Publish(_)
                        }
                ) =>
            {
                ToggleDiagnostics
            }
            F(3) if press && self.operation == Operation::Publish => TogglePublishMode,
            F(3) if press => ToggleDisconnect,
            F(4) if press => ToggleHistoryCleanup,
            Char('r') if self.can_retry_delete() => DeleteOptions,
            F(6) => return Some(Cancel),
            Tab | BackTab if matches!(self.state, State::Report(_)) => ToggleActivity,
            Tab | BackTab => DatabaseField(!self.editing_file),
            _ if self.show_activity
                && let Some(log) = &self.activity
                && let Some(delta) = input::scroll_delta(k.code, log.page) =>
            {
                ScrollActivity(delta)
            }
            _ if self.editing_delete() || matches!(self.state, State::Review { .. }) => {
                return self.review_key(k, scroll);
            }
            Up | Down
                if k.modifiers.is_empty()
                    && matches!(self.state, State::Edit)
                    && self.has_two_fields() =>
            {
                DatabaseField(!self.editing_file)
            }
            _ => return input::text_key(k, scroll, || self.field()),
        };
        Some(command.into())
    }

    fn review_key(&mut self, k: KeyEvent, scroll: &mut u16) -> Option<Action> {
        if self.operation == Operation::Publish {
            match k.code {
                Enter if self.needs_target_check() => {
                    self.target_checked = k.kind == KeyEventKind::Press
                        && k.modifiers.is_empty()
                        && !self.name.is_empty()
                        && self.typed_target == self.name;
                    self.approval.invalidate();
                }
                Char(_) | Backspace if self.needs_target_check() => {
                    self.approval.invalidate();
                    return input::text_key(k, scroll, || Some(&mut self.typed_target));
                }
                Home => *scroll = 0,
                End => *scroll = u16::MAX,
                PageDown => *scroll = scroll.saturating_add(5),
                PageUp => *scroll = scroll.saturating_sub(5),
                _ => return input::confirmation_key(k, scroll),
            }
            return None;
        }
        input::confirmation_key(k, scroll)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::query_fixture;

    #[test]
    fn inspecting_a_report_cannot_approve_or_type_a_prod_name() {
        let app = query_fixture("PROD");
        let mut f = Form::new(&app.sources[0], Operation::Publish, None);
        f.inspector = Some(super::super::Inspector::Filter(String::new()));
        f.paste("Orders");
        assert_eq!(f.key(KeyEvent::new(Char('y'), Mods::NONE), &mut 0), None);
        assert!(f.typed_target.is_empty());
        assert_eq!(
            f.key(KeyEvent::new(Enter, Mods::NONE), &mut 0),
            Some(FullReport.into())
        );
        f.inspector = Some(super::super::Inspector::Sql);
        assert_eq!(f.key(KeyEvent::new(Char('y'), Mods::NONE), &mut 0), None);
    }

    #[test]
    fn prod_publish_needs_an_exact_fresh_name_before_y() {
        let app = query_fixture("PROD");
        let mut f = Form::new(&app.sources[0], Operation::Publish, None);
        f.name = "City".into();
        let press = |f: &mut Form, code| f.review_key(KeyEvent::new(code, Mods::NONE), &mut 0);
        for c in "city".chars() {
            assert!(press(&mut f, Char(c)).is_none());
        }
        press(&mut f, Enter);
        assert!(f.needs_target_check());
        f.review_key(KeyEvent::new(Char('u'), Mods::CONTROL), &mut 0);
        for c in "City".chars() {
            assert!(press(&mut f, Char(c)).is_none());
        }
        assert!(f.needs_target_check());
        assert!(press(&mut f, Enter).is_none());
        assert!(!f.needs_target_check());
        assert_eq!(press(&mut f, Char('y')), Some(Confirm));
        f.name.push('2');
        assert!(f.needs_target_check());
        f.name.pop();
        f.transition(State::Edit);
        assert!(f.needs_target_check() && f.typed_target.is_empty());
        f.profile.environment = radverk::storage::Environment::Dev;
        assert!(!f.needs_target_check());
    }
}
