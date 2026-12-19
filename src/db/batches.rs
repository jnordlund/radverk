//! GO is a client command. Only recognize it at a line boundary outside SQL tokens.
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
    // Only keywords and statement separators need their original spelling.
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
            } else if c.is_ascii_alphabetic() || c == b'_' {
                let start = line.len() - bytes.len() - 1;
                while bytes
                    .next_if(|b| b.is_ascii_alphanumeric() || *b == b'_')
                    .is_some()
                {}
                token(&line[start..line.len() - bytes.len()]);
            } else if !c.is_ascii_whitespace() {
                token(if c == b';' { ";" } else { "?" });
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
mod tests {
    use super::*;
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
