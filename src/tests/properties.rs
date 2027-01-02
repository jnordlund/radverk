use super::*;
use crate::{
    columns::{Command as Column, Input},
    dialog::input::PathInput,
};
use proptest::{collection::vec, prelude::*, sample::select};

fn column_command() -> impl Strategy<Value = Column> {
    prop_oneof![
        (0..4usize).prop_map(Column::Select),
        (0..4usize).prop_map(Column::Toggle),
        (0..4usize, 0..4usize).prop_map(|(a, b)| Column::DropAt(a, b)),
        any::<bool>().prop_map(Column::Move),
        select(vec![
            Column::Only,
            Column::Pin,
            Column::Reset,
            Column::Mark,
            Column::Fit,
            Column::FitAll,
            Column::Header,
            Column::View,
            Column::Undo,
            Column::Undo,
            Column::Step(1),
            Column::Apply,
        ]),
    ]
}

proptest! {
    /// #141: a filtered path can name another file, so a paste is all or nothing.
    #[test]
    fn a_pasted_path_is_kept_exactly_or_rejected(
        typed in "[a-z/]{0,8}",
        pasted in prop_oneof![any::<String>(), "[a-z/. å]{0,12}", "[a-z]{1,4}[\t\n\r\u{2028}][a-z]{1,4}"],
    ) {
        let mut input = PathInput { value: typed.clone(), rejected: false };
        input.paste(pasted.clone());
        if input.rejected {
            prop_assert_eq!(input.value, typed);
            let unsafe_char = |c: char| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}');
            prop_assert!(pasted.contains(unsafe_char));
        } else {
            prop_assert_eq!(input.value, typed + &pasted);
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// #257: undo belongs to the last command that changed the layout.
    #[test]
    fn column_undo_returns_to_the_layout_before_the_last_change(
        commands in vec((column_command(), 0..80u16), 1..24),
    ) {
        let mut app = App::new();
        app.focus(Pane::Results);
        key(&mut app, Char('v'));
        let mut undo = None;
        for (command, width) in commands {
            let before = app.tab().grid.layout_snapshot();
            if command == Column::Apply {
                app.act(ColumnCommand(Column::Field(Input::Width)));
                app.input(Event::Paste(width.to_string()));
            }
            app.act(ColumnCommand(command));
            if matches!(&app.dialog, Some(Dialog::Columns(p)) if p.field.is_some()) {
                app.act(Dismiss);
            }
            let after = app.tab().grid.layout_snapshot();
            if command == Column::Undo {
                prop_assert!(after == undo.take().unwrap_or(before), "Undo missed a change");
            } else if after != before {
                undo = Some(before);
            }
            prop_assert!(!app.tab().grid.order().is_empty());
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4))]

    /// #204: no terminal size may hide the rows a new user is meant to see.
    #[test]
    fn the_demo_opens_with_its_grid_visible(height in 24..70u16) {
        // Layout breakpoints can be a column or two wide, so try every width.
        for width in 80..160 {
            let mut app = App::new();
            let screen: Vec<_> = paint(&mut app, width, height).chars().collect();
            let header = find(&app, Sort(1));
            for (offset, text) in [(0, "FirstName"), (2, "Erik"), (3, "Sara")] {
                let start = usize::from((header.y + offset) * width + header.x);
                let cell: String = screen[start..start + usize::from(header.width)].iter().collect();
                prop_assert!(cell.contains(text), "{}x{}: {}", width, height, cell);
            }
        }
    }
}
