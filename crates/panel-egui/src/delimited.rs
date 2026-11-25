//! Reading a delimited text file (CSV, TSV) into rows of cells.
//!
//! The reader follows RFC 4180: cells are separated by the delimiter and
//! records by a line break (CRLF, or a lone LF or CR); a cell that starts
//! with a double quote runs to its closing quote, and inside it a doubled
//! quote is one quote and a delimiter or a line break is part of the
//! cell. It is lenient where the RFC is strict, so a file some program
//! wrote loosely still reads: a quote in the middle of an unquoted cell
//! is kept as it is, text after a closing quote is kept, records need not
//! have the same number of cells, a byte order mark is skipped, and a
//! blank line is no record. It never fails: any text is some table.
//!
//! It is written here, a few dozen lines, so the panel crates keep to the
//! dependencies they have.

/// The media type of a file of tab-separated values.
pub const TSV: &str = "text/tab-separated-values";

/// A delimited file's rows, read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Delimited {
    /// What each column is called: the first record's cells, or `Column
    /// 1`, `Column 2` and so on for a file with no header (and for a
    /// header's blank cell).
    pub columns: Vec<String>,
    /// The records after the header, each as its cells. A record may have
    /// fewer cells than there are columns, or more.
    pub rows: Vec<Vec<String>>,
    /// Whether the text holds more records than were read.
    pub more: bool,
}

impl Delimited {
    /// The cell of the row `row` in the column `column`; empty where the
    /// record has none.
    pub fn cell(&self, row: usize, column: usize) -> &str {
        self.rows
            .get(row)
            .and_then(|cells| cells.get(column))
            .map_or("", String::as_str)
    }

    /// The place of the column called `name`, as its header says it or
    /// trimmed and in any case.
    pub fn column(&self, name: &str) -> Option<usize> {
        let same = |column: &String| column.trim().eq_ignore_ascii_case(name.trim());
        let exact = self.columns.iter().position(|column| column == name);
        exact.or_else(|| self.columns.iter().position(same))
    }
}

/// What separates the cells of a file of the media type `mime` at `path`:
/// a tab for tab-separated values (by its type, or by a `.tsv` or `.tab`
/// name when the type doesn't say), else a comma.
pub fn delimiter(mime: Option<&str>, path: Option<&str>) -> char {
    let typed = mime.is_some_and(|mime| {
        let essence = mime.split(';').next().unwrap_or_default().trim();
        essence.eq_ignore_ascii_case(TSV)
    });
    let named = path
        .and_then(|path| path.rsplit_once('.'))
        .is_some_and(|(_, end)| ["tsv", "tab"].contains(&end.to_ascii_lowercase().as_str()));
    match typed || named {
        true => '\t',
        false => ',',
    }
}

/// The records of `text`, its cells separated by `delimiter`: `most` of
/// them at most, and whether the text holds more. See the module docs
/// for what is read how.
pub fn records(text: &str, delimiter: char, most: usize) -> (Vec<Vec<String>>, bool) {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut cell = String::new();
    // Inside a quoted cell, and whether the cell being read was quoted
    // (so an empty one still counts as a cell).
    let (mut inside, mut quoted) = (false, false);
    let mut letters = text.chars().peekable();
    while let Some(letter) = letters.next() {
        if inside {
            match letter {
                '"' if letters.peek() == Some(&'"') => {
                    letters.next();
                    cell.push('"');
                }
                '"' => inside = false,
                other => cell.push(other),
            }
            continue;
        }
        match letter {
            '"' if cell.is_empty() && !quoted => (inside, quoted) = (true, true),
            '\r' | '\n' => {
                if letter == '\r' {
                    letters.next_if_eq(&'\n');
                }
                let blank = row.is_empty() && cell.is_empty() && !quoted;
                row.push(std::mem::take(&mut cell));
                quoted = false;
                let record = std::mem::take(&mut row);
                if blank {
                    continue;
                }
                if rows.len() == most {
                    return (rows, true);
                }
                rows.push(record);
            }
            other if other == delimiter => {
                row.push(std::mem::take(&mut cell));
                quoted = false;
            }
            other => cell.push(other),
        }
    }
    // The last record needs no line break after it.
    if !row.is_empty() || !cell.is_empty() || quoted {
        if rows.len() == most {
            return (rows, true);
        }
        row.push(cell);
        rows.push(row);
    }
    (rows, false)
}

/// `text` as a table of at most `most` rows: its first record names the
/// columns when `header`, else every record is a row and the columns are
/// numbered.
pub fn table(text: &str, delimiter: char, header: bool, most: usize) -> Delimited {
    let headed = usize::from(header);
    let (mut rows, more) = records(text, delimiter, most.saturating_add(headed));
    let named = match header && !rows.is_empty() {
        true => rows.remove(0),
        false => Vec::new(),
    };
    let widest = rows.iter().map(Vec::len).max().unwrap_or(0);
    let columns = (0..widest.max(named.len()))
        .map(|at| {
            let name = named.get(at).map(|name| name.trim()).unwrap_or_default();
            match name.is_empty() {
                true => format!("Column {}", at + 1),
                false => name.to_owned(),
            }
        })
        .collect();
    Delimited {
        columns,
        rows,
        more,
    }
}

/// `cell` as a number, when it is one: digits with an optional sign,
/// decimal point and exponent, thousands grouped by commas or spaces
/// allowed, a percent sign or surrounding space ignored. Text that is no
/// number (a name, a date, an empty cell) is `None`.
pub fn number(cell: &str) -> Option<f64> {
    let trimmed = cell.trim().trim_end_matches('%').trim_end();
    let plain: String = trimmed
        .chars()
        .filter(|letter| !matches!(letter, ',' | ' ' | '_'))
        .collect();
    let digits = plain.chars().any(|letter| letter.is_ascii_digit());
    let wordless = plain
        .chars()
        .all(|letter| letter.is_ascii_digit() || matches!(letter, '+' | '-' | '.' | 'e' | 'E'));
    match digits && wordless {
        true => plain.parse::<f64>().ok().filter(|value| value.is_finite()),
        false => None,
    }
}

#[cfg(test)]
mod tests;
