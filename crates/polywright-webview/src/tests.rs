//! Pages, themes, and the test pages the other modules' tests share.

use std::path::{Path, PathBuf};

use polywright_a2ui::WebCapabilities;
use serde_json::json;

use super::*;

/// The panel `model`'s WebView `map` in the project at `root`, showing
/// `index.html` with `files` declared and every origin it names allowed.
pub(crate) fn panel_page(root: &Path, files: &[&str], network: &[&str]) -> WebPage {
    let capabilities = WebCapabilities {
        network: network.iter().map(|origin| (*origin).to_owned()).collect(),
        files: files.iter().map(|file| (*file).to_owned()).collect(),
    };
    WebPage::web_view(
        "model",
        "map",
        root.to_path_buf(),
        ".polywright/panels/model/index.html",
        &capabilities,
        &capabilities.network,
    )
    .expect("a page in its panel's folder")
}

#[test]
fn a_web_view_page_is_in_its_panels_folder_with_only_allowed_origins() {
    let capabilities = WebCapabilities {
        network: vec!["https://a.org".to_owned(), "https://b.org".to_owned()],
        files: vec!["models/**/*.glb".to_owned()],
    };
    let page = WebPage::web_view(
        "model",
        "map#2",
        PathBuf::from("/p"),
        ".polywright/local/panels/model/sub/page.html",
        &capabilities,
        &["https://b.org".to_owned(), "https://c.org".to_owned()],
    );
    assert_eq!(
        page,
        Ok(WebPage {
            key: "model:map#2".to_owned(),
            panel: "model".to_owned(),
            root: PathBuf::from("/p"),
            source: Source::Panel {
                folder: ".polywright/local/panels/model".to_owned(),
                page: "sub/page.html".to_owned(),
            },
            files: vec!["models/**/*.glb".to_owned()],
            network: vec!["https://b.org".to_owned()],
        })
    );
}

#[test]
fn a_page_in_another_panels_folder_or_none_is_refused() {
    let capabilities = WebCapabilities::default();
    for src in [".polywright/panels/other/index.html", "docs/index.html"] {
        let page = WebPage::web_view("model", "m", PathBuf::new(), src, &capabilities, &[]);
        assert_eq!(
            page,
            Err(format!(
                "A web view's page must be in its panel's own folder, \
                 .polywright/panels/model/; this one is {src}"
            ))
        );
    }
}

#[test]
fn a_model_reaches_its_file_and_a_gltfs_neighbours() {
    let glb = WebPage::model_3d(
        "parts",
        "robot",
        PathBuf::from("/p"),
        "models/a b.glb",
        true,
    );
    assert_eq!(glb.key, "parts:robot");
    assert_eq!(glb.files, ["models/a b.glb"]);
    assert_eq!(
        glb.source,
        Source::Builtin {
            name: builtin::MODEL_VIEWER,
            query: "file=models%2Fa%20b.glb&toolbar=1".to_owned(),
        }
    );
    assert!(glb.network.is_empty());
    let gltf = WebPage::model_3d("parts", "arm", PathBuf::new(), "cad/arm/Arm.GLTF", false);
    assert_eq!(gltf.files, ["cad/arm/Arm.GLTF", "cad/arm/**"]);
    let Source::Builtin { query, .. } = &gltf.source else {
        panic!("built in");
    };
    assert!(query.ends_with("&toolbar=0"));
    let top = WebPage::model_3d("parts", "x", PathBuf::new(), "scene.gltf", true);
    assert_eq!(top.files, ["scene.gltf", "**"]);
}

#[test]
fn a_theme_is_json_for_the_page() {
    let theme = Theme {
        dark: false,
        vars: vec![
            ("--pw-base".to_owned(), "#ffffff".to_owned()),
            ("--pw-text".to_owned(), "#1d1d1f".to_owned()),
        ],
    };
    assert_eq!(
        theme.to_json(),
        json!({"dark": false, "vars": {"--pw-base": "#ffffff", "--pw-text": "#1d1d1f"}})
    );
    assert_eq!(instance_key("p", "c#1"), "p:c#1");
}

#[test]
fn a_video_reaches_its_file_and_its_poster() {
    let video = WebPage::video(
        "reel",
        "cut",
        PathBuf::from("/p"),
        &Player {
            file: "footage/a b.mp4",
            poster: Some("art/p.png"),
            controls: false,
            muted: true,
            trim: true,
        },
    );
    assert_eq!(video.key, "reel:cut");
    assert_eq!(video.files, ["footage/a b.mp4", "art/p.png"]);
    assert_eq!(
        video.source,
        Source::Builtin {
            name: builtin::VIDEO_PLAYER,
            query: "file=footage%2Fa%20b.mp4&poster=art%2Fp.png&controls=0&muted=1&trim=1"
                .to_owned(),
        }
    );
    let plain = WebPage::video("reel", "cut", PathBuf::new(), &plain_player("a.webm"));
    assert_eq!(plain.files, ["a.webm"]);
    let Source::Builtin { query, .. } = &plain.source else {
        panic!("built in");
    };
    assert_eq!(query, "file=a.webm&controls=1&muted=0&trim=0");
    assert!(plain.network.is_empty());
}

/// A player of `file` with the defaults.
pub(crate) fn plain_player(file: &str) -> Player<'_> {
    Player {
        file,
        poster: None,
        controls: true,
        muted: false,
        trim: false,
    }
}
