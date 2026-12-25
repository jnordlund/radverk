use super::*;
use crate::sql_tools::review::{
    Command::{self, *},
    Field, Panel, Scope,
};
use Command::{Apply, Back, Export, Import, Profile, Save, Scroll, View};

impl Modal for kind::SqlReview {
    type State = Box<Panel>;
    type Screen = (Scope, usize, Option<Field>, bool, usize, usize);
    const SCREEN: ScreenKey<Self> = |p, _| (p.scope, p.index, p.field, p.split, p.top, p.left);
    const APPROVAL: ApprovalHook<Self> = |p| Approval::Page {
        approval: &mut p.approval,
        can_approve: &mut p.offered,
        top: Some(p.top.min(u16::MAX as usize) as u16),
    };
    const JOBS: Jobs<Self::State> =
        Jobs::AfterTabs(|p| p.busy(), |app| app.update_sql_review(None));
    const KEY: Key<Self> = |p, k, _| p.key(k);
    const PASTE: Paste<Self> = |p, s| p.paste(&s);
    const WHEEL: Wheel<Self> = |_, delta, _, _| Some(Scroll(2 * delta).into());
    const ACTION: Actions<Self::State> = Actions::Workspace(|app, a| match a {
        SqlReview(cmd) => app.update_sql_review(Some(cmd)),
        Dismiss if matches!(&app.dialog,Some(Dialog::SqlReview(p)) if !p.saving()) => {
            app.dialog = None
        }
        _ => {}
    });
    const DRAW: Draw<Self> = |p, ui, app, r| ui.sql_review(p, app, r);
}

impl Canvas<'_, '_> {
    fn sql_review(&mut self, p: &mut Panel, app: &App, r: Rect) {
        let w = (r.width - 6).min(124);
        let h = (r.height - 2).min(38);
        let b = Rect::new((r.width - w - 4) / 2, (r.height - h) / 2, w + 4, h);
        let x = b.x + 2;
        let y = b.y + 1;
        let bottom = b.bottom() - 2;
        let errors = p.errors();
        self.f.render_widget(Clear, b);
        self.f.render_widget(
            Block::bordered().border_style(ink(MINT)).title(if errors {
                " ScriptDom · Local syntax "
            } else {
                " SQL Formatter · Review "
            }),
            b,
        );
        if p.saving() {
            self.put(x, y, w, "Saving style preferences…", ink(GOLD));
            return;
        }
        if let Some(field) = p.field {
            self.put(
                x,
                y,
                w,
                if field == Field::Name {
                    "Save a new style · Name"
                } else {
                    "Paste style JSON · Preview only"
                },
                ink(MINT).bold(),
            );
            self.put(
                x,
                y + 2,
                w,
                &input_tail(&display_text(&p.input), w as usize),
                selected(),
            );
            self.put(x, y + 4, w, &p.status, ink(GOLD));
            self.button(x, bottom, " Enter Continue ", selected(), Save);
            self.button(x + 20, bottom, " Esc Back ", ink(CYAN), Back);
            return;
        }
        self.button(x + w - 11, b.y, " Esc Close ", ink(CYAN), Dismiss);
        if errors {
            let e = &p.errors[p.index];
            self.put(
                x,
                y,
                w,
                &format!(
                    "Error {} of {}   ·   Line {}, column {}",
                    p.index + 1,
                    p.errors.len(),
                    e.line,
                    e.column
                ),
                ink(RED).bold(),
            );
            let start = p
                .index
                .saturating_sub(2)
                .min(p.errors.len().saturating_sub(3));
            for (row, (i, d)) in p.errors.iter().enumerate().skip(start).take(3).enumerate() {
                let label = format!(
                    " {:>4}:{:<4}  {}",
                    d.line,
                    d.column,
                    display_text(&d.message)
                );
                self.button(
                    x,
                    y + 1 + row as u16,
                    &clip(&label, w),
                    if i == p.index { selected() } else { ink(FG) },
                    Choose(i),
                );
            }
            self.button(x, y + 4, " Enter Jump ", ink(CYAN), Jump);
            self.button(x + 14, y + 4, " C Copy ", ink(CYAN), CopyError);
            self.button(x + 24, y + 4, " A Ask agent · draft ", ink(CYAN), Ask);
            self.put(x + 47, y + 4, w - 47, "↑ ↓ Select error", ink(DIM));
            self.put(
                x,
                y + 5,
                w,
                &display_text(&e.message)
                    .chars()
                    .skip(p.left)
                    .collect::<String>(),
                ink(FG),
            );
        } else {
            let scope = match p.scope {
                Scope::Selection => "Selection",
                Scope::Statement => "Statement",
                _ => "Document",
            };
            self.button(x, y, &format!(" R {scope} "), ink(CYAN), CycleScope);
            self.button(
                x + 16,
                y,
                &format!(" Tab Style · {} ", clip(&p.name, 20)),
                selected(),
                NextStyle,
            );
            let default = app.styles.chosen(p.source.profile()).0;
            self.put(x + 51, y, w - 51, &format!("F7 · {default}"), ink(GOLD));
            let s = p.style;
            let fields = [
                if s.lower {
                    "Keywords lower"
                } else {
                    "Keywords UPPER"
                },
                match s.indent {
                    0 => "Indent tabs",
                    2 => "Indent 2",
                    _ => "Indent 4",
                },
                if s.columns {
                    "SELECT multiline"
                } else {
                    "SELECT compact"
                },
                if s.leading {
                    "Commas leading"
                } else {
                    "Commas trailing"
                },
                if s.join {
                    "JOIN new line"
                } else {
                    "JOIN inline"
                },
                if s.on { "ON new line" } else { "ON inline" },
                if s.predicates {
                    "AND/OR multiline"
                } else {
                    "AND/OR compact"
                },
                match s.width {
                    80 => "Wrap 80",
                    100 => "Wrap 100",
                    120 => "Wrap 120",
                    _ => "Wrap off",
                },
                if s.align { "Align AS / =" } else { "Align off" },
            ];
            for (i, label) in fields.iter().enumerate() {
                self.button(
                    x + (i as u16 % 3) * (w / 3),
                    y + 1 + i as u16 / 3,
                    &format!(" {} {label} ", i + 1),
                    ink(FG),
                    OptionAt(i),
                );
            }
            self.button(x, y + 4, " S Save style ", ink(CYAN), Save);
            self.button(x + 15, y + 4, " G Global ", ink(CYAN), Global);
            let profile = p
                .source
                .profile()
                .and_then(|id| app.styles.profiles.get(id));
            if p.source.profile().is_some() {
                self.button(
                    x + 26,
                    y + 4,
                    if profile == Some(&p.name) {
                        " P Clear profile "
                    } else {
                        " P Profile "
                    },
                    ink(CYAN),
                    Profile,
                );
            }
            self.button(x + 45, y + 4, " I Import ", ink(CYAN), Import);
            self.button(x + 56, y + 4, " E Export ", ink(CYAN), Export);
            self.put(
                x,
                y + 5,
                w,
                if app.styles.unavailable {
                    "Cannot read formatter.json. Defaults unavailable."
                } else {
                    "Choose a style or adjust options. Changes stay local until applied."
                },
                ink(DIM),
            );
        }
        self.put(x, y + 6, w, &p.status, ink(GOLD));
        let header = y + 8;
        self.button(
            x,
            header,
            if p.split {
                " V Before | After "
            } else {
                " V Changes "
            },
            ink(CYAN),
            View,
        );
        self.put(
            x + 21,
            header,
            w - 21,
            &format!(
                "PgUp/Dn Scroll   ← → Pan   ·   {}:{}",
                p.top + 1,
                p.left + 1
            ),
            ink(DIM),
        );
        if let Some(view) = &p.preview {
            let height = usize::from(bottom - header - 2);
            let area = Rect::new(x, header + 1, w, height as u16);
            self.sql_changes(p, area);
            if view.changed() && !p.busy() {
                p.offered = true;
                self.button(
                    x,
                    bottom,
                    if errors {
                        " F Quick Fix "
                    } else {
                        " Enter Apply "
                    },
                    selected(),
                    Apply,
                );
            }
        }
        self.put(
            x + 17,
            bottom,
            w - 17,
            "One undo step   ·   No save or execution",
            ink(DIM),
        );
    }

