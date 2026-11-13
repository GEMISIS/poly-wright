//! A part a run handed back as it was fed ([`super::handed_back`]).

use leviath_core::mime::sha256_hex;

use super::*;

/// A level's blank map, as the task was fed it.
const FED: &[u8] = b"{\"width\": 60, \"height\": 20, \"entities\": []}";

/// The map the run wrote in its place.
const WRITTEN: &[u8] = b"{\"width\": 60, \"height\": 20, \"entities\": [{\"at\": [3, 4]}]}";

/// Another level's map, fed to the task to work from.
const REFERENCE: &[u8] = b"{\"width\": 40, \"height\": 10, \"entities\": [{\"at\": [1, 1]}]}";

/// The level kind: a JSON map and many text notes, kept in `levels`.
const LEVEL: &str = "id = \"level\"\nname = \"Level\"\n[[parts]]\nname = \"map\"\n\
                     accepts = [\"application/json\"]\n[[parts]]\nname = \"notes\"\n\
                     accepts = [\"text/plain\"]\nmany = true\n[layout]\nfolder = \"levels\"\n";

/// The story rig with the level kind, and `level/one` fed with its
/// `parts` (slot, path, bytes) in the project and in the task's copy, its
/// files in the workspace as the task was fed them.
fn fed_rig(parts: &[(&str, &str, &[u8])]) -> (Unit, PathBuf) {
    let (unit, dir) = rig();
    let kind = toml::from_str(LEVEL).unwrap();
    unit.rig.store.inner.save_kind(&kind).unwrap();
    feed(&unit, &dir, "level/one", parts);
    (unit, dir)
}

/// Feed the item `id` with `parts` (slot, path, bytes): in the project,
/// in the task's copy at `dir`, and as files in it.
fn feed(unit: &Unit, dir: &Path, id: &str, parts: &[(&str, &str, &[u8])]) {
    let target = key(id);
    let mut item = ItemRecord::new(target.kind, target.id);
    for (slot, path, bytes) in parts {
        let mime = match *slot {
            "map" => "application/json",
            _ => "text/plain",
        };
        item.parts.push(part(slot, path, mime, bytes));
        let at = dir.join(path);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, bytes).unwrap();
    }
    unit.rig.store.inner.save_item(&item).unwrap();
    FsStateStore::new(dir).save_item(&item).unwrap();
}

/// The blank map at its layout path.
const MAP: &str = "levels/one-map.json";

/// A task aimed at `level/one`'s `slot`, which makes `makes`, working
/// from `from`.
fn level_task(slot: &str, makes: &str, from: &[&str]) -> TaskRecord {
    let mut plan = plan(&[("level", Some(slot))], Some("level/one"));
    plan.slot = Some(slot.to_owned());
    plan.makes = vec![makes.to_owned()];
    plan.from = from.iter().map(|id| key(id)).collect();
    record(plan)
}

/// The path a backend writes a copy of `bytes` at, beside `path`:
/// `<stem>-<sha8>.<ext>`.
fn beside(path: &str, bytes: &[u8]) -> String {
    let short: String = sha256_hex(bytes).chars().take(8).collect();
    let (stem, ext) = path.rsplit_once('.').unwrap();
    format!("{stem}-{short}.{ext}")
}

/// What the run handed back: `bytes` written beside `path` in the
/// workspace at `dir`, the way a backend that resolved the name to a part
/// the run was fed hands it back, with `changes` besides the copy.
fn handed_beside(
    unit: &Unit,
    dir: &Path,
    (path, mime, bytes): (&str, &str, &[u8]),
    mut changes: Vec<FileChange>,
) -> RunOutput {
    let copy = beside(path, bytes);
    std::fs::write(dir.join(&copy), bytes).unwrap();
    changes.push(FileChange::Added(copy.clone()));
    unit.rig.lander.set_changes(&task(), changes);
    unit.rig.backend.inner.on_run_file(Ok(bytes.to_vec()));
    let name = path.rsplit('/').next().unwrap();
    RunOutput {
        sha256: Some(sha256_hex(bytes)),
        size: Some(bytes.len() as u64),
        ..output(name, &copy, mime)
    }
}

/// The file the run changed at `path`.
fn changed(path: &str) -> Vec<FileChange> {
    vec![FileChange::Modified(path.to_owned())]
}

