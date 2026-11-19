//! Northstar's model, as the panels' scenes see it: brand assets with
//! pictures, a slime sprite and its frames, a tile set and a level, sounds, a
//! video, a 3D model, notes and a diagram, a long issue list, daily
//! metrics, a cast of characters, docs pages, an agent and a command.

use serde_json::json;

use crate::art;
use crate::model::Model;

/// The project's kinds, as `.polywright/kinds/` holds them.
pub const KINDS: &[&str] = &[
    r#"
id: brand_asset
name: Brand asset
identity: [title]
fields:
  type: object
  required: [title, type]
  properties:
    title: { type: string }
    type: { enum: [logo, photo, icon, pattern] }
    rights_notes: { type: string }
    tags: { type: array, items: { enum: [web, print, social] } }
    approved: { type: boolean }
    priority: { type: integer, minimum: 0, maximum: 10 }
parts:
  - { name: content, accepts: ["image/*"] }
"#,
    r#"
id: sprite
name: Sprite
fields:
  type: object
  properties:
    name: { type: string }
    description: { type: string }
parts:
  - name: sprite
    accepts: ["image/*", "application/json"]
    many: false
    description: "The animated sprite: its index and one sheet."
    contract: "sprite_animation@1"
    spec:
      alpha: true
      facing: right
      fps: 8
      frame_size: "32x32"
      pixel_art: true
      states:
        - { name: bounce, frames: 4, loop: true }
"#,
    r#"
id: tile-set
name: Tile set
fields: { type: object, properties: { name: { type: string } } }
parts:
  - name: sheet
    accepts: ["image/*"]
    contract: tile_sheet@1
    spec:
      tile_size: 16
      columns: 4
      tiles:
        - { name: grass, shape: fill }
        - { name: sand, shape: fill }
        - { name: water, shape: fill }
        - { name: stone, shape: fill }
"#,
    r#"
id: level
name: Level
fields:
  type: object
  properties:
    title: { type: string }
    grid: { type: array }
refs:
  - { name: tiles, kind: tile-set }
"#,
    r#"
id: sound
name: Sound
fields:
  type: object
  properties:
    title: { type: string }
    mood: { enum: [calm, tense, bright] }
parts:
  - { name: content, accepts: ["audio/*"] }
"#,
    r#"
id: cue
name: Cue
fields:
  type: object
  properties:
    title: { type: string }
    lane: { type: string }
    start_ms: { type: integer }
    duration_ms: { type: integer }
"#,
    r#"
id: video
name: Video
fields: { type: object, properties: { title: { type: string } } }
parts:
  - { name: content, accepts: ["video/*"] }
"#,
    r#"
id: mesh
name: 3D model
fields: { type: object, properties: { title: { type: string } } }
parts:
  - { name: content, accepts: ["model/*"] }
"#,
    r#"
id: note
name: Note
fields:
  type: object
  properties:
    title: { type: string }
    body: { type: string }
"#,
    r#"
id: issue
name: Issue
fields:
  type: object
  required: [title]
  properties:
    title: { type: string }
    status: { enum: [todo, doing, done] }
    owner: { type: string }
    points: { type: integer, minimum: 0 }
"#,
    r#"
id: download
name: Download
identity: [name]
fields:
  type: object
  properties:
    name: { type: string }
    size: { type: integer, format: "unit:bytes" }
parts:
  - { name: file, accepts: ["*/*"] }
"#,
    r#"
id: metric
name: Metric
fields:
  type: object
  properties:
    day: { type: string }
    visits: { type: integer }
    signups: { type: integer }
"#,
    r#"
id: character
name: Character
identity: [name]
fields:
  type: object
  properties:
    name: { type: string }
    role: { type: string }
refs:
  - { name: friends, kind: character, many: true }
  - { name: rival, kind: character }
"#,
    r#"
id: page
name: Docs page
fields:
  type: object
  properties:
    title: { type: string }
    path: { type: string }
"#,
    r#"
id: playtest
name: Playtest
fields:
  type: object
  properties:
    title: { type: string }
    tester: { type: string }
    verdict: { enum: [fun, confusing, broken] }
"#,
    r#"
id: report
name: Report
policy: derived
fields:
  type: object
  properties:
    title: { type: string }
    body: { type: string }
"#,
];

