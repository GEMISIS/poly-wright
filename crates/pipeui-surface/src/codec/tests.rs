use super::*;
use crate::proto::{AppMsg, HostMsg};

#[test]
fn lines_come_out_whole_across_chunks() {
    let mut decoder = LineDecoder::new(16);
    decoder.push(b"ab");
    assert_eq!(decoder.next_line(), Ok(None));
    assert!(decoder.has_partial());
    decoder.push(b"c\nde\n\nf");
    assert_eq!(decoder.next_line(), Ok(Some(b"abc".to_vec())));
    assert_eq!(decoder.next_line(), Ok(Some(b"de".to_vec())));
    assert_eq!(decoder.next_line(), Ok(Some(Vec::new())));
    assert_eq!(decoder.next_line(), Ok(None));
    decoder.push(b"g\n");
    assert_eq!(decoder.next_line(), Ok(Some(b"fg".to_vec())));
    assert!(!decoder.has_partial());
}

#[test]
fn a_line_over_the_cap_is_an_error() {
    let mut decoder = LineDecoder::new(4);
    decoder.push(b"abcd\n");
    assert_eq!(decoder.next_line(), Ok(Some(b"abcd".to_vec())));
    decoder.push(b"abcde\n");
    assert_eq!(decoder.next_line(), Err(TooLong { len: 5 }));
    let mut decoder = LineDecoder::new(4);
    decoder.push(b"abcde");
    assert_eq!(decoder.next_line(), Err(TooLong { len: 5 }));
}

#[test]
fn the_long_line_cap_fits_a_base64_megabyte() {
    assert_eq!(MAX_LONG_LINE, 1_398_104 + 65_536);
}

#[test]
fn messages_encode_as_one_line() {
    let line = encode(&AppMsg::Bye {});
    assert_eq!(line, b"{\"t\":\"bye\"}\n");
    let back: HostMsg = decode(br#"{"t":"shown","seq":3}"#).unwrap();
    assert_eq!(back, HostMsg::Shown { seq: 3 });
}