/// `id`'s parts in `slot`, as the task's copy records them now: each
/// one's path and hash.
fn parts_of(dir: &Path, id: &str, slot: &str) -> Vec<(String, String)> {
    let item = saved(dir, id).unwrap();
    let parts = item.parts.iter().filter(|part| part.slot == slot);
    let pairs = parts.map(|part| (part.path.as_str().to_owned(), part.blob.sha256.clone()));
    pairs.collect()
}

/// The path and hash of a part of `bytes` at `path`.
fn at(path: &str, bytes: &[u8]) -> (String, String) {
    (path.to_owned(), sha256_hex(bytes))
}

/// Land `outputs` for `task`; its notes and what it kept.
fn kept_for(unit: &Unit, task: &TaskRecord, outputs: Vec<RunOutput>) -> (Vec<String>, Kept) {
    let mut said = result(outputs);
    let kept = unit
        .service
        .keep_outputs(task, &TaskStatus::Succeeded, &mut said);
    (said.notes, kept)
}

/// The items the task staged for placement.
fn staged(unit: &Unit) -> Vec<String> {
    let run = polywright_context::stage::StagedRun::new(&unit.service.project.root, "task_1");
    let records = run.records().unwrap_or_default();
    records.iter().map(|item| item.key().to_string()).collect()
}

#[test]
fn a_part_the_run_rewrote_in_place_lands_as_written_not_as_the_file_it_was_fed() {
    // Live: a level designer wrote a real map over the blank one it was
    // fed, and the backend handed back the blank map, beside it, by its
    // hash. The map the run wrote is what lands.
    let (unit, dir) = fed_rig(&[("map", MAP, FED)]);
    std::fs::write(dir.join(MAP), WRITTEN).unwrap();
    let handed = (MAP, "application/json", FED);
    let copy = RunOutput {
        part: true,
        ..handed_beside(&unit, &dir, handed, changed(MAP))
    };
    let aim = level_task("map", "application/json", &[]);
    let (notes, kept) = kept_for(&unit, &aim, vec![copy.clone()]);
    assert_eq!(notes, Vec::<String>::new());
    assert_eq!(kept.missing, None);
    assert_eq!(parts_of(&dir, "level/one", "map"), [at(MAP, WRITTEN)]);
    assert_eq!(std::fs::read(dir.join(MAP)).unwrap(), WRITTEN);
    assert!(
        !dir.join(&copy.path).exists(),
        "the copy beside never lands"
    );
}

#[test]
fn a_part_handed_back_as_it_was_fed_lands_nothing_and_says_so() {
    let (unit, dir) = fed_rig(&[("map", MAP, FED)]);
    let copy = handed_beside(&unit, &dir, (MAP, "application/json", FED), Vec::new());
    let aim = level_task("map", "application/json", &[]);
    let (notes, kept) = kept_for(&unit, &aim, vec![copy.clone()]);
    let said = "\"one-map.json\" wasn't kept: the agent handed back level/one's map unchanged, \
                a file it was given";
    assert_eq!(notes, [said]);
    assert_eq!(
        kept.missing.as_deref(),
        Some(
            "Nothing landed: the agent handed back level/one's map unchanged, a file it was \
             given, so level/one got no new application/json."
        )
    );
    // Its item was not made anew: not staged, and no "Kept as" line.
    assert!(kept.lines.is_empty(), "{:?}", kept.lines);
    assert_eq!(staged(&unit), Vec::<String>::new());
    assert_eq!(parts_of(&dir, "level/one", "map"), [at(MAP, FED)]);
    assert_eq!(std::fs::read(dir.join(MAP)).unwrap(), FED);
    assert!(
        !dir.join(&copy.path).exists(),
        "the copy beside never lands"
    );
    // Handed back as itself, the part's own file stays where it is.
    let (unit, dir) = fed_rig(&[("map", MAP, FED)]);
    unit.rig.backend.inner.on_run_file(Ok(FED.to_vec()));
    let itself = output("one-map.json", MAP, "application/json");
    let (notes, kept) = kept_for(&unit, &aim, vec![itself]);
    assert_eq!(notes, [said]);
    assert!(kept.missing.is_some());
    assert_eq!(std::fs::read(dir.join(MAP)).unwrap(), FED);
    // A file the run changed and wrote back as it was is unchanged too.
    let (unit, dir) = fed_rig(&[("map", MAP, FED)]);
    let copy = handed_beside(&unit, &dir, (MAP, "application/json", FED), changed(MAP));
    let (notes, _) = kept_for(&unit, &aim, vec![copy]);
    assert_eq!(notes, [said]);
}

