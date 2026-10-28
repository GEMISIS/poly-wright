use std::collections::BTreeMap;

use pipeui_egui::ImageSource;

use super::*;

#[test]
fn a_preview_host_asks_for_nothing_and_shows_unknown_elements_as_a_note() {
    let ctx = Context::default();
    crate::theme::install(&ctx, crate::theme::Appearance::Light);
    let mut images = ImageCache::new();
    let mut said = None;
    let mut output = ctx.run_ui(eframe::egui::RawInput::default(), |ui| {
        let mut host = PipeHost {
            place: Place { panel: "preview" },
            images: &mut images,
            controls: PipeControls,
            theme: theme(ui.ctx()),
        };
        let request = ImageRequest {
            node: None,
            source: ImageSource::Path("a.png"),
            pixels: false,
        };
        let picture = host.image(ui.ctx(), &request);
        assert!(!matches!(picture, Picture::Failed(_)), "asked of the cache");
        host.ask_fix(
            "node",
            &Diagnostic::new(pipeui_core::Code::UnknownKind, "/ui", "x"),
        );
        assert!(host.frames().is_none());
        let element: pipeui_core::doc::Element =
            serde_json::from_value(serde_json::json!({"kind": "sparkle", "id": "odd"})).unwrap();
        let values = BTreeMap::new();
        let extension = Extension {
            key: "odd",
            element: &element,
            values: &values,
        };
        said = Some(host.extension(ui, extension));
    });
    output.textures_delta.clear();
    assert_eq!(said, Some(Vec::new()));
}
