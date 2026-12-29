//! A procedure form is bound to the selected Objects node, never the active editor.
mod presets;
use crate::{
    app::{Action, App, Dialog},
    dialog::input,
    query::ReviewBody,
    workspace::{Catalog, Job, poll, start},
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use radverk::{
    db::{
        self, Kind, Object,
        procedure::{self, Call, Input, MAX_INPUT, Signature},
    },
    storage::Profile,
};
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Back,
    Select(usize),
    Step(isize),
    Mode(isize),
    Toggle(usize),
    Preset(bool),
    Apply,
    Review,
    Script,
    Clear,
    Empty,
}
impl From<Command> for Action {
    fn from(cmd: Command) -> Self {
        Self::ProcedureCommand(cmd)
    }
}
enum Reply {
    Loaded(Signature),
    Saved,
    Recalled(Vec<Input>),
}
pub struct Panel {
    target: usize,
    row: usize,
    catalog: Catalog,
    pub profile: Profile,
    login: db::Login,
    pub object: Object,
    pub signature: Option<Signature>,
    pub inputs: Vec<Input>,
    pub include: Vec<bool>,
    drafts: Vec<Input>,
    pub selected: usize,
    pub preset: Option<(bool, String)>,
    pub review: Option<(ReviewBody, Call)>,
    pub message: &'static str,
    job: Option<Job<Reply>>,
    stop: CancellationToken,
}
impl Drop for Panel {
    fn drop(&mut self) {
        self.stop.cancel()
    }
}
fn valid_text(s: &str) -> bool {
    s.len() <= MAX_INPUT && !s.chars().any(char::is_control)
}

