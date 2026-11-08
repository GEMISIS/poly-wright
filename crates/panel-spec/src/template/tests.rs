//! The three tags render as Mustache does, strict about names; everything
//! else is a parse error that says what it is.

use serde_json::json;

use super::*;

/// A character: the context an agent button on one has.
fn lyra() -> Value {
    json!({
        "item": {
            "key": "character/lyra",
            "kind": "character",
            "id": "lyra",
            "name": "Lyra",
            "description": "A young mage in violet.",
            "element": "fire",
            "hit_points": 30,
            "approved": null,
            "tags": [],
            "notes": "",
            "retired": false,
            "cast": [{"name": "Moss Slime"}, {"name": "Ember Bat"}],
            "home": {"name": "Shrine", "region": {"name": "Verdant"}}
        },
        "items": [{"name": "Lyra"}, {"name": "Moss Slime"}],
        "selection": {"character": null, "region": {"shape": "rect", "x": 1}},
        "slot": {"details": {"name": "Lyra"}, "list": [], "none": null}
    })
}

#[test]
fn variables_render_text_numbers_and_booleans_and_nothing_for_unavailable() {
    let text = "{{item.name}} has {{item.hit_points}} hp, retired: {{item.retired}}, \
                approved: {{item.approved}}, notes: {{item.notes}}.";
    assert_eq!(
        render(text, &lyra()).unwrap(),
        "Lyra has 30 hp, retired: , approved: , notes: ."
    );
    let yes = json!({"ok": true, "n": 2.5});
    assert_eq!(render("{{ ok }}/{{n}}", &yes).unwrap(), "true/2.5");
    assert_eq!(
        render("plain text, no tags", &yes).unwrap(),
        "plain text, no tags"
    );
    assert_eq!(render("", &yes).unwrap(), "");
}

#[test]
fn sections_and_inverted_sections_make_and_or_and_fallbacks() {
    let text = "Draw {{item.name}}.{{#item.description}} They are: {{item.description}}\
                {{/item.description}}{{^item.description}} Work from the sprite.\
                {{/item.description}}";
    assert_eq!(
        render(text, &lyra()).unwrap(),
        "Draw Lyra. They are: A young mage in violet."
    );
    let mut quiet = lyra();
    quiet["item"]["description"] = Value::String(String::new());
    assert_eq!(
        render(text, &quiet).unwrap(),
        "Draw Lyra. Work from the sprite."
    );
    quiet["item"]["description"] = Value::Null;
    assert_eq!(
        render(text, &quiet).unwrap(),
        "Draw Lyra. Work from the sprite."
    );
    // AND: nested sections. The inner only renders when both are available.
    let both = "{{#item.name}}{{#item.element}}{{item.name}} of {{item.element}}{{/item.element}}{{/item.name}}";
    assert_eq!(render(both, &lyra()).unwrap(), "Lyra of fire");
    quiet["item"]["element"] = Value::Null;
    assert_eq!(render(both, &quiet).unwrap(), "");
    // Unavailable: false, empty list, empty string, null; an inverted
    // section renders for each.
    let text = "{{^item.retired}}a{{/item.retired}}{{^item.tags}}b{{/item.tags}}\
                {{^item.notes}}c{{/item.notes}}{{^item.approved}}d{{/item.approved}}\
                {{^item.hit_points}}never{{/item.hit_points}}{{^slot.none}}e{{/slot.none}}";
    assert_eq!(render(text, &lyra()).unwrap(), "abcde");
    // A section over a number or a true renders once, with the same frames.
    assert_eq!(
        render(
            "{{#item.hit_points}}{{item.name}}{{/item.hit_points}}",
            &lyra()
        )
        .unwrap(),
        "Lyra"
    );
}

#[test]
fn a_section_over_a_list_iterates_and_over_an_object_pushes_it() {
    let text = "Cast:{{#item.cast}} {{name}}{{/item.cast}}.";
    assert_eq!(
        render(text, &lyra()).unwrap(),
        "Cast: Moss Slime Ember Bat."
    );
    // Inside the element, outer names still resolve; the element's win.
    let text = "{{#items}}{{name}} ({{item.element}}) {{/items}}";
    assert_eq!(
        render(text, &lyra()).unwrap(),
        "Lyra (fire) Moss Slime (fire) "
    );
    let text = "{{#item.home}}{{name}} in {{region.name}}, home of {{item.name}}{{/item.home}}";
    assert_eq!(
        render(text, &lyra()).unwrap(),
        "Shrine in Verdant, home of Lyra"
    );
    // A region selection is an object: a section over it says it is there.
    assert_eq!(
        render(
            "{{#selection.region}}inside the {{shape}}{{/selection.region}}",
            &lyra()
        )
        .unwrap(),
        "inside the rect"
    );
    // An empty list or a null slot is unavailable: skipped, fallback shown.
    assert_eq!(
        render(
            "{{#slot.list}}x{{/slot.list}}{{^slot.list}}empty{{/slot.list}}",
            &lyra()
        )
        .unwrap(),
        "empty"
    );
}

