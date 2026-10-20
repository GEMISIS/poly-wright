use polywright_testkit::TempProject;

use super::*;

#[test]
fn an_always_allow_is_remembered_per_panel_and_template() {
    let temp = TempProject::named("t");
    let approvals = Approvals::new(temp.path());
    let (one, two) = (ContentHash(1), ContentHash(2));
    assert!(!approvals.remembered("tests", one));
    approvals.remember("tests", one).unwrap();
    approvals.remember("tests", one).unwrap();
    approvals.remember("deploy", two).unwrap();
    assert!(approvals.remembered("tests", one));
    assert!(
        !approvals.remembered("tests", two),
        "an edited command asks again"
    );
    assert!(!approvals.remembered("other", one));
    let again = Approvals::new(temp.path());
    assert!(again.remembered("deploy", two), "kept on disk");
    let text = std::fs::read_to_string(temp.path().join(".polywright").join(APPROVALS_FILE));
    assert!(text.unwrap().contains("0000000000000001"));
}

#[test]
fn a_broken_file_remembers_nothing_and_a_failed_write_says_so() {
    let temp = TempProject::named("t").with_file(".polywright/local/pipeui/approvals.json", "{");
    let approvals = Approvals::new(temp.path());
    assert!(!approvals.remembered("tests", ContentHash(1)));
    let blocked = TempProject::named("b").with_file(".polywright/local/pipeui", "a file");
    let error = Approvals::new(blocked.path())
        .remember("tests", ContentHash(1))
        .unwrap_err();
    assert!(!error.message.is_empty());
}
