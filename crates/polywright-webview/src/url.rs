//! The protocol's addresses for A2UI's pages, under the `polywright:`
//! scheme: [`pipeui_web::url`] with PolyWright's scheme and its page type.

use pipeui_web::Urls;

pub use pipeui_web::url::{BUILTIN, LIB, PANEL, PROJECT, encode_component};

use crate::{SCHEME, WebPage};

/// How the webview spells the protocol's addresses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UrlStyle {
    /// `polywright://<host>/…`: WKWebView (and WebKitGTK).
    Custom,
    /// `https://polywright.<host>/…`: WebView2.
    Https,
}

impl UrlStyle {
    /// The addresses under the `polywright:` scheme in this style.
    pub fn urls(self) -> Urls {
        let style = match self {
            Self::Custom => pipeui_web::UrlStyle::Custom,
            Self::Https => pipeui_web::UrlStyle::Https,
        };
        Urls::new(SCHEME, style)
    }

    /// The origin of `host`, such as `polywright://panel`.
    pub fn origin(self, host: &str) -> String {
        self.urls().origin(host)
    }

    /// The address `page` is loaded from.
    pub fn page_url(self, page: &WebPage) -> String {
        self.urls().page_url(&page.to_web())
    }

    /// Whether `url` is in `page`'s own folder.
    pub fn is_own(self, url: &str, page: &WebPage) -> bool {
        self.urls().is_own(url, &page.to_web())
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    #[test]
    fn addresses_are_pipeui_webs_under_polywright() {
        assert_eq!(UrlStyle::Custom.origin(PANEL), "polywright://panel");
        assert_eq!(UrlStyle::Https.origin(LIB), "https://polywright.lib");
        let model = WebPage::model_3d("model", "robot", PathBuf::from("/p"), "models/r.glb", true);
        assert_eq!(
            UrlStyle::Https.page_url(&model),
            "https://polywright.builtin/model-viewer/index.html?file=models%2Fr.glb&toolbar=1"
        );
        assert!(UrlStyle::Custom.is_own("polywright://builtin/model-viewer/index.html", &model));
        assert!(!UrlStyle::Custom.is_own("polywright://panel/model/x.html", &model));
        assert_eq!(
            UrlStyle::Custom.urls(),
            Urls::new("polywright", pipeui_web::UrlStyle::Custom)
        );
    }
}
