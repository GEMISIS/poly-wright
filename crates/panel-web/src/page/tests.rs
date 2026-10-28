use std::path::Path;

use serde_json::json;

use super::*;

/// The names of `ports`, in order.
fn names(ports: &[Port]) -> Vec<String> {
    ports.iter().map(|port| port.name.clone()).collect()
}

#[test]
fn the_built_in_pages_have_their_players_ports() {
    let video = Ports::builtin("video");
    assert_eq!(
        names(&video.accepts),
        ["src", "play", "pause", "seek", "muted", "rate"]
    );
    assert_eq!(names(&video.emits), ["time", "state", "duration", "click"]);
    let src = video.accept("src").expect("src");
    assert!(src.fits(&Mime::parse("video/mp4").expect("mime")));
    assert!(src.fits(&Mime::parse(FILE_REF).expect("mime")));
    assert_eq!(
        video.accept("seek").map(|port| port.mode),
        Some(PortMode::Event)
    );
    let audio = Ports::builtin("audio");
    assert_eq!(
        names(&audio.accepts),
        ["src", "play", "pause", "seek", "muted", "volume", "loop"]
    );
    assert_eq!(
        names(&audio.emits),
        ["time", "state", "duration", "level", "click"]
    );
    assert!(
        audio
            .accept("src")
            .expect("src")
            .fits(&Mime::parse("audio/flac").expect("mime"))
    );
    let model = Ports::builtin("model3d");
    assert_eq!(names(&model.accepts), ["src", "select"]);
    assert_eq!(names(&model.emits), ["select", "click"]);
    assert!(
        model
            .accept("src")
            .expect("src")
            .fits(&Mime::parse("model/stl").expect("mime"))
    );
    assert_eq!(Ports::builtin("webview"), Ports::default());
}

#[test]
fn the_panel_bridge_takes_a_slice_and_proposes() {
    let ports = Ports::panel_bridge();
    assert_eq!(names(&ports.accepts), [SLICE_PORT]);
    assert_eq!(names(&ports.emits), [PROPOSE_PORT]);
    assert_eq!(
        ports.accept(SLICE_PORT).map(|port| port.mode),
        Some(PortMode::Value)
    );
    assert_eq!(
        ports.emit(PROPOSE_PORT).map(|port| port.mode),
        Some(PortMode::Event)
    );
}

#[test]
fn a_page_gets_the_bridge_unless_it_is_an_unbridged_site() {
    let mut page = WebPage {
        key: "deck:it".to_owned(),
        root: Path::new("/p").to_path_buf(),
        source: Source::Site {
            dir: "site".to_owned(),
            page: "index.html".to_owned(),
            live: true,
        },
        files: Vec::new(),
        network: Vec::new(),
        ports: Ports::default(),
        seeds: Vec::new(),
    };
    assert!(!page.has_bridge());
    page.ports = Ports::panel_bridge();
    assert!(page.has_bridge());
    page.ports = Ports::default();
    page.source = Source::Builtin {
        name: "video".to_owned(),
        query: String::new(),
    };
    assert!(page.has_bridge());
    assert_eq!(page.segment(), "deck%3Ait");
}

#[test]
fn a_file_ref_names_its_path() {
    let payload = file_ref("media/a b.mp4");
    assert_eq!(payload.mime, Mime::parse(FILE_REF).expect("mime"));
    assert_eq!(payload.as_json(), Ok(json!({"path": "media/a b.mp4"})));
}

#[test]
fn ports_fit_their_types_and_show_to_the_page() {
    let port = Port::new("src", &["video/*", "not a type"], PortMode::Value);
    assert_eq!(port.mimes.len(), 1);
    assert!(port.fits(&Mime::parse("video/mp4").expect("mime")));
    assert!(!port.fits(&Mime::text_plain()));
    let ports = Ports {
        accepts: vec![port],
        emits: vec![Port::new("time", &["application/json"], PortMode::Value)],
    };
    assert_eq!(
        ports.to_json(),
        json!({
            "accepts": {"src": {"mimes": ["video/*"], "mode": "value"}},
            "emits": {"time": {"mimes": ["application/json"], "mode": "value"}}
        })
    );
    assert_eq!(ports.accept("time"), None);
    assert_eq!(ports.emit("src"), None);
}
