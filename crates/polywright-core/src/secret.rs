//! A secret that never prints.

use std::fmt;

/// A secret value, such as an API key. `Debug` prints `Secret(***)`, so a
/// secret can travel in commands and errors without reaching a log.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    /// Wrap `value`.
    pub fn new(value: String) -> Self {
        Self(value)
    }

    /// The secret itself. Call this only where the value is used, never to log it.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(***)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_never_shows_the_value() {
        let secret = Secret::new("sk-very-secret".to_string());
        assert_eq!(format!("{secret:?}"), "Secret(***)");
        assert_eq!(format!("{:?}", Some(&secret)), "Some(Secret(***))");
    }

    #[test]
    fn expose_returns_the_value() {
        let secret = Secret::new("sk-1".to_string());
        assert_eq!(secret.expose(), "sk-1");
        assert_eq!(secret.clone(), secret);
        assert_ne!(secret, Secret::new("sk-2".to_string()));
    }
}
