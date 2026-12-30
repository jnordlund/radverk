use super::*;
use crate::procedure::{Command as C, Panel, Preset};
use radverk::db::procedure::Input;

impl Modal for kind::Procedure {
    type State = Box<Panel>;
    type Screen = (usize, Option<Preset>, usize, bool);
    const SCREEN: ScreenKey<Self> = |p, _| (p.selected, p.preset, p.set_index, p.review.is_some());
    const APPROVAL: ApprovalHook<Self> = |p| {
        p.review
            .as_mut()
            .map_or(Approval::None, |(r, _)| Approval::Review(r))
    };
    const JOBS: Jobs<Self::State> = Jobs::AfterSources(|p| p.busy(), App::procedure_tick);
    const KEY: Key<Self> = |p, k, _| p.key(k);
    const PASTE: Paste<Self> = |p, s| p.edit(&s, false);
    const WHEEL: Wheel<Self> = |_, d, _, _| Some(C::Step(d).into());
    const ACTION: Actions<Self::State> = Actions::Workspace(App::procedure_action);
    const DRAW: Draw<Self> = |p, ui, _, r| ui.procedure(p, r);
}
impl Canvas<'_, '_> {
    fn procedure(&mut self, p: &mut Panel, r: Rect) {
        if let Some((body, _)) = &mut p.review {
            // The final lines contain the invocation. Never approve from
            // the binding summary or the catalog check alone.
            if let Some(sql) = &body.sql {
                body.sql_start = sql.lines.saturating_sub(1);
            }
            return self.review_sql(
                body,
                r,
                if p.profile.environment == Environment::Prod {
                    " Execute procedure · PROD "
                } else {
                    " Execute procedure · Review "
                },
                "New session · Writes can commit · Review to the end · Esc to edit",
                " y  Execute ",
            );
        }
        let w = (r.width - 4).min(108);
        let n = p.inputs.len();
        let h = (r.height - 2).min(14 + n.clamp(2, 18) as u16);
        let b = Rect::new((r.width - w) / 2, (r.height - h) / 2, w, h);
        let (x, y, w, bottom) = (b.x + 2, b.y + 1, w - 4, b.bottom() - 2);
        self.f.render_widget(Clear, b);
        self.f.render_widget(
            Block::bordered()
                .style(ink(FG))
                .border_style(ink(MINT))
                .title(" Execute procedure "),
            b,
        );
        self.put(
            x,
            y,
            w,
            &display_text(&p.destination()),
            ink(env_color(p.profile.environment)).bold(),
        );
        self.put(
            x,
            y + 1,
            w,
            &display_text(&p.object.quoted_name()),
            ink(FG).bold(),
        );
        self.button(x, bottom, "Esc Back", ink(CYAN), C::Back);
        self.put(x, bottom - 2, w, p.message, ink(GOLD));
        if p.busy() {
            return;
        }
        if let Some(mode) = p.preset {
            if mode == Preset::List {
                self.put(
                    x,
                    y + 3,
                    w,
                    "Saved sets · ↑ ↓ Select · Recall clears omitted fields",
                    ink(MINT).bold(),
                );
                let height = usize::from(bottom - y - 6);
                let first = (p.set_index + 1).saturating_sub(height);
                for (i, entry) in p.sets.iter().enumerate().skip(first).take(height) {
                    let line = y + 4 + (i - first) as u16;
                    let flag = if entry.changed {
                        " · Needs review"
                    } else {
                        ""
                    };
                    let style = if i == p.set_index {
                        selected()
                    } else {
                        ink(FG)
                    };
                    self.put(x, line, w, &format!("{}{flag}", entry.name), style);
                    self.hits.push((Rect::new(x, line, w, 1), C::Select(i)));
                }
                if !p.sets.is_empty() {
                    self.button(x + 12, bottom, "Enter Recall", ink(MINT).bold(), C::Apply);
                    self.button(x + 28, bottom, "F2 Replace", ink(CYAN), C::Replace);
                    self.button(x + 42, bottom, "Del Delete", ink(GOLD), C::DeleteSet);
                }
                return;
            }
            let (title, action) = match mode {
                Preset::New => ("Save parameter set · New name", "Enter Save set"),
                Preset::Replace => ("Replace saved parameter set?", "Enter Replace set"),
                Preset::Delete => ("Delete saved parameter set?", "Enter Delete set"),
                Preset::List => unreachable!(),
            };
            let name = if mode == Preset::New {
                format!("{}▏", p.set_name)
            } else {
                p.sets[p.set_index].name.clone()
            };
            self.put(x, y + 3, w, title, ink(MINT).bold());
            self.put(x, y + 4, w, &input_tail(&name, w as usize), selected());
            if mode == Preset::Delete {
                self.put(
                    x,
                    y + 6,
                    w,
                    "Deletes the file. Current inputs stay in the form.",
                    ink(GOLD),
                );
            } else {
                self.put(
                    x,
                    y + 6,
                    w,
                    "Plain text in procedure-sets/ beside config.toml. Omit secrets.",
                    ink(GOLD),
                );
                let included = p.include.iter().filter(|v| **v).count();
                self.put(
                    x,
                    y + 7,
                    w,
                    &format!("{included} of {n} fields included · Omitted fields reopen unset."),
                    ink(FG),
                );
                self.put(
                    x,
                    y + 8,
                    w,
                    if mode == Preset::Replace {
                        "Replaces all previous values in this set. Esc cancels."
                    } else {
                        "Esc to change the selection with F4."
                    },
                    ink(FG),
                );
            }
            self.button(x + 12, bottom, action, ink(MINT).bold(), C::Apply);
            return;
        }
        self.button(x + 11, bottom, "F8 Script as EXEC", ink(CYAN), C::Script);
        let Some(s) = &p.signature else { return };
        if n == 0 {
            self.put(
                x,
                y + 4,
                w,
                "No parameters · Review before running.",
                ink(FG),
            );
        } else {
            let height = usize::from(h - 14);
            let first = (p.selected + 1).saturating_sub(height);
            let col = w / 2;
            self.put(x, y + 3, col, "Parameter · Type", ink(DIM));
            self.put(x + col, y + 3, w - col, "Value", ink(DIM));
            self.put(x + w - 6, y + 3, 6, "Save", ink(DIM));
            for (j, a) in s.args.iter().enumerate().skip(first).take(height) {
                let line = y + 4 + (j - first) as u16;
                let active = j == p.selected;
                let style = if active { selected() } else { ink(FG) };
                let label = format!(
                    "{} {} {}{}",
                    if active { "›" } else { " " },
                    a.name,
                    a.datatype(),
                    if a.output { " OUTPUT" } else { "" }
                );
                self.put(
                    x,
                    line,
                    col - 1,
                    &clip(&display_text(&label), col - 1),
                    style,
                );
                let text = match &p.inputs[j] {
                    Input::Missing if p.needs_review[j] => "‹unset · review›".into(),
                    Input::Missing => "‹unset›".into(),
                    Input::Value(s) => format!("{s:?}"),
                    Input::Null => "NULL".into(),
                    Input::Default => "DEFAULT".into(),
                };
                self.put(
                    x + col,
                    line,
                    w - col - 7,
                    &input_tail(&text, (w - col - 7) as usize),
                    style,
                );
                self.hits.push((Rect::new(x, line, w - 7, 1), C::Select(j)));
                self.button(
                    x + w - 6,
                    line,
                    if p.include[j] { "[x]" } else { "[ ]" },
                    ink(CYAN),
                    C::Toggle(j),
                );
            }
            let a = &s.args[p.selected];
            let hint = if !a.supported() && a.output {
                "Cannot bind OUTPUT · F8 for EXEC"
            } else if !a.supported() && a.optional {
                "Optional · DEFAULT only or F8 for EXEC"
            } else if !a.supported() {
                "Default unknown · DEFAULT only or F8 for EXEC"
            } else if a.optional {
                "Optional · DEFAULT available"
            } else {
                "Default unknown · Check definition"
            };
            self.put(
                x,
                bottom - 5,
                w,
                &format!(
                    "{}/{} · {}{} · {hint}",
                    p.selected + 1,
                    n,
                    a.datatype(),
                    if a.output { " OUTPUT" } else { "" }
                ),
                ink(DIM),
            );
            self.put(
                x,
                bottom - 4,
                w,
                "Type a value · ↑ ↓ Parameter · ← → Value / NULL / DEFAULT",
                ink(FG),
            );
            self.button(x, bottom - 3, "←", ink(CYAN), C::Mode(-1));
            self.button(x + 2, bottom - 3, "→ Mode", ink(CYAN), C::Mode(1));
            self.button(x + 11, bottom - 3, "Del Unset", ink(CYAN), C::Clear);
            self.button(
                x + 23,
                bottom - 3,
                "F4 Include in set",
                ink(CYAN),
                C::Toggle(p.selected),
            );
            self.button(x + 44, bottom - 3, "F7 Empty", ink(CYAN), C::Empty);
            self.button(x + 31, bottom, "F2 Save", ink(CYAN), C::Preset(true));
        }
        self.button(x + 41, bottom, "F3 Sets", ink(CYAN), C::Preset(false));
        self.button(x + w - 11, bottom, "F5 Review", ink(MINT).bold(), C::Review);
    }
}
