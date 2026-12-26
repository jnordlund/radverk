//! Review all Rex capabilities together. A staged connection has no rights.
//! An edit grant allows repeated replacements on this target until revoked.
use super::{Candidate, Hub, Route, picker::Destination};
use crate::{
    app::{App, Tab},
    collab::panel::Page,
    workspace::Source,
};
use radverk::{agent::policy, storage::Profile};
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};

mod view;

pub(super) const META: u16 = 1;
pub(super) const QUERY: u16 = 1 << 1;
pub(super) const EXPLAIN: u16 = 1 << 2;
pub(super) const SQL: u16 = 1 << 3;
pub(super) const RESULTS: u16 = 1 << 4;
pub(super) const MESSAGES: u16 = 1 << 5;
pub(super) const HISTORY: u16 = 1 << 6;
pub(super) const CONNECTION: u16 = 1 << 7;
pub(super) const PLAN: u16 = 1 << 8;
pub(super) const DRAFT: u16 = 1 << 9;
pub(super) const EDIT: u16 = 1 << 10;
pub(super) const SELECTION: u16 = 1 << 11;
const READ: u16 = QUERY | EXPLAIN | RESULTS | MESSAGES | PLAN;
const ALL: u16 = META | READ | SQL | HISTORY | CONNECTION | DRAFT | EDIT | SELECTION;

#[derive(Clone, PartialEq, Eq)]
pub(in crate::collab) enum Scope {
    Profile(Box<Profile>),
    Demo(usize),
}
impl Scope {
    pub(super) fn current(sources: &[Source], tab: &Tab) -> Option<Self> {
        if sources.is_empty() {
            return Some(Self::Demo(tab.target));
        }
        let source = sources.get(tab.target)?;
        if source.retired
            || tab
                .query
                .database
                .as_ref()
                .is_some_and(|db| db != &source.profile.database)
        {
            return None;
        }
        Some(Self::Profile(Box::new(source.profile.clone())))
    }
    pub(super) fn profile(&self) -> Option<&Profile> {
        match self {
            Self::Profile(p) => Some(p),
            Self::Demo(_) => None,
        }
    }
    pub(in crate::collab) fn description(&self) -> String {
        match self {
            Self::Profile(p) => format!("{} / {}", p.name, p.database),
            Self::Demo(i) => crate::demo::TARGETS
                .get(*i)
                .map_or_else(|| "Demo".into(), |(env, _)| format!("{env} / Demo")),
        }
    }
    // A profile grant can only restrict what is offered. Each subsequent
    // request also checks the saved profile and policy on a worker.
    fn options(&self) -> u16 {
        match self.profile() {
            None => ALL & !(META | QUERY | EXPLAIN),
            Some(p) if policy::check(p, None, true).is_ok() => ALL,
            Some(p) if policy::check(p, None, false).is_ok() => ALL & !READ,
            Some(_) => DRAFT,
        }
    }
}

// A reviewed snapshot may require fewer rights than the recipient's full grant.
// Keep the original target through confirmation and transport.
#[derive(Clone, PartialEq, Eq)]
pub(in crate::collab) struct SnapshotAccess {
    pub(in crate::collab) operator: bool,
    scope: Scope,
    pub(in crate::collab) sql: bool,
    pub(in crate::collab) mask: bool,
}

impl super::Permissions {
    pub(in crate::collab) fn error_access(
        &self,
        sources: &[Source],
        tab: &Tab,
    ) -> Option<SnapshotAccess> {
        let scope = Scope::current(sources, tab)?;
        let grant = self.for_scope(&scope)?;
        if !grant.allows(MESSAGES) || !super::workspace::matches_run(tab, grant, "messages") {
            return None;
        }
        Some(SnapshotAccess {
            operator: false,
            scope,
            sql: grant.allows(SQL),
            mask: grant.mask,
        })
    }

