#![forbid(unsafe_code)]

use std::os::unix::net::{UnixListener, UnixStream};

use super::*;

/// An app connected to a socket the test holds the other end of.
fn connected() -> (App, UnixStream, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("s");
    let listener = UnixListener::bind(&path).unwrap();
    let app = App::connect(&format!("unix:{}", path.display()));
    let (host, _) = listener.accept().unwrap();
    (app, host, dir)
}

const LINES: &[u8] = b"{\"t\":\"shown\",\"seq\":1}\n{\"t\":\"release\",\"slot\":2}\n";

#[test]
fn an_app_skips_to_the_kind_it_waits_for() {
    let (mut app, mut host, _dir) = connected();
    host.write_all(LINES).unwrap();
    assert_eq!(app.until("release")["slot"], 2);
    assert!(app.take_fds(5).is_empty());
    app.send(&json!({"t": "bye"}));
    let [r, g, b, a] = expected_pixel(3, 0, 9);
    assert_eq!(bgra(3, 0, 9), [b, g, r, a]);
}

#[cfg(target_os = "linux")]
#[test]
fn an_app_keeps_the_fds_that_came_with_a_line() {
    use std::io::IoSlice;
    use std::mem::MaybeUninit;
    use std::os::fd::AsFd;

    use rustix::net::{SendAncillaryBuffer, SendAncillaryMessage, SendFlags, sendmsg};

    let (mut app, host, _dir) = connected();
    let carried = std::fs::File::open(std::env::current_exe().unwrap()).unwrap();
    let fds = [carried.as_fd()];
    let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
    let mut control = SendAncillaryBuffer::new(&mut space);
    control.push(SendAncillaryMessage::ScmRights(&fds));
    sendmsg(
        &host,
        &[IoSlice::new(LINES)],
        &mut control,
        SendFlags::empty(),
    )
    .unwrap();
    assert_eq!(app.until("release")["slot"], 2);
    assert_eq!(app.take_fds(5).len(), 1);
}
