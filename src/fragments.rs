//! Synthetic T-SQL that every lexer in Radverk must read the same way.
//! Compiled into the tests of both the library and the application.
use proptest::{collection::vec, prelude::*, sample::select};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Region {
    Comment,
    String,
    Name,
}

#[derive(Clone, Debug)]
pub(crate) struct Fragment {
    pub sql: String,
    pub region: Region,
}

/// Put `word` where SQL Server never reads it as code, next to characters that
/// would open or close another region if a lexer lost track of this one.
pub(crate) fn hidden(word: impl Strategy<Value = String>) -> impl Strategy<Value = Fragment> {
    let noise = || {
        vec(
            select(vec!["'", "\"", "[", "]", "-", "--", " ", "å", "🦀", "x"]),
            0..5,
        )
        .prop_map(|parts| parts.concat())
    };
    (noise(), word, noise(), 0..5usize).prop_map(|(before, word, after, kind)| {
        let text = format!("{before}{word}{after}");
        let (sql, region) = match kind {
            0 => (format!("'{}'", text.replace('\'', "''")), Region::String),
            1 => (format!("[{}]", text.replace(']', "]]")), Region::Name),
            2 => (format!("\"{}\"", text.replace('"', "\"\"")), Region::Name),
            3 => (format!("/* {text} /* {text} */ {text} */"), Region::Comment),
            _ => (format!("-- {}\n", text.replace('\n', " ")), Region::Comment),
        };
        Fragment { sql, region }
    })
}
