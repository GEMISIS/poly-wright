//! [`ContentHash`]: a stable 64-bit FNV-1a hash of some bytes, equal across
//! runs, builds and platforms, so it can be persisted (write echoes,
//! remembered approvals, values already delivered to a web view).

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// A stable 64-bit FNV-1a hash of some bytes. Displayed and serialized as
/// 16 lowercase hex digits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ContentHash(pub u64);

impl ContentHash {
    /// The hash of `bytes`.
    pub fn of(bytes: &[u8]) -> Self {
        Self::of_parts(&[bytes])
    }

    /// The hash of `parts`, one after another, so a typed value (its media
    /// type, a separator, its bytes) hashes apart from its bytes alone.
    pub fn of_parts(parts: &[&[u8]]) -> Self {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in parts.iter().flat_map(|part| part.iter()) {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
        Self(hash)
    }
}

impl fmt::Display for ContentHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:016x}", self.0)
    }
}

impl FromStr for ContentHash {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if text.len() != 16 {
            return Err(format!("{text:?} is not 16 hex digits"));
        }
        u64::from_str_radix(text, 16)
            .map(Self)
            .map_err(|_| format!("{text:?} is not 16 hex digits"))
    }
}

impl TryFrom<String> for ContentHash {
    type Error = String;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

impl From<ContentHash> for String {
    fn from(hash: ContentHash) -> Self {
        hash.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_are_fnv_1a_and_parts_run_together() {
        assert_eq!(ContentHash::of(b""), ContentHash(0xcbf2_9ce4_8422_2325));
        assert_eq!(ContentHash::of(b"a"), ContentHash(0xaf63_dc4c_8601_ec8c));
        assert_eq!(ContentHash::of_parts(&[b"a", b"b"]), ContentHash::of(b"ab"));
    }

    #[test]
    fn hashes_display_and_parse_as_hex() {
        let hash = ContentHash::of(b"a");
        assert_eq!(hash.to_string(), "af63dc4c8601ec8c");
        assert_eq!("af63dc4c8601ec8c".parse(), Ok(hash));
        assert!("af63".parse::<ContentHash>().is_err());
        assert!("zz63dc4c8601ec8c".parse::<ContentHash>().is_err());
        let json = serde_json::to_string(&hash).unwrap();
        assert_eq!(json, r#""af63dc4c8601ec8c""#);
        assert_eq!(serde_json::from_str::<ContentHash>(&json).unwrap(), hash);
        assert!(serde_json::from_str::<ContentHash>(r#""nope""#).is_err());
    }
}
