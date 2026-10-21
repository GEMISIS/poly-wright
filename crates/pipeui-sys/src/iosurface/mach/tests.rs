use mach2::bootstrap::bootstrap_look_up;
use mach2::mach_port::mach_port_allocate;
use mach2::message::{MACH_MSG_TYPE_COPY_SEND, MACH_MSG_TYPE_MAKE_SEND_ONCE};

use super::*;

#[test]
fn a_reply_that_cant_be_sent_is_destroyed() {
    let kr = send(&mut reply(MACH_PORT_NULL, &[], 1, STATUS_OK));
    assert_ne!(kr, MACH_MSG_SUCCESS);
}

#[test]
fn a_malformed_request_is_dropped_and_the_service_keeps_answering() {
    let name = format!("dev.polywright.view.malformed.{}", std::process::id());
    let ring = Arc::new(Mutex::new(Ring::default()));
    let service = Service::start(&name, ring, Arc::new(|_: i32| true)).unwrap();
    assert_eq!(service.name(), name);
    let text = CString::new(name.clone()).unwrap();
    let (mut to, mut back) = (MACH_PORT_NULL, MACH_PORT_NULL);
    // SAFETY: valid out pointers and a NUL-terminated name.
    unsafe {
        bootstrap_look_up(bootstrap_port, text.as_ptr(), &mut to);
        mach_port_allocate(mach_task_self(), MACH_PORT_RIGHT_RECEIVE, &mut back);
    }
    // A bare header: no generation.
    let bits = MACH_MSG_TYPE_COPY_SEND | (MACH_MSG_TYPE_MAKE_SEND_ONCE << 8);
    let mut words = [
        bits,
        24,
        to,
        back,
        0,
        REQUEST_ID.cast_unsigned(),
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
    ];
    // SAFETY: `words` holds a 24-byte header and room for what comes back:
    // the send-once notification the service causes by dropping the reply
    // right.
    let kr = unsafe {
        mach_msg(
            words.as_mut_ptr().cast(),
            MACH_SEND_MSG | MACH_RCV_MSG | MACH_RCV_TIMEOUT,
            24,
            64,
            back,
            5000,
            MACH_PORT_NULL,
        )
    };
    assert_eq!(kr, MACH_MSG_SUCCESS);
    assert_ne!(words[5], REPLY_ID.cast_unsigned());
    #[cfg(feature = "test-support")]
    assert!(crate::producer::macos::fetch(&name, 0).unwrap().is_empty());
}
