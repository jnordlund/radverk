use super::*;
use crate::{
    document::{Document, Format},
    editor::Editor,
};
use crossterm::event::{
    Event, KeyCode, KeyCode::*, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEventKind,
};
use radverk::db::execution::Mode;
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Style},
    widgets::{Block, Clear},
};
use unicode_width::UnicodeWidthStr;

#[derive(Default, PartialEq, Eq, Clone, Copy)]
pub(super) enum Page {
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    Rex,
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    Codex,
    #[default]
    Sessions,
    Activity,
    Proposals,
}

#[derive(PartialEq, Eq)]
pub(crate) struct PanelScreen {
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    access: Option<usize>,
    confirm_live: Option<usize>,
    confirm_edit: Option<usize>,
    page: Page,
    detail: Option<usize>,
    editing: bool,
    activity: bool,
    sharing: Option<usize>,
    choosing_recipient: bool,
}

#[derive(Default)]
pub(super) struct Panel {
    pub(super) confirm_edit: Option<Edit>,
    confirm_live: Option<usize>,
    page: Page,
    cursor: usize,
    inbox_drafts: Vec<usize>,
    operation: Option<(usize, String)>,
    filter_client: Option<usize>,
    technical: Option<usize>,
    detail: Option<usize>,
    scroll: usize,
    editor: Option<Editor>,
    sharing: Option<(usize, share::Preview)>,
    pair: Option<String>,
    single_operator: bool,
    choosing_recipient: bool,
    pub message: String,
    pub(super) hits: Vec<(Rect, PanelHit)>,
}

#[derive(Clone, Copy)]
pub(super) enum PanelHit {
    Key(KeyCode),
    Row(usize),
}

impl Panel {
    // Match only the fixed navigation and shortcut lines, never agent text.
    fn shortcuts(&mut self, y: u16, text: &str, width: u16) {
        let mut x = 2;
        for item in text.split("   ") {
            let w = item.width() as u16;
            let key = match item.split_whitespace().next() {
                Some("Enter") => Some(Enter),
                Some("Esc") => Some(Esc),
                Some(s) if s.len() == 1 => s.chars().next().map(Char),
                _ => None,
            };
            if let Some(key) = key
                && x + w <= width.saturating_sub(2)
            {
                self.hits.push((Rect::new(x, y, w, 1), PanelHit::Key(key)));
            }
            x += w + 3;
        }
    }

    pub fn disconnected(&mut self, number: usize) {
        self.hits.clear();
        if self
            .confirm_edit
            .as_ref()
            .is_some_and(|edit| edit.client == number)
        {
            self.confirm_edit = None;
        }
        if self.confirm_live == Some(number) {
            self.confirm_live = None;
        }
        if self.sharing.as_ref().is_some_and(|(id, _)| *id == number) {
            self.sharing = None
        }
        self.message = format!("Session #{number} closed. Delivered content cannot be recalled.");
    }
    pub(super) fn page(&mut self, page: Page, len: usize) {
        self.hits.clear();
        self.page = page;
        self.single_operator = false;
        self.technical = None;
        self.choosing_recipient = false;
        self.pair = None;
        self.operation = None;
        self.filter_client = None;
        self.cursor = len.saturating_sub(1);
        self.detail = None;
        self.scroll = 0;
    }
}

impl Operation {
    fn request_cancel(&mut self, clients: &[Client]) -> bool {
        if self.status == "cancel requested" {
            return false;
        }
        let Some(client) = clients.iter().find(|c| c.number == self.client) else {
            return false;
        };
        // A Rex worker can finish while its response is still queued.
        // Leave the transport able to withdraw that exact response.
        let remote = || {
            self.duration.is_none()
                && client
                    .peer
                    .send(json!({"type":"cancel","operation":self.id}))
                    .is_ok()
        };
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        let sent = if client.rex.is_some() {
            client.database.cancel(&self.id)
        } else {
            remote()
        };
        #[cfg(not(any(target_os = "macos", target_os = "linux")))]
        let sent = remote();
        if sent {
            self.status = "cancel requested".into()
        }
        sent
    }
}
impl Hub {
    fn delivery_pending(&self, op: &Operation) -> bool {
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        {
            self.clients
                .iter()
                .find(|c| c.rex.is_some() && c.number == op.client)
                .is_some_and(|c| c.database.delivery_pending(&op.id))
        }
        #[cfg(not(any(target_os = "macos", target_os = "linux")))]
        {
            let _ = op;
            false
        }
    }
    pub(crate) fn query_jobs(
        &self,
    ) -> impl Iterator<Item = (uuid::Uuid, usize, &str, &str, &str, bool)> {
        self.activity
            .iter()
            .rev()
            .filter(|o| matches!(o.tool.as_str(), "query" | "explain"))
            .map(|o| {
                (
                    o.job_id,
                    o.client,
                    o.tool.as_str(),
                    o.started.as_str(),
                    o.status.as_str(),
                    o.duration.is_none() || self.delivery_pending(o),
                )
            })
    }
    pub(crate) fn cancel_job(&mut self, id: uuid::Uuid) -> bool {
        self.activity
            .iter_mut()
            .find(|op| op.job_id == id)
            .is_some_and(|op| op.request_cancel(&self.clients))
    }
}
impl App {
    pub(crate) fn open_agent_job(&mut self, id: uuid::Uuid) {
        if let Some(i) = self.agents.activity.iter().position(|o| o.job_id == id) {
            self.show_operation(i)
        } else {
            self.notice = "Agent activity expired.".into()
        }
    }
    pub(crate) fn review_agent_change(&mut self) {
        let Some(i) = self.agents.last_edit(self.tab()) else {
            self.notice = "No local change details for this document.".into();
            return;
        };
        self.show_operation(i)
    }
    fn show_operation(&mut self, i: usize) {
        let hub = &mut self.agents;
        let op = &hub.activity[i];
        hub.panel.page(Page::Activity, hub.activity.len());
        hub.panel.cursor = i;
        hub.panel.operation = Some((op.client, op.id.clone()));
        hub.panel.message.clear();
        self.dialog = Some(crate::app::Dialog::Agents(()));
    }
    pub(crate) fn open_inbox(&mut self) {
        self.dialog = Some(crate::app::Dialog::Agents(()));
        let hub = &mut self.agents;
        let panel = &mut hub.panel;
        panel.inbox_drafts = hub
            .clients
            .iter()
            .filter(|c| c.draft.is_some())
            .map(|c| c.number)
            .collect();
        panel.page(
            Page::Proposals,
            hub.proposals.len() + panel.inbox_drafts.len(),
        );
    }

