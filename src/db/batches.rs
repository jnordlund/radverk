//! GO is a client command. Only recognize it at a line boundary outside SQL tokens.
use std::{iter::Peekable, str::Bytes};

// A keyword can follow a literal without whitespace. Leave the first byte
// outside the literal for the word scanner, including the E in 1EXEC.
fn number(first: u8, bytes: &mut Peekable<Bytes<'_>>) {
    if first == b'0' && bytes.next_if(|b| matches!(b, b'x' | b'X')).is_some() {
        while bytes.next_if(u8::is_ascii_hexdigit).is_some() {}
        return;
    }
    while bytes.next_if(u8::is_ascii_digit).is_some() {}
    if first != b'.' && bytes.next_if_eq(&b'.').is_some() {
        while bytes.next_if(u8::is_ascii_digit).is_some() {}
    }
    let mut exponent = bytes.clone();
    if exponent.next_if(|b| matches!(b, b'e' | b'E')).is_some() {
        exponent.next_if(|b| matches!(b, b'+' | b'-'));
        if exponent.next_if(u8::is_ascii_digit).is_some() {
            while exponent.next_if(u8::is_ascii_digit).is_some() {}
            *bytes = exponent;
        }
    }
}

#[derive(Default)]
pub(super) struct Lexer {
    quote: Option<u8>,
    comments: usize,
}

impl Lexer {
    pub(super) fn outside_token(&self) -> bool {
        self.quote.is_none() && self.comments == 0
    }

    pub(super) fn separator(&mut self, line: &str) -> bool {
        if self.outside_token() {
            let code = line.split_once("--").map_or(line, |(before, _)| before);
            if code.trim().eq_ignore_ascii_case("go") {
                return true;
            }
        }
        self.scan(line, |_| {});
        false
    }

    // Keep quotes and nested comments consistent for batch and read checks.
    // Keep separators and flag unquoted identifier fragments for context checks.
    pub(super) fn scan(&mut self, line: &str, mut token: impl FnMut(&str)) {
        let mut bytes = line.bytes().peekable();
        while let Some(c) = bytes.next() {
            if let Some(end) = self.quote {
                if c == end && bytes.next_if_eq(&end).is_none() {
                    self.quote = None
                }
            } else if c == b'/' && bytes.next_if_eq(&b'*').is_some() {
                self.comments += 1;
            } else if self.comments != 0 {
                if c == b'*' && bytes.next_if_eq(&b'/').is_some() {
                    self.comments -= 1
                }
            } else if c == b'-' && bytes.next_if_eq(&b'-').is_some() {
                break;
            } else if matches!(c, b'\'' | b'"' | b'[') {
                self.quote = Some(if c == b'[' { b']' } else { c });
                token("?");
            } else if c.is_ascii_digit()
                || (c == b'.' && bytes.peek().is_some_and(u8::is_ascii_digit))
            {
                number(c, &mut bytes);
                token("?");
            } else if c.is_ascii_alphabetic() || c == b'_' {
                let start = line.len() - bytes.len() - 1;
                while bytes
                    .next_if(|b| b.is_ascii_alphanumeric() || *b == b'_')
                    .is_some()
                {}
                token(&line[start..line.len() - bytes.len()]);
            } else if !c.is_ascii_whitespace() {
                token(match c {
                    b'(' => "(",
                    b')' => ")",
                    b';' => ";",
                    b'.' => ".",
                    b'$' | b'#' | b'@' | 128..=255 => "@",
                    _ => "?",
                });
            }
        }
    }
}

pub(super) fn split(sql: &str, first_line: usize) -> Vec<(usize, &str)> {
    let mut result = vec![];
    let mut lexer = Lexer::default();
    let (mut start, mut offset, mut line) = (0, 0, first_line);
    for (i, text) in sql.split_inclusive('\n').enumerate() {
        if lexer.separator(text) {
            if !sql[start..offset].trim().is_empty() {
                result.push((line, &sql[start..offset]));
            }
            start = offset + text.len();
            line = first_line + i + 1;
        }
        offset += text.len();
    }
    if !sql[start..].trim().is_empty() {
        result.push((line, &sql[start..]))
    }
    result
}

#[cfg(test)]
mod properties {
    use super::*;
    use crate::fragments::hidden;
    use proptest::{collection::vec, prelude::*, sample::select};

    fn batch() -> impl Strategy<Value = String> {
        let hidden = hidden(Just("\nGO\n".to_owned())).prop_map(|f| f.sql);
        let code = select(vec!["SELECT 1;", "GOTO done", "SELECT [go]", "1 AS go"]);
        vec(prop_oneof![hidden, code.prop_map(String::from)], 1..6)
            .prop_map(|lines| format!("{}\n", lines.join("\n")))
    }

    proptest! {
        #[test]
        fn only_a_separator_outside_sql_tokens_splits_a_script(
            batches in vec((batch(), select(vec!["GO", "go", "  Go\t", "GO -- next", "GO\r"])), 1..5),
        ) {
            let (mut sql, mut expected, mut line) = (String::new(), Vec::new(), 1);
            for (text, separator) in &batches {
                expected.push((line, text.as_str()));
                sql += &format!("{text}{separator}\n");
                line = 1 + sql.matches('\n').count();
            }
            prop_assert_eq!(split(&sql, 1), expected);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numeric_literals_end_before_words_and_preserve_batch_boundaries() {
        let mut tokens = vec![];
        Lexer::default().scan("0Xab12INSERT 1.e+2EXEC .5E-1FROM 123.4 1EXEC", |word| {
            tokens.push(word.to_owned())
        });
        assert_eq!(
            tokens,
            ["?", "INSERT", "?", "EXEC", "?", "FROM", "?", "?", "EXEC"]
        );

        let first = "SELECT 0x, 0xF, .5e1, 1E-2, '1e0\nGO\n' /* 0x\nGO\n*/\n";
        let sql = format!("{first}GO -- split\nSELECT 1e0GO\nGO\nSELECT 0x1");
        assert_eq!(
            split(&sql, 1),
            [(1, first), (7, "SELECT 1e0GO\n"), (9, "SELECT 0x1")]
        );
    }

    #[test]
    fn ignores_quoted_and_commented_separators() {
        let first = "SELECT N'x''a\nGO\ny', [a]]\nGO\nb], \"a\"\"\nGO\nb\";\n/* a /* nested */\nGO\n*/\n-- ' GO\n";
        let s = format!("{first}  gO -- next\r\nGO\nSELECT 'GO'\nGO\n");
        let parts = split(&s, 7);
        assert_eq!(
            parts,
            vec![(7, first), (7 + first.lines().count() + 2, "SELECT 'GO'\n")]
        );
        assert!(split(" \nGO\n go", 1).is_empty());
        assert_eq!(split("GO 2\nGOING", 1).len(), 1);
    }
}
