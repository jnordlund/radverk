use super::*;
use crate::object_search::Command::*;
use crate::object_search::{PAGE, Panel};
use radverk::db::Kind;

fn kind_label(kind: Option<Kind>) -> &'static str {
    match kind {
        None => "All",
        Some(Kind::Table) => "Table",
        Some(Kind::View) => "View",
        Some(Kind::Procedure) => "Procedure",
        Some(Kind::Function) => "Function",
    }
}

impl Modal for kind::Objects {
    type State = Box<crate::object_search::Panel>;
    type Screen = ();
    const SCREEN: ScreenKey<Self> = |_, _| ();
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> =
        Jobs::AfterSources(|p| p.job.is_some(), App::poll_object_search);
    const KEY: Key<Self> = |p, k, _| p.key(k);
    const PASTE: Paste<Self> = |p, text| p.paste(&text);
    const WHEEL: Wheel<Self> = |p, d, _, _| {
        p.step(d);
        None
    };
    const ACTION: Actions<Self::State> = Actions::Workspace(App::object_search_action);
    const DRAW: Draw<Self> = |p, ui, _, r| ui.object_search(p, r);
}

impl Canvas<'_, '_> {
    pub(super) fn object_search(&mut self, panel: &Panel, r: Rect) {
        let w = (r.width - 4).min(116);
        let h = PAGE as u16 + 11;
        let b = Rect::new((r.width - w) / 2, (r.height - h) / 2, w, h);
        self.f.render_widget(Clear, b);
        self.f.render_widget(
            Block::bordered()
                .style(ink(FG))
                .border_style(ink(MINT))
                .title(" Find object "),
            b,
        );
        let x = b.x + 2;
        let y = b.y + 1;
        let width = w - 4;
        self.put(
            x,
            y,
            width - 23,
            &clip(
                &format!("Database   {}", display_text(&panel.database)),
                width - 23,
            ),
            ink(MINT).bold(),
        );
        let count = panel.hits.len();
        let position = if count == 0 { 0 } else { panel.selected + 1 };
        self.put(
            b.right() - 24,
            y,
            22,
            &format!("{position} of {count}"),
            ink(DIM),
        );

        for (schema, label, text) in [
            (false, "Find", &panel.filter.name),
            (true, "Schema", &panel.filter.schema),
        ] {
            let active = schema == panel.schema_focus;
            let line = y + 1 + u16::from(schema);
            let value = if text.is_empty() && !active {
                if schema {
                    "All".into()
                } else {
                    "Objects, columns or parameters".into()
                }
            } else {
                input_tail(text, (width - 34) as usize)
            };
            let cursor = if active { "▏" } else { "" };
            self.put(
                x,
                line,
                width - 22,
                &format!("{label:<9}{value}{cursor}"),
                if active { selected() } else { ink(FG) },
            );
            self.hits
                .push((Rect::new(x, line, width - 22, 1), SearchSchema(schema)));
        }
        self.button(
            b.right() - 22,
            y + 1,
            " Ctrl+U Clear ",
            ink(CYAN),
            Action::Clear,
        );
        self.button(b.right() - 22, y + 2, "←", ink(CYAN), SearchType(-1));
        self.button(
            b.right() - 21,
            y + 2,
            &format!(" Type {:<9} →", kind_label(panel.filter.kind)),
            ink(CYAN),
            SearchType(1),
        );
        self.put(
            x,
            y + 3,
            width,
            "Tab  Find / exact schema     ← →  Object type",
            ink(DIM),
        );

        let schema = width / 5;
        let object = (width - schema - 13) / 2;
        let row = |canvas: &mut Self, line, cells: [&str; 4], style| {
            let mut left = x + 2;
            for (value, size) in
                cells
                    .into_iter()
                    .zip([schema, 11, object, width - schema - 13 - object])
            {
                canvas.put(
                    left,
                    line,
                    size - 1,
                    &clip(&display_text(value), size - 1),
                    style,
                );
                left += size;
            }
        };
        row(
            self,
            y + 4,
            ["Schema", "Type", "Object", "Column / parameter"],
            ink(CYAN).bold(),
        );
        for (i, &hit) in panel.visible().iter().enumerate() {
            let obj = &panel.catalog.objects[hit.object];
            let field = hit.column.map(|j| obj.columns[j].0.as_str()).unwrap_or("");
            let active = hit == panel.hits[panel.selected];
            let style = if active { selected() } else { ink(FG) };
            let line = y + 5 + i as u16;
            self.item(
                b,
                line,
                if active { "›" } else { "" },
                style,
                PickObject(hit),
            );
            row(
                self,
                line,
                [&obj.schema, kind_label(Some(obj.kind)), &obj.name, field],
                style,
            );
        }
        if let Some(&hit) = panel.hits.get(panel.selected) {
            let obj = &panel.catalog.objects[hit.object];
            let mut detail = obj.label();
            if let Some(j) = hit.column {
                let (field, ty) = &obj.columns[j];
                detail.push_str(&format!(" · {field}  {ty}"));
            }
            self.put(
                x,
                b.bottom() - 4,
                width,
                &clip(&display_text(&detail), width),
                ink(MINT),
            );
            self.button(
                b.right() - 18,
                b.bottom() - 2,
                " Enter Reveal ",
                selected(),
                PickObject(hit),
            );
        } else {
            let message = if panel.job.is_some() {
                "Searching…"
            } else {
                panel
                    .message
                    .unwrap_or("No matches. Ctrl+U clears the filters.")
            };
            self.put(x + 2, y + 5, width - 2, message, ink(DIM));
        }
        self.button(x, b.bottom() - 2, " Esc Cancel ", ink(CYAN), Dismiss);
        self.put(
            x + 15,
            b.bottom() - 2,
            36,
            "↑ ↓ Move   PgUp PgDn   Home End",
            ink(DIM),
        );
    }
}
