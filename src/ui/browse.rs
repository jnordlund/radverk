use super::*;

fn filter_text(value: &str) -> String {
    value
        .replace('\t', "\\t")
        .replace('\r', "\\r")
        .replace('\n', "\\n")
}

fn filter_label(f: &radverk::db::browse::Filter) -> String {
    let mut label = format!("{} {}", f.column, f.op.label());
    if f.op.needs_value() {
        label.push(' ');
        if f.value.is_empty() {
            label.push_str("''");
        } else {
            label.push_str(&filter_text(&f.value));
        }
    }
    label
}

impl Modal for kind::Relations {
    type State = crate::relations::Panel;
    type Screen = ();
    const SCREEN: ScreenKey<Self> = |_, _| ();
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::AfterTabs(|p| p.busy(), App::poll_sample);
    const KEY: Key<Self> = |p, k, scroll| {
        use crossterm::event::KeyCode::*;
        match k.code {
            F(2) => return Some(Direction.into()),
            Char('p') if !p.searching => return Some(Sample(false).into()),
            F(3) => return Some(Sample(false).into()),
            F(10) => return Some(JoinPath.into()),
            F(4) => return Some(Sample(true).into()),
            F(5) => return Some(Join.into()),
            F(6) => return Some(CopySql.into()),
            F(7) => return Some(crate::relations::Command::Path(-1).into()),
            F(8) => return Some(crate::relations::Command::Path(1).into()),
            F(9) => return Some(Ancestor(p.ancestor).into()),
            Esc if p.searching => {
                p.searching = false;
                p.search.clear();
                p.filter();
                return None;
            }
            Char('/') if !p.searching => return Some(SearchLinks.into()),
            Backspace | Char(_) if p.searching => {
                let action = input::text_key(k, scroll, || Some(&mut p.search));
                p.filter();
                return action;
            }
            _ => {}
        }
        input::scroll_delta(k.code, 6)
            .map(|d| SelectRelation(d).into())
            .or_else(|| input::message_key(k, scroll))
    };
    const PASTE: Paste<Self> = |p, s| {
        if p.searching {
            input::paste_text(&mut p.search, &s);
            p.filter()
        }
    };
    const WHEEL: Wheel<Self> = |_, d, _, _| Some(SelectRelation(d).into());
    const ACTION: Actions<Self::State> = Actions::Workspace(|app, action| {
        if let RelationCommand(cmd) = action {
            app.relation_command(cmd);
        } else {
            app.prompt_action(action);
        }
    });
    const SUBMIT: fn(&mut App, Self::State) = App::follow;
    const DRAW: Draw<Self> = |p, ui, app, r| ui.relations(app, p, r);
}

impl Modal for kind::Server {
    type State = Box<crate::browse::Draft>;
    type Screen = bool;
    const SCREEN: ScreenKey<Self> = |p, _| p.sorting();
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Idle;
    const KEY: Key<Self> = |p, k, scroll| p.key(k, scroll);
    const PASTE: Paste<Self> = |p, text| p.paste(&text);
    const ACTION: Actions<Self::State> = Actions::Workspace(|app, action| {
        if let RuleCommand(cmd) = action {
            app.rule_command(cmd);
        } else {
            app.prompt_action(action);
        }
    });
    const SUBMIT: fn(&mut App, Self::State) =
        |app, draft| app.apply_rule(draft, crate::browse::Change::Save);
    const DRAW: Draw<Self> = |p, ui, app, r| ui.server_rules(app, p, r);
}

