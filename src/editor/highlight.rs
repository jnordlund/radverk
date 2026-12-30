//! Positions in the normalized editor text, in Unicode scalars, end exclusive.
use radverk::db::{Kind, schema::Catalog};
use ratatui::style::Color;
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Debug, Deserialize, PartialEq)]
pub struct Span(pub usize, pub usize, pub usize, pub Role);

#[derive(Debug, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Keyword,
    String,
    Comment,
    Number,
    Variable,
    Operator,
    Type,
    Function,
    Column,
    Qualifier,
    Alias,
    Table,
    Relation(Box<[String; 2]>),
    #[serde(skip)]
    View,
}

impl Role {
    pub fn color(&self, accent: Color) -> Color {
        use Color::Rgb;
        match self {
            Self::Keyword => Rgb(213, 150, 250),
            Self::String => accent,
            Self::Comment => Rgb(136, 158, 183),
            Self::Number => Rgb(243, 216, 113),
            Self::Variable => Rgb(255, 170, 125),
            Self::Operator => Rgb(190, 202, 220),
            Self::Type => Rgb(114, 178, 255),
            Self::Function => Rgb(255, 196, 105),
            Self::Column => Rgb(201, 227, 250),
            Self::Alias | Self::Qualifier => Rgb(98, 229, 239),
            Self::Table | Self::Relation(_) => Rgb(153, 222, 164),
            Self::View => Rgb(185, 171, 255),
        }
    }
}

