use super::*;

/// The records of `text` as comma-separated values, all of them.
fn csv(text: &str) -> Vec<Vec<String>> {
    let (rows, more) = records(text, ',', usize::MAX);
    assert!(!more);
    rows
}

#[test]
fn cells_are_separated_by_the_delimiter_and_records_by_any_line_break() {
    assert_eq!(csv("a,b,c\n1,2,3\n"), [["a", "b", "c"], ["1", "2", "3"]]);
    // CRLF, a lone CR, and a last record with no break after it.
    assert_eq!(csv("a,b\r\n1,2\r3,4"), [["a", "b"], ["1", "2"], ["3", "4"]]);
    // Empty cells are cells, at either end too.
    assert_eq!(csv(",x,\n"), [["", "x", ""]]);
    assert_eq!(csv("x,"), [["x", ""]]);
    // Records need not be as long as each other.
    assert_eq!(csv("a\nb,c,d\n"), [vec!["a"], vec!["b", "c", "d"]]);
    // A blank line is no record, nor is nothing at all.
    assert_eq!(csv("a\n\n\r\nb\n\n"), [["a"], ["b"]]);
    assert_eq!(csv(""), Vec::<Vec<String>>::new());
    // A byte order mark is no part of the first cell.
    assert_eq!(csv("\u{feff}name,age\n"), [["name", "age"]]);
    // Tabs, for tab-separated values: a comma is then just a letter.
    let (rows, _) = records("a\tb,c\n1\t2\n", '\t', 10);
    assert_eq!(rows, [["a", "b,c"], ["1", "2"]]);
}

#[test]
fn a_quoted_cell_holds_delimiters_line_breaks_and_doubled_quotes() {
    assert_eq!(
        csv("name,note\n\"Lund, A.\",\"said \"\"no\"\"\nthen left\"\n"),
        [["name", "note"], ["Lund, A.", "said \"no\"\nthen left"]]
    );
    // An empty quoted cell is a cell, alone on its line and at the end
    // of the text.
    assert_eq!(csv("\"\"\n"), [[""]]);
    assert_eq!(csv("a\n\"\""), [["a"], [""]]);
    // Loosely written files still read: a quote inside an unquoted cell
    // is a letter, and what follows a closing quote is kept.
    assert_eq!(csv("5\" nail,\"a\"b\n"), [["5\" nail", "ab"]]);
    // A quote never closed runs to the end.
    assert_eq!(csv("a,\"b\nc"), [["a", "b\nc"]]);
}

#[test]
fn only_so_many_records_are_read_and_it_says_when_there_are_more() {
    assert_eq!(
        records("a\nb\nc\n", ',', 2),
        (vec![vec!["a".into()], vec!["b".into()]], true)
    );
    assert_eq!(records("a\nb", ',', 1), (vec![vec!["a".into()]], true));
    assert!(!records("a\nb\n", ',', 2).1);
    assert!(!records("a\nb", ',', 2).1);
    assert_eq!(records("a", ',', 0), (Vec::new(), true));
}

#[test]
fn a_table_is_named_by_its_first_record_or_numbered() {
    let read = table("name, Age ,\nAda,36,x,extra\nGrace\n", ',', true, 10);
    assert_eq!(read.columns, ["name", "Age", "Column 3", "Column 4"]);
    assert_eq!(read.rows.len(), 2);
    assert!(!read.more);
    assert_eq!(read.cell(0, 1), "36");
    assert_eq!(read.cell(0, 3), "extra");
    // Where a record has no cell, or there is no such row, nothing.
    assert_eq!(read.cell(1, 1), "");
    assert_eq!(read.cell(9, 0), "");
    assert_eq!(read.column("name"), Some(0));
    assert_eq!(read.column(" age"), Some(1));
    assert_eq!(read.column("AGE"), Some(1));
    assert_eq!(read.column("height"), None);
    // With no header every record is a row.
    let bare = table("1,2\n3,4\n", ',', false, 10);
    assert_eq!(bare.columns, ["Column 1", "Column 2"]);
    assert_eq!(bare.rows.len(), 2);
    // The header is not one of the rows counted.
    let cut = table("n\n1\n2\n3\n", ',', true, 2);
    assert_eq!((cut.rows.len(), cut.more), (2, true));
    let whole = table("n\n1\n2\n", ',', true, 2);
    assert_eq!((whole.rows.len(), whole.more), (2, false));
    // Nothing is a table of nothing, headed or not.
    assert_eq!(table("", ',', true, 10), Delimited::default());
    assert_eq!(table("", ',', false, 10), Delimited::default());
    // A header alone names its columns.
    assert_eq!(table("a,b\n", ',', true, 10).columns, ["a", "b"]);
}

#[test]
fn the_delimiter_is_a_tab_for_tab_separated_values_by_type_or_by_name() {
    assert_eq!(delimiter(Some("text/csv"), Some("data/a.csv")), ',');
    assert_eq!(
        delimiter(Some("Text/Tab-Separated-Values; charset=utf-8"), None),
        '\t'
    );
    assert_eq!(delimiter(Some("text/plain"), Some("data/a.TSV")), '\t');
    assert_eq!(delimiter(None, Some("a.tab")), '\t');
    assert_eq!(delimiter(None, Some("README")), ',');
    assert_eq!(delimiter(None, None), ',');
    assert!(panel_spec::address::TABLE_TYPES.contains(&TSV));
}

#[test]
fn a_cell_is_a_number_only_when_all_of_it_is() {
    for (cell, value) in [
        ("42", 42.0),
        (" -3.5 ", -3.5),
        ("1,234,567.5", 1_234_567.5),
        ("12 000", 12_000.0),
        ("45%", 45.0),
        ("1e3", 1000.0),
        ("+7", 7.0),
    ] {
        assert_eq!(number(cell), Some(value), "{cell}");
    }
    for cell in [
        "",
        " ",
        "n/a",
        "2021-03-04",
        "12 kg",
        "e",
        "-",
        "1e999",
        "NaN",
        "inf",
    ] {
        assert_eq!(number(cell), None, "{cell}");
    }
}