#[test]
fn a_part_handed_back_by_its_own_name_after_the_run_rewrote_it_lands_what_it_wrote() {
    let (unit, dir) = fed_rig(&[("map", MAP, FED)]);
    std::fs::write(dir.join(MAP), WRITTEN).unwrap();
    unit.rig.lander.set_changes(&task(), changed(MAP));
    unit.rig.backend.inner.on_run_file(Ok(FED.to_vec()));
    let itself = output("one-map.json", MAP, "application/json");
    let aim = level_task("map", "application/json", &[]);
    let (notes, kept) = kept_for(&unit, &aim, vec![itself]);
    assert_eq!(notes, Vec::<String>::new());
    assert_eq!(kept.missing, None);
    assert_eq!(parts_of(&dir, "level/one", "map"), [at(MAP, WRITTEN)]);
    assert_eq!(std::fs::read(dir.join(MAP)).unwrap(), WRITTEN);
}

#[test]
fn an_output_that_differs_from_the_part_it_was_fed_lands_as_ever() {
    let (unit, dir) = fed_rig(&[("map", MAP, FED)]);
    let made = handed_beside(&unit, &dir, (MAP, "application/json", WRITTEN), Vec::new());
    let aim = level_task("map", "application/json", &[]);
    let (notes, kept) = kept_for(&unit, &aim, vec![made.clone()]);
    assert_eq!(notes, Vec::<String>::new());
    assert_eq!(kept.missing, None);
    assert_eq!(parts_of(&dir, "level/one", "map"), [at(MAP, WRITTEN)]);
    assert_eq!(std::fs::read(dir.join(MAP)).unwrap(), WRITTEN);
    assert!(!dir.join(&made.path).exists(), "moved to its slot's path");
}

#[test]
fn in_a_slot_that_holds_many_a_part_handed_back_is_the_one_it_equals() {
    // Two text notes fed; the run rewrote the second in place and handed
    // back what it was fed. The second is replaced where it is, the first
    // stays, and nothing is added.
    let first: &[u8] = b"Start on the left.\n";
    let second: &[u8] = b"A pit in the middle.\n";
    let rewritten: &[u8] = b"Two pits in the middle, a ledge above.\n";
    let (one, two) = ("levels/one-notes-1.txt", "levels/one-notes-2.txt");
    let aim = level_task("notes", "text/plain", &[]);
    let (unit, dir) = fed_rig(&[("notes", one, first), ("notes", two, second)]);
    std::fs::write(dir.join(two), rewritten).unwrap();
    let copy = handed_beside(&unit, &dir, (two, "text/plain", second), changed(two));
    assert_eq!(keep(&unit, &aim, vec![copy.clone()]), Vec::<String>::new());
    let notes = parts_of(&dir, "level/one", "notes");
    assert_eq!(notes, [at(one, first), at(two, rewritten)]);
    assert_eq!(std::fs::read(dir.join(two)).unwrap(), rewritten);
    assert!(!dir.join(&copy.path).exists());
    // Two fed notes alike: the one the run rewrote is the one handed back.
    let (unit, dir) = fed_rig(&[("notes", one, second), ("notes", two, second)]);
    std::fs::write(dir.join(two), rewritten).unwrap();
    let copy = handed_beside(&unit, &dir, (two, "text/plain", second), changed(two));
    assert_eq!(keep(&unit, &aim, vec![copy]), Vec::<String>::new());
    let notes = parts_of(&dir, "level/one", "notes");
    assert_eq!(notes, [at(one, second), at(two, rewritten)]);
}