// Run on the pipe worker. Only index names requested by this document, and
// distinguish a view only for an unambiguous schema-qualified local reference.
pub fn resolve(spans: &mut [Span], catalog: &Catalog) {
    let mut names = HashMap::new();
    for Span(_, _, _, role) in spans.iter() {
        if let Role::Relation(pair) = role {
            names.insert(pair.each_ref().map(|s| s.to_lowercase()), None);
        }
    }
    if names.is_empty() {
        return;
    }
    for object in &catalog.objects {
        if matches!(object.kind, Kind::Table | Kind::View)
            && let Some(view) =
                names.get_mut(&[object.schema.to_lowercase(), object.name.to_lowercase()])
        {
            *view = Some(view.is_none() && object.kind == Kind::View);
        }
    }
    for Span(_, _, _, role) in spans {
        if let Role::Relation(pair) = role {
            *role = if names[&pair.each_ref().map(|s| s.to_lowercase())] == Some(true) {
                Role::View
            } else {
                Role::Table
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::{Editor, Index2, Overlays};
    use radverk::db::Object;
    use ratatui::{Terminal, backend::TestBackend, layout::Rect, style::Style};

    #[test]
    fn only_a_unique_local_view_gets_the_view_style() {
        let object = Object {
            schema: "dbo".into(),
            name: "Totals".into(),
            kind: Kind::View,
            columns: vec![],
        };
        let mut catalog = Catalog::default();
        for expected in [Role::Table, Role::View, Role::Table] {
            let mut spans = [Span(
                0,
                0,
                6,
                Role::Relation(Box::new(["dbo".into(), "TOTALS".into()])),
            )];
            resolve(&mut spans, &catalog);
            assert_eq!(spans[0].3, expected);
            catalog.objects.push(object.clone());
        }
    }

    #[test]
    fn viewport_preserves_selection_parentheses_and_cursor_over_roles() {
        let mut editor = Editor::new("/* header\r\n🌲 */ SELECT SUM(Amount)");
        let spans = [
            Span(0, 0, 9, Role::Comment),
            Span(1, 0, 4, Role::Comment),
            Span(1, 5, 11, Role::Keyword),
            Span(1, 12, 15, Role::Function),
            Span(1, 16, 22, Role::Column),
        ];
        let mut term = Terminal::new(TestBackend::new(80, 1)).unwrap();
        let mut render = |editor: &mut Editor, highlights: &[Span]| {
            term.draw(|f| {
                editor.draw(
                    f,
                    Rect::new(6, 0, 74, 1),
                    true,
                    Style::default(),
                    Color::Cyan,
                    Overlays {
                        hits: &[],
                        highlights,
                    },
                );
            })
            .unwrap()
            .buffer
            .clone()
        };
        editor.set_cursor(Index2::new(1, 15), false);
        let frame = render(&mut editor, &spans);
        // One extra display cell for the tree, but one source column.
        assert_eq!(frame[(7 + 12, 0)].symbol(), "S");
        assert_eq!(frame[(7 + 12, 0)].fg, Role::Function.color(Color::Cyan));
        assert_eq!(frame[(7 + 15, 0)].bg, Color::Cyan);
        assert_eq!(frame[(7 + 22, 0)].bg, Color::Rgb(243, 216, 113));
        assert_eq!(frame[(7 + 2, 0)].fg, Role::Comment.color(Color::Cyan));
        editor.set_cursor(Index2::new(1, 16), false);
        editor.set_cursor(Index2::new(1, 22), true);
        let frame = render(&mut editor, &spans);
        assert_eq!(frame[(7 + 16, 0)].bg, Color::Rgb(45, 82, 117));
        let fallback = render(&mut editor, &[]);
        assert_eq!(fallback[(7 + 2, 0)].fg, Role::Comment.color(Color::Cyan));
        assert_ne!(fallback[(7 + 12, 0)].fg, Role::Function.color(Color::Cyan));
    }

    #[test]
    #[ignore = "requires the current ScriptDom helper"]
    fn scriptdom_highlights_tokens_and_roles_without_executing_sql() {
        use crate::sql_tools::{Output, Worker};
        let sql = "/* Draft /* nested */\r\nSELECT only paid orders */\r\n\
            DECLARE @Minimum decimal(12, 2) = 100.00;\r\n\
            SELECT o.[Order], SUM(o.Amount) AS Total\r\n\
            FROM dbo.Orders AS o WHERE o.Amount >= @Minimum GROUP BY o.[Order];\r\n\
            GO\r\nSELECT N'🌳 it''s\r\nSELECT', N'🌲', [a]]b] FROM other.dbo.Orders;\r\n\
            USE other; SELECT CAST(1 AS int) FROM dbo.Orders;";
        let catalog = Catalog::from(vec![Object {
            schema: "dbo".into(),
            name: "Orders".into(),
            kind: Kind::View,
            columns: vec![],
        }]);
        let mut worker = Worker::default();
        let Output::Analysis {
            diagnostics,
            highlights,
        } = worker
            .analyze(sql.into(), catalog.into())
            .blocking_recv()
            .unwrap()
            .unwrap()
        else {
            panic!("missing highlights")
        };
        assert!(diagnostics.is_empty());
        let lines: Vec<Vec<char>> = sql.lines().map(|line| line.chars().collect()).collect();
        let mut last = (0, 0);
        let mut tokens = Vec::new();
        for Span(row, start, end, role) in highlights {
            assert!(last <= (row, start) && start < end);
            last = (row, end);
            tokens.push((lines[row][start..end].iter().collect::<String>(), role));
        }
        assert_eq!(tokens.iter().filter(|(_, r)| *r == Role::Table).count(), 2);
        for (text, role) in [
            ("CAST", Role::Function),
            ("SELECT only paid orders */", Role::Comment),
            ("@Minimum", Role::Variable),
            ("decimal", Role::Type),
            ("100.00", Role::Number),
            ("[Order]", Role::Column),
            ("SUM", Role::Function),
            ("o", Role::Qualifier),
            ("Total", Role::Alias),
            ("Orders", Role::View),
            ("Orders", Role::Table),
            (">", Role::Operator),
            ("N'🌳 it''s", Role::String),
            ("SELECT'", Role::String),
            ("[a]]b]", Role::Column),
        ] {
            assert!(tokens.contains(&(text.into(), role)), "{text}: {tokens:?}");
        }
        let invalid = worker
            .analyze("SELECT o.".into(), Default::default())
            .blocking_recv()
            .unwrap()
            .unwrap();
        assert!(matches!(invalid, Output::Diagnostics(errors) if !errors.is_empty()));
    }
}
