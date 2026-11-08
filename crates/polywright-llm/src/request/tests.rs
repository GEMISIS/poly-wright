//! The exact request bodies, as golden JSON.

use std::sync::Arc;

use leviath_core::mime::{Blob, Delivery, MimeRegistry};
use leviath_core::region::{EntryContent, RegionKind, Volatility};
use polywright_backend::{CancelToken, keyed_region, pinned_region, put};

use super::*;

fn request() -> TurnRequest {
    TurnRequest {
        instructions: "You are the Project Agent.".to_string(),
        context: vec![
            pinned_region(
                "files",
                Volatility::Rewritten,
                100,
                "src/\nREADME.md".to_string(),
            ),
            pinned_region(
                "project",
                Volatility::Stable,
                100,
                "name = \"todo\"".to_string(),
            ),
        ],
        history: vec![
            TurnItem::user("Read the readme"),
            TurnItem::Opaque {
                item: json!({
                    "id": "rs_1",
                    "type": "reasoning",
                    "encrypted_content": "sealed",
                    "summary": [{ "type": "summary_text", "text": "Reading it" }],
                }),
            },
            TurnItem::Agent {
                text: "Reading it now.".to_string(),
            },
            TurnItem::ToolCall {
                id: "call_1".to_string(),
                name: "read_file".to_string(),
                arguments: json!({ "path": "README.md" }),
            },
            TurnItem::ToolResult {
                id: "call_1".to_string(),
                output: "1: # Todo".to_string(),
                is_error: false,
            },
            TurnItem::ToolCall {
                id: "call_2".to_string(),
                name: "read_file".to_string(),
                arguments: json!({ "path": "../secret" }),
            },
            TurnItem::ToolResult {
                id: "call_2".to_string(),
                output: "paths may not leave the project".to_string(),
                is_error: true,
            },
        ],
        tools: vec![ToolSpec {
            name: "read_file".to_string(),
            description: "Read a file in the project.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": { "path": { "type": "string" } },
                "required": ["path"],
            }),
        }],
        model: "muse-spark-1.3".to_string(),
        models: Vec::new(),
        input_types: Vec::new(),
        blobs: BlobSource::default(),
        effort: Some(" low ".to_string()),
        max_output_tokens: Some(8192),
        cancel: CancelToken::new(),
    }
}

#[test]
fn a_full_turn_becomes_this_exact_body() {
    assert_eq!(
        body(&request()),
        json!({
            "model": "muse-spark-1.3",
            "store": false,
            "stream": true,
            "instructions": "You are the Project Agent.",
            "include": ["reasoning.encrypted_content"],
            "reasoning": { "effort": "low", "summary": "auto" },
            "max_output_tokens": 8192,
            "tool_choice": "auto",
            "parallel_tool_calls": true,
            "tools": [{
                "type": "function",
                "name": "read_file",
                "description": "Read a file in the project.",
                "parameters": {
                    "type": "object",
                    "properties": { "path": { "type": "string" } },
                    "required": ["path"],
                },
                "strict": false,
            }],
            "input": [
                {
                    "type": "message",
                    "role": "developer",
                    "content": [{ "type": "input_text", "text": "## project\nname = \"todo\"" }],
                },
                {
                    "type": "message",
                    "role": "developer",
                    "content": [{ "type": "input_text", "text": "## files\nsrc/\nREADME.md" }],
                },
                {
                    "type": "message",
                    "role": "user",
                    "content": [{ "type": "input_text", "text": "Read the readme" }],
                },
                {
                    "id": "rs_1",
                    "type": "reasoning",
                    "encrypted_content": "sealed",
                    "summary": [{ "type": "summary_text", "text": "Reading it" }],
                },
                {
                    "type": "message",
                    "role": "assistant",
                    "content": [{ "type": "output_text", "text": "Reading it now." }],
                },
                {
                    "type": "function_call",
                    "call_id": "call_1",
                    "name": "read_file",
                    "arguments": "{\"path\":\"README.md\"}",
                },
                {
                    "type": "function_call_output",
                    "call_id": "call_1",
                    "output": "1: # Todo",
                },
                {
                    "type": "function_call",
                    "call_id": "call_2",
                    "name": "read_file",
                    "arguments": "{\"path\":\"../secret\"}",
                },
                {
                    "type": "function_call_output",
                    "call_id": "call_2",
                    "output": "[error] paths may not leave the project",
                },
            ],
        })
    );
}