#[test]
fn a_part_rewritten_in_place_and_handed_back_honestly_lands_at_its_own_path() {
    // Adopted at paths the layout would not give: the map lands there, no
    // second copy at the layout's path; the note replaces its part, no
    // numbered file beside it.
    let (adopted, note) = ("maps/first.json", "docs/start.txt");
    let (unit, dir) = fed_rig(&[("map", adopted, FED), ("notes", note, b"Start.\n")]);
    std::fs::write(dir.join(adopted), WRITTEN).unwrap();
    unit.rig.lander.set_changes(&task(), changed(adopted));
    unit.rig.backend.inner.on_run_file(Ok(WRITTEN.to_vec()));
    let honest = output("first.json", adopted, "application/json");
    let aim = level_task("map", "application/json", &[]);
    assert_eq!(keep(&unit, &aim, vec![honest]), Vec::<String>::new());
    assert_eq!(parts_of(&dir, "level/one", "map"), [at(adopted, WRITTEN)]);
    assert!(!dir.join(MAP).exists(), "no second copy");
    let (unit, dir) = fed_rig(&[("map", adopted, FED), ("notes", note, b"Start.\n")]);
    let rewritten: &[u8] = b"Start on the left, by the door.\n";
    std::fs::write(dir.join(note), rewritten).unwrap();
    unit.rig.lander.set_changes(&task(), changed(note));
    unit.rig.backend.inner.on_run_file(Ok(rewritten.to_vec()));
    let honest = output("start.txt", note, "text/plain");
    let aim = level_task("notes", "text/plain", &[]);
    assert_eq!(keep(&unit, &aim, vec![honest]), Vec::<String>::new());
    assert_eq!(parts_of(&dir, "level/one", "notes"), [at(note, rewritten)]);
    assert!(
        !dir.join("levels/one-notes-1.txt").exists(),
        "no numbered file"
    );
}

#[test]
fn a_part_renamed_and_handed_back_lands_nothing_and_goes_back_to_its_path() {
    let (unit, dir) = fed_rig(&[("map", MAP, FED)]);
    let renamed = "levels/world-1.json";
    std::fs::rename(dir.join(MAP), dir.join(renamed)).unwrap();
    unit.rig.lander.set_changes(
        &task(),
        vec![
            FileChange::Deleted(MAP.to_owned()),
            FileChange::Added(renamed.to_owned()),
        ],
    );
    unit.rig.backend.inner.on_run_file(Ok(FED.to_vec()));
    let handed = output("world-1.json", renamed, "application/json");
    let aim = level_task("map", "application/json", &[]);
    let (notes, kept) = kept_for(&unit, &aim, vec![handed]);
    assert_eq!(
        notes,
        [
            "\"world-1.json\" wasn't kept: the agent handed back level/one's map unchanged, a \
          file it was given"
        ]
    );
    assert!(kept.missing.is_some());
    assert_eq!(
        std::fs::read(dir.join(MAP)).unwrap(),
        FED,
        "back at its path"
    );
    assert!(!dir.join(renamed).exists());
}

#[test]
fn a_part_fed_from_another_item_handed_back_beside_the_run_s_file_lands_that_file() {
    // Fed level/two's map to work from, the run drew level/one's at a
    // file of its own, and the backend handed back the reference beside it.
    let (unit, dir) = fed_rig(&[("map", MAP, FED)]);
    let two = "levels/two-map.json";
    feed(&unit, &dir, "level/two", &[("map", two, REFERENCE)]);
    let drawn = "drafts/map.json";
    std::fs::create_dir_all(dir.join("drafts")).unwrap();
    std::fs::write(dir.join(drawn), WRITTEN).unwrap();
    let added = vec![FileChange::Added(drawn.to_owned())];
    let copy = handed_beside(&unit, &dir, (drawn, "application/json", REFERENCE), added);
    let aim = level_task("map", "application/json", &["level/two"]);
    let (notes, kept) = kept_for(&unit, &aim, vec![copy.clone()]);
    assert_eq!(notes, Vec::<String>::new());
    assert_eq!(kept.missing, None);
    assert_eq!(parts_of(&dir, "level/one", "map"), [at(MAP, WRITTEN)]);
    assert_eq!(std::fs::read(dir.join(MAP)).unwrap(), WRITTEN);
    assert!(!dir.join(drawn).exists(), "moved");
    assert!(
        !dir.join(&copy.path).exists(),
        "the copy beside never lands"
    );
    assert_eq!(parts_of(&dir, "level/two", "map"), [at(two, REFERENCE)]);
    assert_eq!(std::fs::read(dir.join(two)).unwrap(), REFERENCE);
    assert_eq!(staged(&unit), ["level/one"]);
}

