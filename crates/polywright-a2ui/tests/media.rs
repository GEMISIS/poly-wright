//! Images and video: what an Image and a Video take, how an Image's source
//! is found, and templates repeated over an array in a project file.

use std::collections::{BTreeMap, BTreeSet};

use polywright_a2ui::media::{
    IMAGE_EXTENSIONS, VIDEO_EXTENSIONS, is_image_file, is_project_image, is_video_file,
};
use polywright_a2ui::{
    A2uiError, Aspect, Bound, ComponentKind, ImageFit, Node, ViewSize, files, parse, render,
    render_with_files,
};
use serde_json::{Value, json};

/// A view with `component` (id `c`) as the root's only child.
fn view(component: Value) -> Value {
    json!({"components": [
        {"id": "root", "component": "Column", "children": ["c"]},
        component,
    ]})
}

/// What `component` parses to.
fn kind(component: Value) -> Result<ComponentKind, A2uiError> {
    parse(&view(component)).map(|surface| surface.components["c"].kind.clone())
}

/// `component` drawn with `files`: the root's only child.
fn drawn(component: Value, files: &[(&str, &str)]) -> Node {
    let surface = parse(&view(component)).expect("valid");
    let files: BTreeMap<String, String> = files
        .iter()
        .map(|(path, text)| ((*path).to_owned(), (*text).to_owned()))
        .collect();
    match render_with_files(&surface, &files).expect("renders") {
        Node::Column(mut children) => children.remove(0),
        other => panic!("{other:?}"),
    }
}

fn invalid(message: &str) -> Result<ComponentKind, A2uiError> {
    Err(A2uiError::Invalid(message.to_owned()))
}

#[test]
fn media_files_are_known_by_their_extension() {
    assert_eq!(IMAGE_EXTENSIONS, ["png", "jpg", "jpeg", "gif", "webp"]);
    assert_eq!(VIDEO_EXTENSIONS, ["mp4", "m4v", "mov", "webm"]);
    for file in ["a.png", "b/c.JPG", "d.jpeg", "e.gif", "f.WebP"] {
        assert!(is_image_file(file), "{file}");
    }
    for file in ["a.svg", "png", "a.png.txt"] {
        assert!(!is_image_file(file), "{file}");
    }
    for file in ["a.mp4", "b.M4V", "c.mov", "d.webm"] {
        assert!(is_video_file(file), "{file}");
    }
    assert!(!is_video_file("a.avi"));
    assert!(is_project_image("art/a.png"));
    assert!(!is_project_image("../a.png"));
    assert!(!is_project_image("a.txt"));
}

#[test]
fn an_image_takes_a_source_alt_caption_fit_and_height() {
    assert_eq!(
        kind(json!({"id": "c", "component": "Image", "src": "art/a.png", "alt": "A"})),
        Ok(ComponentKind::Image {
            src: Bound::Literal(json!("art/a.png")),
            alt: Bound::Literal(json!("A")),
            caption: None,
            fit: ImageFit::Contain,
            height: None,
        })
    );
    assert_eq!(
        kind(
            json!({"id": "c", "component": "Image", "src": {"file": "art/a.webp"},
                    "alt": {"path": "/alt"}, "caption": "Cover", "fit": "cover", "height": 99.6})
        ),
        Ok(ComponentKind::Image {
            src: Bound::File {
                path: "art/a.webp".to_owned(),
                pointer: None
            },
            alt: Bound::Path("/alt".to_owned()),
            caption: Some(Bound::Literal(json!("Cover"))),
            fit: ImageFit::Cover,
            height: Some(100),
        })
    );
    // A null caption or height is none, and a source read from elsewhere is
    // checked when it is drawn.
    assert_eq!(
        kind(
            json!({"id": "c", "component": "Image", "src": {"file": "a.json", "path": "/x"},
                    "alt": "A", "caption": null, "height": null, "fit": "contain"})
        ),
        Ok(ComponentKind::Image {
            src: Bound::File {
                path: "a.json".to_owned(),
                pointer: Some("/x".to_owned())
            },
            alt: Bound::Literal(json!("A")),
            caption: None,
            fit: ImageFit::Contain,
            height: None,
        })
    );
}

