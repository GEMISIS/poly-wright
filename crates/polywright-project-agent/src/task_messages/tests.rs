//! What task_status quotes of a running task's output.

use super::*;

#[test]
fn the_tail_keeps_the_end_at_a_character_boundary() {
    assert_eq!(tail("short", 10), "short");
    assert_eq!(tail("0123456789", 10), "0123456789");
    assert_eq!(tail("0123456789abc", 4), "…9abc");
    // "é" is two bytes: a cut inside it moves past it.
    assert_eq!(tail("aéb", 2), "…b");
}
