use super::*;
use crate::inspection::{Body, Command as C, Panel, Tone, View};
use radverk::db::{inspection::TYPES, script::Script};
use ratatui::text::{Line, Span};

impl Modal for kind::Inspection {
    type State = Box<Panel>;
    type Screen = (
        usize,
        View,
        usize,
        bool,
        bool,
        Option<(crate::plan::comparison::Stage, bool)>,
    );
    const SCREEN: ScreenKey<Self> = |p, _| {
        let s = p.store.as_ref();
        (
            p.previous.len(),
            p.page.view,
            p.page.top,
            s.is_some(),
            s.is_some_and(|s| s.detail.is_some()),
            s.and_then(|s| {
                s.plans
                    .as_ref()?
                    .comparison
                    .as_ref()
                    .map(|c| (c.stage, c.operator.is_some()))
            }),
        )
    };
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::AfterSources(|p| p.busy(), App::inspection_tick);
    const KEY: Key<Self> = |p, k, _| p.key(k);
    const PASTE: Paste<Self> = |p, text| p.paste(&text);
    const WHEEL: Wheel<Self> = |p, d, _, _| {
        Some(match &p.store {
            Some(s) if s.plans.is_some() => PlanCommand(crate::plan::Command::Move(d)),
            Some(_) => StoreCommand(crate::store::Command::Move(d)),
            None => C::Move(d).into(),
        })
    };
    const ACTION: Actions<Self::State> = Actions::Workspace(App::inspection_action);
    const DRAW: Draw<Self> = |p, ui, _, r| ui.inspection(p, r);
}

