//! Small statistics over whole numbers.

/// The median of `values`, or `None` when there are none.
///
/// With an even count it is the mean of the two middle values.
pub fn median(values: &[i64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    let mut sorted = values.to_vec();
    sorted.sort();
    let mid = sorted.len() / 2;
    if sorted.len() % 2 == 0 {
        Some((sorted[mid] + sorted[mid + 1]) as f64 / 2.0)
    } else {
        Some(sorted[mid] as f64)
    }
}

/// The mean of `values`, or `None` when there are none.
pub fn mean(values: &[i64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    Some(values.iter().sum::<i64>() as f64 / values.len() as f64)
}
