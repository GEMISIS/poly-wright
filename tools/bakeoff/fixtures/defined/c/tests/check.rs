use fixture_c::wrap;

#[test]
fn lines_fill_up_to_the_width_exactly() {
    assert_eq!(wrap("aaa bbb ccc", 7), vec!["aaa bbb", "ccc"]);
    assert_eq!(wrap("one two three", 20), vec!["one two three"]);
    assert_eq!(wrap("a verylongword b", 4), vec!["a", "verylongword", "b"]);
    assert_eq!(wrap("", 5), Vec::<String>::new());
}