#[test]
fn a_sealed_reasoning_blob_replays_as_a_reasoning_item() {
    let mut turn = request();
    turn.history = vec![TurnItem::Reasoning {
        blob: "sealed".to_string(),
    }];
    assert_eq!(
        body(&turn)["input"].as_array().unwrap().last(),
        Some(&json!({ "type": "reasoning", "encrypted_content": "sealed" }))
    );
}

#[test]
fn a_bare_turn_sends_no_tools_no_cap_and_no_effort() {
    let request = TurnRequest {
        instructions: String::new(),
        context: Vec::new(),
        history: vec![TurnItem::user("hi")],
        tools: Vec::new(),
        model: "muse-spark-1.3".to_string(),
        models: Vec::new(),
        input_types: Vec::new(),
        blobs: BlobSource::default(),
        effort: None,
        max_output_tokens: None,
        cancel: CancelToken::new(),
    };
    assert_eq!(
        body(&request),
        json!({
            "model": "muse-spark-1.3",
            "store": false,
            "stream": true,
            "instructions": "",
            "include": ["reasoning.encrypted_content"],
            "reasoning": { "summary": "auto" },
            "input": [{
                "type": "message",
                "role": "user",
                "content": [{ "type": "input_text", "text": "hi" }],
            }],
        })
    );
}

#[test]
fn an_effort_meta_refuses_is_never_sent() {
    for effort in ["none", " none ", "", "   "] {
        assert_eq!(
            reasoning(Some(effort)),
            json!({ "summary": "auto" }),
            "{effort:?}"
        );
    }
    assert_eq!(
        reasoning(Some("xhigh")),
        json!({ "effort": "xhigh", "summary": "auto" })
    );
}

#[test]
fn the_output_cap_is_raised_to_metas_minimum() {
    let mut request = request();
    request.max_output_tokens = Some(1);
    assert_eq!(body(&request)["max_output_tokens"], json!(16));
}

/// A stored part of `bytes`, typed `mime`, named `name`.
fn stored(mime: &str, bytes: &[u8], name: &str) -> Part {
    let blob = Blob::new(mime.parse().unwrap(), bytes.to_vec()).named(name);
    Part::stored(blob.describe(&MimeRegistry::builtin())).named(name)
}

/// A source that has the bytes of `parts`, by hash.
fn source(parts: &[(&Part, &[u8])]) -> BlobSource {
    let known: Vec<(String, Arc<[u8]>)> = parts
        .iter()
        .map(|(part, bytes)| (part.blob().unwrap().sha256.clone(), Arc::from(*bytes)))
        .collect();
    BlobSource::new(move |blob| {
        known
            .iter()
            .find(|(sha, _)| *sha == blob.sha256)
            .map(|(_, bytes)| Arc::clone(bytes))
    })
}

/// A bare request whose last user message carries `parts`.
fn asking_with(parts: Vec<Part>, input: &[&str], blobs: BlobSource) -> TurnRequest {
    TurnRequest {
        instructions: String::new(),
        context: Vec::new(),
        history: vec![TurnItem::User {
            text: "What is this?".to_string(),
            parts,
        }],
        tools: Vec::new(),
        model: "muse-spark-1.3".to_string(),
        models: Vec::new(),
        input_types: input.iter().map(|t| t.to_string()).collect(),
        blobs,
        effort: None,
        max_output_tokens: None,
        cancel: CancelToken::new(),
    }
}

fn last_content(body: &Value) -> Value {
    body["input"].as_array().unwrap().last().unwrap()["content"].clone()
}

#[test]
fn an_attached_picture_goes_as_an_input_image_when_the_model_takes_pictures() {
    let cat = stored("image/png", b"png", "cat.png");
    let blobs = source(&[(&cat, b"png")]);
    let request = asking_with(vec![cat.clone()], &["text/*", "image/*"], blobs);
    assert_eq!(
        last_content(&body(&request)),
        json!([
            { "type": "input_text", "text": "What is this?" },
            { "type": "input_text", "text": cat.stand_in() },
            { "type": "input_image", "image_url": "data:image/png;base64,cG5n" },
        ])
    );
}