impl Canvas<'_, '_> {
    pub(super) fn preview_bar(&mut self, t: &crate::app::Tab, area: Rect) {
        let page = &t.cell.page;
        let x = area.x + 1;
        let y = area.y;
        let active = t.status == crate::app::Status::TablePreview;
        if page.pageable() {
            self.button(
                x,
                y,
                "[ Prev",
                ink(if active && page.offset > 0 { CYAN } else { DIM }),
                Page(false),
            );
            self.put(
                x + 7,
                y,
                12,
                &format!("Page {}", page.number()),
                ink(FG).bold(),
            );
            self.button(
                x + 19,
                y,
                "Next ]",
                ink(if active && !t.cell.end { CYAN } else { DIM }),
                Page(true),
            );
        } else {
            self.put(
                x,
                y,
                25,
                if active {
                    "Top 100 · no unique key"
                } else {
                    t.status.label()
                },
                ink(DIM),
            );
        }
        let compact = area.width < 66;
        let row_actions = area.right() - if compact { 11 } else { 21 };
        let width = row_actions - x - 28;
        if t.origin.is_some() {
            self.button(
                row_actions,
                y,
                "l Related",
                ink(if t.grid.visible.is_empty() { DIM } else { CYAN }),
                Relations,
            );
        } else {
            let table = t.write_table().ok();
            let insert = table.is_some_and(|t| t.can_insert());
            let delete = table.is_some_and(|t| t.can_delete())
                && !t.grid.visible.is_empty()
                && t.grid.anchor.is_none();
            self.button(
                row_actions,
                y,
                if compact { "i +" } else { "i Insert" },
                ink(if insert { CYAN } else { DIM }),
                InsertRow,
            );
            self.button(
                row_actions + if compact { 5 } else { 10 },
                y,
                if compact { "Del −" } else { "Del Delete" },
                ink(if delete { RED } else { DIM }),
                DeleteRow,
            );
        }
        let sorts = page.sorts.len();
        let filters = page.filters.len();
        let order = match page.sorts.as_slice() {
            [] if width < 18 => "o".into(),
            [] => "o Sort".into(),
            _ if width < 23 => format!("o:{sorts}"),
            [s] => {
                let arrow = if s.descending { "↓" } else { "↑" };
                let full = format!("o Sort {arrow} {}", s.column);
                if full.width() + 17 <= width as usize {
                    full
                } else {
                    format!("o Sort {arrow}")
                }
            }
            _ => format!("o Sort · {sorts}"),
        };
        let space = width.saturating_sub(order.width() as u16 + 2);
        let label = match page.filters.as_slice() {
            [] if space < 8 => "f".into(),
            [] if space < 15 => "f Server".into(),
            [] => "f Server filter".into(),
            _ if space < 11 => format!("f:{filters}"),
            [f] => {
                let condition = filter_label(f);
                if condition.width() + 11 <= space as usize {
                    format!("f Server · {condition}")
                } else {
                    format!("f {condition}")
                }
            }
            _ => format!("f {filters} filters"),
        };
        self.button(
            x + 27,
            y,
            &clip(&label, space),
            ink(if filters > 0 { GOLD } else { CYAN }).bold(),
            ServerFilter,
        );
        self.button(
            x + 27 + space + 2,
            y,
            &order,
            ink(if sorts > 0 { GOLD } else { CYAN }).bold(),
            ServerSort,
        );
    }

