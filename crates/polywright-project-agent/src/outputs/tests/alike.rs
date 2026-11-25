//! A picture that lands as a sibling's again ([`crate::outputs::alike`]).

use leviath_core::mime::sha256_hex;

use super::*;

/// The frame a live run kept, the frame that came back as it again, and
/// another frame of the same place.
const PORCH: &[u8] = include_bytes!("../alike/fixtures/porch.png");
const COPY: &[u8] = include_bytes!("../alike/fixtures/porch-copy.png");
const GOODBYE: &[u8] = include_bytes!("../alike/fixtures/porch-goodbye.png");

/// A frame kind that keeps one 96x54 picture, in `frames`.
const FRAME: &str = "id = \"frame\"\nname = \"Frame\"\n[[parts]]\nname = \"picture\"\n\
                     accepts = [\"image/*\"]\ncontract = \"image@1\"\n\
                     spec = { width = 96, height = 54 }\n[layout]\nfolder = \"frames\"\n";

/// The story rig with the frame kind, `frame/porch` with its picture
/// made, and `frame/talk` with none, in the project and the task's copy.
fn frames() -> (Unit, PathBuf) {
    let (unit, dir) = rig();
    let copy = FsStateStore::new(&dir);
    let kind = toml::from_str(FRAME).unwrap();
    unit.rig.store.inner.save_kind(&kind).unwrap();
    let mut porch = item("frame/porch");
    let at = "frames/porch-picture.png";
    porch.parts.push(part("picture", at, "image/png", PORCH));
    std::fs::create_dir_all(dir.join("frames")).unwrap();
    std::fs::write(dir.join(at), PORCH).unwrap();
    for item in [porch, item("frame/talk")] {
        unit.rig.store.inner.save_item(&item).unwrap();
        copy.save_item(&item).unwrap();
    }
    (unit, dir)
}

/// Land `picture` as the run's one file for `frame/talk`, drawn with the
/// items `from` handed: what was checked.
fn land(unit: &Unit, picture: &[u8], from: &[&str]) -> Checked {
    unit.rig.backend.inner.on_run_file(Ok(picture.to_vec()));
    let mut drawn = plan(&[("frame", Some("picture"))], Some("frame/talk"));
    drawn.slot = Some("picture".to_owned());
    drawn.from = from.iter().map(|id| key(id)).collect();
    let mut result = result(vec![output("picture", "talk.png", "image/png")]);
    let kept = unit
        .service
        .keep_outputs(&record(drawn), &TaskStatus::Succeeded, &mut result);
    kept.checked
}

#[test]
fn a_picture_that_is_a_sibling_it_was_handed_again_is_kept_and_found() {
    let (unit, dir) = frames();
    let checked = land(&unit, COPY, &["frame/talk", "frame/porch", "frame/gone"]);
    // It is a picture its part takes: kept, so the user sees it.
    let item = saved(&dir, "frame/talk").unwrap();
    assert_eq!(item.parts.len(), 1);
    let kept = std::fs::read(dir.join(item.parts[0].path.as_str())).unwrap();
    assert_eq!(checked.sound, Vec::new());
    assert_eq!(checked.findings.len(), 1);
    let finding = &checked.findings[0];
    assert_eq!(
        (finding.item.to_string().as_str(), finding.slot.as_str()),
        ("frame/talk", "picture")
    );
    assert_eq!(finding.sha256, Some(sha256_hex(&kept)));
    assert_eq!(finding.file, None);
    assert_eq!(
        finding.errors,
        [crate::outputs::alike::copied(
            &key("frame/talk"),
            "picture",
            &key("frame/porch")
        )]
    );
}

#[test]
fn a_picture_of_its_own_holds_and_only_a_sibling_handed_is_compared() {
    // Another frame of the same porch is a picture of its own.
    let (unit, _) = frames();
    let checked = land(&unit, GOODBYE, &["frame/talk", "frame/porch"]);
    assert_eq!(checked.findings, Vec::new());
    assert_eq!(checked.sound, [(key("frame/talk"), "picture".to_owned())]);
    // The same picture again, drawn by a task that was never shown the
    // other, is not compared with it: nothing shown, nothing copied.
    let (unit, _) = frames();
    let checked = land(&unit, COPY, &["frame/talk", "character/mira"]);
    assert_eq!(checked.findings, Vec::new());
    // A sibling whose picture is gone from the copy is not one either.
    let (unit, dir) = frames();
    std::fs::remove_file(dir.join("frames/porch-picture.png")).unwrap();
    let checked = land(&unit, COPY, &["frame/porch"]);
    assert_eq!(checked.findings, Vec::new());
}
