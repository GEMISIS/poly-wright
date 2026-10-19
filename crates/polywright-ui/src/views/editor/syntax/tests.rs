//! The tokenizers, language by language, on what each family writes.

use super::Token::*;
use super::*;

/// The highlighted runs of `text` in `language`, as text.
fn runs(language: Language, text: &str) -> Vec<(&str, Token)> {
    tokens(language, text)
        .into_iter()
        .map(|(range, token)| (text.get(range).expect("on a boundary"), token))
        .collect()
}

/// The runs of `text` marked `token`.
fn only(language: Language, text: &str, token: Token) -> Vec<&str> {
    runs(language, text)
        .into_iter()
        .filter(|(_, found)| *found == token)
        .map(|(text, _)| text)
        .collect()
}

#[test]
fn a_file_s_name_picks_its_language() {
    let cases = [
        ("src/main.rs", Language::Rust),
        ("a.ts", Language::Script),
        ("a.MJS", Language::Script),
        ("src/App.tsx", Language::Jsx),
        ("a.jsx", Language::Jsx),
        ("tool.py", Language::Python),
        ("main.go", Language::Go),
        ("App.swift", Language::CLike),
        ("Main.java", Language::CLike),
        ("run.sh", Language::Shell),
        ("Dockerfile", Language::Shell),
        ("deploy/Makefile", Language::Shell),
        (".env", Language::Shell),
        ("schema.sql", Language::Sql),
        ("package.json", Language::Json),
        ("Cargo.toml", Language::Toml),
        ("Cargo.lock", Language::Toml),
        ("ci.yml", Language::Yaml),
        ("README.md", Language::Markdown),
        ("index.html", Language::Markup),
        ("logo.svg", Language::Markup),
        ("app.css", Language::Css),
        ("LICENSE", Language::Plain),
        ("notes.txt", Language::Plain),
    ];
    for (path, language) in cases {
        assert_eq!(super::language(path), language, "{path}");
    }
    assert_eq!(fenced("rust"), Language::Rust);
    assert_eq!(fenced("typescript"), Language::Script);
    assert_eq!(fenced("javascript"), Language::Script);
    assert_eq!(fenced("python"), Language::Python);
    assert_eq!(fenced("shell"), Language::Shell);
    assert_eq!(fenced("console"), Language::Shell);
    assert_eq!(fenced("tsx"), Language::Jsx);
    assert_eq!(fenced("mermaid"), Language::Plain);
}

#[test]
fn plain_text_has_no_runs() {
    assert_eq!(runs(Language::Plain, "fn main() {}"), []);
}

#[test]
fn rust_colors_keywords_types_calls_macros_lifetimes_and_literals() {
    let code = "pub fn read<'a>(path: &'a str) -> Result<String, Error> {\n    \
                let c = 'x'; let e = '\\n';\n    println!(\"{path}\"); // done\n    \
                if a != b { return Ok(0x1F) } /* block */\n}";
    assert_eq!(
        only(Language::Rust, code, Keyword),
        ["pub", "fn", "let", "let", "if", "return"]
    );
    assert_eq!(
        only(Language::Rust, code, Type),
        ["'a", "'a", "Result", "String", "Error"]
    );
    assert_eq!(
        only(Language::Rust, code, Function),
        ["println"],
        "a generic function's name is not followed by its parenthesis"
    );
    assert_eq!(
        only(Language::Rust, code, String),
        ["'x'", "'\\n'", "\"{path}\""]
    );
    assert_eq!(only(Language::Rust, code, Number), ["Ok", "0x1F"]);
    assert_eq!(
        only(Language::Rust, code, Comment),
        ["// done", "/* block */"]
    );
    assert!(only(Language::Rust, code, Punctuation).contains(&"!"));
}

#[test]
fn scripts_and_their_template_strings() {
    let code = "const a = `two\nlines`; let n = null; foo.bar(1.5e3); if (a < b) {}";
    assert_eq!(only(Language::Script, code, String), ["`two\nlines`"]);
    assert_eq!(only(Language::Script, code, Number), ["null", "1.5e3"]);
    assert_eq!(only(Language::Script, code, Function), ["bar"]);
    assert_eq!(
        only(Language::Script, code, Tag),
        [""; 0],
        "no JSX in plain scripts"
    );
}

#[test]
fn an_unclosed_string_or_comment_runs_to_its_end() {
    assert_eq!(only(Language::Script, "a = \"open\nb", String), ["\"open"]);
    assert_eq!(only(Language::Script, "a = 'esc\\", String), ["'esc\\"]);
    assert_eq!(only(Language::Script, "x /* never", Comment), ["/* never"]);
}

