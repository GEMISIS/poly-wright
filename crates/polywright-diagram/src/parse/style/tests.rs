//! Colors in every CSS form a style uses, and the tone each lands on.

use super::*;

#[test]
fn hues_land_on_the_nearest_tone() {
    for (style, expected) in [
        ("fill:#f00", Some(Tone::Red)),
        ("fill:#f80", Some(Tone::Orange)),
        ("fill:#fd0", Some(Tone::Yellow)),
        ("fill:#0a0", Some(Tone::Green)),
        ("fill:#00f", Some(Tone::Blue)),
        ("fill:#a0f", Some(Tone::Purple)),
        ("fill:#f06", Some(Tone::Red)),
        ("fill:#f9f", Some(Tone::Purple)),
        ("fill:#eee", None),
        ("fill:#000", None),
        ("fill:#fff", None),
        ("fill:#8a8f8c", None),
    ] {
        assert_eq!(tone(style), expected, "{style}");
    }
}

#[test]
fn colors_read_in_every_form() {
    for (style, expected) in [
        ("fill:#00f8", Some(Tone::Blue)),
        ("fill:#0000ff", Some(Tone::Blue)),
        ("fill:#0000ff80", Some(Tone::Blue)),
        ("fill:#00ff", Some(Tone::Blue)),
        ("fill:rgb(0, 0, 255)", Some(Tone::Blue)),
        ("fill:RGBA(0,0,255,0.5)", Some(Tone::Blue)),
        ("fill:rgb(0, 0)", None),
        ("fill:rgb(a, b, c)", None),
        ("fill:navy !important", Some(Tone::Blue)),
        ("fill:Crimson", Some(Tone::Red)),
        ("fill:chartreuse", None),
        ("fill:#12345", None),
        ("fill:#zzz", None),
        ("fill:", None),
    ] {
        assert_eq!(tone(style), expected, "{style}");
    }
}

#[test]
fn a_stroke_outranks_a_fill_unless_it_is_gray() {
    assert_eq!(tone("fill:#0a0,stroke:#00f"), Some(Tone::Blue));
    assert_eq!(tone("stroke:#00f,fill:#0a0"), Some(Tone::Blue));
    assert_eq!(tone("fill:#0a0,stroke:#333"), Some(Tone::Green));
    assert_eq!(tone("stroke:#f00"), Some(Tone::Red));
    assert_eq!(tone("color:#f00,stroke-width:4px,nonsense"), None);
    assert_eq!(tone(""), None);
}

#[test]
fn properties_split_outside_parentheses() {
    assert_eq!(
        properties("fill:rgb(1,2,3),stroke:#fff"),
        ["fill:rgb(1,2,3)", "stroke:#fff"]
    );
    assert_eq!(properties("a"), ["a"]);
}