/// Northstar's model, every item in it.
pub fn model() -> Model {
    let m = Model::new(KINDS);
    brand(&m);
    sprite(&m);
    level(&m);
    sound(&m);
    misc(&m);
    issues(&m, 42);
    downloads(&m);
    metrics(&m);
    cast(&m);
    pages(&m);
    m
}

/// Three brand assets: the photo and the logo have pictures, the icon not
/// yet.
pub fn brand(m: &Model) {
    m.create(
        "brand_asset",
        "honolulu-shoreline",
        json!({"title": "Honolulu shoreline reference", "type": "photo",
               "rights_notes": "Licensed from Kai Photo Co. for web and print through 2027.",
               "tags": ["web", "print"], "approved": true, "priority": 7}),
    );
    m.asset(
        "brand_asset/honolulu-shoreline",
        "content",
        "brand/honolulu.png",
        &art::png(&art::shoreline(480, 300)),
    );
    m.create(
        "brand_asset",
        "primary-logo",
        json!({"title": "Primary logo", "type": "logo",
               "rights_notes": "Ours.", "tags": ["web", "print", "social"], "approved": true, "priority": 10}),
    );
    m.asset(
        "brand_asset/primary-logo",
        "content",
        "brand/logo.png",
        &art::png(&art::logo(256)),
    );
    m.create(
        "brand_asset",
        "app-icon",
        json!({"title": "App icon", "type": "icon", "rights_notes": "Ours.", "tags": ["web"],
               "approved": false, "priority": 5}),
    );
    m.agent(
        "brand-asset-maker",
        "Brand Asset Maker",
        "Makes a brand asset from a request, in the brand's look.",
    );
}

/// The slime: one bounce of four frames, as an animated sprite is kept
/// (its JSON index, its key pose and the sheet the index names, one row of
/// 32 x 32 frames, in that order).
pub fn sprite(m: &Model) {
    let index = json!({
        "frame_size": "32x32", "fps": 8, "storage": "sheet", "sheet": "slime-sheet.png", "key": "slime-key.png",
        "states": [{"name": "bounce", "loop": true,
                    "frames": [{"x": 0, "y": 0}, {"x": 32, "y": 0}, {"x": 64, "y": 0}, {"x": 96, "y": 0}]}]
    });
    m.sprite(
        "slime",
        json!({"name": "Slime", "description": "A slime that bounces in place."}),
        vec![
            ("sprites/slime.json", index.to_string().into_bytes()),
            ("sprites/slime-key.png", art::png(&art::slime(0))),
            (
                "sprites/slime-sheet.png",
                art::png(&art::sheet(4, art::slime)),
            ),
        ],
    );
}

/// Sprites whose pictures are damaged, for the scenes about a picture that
/// can't be loaded (not in every scene's model): a sheet that is a PNG in
/// name only, and a sprite kept as four files, one of them damaged.
pub fn damaged(m: &Model) {
    let broken = json!({
        "frame_size": "32x32", "fps": 8, "storage": "sheet", "sheet": "ghost-sheet.png",
        "states": [{"name": "bounce", "loop": true, "frames": [{"x": 0, "y": 0}, {"x": 32, "y": 0}, {"x": 64, "y": 0}, {"x": 96, "y": 0}]}]
    });
    m.sprite(
        "ghost",
        json!({"name": "Ghost", "description": "A sprite whose sheet is damaged."}),
        vec![
            ("sprites/ghost.json", broken.to_string().into_bytes()),
            ("sprites/ghost-sheet.png", torn_png()),
        ],
    );
    let frames: Vec<_> = (0..4)
        .map(|n| json!({"file": format!("walker-{n}.png")}))
        .collect();
    let kept = json!({
        "frame_size": "32x32", "fps": 8, "storage": "frames",
        "states": [{"name": "bounce", "loop": true, "frames": frames}]
    });
    let mut files = vec![("sprites/walker.json", kept.to_string().into_bytes())];
    let names = [
        "sprites/walker-0.png",
        "sprites/walker-1.png",
        "sprites/walker-2.png",
        "sprites/walker-3.png",
    ];
    for (n, name) in names.into_iter().enumerate() {
        let bytes = match n {
            2 => torn_png(),
            _ => art::png(&art::slime(n as u32)),
        };
        files.push((name, bytes));
    }
    m.sprite(
        "walker",
        json!({"name": "Walker", "description": "Four frames kept as files, one damaged."}),
        files,
    );
}