#[test]
fn a_part_fed_from_another_item_handed_back_with_nothing_written_is_refused_naming_it() {
    let (unit, dir) = fed_rig(&[("map", MAP, FED)]);
    let two = "levels/two-map.json";
    feed(&unit, &dir, "level/two", &[("map", two, REFERENCE)]);
    let drawn = "drafts/map.json";
    std::fs::create_dir_all(dir.join("drafts")).unwrap();
    let copy = handed_beside(
        &unit,
        &dir,
        (drawn, "application/json", REFERENCE),
        Vec::new(),
    );
    let aim = level_task("map", "application/json", &["level/two"]);
    let (notes, kept) = kept_for(&unit, &aim, vec![copy.clone()]);
    assert_eq!(
        notes,
        [
            "\"map.json\" wasn't kept: the agent handed back level/two's map unchanged, a file it \
          was given"
        ]
    );
    assert!(kept.missing.is_some());
    assert_eq!(staged(&unit), Vec::<String>::new());
    assert!(!dir.join(&copy.path).exists(), "a spare copy");
    assert_eq!(std::fs::read(dir.join(two)).unwrap(), REFERENCE);
    // The reference's file changed by the run, the copy is the last of its
    // bytes: it stays, and never goes over what the run wrote there.
    let (unit, dir) = fed_rig(&[("map", MAP, FED)]);
    feed(&unit, &dir, "level/two", &[("map", two, REFERENCE)]);
    std::fs::write(dir.join(two), WRITTEN).unwrap();
    std::fs::create_dir_all(dir.join("drafts")).unwrap();
    let handed = (drawn, "application/json", REFERENCE);
    let copy = handed_beside(&unit, &dir, handed, changed(two));
    let (notes, _) = kept_for(&unit, &aim, vec![copy.clone()]);
    assert!(notes[0].contains("level/two's map unchanged"), "{notes:?}");
    assert_eq!(std::fs::read(dir.join(two)).unwrap(), WRITTEN);
    assert_eq!(std::fs::read(dir.join(&copy.path)).unwrap(), REFERENCE);
}

#[test]
fn a_file_at_the_beside_path_the_run_neither_added_nor_changed_is_not_taken_as_written() {
    let (unit, dir) = fed_rig(&[("map", MAP, FED)]);
    feed(
        &unit,
        &dir,
        "level/two",
        &[("map", "levels/two-map.json", REFERENCE)],
    );
    let drawn = "drafts/map.json";
    std::fs::create_dir_all(dir.join("drafts")).unwrap();
    std::fs::write(dir.join(drawn), WRITTEN).unwrap();
    let copy = handed_beside(
        &unit,
        &dir,
        (drawn, "application/json", REFERENCE),
        Vec::new(),
    );
    let aim = level_task("map", "application/json", &["level/two"]);
    let (notes, _) = kept_for(&unit, &aim, vec![copy]);
    assert!(
        notes[0].contains("handed back level/two's map unchanged"),
        "{notes:?}"
    );
    assert_eq!(parts_of(&dir, "level/one", "map"), [at(MAP, FED)]);
    assert_eq!(
        std::fs::read(dir.join(drawn)).unwrap(),
        WRITTEN,
        "left as it was"
    );
}

#[test]
fn two_outputs_that_come_to_one_written_file_land_it_once() {
    let first: &[u8] = b"Start on the left.\n";
    let rewritten: &[u8] = b"Start on the right.\n";
    let note = "levels/one-notes-1.txt";
    let (unit, dir) = fed_rig(&[("notes", note, first)]);
    std::fs::write(dir.join(note), rewritten).unwrap();
    // The run names the note it rewrote, and the backend hands back the
    // note it was given beside it too.
    unit.rig.backend.inner.on_run_file(Ok(rewritten.to_vec()));
    let honest = output("one-notes-1.txt", note, "text/plain");
    let copy = handed_beside(&unit, &dir, (note, "text/plain", first), changed(note));
    let mut aim = level_task("notes", "text/plain", &[]);
    let plan = aim.landing.as_mut().unwrap().items.as_mut().unwrap();
    plan.count = Some(2);
    let notes = keep(&unit, &aim, vec![honest, copy.clone()]);
    let short = "Short: 1 of the 2 files asked for level/one's notes were made. Ask for the \
                 rest again, one piece a file.";
    assert_eq!(notes, [short]);
    assert_eq!(parts_of(&dir, "level/one", "notes"), [at(note, rewritten)]);
    assert!(!dir.join(&copy.path).exists(), "the second's copy goes");
}

