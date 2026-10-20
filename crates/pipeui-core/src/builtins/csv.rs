//! A small RFC 4180 CSV reader for the `csv` builtin: quoted fields with
//! `""` escapes and embedded separators or line breaks, `\n` or `\r\n` row
//! ends, a trailing row end ignored.

/// The rows of `text`, each a list of fields.
pub fn parse(text: &str, delimiter: u8) -> Result<Vec<Vec<String>>, String> {
    let delimiter = char::from(delimiter);
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    let mut line = 1;
    let mut opened = 1;
    while let Some(c) = chars.next() {
        if quoted {
            match c {
                '"' if chars.peek() == Some(&'"') => {
                    chars.next();
                    field.push('"');
                }
                '"' => quoted = false,
                other => {
                    line += usize::from(other == '\n');
                    field.push(other);
                }
            }
            continue;
        }
        match c {
            '"' if field.is_empty() => {
                quoted = true;
                opened = line;
            }
            '\r' if chars.peek() == Some(&'\n') => {}
            '\n' => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
                line += 1;
            }
            c if c == delimiter => row.push(std::mem::take(&mut field)),
            other => field.push(other),
        }
    }
    if quoted {
        return Err(format!(
            "the CSV has a quoted field that never closes (from line {opened})"
        ));
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    Ok(rows)
}