/// A file that starts as a PNG and is cut short: it is a picture that
/// won't decode.
fn torn_png() -> Vec<u8> {
    let mut bytes = art::png(&art::slime(0));
    bytes.truncate(40);
    bytes
}

/// Level 1: a beach, 12 by 8 cells of grass, sand, water and stone, its
/// cells naming the tiles of the beach tile set's one sheet.
pub fn level(m: &Model) {
    let names = ["grass", "sand", "water", "stone"];
    m.create("tile-set", "beach", json!({"name": "Beach"}));
    m.asset(
        "tile-set/beach",
        "sheet",
        "tiles/beach.png",
        &art::png(&art::tile_sheet(&names)),
    );
    let grid: Vec<Vec<serde_json::Value>> = (0..8)
        .map(|row| {
            (0..12)
                .map(|col| {
                    let shore = 7 - row / 2;
                    let cell = if (row == 1 || row == 2) && (col == 3 || col == 4) {
                        3
                    } else if col > shore + 2 {
                        2
                    } else if col > shore {
                        1
                    } else {
                        0
                    };
                    json!(names[cell])
                })
                .collect()
        })
        .collect();
    m.create(
        "level",
        "beach",
        json!({"title": "Level 1: the beach", "grid": grid}),
    );
    m.link("level/beach", "tiles", "tile-set/beach");
}

/// A theme tune, and cues on lanes.
pub fn sound(m: &Model) {
    m.create(
        "sound",
        "theme",
        json!({"title": "Main theme", "mood": "bright"}),
    );
    m.asset("sound/theme", "content", "audio/theme.wav", &art::wav());
    let cues = [
        ("intro", "Music", 0, 1_600),
        ("verse", "Music", 1_600, 2_400),
        ("door", "Effects", 900, 300),
        ("splash", "Effects", 2_600, 700),
        ("line-1", "Voice", 400, 1_200),
        ("line-2", "Voice", 2_200, 1_500),
    ];
    for (id, lane, start, length) in cues {
        m.create(
            "cue",
            id,
            json!({"title": id.replace('-', " "), "lane": lane, "start_ms": start, "duration_ms": length}),
        );
    }
}

/// A trailer, a boat model, notes and a diagram.
pub fn misc(m: &Model) {
    m.create("video", "trailer", json!({"title": "Launch trailer"}));
    m.asset(
        "video/trailer",
        "content",
        "video/trailer.mp4",
        b"\0\0\0\x18ftypmp42",
    );
    m.create("mesh", "boat", json!({"title": "Outrigger canoe"}));
    m.asset("mesh/boat", "content", "models/boat.glb", b"glTF\x02\0\0\0");
    m.create(
        "note",
        "launch-plan",
        json!({"title": "Launch plan", "body": "# Launch plan\n\nNorthstar ships to the **App Store** on *November 14*.\n\n## Before then\n\n- Final brand assets approved\n- Trailer cut to 30 seconds\n- Press kit on the site\n\n> Keep the first-run flow under a minute.\n\nOwners: Sam (build), Ana (brand), Kai (press)."}),
    );
    m.create(
        "note",
        "sync-flow",
        json!({"title": "How sync works", "body": "flowchart LR\n  app[Desktop app] --> store[(Local store)]\n  store --> sync{Sync service}\n  sync --> cloud[Cloud backup]\n  sync --> phone[Phone app]\n  cloud -.-> sync"}),
    );
    m.create(
        "note",
        "broken-flow",
        json!({"title": "Draft diagram", "body": "flowchart LR\n  a[Start] --> b[Middle\n  b --> c"}),
    );
    m.create(
        "report",
        "weekly",
        json!({"title": "Weekly digest", "body": "Made from the issues each Monday; edit the issues instead."}),
    );
    m.create(
        "command",
        "tests",
        json!({"title": "Tests", "argv": ["cargo", "test", "--workspace"], "category": "check",
               "last_status": "passed"}),
    );
}