    pub(crate) fn share_pair(&mut self, report: String) {
        self.share_plan(report, false)
    }
    pub(crate) fn share_plan(&mut self, report: String, single_operator: bool) {
        let hub = &mut self.agents;
        let Some(i) = hub.clients.iter().position(Client::accepts_pair) else {
            if let Some(crate::app::Dialog::Plan(p)) = &mut self.dialog {
                let message = "Connect an active Rex agent first. Nothing shared.";
                if let Some(c) = &mut p.comparison {
                    c.notice = message;
                } else {
                    p.share_notice = message;
                }
            }
            return;
        };
        hub.panel.page(Page::Sessions, hub.clients.len());
        hub.panel.cursor = i;
        hub.panel.choosing_recipient = true;
        hub.panel.pair = Some(report);
        hub.panel.single_operator = single_operator;
        hub.panel.message.clear();
        self.dialog = Some(crate::app::Dialog::Agents(()));
    }

    pub(crate) fn ask_about_error(&mut self) {
        if self.tab().selected_error().is_none() {
            self.notice = "Select a completed error first.".into();
            return;
        }
        let hub = &mut self.agents;
        let Some(i) = hub
            .clients
            .iter()
            .position(|c| !c.paused && !c.origin.is_empty() && !c.peer.closed())
        else {
            self.notice = "No active agent. Connect an agent first.".into();
            return;
        };
        hub.panel.page(Page::Sessions, hub.clients.len());
        hub.panel.cursor = i;
        hub.panel.choosing_recipient = true;
        hub.panel.message.clear();
        self.dialog = Some(crate::app::Dialog::Agents(()));
    }

