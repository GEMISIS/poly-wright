//! The panel format in two parts: a small core every panel builder carries
//! on every turn, and topics it reads when it needs them
//! ([`topic`], served as the `read_guide` tool).
//!
//! The whole guide ([`crate::guide::panel_guide`]) is about 75 KB, and a
//! builder carried all of it on each of its 35 turns, though a panel uses a
//! handful of elements. The core keeps what every panel needs: the format,
//! how pipes and types work, how a panel is laid out and checked, and an
//! index of the elements and topics. The rest, the elements' props and
//! ports, sources, sinks, commands, editors, web surfaces, is a topic.
//!
//! Both parts are cut from the whole guide by its headings, so neither can
//! drift from the catalog; a test holds that every heading is in the core
//! or in a topic.

/// A heading's block: its text from the heading line to the next heading.
struct Block {
    /// The `# ` heading it sits under.
    h1: String,
    /// Its own `## ` heading, when it is one.
    h2: Option<String>,
    /// The text, heading line included.
    text: String,
}

/// Where the format's example starts, which is a topic of its own.
const EXAMPLE_AT: &str = "\nAn example (the json-table recipe):";

/// The guide cut at its `# ` and `## ` headings.
fn blocks(guide: &str) -> Vec<Block> {
    let mut found: Vec<Block> = Vec::new();
    let mut h1 = String::new();
    for line in guide.lines() {
        let heading = line.strip_prefix("# ").map(|title| (title, None));
        let heading = heading.or_else(|| {
            let title = line.strip_prefix("## ")?;
            Some((h1.as_str(), Some(title)))
        });
        match heading {
            Some((title, h2)) => {
                let title = title.to_string();
                if h2.is_none() {
                    h1.clone_from(&title);
                }
                let h2 = h2.map(str::to_string);
                found.push(Block {
                    h1: title,
                    h2,
                    text: format!("{line}\n"),
                });
            }
            None => found.last_mut().into_iter().for_each(|last| {
                last.text.push_str(line);
                last.text.push('\n');
            }),
        }
    }
    found
}

/// A selector: a `# ` heading, and one `## ` heading under it when given.
type Pick = (&'static str, Option<&'static str>);

/// What the core holds, in order.
const CORE: &[Pick] = &[
    ("Panel format", None),
    ("Pipe fields", None),
    ("Pipes and types", None),
    ("Panels in PolyWright", None),
    ("Panels in PolyWright", Some("Where a panel is kept")),
    ("Panels in PolyWright", Some("Controls do real work")),
    ("Panels in PolyWright", Some("A panel's user flow")),
    ("Panels in PolyWright", Some("Layout")),
    ("Panels in PolyWright", Some("How a panel is checked")),
];

/// A topic: its name, what it holds in a line, and its parts in order.
type Topic = (&'static str, &'static str, &'static [Pick]);

/// The topics, apart from one per element.
const TOPICS: &[Topic] = &[
    (
        "example",
        "a complete small panel document (the json-table recipe)",
        &[],
    ),
    (
        "elements",
        "every element with its props and ports (large; prefer the one you need by name)",
        &[("Elements", Some("*"))],
    ),
    (
        "editors",
        "how raster, tile_grid, lanes, swatches, segmented and layer_list compose into a visual editor",
        &[("Editor documents", Some("*"))],
    ),
    (
        "sources",
        "file, files, state, timer, panel, items, agent_status",
        &[("Sources", Some("*"))],
    ),
    (
        "transforms",
        "js and wasm transforms, and the builtins (pick, template, selection, ...)",
        &[("Transforms", Some("*")), ("Builtin transforms", Some("*"))],
    ),
    (
        "commands",
        "processes buttons run: argv, params, categories, triggers",
        &[("Commands", Some("*"))],
    ),
    (
        "sinks",
        "file, state, agent, notify, open and the item sinks, dispatch",
        &[("Sinks", Some("*"))],
    ),
    (
        "open-targets",
        "what an open sink can open",
        &[("Open targets", Some("*"))],
    ),
    (
        "well-known-types",
        "the vnd.pipeui types and their shapes",
        &[("Well-known types", Some("*"))],
    ),
    (
        "items",
        "panels that edit the project's items: edits, items source, item sinks, selection, dispatch",
        &[(
            "Panels in PolyWright",
            Some("Panels that edit the project's items"),
        )],
    ),
    (
        "approvals",
        "how a command's category decides whether it asks",
        &[("Panels in PolyWright", Some("How commands are approved"))],
    ),
    (
        "opening",
        "taking the user to a file, panel, task or page",
        &[("Panels in PolyWright", Some("Opening things"))],
    ),
    (
        "live-views",
        "when a live_view fits, and what its client costs",
        &[
            ("Live views", Some("*")),
            ("Panels in PolyWright", Some("Live views")),
        ],
    ),
    (
        "webviews",
        "web pages as a last resort: ports, layout, security",
        &[
            ("Webviews", Some("*")),
            ("Panels in PolyWright", Some("Web surfaces")),
        ],
    ),
    (
        "recipes",
        "the recipes to start from, by project kind",
        &[("Recipes", Some("*"))],
    ),
];

/// The elements a part PolyWright's builders build whole covers, each with
/// what to call instead of wiring it by hand. Builders read an element's
/// topic just before they add it, and in the last live run every one that
/// read `badge` or `button` then wired them by hand.
const ELEMENT_PARTS: &[(&[&str], &str)] = &[
    (
        &["badge"],
        "An agent's live status badge is polywright__panel_block {\"block\": \"agent_status\", \
         \"agent\"}, and a command's state badge comes with the command block, both fed; a \
         badge wired by hand that the check calls static is replaced in its place with \
         {\"block\": \"agent_status\", \"replace\": \"<its id>\", \"agent\"}.",
    ),
    (
        &["button"],
        "A button that runs a command (the command block), makes or remakes an item (the \
         generate block, or polywright__panel_item_editor with the agent) or opens a file or \
         another panel (the open block) comes built and wired: polywright__panel_block.",
    ),
    (
        &["image", "audio", "video"],
        "The open item's picture, sound or clip is polywright__panel_block {\"block\": \
         \"media_preview\", \"kind\", \"open\"}.",
    ),
    (
        &["table", "select", "form"],
        "A list of one kind's items, the selection that keeps which is open and its form are \
         one call: polywright__panel_item_editor {\"kind\", \"section\", \"editors\": [\"form\"], \
         \"agent\"}.",
    ),
    (
        &["raster", "tile_grid", "lanes", "animation"],
        "An editor of an item's part, with its tools, colors, undo, Save and saved badge, bound \
         to the open item, is polywright__panel_item_editor with this editor in \"editors\".",
    ),
    (
        &["log"],
        "A command's output in a log comes with its button and state in the command block: \
         polywright__panel_block {\"block\": \"command\", \"command\", \"log\": true}.",
    ),
];

/// The note an element's topic starts with when a part covers it.
fn part_note(element: &str) -> Option<&'static str> {
    let found = ELEMENT_PARTS
        .iter()
        .find(|(names, _)| names.contains(&element));
    found.map(|(_, note)| *note)
}