/// `count` issues, for a long table.
pub fn issues(m: &Model, count: usize) {
    let titles = [
        "Offline editing for every plan",
        "Sign in with a passkey",
        "Share a plan with a link",
        "Keyboard-first quick add",
        "Sync conflicts explained in plain words",
        "Dark mode for the widgets",
        "Export a plan as PDF",
    ];
    let owners = ["Sam", "Ana", "Kai", "Lena"];
    let statuses = ["todo", "doing", "done"];
    for at in 0..count {
        m.create(
            "issue",
            &format!("n{:03}", at + 1),
            json!({
                "title": format!("{} ({})", titles[at % titles.len()], at / titles.len() + 1),
                "status": statuses[at % 3],
                "owner": owners[at % owners.len()],
                "points": (at * 7) % 8 + 1,
            }),
        );
    }
}

/// A few files with their sizes, for a table with a size column. The
/// guide and the changelog have their file (a PDF no view shows, and a
/// text longer than is shown of one); the others' are not made yet.
pub fn downloads(m: &Model) {
    let files = [
        ("northstar-setup.pkg", 48_234_496),
        ("brand-guide.pdf", 2_752_000),
        ("press-kit.zip", 18_874_368),
        ("changelog.txt", 312_000),
        ("roadmap.md", 96_000),
    ];
    for (name, size) in files {
        m.create(
            "download",
            &name.replace('.', "-"),
            json!({"name": name, "size": size}),
        );
    }
    let guide = b"%PDF-1.4\n% Northstar brand guide\n";
    m.asset(
        "download/brand-guide-pdf",
        "file",
        "downloads/brand-guide.pdf",
        guide,
    );
    let mut changelog = String::from("# Changelog\n\n");
    for release in (1..=30).rev() {
        changelog.push_str(&format!(
            "## 1.{release}\n- Faster sync on slow connections\n- Fixes from playtest {release}\n\n"
        ));
    }
    m.asset(
        "download/changelog-txt",
        "file",
        "downloads/changelog.txt",
        changelog.as_bytes(),
    );
}

/// Two weeks of visits and signups.
pub fn metrics(m: &Model) {
    for day in 0..14u32 {
        let visits = 1_200 + day * 90 + (day % 3) * 140;
        let signups = 80 + day * 9 + (day % 4) * 12;
        m.create(
            "metric",
            &format!("d{day:02}"),
            json!({"day": format!("Oct {}", day + 1), "visits": visits, "signups": signups}),
        );
    }
}

/// The cast: who is friends with whom.
pub fn cast(m: &Model) {
    for (id, name, role) in [
        ("mira", "Mira", "Navigator"),
        ("tomas", "Tomas", "Shipwright"),
        ("lani", "Lani", "Diver"),
        ("oro", "Oro", "Storm spirit"),
    ] {
        m.create("character", id, json!({"name": name, "role": role}));
    }
    m.link("character/mira", "friends", "character/tomas");
    m.link("character/mira", "friends", "character/lani");
    m.link("character/tomas", "friends", "character/lani");
    m.link("character/lani", "rival", "character/oro");
}

/// Docs pages under folders.
pub fn pages(m: &Model) {
    for (id, path) in [
        ("intro", "Getting started/Welcome"),
        ("install", "Getting started/Install"),
        ("plans", "Guides/Plans"),
        ("sync", "Guides/Sync"),
        ("sharing", "Guides/Sharing"),
        ("api", "Reference/API"),
    ] {
        let title = path.rsplit('/').next().unwrap_or(path);
        m.create("page", id, json!({"title": title, "path": path}));
    }
}
