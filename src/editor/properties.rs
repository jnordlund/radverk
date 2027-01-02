use super::*;
use crate::fragments::{Region, hidden};
use proptest::{collection::vec, prelude::*, sample::Index, sample::select};

// The editor counts a line break as one character, whichever bytes it has.
fn script(size: usize) -> impl Strategy<Value = Vec<&'static str>> {
    vec(
        select(vec![
            "\n", "\r\n", "\r\n", "a", "'", " ", "å", "🦀", "e\u{301}", "--",
        ]),
        0..size,
    )
    .prop_map(|parts| {
        let chars = parts.iter().flat_map(|s| match *s {
            "--" => vec!["-", "-"],
            "e\u{301}" => vec!["e", "\u{301}"],
            s => vec![s],
        });
        chars.collect()
    })
}

fn position(script: &[&str], offset: usize) -> Index2 {
    let before = script[..offset].concat().replace("\r\n", "\n");
    index(&before)
}

proptest! {
    /// #115, #116 and #175: an edit changes the selected bytes and nothing else.
    #[test]
    fn edits_undo_and_redo_keep_every_other_byte(
        start in script(24),
        edits in vec((any::<Index>(), any::<Index>(), script(8)), 1..10),
    ) {
        let mut editor = Editor::new(&start.concat());
        prop_assert_eq!(editor.file_text(), start.concat());
        let (mut script, mut states) = (start, vec![]);
        states.push(script.concat());
        for (from, to, pasted) in edits {
            let (from, to) = (from.index(script.len() + 1), to.index(script.len() + 1));
            editor.set_cursor(position(&script, from), false);
            editor.set_cursor(position(&script, to), true);
            let range = from.min(to)..from.max(to);
            let selected = script[range.clone()].concat();
            prop_assert_eq!(editor.selected().unwrap_or_default(), selected);
            editor.insert(&pasted.concat());
            script.splice(range, pasted);
            prop_assert_eq!(editor.file_text(), script.concat());
            prop_assert_eq!(editor.dirty(), script.concat() != states[0]);
            // Pasting the selection over itself is not a step to undo.
            if states.last() != Some(&script.concat()) {
                states.push(script.concat());
            }
        }
        for state in states.iter().rev().skip(1) {
            prop_assert!(editor.undo_change());
            prop_assert_eq!(&editor.file_text(), state);
        }
        prop_assert!(!editor.dirty() && !editor.can_undo());
        for state in &states[1..] {
            editor.key(KeyEvent::new(Char('y'), Mods::CONTROL));
            prop_assert_eq!(&editor.file_text(), state);
        }
    }

    /// #174: highlighting and search agree with SQL Server on where code stops.
    #[test]
    fn lexers_find_the_same_strings_names_and_comments(
        fragments in vec(hidden(select(vec!["SELECT", "\n", "(", "a\nb"]).prop_map(String::from)), 1..8),
    ) {
        let (mut sql, mut regions, mut spans) = (String::new(), vec![], vec![]);
        for fragment in &fragments {
            sql.push_str(" x+");
            regions.extend([lex::Region::Code; 3]);
            let start = sql.len();
            sql.push_str(&fragment.sql);
            let region = match fragment.region {
                Region::Comment => lex::Region::Comment,
                Region::String => lex::Region::String,
                Region::Name => lex::Region::Name,
            };
            regions.extend(fragment.sql.chars().map(|_| region));
            if fragment.region != Region::Name {
                spans.push(start..sql.trim_end_matches('\n').len());
            }
        }
        prop_assert_eq!(context::search_spans(&sql, 0), spans, "{}", sql);
        let (mut state, mut offset) = (lex::State::default(), 0);
        for line in sql.split('\n') {
            let line: Vec<_> = line.chars().collect();
            let mut i = 0;
            while i < line.len() {
                let from = i;
                let region = state.next(&line, &mut i);
                for (at, expected) in regions[offset + from..offset + i].iter().enumerate() {
                    prop_assert_eq!(region, *expected, "character {} of {}", offset + from + at, sql);
                }
            }
            offset += line.len() + 1;
        }
    }

    /// #252: completion follows the connection, where USE outlives its batch.
    #[test]
    fn completion_uses_the_database_of_the_last_use_statement(
        statements in vec(
            prop_oneof![
                "[a-z_][a-z0-9_ \\].]{0,8}".prop_map(|name| {
                    (format!("USE [{}]", name.replace(']', "]]")), Some(name))
                }),
                "db_[a-z0-9]{0,6}".prop_map(|name| (format!("use {name}"), Some(name))),
                hidden(Just("; USE wrong;".to_owned())).prop_map(|f| (format!("SELECT {}\n1", f.sql), None)),
                select(vec![
                    "SELECT 1 AS n OPTION (USE HINT ('RECOMPILE'))",
                    "DECLARE @use int = 1",
                    "CREATE TABLE #t (id int)",
                ]).prop_map(|sql| (sql.to_owned(), None)),
            ],
            0..8,
        ),
        ends in vec(select(vec![";", ";\n", "\nGO\n", "\n", "\r\nGO\r\n"]), 8),
    ) {
        let mut sql = String::new();
        for ((statement, _), end) in statements.iter().zip(&ends) {
            sql += &format!("{statement}{end}");
        }
        let expected = statements.iter().rev().find_map(|(_, name)| name.clone());
        sql.push_str("SELECT ");
        let cursor = sql.len();
        sql.push_str("\nFROM t;\nUSE later;");
        let context = context::Context::parse(&sql, cursor).unwrap();
        prop_assert_eq!(context.database, expected, "{}", sql);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// #270: a recovery copy read in slices equals the file a save would write.
    #[test]
    fn sliced_copies_equal_the_whole_file(
        lines in vec((select(vec!["a", "å", "🦀"]), 0..40_000usize, select(vec!["\n", "\r\n"])), 0..5),
        blank in 0..40_000usize,
    ) {
        let mut sql: String = lines.iter().map(|(c, n, end)| c.repeat(*n) + end).collect();
        sql.push_str(&"\n".repeat(blank));
        let editor = Editor::new(&sql);
        let mut copy = FileCopy::new(&editor);
        while !copy.read_chunk(&editor) {}
        prop_assert!(copy.chunks.iter().all(|c| c.chars().count() <= 32 * 1024));
        let text = copy.finish();
        prop_assert!(text == editor.file_text() && text == sql);
    }
}
