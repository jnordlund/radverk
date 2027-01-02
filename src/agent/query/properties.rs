use super::*;
use crate::fragments::hidden;
use execution::NON_READ_KEYWORDS;
use proptest::{collection::vec, prelude::*, sample::select};

fn keyword() -> impl Strategy<Value = String> {
    (select(NON_READ_KEYWORDS), any::<bool>()).prop_map(|(word, lower)| {
        if lower {
            word.to_lowercase()
        } else {
            word.into()
        }
    })
}

proptest! {
    /// #109: T-SQL needs no space between a number and the next keyword.
    #[test]
    fn a_number_never_hides_the_keyword_after_it(
        number in prop_oneof![
            "0[xX][0-9a-fA-F]{0,8}",
            "[0-9]{1,6}",
            "[0-9]{0,3}\\.[0-9]{1,3}",
            "[0-9]{1,3}\\.",
            "[0-9]{1,3}[eE][+-]?[0-9]{1,2}",
        ],
        word in keyword(),
    ) {
        // 0xDELETE is the literal 0xDE followed by LETE, also in SQL Server.
        let hex = number.to_lowercase().starts_with("0x");
        prop_assume!(!(hex && word.starts_with(|c: char| c.is_ascii_hexdigit())));
        let sql = format!("SELECT {number}{word} t");
        prop_assert_eq!(validate(&sql).unwrap_err().code, FORBIDDEN.code, "{}", sql);
    }

    #[test]
    fn keywords_only_count_outside_strings_names_and_comments(
        fragments in vec(hidden(keyword()), 1..8),
        exposed in keyword(),
        at in any::<prop::sample::Index>(),
    ) {
        let mut parts: Vec<_> = fragments.into_iter().map(|f| f.sql).collect();
        let read = format!("SELECT 1 {}", parts.join(" + "));
        prop_assert!(validate(&read).is_ok(), "{}", read);
        parts.insert(at.index(parts.len() + 1), exposed);
        let write = format!("SELECT 1 {}", parts.join(" + "));
        prop_assert_eq!(validate(&write).unwrap_err().code, FORBIDDEN.code, "{}", write);
    }
}
