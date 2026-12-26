//! Filter by driver event boundaries. A PRINT can look exactly like an error
//! and a single SQL Server error can occupy several lines.
use super::{App, Query, Tab};
use radverk::db::execution::Diagnostic;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Command {
    Filter,
    Step(bool),
    Copy(bool),
    Ask,
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Filter {
    #[default]
    All,
    Errors,
    Warnings,
    Info,
}

#[derive(Default)]
pub struct Review {
    pub(super) events: Vec<Diagnostic>,
    filter: Filter,
    selected: usize,
    pub reveal: bool,
}

impl Review {
    pub fn warning_count(&self) -> usize {
        self.events.iter().filter(|d| d.warning).count()
    }
    pub fn label(&self) -> &'static str {
        match self.filter {
            Filter::All => "All",
            Filter::Errors => "Errors",
            Filter::Warnings => "Warnings",
            Filter::Info => "Info",
        }
    }

    fn errors(&self) -> impl Iterator<Item = &Diagnostic> {
        self.events.iter().filter(|e| !e.warning)
    }

    fn active(&self) -> Option<&Diagnostic> {
        if matches!(self.filter, Filter::Warnings | Filter::Info) {
            return None;
        }
        self.errors().nth(self.selected)
    }

    pub fn position(&self) -> Option<(usize, usize)> {
        self.active()?;
        Some((self.selected + 1, self.errors().count()))
    }
}

#[derive(Default)]
pub struct Display {
    pub text: String,
    pub links: Vec<(usize, usize)>,
    pub selected: Option<usize>,
}

impl Query {
    // All driver offsets refer to the unadorned buffer. Keep the SQLCMD
    // source prefix inside its error, shifting later messages by its length.
    pub(super) fn append_messages(
        &mut self,
        text: &str,
        errors: Vec<(usize, usize)>,
        mut events: Vec<Diagnostic>,
    ) {
        self.errors.clear();
        let mut start = 0;
        let mut pending = events.iter_mut().peekable();
        for (byte, line) in errors {
            let shift = self.messages.len() - start;
            while let Some(d) = pending.next_if(|d| d.range.start < byte) {
                d.range.start += shift;
                d.range.end += shift;
            }
            self.messages.push_str(&text[start..byte]);
            start = byte;
            let prefix = self.messages.len();
            self.errors.push((prefix, line - self.source_offset));
            if let Some(sources) = &self.sources
                && let Some((file, number)) = sources.location(line)
            {
                let label = sources.label(file).replace(char::is_control, "�");
                self.messages
                    .push_str(&format!("{label}:{number} · Expanded SQL · "));
            }
            if let Some(d) = pending.next_if(|d| d.range.start == byte) {
                d.range.end += self.messages.len() - byte;
                d.range.start = prefix;
            }
        }
        let shift = self.messages.len() - start;
        for d in pending {
            d.range.start += shift;
            d.range.end += shift;
        }
        self.messages.push_str(&text[start..]);
        self.review.events = events;
    }

    pub fn error_line(&self) -> Option<usize> {
        if self.review.events.is_empty() && self.review.filter == Filter::All {
            return self.errors.first().map(|&(_, line)| line);
        }
        let offset = self.review.active()?.range.start;
        self.errors
            .iter()
            .find(|&&(byte, _)| byte == offset)
            .map(|&(_, line)| line)
    }

    pub fn message_display(&self, mut header: String, sql: &str) -> Display {
        let filter = self.review.filter;
        let active = self.review.active().map(|e| e.range.start);
        if filter == Filter::All {
            header.push_str(&self.messages);
            header.push('\n');
            header.push_str(sql);
            return Display {
                text: header,
                links: self.errors.clone(),
                selected: active,
            };
        }
        let mut view = Display::default();
        let mut start = self.message_start;
        let mut links = self.errors.iter().peekable();
        for e in &self.review.events {
            if filter == Filter::Info {
                view.text.push_str(&self.messages[start..e.range.start]);
            } else if e.warning == (filter == Filter::Warnings) {
                if active == Some(e.range.start) {
                    view.selected = Some(view.text.len());
                }
                while links.next_if(|(at, _)| *at < e.range.start).is_some() {}
                if let Some(&(_, line)) = links.next_if(|(at, _)| *at == e.range.start) {
                    view.links.push((view.text.len(), line));
                }
                view.text.push_str(&self.messages[e.range.clone()]);
            }
            start = e.range.end;
        }
        if filter == Filter::Info {
            view.text.push_str(&self.messages[start..]);
        }
        if view.text.trim().is_empty() {
            view.text = "No matching messages".into();
        }
        header.push_str(&view.text);
        view.text = header;
        view
    }
}

impl Tab {
    pub fn selected_error(&self) -> Option<&str> {
        if self.query_running() || !self.grid.messages {
            return None;
        }
        self.query
            .messages
            .get(self.query.review.active()?.range.clone())
            .map(str::trim_end)
    }

    pub fn submitted_sql(&self) -> Option<&str> {
        (!self.query.private_sql
            && !self.last_sql.is_empty()
            && self.query.submitted_scope != "Transaction control")
            .then_some(self.last_sql.as_str())
    }

    pub fn error_copy(&self, with_sql: bool) -> Option<String> {
        let error = self.selected_error()?;
        if with_sql {
            Some(format!("{error}\n\n{}", self.submitted_sql()?))
        } else {
            Some(error.into())
        }
    }
}

impl App {
    pub fn message_action(&mut self, command: Command) {
        use Command::*;
        if !self.tab().grid.messages || !self.tab().query.has_output() || self.tab().query_running()
        {
            return;
        }
        match command {
            Filter => {
                let query = &mut self.active().query;
                let r = &mut query.review;
                r.filter = match r.filter {
                    self::Filter::All => self::Filter::Errors,
                    self::Filter::Errors => self::Filter::Warnings,
                    self::Filter::Warnings => self::Filter::Info,
                    self::Filter::Info => self::Filter::All,
                };
                query.scroll = 0;
                r.reveal = false;
                r.selected = 0;
            }
            Step(next) => {
                let r = &mut self.active().query.review;
                if let Some((_, count)) = r.position() {
                    r.selected = (r.selected + if next { 1 } else { count - 1 }) % count;
                    r.reveal = true;
                }
            }
            Copy(with_sql) => match self.tab().error_copy(with_sql) {
                Some(text) => self.copy_name(text),
                None => self.notice = "No matching error or SQL unavailable".into(),
            },
            Ask => self.ask_about_error(),
        }
    }
}
