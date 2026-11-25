//! The words for a length against what a model makes.

use super::*;

#[test]
fn what_a_model_makes_is_said_against_the_length_asked() {
    assert_eq!(said_seconds(30.0), "30");
    assert_eq!(said_seconds(30.84), "30.8");
    assert_eq!(said_reach("m", Reach::Short(30.0)), "m makes up to 30 s");
    assert_eq!(said_reach("m", Reach::Long(8.0)), "m makes 8 s or more");
    assert_eq!(said_reach("m", Reach::Reaches), "m may make it");
}
