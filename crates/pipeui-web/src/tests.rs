//! Pages, themes, rectangles, and the test pages the other modules' tests
//! share.

use std::path::Path;

use serde_json::json;

use super::*;

/// The scheme the tests use.
pub(crate) const URLS: Urls = Urls::new("polywright", UrlStyle::Custom);

/// The same, as WebView2 spells it.
pub(crate) const HTTPS: Urls = Urls::new("polywright", UrlStyle::Https);

/// The panel `model`'s webview `map` in the project at `root`, showing
/// `index.html` with `files` declared and the origins `network` allowed.
pub(crate) fn panel_page(root: &Path, files: &[&str], network: &[&str]) -> WebPage {
    WebPage {
        key: "model:map".to_owned(),
        root: root.to_path_buf(),
        source: Source::Panel {
            panel: "model".to_owned(),
            folder: ".polywright/panels/model".to_owned(),
            page: "index.html".to_owned(),
        },
        files: files.iter().map(|file| (*file).to_owned()).collect(),
        network: network.iter().map(|origin| (*origin).to_owned()).collect(),
        ports: Ports::default(),
        seeds: Vec::new(),
    }
}

/// The built-in page `name` as the view `key`, in the project at `root`.
pub(crate) fn builtin_page(root: &Path, key: &str, name: &str) -> WebPage {
    WebPage {
        key: key.to_owned(),
        root: root.to_path_buf(),
        source: Source::Builtin {
            name: name.to_owned(),
            query: String::new(),
        },
        files: Vec::new(),
        network: Vec::new(),
        ports: Ports::default(),
        seeds: Vec::new(),
    }
}

/// The project folder `dir` served as the view `site:preview`.
pub(crate) fn site_page(root: &Path, dir: &str, live: bool) -> WebPage {
    WebPage {
        key: "site:preview".to_owned(),
        root: root.to_path_buf(),
        source: Source::Site {
            dir: dir.to_owned(),
            page: "index.html".to_owned(),
            live,
        },
        files: Vec::new(),
        network: Vec::new(),
        ports: Ports::default(),
        seeds: Vec::new(),
    }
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
}

#[test]
fn rectangles_meet_where_they_overlap() {
    let a = PixelRect {
        x: 0,
        y: 0,
        width: 100,
        height: 50,
    };
    let b = PixelRect {
        x: 60,
        y: 40,
        width: 100,
        height: 100,
    };
    assert_eq!(
        a.intersect(b),
        PixelRect {
            x: 60,
            y: 40,
            width: 40,
            height: 10,
        }
    );
    assert!(a.intersects(b));
    let apart = PixelRect { x: 200, ..b };
    assert!(a.intersect(apart).is_empty() && !a.intersects(apart));
    assert_eq!((a.right(), a.bottom()), (100, 50));
    assert!(a.same_size(PixelRect { x: 9, ..a }) && !a.same_size(b));
    assert!(PixelRect { height: 0, ..a }.is_empty());
}