    pub(in crate::collab) fn operator_access(
        &self,
        sources: &[Source],
        tab: &Tab,
    ) -> Option<SnapshotAccess> {
        let scope = Scope::current(sources, tab)?;
        let grant = self.for_scope(&scope)?;
        (grant.allows(PLAN) && super::workspace::matches_run(tab, grant, "plan")).then_some(
            SnapshotAccess {
                operator: true,
                scope,
                sql: false,
                mask: true,
            },
        )
    }

    pub(super) fn check_snapshot(
        &self,
        access: &SnapshotAccess,
        sources: &[Source],
        tab: &Tab,
    ) -> Option<(Grant, u16)> {
        let scope = Scope::current(sources, tab)?;
        let grant = self.for_scope(&scope)?;
        let required = if access.operator {
            PLAN
        } else if access.sql {
            MESSAGES | SQL
        } else {
            MESSAGES
        };
        (access.scope == scope
            && grant.allows(required)
            && (!access.sql || access.mask || !grant.mask))
            .then(|| (grant.clone(), required))
    }
}

#[derive(Clone)]
pub(in crate::collab) struct Grant {
    pub(in crate::collab) scope: Scope,
    pub(super) bits: u16,
    pub(super) mask: bool,
}
impl Grant {
    pub(super) fn allows(&self, right: u16) -> bool {
        self.bits & right == right
    }
    pub(super) fn check(&self, right: u16) -> radverk::agent::Result<()> {
        if !self.allows(right) {
            return Err(policy::FORBIDDEN);
        }
        if let Some(p) = self.scope.profile() {
            policy::check(p, Some(&p.database), right & READ != 0)?;
        }
        Ok(())
    }
    pub(in crate::collab) fn label(&self) -> &'static str {
        if self.allows(EDIT) {
            "EDIT SQL"
        } else if self.allows(ALL & !(DRAFT | EDIT)) {
            "Full read access"
        } else if self.bits & !DRAFT == META {
            "Metadata"
        } else if self.bits & !DRAFT == SELECTION {
            if self.mask {
                "Selection · masked"
            } else {
                "Selection · unmasked"
            }
        } else if self.allows(SQL) {
            if self.mask {
                "SQL · masked"
            } else {
                "SQL · unmasked"
            }
        } else if self.bits & !DRAFT == RESULTS {
            "Results"
        } else if self.bits & !DRAFT == 0 {
            "Drafts"
        } else if self.allows(QUERY) {
            "SQL reads"
        } else {
            "Custom access"
        }
    }
}

pub(in crate::collab) struct Access {
    pub(in crate::collab) client: usize,
    recipient: String,
    clipped: bool,
    new: bool,
    grant: Grant,
    cursor: usize,
    details: bool,
    available: u16,
    blocked_sql: bool,
    pub(super) pending: Option<Route>,
    verify: Option<(Candidate, Destination)>,
    checking: Option<mpsc::Receiver<Option<u16>>>,
    saving: bool,
    message: String,
    hits: Vec<(ratatui::layout::Rect, crossterm::event::KeyCode)>,
}
impl Access {
    #[cfg(test)]
    pub(super) fn busy(&self) -> bool {
        self.checking.is_some()
    }
    fn check(&mut self, saving: bool) {
        self.saving = saving;
        let scope = self.grant.scope.clone();
        let verify = self.verify.clone();
        let (tx, rx) = mpsc::channel();
        self.checking = Some(rx);
        self.hits.clear();
        std::thread::spawn(move || {
            let bits = scope.options();
            let valid = !saving || verify.is_none_or(|(agent, api)| agent.verify(&api));
            let _ = tx.send(valid.then_some(bits));
        });
    }
}

pub(in crate::collab) struct Indicator {
    pub(in crate::collab) index: usize,
    pub(in crate::collab) current: bool,
    pub(in crate::collab) label: String,
}

#[derive(Default)]
pub(in crate::collab) struct PolicyRefresh {
    checked: Option<Instant>,
    pending: Option<mpsc::Receiver<Vec<(Scope, u16)>>>,
}