#[test]
fn jsx_tags_attributes_text_and_the_code_inside_them() {
    let code = "function App() {\n  return (\n    <main className=\"app\" data-id='x'>\n      \
                <h1>Don't {count + 1}</h1>\n      <Foo.Bar on={() => go(1)} />\n      \
                {ok ? <p>yes</p> : null}\n      <>\n      </>\n    </main>\n  );\n}\nconst less = a < b;";
    assert_eq!(
        only(Language::Jsx, code, Tag),
        ["main", "h1", "h1", "Foo.Bar", "p", "p", "main"]
    );
    assert_eq!(
        only(Language::Jsx, code, Attribute),
        ["className", "data-id", "on"]
    );
    assert_eq!(only(Language::Jsx, code, String), ["\"app\"", "'x'"]);
    assert_eq!(only(Language::Jsx, code, Function), ["App", "go"]);
    assert_eq!(only(Language::Jsx, code, Number), ["1", "1", "null"]);
    assert!(
        !only(Language::Jsx, code, String).contains(&"'t {count + 1}</h1>"),
        "an apostrophe in the text opens no string"
    );
    let runs = runs(Language::Jsx, code);
    assert!(runs.contains(&("<", Punctuation)), "{runs:?}");
    assert!(runs.contains(&("</", Punctuation)));
    assert!(runs.contains(&("/>", Punctuation)));
}

#[test]
fn a_jsx_tag_after_a_keyword_or_a_line_break_and_one_left_open() {
    assert_eq!(only(Language::Jsx, "<App />", Tag), ["App"]);
    assert_eq!(only(Language::Jsx, "return <a>", Tag), ["a"]);
    assert_eq!(only(Language::Jsx, "x\n  <b />", Tag), ["b"]);
    assert_eq!(only(Language::Jsx, "a <b", Tag), [""; 0], "a comparison");
    assert_eq!(
        only(Language::Jsx, "a = < 3", Tag),
        [""; 0],
        "no name after it"
    );
    assert_eq!(only(Language::Jsx, "x = <div class=\"a", Tag), ["div"]);
    assert_eq!(only(Language::Jsx, "f(<i on={{a: 1}", Attribute), ["on"]);
    assert_eq!(
        only(Language::Jsx, "x = (<b></c></d>)", Tag),
        ["b", "c", "d"]
    );
}

#[test]
fn python_triple_strings_and_classes() {
    let code = "class Plan:\n    \"\"\"A plan.\n    Two lines.\"\"\"\n    def done(self) -> bool:\n        return True  # yes";
    assert_eq!(
        only(Language::Python, code, Keyword),
        ["class", "def", "self", "return"]
    );
    assert_eq!(
        only(Language::Python, code, String),
        ["\"\"\"A plan.\n    Two lines.\"\"\""]
    );
    assert_eq!(only(Language::Python, code, Type), ["Plan"]);
    assert_eq!(only(Language::Python, code, Number), ["True"]);
    assert_eq!(only(Language::Python, code, Comment), ["# yes"]);
}

#[test]
fn go_c_like_shell_and_sql_have_their_own_words() {
    assert_eq!(
        only(Language::Go, "func main() { x := nil }", Keyword),
        ["func"]
    );
    assert_eq!(
        only(Language::Go, "func main() { x := nil }", Number),
        ["nil"]
    );
    assert_eq!(
        only(
            Language::CLike,
            "public static void main() { return nullptr; }",
            Keyword
        ),
        ["public", "static", "void", "return"]
    );
    let shell = "export PATH=$HOME/bin # set\nif true; then echo \"$USER\"; fi";
    assert_eq!(only(Language::Shell, shell, Attribute), ["$HOME"]);
    assert_eq!(
        only(Language::Shell, shell, Keyword),
        ["export", "if", "then", "fi"]
    );
    assert_eq!(only(Language::Shell, shell, Comment), ["# set"]);
    assert_eq!(
        only(Language::Shell, "a $ b", Attribute),
        [""; 0],
        "a lone dollar"
    );
    let sql = "SELECT name FROM plans WHERE done = false -- open";
    assert_eq!(
        only(Language::Sql, sql, Keyword),
        ["SELECT", "FROM", "WHERE"]
    );
    assert_eq!(only(Language::Sql, sql, Number), ["false"]);
    assert_eq!(only(Language::Sql, sql, Comment), ["-- open"]);
}

#[test]
fn json_keys_are_told_from_values() {
    let json = "{\n  \"name\": \"northstar\", // why\n  \"private\" : true,\n  \"n\": [1, null]\n}";
    assert_eq!(
        only(Language::Json, json, Attribute),
        ["\"name\"", "\"private\"", "\"n\""]
    );
    assert_eq!(only(Language::Json, json, String), ["\"northstar\""]);
    assert_eq!(only(Language::Json, json, Number), ["true", "1", "null"]);
    assert_eq!(only(Language::Json, json, Comment), ["// why"]);
    assert!(only(Language::Json, "{\"n\": 1}", Attribute).contains(&"\"n\""));
}

#[test]
fn toml_and_ini_tables_keys_values_and_comments() {
    let toml = "# The app\n[package]\nname = \"northstar\" # its name\nversion = 1.2\nlocal = true\npath = here\n; ini comment\n\n=bad\n";
    assert_eq!(
        only(Language::Toml, toml, Comment),
        ["# The app", "# its name", "; ini comment"]
    );
    assert_eq!(only(Language::Toml, toml, Type), ["[package]"]);
    assert_eq!(
        only(Language::Toml, toml, Attribute),
        ["name", "version", "local", "path"]
    );
    assert_eq!(only(Language::Toml, toml, String), ["\"northstar\""]);
    assert_eq!(only(Language::Toml, toml, Number), ["1.2", "true"]);
}

