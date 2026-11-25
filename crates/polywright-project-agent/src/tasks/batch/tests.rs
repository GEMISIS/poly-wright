//! One dispatch for several items: split, asked about once, each started.

use polywright_backend::tools::DispatchCall;

use super::*;
use crate::tests::kinds::*;

fn asked(target: Option<&str>, targets: &[&str]) -> DispatchCall {
    DispatchCall {
        args: handing("storyboard-artist", &["character/mira"], target),
        targets: targets.iter().map(|text| (*text).to_string()).collect(),
        then: Vec::new(),
    }
}

#[test]
fn a_call_is_one_dispatch_or_one_for_each_target_named_once() {
    let one = each(asked(Some("shot/opening"), &[])).unwrap();
    assert_eq!(one, [asked(Some("shot/opening"), &[]).args]);
    let all = each(asked(
        None,
        &["shot/opening", "shot/second", "shot/opening"],
    ))
    .unwrap();
    let said: Vec<_> = all
        .iter()
        .map(|args| (args.title.as_str(), args.target.as_deref().unwrap()))
        .collect();
    assert_eq!(
        said,
        [
            ("Draw the opening: opening", "shot/opening"),
            ("Draw the opening: second", "shot/second")
        ]
    );
    assert_eq!(all[0].items, ["character/mira"]);
    assert_eq!(
        each(asked(Some("shot/opening"), &["shot/second"])),
        Err(BOTH.to_string())
    );
    assert!(
        each(asked(None, &["shot"]))
            .unwrap_err()
            .contains("kind/id")
    );
}