/// The text of the parts `picks` name in `blocks`, in order.
fn gather(blocks: &[Block], picks: &[Pick]) -> String {
    let mut text = String::new();
    for (h1, h2) in picks {
        for block in blocks.iter().filter(|block| block.h1 == *h1) {
            let wanted = match h2 {
                Some("*") => true,
                Some(h2) => block.h2.as_deref() == Some(*h2),
                None => block.h2.is_none(),
            };
            if wanted {
                let head = block.text.split_once(EXAMPLE_AT).map(|(head, _)| head);
                text.push_str(head.unwrap_or(&block.text));
                text.push('\n');
            }
        }
    }
    text
}

/// The element entries, `## name` blocks under `# Elements`.
fn elements(blocks: &[Block]) -> impl Iterator<Item = (&str, &Block)> {
    blocks
        .iter()
        .filter(|block| block.h1 == "Elements")
        .filter_map(|block| Some((block.h2.as_deref()?, block)))
}

/// A line for each element: its name and what it is.
fn element_index(blocks: &[Block]) -> String {
    let mut text = String::from(
        "# Elements\nRead one's props and ports with read_guide (its name as the topic).\n",
    );
    for (name, block) in elements(blocks) {
        let what = block.text.lines().nth(1).unwrap_or_default();
        text.push_str(&format!("- {name}: {what}\n"));
    }
    text
}

/// The topic index.
fn topic_index(blocks: &[Block]) -> String {
    let mut text = String::from(
        "# More of this guide, on demand\nCall polywright__read_guide with a topic when you need \
         it; an answer stays in your prompt under `guides_read`, so never read one twice. \
         Topics:\n",
    );
    for (name, what, _) in TOPICS {
        text.push_str(&format!("- {name}: {what}\n"));
    }
    let names: Vec<&str> = elements(blocks).map(|(name, _)| name).collect();
    text.push_str(&format!(
        "- an element's own name ({}): its props, ports and an example\n",
        names.join(", ")
    ));
    text
}

/// The core of the panel guide cut from `full`.
pub(crate) fn core_of(full: &str) -> String {
    let blocks = blocks(full);
    let core = gather(&blocks, CORE);
    format!(
        "{core}\n{}\n{}",
        element_index(&blocks),
        topic_index(&blocks)
    )
}

/// The topic `name` cut from `full`, or why there is none.
pub(crate) fn topic_of(full: &str, name: &str) -> Result<String, String> {
    let blocks = blocks(full);
    let wanted = name.trim().to_lowercase().replace('_', "-");
    if wanted == "example" {
        let format = blocks
            .iter()
            .find(|block| block.h1 == "Panel format" && block.h2.is_none());
        let tail = format.and_then(|block| block.text.split_once(EXAMPLE_AT));
        let example = tail.map(|(_, tail)| format!("An example (the json-table recipe):{tail}"));
        return Ok(example.unwrap_or_default());
    }
    if let Some((_, _, picks)) = TOPICS.iter().find(|(topic, _, _)| *topic == wanted) {
        return Ok(gather(&blocks, picks));
    }
    if let Some((element, block)) =
        elements(&blocks).find(|(element, _)| element.replace('_', "-") == wanted)
    {
        return Ok(match part_note(element) {
            Some(note) => format!("Built for you: {note}\n\n{}", block.text),
            None => block.text.clone(),
        });
    }
    let mut names: Vec<&str> = TOPICS.iter().map(|(topic, _, _)| *topic).collect();
    names.extend(elements(&blocks).map(|(element, _)| element));
    Err(format!(
        "There is no guide topic {name:?}. The topics are: {}.",
        names.join(", ")
    ))
}
