Minutes are multiplied by 3600, as if they were hours; a minute is 60 seconds.

```rust src/lib.rs
//! Durations written the short way: `1h30m`, `45s`, `2h`.

/// The seconds in `text`, a run of numbers each followed by `h`, `m` or
/// `s`, or `None` when it is not one.
pub fn parse_duration(text: &str) -> Option<u64> {
    let mut total = 0u64;
    let mut number = String::new();
    for c in text.trim().chars() {
        if c.is_ascii_digit() {
            number.push(c);
            continue;
        }
        let value: u64 = number.parse().ok()?;
        number.clear();
        total += match c {
            'h' => value * 3600,
            'm' => value * 60,
            's' => value,
            _ => return None,
        };
    }
    if !number.is_empty() || text.trim().is_empty() {
        return None;
    }
    Some(total)
}
```