#[test]
fn undefined_names_are_errors_and_null_ones_are_not() {
    let undefined = |text: &str| match render(text, &lyra()) {
        Err(TemplateError::Undefined { name }) => name,
        other => panic!("{text}: {other:?}"),
    };
    assert_eq!(undefined("{{item.nope}}"), "item.nope");
    assert_eq!(undefined("{{nope}}"), "nope");
    assert_eq!(undefined("{{#item.nope}}x{{/item.nope}}"), "item.nope");
    assert_eq!(
        undefined("{{^selection.ghost}}x{{/selection.ghost}}"),
        "selection.ghost"
    );
    // Through a null: the selection is defined, its field is not reachable,
    // so the name is undefined on this context. The panel builds the
    // context so a declared selection's fields are always there; a bare
    // null is what a test context has.
    assert_eq!(
        undefined("{{selection.character.name}}"),
        "selection.character.name"
    );
    // Inside a list element the element's keys are defined, and so are the
    // outer frames'; a name in neither is undefined as written.
    assert_eq!(undefined("{{#item.cast}}{{hp}}{{/item.cast}}"), "hp");
    // Defined and null, empty or false: fine.
    assert_eq!(
        render("{{item.approved}}{{selection.character}}", &lyra()).unwrap(),
        ""
    );
    let message = TemplateError::Undefined {
        name: "item.nope".into(),
    }
    .to_string();
    assert_eq!(message, "{{item.nope}} names nothing this panel has");
}

#[test]
fn a_list_or_object_in_variable_position_is_an_error() {
    for text in ["{{item.cast}}", "{{item.home}}", "{{selection.region}}"] {
        let Err(error @ TemplateError::NotText { .. }) = render(text, &lyra()) else {
            panic!("{text}");
        };
        let said = error.to_string();
        assert!(said.contains("iterate it with"), "{said}");
    }
    // An empty list in variable position is unavailable: nothing, no error.
    assert_eq!(render("{{item.tags}}", &lyra()).unwrap(), "");
}

#[test]
fn every_other_tag_is_a_parse_error_that_says_what_it_is() {
    let parse_error = |text: &str| match parse(text) {
        Err(TemplateError::Parse { at, message }) => (at, message),
        other => panic!("{text}: {other:?}"),
    };
    let cases = [
        ("{{{item.name}}}", "unescaped"),
        ("{{&item.name}}", "unescaped"),
        ("{{! a comment }}", "comments"),
        ("{{> partial}}", "partials"),
        ("{{=<% %>=}}", "delimiters"),
        ("{{#a}}x{{else}}y{{/a}}", "no {{else}}"),
        ("{{item.name | upper}}", "isn't a name"),
        ("{{item.name == 1}}", "isn't a name"),
        ("{{item..name}}", "isn't a name"),
        ("{{.name}}", "isn't a name"),
        ("{{}}", "needs a name"),
        ("{{#}}x{{/}}", "needs a name"),
        ("{{item.name", "never closes"),
        ("{{#item.name}}open", "never closed"),
        ("{{/item.name}}", "isn't open"),
        (
            "{{#a}}{{/b}}",
            "closes a section that isn't open: {{#a}} is",
        ),
    ];
    for (text, expected) in cases {
        let (_, message) = parse_error(text);
        assert!(message.contains(expected), "{text}: {message}");
    }
    // The offset is in characters, so a multi-byte prefix counts as its
    // characters.
    let (at, _) = parse_error("héllo {{{a}}}");
    assert_eq!(at, 6);
    let (at, _) = parse_error("héllo {{#a}}");
    assert_eq!(at, 12, "an unclosed section is reported at the end");
    let said = TemplateError::Parse {
        at: 6,
        message: "x".into(),
    }
    .to_string();
    assert_eq!(said, "x (at character 6)");
}

#[test]
fn standalone_section_tags_take_their_line_with_them() {
    let text = "Draw {{item.name}}.\n{{#item.description}}\nLook: {{item.description}}\n{{/item.description}}\n{{^item.description}}\nNo look given.\n{{/item.description}}\nKeep the style.";
    assert_eq!(
        render(text, &lyra()).unwrap(),
        "Draw Lyra.\nLook: A young mage in violet.\nKeep the style."
    );
    let mut quiet = lyra();
    quiet["item"]["description"] = Value::Null;
    assert_eq!(
        render(text, &quiet).unwrap(),
        "Draw Lyra.\nNo look given.\nKeep the style."
    );
    // Indented standalone tags drop too; a tag with text beside it stays
    // inline; a variable alone on a line keeps its line.
    let text = "  {{#item.name}}  \n{{item.name}}\n  {{/item.name}}";
    assert_eq!(render(text, &lyra()).unwrap(), "Lyra\n");
    let text = "a {{#item.name}}\nb\n{{/item.name}} c";
    assert_eq!(render(text, &lyra()).unwrap(), "a \nb\n c");
    let text = "{{item.name}}\n{{item.element}}";
    assert_eq!(render(text, &lyra()).unwrap(), "Lyra\nfire");
    // A standalone tag at the very end, with no newline after it.
    let text = "x\n{{#item.name}}\ny\n{{/item.name}}";
    assert_eq!(render(text, &lyra()).unwrap(), "x\ny\n");
    // Windows line ends: the \r is whitespace, so the line still drops.
    let text = "x\r\n{{#item.name}}\r\ny\r\n{{/item.name}}\r\n";
    assert_eq!(render(text, &lyra()).unwrap(), "x\r\ny\r\n");
}