impl App {
    pub fn open_procedure(&mut self) {
        let Some(s) = self
            .sources
            .get(self.target)
            .filter(|s| !s.retired && self.databases.is_none())
        else {
            return;
        };
        let Some(object) = s.object(self.table).filter(|o| o.kind == Kind::Procedure) else {
            self.notice = "Select a stored procedure first.".into();
            return;
        };
        if s.profile.editor.read_only {
            self.notice = "Read-only profile. Procedure execution is disabled.".into();
            return;
        }
        let mut p = Panel {
            target: self.target,
            row: self.table,
            catalog: s.catalog.clone(),
            profile: s.profile.clone(),
            login: s.login,
            object: object.clone(),
            signature: None,
            inputs: vec![],
            include: vec![],
            drafts: vec![],
            selected: 0,
            preset: None,
            review: None,
            message: "Reading parameters…",
            job: None,
            stop: CancellationToken::new(),
        };
        p.load();
        self.dialog = Some(Dialog::Procedure(Box::new(p)));
    }
    pub fn procedure_tick(&mut self) {
        let Some(Dialog::Procedure(p)) = &mut self.dialog else {
            return;
        };
        if !p.valid(self.target, self.table, &self.sources) || self.databases.is_some() {
            self.dialog = None;
            self.notice = "Objects changed. Reopen the procedure and review.".into();
            return;
        }
        let Some(reply) = poll(&mut p.job) else {
            return;
        };
        match reply {
            Err(e) => p.message = e.message(),
            Ok(Reply::Loaded(s)) => p.install(s),
            Ok(Reply::Saved) => {
                p.preset = None;
                p.include.fill(false);
                p.message = "Set saved locally. Nothing executed."
            }
            Ok(Reply::Recalled(values)) => {
                p.inputs = values;
                p.drafts.fill(Input::Missing);
                p.include.fill(false);
                p.selected = 0;
                p.preset = None;
                p.message = "Set recalled. Check missing values before review."
            }
        }
    }
    pub fn procedure_action(&mut self, action: Action) {
        let Some(Dialog::Procedure(p)) = &mut self.dialog else {
            return;
        };
        if !p.valid(self.target, self.table, &self.sources) || self.databases.is_some() {
            self.dialog = None;
            self.notice = "Target changed. Reopen the procedure and review.".into();
            return;
        }
        if p.review.is_some() {
            match action {
                Action::Dismiss => {
                    p.review = None;
                    p.message = "Review cancelled. Nothing executed."
                }
                Action::Confirm => {
                    let (_, call) = p.review.take().unwrap();
                    let target = p.target;
                    let name = format!("EXEC {}", p.object.label());
                    self.dialog = None;
                    self.run_procedure(target, &name, call);
                }
                _ => {}
            }
            return;
        }
        let Action::ProcedureCommand(c) = action else {
            return;
        };
        if c == Command::Back {
            if p.job.is_none() && p.preset.take().is_some() {
                p.message = "";
                return;
            }
            self.dialog = None;
        } else if p.job.is_none() {
            if c == Command::Script && p.preset.is_none() {
                self.dialog = None;
                self.scripts();
                self.generate_script(db::script::Script::Exec)
            } else {
                p.command(c)
            }
        }
    }
}
impl Panel {
    fn valid(&self, target: usize, row: usize, sources: &[crate::workspace::Source]) -> bool {
        target == self.target
            && row == self.row
            && sources.get(target).is_some_and(|s| {
                !s.retired
                    && s.profile == self.profile
                    && Arc::ptr_eq(&s.catalog, &self.catalog)
                    && s.object(row) == Some(&self.object)
            })
    }
    pub fn busy(&self) -> bool {
        self.job.is_some()
            || self
                .review
                .as_ref()
                .is_some_and(|(r, _)| r.pending.is_some())
    }
    fn load(&mut self) {
        #[cfg(test)]
        if self.profile.id == "inspection-fixture" {
            self.install(crate::inspection::fixtures::procedure_signature());
            return;
        }
        let (p, login, stop, obj) = (
            self.profile.clone(),
            self.login,
            self.stop.clone(),
            self.object.clone(),
        );
        self.job = Some(start(move || {
            db::read_cancellable(&p, login, stop, async |db| {
                procedure::load(db, &obj).await.map(Reply::Loaded)
            })
        }))
    }
    fn install(&mut self, s: Signature) {
        self.message = if s.args.iter().any(|a| !a.supported()) {
            "Unsupported type. F8 opens an editable EXEC script."
        } else {
            ""
        };
        self.inputs = vec![Input::Missing; s.args.len()];
        self.drafts = vec![Input::Missing; s.args.len()];
        self.include = vec![false; s.args.len()];
        self.signature = Some(s)
    }
    fn apply(&mut self) {
        let Some((save, name)) = &self.preset else {
            return;
        };
        let Some(s) = self.signature.clone() else {
            return;
        };
        let path = match presets::path(&self.profile, &self.object, name) {
            Ok(p) => p,
            Err(e) => {
                self.message = e.message();
                return;
            }
        };
        if *save {
            let inputs = self
                .inputs
                .iter()
                .zip(&self.include)
                .map(|(v, keep)| if *keep { v.clone() } else { Input::Missing })
                .collect();
            self.message = "Saving set…";
            self.job = Some(start(move || {
                presets::save(&path, &s, inputs).map(|_| Reply::Saved)
            }));
        } else {
            self.message = "Checking signature…";
            let (p, login, stop, obj) = (
                self.profile.clone(),
                self.login,
                self.stop.clone(),
                self.object.clone(),
            );
            self.job = Some(start(move || {
                let fresh = db::read_cancellable(&p, login, stop, async |db| {
                    procedure::load(db, &obj).await
                })?;
                if s.stamp != fresh.stamp {
                    return Err("Procedure changed. Reopen before recalling a set.".into());
                }
                presets::recall(&path, &fresh).map(Reply::Recalled)
            }))
        }
    }
    pub fn destination(&self) -> String {
        let p = &self.profile;
        format!(
            "{} · {} · {} / {}",
            p.environment,
            p.name,
            p.endpoint(),
            p.database
        )
    }
    fn command(&mut self, c: Command) {
        use Command::*;
        if self.preset.is_some() {
            if c == Apply {
                self.apply()
            }
            return;
        }
        let Some(s) = &self.signature else { return };
        self.message = "";
        let i = self.selected;
        let n = self.inputs.len();
        match c {
            Review => match s.prepare(&self.inputs) {
                Ok(call) => {
                    let text = format!(
                        "@rv_name = {}\n{}\n── SQL · Check signature, then execute ──\n{}",
                        s.name, call.bindings, call.sql
                    );
                    let body = ReviewBody::new(&self.destination(), &text);
                    self.review = Some((body, call));
                }
                Err((row, msg)) => {
                    self.selected = row;
                    self.message = msg
                }
            },
            Select(row) if row < n => self.selected = row,
            Step(d) if n > 0 => self.selected = i.saturating_add_signed(d).min(n - 1),
            Mode(d) if n > 0 => {
                let mode: isize = match self.inputs[i] {
                    Input::Value(_) | Input::Missing => 0,
                    Input::Null => 1,
                    Input::Default => 2,
                };
                if mode == 0 {
                    self.drafts[i] = std::mem::take(&mut self.inputs[i]);
                }
                self.inputs[i] = match (mode + d).rem_euclid(3) {
                    1 => Input::Null,
                    2 => Input::Default,
                    _ => std::mem::take(&mut self.drafts[i]),
                };
            }
            Clear | Empty if n > 0 => {
                self.inputs[i] = if c == Empty {
                    Input::Value(String::new())
                } else {
                    Input::Missing
                };
                self.drafts[i] = Input::Missing;
                self.include[i] = false;
            }
            Toggle(j) if j < n => self.include[j] = !self.include[j],
            Preset(save) if n > 0 => {
                if save && !self.include.iter().any(|keep| *keep) {
                    self.message = "Use F4 to include at least one parameter in the set.";
                    return;
                }
                self.preset = Some((save, String::new()))
            }
            _ => {}
        }
    }
    pub fn edit(&mut self, text: &str, backspace: bool) {
        if self.busy() || self.review.is_some() {
            return;
        }
        if !valid_text(text) {
            self.message = "Use a single line of up to 4096 bytes.";
            return;
        }
        let value = if let Some((_, name)) = &mut self.preset {
            name
        } else if let Some(input) = self.inputs.get_mut(self.selected) {
            if !matches!(input, Input::Value(_)) {
                if backspace || text.is_empty() {
                    return;
                }
                self.drafts[self.selected] = Input::Missing;
                *input = Input::Value(String::new())
            }
            let Input::Value(s) = input else {
                unreachable!()
            };
            s
        } else {
            return;
        };
        self.message = "";
        if backspace {
            value.pop();
        } else if value.len() + text.len() <= MAX_INPUT {
            value.push_str(text)
        } else {
            self.message = "Use a single line of up to 4096 bytes."
        }
    }
    pub fn key(&mut self, k: KeyEvent) -> Option<Action> {
        use Command as C;
        use KeyCode::*;
        if let Some((r, _)) = &self.review {
            return input::review_key(k, r.page);
        }
        let cmd = match k.code {
            Esc | F(6) => C::Back,
            _ if self.job.is_some() => return None,
            Backspace => {
                self.edit("", true);
                return None;
            }
            Char(c) if (k.modifiers - KeyModifiers::SHIFT).is_empty() => {
                self.edit(&c.to_string(), false);
                return None;
            }
            Enter if self.preset.is_some() => C::Apply,
            _ if self.preset.is_some() => return None,
            Up | BackTab => C::Step(-1),
            Down | Tab | Enter => C::Step(1),
            Left => C::Mode(-1),
            Right => C::Mode(1),
            Delete => C::Clear,
            F(2) => C::Preset(true),
            F(3) => C::Preset(false),
            F(4) => C::Toggle(self.selected),
            F(5) => C::Review,
            F(7) => C::Empty,
            F(8) => C::Script,
            _ => return None,
        };
        Some(cmd.into())
    }
}
