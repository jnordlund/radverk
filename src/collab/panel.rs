use super::*;
use crate::{
    document::{Document, Format},
    editor::Editor,
};
use crossterm::event::{Event, KeyCode::*, KeyEventKind, KeyModifiers};
use radverk::db::execution::Mode;
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Style},
    widgets::{Block, Clear},
};

#[derive(Default, PartialEq, Eq, Clone, Copy)]
enum Page {
    #[default]
    Sessions,
    Activity,
    Proposals,
}

#[derive(PartialEq, Eq)]
pub(crate) struct PanelScreen {
    page: Page,
    detail: Option<usize>,
    editing: bool,
    sharing: Option<usize>,
}

#[derive(Default)]
pub(super) struct Panel {
    page: Page,
    cursor: usize,
    detail: Option<usize>,
    scroll: usize,
    editor: Option<Editor>,
    sharing: Option<(usize, share::Preview)>,
    pub message: String,
}

impl Panel {
    pub fn disconnected(&mut self, number: usize) {
        if self.sharing.as_ref().is_some_and(|(id, _)| *id == number) {
            self.sharing = None
        }
        self.message = format!("Session #{number} closed. Delivered content cannot be recalled.");
    }
    fn page(&mut self, page: Page, len: usize) {
        self.page = page;
        self.cursor = len.saturating_sub(1);
        self.detail = None;
        self.scroll = 0;
    }
}

impl App {
    pub fn agent_input(&mut self, event: Event) {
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
        let hub = &mut self.agents;
        let panel = &mut hub.panel;
        if let Some((number, preview)) = &mut panel.sharing {
            match preview.key(k) {
                share::Decision::Stay => return,
                share::Decision::Cancel => panel.message = "Sharing cancelled.".into(),
                share::Decision::Share(text) => {
                    if let Some(client) = hub.clients.iter_mut().find(|c| c.number == *number) {
                        client.shared = Some((Instant::now(), text));
                        panel.message =
                            "Shared for 5 minutes. Revocation cannot recall delivered copies."
                                .into();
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
                                "Enter visible SQL up to 64 KiB without direction controls.".into();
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
        let len = match panel.page {
            Page::Sessions => hub.clients.len(),
            Page::Activity => hub.activity.len(),
            Page::Proposals => hub.proposals.len(),
        };
        let last = len.saturating_sub(1);
        let i = panel.cursor;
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
            Char('1') => panel.page(Page::Sessions, hub.clients.len()),
            Char('2') => panel.page(Page::Activity, hub.activity.len()),
            Char('3') => panel.page(Page::Proposals, hub.proposals.len()),
            Char('p') if panel.page == Page::Sessions => hub.panel.message = hub.invite().into(),
            Char('d') if panel.page == Page::Sessions && i < len => hub.disconnect(i),
            Char('s')
                if panel.page == Page::Sessions && i < len && !hub.clients[i].origin.is_empty() =>
            {
                let recipient = hub.clients[i].label();
                let id = hub.clients[i].number;
                self.agents.panel.sharing = Some((id, share::Preview::new(self, &recipient)));
            }
            Char('r') if panel.page == Page::Sessions && i < len => {
                hub.clients[i].shared = None;
                panel.message = "Future reads revoked. Delivered copies cannot be recalled.".into();
            }
            Char('c') if panel.page == Page::Activity && i < len => {
                let op = &mut hub.activity[i];
                if op.duration.is_none()
                    && let Some(client) = hub.clients.iter().find(|c| c.number == op.client)
                {
                    if client
                        .peer
                        .send(json!({"type":"cancel","operation":op.id}))
                        .is_ok()
                    {
                        op.status = "cancel requested".into();
                    } else {
                        panel.message = "Cancellation not delivered.".into()
                    }
                }
            }
            Enter
                if panel.page == Page::Proposals
                    && i < len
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

impl Hub {
    pub(crate) fn screen(&self) -> PanelScreen {
        PanelScreen {
            page: self.panel.page,
            detail: self.panel.detail,
            editing: self.panel.editor.is_some(),
            sharing: self.panel.sharing.as_ref().map(|(id, _)| *id),
        }
    }

    pub fn draw(&mut self, f: &mut Frame, area: Rect) {
        let panel = &mut self.panel;
        if let Some((_, preview)) = &mut panel.sharing {
            preview.draw(f, area);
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
            .count();
        line(
            f,
            1,
            &format!(
                "1  Sessions ({})     2  Activity     3  Proposals ({pending} pending)     Esc  Close",
                self.clients.len()
            ),
            CYAN,
        );
        let (heading, keys, empty, rows) = match panel.page {
            Page::Sessions => (
                "Sessions · Labels are supplied by the agent",
                "p  Invite / cancel    s  Share    r  Revoke    d  Disconnect    ↑ ↓  Select",
                "Press p to create a one-time invitation for a local MCP client.",
                self.clients
                    .iter()
                    .map(|c| {
                        let shared = c
                            .shared
                            .as_ref()
                            .map(|(at, _)| {
                                format!(
                                    "shared · {}s left",
                                    SHARE.saturating_sub(at.elapsed()).as_secs()
                                )
                            })
                            .unwrap_or_else(|| "no shared text".into());
                        (format!("{}   {}", c.started, c.label()), shared)
                    })
                    .collect::<Vec<_>>(),
            ),
            Page::Activity => (
                "Recent calls · Local start time, duration and outcome",
                "c  Request cancellation    ↑ ↓  Select    End  Latest",
                "Paired tool calls will appear here.",
                self.activity
                    .iter()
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
                            o.target.clone(),
                        )
                    })
                    .collect(),
            ),
            Page::Proposals => (
                "Proposals · Pending for up to 15 minutes",
                "Enter  Inspect proposal    ↑ ↓  Select    End  Latest",
                "No proposals received.",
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
                    .collect(),
            ),
        };
        line(f, 3, heading, GOLD);
        line(f, bottom - 3, keys, CYAN);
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
        if rows.is_empty() {
            line(f, 6, empty, FG)
        }
        let count = usize::from((area.height - 10) / 2);
        panel.cursor = panel.cursor.min(rows.len().saturating_sub(1));
        let top = (panel.cursor + 1).saturating_sub(count);
        for (i, (a, b)) in rows.iter().enumerate().skip(top).take(count) {
            let y = 6 + 2 * (i - top) as u16;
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
