use anyhow::{anyhow, ensure, Result};
// Require quoted fields to close before
// a delimiter or end of record, including during delimiter detection.
pub(crate) struct Reader<'a> {
    s: &'a str,
    delim: char,
    line: usize,
    width: Option<usize>,
}

pub(crate) fn normalize(s: &str) -> String {
    s.trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\r', "\n")
}

impl<'a> Reader<'a> {
    pub(crate) fn new(s: &'a str, delim: char) -> Self {
        Self {
            s,
            delim,
            line: 1,
            width: None,
        }
    }
    pub(crate) fn remaining(&self) -> bool {
        !self.s.is_empty()
    }

    pub(crate) fn row(&mut self) -> Result<Option<Vec<String>>> {
        while let Some(rest) = self.s.strip_prefix('\n') {
            self.line += 1;
            self.s = rest
        }
        if self.s.is_empty() {
            return Ok(None);
        }
        let input = self.s;
        let start_line = self.line;
        let invalid = |offset: usize, msg: &str| {
            let prefix = &input[..offset];
            let line = start_line + prefix.bytes().filter(|&b| b == 10).count();
            let column = prefix
                .rsplit('\n')
                .next()
                .unwrap_or_default()
                .chars()
                .count()
                + 1;
            if line == start_line {
                anyhow!("parse error on line {line}, column {column}: {msg}")
            } else {
                anyhow!("record on line {start_line}; parse error on line {line}, column {column}: {msg}")
            }
        };
        let mut row = vec![];
        loop {
            let mut cell = String::new();
            if let Some(rest) = self.s.strip_prefix('"') {
                self.s = rest;
                loop {
                    let Some((v, rest)) = self.s.split_once('"') else {
                        return Err(invalid(input.len(), "missing closing quote"));
                    };
                    self.line += v.bytes().filter(|&b| b == 10).count();
                    cell += v;
                    if let Some(rest) = rest.strip_prefix('"') {
                        cell.push('"');
                        self.s = rest;
                        continue;
                    }
                    ensure!(
                        rest.is_empty() || rest.starts_with([self.delim, '\n']),
                        invalid(
                            input.len() - rest.len(),
                            "unexpected character after closing quote"
                        )
                    );
                    self.s = rest;
                    break;
                }
            } else {
                let i = self.s.find([self.delim, '\n']).unwrap_or(self.s.len());
                let v = &self.s[..i];
                if let Some(i) = v.find('"') {
                    return Err(invalid(
                        input.len() - self.s.len() + i,
                        "bare quote in unquoted field",
                    ));
                }
                cell += v;
                self.s = &self.s[i..]
            }
            row.push(cell);
            let offset = input.len() - self.s.len();
            if self.s.starts_with(self.delim) && row.len() >= self.width.unwrap_or(2048) {
                return Err(invalid(
                    offset,
                    if self.width.is_some() {
                        "wrong number of fields"
                    } else {
                        "more than 2048 columns"
                    },
                ));
            }
            if let Some(rest) = self.s.strip_prefix(self.delim) {
                self.s = rest
            } else {
                if *self.width.get_or_insert(row.len()) != row.len() {
                    return Err(invalid(offset, "wrong number of fields"));
                }
                if let Some(rest) = self.s.strip_prefix('\n') {
                    self.line += 1;
                    self.s = rest
                }
                return Ok(Some(row));
            }
        }
    }
}

pub(crate) fn write_row(out: &mut String, row: &[String]) {
    for (i, s) in row.iter().enumerate() {
        if i > 0 {
            out.push(',')
        }
        if s.contains([',', '\n', '\r', '"'])
            || s.starts_with(char::is_whitespace)
            || s == "\\."
            || (s.is_empty() && row.len() == 1)
        {
            out.push('"');
            *out += &s.replace('"', "\"\"");
            out.push('"')
        } else {
            *out += s
        }
    }
    out.push('\n')
}