    pub(super) fn relations(&mut self, app: &App, panel: &crate::relations::Panel, r: Rect) {
        let t = app.tab();
        let p = &app.sources[t.target].profile;
        let w = (r.width - 6).min(106);
        let count = panel.len();
        let n = count.min(6);
        let path = app.relation_chain();
        let show_path = path.len() > 1;
        let h = n as u16 + 11 + u16::from(show_path) + panel.lines.len().min(5) as u16;
        let b = Rect::new((r.width - w) / 2, (r.height - h) / 2, w, h);
        self.f.render_widget(Clear, b);
        self.f.render_widget(
            Block::bordered()
                .style(ink(FG))
                .border_style(ink(CYAN))
                .title(" Related rows · Read only "),
            b,
        );
        let x = b.x + 3;
        let y = b.y + 1;
        let target = format!(
            "{} · {} / {} · {} · Row {}",
            p.environment,
            p.name,
            p.database,
            t.name,
            t.grid.row + 1
        );
        self.put(
            x,
            y,
            w - 6,
            &clip(&target, w - 6),
            ink(env_color(p.environment)).bold(),
        );
        self.put(
            x,
            y + 2,
            w - 6,
            "Direction   Table  ·  Current column → Related column",
            ink(DIM),
        );
        self.button(
            x,
            y + 1,
            [" F2 All ", " F2 Parents ", " F2 Children "][panel.direction],
            ink(CYAN),
            Direction,
        );
        self.button(x + 15, y + 1, " / Search ", ink(CYAN), SearchLinks);
        self.put(
            x + 26,
            y + 1,
            w - 30,
            &input_tail(&panel.search, (w - 32) as usize),
            ink(MINT),
        );
        let first = panel.selected.saturating_sub(n.saturating_sub(1));
        for (line, i) in (first..first + n).enumerate() {
            self.item(
                b,
                y + 3 + line as u16,
                &format!(" {}", panel.label(i)),
                if panel.selected == i {
                    selected()
                } else {
                    ink(CYAN)
                },
                FollowRelation(i),
            );
        }
        let bottom = b.bottom();
        let mut line = y + 3 + n as u16;
        if show_path {
            let at = panel.ancestor.min(path.len() - 1);
            self.button(x, line, "F10 JOIN path", ink(CYAN), JoinPath);
            let mut left = x + 15;
            for (i, &id) in path.iter().enumerate().skip(at.saturating_sub(2)) {
                let title = format!("{} {}", i + 1, clip(&app.tabs[id].name, 11));
                if left + title.width() as u16 + 2 > b.right() - 3 {
                    break;
                }
                self.button(
                    left,
                    line,
                    &title,
                    ink(if i == at { MINT } else { CYAN }),
                    Ancestor(i),
                );
                left += title.width() as u16 + 2;
            }
            line += 1;
        }
        for text in &panel.lines {
            self.put(x, line, w - 6, &clip(&display_text(text), w - 6), ink(FG));
            line += 1;
        }
        if panel.len() == 0 {
            self.put(
                x,
                bottom - 5,
                w - 6,
                "No matching relationships.",
                ink(GOLD),
            );
            self.button(x, bottom - 3, " Esc  Cancel ", ink(CYAN), Dismiss);
            return;
        }
        for (off, label, command) in [
            (0, "F3 Preview", Sample(false)),
            (13, "F4 Count", Sample(true)),
            (24, "F5 JOIN", Join),
            (34, "F6 Copy SQL", CopySql),
        ] {
            self.button(x + off, bottom - 4, label, ink(CYAN), command);
        }
        if show_path {
            self.button(
                x + 47,
                bottom - 4,
                "F7 ←",
                ink(CYAN),
                crate::relations::Command::Path(-1),
            );
            self.button(
                x + 53,
                bottom - 4,
                "F8 →",
                ink(CYAN),
                crate::relations::Command::Path(1),
            );
            self.button(
                x + 59,
                bottom - 4,
                "F9 Go",
                ink(CYAN),
                Ancestor(panel.ancestor),
            );
        }
        if panel.busy() {
            self.put(
                x,
                bottom - 5,
                w - 6,
                "Reading related rows… Esc Cancel",
                ink(GOLD),
            )
        } else if panel.error.is_empty() {
            let hint = format!(
                "{} / {count}   ↑ ↓ Select · Click or press Enter to open in a new tab.",
                panel.selected + 1
            );
            self.put(x, bottom - 5, w - 6, &clip(&hint, w - 6), ink(DIM));
        } else {
            self.put(x, bottom - 5, w - 6, &clip(panel.error, w - 6), ink(RED));
        }
        self.button(x, bottom - 3, " Esc  Cancel ", ink(CYAN), Dismiss);
        self.button(x + 18, bottom - 3, " ↑ ", ink(CYAN), SelectRelation(-1));
        self.button(x + 22, bottom - 3, " ↓ ", ink(CYAN), SelectRelation(1));
        self.button(
            b.right() - 22,
            bottom - 3,
            " Enter  Open rows ",
            selected(),
            Confirm,
        );
    }

