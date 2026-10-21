use std::io::Read;

use super::*;

#[test]
fn a_round_trip_over_the_platform_transport() {
    let dir = tempfile::tempdir().unwrap();
    let listener = PlatformTransport.listen(dir.path()).unwrap();
    let address = listener.address();
    assert!(address.starts_with(SCHEME));
    let (_, mut client) = connect(&address).unwrap().split().unwrap();
    let (mut server, mut back) = listener.accept().unwrap().split().unwrap();
    client.write_all(b"ping\n").unwrap();
    client.flush().unwrap();
    let mut buf = [0u8; 5];
    server.read_exact(&mut buf).unwrap();
    assert_eq!(&buf, b"ping\n");
    back.shutdown();
    back.flush().unwrap();
    // Waking a listener nobody waits on is harmless.
    listener.wake();
}

#[test]
fn an_unknown_address_is_refused() {
    let error = connect("tcp:127.0.0.1:80").err().unwrap();
    assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    assert!(error.to_string().contains(SCHEME));
}

#[cfg(unix)]
#[test]
fn a_socket_path_too_long_for_sun_path_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let deep = dir.path().join("d".repeat(MAX_SOCKET_PATH));
    let error = listen(&deep).err().unwrap();
    assert!(error.to_string().contains("TMPDIR"), "{error}");
    assert!(connect(&format!("unix:{}", deep.join("s").display())).is_err());
}