#[test]
fn an_image_refuses_what_it_cannot_show() {
    let src = r#"a .png, .jpg, .jpeg, .gif or .webp file in the project, such as "thumbnails/ep12.png" or {"file": "thumbnails/ep12.png"}, or a binding that reads one, such as {"path": "where"} or {"file": "data/assets.json", "path": "/cover"}"#;
    let cases = [
        (
            json!({"id": "c", "component": "Image", "alt": "A"}),
            format!(r#"component "c" (Image) needs "src": {src}"#),
        ),
        (
            json!({"id": "c", "component": "Image", "src": "a.svg", "alt": "A"}),
            format!(r#"component "c" (Image): "src" must be {src}; got a string "a.svg""#),
        ),
        (
            json!({"id": "c", "component": "Image", "src": {"file": "notes.md"}, "alt": "A"}),
            format!(
                r#"component "c" (Image): "src" must be {src}; got an object {{"file":"notes.md"}}"#
            ),
        ),
        (
            json!({"id": "c", "component": "Image", "src": "../a.png", "alt": "A"}),
            r#"component "c" (Image): "src" "../a.png" can't be used: it has a "." or ".." part; name a file relative to the project root, with "/" between its parts and no "." or ".." parts, with no .git part and outside .polywright/worktrees/, such as "docs/architecture.md""#.to_owned(),
        ),
        (
            json!({"id": "c", "component": "Image", "src": "a.png", "alt": "A", "fit": "fill"}),
            r#"component "c" (Image): "fit" must be one of "contain" or "cover"; got a string "fill""#.to_owned(),
        ),
        (
            json!({"id": "c", "component": "Image", "src": "a.png", "alt": "A", "height": 3000}),
            r#"component "c" (Image): "height" must be a number of pixels from 24 to 2000; got a number 3000"#.to_owned(),
        ),
        (
            json!({"id": "c", "component": "Image", "src": "a.png", "alt": "A", "caption": [1]}),
            r#"component "c" (Image): "caption" must be a string, number or boolean, or a binding {"path": "/pointer"}; got an array [1]"#.to_owned(),
        ),
        (
            json!({"id": "c", "component": "Image", "src": "a.png"}),
            r#"component "c" (Image) needs "alt": a string, number or boolean, or a binding {"path": "/pointer"}"#.to_owned(),
        ),
    ];
    for (component, message) in cases {
        assert_eq!(kind(component.clone()), invalid(&message), "{component}");
    }
}

#[test]
fn a_video_takes_a_file_poster_controls_muted_and_a_size() {
    assert_eq!(
        kind(json!({"id": "c", "component": "Video", "file": "cut.mp4"})),
        Ok(ComponentKind::Video {
            trim: false,
            bind: BTreeMap::new(),
            file: "cut.mp4".to_owned(),
            poster: None,
            controls: true,
            muted: false,
            size: ViewSize::Height(360),
        })
    );
    assert_eq!(
        kind(
            json!({"id": "c", "component": "Video", "file": {"file": "f/cut.webm"},
                    "poster": {"file": "art/p.jpg"}, "controls": false, "muted": true,
                    "aspect": "16:9"})
        ),
        Ok(ComponentKind::Video {
            trim: false,
            bind: BTreeMap::new(),
            file: "f/cut.webm".to_owned(),
            poster: Some("art/p.jpg".to_owned()),
            controls: false,
            muted: true,
            size: ViewSize::Aspect(Aspect::Wide),
        })
    );
    assert!(matches!(
        kind(json!({"id": "c", "component": "Video", "file": "cut.mp4", "poster": null})),
        Ok(ComponentKind::Video { poster: None, .. })
    ));
}

#[test]
fn a_video_refuses_what_it_cannot_play() {
    let video = r#"a .mp4, .m4v, .mov or .webm file in the project, such as "footage/ep12.mp4" or {"file": "footage/ep12.mp4"}"#;
    let cases = [
        (
            json!({"id": "c", "component": "Video"}),
            format!(r#"component "c" (Video) needs "file": {video}"#),
        ),
        (
            json!({"id": "c", "component": "Video", "file": "cut.avi"}),
            format!(r#"component "c" (Video): "file" must be {video}; got a string "cut.avi""#),
        ),
        (
            json!({"id": "c", "component": "Video", "file": 3}),
            format!(r#"component "c" (Video): "file" must be {video}; got a number 3"#),
        ),
        (
            json!({"id": "c", "component": "Video", "file": {"file": "a.mp4", "path": "/x"}}),
            format!(
                r#"component "c" (Video): "file" must be {video}; got an object {{"file":"a.mp4","path":"/x"}}"#
            ),
        ),
        (
            json!({"id": "c", "component": "Video", "file": ".git/a.mp4"}),
            r#"component "c" (Video): "file" ".git/a.mp4" can't be used: it points into .git/; name a file relative to the project root, with "/" between its parts and no "." or ".." parts, with no .git part and outside .polywright/worktrees/, such as "docs/architecture.md""#.to_owned(),
        ),
        (
            json!({"id": "c", "component": "Video", "file": "a.mp4", "muted": "yes"}),
            r#"component "c" (Video): "muted" must be true or false; got a string "yes""#.to_owned(),
        ),
        (
            json!({"id": "c", "component": "Video", "file": "a.mp4", "poster": "p.mp4"}),
            r#"component "c" (Video): "poster" must be a .png, .jpg, .jpeg, .gif or .webp file in the project, such as "thumbnails/ep12.png" or {"file": "thumbnails/ep12.png"}, or a binding that reads one, such as {"path": "where"} or {"file": "data/assets.json", "path": "/cover"}; got a string "p.mp4""#.to_owned(),
        ),
    ];
    for (component, message) in cases {
        assert_eq!(kind(component.clone()), invalid(&message), "{component}");
    }
    assert!(matches!(
        kind(
            json!({"id": "c", "component": "Video", "file": "a.mp4", "height": 1, "aspect": "1:1"})
        ),
        Err(A2uiError::Invalid(_))
    ));
}

#[test]
fn an_image_draws_the_file_it_names_or_reads() {
    let image = |src: Value| {
        drawn(
            json!({"id": "c", "component": "Image", "src": src, "alt": "A", "caption": {"path": "/none"}}),
            &[(
                "data/a.json",
                r#"{"cover": "art/c.gif", "odd": "notes.md", "n": 3}"#,
            )],
        )
    };
    let src = |node: Node| match node {
        Node::Image { src, caption, .. } => {
            assert_eq!(caption, Some(String::new()));
            src
        }
        other => panic!("{other:?}"),
    };
    assert_eq!(src(image(json!("art/a.png"))), Some("art/a.png".to_owned()));
    assert_eq!(
        src(image(json!({"file": "art/b.jpg"}))),
        Some("art/b.jpg".to_owned())
    );
    assert_eq!(
        src(image(json!({"file": "data/a.json", "path": "/cover"}))),
        Some("art/c.gif".to_owned())
    );
    // Not an image, not a path, or nothing there: no image.
    for read in [
        json!({"file": "data/a.json", "path": "/odd"}),
        json!({"file": "data/a.json", "path": "/n"}),
        json!({"file": "data/missing.json", "path": "/cover"}),
        json!({"path": "/nowhere"}),
    ] {
        assert_eq!(src(image(read.clone())), None, "{read}");
    }
    // The image itself is not read as text; a file it reads a path from is.
    let surface = parse(&view(json!({"id": "c", "component": "Image",
        "src": {"file": "art/b.jpg"}, "alt": {"file": "data/alt.json", "path": "/a"}})))
    .expect("valid");
    assert_eq!(
        files(&surface),
        BTreeSet::from(["data/alt.json".to_owned()])
    );
    let surface = parse(&view(json!({"id": "c", "component": "Image",
        "src": {"file": "data/a.json", "path": "/cover"}, "alt": "A", "caption": "C"})))
    .expect("valid");
    assert_eq!(files(&surface), BTreeSet::from(["data/a.json".to_owned()]));
    let surface = parse(&view(
        json!({"id": "c", "component": "Video", "file": "a.mp4", "poster": "p.png"}),
    ))
    .expect("valid");
    assert!(files(&surface).is_empty());
    assert_eq!(
        render(&surface).expect("renders"),
        Node::Column(vec![Node::Video {
            trim: false,
            bind: BTreeMap::new(),
            id: "c".to_owned(),
            file: "a.mp4".to_owned(),
            poster: Some("p.png".to_owned()),
            controls: true,
            muted: false,
            size: ViewSize::Height(360),
        }])
    );
}

/// A gallery: a row repeated over a file's images, each a column with an
/// image, and a list nested over each image's tags.
fn gallery() -> Value {
    json!({"components": [
        {"id": "root", "component": "Row",
         "children": {"file": "data/assets.json", "path": "/images", "componentId": "tile"}},
        {"id": "tile", "component": "Column", "children": ["pic", "tags", "edit", "title"]},
        {"id": "pic", "component": "Image", "src": {"path": "where"}, "alt": {"path": "name"}},
        {"id": "tags", "component": "List", "children": {"path": "tags", "componentId": "tag"}},
        {"id": "tag", "component": "Text", "text": {"path": ""}},
        {"id": "edit", "component": "CheckBox", "label": "Keep", "value": {"path": "keep"}},
        {"id": "title", "component": "Text", "text": {"path": "/title"}}
     ], "data": {"title": "From data"}})
}

#[test]
fn a_template_repeats_over_an_array_in_a_file() {
    let surface = parse(&gallery()).expect("valid");
    assert_eq!(
        files(&surface),
        BTreeSet::from(["data/assets.json".to_owned()])
    );
    let files = BTreeMap::from([(
        "data/assets.json".to_owned(),
        r#"{"images": [{"name": "One", "where": "a.png", "tags": ["x", "y"], "keep": true}]}"#
            .to_owned(),
    )]);
    let tree = render_with_files(&surface, &files).expect("renders");
    assert_eq!(
        tree,
        Node::Row(vec![Node::Column(vec![
            Node::Image {
                id: "pic#0".to_owned(),
                src: Some("a.png".to_owned()),
                alt: "One".to_owned(),
                caption: None,
                fit: ImageFit::Contain,
                height: None,
            },
            Node::List(vec![
                Node::Text {
                    text: "x".to_owned(),
                    variant: polywright_a2ui::TextVariant::Body
                },
                Node::Text {
                    text: "y".to_owned(),
                    variant: polywright_a2ui::TextVariant::Body
                },
            ]),
            // A file's item is read-only.
            Node::CheckBox {
                id: "edit#0".to_owned(),
                label: "Keep".to_owned(),
                checked: true,
                path: None,
            },
            // An absolute path still reads the data.
            Node::Text {
                text: "From data".to_owned(),
                variant: polywright_a2ui::TextVariant::Body
            },
        ])])
    );
    // Without the file, or with one that is not JSON, nothing repeats.
    assert_eq!(render(&surface), Ok(Node::Row(Vec::new())));
    let broken = BTreeMap::from([("data/assets.json".to_owned(), "{".to_owned())]);
    assert_eq!(
        render_with_files(&surface, &broken),
        Ok(Node::Row(Vec::new()))
    );
}

#[test]
fn a_template_s_file_must_be_a_project_file() {
    let bad = |file: Value| {
        parse(&json!({"components": [
            {"id": "root", "component": "Row",
             "children": {"file": file, "path": "/a", "componentId": "t"}},
            {"id": "t", "component": "Divider"}
        ]}))
    };
    assert!(matches!(
        bad(json!("../a.json")),
        Err(A2uiError::Invalid(_))
    ));
    assert!(matches!(bad(json!(1)), Err(A2uiError::Invalid(_))));
    let surface = parse(&json!({"components": [
        {"id": "root", "component": "Row",
         "children": {"file": null, "path": "/a", "componentId": "t"}},
        {"id": "t", "component": "Divider"}
    ], "data": {"a": [1]}}))
    .expect("a null file is the data");
    assert_eq!(render(&surface), Ok(Node::Row(vec![Node::Divider])));
}
