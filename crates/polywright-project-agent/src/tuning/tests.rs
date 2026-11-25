//! Code that reads PolyWright's own folder, told apart from a mention.

use super::*;

#[test]
fn the_code_texts_leave_documents_out() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("game.gd"), "x").unwrap();
    std::fs::write(dir.path().join("notes.md"), "y").unwrap();
    assert_eq!(
        code_texts(dir.path()),
        [("game.gd".to_string(), "x".to_string())]
    );
}

#[test]
fn code_that_reads_polywrights_folder_is_a_gap() {
    let texts = [
        (
            "scripts/enemy.gd".to_string(),
            "load(\"asset://.polywright/items/x.yaml\")".to_string(),
        ),
        (
            "scripts/ok.gd".to_string(),
            "# polywright: character/frog.speed".to_string(),
        ),
    ];
    assert_eq!(
        own_folder_reads(&texts, &Roots::of("asset://")),
        [
            "scripts/enemy.gd reads PolyWright's own .polywright/ folder, which the project's code \
          never may: bind the values it needs through a values file or marked constants instead."
        ]
    );
}

#[test]
fn only_a_path_into_polywrights_folder_reads_it_never_a_mention() {
    // Live run 8's slice check `check(".polywright" not in allcode, "no code
    // reads .polywright/")` was flagged as code that reads the folder.
    let read = |text: &str| {
        own_folder_reads(
            &[("src/game.py".to_string(), text.to_string())],
            &Roots::of("asset://"),
        )
    };
    let mentions = [
        "check(\".polywright\" not in allcode, \"no code reads .polywright/\")",
        "assert '.polywright/' not in text, 'never read .polywright/ at run time'",
        "# values come from data/, never .polywright/items/x.yaml",
        "// never open .polywright/kinds at run time",
        "  -- .polywright/panels is PolyWright's",
        "/* .polywright/local */",
        "print(\"PolyWright keeps its state in .polywright\")",
        "x = load(\"data/x.json\") # never .polywright/items",
        "x = load('data/x.json') // never .polywright/items",
        "FORBIDDEN = [\".polywright\", \"secrets\"]",
    ];
    for text in mentions {
        assert!(read(text).is_empty(), "{text}");
    }
    let reads = [
        "load(\"asset://.polywright/items/x.yaml\")",
        "var base := \"asset://.polywright/\"",
        "open(\".polywright/items/hero/frog.yaml\")",
        "fs.readFileSync('.polywright/local/creation.json')",
        "os.path.join(root, \".polywright\", \"items\")",
        "Path(\".polywright\") / \"kinds\"",
        "let path = format!(\"{root}/.polywright/{kind}/{id}.yaml\");",
        "s = \"a \\\" # b\"; open(\".polywright/items/a\")",
    ];
    for text in reads {
        assert_eq!(read(text).len(), 1, "{text}");
    }
}