#[test]
fn yaml_keys_list_items_and_what_is_not_a_key() {
    let yaml = "name: ci\non:\n  - push\n  - 'pull'\nurl: http://x\n\"quoted\": no\nlast:";
    assert_eq!(
        only(Language::Yaml, yaml, Attribute),
        ["name", "on", "url", "last"]
    );
    assert_eq!(only(Language::Yaml, yaml, String), ["'pull'", "\"quoted\""]);
    assert_eq!(only(Language::Yaml, yaml, Number), ["no"]);
    assert!(runs(Language::Yaml, yaml).contains(&("- ", Punctuation)));
}

#[test]
fn markdown_headings_quotes_lists_code_and_links() {
    let md = "# Sync\n\n> A quote\n- item with `code` and [a link](https://x.dev)\n12. twelfth\n#hashtag\n```ts\nconst a = 1;\n```\n```\nplain\n```\n  * nested\n";
    assert_eq!(only(Language::Markdown, md, Heading), ["# Sync"]);
    assert_eq!(only(Language::Markdown, md, Comment), ["> A quote"]);
    assert_eq!(
        only(Language::Markdown, md, String),
        ["`code`", "(https://x.dev)"]
    );
    assert_eq!(
        only(Language::Markdown, md, Punctuation)
            .into_iter()
            .filter(|run| !run.starts_with("```"))
            .collect::<Vec<_>>(),
        ["- ", "12. ", "=", ";", "* "]
    );
    assert_eq!(only(Language::Markdown, md, Keyword), ["const"]);
    assert_eq!(only(Language::Markdown, md, Number), ["1"]);
    assert_eq!(
        only(Language::Markdown, "```rust\nfn a() {}", Keyword),
        ["fn"],
        "an unclosed fence still highlights"
    );
    assert_eq!(
        only(Language::Markdown, "a `b and ](c", String),
        ["`b and ](c",]
    );
    assert_eq!(list_marker("12x. no"), 0);
    assert_eq!(list_marker("plain"), 0);
}

#[test]
fn markup_tags_comments_declarations_entities_and_embedded_code() {
    let html = "<!DOCTYPE html>\n<!-- top -->\n<svg xlink:href=\"#a\" aria-label='x'>&amp; &#169; & a &x\n\
                <script type=\"module\">const a = 1;</script>\n<style>p { color: red; }</style>\n</svg>\n<?xml?>";
    assert_eq!(
        only(Language::Markup, html, Keyword),
        ["<!DOCTYPE html>", "const", "<?xml?>"]
    );
    assert_eq!(only(Language::Markup, html, Comment), ["<!-- top -->"]);
    assert_eq!(
        only(Language::Markup, html, Tag),
        ["svg", "script", "script", "style", "p", "style", "svg"]
    );
    assert_eq!(
        only(Language::Markup, html, Attribute),
        ["xlink:href", "aria-label", "type", "color"]
    );
    assert_eq!(
        only(Language::Markup, html, Number),
        ["&amp;", "&#169;", "1", "red"]
    );
    assert_eq!(
        only(Language::Markup, "<!-- open", Comment),
        ["<!-- open"],
        "an unclosed comment"
    );
    assert_eq!(
        only(Language::Markup, "<a href=x", Attribute),
        ["href", "x"]
    );
    assert_eq!(only(Language::Markup, "a < b", Tag), [""; 0]);
}

#[test]
fn css_selectors_properties_values_calls_and_at_rules() {
    let css = "/* theme */\n@media (min-width: 600px) {\n  .card > a:hover, #main {\n    \
               color: #fff !important;\n    width: calc(100% - 2px);\n    --gap: 1.5em;\n    content: \"x\";\n  }\n}\n}";
    assert_eq!(only(Language::Css, css, Comment), ["/* theme */"]);
    assert_eq!(only(Language::Css, css, Keyword), ["@media", "!important"]);
    assert_eq!(
        only(Language::Css, css, Tag),
        ["min-width", ".card", "a:hover", "#main"]
    );
    assert_eq!(
        only(Language::Css, css, Attribute),
        ["color", "width", "--gap", "content"]
    );
    assert_eq!(only(Language::Css, css, Function), ["calc"]);
    assert_eq!(
        only(Language::Css, css, Number),
        ["600px", "#fff", "100%", "-", "2px", "1.5em"]
    );
    assert_eq!(only(Language::Css, css, String), ["\"x\""]);
    assert_eq!(only(Language::Css, "a { b: c }", Number), ["c"]);
}

#[test]
fn text_beyond_ascii_stays_whole_and_on_boundaries() {
    let code = "const naïve = \"café ☕\"; // ünïcode\nfunction größe() {}";
    let found = runs(Language::Script, code);
    assert!(found.contains(&("\"café ☕\"", String)));
    assert!(found.contains(&("// ünïcode", Comment)));
    assert!(found.contains(&("größe", Function)));
}
