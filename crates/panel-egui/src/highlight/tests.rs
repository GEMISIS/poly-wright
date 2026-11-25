use super::*;

const RUST: &str =
    "// Adds one.\nfn add_one(n: u32) -> u32 {\n    let text = \"one\";\n    n + 1\n}\n";
const GDSCRIPT: &str = "# Moves the player.\nextends Node2D\nvar speed = 120.5\nfunc _ready():\n\tprint(\"go\", true)\n\tposition.x += speed * 2\n";

/// The token the stretch of `code` that is exactly `text` was read as.
fn token(code: &str, language: &str, text: &str) -> Option<Token> {
    tokens(code, language)
        .into_iter()
        .find(|(_, range)| code.get(range.clone()) == Some(text))
        .map(|(token, _)| token)
}

/// The token the stretch of `code` holding `text` was read as.
fn token_over(code: &str, language: &str, text: &str) -> Option<Token> {
    let at = code.find(text)?;
    tokens(code, language)
        .into_iter()
        .find(|(_, range)| range.start <= at && at + text.len() <= range.end)
        .map(|(token, _)| token)
}

/// Whether `parts` cover all of `code`, in order, with no gap.
fn covers(code: &str, parts: &[(Token, Range<usize>)]) -> bool {
    let mut at = 0;
    for (_, range) in parts {
        if range.start != at || range.is_empty() {
            return false;
        }
        at = range.end;
    }
    at == code.len()
}

#[test]
fn rust_is_read_by_its_grammar_into_comments_words_text_numbers_and_names() {
    for language in ["rust", "rs", " Rust "] {
        assert!(known(language), "{language}");
        let parts = tokens(RUST, language);
        assert!(covers(RUST, &parts), "{parts:?}");
        assert_eq!(
            token_over(RUST, language, "Adds one."),
            Some(Token::Comment)
        );
        assert_eq!(token_over(RUST, language, "fn"), Some(Token::Keyword));
        assert_eq!(token_over(RUST, language, "let"), Some(Token::Keyword));
        assert_eq!(token_over(RUST, language, "add_one"), Some(Token::Name));
        assert_eq!(token_over(RUST, language, "one\""), Some(Token::Quoted));
        assert_eq!(token_over(RUST, language, "1\n"), None);
        assert_eq!(token(RUST, language, "1"), Some(Token::Number));
    }
    // Each kind of part has a color of its own, in light and in dark.
    for theme in [Theme::dark(), Theme::light()] {
        let colors: std::collections::BTreeSet<[u8; 4]> = TOKENS
            .iter()
            .map(|token| color(&theme, *token).to_array())
            .collect();
        assert_eq!(colors.len(), TOKENS.len());
    }
}

#[test]
fn gdscript_is_read_by_the_scanner() {
    for language in ["gdscript", "gd", "GDScript"] {
        assert!(known(language), "{language}");
        let parts = tokens(GDSCRIPT, language);
        assert!(covers(GDSCRIPT, &parts), "{parts:?}");
        let read = |text: &str| token(GDSCRIPT, language, text);
        assert_eq!(read("# Moves the player."), Some(Token::Comment));
        assert_eq!(read("extends"), Some(Token::Keyword));
        assert_eq!(read("func"), Some(Token::Keyword));
        assert_eq!(read("120.5"), Some(Token::Number));
        assert_eq!(read("true"), Some(Token::Number));
        assert_eq!(read("\"go\""), Some(Token::Quoted));
        assert_eq!(read("print"), Some(Token::Name));
        assert_eq!(read("_ready"), Some(Token::Name));
        assert_eq!(token_over(GDSCRIPT, language, "speed "), Some(Token::Plain));
        assert_eq!(read("+="), Some(Token::Mark));
    }
    // Quoted text keeps what a backslash keeps, ends with its line when
    // nothing closes it, and with the text when that ends first.
    let scanned = |code: &str| tokens(code, "gdscript");
    assert_eq!(
        scanned("'it\\'s' x"),
        [(Token::Quoted, 0..7), (Token::Plain, 7..9)]
    );
    assert_eq!(
        scanned("\"open\nvar"),
        [
            (Token::Quoted, 0..5),
            (Token::Plain, 5..6),
            (Token::Keyword, 6..9)
        ]
    );
    assert_eq!(scanned("\"open"), [(Token::Quoted, 0..5)]);
    assert_eq!(scanned("né(1)").len(), 4);
    assert!(scanned("").is_empty());
}

#[test]
fn a_language_nobody_reads_is_plain() {
    for language in ["text", "", "klingon"] {
        assert!(!known(language), "{language:?}");
        assert_eq!(tokens("fn main() {}", language), [(Token::Plain, 0..12)]);
        assert!(tokens("", language).is_empty());
    }
    // Every language a piece may name is read, but for no language.
    for language in panel_spec::catalog::CODE_LANGUAGES {
        let plain = language == panel_spec::arrange::NO_LANGUAGE;
        assert_eq!(known(language), !plain, "{language}");
    }
}

#[test]
fn code_is_laid_out_in_its_colors_once_while_it_is_shown_unchanged() {
    let ctx = egui::Context::default();
    let theme = Theme::dark();
    let laid = layout(&ctx, RUST, "rust", &theme);
    assert_eq!(laid.text, RUST);
    let color_of = |text: &str| {
        let at = RUST.find(text).unwrap();
        laid.sections
            .iter()
            .find(|section| section.byte_range.contains(&egui::text::ByteIndex(at)))
            .map(|section| section.format.color)
    };
    assert_eq!(color_of("fn"), Some(theme.accent));
    assert_eq!(color_of("Adds"), Some(theme.text_tertiary));
    assert_eq!(color_of("one\""), Some(theme.ok));
    assert_eq!(color_of("add_one"), Some(theme.pending));
    // The same text again is the same layout, not read again.
    assert!(Arc::ptr_eq(&laid, &layout(&ctx, RUST, "rust", &theme)));
    // Another theme colors it again.
    let light = Theme::light();
    let relaid = layout(&ctx, RUST, "rust", &light);
    assert_eq!(relaid.sections[0].format.color, light.text_tertiary);
    // Plain text is one stretch in the text's color.
    let plain = layout(&ctx, RUST, "text", &theme);
    assert_eq!(plain.sections.len(), 1);
    assert_eq!(plain.sections[0].format.color, theme.text);
}

#[test]
fn five_thousand_lines_are_read_once() {
    let long = RUST.repeat(1000);
    let ctx = egui::Context::default();
    let theme = Theme::dark();
    let started = std::time::Instant::now();
    let first = layout(&ctx, &long, "rust", &theme);
    let reading = started.elapsed();
    assert_eq!(first.text.lines().count(), 5000);
    // Shown again unchanged, it is not read again: far quicker than the
    // reading was, and the very same layout.
    let started = std::time::Instant::now();
    let again = layout(&ctx, &long, "rust", &theme);
    let shown = started.elapsed();
    assert!(Arc::ptr_eq(&first, &again));
    assert!(shown < reading, "{shown:?} against {reading:?}");
    assert!(reading < std::time::Duration::from_secs(20), "{reading:?}");
}