impl Canvas<'_, '_> {
    fn inspection(&mut self, p: &mut Panel, r: Rect) {
        if let Some(s) = &mut p.store {
            if let Some(plans) = &mut s.plans {
                self.plan_tree(plans, Mode::Estimate, r)
            } else {
                self.store(s, r)
            }
            return;
        }
        let w = (r.width - 4).min(124);
        let h = (r.height - 2).min(44);
        let b = Rect::new((r.width - w) / 2, (r.height - h) / 2, w, h);
        let (x, y, w, bottom) = (b.x + 2, b.y + 1, w - 4, b.bottom() - 2);
        let title = match p.page.view {
            View::Definition => " Definition · Read only ",
            View::Search => " Search definitions ",
            View::Performance => " Performance · Procedure calls ",
            View::Dependencies => " Dependencies ",
        };
        self.f.render_widget(Clear, b);
        self.f.render_widget(
            Block::bordered()
                .style(ink(FG))
                .border_style(ink(MINT))
                .title(title),
            b,
        );
        let profile = &p.profile;
        self.put(
            x,
            y,
            w,
            &display_text(&format!(
                "{} · {} / {}",
                profile.environment, profile.name, profile.database
            )),
            ink(env_color(profile.environment)).bold(),
        );
        self.button(x, bottom, "Esc Back", ink(CYAN), C::Back);
        let busy = p.busy();
        let page = &mut p.page;
        let left = page.left;
        let pan = |s: &str| display_text(&s.chars().skip(left).collect::<String>());
        if page.view != View::Search
            && let Some(o) = &page.item
        {
            self.put(
                x,
                y + 1,
                w,
                &display_text(&format!("{}  {}", o.kind, o.label())),
                ink(FG).bold(),
            );
        }
        if busy {
            self.button(x + 11, bottom, "F6 Cancel", ink(GOLD), C::Cancel)
        } else if page.view != View::Search {
            self.button(x + 11, bottom, "r Refresh", ink(CYAN), C::Refresh)
        }
        self.put(x, bottom - 1, w, p.message, ink(GOLD));
        let count = page.count();
        let size = usize::from(bottom - y - 7);
        page.reveal(size);
        p.size = size;
        let first = page.top;
        let at = page.selected;
        let style = |i| if i == at { selected() } else { ink(FG) };
        let rows = first..(first + size).min(count);
        match &page.body {
            Body::Loading => {}
            Body::Source(c) => {
                self.put(
                    x,
                    y + 2,
                    w,
                    &format!("Created {}   Modified {}", c.data.created, c.data.modified),
                    ink(DIM),
                );
                if !busy {
                    if c.scripts {
                        let mut col = x;
                        for &s in Script::options(c.data.item.object().unwrap().kind) {
                            let label =
                                format!("{} {}", crate::scripting::Menu::shortcut(s), s.label());
                            self.button(col, y + 3, &label, ink(CYAN), C::Generate(s));
                            col += label.width() as u16 + 3
                        }
                    } else if c.finding {
                        self.put(
                            x,
                            y + 3,
                            w - 12,
                            &format!("Find  {}▏", input_tail(&c.needle, usize::from(w - 20))),
                            selected(),
                        );
                        self.button(x + w - 11, y + 3, "Enter Find", ink(CYAN), C::Submit);
                    } else {
                        if matches!(c.data.item.kind, "Procedure" | "Function") {
                            self.button(
                                x,
                                y + 3,
                                if c.params { "p Source" } else { "p Parameters" },
                                ink(CYAN),
                                C::Parameters,
                            );
                        }
                        if !c.params && !c.lines.is_empty() {
                            self.button(x + 15, y + 3, "/ Find", ink(CYAN), C::Find);
                            self.button(x + 24, y + 3, "n Next", ink(CYAN), C::Next);
                            self.button(x + 33, y + 3, "y Copy SQL", ink(CYAN), C::Copy);
                        }
                        if c.data.item.object().is_some() {
                            self.button(x + 46, y + 3, "s Script as", ink(CYAN), C::Scripts)
                        }
                        if !c.data.item.schema.is_empty() {
                            self.button(
                                x + 23,
                                bottom,
                                "L Dependencies",
                                ink(CYAN),
                                C::Show(View::Dependencies),
                            );
                        }
                        if c.data.item.kind == "Procedure" {
                            self.button(
                                x + 40,
                                bottom,
                                "u Performance",
                                ink(CYAN),
                                C::Show(View::Performance),
                            )
                        }
                        self.button(x + 56, bottom, "←", ink(CYAN), C::Pan(-12));
                        self.button(x + 59, bottom, "→", ink(CYAN), C::Pan(12));
                    }
                }
                if c.params {
                    self.put(
                        x,
                        y + 4,
                        w,
                        "Declaration order · For T-SQL defaults see the original source.",
                        ink(DIM),
                    );
                    if count == 0 {
                        self.put(x, y + 5, w, "No visible parameters.", ink(GOLD))
                    }
                } else if !c.data.note.is_empty() {
                    self.put(x, y + 5, w, c.data.note, ink(GOLD))
                }
                if p.message.is_empty() && count > 0 {
                    self.put(
                        x,
                        bottom - 1,
                        w,
                        &format!(
                            "{} {} / {}   ↑ ↓   PgUp PgDn   ← →",
                            if c.params { "Parameter" } else { "Line" },
                            at + 1,
                            count
                        ),
                        ink(DIM),
                    )
                }
                for i in rows {
                    let row = y + 5 + (i - first) as u16;
                    self.hits.push((Rect::new(x, row, w, 1), C::Open(i)));
                    if c.params {
                        self.put(x, row, w, &pan(&c.data.parameters[i]), style(i));
                        continue;
                    }
                    self.put(x, row, 7, &format!("{:>6} ", i + 1), style(i));
                    let mut spans = vec![];
                    let mark = c
                        .mark
                        .filter(|m| m.0 == i)
                        .map(|m| m.1..m.1 + c.needle.chars().count());
                    let mut prev = None;
                    let mut run = String::new();
                    for (n, &(ch, tone)) in c.lines[i]
                        .chars
                        .iter()
                        .enumerate()
                        .skip(left)
                        .take(w as usize)
                    {
                        let color = match tone {
                            Tone::Plain => FG,
                            Tone::Comment => DIM,
                            Tone::Keyword => CYAN,
                            Tone::Literal => MINT,
                        };
                        let paint = if mark.as_ref().is_some_and(|r| r.contains(&n)) {
                            ink(BG).bg(GOLD)
                        } else {
                            style(i).fg(color)
                        };
                        if let Some(s) = prev
                            && s != paint
                        {
                            spans.push(Span::styled(std::mem::take(&mut run), s))
                        }
                        prev = Some(paint);
                        if ch == '\t' {
                            run.push_str("    ")
                        } else {
                            run.push(if ch.is_control() { '�' } else { ch })
                        }
                    }
                    if let Some(s) = prev {
                        spans.push(Span::styled(run, s))
                    }
                    self.f
                        .render_widget(Line::from(spans), Rect::new(x + 7, row, w - 7, 1));
                }
            }
            Body::Links(e) => {
                self.put(
                    x,
                    y + 2,
                    w,
                    "Direct, visible objects only. Dynamic SQL, unresolved names and",
                    ink(DIM),
                );
                self.put(
                    x,
                    y + 3,
                    w,
                    "external references may be missing. Follow a row to see its links.",
                    ink(DIM),
                );
                self.put(
                    x,
                    y + 4,
                    w,
                    &format!(
                        "Depends on {}   Referenced by {}  {}",
                        e.outbound.len(),
                        e.inbound.len(),
                        if e.partial {
                            "Partial · first 500 links"
                        } else {
                            ""
                        }
                    ),
                    ink(GOLD),
                );
                if count == 0 {
                    self.put(x, y + 5, w, "No visible references.", ink(DIM))
                }
                for (i, o) in e
                    .outbound
                    .iter()
                    .chain(&e.inbound)
                    .enumerate()
                    .skip(first)
                    .take(size)
                {
                    let dir = if i < e.outbound.len() {
                        "Depends on"
                    } else {
                        "Referenced by"
                    };
                    let badge = if o == &e.item { "(self) " } else { "" };
                    self.item(
                        b,
                        y + 5 + (i - first) as u16,
                        &format!("{dir:<15}{:<11}{badge}{}", o.kind, pan(&o.label())),
                        style(i),
                        C::Open(i),
                    );
                }
                if !busy {
                    if count > 0 {
                        self.button(x + 23, bottom, "Enter Follow", ink(CYAN), C::Open(at))
                    }
                    if matches!(e.item.kind, "View" | "Procedure" | "Function" | "Trigger") {
                        self.button(
                            x + 39,
                            bottom,
                            "o Definition",
                            ink(CYAN),
                            C::Show(View::Definition),
                        )
                    }
                }
            }
            Body::Search(s) => {
                let searching = s.results.is_none();
                for (schema, label, value) in [
                    (false, "Text", &s.filter.term),
                    (true, "Schema", &s.filter.schema),
                ] {
                    let focus = searching && s.schema == schema;
                    let row = y + 1 + u16::from(schema);
                    self.put(
                        x,
                        row,
                        w - 20,
                        &format!(
                            "{label:<8}{}{}",
                            input_tail(value, usize::from(w - 30)),
                            if focus { "▏" } else { "" }
                        ),
                        if focus { selected() } else { ink(FG) },
                    );
                    self.hits
                        .push((Rect::new(x, row, w - 20, 1), C::Field(schema)));
                }
                self.button(
                    x + w - 19,
                    y + 2,
                    &format!("← {:<10} →", TYPES[s.filter.kind]),
                    ink(CYAN),
                    C::Type(1),
                );
                self.button(x + w - 19, y + 2, "←", ink(CYAN), C::Type(-1));
                self.put(
                    x,
                    y + 3,
                    w,
                    "Case-sensitive literal · Tab exact schema · ← → type · Ctrl+U clear",
                    ink(DIM),
                );
                if !busy {
                    self.button(x + 11, bottom, "Tab Edit", ink(CYAN), C::Field(false));
                    self.button(
                        x + 23,
                        bottom,
                        if searching {
                            "Enter Search"
                        } else {
                            "r Search again"
                        },
                        ink(CYAN),
                        C::Submit,
                    )
                }
                let Some(m) = &s.results else {
                    self.put(
                        x,
                        y + 5,
                        w,
                        "Up to 500 matches · 1 MiB per definition · 8 MiB total",
                        ink(DIM),
                    );
                    return;
                };
                self.put(
                    x,
                    y + 4,
                    w,
                    &format!(
                        "{} match{} · {} object{}{}{}",
                        m.count,
                        if m.count == 1 { "" } else { "es" },
                        m.groups.len(),
                        if m.groups.len() == 1 { "" } else { "s" },
                        if m.partial { " · Partial counts" } else { "" },
                        if m.hidden {
                            " · Hidden sources possible"
                        } else {
                            ""
                        }
                    ),
                    ink(GOLD),
                );
                if count > 0 {
                    self.button(x + 41, bottom, "Enter Open", ink(CYAN), C::Open(at))
                }
                for i in rows {
                    let (g, h) = s.hit(i).unwrap();
                    let row = y + 5 + (i - first) as u16;
                    let label = format!("{} {} ({})", g.item.kind, g.item.label(), g.hits.len());
                    let pos = format!("{}:{} ", h.line + 1, h.column + 1);
                    let split = w * 2 / 5;
                    self.put(x, row, split, &clip(&pan(&label), split - 1), style(i));
                    let excerpt = Line::from(vec![
                        Span::styled(pos, style(i).fg(CYAN)),
                        Span::styled(display_text(&h.before), style(i)),
                        Span::styled(s.filter.term.as_str(), ink(BG).bg(GOLD)),
                        Span::styled(display_text(&h.after), style(i)),
                    ]);
                    self.f
                        .render_widget(excerpt, Rect::new(x + split, row, w - split, 1));
                    self.hits.push((Rect::new(x, row, w, 1), C::Open(i)));
                    if i == at && p.message.is_empty() {
                        self.put(x, bottom - 1, w, &pan(&label), ink(DIM))
                    }
                }
            }
            Body::Stats(c) => {
                self.put(
                    x,
                    y + 3,
                    w,
                    "sys.dm_exec_procedure_stats · cached plans only · server time",
                    ink(CYAN),
                );
                match &c.data {
                    Err(e) => self.put(x, y + 5, w, e.message(), ink(GOLD)),
                    Ok(None) => self.put(
                        x,
                        y + 5,
                        w,
                        "No cached observations · Calls and latency unknown.",
                        ink(GOLD),
                    ),
                    Ok(Some(d)) => {
                        self.put(
                            x,
                            y + 4,
                            w,
                            &format!(
                                "{} call{} · {} plan{} · earliest cache {}",
                                d.runs,
                                if d.runs == 1 { "" } else { "s" },
                                d.plans,
                                if d.plans == 1 { "" } else { "s" },
                                d.since
                            ),
                            ink(FG),
                        );
                        self.put(x, y + 5, w, &format!("Last execution {}", d.last), ink(FG));
                        self.put(
                            x,
                            y + 7,
                            w,
                            "Per procedure call       Weighted mean        Maximum",
                            ink(DIM),
                        );
                        for (i, label) in ["Elapsed (ms)", "CPU (ms)", "Reads (8 KiB pages)"]
                            .iter()
                            .enumerate()
                        {
                            let n = |v| crate::store::number(Some(v));
                            self.put(
                                x,
                                y + 8 + i as u16,
                                w,
                                &format!(
                                    "{label:<24}{:>14}{:>15}",
                                    n(d.average[i]),
                                    n(d.maximum[i])
                                ),
                                ink(FG),
                            );
                        }
                    }
                }
                self.put(
                    x,
                    y + 12,
                    w,
                    "Evictions and recompiles remove observations. Cache lifetimes vary.",
                    ink(DIM),
                );
                self.put(
                    x,
                    y + 13,
                    w,
                    "Query Store counts statements. Dynamic SQL can lack attribution.",
                    ink(DIM),
                );
                if !busy {
                    self.button(x + 23, bottom, "Enter Query Store", ink(CYAN), C::History)
                }
            }
        }
    }
}
