use std::sync::mpsc;

use super::*;

/// Fails every call.
struct Broken;

impl Rng for Broken {
    fn fill(&self, _: &mut [u8]) -> io::Result<()> {
        Err(io::Error::other("broken"))
    }
}

#[test]
fn tokens_are_64_hex_characters_and_ids_26_base32() {
    let token = mint_token(&OsRng).unwrap();
    assert_eq!(token.len(), 64);
    assert!(token.chars().all(|c| c.is_ascii_hexdigit()));
    let id = mint_id(&OsRng).unwrap();
    assert_eq!(id.len(), 26);
    assert!(
        id.chars()
            .all(|c| c.is_ascii_lowercase() || ('2'..='7').contains(&c))
    );
    assert_ne!(mint_id(&OsRng).unwrap(), id);
    assert!(mint_token(&Broken).is_err());
    assert!(mint_id(&Broken).is_err());
}

#[test]
fn base32_matches_rfc_4648() {
    assert_eq!(base32(b""), "");
    assert_eq!(base32(b"f"), "my");
    assert_eq!(base32(b"fooba"), "mzxw6ytb");
    assert_eq!(base32(b"foobar"), "mzxw6ytboi");
}

#[test]
fn a_random_source_failure_reads_as_one() {
    let error = random_error(getrandom::Error::UNSUPPORTED);
    assert!(
        error
            .to_string()
            .starts_with("the system's random source failed")
    );
}

#[test]
fn tokens_compare_by_value_and_length() {
    assert!(constant_time_eq("abc", "abc"));
    assert!(!constant_time_eq("abc", "abd"));
    assert!(!constant_time_eq("abc", "abcd"));
    assert!(!constant_time_eq("", "a"));
}

#[test]
fn the_real_seams_work() {
    let before = SystemClock.now();
    assert!(SystemClock.now() >= before);
    let (tx, rx) = mpsc::channel();
    ThreadSpawner
        .spawn("pipeui-test", Box::new(move || tx.send(7).unwrap()))
        .unwrap();
    assert_eq!(rx.recv().unwrap(), 7);
}