    fn sql_changes(&mut self, p: &Panel, r: Rect) {
        let Some(view) = &p.preview else { return };
        let line = |s: &str| {
            s.chars()
                .skip(p.left)
                .take(r.width.into())
                .map(|c| match c {
                    '\t' => '⇥',
                    c if c.is_control() => '�',
                    _ => c,
                })
                .collect::<String>()
        };
        let mut before = view.before.split('\n').skip(p.top);
        let mut after = view.after.split('\n').skip(p.top);
        let mut y = r.y;
        while y < r.bottom() {
            let (a, b) = (before.next(), after.next());
            if a.is_none() && b.is_none() {
                break;
            }
            let same = a == b;
            if p.split {
                let mid = r.width / 2;
                self.put(
                    r.x,
                    y,
                    mid - 1,
                    &line(a.unwrap_or("")),
                    ink(if same { DIM } else { RED }),
                );
                self.put(r.x + mid, y, 1, "│", ink(DIM));
                self.put(
                    r.x + mid + 2,
                    y,
                    mid - 2,
                    &line(b.unwrap_or("")),
                    ink(if same { DIM } else { MINT }),
                );
                y += 1;
            } else if same {
                self.put(r.x + 2, y, r.width - 2, &line(a.unwrap_or("")), ink(DIM));
                y += 1;
            } else {
                for (s, sign, color) in [(a, "−", RED), (b, "+", MINT)] {
                    if let Some(s) = s
                        && y < r.bottom()
                    {
                        self.put(r.x, y, 1, sign, ink(color));
                        self.put(r.x + 2, y, r.width - 2, &line(s), ink(color));
                        y += 1;
                    }
                }
            }
        }
    }
}