    pub(crate) fn open_agents(&mut self) {
        self.agents.panel.choosing_recipient = false;
        self.dialog = Some(crate::app::Dialog::Agents(()));
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        if rex::available()
            && self.agents.clients.is_empty()
            && self.agents.invite.is_none()
            && self.agents.proposals.is_empty()
        {
            self.agents.panel.page(Page::Rex, 0);
            self.agents.rex.refresh();
        }
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    pub(crate) fn start_rex_demo(&mut self) {
        if std::env::var("RADVERK_REX_DEMO").as_deref() == Ok("1") && rex::available() {
            self.dialog = Some(crate::app::Dialog::Agents(()));
            self.agents.panel.page(Page::Codex, 0);
        }
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    pub(crate) fn manage_agent_action(&self) -> crate::app::Action {
        // Input cancels a one-time edit before dispatch. Retain only the session number.
        crate::app::Action::ManageAgent(self.agents.edit.as_ref().map(|edit| edit.client))
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    pub(crate) fn manage_rex(&mut self, edit_recipient: Option<usize>) {
        self.open_agents();
        let hub = &mut self.agents;
        if let Some(number) = edit_recipient.or(hub.live) {
            let Some(i) = hub.clients.iter().position(|c| c.number == number) else {
                hub.panel.page(Page::Sessions, 0);
                hub.panel.message = "Session disconnected.".into();
                return;
            };
            hub.panel.page(Page::Sessions, i + 1);
            if edit_recipient.is_some() && hub.live != Some(number) {
                hub.begin_access(i, &self.sources, &self.tabs[self.current], false);
            }
        } else if let Some(indicator) = hub.sharing_rex(&self.sources, &self.tabs[self.current]) {
            let i = indicator.index;
            hub.panel.page(Page::Sessions, i + 1);
            if indicator.current {
                hub.begin_access(i, &self.sources, &self.tabs[self.current], false);
            } else {
                hub.panel.message =
                    "Access on another target. Switch tabs or press r to revoke all.".into();
            }
        }
    }

    pub fn agent_input(&mut self, event: Event) {
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        if let Some(a) = self.agents.access.as_mut() {
            if a.input(event) {
                self.agents.cancel_access();
            }
            return;
        }
        let panel = &mut self.agents.panel;
        let event = match event {
            Event::Mouse(m)
                if m.kind == MouseEventKind::Down(MouseButton::Left) && m.modifiers.is_empty() =>
            {
                let Some((_, hit)) = panel
                    .hits
                    .iter()
                    .find(|(r, _)| r.contains((m.column, m.row).into()))
                    .copied()
                else {
                    return;
                };
                panel.hits.clear();
                let key = match hit {
                    PanelHit::Key(key) => key,
                    PanelHit::Row(i) => {
                        panel.cursor = i;
                        #[cfg(any(target_os = "macos", target_os = "linux"))]
                        if panel.page == Page::Rex {
                            Enter
                        } else {
                            return;
                        }
                        #[cfg(not(any(target_os = "macos", target_os = "linux")))]
                        return;
                    }
                };
                Event::Key(KeyEvent::new(key, KeyModifiers::NONE))
            }
            Event::Key(_) | Event::Resize(..) => {
                panel.hits.clear();
                event
            }
            _ => event,
        };
        let Event::Key(k) = event else {
            if let Event::Paste(text) = event
                && let Some(e) = &mut self.agents.panel.editor
                && text.len() + e.text().len() <= 131072
            {
                e.insert(&text)
            }
            return;
        };
        if k.kind == KeyEventKind::Release {
            return;
        }
        if self.agents.panel.operation.is_some() {
            self.operation_key(k);
            return;
        }
        let hub = &mut self.agents;
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        let rex_live = hub
            .clients
            .iter()
            .find(|c| c.database.has_sql())
            .map(|c| c.number);
        #[cfg(not(any(target_os = "macos", target_os = "linux")))]
        let rex_live: Option<usize> = None;
        let panel = &mut hub.panel;
        if let Some(edit) = &panel.confirm_edit {
            if k.kind == KeyEventKind::Press && k.modifiers.is_empty() {
                match k.code {
                    Char('y') if edit.current(&self.sources, &self.tabs[self.current]) => {
                        let mut approved = panel.confirm_edit.take().unwrap();
                        approved.created = Instant::now();
                        hub.edit = Some(approved);
                        hub.invite = None;
                        self.dialog = None;
                        self.focus(crate::app::Pane::Editor);
                        self.editing = true;
                        self.notice.clear();
                    }
                    Char('y') | Esc => {
                        panel.confirm_edit = None;
                        panel.message = "Edit cancelled.".into();
                    }
                    _ => {}
                }
            }
            return;
        }
        if let Some(number) = panel.confirm_live {
            if k.kind == KeyEventKind::Press && k.modifiers.is_empty() {
                match k.code {
                    Char('y') => {
                        hub.live = Some(number);
                        panel.message = "Live selection on · r to revoke".into();
                    }
                    Esc => panel.message = "Live sharing cancelled.".into(),
                    _ => return,
                }
                panel.confirm_live = None;
            }
            return;
        }
        if let Some((number, preview)) = &mut panel.sharing {
            match preview.key(k) {
                share::Decision::Stay => return,
                share::Decision::Cancel => panel.message = "Sharing cancelled.".into(),
                share::Decision::Share(text) => {
                    if let Some(client) = hub.clients.iter_mut().find(|c| {
                        c.number == *number && !c.paused && !c.origin.is_empty() && !c.peer.closed()
                    }) && let Some(snapshot) =
                        preview.snapshot(text, client, &self.sources, &self.tabs[self.current])
                    {
                        client.shared = Some(snapshot);
                        panel.message =
                            "Shared for 5 minutes. Revocation cannot recall delivered copies."
                                .into();
                    } else {
                        panel.message = "Agent unavailable. Nothing shared.".into();
                    }
                }
            }
            panel.sharing = None;
            return;
        }
        panel.message.clear();
        if let Some(i) = panel.detail {
            let p = &mut hub.proposals[i];
            p.expire();
            if p.state != State::Pending {
                panel.detail = None;
                panel.editor = None;
                panel.message = "Proposal no longer pending.".into();
                return;
            }
            if let Some(editor) = &mut panel.editor {
                match k.code {
                    Esc => panel.editor = None,
                    Char('s') if k.modifiers == KeyModifiers::CONTROL => {
                        let sql = editor.text();
                        if !proposal::clean(&sql, 65536) {
                            panel.message =
                                "Enter visible SQL up to 64 KiB without hidden characters.".into();
                            return;
                        }
                        if p.sql != sql {
                            p.sql = sql;
                            p.revision += 1;
                        }
                        panel.editor = None;
                        panel.scroll = 0;
                    }
                    _ if editor.text().len() <= 65536
                        || matches!(
                            k.code,
                            Backspace | Delete | Left | Right | Up | Down | Home | End
                        ) =>
                    {
                        editor.key(k)
                    }
                    _ => panel.message = "SQL too long. Delete text or press Esc.".into(),
                }
                return;
            }
            match k.code {
                Up => panel.scroll = panel.scroll.saturating_sub(1),
                Down => panel.scroll = panel.scroll.saturating_add(1),
                PageUp => panel.scroll = panel.scroll.saturating_sub(10),
                PageDown => panel.scroll = panel.scroll.saturating_add(10),
                Home => panel.scroll = 0,
                End => panel.scroll = usize::MAX,
                Esc => panel.detail = None,
                _ if k.kind != KeyEventKind::Press || !k.modifiers.is_empty() => {}
                Char('e') => panel.editor = Some(Editor::new(&p.sql)),
                Char('x') => {
                    p.finish(State::Rejected);
                    let _ = radverk::agent::policy::audit(
                        "proposal_review",
                        Some(&p.profile),
                        "rejected",
                    );
                    panel.message = "Rejected. No SQL sent.".into();
                    panel.detail = None;
                }
                F(5) | F(9) => {
                    let mode = if k.code == F(5) {
                        Mode::Run
                    } else {
                        Mode::Estimate
                    };
                    if let Err(message) = self.review_proposal(i, mode) {
                        self.agents.panel.message = message.into();
                    } else {
                        self.agents.panel.detail = None;
                    }
                }
                _ => {}
            }
            return;
        }
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        if hub.rex.busy() {
            if k.code == Esc {
                hub.rex.cancel();
                panel.page(Page::Sessions, hub.clients.len());
            }
            return;
        }
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        if panel.page == Page::Codex {
            if k.kind == KeyEventKind::Press && k.modifiers.is_empty() {
                match k.code {
                    Char('y') => {
                        panel.page(Page::Rex, 0);
                        hub.choose_rex(None, &self.sources, &self.tabs[self.current]);
                    }
                    Esc => {
                        panel.page(Page::Rex, 0);
                        hub.rex.refresh();
                    }
                    _ => {}
                }
            }
            return;
        }
        let activity: Vec<_> = hub
            .activity
            .iter()
            .enumerate()
            .filter(|(_, o)| panel.filter_client.is_none_or(|id| id == o.client))
            .map(|(i, _)| i)
            .collect();
        let len = match panel.page {
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            Page::Rex | Page::Codex => hub.rex.agents.len(),
            Page::Sessions => hub.clients.len(),
            Page::Activity => activity.len(),
            Page::Proposals => {
                hub.proposals.len() + hub.clients.iter().filter(|c| c.draft.is_some()).count()
            }
        };
        let last = len.saturating_sub(1);
        let i = panel.cursor;
        if panel.choosing_recipient {
            match k.code {
                Up => panel.cursor = i.saturating_sub(1),
                Down => panel.cursor = (i + 1).min(last),
                Esc => {
                    panel.choosing_recipient = false;
                    panel.pair = None;
                    self.dialog = None;
                }
                Enter if k.kind == KeyEventKind::Press && k.modifiers.is_empty() => {
                    let Some(c) = hub
                        .clients
                        .get(i)
                        .filter(|c| !c.paused && !c.origin.is_empty() && !c.peer.closed())
                    else {
                        panel.message = "Select an active agent.".into();
                        return;
                    };
                    if panel.pair.is_some() && !c.accepts_pair() {
                        panel.message = "Select an active Rex agent.".into();
                        return;
                    }
                    #[cfg(any(target_os = "macos", target_os = "linux"))]
                    if panel.single_operator
                        && let Some(report) = &panel.pair
                    {
                        let Some(preview) = share::Preview::operator(
                            c,
                            report,
                            &self.sources,
                            &self.tabs[self.current],
                        ) else {
                            panel.message =
                                "Plan access required for this run. Nothing shared.".into();
                            return;
                        };
                        panel.sharing = Some((c.number, preview));
                        panel.pair = None;
                        panel.choosing_recipient = false;
                        return;
                    }
                    if let Some(report) = panel.pair.take() {
                        panel.sharing = Some((c.number, share::Preview::pair(&c.label(), report)));
                        panel.choosing_recipient = false;
                    } else if let Some(preview) =
                        share::Preview::error(&self.tabs[self.current], &self.sources, c)
                    {
                        panel.sharing = Some((c.number, preview));
                        panel.choosing_recipient = false;
                    } else {
                        panel.message = "No access to this run’s messages. Nothing shared.".into();
                    }
                }
                _ => {}
            }
            return;
        }
        let inbox = panel.page == Page::Proposals;
        let selected_draft = if inbox {
            i.checked_sub(hub.proposals.len())
                .and_then(|offset| panel.inbox_drafts.get(offset))
                .and_then(|n| {
                    hub.clients
                        .iter()
                        .position(|c| c.number == *n && c.draft.is_some())
                })
        } else if panel.page == Page::Sessions && i < len && hub.clients[i].draft.is_some() {
            Some(i)
        } else {
            None
        };
        if panel.page == Page::Sessions
            && i < len
            && !hub.clients[i].origin.is_empty()
            && k.kind == KeyEventKind::Press
        {
            if k.code == Char('P') && (k.modifiers - KeyModifiers::SHIFT).is_empty() {
                let c = &mut hub.clients[i];
                if c.paused {
                    #[cfg(any(target_os = "macos", target_os = "linux"))]
                    if c.rex.is_some() {
                        hub.resume_rex(i);
                        return;
                    }
                    if !c.peer.closed() {
                        c.paused = false;
                        panel.message = "Workspace access resumed.".into();
                    }
                } else {
                    c.paused = true;
                    c.shared = None;
                    if hub.edit.as_ref().is_some_and(|e| e.client == c.number) {
                        hub.edit = None;
                    }
                    #[cfg(any(target_os = "macos", target_os = "linux"))]
                    c.database.invalidate();
                    panel.message = "Workspace paused · Existing copies cannot be recalled.".into();
                }
                return;
            }
            if hub.clients[i].paused && matches!(k.code, Enter | Char('e' | 's' | 'l')) {
                panel.message = "Session paused · Shift+P to resume.".into();
                return;
            }
        }
        match k.code {
            Up => panel.cursor = i.saturating_sub(1),
            Down => panel.cursor = (i + 1).min(last),
            Home => panel.cursor = 0,
            End => panel.cursor = last,
            _ if k.kind != KeyEventKind::Press || !k.modifiers.is_empty() => {}
            Esc => {
                hub.invite = None;
                self.dialog = None;
            }
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            Char('4') if rex::available() => {
                hub.invite = None;
                panel.page(Page::Rex, 0);
                hub.rex.refresh();
            }
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            Enter if panel.page == Page::Rex => {
                hub.choose_rex(Some(i), &self.sources, &self.tabs[self.current])
            }
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            Char('n') if panel.page == Page::Rex => {
                panel.message.clear();
                panel.page(Page::Codex, 0);
            }
            Char('1') => panel.page(Page::Sessions, hub.clients.len()),
            Char('2') => panel.page(Page::Activity, hub.activity.len()),
            Char('3') => self.open_inbox(),
            Char('p') if panel.page == Page::Sessions => hub.panel.message = hub.invite().into(),
            Char('d') if panel.page == Page::Sessions && i < len => hub.disconnect(i),
            Char('s')
                if panel.page == Page::Sessions && i < len && !hub.clients[i].origin.is_empty() =>
            {
                let recipient = hub.clients[i].label();
                let id = hub.clients[i].number;
                self.agents.panel.sharing = Some((id, share::Preview::new(self, &recipient)));
            }
            Char('e')
                if panel.page == Page::Sessions && i < len && !hub.clients[i].origin.is_empty() =>
            {
                let number = hub.clients[i].number;
                if self.tabs[self.current].agent_edits_locked {
                    panel.message =
                        "Agent edits locked for this tab. Unlock in Editor tools.".into();
                } else if hub.live.or(rex_live).is_some_and(|id| id != number) {
                    panel.message = "Revoke the other live session first.".into();
                } else {
                    panel.confirm_edit = Edit::new(number, &self.sources, &self.tabs[self.current]);
                    if panel.confirm_edit.is_none() {
                        panel.message = "Select SQL (up to 64 KiB) in an idle tab first.".into();
                    }
                }
            }
            Char('l')
                if panel.page == Page::Sessions && i < len && !hub.clients[i].origin.is_empty() =>
            {
                #[cfg(any(target_os = "macos", target_os = "linux"))]
                if hub.clients[i].rex.is_some() {
                    hub.begin_access(i, &self.sources, &self.tabs[self.current], false);
                    return;
                }
                if hub.live.or(rex_live).is_some() {
                    panel.message = "Revoke the current live session with r first.".into();
                } else {
                    panel.confirm_live = Some(hub.clients[i].number);
                }
            }
            Char('x') if let Some(client) = selected_draft => {
                hub.clients[client].draft = None;
            }
            Char('o') | Enter
                if (k.code == Char('o') || inbox)
                    && let Some(i) = selected_draft =>
            {
                let target = self.tabs[self.current].target;
                if self.sources.get(target).is_some_and(|s| {
                    s.retired
                        || self.tabs[self.current]
                            .query
                            .database
                            .as_ref()
                            .is_some_and(|db| db != &s.profile.database)
                }) {
                    panel.message =
                        "Choose a tab on its original profile and database first.".into();
                    return;
                }
                #[cfg(any(target_os = "macos", target_os = "linux"))]
                if let Some(scope) = hub.clients[i].draft.as_ref().and_then(|d| d.scope.as_ref())
                    && hub.clients[i]
                        .database
                        .draft_scope(&self.sources, &self.tabs[self.current])
                        .as_ref()
                        != Some(scope)
                {
                    panel.message = format!(
                        "Draft belongs to {}. Switch tabs or discard with x.",
                        scope.description()
                    );
                    return;
                }
                let sql = hub.clients[i].draft.take().unwrap().sql;
                let name = format!("Agent #{} draft", hub.clients[i].number);
                let mut tab = self.blank(target, &name, "");
                tab.editor.insert(&sql);
                tab.agent_revision = Some(tab.editor.revision);
                self.tabs.push(tab);
                self.current = self.tabs.len() - 1;
                self.tab_cursor = self.current;
                self.dialog = None;
                self.focus(crate::app::Pane::Editor);
                self.notice = "Untrusted draft · Check SQL and target before running".into();
            }
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            Enter if panel.page == Page::Sessions && i < len && hub.clients[i].rex.is_some() => {
                hub.begin_access(i, &self.sources, &self.tabs[self.current], false);
            }
            Char('i') if panel.page == Page::Sessions && i < len => {
                let number = hub.clients[i].number;
                panel.technical = (panel.technical != Some(number)).then_some(number);
            }
            Char('r') if panel.page == Page::Sessions && i < len => {
                if hub
                    .edit
                    .as_ref()
                    .is_some_and(|e| e.client == hub.clients[i].number)
                {
                    hub.edit = None;
                }
                if hub.live == Some(hub.clients[i].number) {
                    hub.live = None;
                }
                hub.clients[i].shared = None;
                #[cfg(any(target_os = "macos", target_os = "linux"))]
                if hub.clients[i].rex.is_some() {
                    hub.clients[i].resuming = None;
                    hub.clients[i].database.revoke();
                    hub.clients[i].draft = None;
                }
                panel.message = "Future reads revoked. Delivered copies cannot be recalled.".into();
            }
            Char('a') if panel.page == Page::Sessions && i < len => {
                let number = hub.clients[i].number;
                panel.page(
                    Page::Activity,
                    hub.activity.iter().filter(|o| o.client == number).count(),
                );
                panel.filter_client = Some(number);
            }
            Enter if panel.page == Page::Activity && i < len => {
                let op = &hub.activity[activity[i]];
                panel.operation = Some((op.client, op.id.clone()));
                panel.scroll = 0;
                panel.message.clear();
            }
            Char('c') if panel.page == Page::Activity && i < len => {
                let op = &mut hub.activity[activity[i]];
                if !op.request_cancel(&hub.clients) {
                    panel.message = "Cancellation unavailable or not delivered.".into()
                }
            }
            Enter
                if panel.page == Page::Proposals
                    && i < hub.proposals.len()
                    && hub.proposals[i].state == State::Pending =>
            {
                panel.detail = Some(i);
                panel.scroll = 0;
            }
            _ => {}
        }
    }
}

const FG: Color = Color::Rgb(229, 234, 244);
const BG: Color = Color::Rgb(16, 20, 29);
const CYAN: Color = Color::Rgb(98, 229, 239);
const GOLD: Color = Color::Rgb(243, 216, 113);
fn line(f: &mut Frame, y: u16, text: &str, color: Color) {
    let area = f.area();
    f.buffer_mut().set_stringn(
        2,
        y,
        text.replace(char::is_control, "�"),
        usize::from(area.width - 4),
        Style::new().fg(color).bg(BG),
    );
}

fn session_labels() -> (&'static str, &'static str) {
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    if rex::available() {
        return (
            "   4 Rex",
            "Sessions · Enter Agent access · MCP labels are supplied by the agent",
        );
    }
    ("", "Sessions · MCP labels are supplied by the agent")
}

impl Hub {
    pub(crate) fn screen(&self) -> PanelScreen {
        PanelScreen {
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            access: self.access.as_ref().map(|a| a.client),
            confirm_live: self.panel.confirm_live,
            confirm_edit: self.panel.confirm_edit.as_ref().map(|e| e.client),
            page: self.panel.page,
            detail: self.panel.detail,
            editing: self.panel.editor.is_some(),
            activity: self.panel.operation.is_some(),
            choosing_recipient: self.panel.choosing_recipient,
            sharing: self.panel.sharing.as_ref().map(|(id, _)| *id),
        }
    }

    pub fn draw(&mut self, f: &mut Frame, area: Rect) {
        self.panel.hits.clear();
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        if let Some(access) = self.access.as_mut() {
            access.draw(f, area);
            return;
        }
        let live = self.live_recipient();
        let panel = &mut self.panel;
        if let Some((_, preview)) = &mut panel.sharing {
            preview.draw(f, area);
            if let Some(label) = live {
                line(f, 0, &format!("LIVE selection → {label} · unmasked"), GOLD);
            }
            return;
        }
        f.render_widget(Clear, area);
        let base = Style::new().fg(FG).bg(BG);
        f.render_widget(
            Block::bordered()
                .style(base)
                .title(" Radverk · Local agents "),
            area,
        );
        let bottom = area.bottom();
        line(f, bottom - 2, &panel.message, GOLD);
        if let Some((number, id)) = &panel.operation {
            if let Some(op) = self
                .activity
                .iter()
                .find(|o| o.client == *number && o.id == *id)
            {
                line(
                    f,
                    1,
                    &format!(
                        "Activity · #{} · {} · {} · {:.2}s",
                        number,
                        op.tool,
                        op.status,
                        op.duration
                            .unwrap_or_else(|| op.start.elapsed())
                            .as_secs_f32()
                    ),
                    CYAN,
                );
                line(f, 2, &format!("{} · {}", op.transport, op.target), GOLD);
                let text = op.body();
                let doc = Document::plain(&text, area.width - 4, Format::Sql);
                let h = usize::from(area.height - 8);
                panel.scroll = panel.scroll.min(doc.lines.saturating_sub(h));
                for (j, (_, s)) in doc.page(panel.scroll, h).enumerate() {
                    let color = if s.starts_with("− ") {
                        GOLD
                    } else if s.starts_with("+ ") {
                        CYAN
                    } else {
                        FG
                    };
                    line(f, 4 + j as u16, s, color);
                }
                let keys = if op.detail.as_ref().is_some_and(|d| d.sql().is_some()) {
                    "Esc Back   o Open copy   y Copy   u Undo edit   ↑ ↓ Scroll"
                } else {
                    "Esc Back"
                };
                line(f, bottom - 3, keys, CYAN);
                panel.shortcuts(bottom - 3, keys, area.width);
            } else {
                line(f, 2, "Activity expired · Esc Back", GOLD);
            }
            return;
        }
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        if panel.page == Page::Codex {
            #[cfg(target_os = "macos")]
            {
                line(f, 2, "Start Codex with access to this Rex server?", GOLD);
                line(
                    f,
                    4,
                    "Codex can control other panes on this server. Use a dedicated",
                    FG,
                );
                line(
                    f,
                    5,
                    "server if it contains sessions you do not want to share.",
                    FG,
                );
                line(
                    f,
                    7,
                    "Temporary profile in CODEX_HOME: read-only files, local proxy,",
                    FG,
                );
                line(
                    f,
                    8,
                    "one Rex socket, no allowed domains. Radverk MCP stays off.",
                    FG,
                );
                line(
                    f,
                    10,
                    "SQL access is reviewed next. Revoking it leaves Rex access",
                    FG,
                );
                line(f, 11, "in place until you close the Codex pane.", FG);
            }
            #[cfg(target_os = "linux")]
            {
                line(f, 2, "Start Codex with access to this Radverk block?", GOLD);
                line(
                    f,
                    4,
                    "A temporary profile starts the radverk_rex MCP server.",
                    FG,
                );
                line(
                    f,
                    5,
                    "It can call only this block. The ordinary Radverk MCP is off.",
                    FG,
                );
                line(
                    f,
                    7,
                    "Codex shell commands stay read-only with no network access.",
                    FG,
                );
                line(f, 8, "Review SQL access separately on the next screen.", FG);
                line(
                    f,
                    10,
                    "Disconnect to stop sharing. Close the pane when finished.",
                    FG,
                );
            }
            let keys = "y Start Codex   Esc Cancel";
            line(f, bottom - 3, keys, CYAN);
            panel.shortcuts(bottom - 3, keys, area.width);
            return;
        }
        if let Some(edit) = &panel.confirm_edit {
            if let Some(client) = self.clients.iter().find(|c| c.number == edit.client) {
                line(f, 2, "Allow one direct edit?", GOLD);
                line(f, 4, &format!("To  {}", client.label()), CYAN);
                line(
                    f,
                    6,
                    "This client can read the unmasked selection and replace it once.",
                    FG,
                );
                line(
                    f,
                    7,
                    "The edit appears immediately. Nothing is saved or run.",
                    FG,
                );
                line(
                    f,
                    9,
                    "Permission expires in 5 minutes. Any local key cancels it.",
                    FG,
                );
                line(
                    f,
                    10,
                    "Use Ctrl+Z to undo. Existing live reads stay on.",
                    FG,
                );
                line(f, bottom - 3, "y  Allow one edit     Esc  Cancel", GOLD);
            }
            return;
        }
        if let Some(number) = panel.confirm_live {
            if let Some(client) = self.clients.iter().find(|c| c.number == number) {
                line(f, 2, "Share live SQL selections?", GOLD);
                line(f, 4, &format!("To  {}", client.label()), CYAN);
                line(
                    f,
                    6,
                    "This client can read unmasked selections across all SQL tabs.",
                    FG,
                );
                line(
                    f,
                    7,
                    "This includes literals and comments, even after you switch tabs.",
                    FG,
                );
                line(f, 9, "Sharing continues until revoked or disconnected.", FG);
                line(
                    f,
                    10,
                    "Press r in Sessions to revoke. Delivered copies cannot be recalled.",
                    FG,
                );
                line(
                    f,
                    bottom - 3,
                    "y  Allow live selection     Esc  Cancel",
                    GOLD,
                );
            }
            return;
        }
        if let Some(i) = panel.detail {
            let p = &self.proposals[i];
            line(
                f,
                1,
                &format!(
                    "{} · #{} {} · revision {}",
                    p.state.label(),
                    p.client,
                    p.origin,
                    p.revision
                ),
                CYAN,
            );
            line(f, 2, &format!("Proposal {}", p.id), FG);
            if let Some(editor) = &mut panel.editor {
                editor.draw(
                    f,
                    Rect::new(8, 4, area.width - 10, area.height - 8),
                    true,
                    base,
                    CYAN,
                    Default::default(),
                );
                line(
                    f,
                    bottom - 3,
                    "Editing draft · Ctrl+S  Keep for review    Esc  Discard edits",
                    GOLD,
                );
            } else {
                let text = format!(
                    "{}\n\nAgent explanation (untrusted)\n{}\n\n── SQL ──\n{}",
                    p.target(),
                    p.explanation,
                    p.sql
                );
                let doc = Document::plain(&text, area.width - 4, Format::Sql);
                let h = usize::from(area.height - 8);
                panel.scroll = panel.scroll.min(doc.lines.saturating_sub(h));
                for (j, (_, s)) in doc.page(panel.scroll, h).enumerate() {
                    line(f, 4 + j as u16, s, FG)
                }
                line(
                    f,
                    bottom - 4,
                    &format!(
                        "Lines {}–{} of {} · ↑ ↓ PgUp PgDn",
                        panel.scroll + 1,
                        (panel.scroll + h).min(doc.lines),
                        doc.lines
                    ),
                    CYAN,
                );
                line(
                    f,
                    bottom - 3,
                    "e  Edit   F9  Review estimate   F5  Review execution   x  Reject   Esc  Back",
                    GOLD,
                );
            }
            return;
        }
        let pending = self
            .proposals
            .iter()
            .filter(|p| p.state == State::Pending)
            .count()
            + self.clients.iter().filter(|c| c.draft.is_some()).count();
        let (rex_tab, sessions_heading) = session_labels();
        let tabs = format!(
            "1 Sessions ({})   2 Activity   3 Inbox ({pending} pending){rex_tab}   Esc Close",
            self.clients.len()
        );
        let tabs = if panel.pair.is_some() {
            if panel.single_operator {
                "Share operator · Select a Rex session"
            } else {
                "Share plans · Select a Rex session"
            }
            .to_owned()
        } else if panel.choosing_recipient {
            "Ask agent · Select a session to review the error".to_string()
        } else {
            tabs
        };
        line(f, 1, &tabs, CYAN);
        panel.shortcuts(1, &tabs, area.width);
        if panel.page == Page::Proposals {
            panel.inbox_drafts = self
                .clients
                .iter()
                .filter(|c| c.draft.is_some())
                .map(|c| c.number)
                .collect();
        }
        let (heading, keys, empty, rows) = match panel.page {
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            Page::Rex | Page::Codex => (
                "Rex · Choose an agent to review access",
                "↑ ↓ Select   Enter Agent access   n New Codex   4 Refresh   1 Sessions",
                if self.rex.busy() {
                    ""
                } else {
                    "No agents found. Press n or open Claude Code and press 4."
                },
                self.rex.rows(&self.clients),
            ),
            Page::Sessions => (
                if panel.choosing_recipient {
                    "Connected sessions · Check the recipient before sharing"
                } else {
                    sessions_heading
                },
                if panel.choosing_recipient {
                    if panel.pair.is_some() {
                        if panel.single_operator {
                            "↑ ↓ Select   Enter Review operator   Esc Cancel"
                        } else {
                            "↑ ↓ Select   Enter Review plans   Esc Cancel"
                        }
                    } else {
                        "↑ ↓ Select   Enter Review error   Esc Cancel"
                    }
                } else {
                    "p Invite   s Share   l Live   e Edit once   r Revoke   d Disconnect   P Pause"
                },
                "Press p to create a one-time invitation for a local MCP client.",
                self.clients
                    .iter()
                    .map(|c| {
                        if panel.technical == Some(c.number) {
                            let identity =
                                "MCP · Client-supplied label · PID and block unavailable"
                                    .to_string();
                            #[cfg(any(target_os = "macos", target_os = "linux"))]
                            let identity = c
                                .rex
                                .as_ref()
                                .map_or(identity, |agent| agent.technical_label());
                            return (
                                format!(
                                    "#{} · {} · {} · {}",
                                    c.number,
                                    c.transport(),
                                    if c.paused { "Paused" } else { "Connected" },
                                    c.started
                                ),
                                identity,
                            );
                        }
                        let shared = c
                            .shared
                            .as_ref()
                            .map(|snapshot| {
                                format!(
                                    "shared · {}s left",
                                    SHARE.saturating_sub(snapshot.at.elapsed()).as_secs()
                                )
                            })
                            .unwrap_or_else(|| "no shared text".into());
                        let live = if self.live == Some(c.number) && !c.paused {
                            "LIVE SQL selection · "
                        } else {
                            ""
                        };
                        let draft = if c.draft.is_some() {
                            " · o Open draft / x Discard"
                        } else {
                            ""
                        };
                        #[cfg(any(target_os = "macos", target_os = "linux"))]
                        let draft = match c.draft.as_ref().and_then(|d| d.scope.as_ref()) {
                            Some(scope) => format!("{draft} · {}", scope.description()),
                            None => draft.to_owned(),
                        };
                        (
                            {
                                let status = if c.paused {
                                    "PAUSED · P Resume · "
                                } else {
                                    ""
                                };
                                let label = format!("{status}{}   {}", c.started, c.label());
                                #[cfg(any(target_os = "macos", target_os = "linux"))]
                                let label = label + &c.database.label();
                                label
                            },
                            format!("{live}{shared}{draft}"),
                        )
                    })
                    .collect::<Vec<_>>(),
            ),
            Page::Activity => (
                "Recent calls · Local start time, duration and outcome",
                "Enter Details   c  Request cancellation   2 All agents   ↑ ↓ Select",
                "Paired tool calls will appear here.",
                self.activity
                    .iter()
                    .filter(|o| panel.filter_client.is_none_or(|id| id == o.client))
                    .map(|o| {
                        (
                            format!(
                                "{}  #{}  {}  {:.2}s  {}",
                                o.started,
                                o.client,
                                o.tool,
                                o.duration
                                    .unwrap_or_else(|| o.start.elapsed())
                                    .as_secs_f32(),
                                o.status
                            ),
                            format!("{} · {}", o.transport, o.target),
                        )
                    })
                    .collect(),
            ),
            Page::Proposals => (
                "Inbox · Proposals expire after 15 min · Drafts open as unsaved tabs",
                "Enter Inspect proposal or open draft   x Discard draft   ↑ ↓ Select",
                "No proposals or drafts.",
                self.proposals
                    .iter()
                    .map(|p| {
                        (
                            format!(
                                "{}  #{}  {}  {}",
                                p.started,
                                p.client,
                                p.state.label(),
                                p.id
                            ),
                            p.target(),
                        )
                    })
                    .chain(self.clients.iter().filter(|c| c.draft.is_some()).map(|c| {
                        let target = "Choose the destination tab before opening".to_string();
                        #[cfg(any(target_os = "macos", target_os = "linux"))]
                        let target = c
                            .draft
                            .as_ref()
                            .and_then(|d| d.scope.as_ref())
                            .map_or(target, |s| s.description());
                        (
                            format!("Draft · {} · Open without running", c.label()),
                            target,
                        )
                    }))
                    .collect(),
            ),
        };
        line(f, 3, heading, GOLD);
        if panel.page == Page::Sessions && !panel.choosing_recipient {
            let shortcuts = "a Activity for selected agent   i Session details";
            line(f, 2, shortcuts, CYAN);
            panel.shortcuts(2, shortcuts, area.width);
        }
        if let Some(n) = panel.filter_client {
            line(f, 2, &format!("Session #{n} only"), GOLD);
        }
        line(f, bottom - 3, keys, CYAN);
        panel.shortcuts(bottom - 3, keys, area.width);
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        if panel.page == Page::Sessions && !panel.choosing_recipient && !rex_tab.is_empty() {
            panel
                .hits
                .push((Rect::new(13, 3, 18, 1), PanelHit::Key(Enter)));
        }
        if panel.page == Page::Sessions
            && let Some((at, listener)) = &self.invite
        {
            line(
                f,
                4,
                &format!(
                    "pair_tui · {} · {}s left",
                    listener.code(),
                    INVITE.saturating_sub(at.elapsed()).as_secs()
                ),
                GOLD,
            );
        }
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        if panel.page == Page::Rex {
            line(
                f,
                4,
                if self.rex.busy() {
                    "Checking Rex…"
                } else {
                    "Use codex --no-daemon or press n to open a dedicated Codex pane."
                },
                CYAN,
            );
        }
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        if panel.page == Page::Sessions
            && let Some((label, block)) = self.rex.destination()
            && self.invite.is_none()
        {
            line(f, 4, &format!("Rex · {label} · {block}"), CYAN);
        }
        if rows.is_empty() {
            line(f, 6, empty, FG)
        }
        let count = usize::from((area.height - 10) / 2);
        panel.cursor = panel.cursor.min(rows.len().saturating_sub(1));
        let top = (panel.cursor + 1).saturating_sub(count);
        for (i, (a, b)) in rows.iter().enumerate().skip(top).take(count) {
            let y = 6 + 2 * (i - top) as u16;
            panel
                .hits
                .push((Rect::new(2, y, area.width - 4, 2), PanelHit::Row(i)));
            let (prefix, color) = if i == panel.cursor {
                ("› ", CYAN)
            } else {
                ("  ", FG)
            };
            line(f, y, &format!("{prefix}{a}"), color);
            line(f, y + 1, &format!("    {b}"), color);
        }
    }
}

impl App {
    fn operation_key(&mut self, k: KeyEvent) {
        let panel = &mut self.agents.panel;
        match k.code {
            Esc => {
                panel.operation = None;
                panel.scroll = 0;
                panel.message.clear();
            }
            Up => panel.scroll = panel.scroll.saturating_sub(1),
            Down => panel.scroll = panel.scroll.saturating_add(1),
            PageUp => panel.scroll = panel.scroll.saturating_sub(10),
            PageDown => panel.scroll = panel.scroll.saturating_add(10),
            _ if k.kind != KeyEventKind::Press || !k.modifiers.is_empty() => {}
            Char(c @ ('u' | 'o' | 'y')) => {
                let Some((number, id)) = &panel.operation else {
                    return;
                };
                let Some(detail) = self
                    .agents
                    .activity
                    .iter()
                    .find(|o| o.client == *number && o.id == *id && o.duration.is_some())
                    .and_then(|o| o.detail.as_ref())
                else {
                    return;
                };
                if c == 'u' {
                    panel.message = if detail.undo(&mut self.tabs[self.current]) {
                        "Undone · SQL not saved or executed"
                    } else {
                        "Undo unavailable · Check active tab, revision and pending work"
                    }
                    .into();
                    return;
                }
                let Some(sql) = detail.sql().map(str::to_owned) else {
                    return;
                };
                if c == 'y' {
                    self.copy_name(sql);
                    return;
                }
                let mut tab = self.blank(self.tab().target, "Agent SQL copy", "");
                tab.editor.insert(&sql);
                tab.agent_revision = Some(tab.editor.revision);
                self.tabs.push(tab);
                self.current = self.tabs.len() - 1;
                self.tab_cursor = self.current;
                self.dialog = None;
                self.focus(crate::app::Pane::Editor);
                self.notice = "Unsaved copy · Verify SQL and target before running".into();
            }
            _ => {}
        }
    }
}