impl Hub {
    // Keep the displayed grants in sync with external reductions. This can
    // only remove rights. Each request still checks policy independently.
    pub(in crate::collab) fn poll_policy(&mut self) {
        let refresh = &mut self.policy_refresh;
        if let Some(rx) = &refresh.pending {
            match rx.try_recv() {
                Ok(limits) => {
                    for (scope, allowed) in limits {
                        for client in &mut self.clients {
                            let db = &mut client.database;
                            if let Some(grant) = db.for_scope(&scope)
                                && grant.bits & !allowed != 0
                            {
                                let mut reduced = grant.clone();
                                reduced.bits &= allowed;
                                db.apply(reduced);
                                if client.shared.as_ref().is_some_and(|s| s.access.is_some()) {
                                    client.shared = None;
                                }
                            }
                        }
                    }
                }
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => {}
            }
            refresh.pending = None;
        }
        if refresh
            .checked
            .is_some_and(|at| at.elapsed() < Duration::from_secs(2))
        {
            return;
        }
        refresh.checked = Some(Instant::now());
        let mut scopes = Vec::new();
        for g in self.clients.iter().flat_map(|c| c.database.grants()) {
            if g.bits & !DRAFT != 0 && g.scope.profile().is_some() && !scopes.contains(&g.scope) {
                scopes.push(g.scope.clone());
            }
        }
        if scopes.is_empty() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        refresh.pending = Some(rx);
        std::thread::spawn(move || {
            let limits = scopes
                .into_iter()
                .map(|scope| {
                    let bits = scope.options();
                    (scope, bits)
                })
                .collect();
            let _ = tx.send(limits);
        });
    }