#[test]
fn names_are_listed_once_as_written_and_with_their_frames() {
    let template = parse(
        "{{item.name}} {{#item.cast}}{{name}} {{item.name}}{{/item.cast}}{{^slot.x}}{{item.name}}{{/slot.x}}",
    )
    .unwrap();
    assert_eq!(
        template.names(),
        ["item.name", "item.cast", "name", "slot.x"]
    );
    let scoped = template.scoped_names();
    assert_eq!(
        scoped,
        [
            (vec![], "item.name".to_owned()),
            (vec![], "item.cast".to_owned()),
            (vec!["item.cast".to_owned()], "name".to_owned()),
            (vec!["item.cast".to_owned()], "item.name".to_owned()),
            (vec![], "slot.x".to_owned()),
            (vec!["slot.x".to_owned()], "item.name".to_owned()),
        ]
    );
    assert_eq!(parse("plain").unwrap().names(), Vec::<String>::new());
    // Whitespace inside a tag is trimmed; dashes and underscores are name
    // characters.
    let template = parse("{{ item.hit_points }} {{# slot.my-list }}{{/ slot.my-list }}").unwrap();
    assert_eq!(template.names(), ["item.hit_points", "slot.my-list"]);
    // A parsed template renders the same as the one-step render.
    assert_eq!(
        parse("{{item.name}}").unwrap().render(&lyra()).unwrap(),
        render("{{item.name}}", &lyra()).unwrap()
    );
}

#[test]
fn completions_offer_the_keys_at_a_dotted_prefix() {
    let context = lyra();
    let names = |partial: &str| -> Vec<String> {
        completions(&context, partial)
            .into_iter()
            .map(|found| found.path)
            .collect()
    };
    assert_eq!(names(""), ["item", "items", "selection", "slot"]);
    assert_eq!(names("s"), ["selection", "slot"]);
    assert_eq!(
        names("#S"),
        ["selection", "slot"],
        "a sigil and case are ignored"
    );
    assert_eq!(names("item.h"), ["item.hit_points", "item.home"]);
    assert_eq!(names("item.home.region."), ["item.home.region.name"]);
    // A list offers its first element's keys; an empty one, a null and a
    // leaf offer nothing.
    assert_eq!(names("items."), ["items.name"]);
    assert_eq!(names("item.cast."), ["item.cast.name"]);
    assert_eq!(names("item.tags."), Vec::<String>::new());
    assert_eq!(names("selection.character."), Vec::<String>::new());
    assert_eq!(names("item.name."), Vec::<String>::new());
    assert_eq!(names("nope."), Vec::<String>::new());
    let found = completions(&context, "item.");
    let by = |name: &str| found.iter().find(|one| one.name == name).unwrap().clone();
    assert!(by("home").nested);
    assert!(by("cast").nested, "a list of objects goes on");
    assert!(!by("tags").nested, "an empty list doesn't");
    assert!(!by("name").nested);
    assert_eq!(by("name").holds, "Lyra");
    assert_eq!(by("hit_points").holds, "30");
    assert_eq!(by("approved").holds, "empty");
    assert_eq!(by("notes").holds, "empty");
    assert_eq!(by("tags").holds, "empty");
    assert_eq!(by("retired").holds, "false");
    assert_eq!(by("cast").holds, "list of 2");
    assert_eq!(by("home").holds, "2 fields");
    let long = json!({"long": "x".repeat(60)});
    assert_eq!(completions(&long, "")[0].holds.chars().count(), 41);
}

#[test]
fn errors_inside_sections_and_a_one_step_parse_error_come_out() {
    // The one-step render reports a parse error too.
    assert!(matches!(
        render("{{", &lyra()),
        Err(TemplateError::Parse { .. })
    ));
    // An undefined name inside an inverted section, a section over an
    // object, a section over a list and a section over a scalar.
    for text in [
        "{{^item.approved}}{{nope}}{{/item.approved}}",
        "{{#item.home}}{{nope}}{{/item.home}}",
        "{{#item.cast}}{{nope}}{{/item.cast}}",
        "{{#item.name}}{{nope}}{{/item.name}}",
    ] {
        assert_eq!(
            render(text, &lyra()),
            Err(TemplateError::Undefined {
                name: "nope".to_owned()
            }),
            "{text}"
        );
    }
    // Completion through a list's element and past a leaf.
    assert!(completions(&lyra(), "items.name.").is_empty());
    assert_eq!(
        completions(&lyra(), "item.cast.name")
            .into_iter()
            .map(|found| found.path)
            .collect::<Vec<_>>(),
        ["item.cast.name"]
    );
}