#[test]
fn a_model_that_takes_text_alone_is_told_the_picture_is_there_and_no_more() {
    let cat = stored("image/png", b"png", "cat.png");
    let blobs = source(&[(&cat, b"png")]);
    let request = asking_with(vec![cat.clone()], &[], blobs);
    assert_eq!(
        last_content(&body(&request)),
        json!([
            { "type": "input_text", "text": "What is this?" },
            { "type": "input_text", "text": cat.stand_in() },
        ])
    );
    assert!(cat.stand_in().contains("cat.png"), "{}", cat.stand_in());
}

#[test]
fn bytes_that_cant_be_found_leave_the_stand_in() {
    let cat = stored("image/png", b"png", "cat.png");
    let request = asking_with(vec![cat.clone()], &["image/*"], BlobSource::default());
    assert_eq!(last_content(&body(&request)).as_array().unwrap().len(), 2);
}

#[test]
fn clips_documents_and_other_files_take_their_own_shapes() {
    let clip = stored("video/mp4", b"mp4", "take.mp4");
    let pdf = stored("application/pdf", b"%PDF", "brief.pdf");
    let mut mesh = stored("model/gltf-binary", b"glb", "ship.glb");
    mesh.name = None;
    let blobs = source(&[(&clip, b"mp4"), (&pdf, b"%PDF"), (&mesh, b"glb")]);
    let parts = vec![clip.clone(), pdf.clone(), mesh.clone()];
    let request = asking_with(parts, &["video/*", "application/pdf", "model/*"], blobs);
    let content = last_content(&body(&request));
    assert_eq!(
        content[2],
        json!({ "type": "input_video", "video_url": "data:video/mp4;base64,bXA0" })
    );
    assert_eq!(
        content[4],
        json!({
            "type": "input_file",
            "filename": "brief.pdf",
            "file_data": "data:application/pdf;base64,JVBERg==",
        })
    );
    let short = mesh.blob().unwrap().short_sha().to_string();
    assert_eq!(
        content[6]["filename"], short,
        "unnamed, it goes by its hash"
    );
}

#[test]
fn audio_is_held_back_with_the_reason_because_meta_drops_it_inline() {
    let voice = stored("audio/wav", b"RIFF", "line.wav");
    let blobs = source(&[(&voice, b"RIFF")]);
    let request = asking_with(vec![voice], &["audio/*"], blobs);
    let content = last_content(&body(&request));
    let why = content[2]["text"].as_str().unwrap();
    assert!(
        why.contains("not sent") && why.contains(WHY_INLINE),
        "{why}"
    );
}

#[test]
fn a_text_file_is_sent_as_its_text_and_an_inline_part_as_itself() {
    let notes = stored("text/markdown", b"# Notes", "notes.md");
    let blobs = source(&[(&notes, b"# Notes")]);
    let inline = Part::text("a caption");
    let request = asking_with(vec![inline, notes.clone()], &[], blobs.clone());
    let content = last_content(&body(&request));
    assert_eq!(
        content[1],
        json!({ "type": "input_text", "text": "a caption" })
    );
    assert_eq!(
        content[3],
        json!({ "type": "input_text", "text": "# Notes" })
    );
    // Muse takes text/*, and still gets the text: Leviath never sends a
    // text type natively, and Meta refuses a Markdown input_file.
    let request = asking_with(vec![notes], &["text/*", "image/*"], blobs);
    let content = last_content(&body(&request));
    assert_eq!(
        content[2],
        json!({ "type": "input_text", "text": "# Notes" })
    );
    assert_eq!(content.as_array().unwrap().len(), 3);
}

#[test]
fn a_part_to_send_as_its_stand_in_never_has_its_bytes_read() {
    let mut cat = stored("image/png", b"png", "cat.png");
    cat.deliver = Some(Delivery::StandIn);
    let blobs = BlobSource::new(|_| panic!("its bytes were read"));
    let request = asking_with(vec![cat], &["image/*"], blobs);
    assert_eq!(last_content(&body(&request)).as_array().unwrap().len(), 2);
}

#[test]
fn media_over_the_cap_drops_the_oldest_first() {
    let big = vec![0u8; MAX_MEDIA_BYTES as usize];
    let old = stored("image/png", &big, "old.png");
    let new = stored("image/png", b"png", "new.png");
    let blobs = source(&[(&old, &big), (&new, b"png")]);
    let request = asking_with(vec![old, new], &["image/*"], blobs);
    let content = last_content(&body(&request));
    let kinds: Vec<&str> = content
        .as_array()
        .unwrap()
        .iter()
        .map(|part| part["type"].as_str().unwrap())
        .collect();
    assert_eq!(
        kinds,
        ["input_text", "input_text", "input_text", "input_image"]
    );
}

