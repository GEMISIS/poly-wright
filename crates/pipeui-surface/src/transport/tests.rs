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
fn a_socket_sends_fds_with_a_line() {
    use std::io::IoSliceMut;
    use std::mem::MaybeUninit;
    use std::os::unix::net::UnixStream;

    use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, recvmsg};

    let dir = tempfile::tempdir().unwrap();
    let listener = PlatformTransport.listen(dir.path()).unwrap();
    let path = listener.address().strip_prefix("unix:").unwrap().to_owned();
    let client = UnixStream::connect(&path).unwrap();
    let (_, mut writer) = listener.accept().unwrap().split().unwrap();
    let file = dir.path().join("payload");
    std::fs::write(&file, b"carried").unwrap();
    let fd = std::fs::File::open(&file).unwrap().into();
    writer.write_with_handles(b"{", vec![fd]).unwrap();

    let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
    let mut control = RecvAncillaryBuffer::new(&mut space);
    let mut buf = [0u8; 4];
    let got = recvmsg(
        &client,
        &mut [IoSliceMut::new(&mut buf)],
        &mut control,
        RecvFlags::empty(),
    )
    .unwrap();
    assert_eq!(&buf[..got.bytes], b"{");
    let fds: Vec<_> = control
        .drain()
        .filter_map(|message| match message {
            RecvAncillaryMessage::ScmRights(fds) => Some(fds.collect::<Vec<_>>()),
            _ => None,
        })
        .flatten()
        .collect();
    let mut text = String::new();
    std::fs::File::from(fds.into_iter().next().unwrap())
        .read_to_string(&mut text)
        .unwrap();
    assert_eq!(text, "carried");

    // Once the app has gone, sending fails.
    drop(client);
    let fd = std::fs::File::open(&file).unwrap().into();
    assert!(writer.write_with_handles(b"{", vec![fd]).is_err());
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