#[test]
fn a_file_the_run_added_and_its_copy_beside_land_once_in_either_order() {
    let drawn = "drafts/map.json";
    for honest_first in [true, false] {
        let (unit, dir) = fed_rig(&[("map", MAP, FED)]);
        std::fs::create_dir_all(dir.join("drafts")).unwrap();
        std::fs::write(dir.join(drawn), WRITTEN).unwrap();
        let added = vec![FileChange::Added(drawn.to_owned())];
        let honest = output("map.json", drawn, "application/json");
        let mut outputs = vec![honest.clone()];
        match honest_first {
            true => {
                unit.rig.backend.inner.on_run_file(Ok(WRITTEN.to_vec()));
                let handed = (drawn, "application/json", FED);
                outputs.push(handed_beside(&unit, &dir, handed, added));
            }
            false => {
                let handed = (drawn, "application/json", FED);
                outputs.insert(0, handed_beside(&unit, &dir, handed, added));
                unit.rig.backend.inner.on_run_file(Ok(WRITTEN.to_vec()));
            }
        }
        let aim = level_task("map", "application/json", &[]);
        let (notes, kept) = kept_for(&unit, &aim, outputs.clone());
        assert_eq!(notes, Vec::<String>::new(), "honest first: {honest_first}");
        assert_eq!(kept.missing, None);
        assert_eq!(parts_of(&dir, "level/one", "map"), [at(MAP, WRITTEN)]);
        assert_eq!(std::fs::read(dir.join(MAP)).unwrap(), WRITTEN);
        for output in &outputs {
            assert!(!dir.join(&output.path).exists(), "{}", output.path);
        }
    }
}

#[test]
fn a_part_the_run_edited_of_an_item_it_works_from_stays_where_it_is() {
    // Aimed at level/two, working from level/one: the run edits level/one's
    // map in place, and the backend hands back the map it was given beside
    // it. What the run wrote lands for level/two as a copy; level/one's
    // file stays, with the run's bytes.
    let (unit, dir) = fed_rig(&[("map", MAP, FED)]);
    feed(&unit, &dir, "level/two", &[]);
    std::fs::write(dir.join(MAP), WRITTEN).unwrap();
    let handed = (MAP, "application/json", FED);
    let copy = handed_beside(&unit, &dir, handed, changed(MAP));
    let mut plan = plan(&[("level", Some("map"))], Some("level/two"));
    plan.slot = Some("map".to_owned());
    plan.from = vec![key("level/one")];
    let (notes, kept) = kept_for(&unit, &record(plan), vec![copy.clone()]);
    assert_eq!(notes, Vec::<String>::new());
    assert_eq!(kept.missing, None);
    let two = "levels/two-map.json";
    assert_eq!(parts_of(&dir, "level/two", "map"), [at(two, WRITTEN)]);
    assert_eq!(std::fs::read(dir.join(MAP)).unwrap(), WRITTEN, "stays");
    assert_eq!(parts_of(&dir, "level/one", "map"), [at(MAP, FED)]);
    assert!(!dir.join(&copy.path).exists());
}

#[test]
fn a_copy_the_run_made_of_another_item_s_part_on_purpose_lands_as_made() {
    // "Start level two from level one's map": the run copies the map to
    // level two's file and names it.
    let (unit, dir) = fed_rig(&[("map", MAP, FED)]);
    let two = "levels/two-map.json";
    std::fs::write(dir.join(two), FED).unwrap();
    let added = vec![FileChange::Added(two.to_owned())];
    unit.rig.lander.set_changes(&task(), added);
    unit.rig.backend.inner.on_run_file(Ok(FED.to_vec()));
    let mut plan = plan(&[("level", Some("map"))], Some("level/two"));
    plan.slot = Some("map".to_owned());
    plan.from = vec![key("level/one")];
    plan.makes = vec!["application/json".to_owned()];
    let made = vec![output("two-map.json", two, "application/json")];
    let (notes, kept) = kept_for(&unit, &record(plan), made);
    assert_eq!(notes, Vec::<String>::new());
    assert_eq!(kept.missing, None);
    assert_eq!(parts_of(&dir, "level/two", "map"), [at(two, FED)]);
    assert_eq!(std::fs::read(dir.join(two)).unwrap(), FED);
    assert_eq!(
        std::fs::read(dir.join(MAP)).unwrap(),
        FED,
        "level/one untouched"
    );
    assert_eq!(parts_of(&dir, "level/one", "map"), [at(MAP, FED)]);
}