#[test]
fn the_contexts_stored_parts_follow_it_in_one_message_each_after_its_pointer() {
    let sheet = stored("image/png", b"png", "mira.png");
    let mut focus = Region::new(
        "focus".to_string(),
        RegionKind::HashMap { max_entries: None },
        usize::MAX,
    );
    let content = EntryContent::from_parts(vec![Part::text("character/mira"), sheet.clone()]);
    focus.add_keyed_entry("character/mira", content, 1).unwrap();
    let mut hidden = sheet.clone();
    hidden.deliver = Some(Delivery::StandIn);
    let mut more = Region::new("more".to_string(), RegionKind::Pinned, usize::MAX);
    more.add_entry(vec![hidden], 1).unwrap();
    let mut request = asking_with(Vec::new(), &["image/*"], source(&[(&sheet, b"png")]));
    request.context = vec![
        pinned_region("project", Volatility::Stable, 100, "demo".to_string()),
        focus,
        more,
    ];
    let body = body(&request);
    let input = body["input"].as_array().unwrap();
    assert_eq!(input[0]["content"][0]["text"], "## project\ndemo");
    let lifted = &input[3];
    assert_eq!(lifted["role"], "user");
    let pointer = format!("[focus / character/mira] {}", sheet.stand_in());
    assert_eq!(
        lifted["content"],
        json!([
            { "type": "input_text", "text": pointer },
            { "type": "input_image", "image_url": "data:image/png;base64,cG5n" },
            { "type": "input_text", "text": format!("[more] {}", sheet.stand_in()) },
        ])
    );
    assert_eq!(input[4]["content"][0]["text"], "What is this?");
}

#[test]
fn keyed_regions_are_sent_described_by_key_after_the_stable_ones_and_empty_ones_not_at_all() {
    let reads_hold = "What was read.";
    let mut reads = keyed_region(
        "file_reads",
        reads_hold,
        Volatility::Rewritten,
        1_000,
        Some(4),
    );
    put(&mut reads, "a.rs", "1: fn a()".into());
    put(&mut reads, "b.rs", "1: fn b()".into());
    let mut decisions = keyed_region("decisions", "Accepted.", Volatility::Grows, 1_000, None);
    put(&mut decisions, "dec_1", "Accent: blue".into());
    let empty = keyed_region("tasks", "Tasks.", Volatility::Rewritten, 1_000, None);
    let mut request = asking_with(Vec::new(), &[], BlobSource::default());
    request.context = vec![
        reads,
        empty,
        decisions,
        pinned_region("project", Volatility::Stable, 100, "demo".to_string()),
    ];
    let body = body(&request);
    let texts: Vec<&str> = body["input"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["role"] == "developer")
        .map(|item| item["content"][0]["text"].as_str().unwrap())
        .collect();
    assert_eq!(
        texts,
        [
            "## project\ndemo",
            "[decisions]:\nAccepted.\n\n### [dec_1]\nAccent: blue",
            "[file_reads]:\nWhat was read.\n\n### [a.rs]\n1: fn a()\n\n### [b.rs]\n1: fn b()",
        ]
    );
    assert_eq!(body["instructions"], request.instructions);
}

#[test]
fn a_region_assembly_hands_back_is_sent_as_its_text() {
    let mut window = Region::new(
        "notes".to_string(),
        RegionKind::SlidingWindow {
            max_items: 4,
            eviction_strategy: Default::default(),
        },
        usize::MAX,
    );
    window.add_entry("kept", 1).unwrap();
    let mut request = asking_with(Vec::new(), &[], BlobSource::default());
    request.context = vec![window];
    assert_eq!(
        body(&request)["input"][0]["content"][0]["text"],
        "## notes\nkept"
    );
}

#[test]
fn a_part_with_nothing_decided_or_nothing_stored_adds_nothing() {
    let cat = stored("image/png", b"png", "cat.png");
    assert_eq!(native(&cat, None), None);
    assert_eq!(native(&Part::text("hi"), Some(Outcome::Remote)), None);
    assert_eq!(native(&cat, Some(Outcome::Remote)), None);
}
