use std::sync::Arc;

use eframe::egui::{Rect, pos2, vec2};
use polywright_core::project_file::Picture;

use super::*;

fn ready(width: u32, height: u32) -> PictureLoad {
    PictureLoad::Ready(Picture {
        width,
        height,
        rgba: Arc::from(vec![0; (width * height * 4) as usize]),
    })
}

#[test]
fn a_picture_is_asked_for_once_and_kept_until_the_project_changes() {
    let ctx = Context::default();
    let root = Path::new("/projects/a");
    before(&ctx, root, Vec::new());
    let mut outbox = Vec::new();
    assert!(matches!(get(&ctx, "a.png", &mut outbox), Shown::Loading));
    assert!(matches!(get(&ctx, "a.png", &mut outbox), Shown::Loading));
    assert_eq!(outbox, [Command::LoadPicture("a.png".to_owned())]);
    before(
        &ctx,
        root,
        vec![
            ("a.png".to_owned(), ready(4, 2)),
            ("b.png".to_owned(), PictureLoad::Missing),
            ("c.gif".to_owned(), PictureLoad::Failed("no".to_owned())),
        ],
    );
    assert!(matches!(
        get(&ctx, "a.png", &mut outbox),
        Shown::Ready(_, [4, 2])
    ));
    assert!(matches!(get(&ctx, "b.png", &mut outbox), Shown::Missing));
    assert!(matches!(get(&ctx, "c.gif", &mut outbox), Shown::Failed(why) if why == "no"));
    assert_eq!(outbox.len(), 1, "what arrived is not asked for");
    // Another project forgets them.
    before(&ctx, Path::new("/projects/b"), Vec::new());
    assert!(!known(&ctx, "a.png"));
}

#[test]
fn shapes_fit_and_crop_without_stretching() {
    assert_eq!(aspect([400, 200]), 2.0);
    assert_eq!(aspect([0, 0]), 1.0);
    // A wide picture in a square box loses its sides; a tall one its top
    // and bottom; one of the same shape keeps it all.
    let wide = cropped(2.0, 1.0);
    assert_eq!((wide.min.x, wide.max.x, wide.min.y), (0.25, 0.75, 0.0));
    let tall = cropped(0.5, 1.0);
    assert_eq!((tall.min.y, tall.max.y, tall.min.x), (0.25, 0.75, 0.0));
    let same = cropped(1.0, 1.0);
    assert_eq!(same, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)));
    let box_ = Rect::from_min_size(pos2(0.0, 0.0), vec2(200.0, 100.0));
    assert_eq!(contained(4.0, box_).size(), vec2(200.0, 50.0));
    assert_eq!(contained(1.0, box_).size(), vec2(100.0, 100.0));
}
