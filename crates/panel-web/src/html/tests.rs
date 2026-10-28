use super::*;

#[test]
fn inline_scripts_are_the_text_the_browser_runs() {
    let html = "<!doctype html><HTML><head>\
        <SCRIPT>one()</SCRIPT >\
        <script type=\"module\">import x from \"x\";</script>\
        <script type='importmap'>{\"imports\":{}}</script>\
        <script type=text/javascript>two()</script/>\
        <script type=\" Text/JavaScript \">three()</script\t>\
        <script type=\"\">four()</script\n>\
        <script language=\"javascript\">five()</script>\
        <script language=\"\">six()</script>\
        <script type=speculationrules>{}</script>\
        </head></html>";
    assert_eq!(
        inline_scripts(html),
        [
            "one()",
            "import x from \"x\";",
            "{\"imports\":{}}",
            "two()",
            "three()",
            "four()",
            "five()",
            "six()",
            "{}",
        ]
    );
}

#[test]
fn scripts_that_load_or_hold_data_are_not_inline_code() {
    let html = "<script src=\"app.js\">ignored()</script>\
        <script SRC>also()</script>\
        <script type=\"application/json\">{\"a\": 1}</script>\
        <script type=\"text/javascript; charset=utf-8\">data()</script>\
        <script language=\"vbscript\">old()</script>\
        <style>script { color: red }</style>\
        <p data-x=\"<script>no()</script>\">text</p>";
    assert!(
        inline_scripts(html).is_empty(),
        "{:?}",
        inline_scripts(html)
    );
}

#[test]
fn a_script_runs_to_its_own_end_tag() {
    let html = "<script>if (a < b && c > d) s = '</scripts>' + \"<\\/script>\";</script>";
    assert_eq!(
        inline_scripts(html),
        ["if (a < b && c > d) s = '</scripts>' + \"<\\/script>\";"]
    );
    assert_eq!(inline_scripts("<script>open()"), ["open()"]);
    assert_eq!(inline_scripts("<script"), [""]);
    assert_eq!(inline_scripts("<script type=\"module"), [""]);
}

#[test]
fn inline_scripts_are_normalised_as_the_parser_does() {
    assert_eq!(
        inline_scripts("<script>a\r\nb\rc\0</script>"),
        ["a\nb\nc\u{fffd}"]
    );
}

#[test]
fn comments_end_tags_and_stray_angles_are_skipped() {
    let html = "<!-- <script>commented()</script> --><p>1 < 2</p><?xml?>\
        <!doctype html></div><script>kept()</script>";
    assert_eq!(inline_scripts(html), ["kept()"]);
    assert!(inline_scripts("<!-- never closed <script>x()</script>").is_empty());
    assert!(inline_scripts("</p").is_empty());
    assert!(inline_scripts("a <").is_empty());
}

/// What [`blocked`] finds, as `(line, tag, attr, handler)`.
fn found(html: &str) -> Vec<(usize, String, String, bool)> {
    blocked(html)
        .into_iter()
        .map(|b| (b.line, b.tag, b.attr, b.handler))
        .collect()
}

#[test]
fn handlers_and_javascript_urls_are_blocked() {
    let html = "<button onclick=\"go()\">Go</button>\n\
        <a HREF=\"javascript:void(0)\">x</a>\n\
        <a href=\" java\tscript&colon;run()\">y</a>\n\
        <form action='&#106;avascript:x()'><input formaction=&#x6A;avascript:y></form>\n\
        <svg><a xlink:href=\"JAVASCRIPT:z()\"/></svg>\n\
        <img src=x OnError=alert(1)>\n\
        <div once only=\"1\" onto data-onclick=\"x\" title=\"javascript:not a url\"></div>\n\
        <a href=\"https://example.com\">ok</a><a href=\"&amp;javascript:\">no</a>";
    let want = [
        (1, "button", "onclick", true),
        (2, "a", "href", false),
        (3, "a", "href", false),
        (4, "form", "action", false),
        (4, "input", "formaction", false),
        (5, "a", "xlink:href", false),
        (6, "img", "onerror", true),
    ]
    .map(|(line, tag, attr, handler)| (line, tag.to_owned(), attr.to_owned(), handler));
    assert_eq!(found(html), want);
}

#[test]
fn attributes_parse_as_the_browser_reads_them() {
    // Repeated names: the first counts.
    let html = "<script src src=\"x\" =odd / type = module>run()</script>\
        <script type=\"module\" type=\"application/json\">twice()</script>";
    assert_eq!(inline_scripts(html), ["twice()"]);
    // A name may start with `=`, and `/` and spaces separate attributes.
    let pairs = |html: &str| -> Vec<(String, String)> { tags(html).remove(0).attrs };
    let owned = |pairs: &[(&str, &str)]| -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect()
    };
    assert_eq!(
        pairs("<a =odd/ b = 'c' d=e>"),
        owned(&[("=odd", ""), ("b", "c"), ("d", "e")])
    );
    assert_eq!(
        pairs("<a b=\"never closed"),
        owned(&[("b", "never closed")])
    );
    assert_eq!(pairs("<a b="), owned(&[("b", "")]));
    assert_eq!(pairs("<a é=\"ü\" f=ß>"), owned(&[("é", "ü"), ("f", "ß")]));
    assert_eq!(tags("<a>")[0].attr("b"), None);
}

#[test]
fn references_decode_where_a_url_hides_behind_them() {
    assert_eq!(decode("a&colon;b&Tab;c&NewLine;d&amp;e"), "a:b\tc\nd&e");
    assert_eq!(decode("&#58;&#x3A;&#X3a;"), ":::");
    let kept = "&lt; &#xZZ; &#; &nope; & &waytoolongname;";
    assert_eq!(decode(kept), kept);
    assert_eq!(decode("&#1114112;"), "&#1114112;");
}
