//! The model's small helpers: links to project files, labels' lines and
//! rectangles.

use super::*;

fn link(target: &str) -> Link {
    Link {
        target: target.to_string(),
        tooltip: None,
    }
}

#[test]
fn only_relative_paths_inside_the_project_are_project_files() {
    for (target, path) in [
        ("src/server.ts", Some("src/server.ts")),
        ("./docs/a.md", Some("docs/a.md")),
        ("README.md", Some("README.md")),
        ("", None),
        ("./", None),
        ("/etc/passwd", None),
        ("~/notes.md", None),
        ("../outside.md", None),
        ("src/../../x", None),
        ("src//x", None),
        ("src/", None),
        ("C:\\x", None),
        ("https://example.com", None),
        ("mailto:a@b.c", None),
        ("page?x=1", None),
        ("page#top", None),
    ] {
        assert_eq!(link(target).project_path(), path, "{target:?}");
    }
}

#[test]
fn nodes_split_their_label_into_title_and_subtitle() {
    let chart = parse("flowchart LR\n  a[\"One<br/>two<br/>three\"] --> b").unwrap();
    assert_eq!(chart.nodes[0].title(), "One");
    assert_eq!(chart.nodes[0].subtitle(), Some("two\nthree"));
    assert_eq!(chart.nodes[1].title(), "b");
    assert_eq!(chart.node("b"), Some(1));
    assert_eq!(chart.node("c"), None);
    assert!(!chart.direction.is_vertical());
    assert!(Direction::TopDown.is_vertical() && Direction::BottomUp.is_vertical());
    assert!(!Direction::RightLeft.is_vertical());
    assert_eq!(Direction::default(), Direction::TopDown);
}

#[test]
fn rectangles_measure_overlap_and_hold() {
    let rect = Rect::centered(Point::new(10.0, 10.0), Size::new(20.0, 10.0));
    assert_eq!(rect.min, Point::new(0.0, 5.0));
    assert_eq!((rect.width(), rect.height()), (20.0, 10.0));
    assert_eq!(rect.center(), Point::new(10.0, 10.0));
    let inner = Rect::centered(Point::new(10.0, 10.0), Size::new(2.0, 2.0));
    let beside = Rect::centered(Point::new(40.0, 10.0), Size::new(2.0, 2.0));
    assert!(rect.contains(&inner) && !inner.contains(&rect));
    assert!(rect.intersects(&inner) && !rect.intersects(&beside));
}