#[test]
fn a_rewritten_part_that_breaks_its_contract_leaves_no_copy_beside() {
    let (unit, dir) = rig();
    let text = "id = \"chart\"\nname = \"Chart\"\n[[parts]]\nname = \"beats\"\n\
                accepts = [\"application/json\"]\ncontract = \"data@1\"\n\
                spec = { schema = { type = \"object\", required = [\"beats\"] } }\n\
                [layout]\nfolder = \"charts\"\n";
    let chart = toml::from_str(text).unwrap();
    unit.rig.store.inner.save_kind(&chart).unwrap();
    let path = "charts/one-beats.json";
    let given: &[u8] = b"{\"beats\": []}";
    let target = key("chart/one");
    let mut one = ItemRecord::new(target.kind, target.id);
    one.parts
        .push(part("beats", path, "application/json", given));
    std::fs::create_dir_all(dir.join("charts")).unwrap();
    std::fs::write(dir.join(path), b"{}").unwrap();
    FsStateStore::new(&dir).save_item(&one).unwrap();
    let copy = handed_beside(
        &unit,
        &dir,
        (path, "application/json", given),
        changed(path),
    );
    let mut plan = plan(&[("chart", Some("beats"))], Some("chart/one"));
    plan.slot = Some("beats".to_owned());
    let notes = keep(&unit, &record(plan), vec![copy.clone()]);
    assert!(
        notes
            .iter()
            .any(|note| note.contains("breaks its contract")),
        "{notes:?}"
    );
    assert!(!dir.join(&copy.path).exists(), "the copy goes");
}

#[test]
fn a_file_the_run_wrote_that_cannot_be_read_is_refused_saying_so() {
    let (unit, dir) = fed_rig(&[("map", MAP, FED)]);
    let drawn = "drafts/map.json";
    std::fs::create_dir_all(dir.join(drawn)).unwrap();
    let added = vec![FileChange::Added(drawn.to_owned())];
    let handed = (drawn, "application/json", FED);
    let copy = handed_beside(&unit, &dir, handed, added);
    let aim = level_task("map", "application/json", &[]);
    let (notes, _) = kept_for(&unit, &aim, vec![copy]);
    let said = "\"map.json\" wasn't kept: PolyWright couldn't read drafts/map.json: ";
    assert!(notes[0].starts_with(said), "{notes:?}");
    assert_eq!(parts_of(&dir, "level/one", "map"), [at(MAP, FED)]);
}

#[test]
fn what_the_task_was_given_that_cannot_be_read_lands_nothing_and_says_so() {
    let (unit, dir) = fed_rig(&[("map", MAP, FED)]);
    let records = dir.join(".polywright/items/level");
    for record in std::fs::read_dir(&records).unwrap() {
        std::fs::write(record.unwrap().path(), "not: [yaml").unwrap();
    }
    std::fs::write(dir.join(MAP), WRITTEN).unwrap();
    let copy = handed_beside(&unit, &dir, (MAP, "application/json", FED), changed(MAP));
    let aim = level_task("map", "application/json", &[]);
    let (notes, kept) = kept_for(&unit, &aim, vec![copy.clone()]);
    let said = "PolyWright couldn't read what the task was given: level/one: ";
    assert!(notes[0].starts_with(said), "{notes:?}");
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(kept.lines.is_empty());
    assert_eq!(staged(&unit), Vec::<String>::new());
    assert_eq!(std::fs::read(dir.join(MAP)).unwrap(), WRITTEN);
}

#[test]
fn a_part_joined_again_with_the_bytes_it_has_lands() {
    let (unit, dir) = hop_rig();
    let bytes = crate::tests::wrong_files::wav(60.0);
    let copy = FsStateStore::new(&dir);
    let mut one = copy.load_item(&key("level/one")).unwrap().unwrap();
    one.parts.retain(|part| part.slot != "music");
    one.parts
        .push(part("music", "levels/one-music.wav", "audio/wav", &bytes));
    copy.save_item(&one).unwrap();
    joined_file(&dir, "level/one", "music.wav", &bytes);
    let mut plan = plan(&[("level", Some("music"))], Some("level/one"));
    plan.slot = Some("music".to_owned());
    plan.makes = vec!["audio/*".to_owned()];
    let (notes, kept) = kept_for(&unit, &record(plan), Vec::new());
    assert_eq!(kept.missing, None, "{notes:?}");
    let line = "Kept as level/one: its music, joined from segments.".to_owned();
    assert!(kept.lines.contains(&line), "{:?}", kept.lines);
}

