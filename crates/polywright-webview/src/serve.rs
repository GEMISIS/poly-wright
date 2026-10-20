//! Answering the protocol's requests for A2UI's pages: [`pipeui_web`]'s
//! [`Server`] under the `polywright:` scheme, with the legacy built-in
//! pages. The adapter calls it off the UI thread.

use pipeui_web::{PipeStore, Server};

pub use pipeui_web::Response;

use crate::{UrlStyle, WebPage, builtin};

/// Answer `method` on `uri` for `page`, spelling addresses in `style`.
pub fn serve(page: &WebPage, style: UrlStyle, method: &str, uri: &str) -> Response {
    serve_range(page, style, method, uri, None)
}

/// [`serve`], with the request's `Range` header, if it has one: a single
/// byte range of a project file is answered with `206` and that part.
pub fn serve_range(
    page: &WebPage,
    style: UrlStyle,
    method: &str,
    uri: &str,
    range: Option<&str>,
) -> Response {
    Server::new(style.urls(), PipeStore::new())
        .with_builtins(builtin::FILES)
        .serve(&page.to_web(), method, uri, range)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    #[test]
    fn legacy_pages_are_served_by_pipeui_web() {
        let root = tempfile::tempdir().expect("temp dir");
        std::fs::write(root.path().join("clip.mp4"), b"0123456789").expect("write");
        let model = WebPage::model_3d("p", "m", root.path().to_path_buf(), "clip.mp4", true);
        let page = serve(
            &model,
            UrlStyle::Custom,
            "GET",
            "polywright://builtin/model-viewer/index.html",
        );
        assert_eq!(page.status, 200);
        assert!(String::from_utf8_lossy(&page.body).contains("<script type=\"importmap\">"));
        let part = serve_range(
            &model,
            UrlStyle::Custom,
            "GET",
            "polywright://project/clip.mp4",
            Some("bytes=2-4"),
        );
        assert_eq!((part.status, part.body.as_slice()), (206, &b"234"[..]));
        let gone = WebPage::model_3d("p", "m", PathBuf::from("/nowhere"), "a.glb", true);
        assert_eq!(
            serve(&gone, UrlStyle::Https, "GET", "polywright://project/a.glb").status,
            404
        );
    }
}
