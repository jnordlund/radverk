//! A procedure form is bound to the selected Objects node, never the active editor.
mod presets;
use crate::{
    app::{Action, App, Dialog},
    dialog::input,
    query::ReviewBody,
    workspace::{Catalog, Job, poll, start},
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
pub(crate) use presets::Session;
use presets::{Entry, Restored};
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
    Replace,
    DeleteSet,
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
    Listed(Vec<Entry>),
    Deleted,
    Recalled(Signature, Restored),
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Preset {
    New,
    List,
    Replace,
    Delete,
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
    pub preset: Option<Preset>,
    pub set_name: String,
    pub sets: Vec<Entry>,
    pub set_index: usize,
    pub needs_review: Vec<bool>,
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

fn load_signature(
    p: &Profile,
    login: db::Login,
    stop: CancellationToken,
    obj: &Object,
) -> radverk::storage::Result<Signature> {
    #[cfg(test)]
    if p.id == "inspection-fixture" {
        return Ok(crate::inspection::fixtures::procedure_signature());
    }
    db::read_cancellable(p, login, stop, async |db| procedure::load(db, obj).await)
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
            set_name: String::new(),
            sets: vec![],
            set_index: 0,
            needs_review: vec![],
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
            Ok(Reply::Loaded(s)) => {
                let restored = self.procedure_inputs.restore(p, &s);
                p.install(s, restored);
            }
            Ok(Reply::Listed(sets)) => {
                p.sets = sets;
                p.set_index = 0;
                p.preset = Some(Preset::List);
                p.message = if p.sets.is_empty() {
                    "No saved sets for this procedure."
                } else {
                    ""
                };
            }
            Ok(Reply::Deleted) => {
                p.sets.remove(p.set_index);
                p.set_index = p.set_index.min(p.sets.len().saturating_sub(1));
                p.preset = Some(Preset::List);
                p.message = "Set deleted. The name is available again.";
            }
            Ok(Reply::Saved) => {
                p.preset = None;
                p.include.fill(false);
                p.message = "Set saved locally. Nothing executed."
            }
            Ok(Reply::Recalled(s, values)) => {
                let changed = values.changed;
                p.install(s, Some(values));
                p.preset = None;
                if !changed {
                    p.message = "Set recalled. Omitted fields are unset. Nothing executed.";
                }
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
                    self.procedure_inputs.remember(p);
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
            if p.job.is_none()
                && let Some(mode) = p.preset.take()
            {
                if matches!(mode, Preset::Replace | Preset::Delete) {
                    p.preset = Some(Preset::List);
                }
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
        let (p, login, stop, obj) = (
            self.profile.clone(),
            self.login,
            self.stop.clone(),
            self.object.clone(),
        );
        self.job = Some(start(move || {
            load_signature(&p, login, stop, &obj).map(Reply::Loaded)
        }))
    }
    fn install(&mut self, s: Signature, restored: Option<Restored>) {
        let n = s.args.len();
        self.selected = 0;
        if let Some(values) = restored {
            self.inputs = values.inputs;
            self.needs_review = values.review;
            self.selected = self.needs_review.iter().position(|v| *v).unwrap_or(0);
            self.message = if values.changed {
                "Parameters changed. Check flagged fields and review before running."
            } else {
                "Last submitted inputs · This session only. Review before running."
            };
        } else {
            self.inputs = vec![Input::Missing; n];
            self.needs_review = vec![false; n];
            self.message = "";
        }
        self.drafts = vec![Input::Missing; n];
        self.include = vec![false; n];
        self.signature = Some(s)
    }
    fn set_command(&mut self, cmd: Command, mode: Preset) {
        use Command as C;
        self.message = "";
        if mode == Preset::List {
            if self.sets.is_empty() {
                self.message = "No saved sets for this procedure.";
                return;
            }
            match cmd {
                C::Step(d) => {
                    self.set_index = self
                        .set_index
                        .saturating_add_signed(d)
                        .min(self.sets.len() - 1)
                }
                C::Select(i) if i < self.sets.len() => self.set_index = i,
                C::Replace if !self.include.iter().any(|v| *v) => {
                    self.message = "Esc, then F4 to select fields for replacement."
                }
                C::Replace => self.preset = Some(Preset::Replace),
                C::DeleteSet => self.preset = Some(Preset::Delete),
                C::Apply => (),
                _ => return,
            }
        }
        if cmd != C::Apply {
            return;
        }
        let dir = match presets::directory(self) {
            Ok(dir) => dir,
            Err(e) => {
                self.message = e.message();
                return;
            }
        };
        match mode {
            Preset::New | Preset::Replace => {
                let entry = (mode == Preset::Replace).then(|| self.sets[self.set_index].clone());
                let name = entry
                    .as_ref()
                    .map_or_else(|| self.set_name.clone(), |e| e.name.clone());
                let saved = self.snapshot(true);
                self.message = "Saving set…";
                self.job = Some(start(move || {
                    presets::save(&dir, &name, saved, entry.as_ref()).map(|_| Reply::Saved)
                }));
            }
            Preset::Delete => {
                let entry = self.sets[self.set_index].clone();
                self.message = "Deleting set…";
                self.job = Some(start(move || entry.delete(&dir).map(|_| Reply::Deleted)));
            }
            Preset::List => {
                let entry = self.sets[self.set_index].clone();
                self.message = "Checking parameters…";
                let (p, login, stop, obj) = (
                    self.profile.clone(),
                    self.login,
                    self.stop.clone(),
                    self.object.clone(),
                );
                self.job = Some(start(move || {
                    let fresh = load_signature(&p, login, stop, &obj)?;
                    let values = entry.recall(&dir, &fresh)?;
                    Ok(Reply::Recalled(fresh, values))
                }));
            }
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
        if let Some(mode) = self.preset {
            return self.set_command(c, mode);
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
                self.needs_review[i] = false;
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
                self.needs_review[i] = false;
                self.inputs[i] = if c == Empty {
                    Input::Value(String::new())
                } else {
                    Input::Missing
                };
                self.drafts[i] = Input::Missing;
                self.include[i] = false;
            }
            Toggle(j) if j < n => self.include[j] = !self.include[j],
            Preset(save) if !save || n > 0 => {
                if save && !self.include.iter().any(|keep| *keep) {
                    self.message = "Use F4 to include at least one parameter in the set.";
                    return;
                }
                if save {
                    self.set_name.clear();
                    self.preset = Some(crate::procedure::Preset::New);
                } else {
                    let dir = match presets::directory(self) {
                        Ok(dir) => dir,
                        Err(e) => {
                            self.message = e.message();
                            return;
                        }
                    };
                    let s = s.clone();
                    self.message = "Listing saved sets…";
                    self.job = Some(start(move || presets::list(&dir, &s).map(Reply::Listed)));
                }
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
        let value = if let Some(mode) = self.preset {
            if mode != Preset::New {
                return;
            }
            &mut self.set_name
        } else if let Some(input) = self.inputs.get_mut(self.selected) {
            self.needs_review[self.selected] = false;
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
            Enter if self.preset.is_some() => C::Apply,
            Up if self.preset == Some(Preset::List) => C::Step(-1),
            Down if self.preset == Some(Preset::List) => C::Step(1),
            Delete if self.preset == Some(Preset::List) => C::DeleteSet,
            F(2) if self.preset == Some(Preset::List) => C::Replace,
            Backspace => {
                self.edit("", true);
                return None;
            }
            Char(c) if (k.modifiers - KeyModifiers::SHIFT).is_empty() => {
                self.edit(&c.to_string(), false);
                return None;
            }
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
