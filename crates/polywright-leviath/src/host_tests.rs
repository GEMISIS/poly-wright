//! Tests for the machine seam.

use std::path::PathBuf;

use super::*;
use crate::mock_tests::FakeHost;

#[test]
fn the_system_host_reads_the_real_machine() {
    let host = SystemHost;
    assert_eq!(host.os(), std::env::consts::OS);
    assert_eq!(host.var("PATH"), std::env::var_os("PATH"));
    assert_eq!(host.home_dir(), std::env::home_dir());
    let dir = tempfile::tempdir().expect("temp dir");
    let file = dir.path().join("daemon.pid");
    std::fs::write(&file, "42\n").expect("write");
    assert_eq!(host.read_to_string(&file).expect("read"), "42\n");
    assert!(host.is_file(&file));
    assert!(!host.is_file(dir.path()));
    // A regular file is not a link, on every OS.
    assert!(host.read_link(&file).is_err());
    let mut buf = [0u8; 32];
    assert_eq!(host.random(&mut buf), Ok(()));
    let nested = dir.path().join("landing/work");
    host.make_dir(&nested).expect("made");
    assert!(nested.is_dir());
    host.make_dir(&nested).expect("already there is fine");
    assert!(host.make_dir(&file.join("below")).is_err());
}

#[test]
fn a_random_source_failure_is_described() {
    assert!(random_error(getrandom::Error::UNSUPPORTED).starts_with("the system's random"));
}

#[test]
fn the_data_dir_honors_leviath_home_then_the_home_dir() {
    let mut host = FakeHost::plain();
    assert_eq!(data_dir(&host), Some(PathBuf::from("/home/u/.leviath")));
    host.vars.insert("LEVIATH_HOME".into(), "/tmp/lh".into());
    assert_eq!(data_dir(&host), Some(PathBuf::from("/tmp/lh/.leviath")));
    let nowhere = FakeHost::default();
    assert_eq!(data_dir(&nowhere), None);
}

#[test]
fn a_token_is_64_hex_characters() {
    let host = FakeHost::plain();
    let token = new_token(&host).expect("token");
    assert_eq!(token.len(), 64);
    assert!(token.starts_with("000102"));
    let real = new_token(&SystemHost).expect("token");
    assert_eq!(real.len(), 64);
    assert!(real.chars().all(|c| c.is_ascii_hexdigit()));
    let broken = FakeHost {
        random_fails: true,
        ..FakeHost::plain()
    };
    assert_eq!(new_token(&broken), Err("no entropy".to_string()));
}