    pub(super) fn server_rules(&mut self, app: &App, d: &crate::browse::Draft, r: Rect) {
        use crate::browse::Rule;
        let t = app.tab();
        let page = &t.cell.page;
        let p = &app.sources[t.target].profile;
        let sorting = d.sorting();
        let b = Rect::new((r.width - 74) / 2, (r.height - 21) / 2, 74, 21);
        self.f.render_widget(Clear, b);
        self.f.render_widget(
            Block::bordered()
                .style(ink(FG))
                .border_style(ink(CYAN))
                .title(if sorting {
                    " Server sort · Preview "
                } else {
                    " Server filter · Preview "
                }),
            b,
        );
        let x = b.x + 3;
        let y = b.y + 1;
        let target = format!(
            "{} · {} / {} · {}",
            p.environment, p.name, p.database, t.name
        );
        self.put(
            x,
            y,
            68,
            &clip(&target, 68),
            ink(env_color(p.environment)).bold(),
        );
        let column = match &d.rule {
            Rule::Filter(f) => &f.column,
            Rule::Sort(s) => &s.column,
        };
        self.put(
            x,
            y + 2,
            68,
            &clip(&format!("Column   {column}"), 68),
            ink(FG).bold(),
        );
        self.button(x - 1, y + 4, "◀", ink(CYAN), CycleChoice(true));
        let mut left = x;
        let mut choice = |label: &str, active, action| {
            let label = format!(" {label} ");
            self.button(
                left,
                y + 4,
                &label,
                if active { selected() } else { ink(CYAN) },
                action,
            );
            left += label.width() as u16 + 1;
        };
        match &d.rule {
            Rule::Filter(f) => {
                for op in radverk::db::browse::Operator::ALL {
                    choice(op.label(), f.op == op, FilterOperator(op));
                }
                if f.op.needs_value() {
                    self.put(
                        x,
                        y + 6,
                        68,
                        &format!("Value    {}▏", input_tail(&filter_text(&f.value), 57)),
                        ink(FG),
                    );
                } else {
                    self.put(x, y + 6, 68, "No value needed", ink(DIM));
                }
                self.put(
                    x,
                    y + 7,
                    68,
                    "Tab / ← →  Comparison    Ctrl+U  Clear value",
                    ink(DIM),
                );
            }
            Rule::Sort(s) => {
                choice("Ascending", !s.descending, SortDirection(false));
                choice("Descending", s.descending, SortDirection(true));
                self.put(
                    x,
                    y + 6,
                    68,
                    "Tab / ← →  Direction    The first column has highest priority.",
                    ink(DIM),
                );
                self.put(
                    x,
                    y + 7,
                    68,
                    if page.pageable() {
                        "The unique key breaks ties."
                    } else {
                        "No unique key. Only the first 100 rows are available."
                    },
                    ink(DIM),
                );
            }
        }
        self.button(left, y + 4, "▶", ink(CYAN), CycleChoice(false));
        let count = d.count(page);
        let title = if sorting {
            "Sort priority"
        } else {
            "Filters · AND"
        };
        self.put(x, y + 9, 32, &format!("{title} ({count})"), ink(FG).bold());
        if count > 0 {
            self.button(x + 32, y + 9, " ↑ ", ink(CYAN), StepRule(false));
            self.button(x + 36, y + 9, " ↓ ", ink(CYAN), StepRule(true));
            self.button(x + 48, y + 9, " Ctrl+X  Clear all ", ink(GOLD), ClearRules);
        }
        let first = d.index.unwrap_or(0).saturating_sub(3);
        for i in first..count.min(first + 4) {
            let label = if sorting {
                let s = &page.sorts[i];
                format!("{} {}", s.column, if s.descending { "↓" } else { "↑" })
            } else {
                filter_label(&page.filters[i])
            };
            self.item(
                b,
                y + 10 + (i - first) as u16,
                &format!(" {}. {label}", i + 1),
                if d.index == Some(i) {
                    selected()
                } else {
                    ink(CYAN)
                },
                PickRule(i),
            );
        }
        if count == 0 {
            self.put(x, y + 10, 68, "None applied", ink(DIM));
        }
        if !sorting && count > 0 {
            self.button(
                x,
                y + 14,
                " Ctrl+N  Add filter on grid column ",
                ink(CYAN),
                AddFilter,
            );
        }
        if !d.error.is_empty() {
            self.put(x, y + 16, 68, d.error, ink(RED));
        } else {
            let hint = match d.index {
                Some(i) => format!("Apply updates rule {} and returns to page 1.", i + 1),
                None => format!("Apply adds rule {} and returns to page 1.", count + 1),
            };
            self.put(x, y + 16, 68, &hint, ink(DIM));
        }
        self.button(x, y + 18, " Esc  Cancel ", ink(CYAN), Dismiss);
        if d.index.is_some() {
            self.button(
                x + 17,
                y + 18,
                if sorting {
                    " Ctrl+R  Remove sort "
                } else {
                    " Ctrl+R  Remove filter "
                },
                ink(GOLD),
                RemoveRule,
            );
        }
        self.button(x + 52, y + 18, " Enter  Apply ", selected(), Confirm);
    }
}
