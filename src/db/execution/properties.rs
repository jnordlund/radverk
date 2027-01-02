use super::*;
use crate::fragments::hidden;
use proptest::{collection::vec, prelude::*, sample::select};

/// One write, and whether a WHERE clause limits that statement itself.
fn write() -> impl Strategy<Value = (String, bool)> {
    let noise = prop_oneof![
        hidden(Just(" WHERE id = 1 ".to_owned())).prop_map(|f| f.sql),
        select(vec!["@where", "(SELECT MAX(y) FROM s WHERE y = 1)", "1"]).prop_map(String::from),
    ];
    (any::<bool>(), noise, any::<bool>()).prop_map(|(update, noise, filtered)| {
        let mut sql = if update {
            format!("UPDATE t SET x = {noise} + 1")
        } else {
            format!("DELETE FROM t {noise}")
        };
        if filtered {
            sql.push_str("\nWHERE id IN (SELECT id FROM s)");
        }
        (sql, filtered)
    })
}

proptest! {
    /// #245: SQL Server may cut the document anywhere, also inside a surrogate pair.
    #[test]
    fn document_chunks_join_into_the_original_text(
        parts in vec(prop_oneof![any::<String>(), Just("🦀".to_owned())], 0..12),
        cuts in vec(any::<prop::sample::Index>(), 0..12),
    ) {
        let text = parts.concat();
        let units: Vec<_> = text.encode_utf16().collect();
        let mut cuts: Vec<_> = cuts.iter().map(|i| i.index(units.len() + 1)).collect();
        cuts.extend([0, units.len()]);
        cuts.sort_unstable();
        let (mut decoder, mut budget, mut joined) = (DocumentDecoder::default(), BYTE_LIMIT, String::new());
        for range in cuts.windows(2) {
            let bytes: Vec<_> = units[range[0]..range[1]]
                .iter()
                .flat_map(|unit| unit.to_le_bytes())
                .collect();
            joined += &decoder.chunk(&bytes, &mut budget).unwrap()[0].raw();
        }
        prop_assert_eq!(joined, text);
        prop_assert_eq!(decoder.high, None);
    }

    /// f7569cd: a WHERE in a comment, string, variable or subquery limits nothing.
    #[test]
    fn a_write_needs_review_unless_every_statement_has_its_own_where(
        writes in vec((write(), select(vec![";\n", "\nGO\n", "\n"])), 1..5),
    ) {
        let sql: String = writes.iter().map(|((sql, _), end)| format!("{sql}{end}")).collect();
        let warnings = write_warnings(&sql);
        prop_assert_eq!(warnings.unfiltered, writes.iter().any(|((_, filtered), _)| !filtered), "{}", sql);
        prop_assert!(!warnings.destructive, "{}", sql);
    }
}