    // Use the same recipient and scope for the footer and its action. A
    // permission on another database must never look like a local edit.
    pub(in crate::collab) fn sharing_rex(
        &self,
        sources: &[Source],
        tab: &Tab,
    ) -> Option<Indicator> {
        if self.clients.is_empty() {
            return None;
        }
        let scope = Scope::current(sources, tab);
        let mut here = 0;
        let mut other = 0;
        let (index, client, grant, current) = self
            .clients
            .iter()
            .enumerate()
            .filter(|(_, c)| !c.paused)
            .flat_map(|(i, c)| c.database.grants().map(move |g| (i, c, g)))
            .map(|(i, c, g)| {
                let current = scope.as_ref() == Some(&g.scope);
                if current {
                    here += 1;
                } else {
                    other += 1;
                }
                (i, c, g, current)
            })
            .min_by_key(|(_, _, g, current)| {
                (
                    !current,
                    !g.allows(EDIT),
                    !g.allows(SQL),
                    !g.allows(SELECTION),
                    g.bits == DRAFT,
                )
            })?;
        let name = client.rex.as_ref()?.name;
        let access = if current && tab.agent_edits_locked && grant.allows(EDIT) {
            "Edits locked · SQL shared"
        } else if current {
            grant.label()
        } else {
            "Other target"
        };
        let mut label = format!("● Rex #{} {name} · {access}", client.number);
        if here > 1 {
            label.push_str(&format!(" +{} here", here - 1));
        }
        if current && other > 0 {
            label.push_str(&format!(" +{other} other"));
        } else if !current && other > 1 {
            label.push_str(&format!(" +{}", other - 1));
        }
        label.push_str(&format!(" · {}", grant.scope.description()));
        Some(Indicator {
            index,
            current,
            label,
        })
    }
    pub(in crate::collab) fn other_live(&self, number: usize) -> bool {
        self.live.is_some_and(|id| id != number)
            || self
                .clients
                .iter()
                .any(|c| c.number != number && c.database.has_sql())
    }
    pub(in crate::collab) fn begin_access(
        &mut self,
        i: usize,
        sources: &[Source],
        tab: &Tab,
        new: bool,
    ) {
        let Some(c) = self.clients.get(i).filter(|c| c.rex.is_some()) else {
            return;
        };
        if c.paused {
            self.panel.message = "Session paused · Shift+P to resume.".into();
            return;
        }
        let Some(scope) = Scope::current(sources, tab) else {
            if new {
                self.disconnect(i)
            }
            self.panel.message = "Choose a tab on its original profile and database.".into();
            return;
        };
        let blocked_sql = self.other_live(c.number);
        let grant = c.database.for_scope(&scope).cloned().unwrap_or(Grant {
            scope,
            bits: if new { DRAFT } else { 0 },
            mask: true,
        });
        let mut access = Access {
            client: c.number,
            recipient: c.label(),
            clipped: false,
            new,
            grant,
            cursor: 0,
            details: !new,
            available: 0,
            blocked_sql,
            pending: None,
            verify: c
                .rex
                .clone()
                .zip(self.rex.bridge.as_ref().map(|b| b.destination.clone())),
            checking: None,
            saving: false,
            message: String::new(),
            hits: vec![],
        };
        access.clipped = access.target_lines().2 > 80;
        access.check(false);
        self.invite = None;
        self.access = Some(access);
    }
    pub(in crate::collab) fn cancel_access(&mut self) {
        if let Some(access) = self.access.take() {
            if access.new
                && let Some(i) = self.clients.iter().position(|c| c.number == access.client)
            {
                self.disconnect(i);
                self.panel.page(Page::Rex, 0);
            }
            self.panel.message = "Access unchanged.".into();
        }
    }
    pub(in crate::collab) fn poll_access(&mut self, app: &mut App) {
        let Some(a) = self.access.as_mut() else {
            return;
        };
        if !matches!(app.dialog, Some(crate::app::Dialog::Agents(())))
            || Scope::current(&app.sources, app.tab()).as_ref() != Some(&a.grant.scope)
        {
            self.cancel_access();
            self.panel.message = "Target changed. Access unchanged.".into();
            return;
        }
        if a.pending.as_ref().is_some_and(|route| !route.agent.alive()) {
            self.cancel_access();
            self.panel.message = "Agent exited. Press 4 to refresh.".into();
            return;
        }
        let Some(rx) = &a.checking else { return };
        let mut allowed = match rx.try_recv() {
            Ok(Some(bits)) => bits,
            Err(mpsc::TryRecvError::Empty) => return,
            Ok(None) | Err(mpsc::TryRecvError::Disconnected) => {
                self.cancel_access();
                self.panel.message = "Agent or block changed. Press 4 to refresh.".into();
                return;
            }
        };
        a.checking = None;
        if a.blocked_sql {
            allowed &= !(SQL | EDIT | SELECTION);
        }
        let changed = a.grant.bits & !allowed != 0;
        a.available = allowed;
        a.grant.bits &= allowed;
        if changed {
            a.message = "Access changed. Review the available permissions.".into();
        }
        if !a.saving || changed || app.too_small {
            a.saving = false;
            return;
        }
        let Some(i) = self
            .clients
            .iter()
            .position(|c| c.number == a.client && c.rex.as_ref().is_some_and(|p| p.alive()))
        else {
            self.cancel_access();
            return;
        };
        if let Some(route) = a.pending.take()
            && !self
                .rex
                .bridge
                .as_ref()
                .is_some_and(|b| b.sender.try_send(route).is_ok())
        {
            self.cancel_access();
            self.panel.message = "Rex link lost. Press 4 to reconnect.".into();
            return;
        }
        let a = self.access.take().unwrap();
        // A refresh launched before confirmation cannot change this decision.
        self.policy_refresh.pending = None;
        if self.live == Some(a.client) {
            self.live = None;
        }
        let c = &mut self.clients[i];
        if a.grant.bits == 0 || c.shared.as_ref().is_some_and(|s| s.access.is_some()) {
            c.shared = None;
        }
        if !a.grant.allows(DRAFT)
            && c.draft.as_ref().and_then(|d| d.scope.as_ref()) == Some(&a.grant.scope)
        {
            c.draft = None;
        }
        c.database.apply(a.grant);
        self.panel.page(Page::Sessions, i + 1);
        self.panel.message =
            "Access updated · Enter Manage   s Share snapshot   r Revoke all".into();
        app.dialog = None;
        app.invalidate_controls();
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod delivery_tests;