#[test]
fn a_joined_part_that_cannot_be_kept_says_why() {
    let (unit, dir) = hop_rig();
    joined_file(&dir, "level/one", "music.wav", b"not a sound");
    let mut plan = plan(&[("level", Some("music"))], Some("level/one"));
    plan.slot = Some("music".to_owned());
    let (notes, _) = kept_for(&unit, &record(plan), Vec::new());
    let why = notes
        .iter()
        .find(|note| note.starts_with("level/one's joined music"));
    assert!(why.is_some_and(|why| why.len() > "level/one's joined music wasn't kept: ".len()));
}

#[test]
fn a_new_item_whose_file_breaks_its_contract_is_still_staged_for_its_repair() {
    let (unit, _) = rig();
    let text = "id = \"sprite\"\nname = \"Sprite\"\n[[parts]]\nname = \"frame\"\n\
                accepts = [\"application/json\"]\ncontract = \"data@1\"\n\
                spec = { schema = { type = \"object\", required = [\"beats\"] } }\n";
    let kind = toml::from_str(text).unwrap();
    unit.rig.store.inner.save_kind(&kind).unwrap();
    unit.rig.backend.inner.on_run_file(Ok(b"{}".to_vec()));
    let mut wrote = plan(&[("sprite", None)], None);
    wrote.makes = vec!["application/json".to_owned()];
    let beats = vec![output("beats", "b.json", "application/json")];
    let (_, kept) = kept_for(&unit, &record(wrote), beats);
    let found: Vec<String> = kept
        .checked
        .findings
        .iter()
        .map(|f| f.item.to_string())
        .collect();
    assert_eq!(found, ["sprite/beats"]);
    assert_eq!(staged(&unit), ["sprite/beats"]);
}

#[test]
fn a_part_whose_type_changed_in_place_lands_at_its_type_s_path() {
    let (unit, dir) = rig();
    let old = "art/shots/opening-frame.png";
    let copy = FsStateStore::new(&dir);
    let mut opening = copy.load_item(&key("shot/opening")).unwrap().unwrap();
    opening.parts = vec![part("frame", old, "image/png", PNG)];
    copy.save_item(&opening).unwrap();
    let mut jpeg = std::io::Cursor::new(Vec::new());
    let picture = image::DynamicImage::new_rgb8(2, 1);
    picture
        .write_to(&mut jpeg, image::ImageFormat::Jpeg)
        .unwrap();
    let jpeg = jpeg.into_inner();
    std::fs::create_dir_all(dir.join("art/shots")).unwrap();
    std::fs::write(dir.join(old), &jpeg).unwrap();
    unit.rig.lander.set_changes(&task(), changed(old));
    unit.rig.backend.inner.on_run_file(Ok(jpeg.clone()));
    let mut frame = plan(&[("shot", Some("frame"))], Some("shot/opening"));
    frame.slot = Some("frame".to_owned());
    let notes = keep(
        &unit,
        &record(frame),
        vec![output("frame", old, "image/jpeg")],
    );
    assert_eq!(notes, Vec::<String>::new());
    let item = saved(&dir, "shot/opening").unwrap();
    let frames: Vec<&str> = item.parts.iter().map(|part| part.path.as_str()).collect();
    assert_eq!(frames.len(), 1, "{frames:?}");
    assert!(
        frames[0].starts_with("art/shots/opening-frame.jp"),
        "{frames:?}"
    );
    assert_eq!(std::fs::read(dir.join(frames[0])).unwrap(), jpeg);
    assert!(!dir.join(old).exists(), "the old file goes");
}

#[test]
fn one_part_handed_back_unchanged_and_one_file_refused_say_the_general_words() {
    let (unit, dir) = fed_rig(&[("map", MAP, FED)]);
    let copy = handed_beside(&unit, &dir, (MAP, "application/json", FED), Vec::new());
    let readme = output("readme", "readme.md", "text/markdown");
    let aim = level_task("map", "application/json", &[]);
    let (notes, kept) = kept_for(&unit, &aim, vec![copy, readme]);
    assert_eq!(
        kept.missing.as_deref(),
        Some(
            "Nothing landed: none of the 2 files the run handed back was kept for level/one, \
             which takes application/json. The task's notes say why."
        )
    );
    assert_eq!(notes.len(), 2, "{notes:?}");
    assert!(notes[0].contains("unchanged"), "{notes:?}");
    assert!(notes[1].contains("readme"), "{notes:?}");
}
