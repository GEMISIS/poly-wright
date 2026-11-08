use fixture_a::{mean, median};

#[test]
fn medians_of_odd_and_even_counts() {
    assert_eq!(median(&[]), None);
    assert_eq!(median(&[5, 1, 3]), Some(3.0));
    assert_eq!(median(&[4, 1, 3, 2, 6, 5]), Some(3.5));
    assert_eq!(median(&[10, 20]), Some(15.0));
    assert_eq!(mean(&[1, 2, 3, 4]), Some(2.5));
}
