//! The decision policy, exhaustively: every category, door, impact, autonomy
//! level and category rule.

use std::collections::BTreeMap;

use polywright_core::decision::{
    AutonomyLevel, CategoryRule, DecisionCategory, Door, Impact, Preferences,
};
use polywright_core::settings::UserSettings;

use super::*;

const CATEGORIES: [DecisionCategory; 14] = [
    DecisionCategory::Product,
    DecisionCategory::Design,
    DecisionCategory::Code,
    DecisionCategory::Testing,
    DecisionCategory::Dependencies,
    DecisionCategory::Architecture,
    DecisionCategory::Data,
    DecisionCategory::Destructive,
    DecisionCategory::External,
    DecisionCategory::Spending,
    DecisionCategory::Security,
    DecisionCategory::Licensing,
    DecisionCategory::Environment,
    DecisionCategory::Other,
];
const DOORS: [Door; 2] = [Door::OneWay, Door::TwoWay];
const IMPACTS: [Impact; 2] = [Impact::Low, Impact::High];
const LEVELS: [AutonomyLevel; 3] = [
    AutonomyLevel::GuideMe,
    AutonomyLevel::Balanced,
    AutonomyLevel::Autonomous,
];
const RULES: [Option<CategoryRule>; 3] = [
    None,
    Some(CategoryRule::AlwaysAsk),
    Some(CategoryRule::Proceed),
];

/// A compile-time check that [`CATEGORIES`] lists every category: adding one
/// makes this match fail to compile until it is listed.
fn listed(category: DecisionCategory) -> bool {
    match category {
        DecisionCategory::Product
        | DecisionCategory::Design
        | DecisionCategory::Code
        | DecisionCategory::Testing
        | DecisionCategory::Dependencies
        | DecisionCategory::Architecture
        | DecisionCategory::Data
        | DecisionCategory::Destructive
        | DecisionCategory::External
        | DecisionCategory::Spending
        | DecisionCategory::Security
        | DecisionCategory::Licensing
        | DecisionCategory::Environment
        | DecisionCategory::Other => CATEGORIES.contains(&category),
    }
}

/// The policy written out independently, from the contract's wording.
fn oracle(
    category: DecisionCategory,
    door: Door,
    impact: Impact,
    level: AutonomyLevel,
    rule: Option<CategoryRule>,
) -> Verdict {
    let one_way = matches!(
        category,
        DecisionCategory::Architecture
            | DecisionCategory::Data
            | DecisionCategory::Destructive
            | DecisionCategory::External
            | DecisionCategory::Spending
            | DecisionCategory::Security
            | DecisionCategory::Licensing
            | DecisionCategory::Environment
    );
    if one_way {
        Verdict::Ask(AskReason::OneWayCategory(category))
    } else if door == Door::OneWay {
        Verdict::Ask(AskReason::ClaimedOneWay)
    } else if rule == Some(CategoryRule::AlwaysAsk) {
        Verdict::Ask(AskReason::CategoryRule(category))
    } else if rule == Some(CategoryRule::Proceed) {
        Verdict::Proceed
    } else if level == AutonomyLevel::GuideMe {
        Verdict::Ask(AskReason::GuideMe)
    } else if level == AutonomyLevel::Balanced && impact == Impact::High {
        Verdict::Ask(AskReason::HighImpact)
    } else {
        Verdict::Proceed
    }
}

fn preferences(
    level: AutonomyLevel,
    category: DecisionCategory,
    rule: Option<CategoryRule>,
) -> EffectivePreferences {
    EffectivePreferences {
        autonomy: level,
        categories: rule.map(|rule| (category, rule)).into_iter().collect(),
    }
}

#[test]
fn every_combination_matches_the_contract() {
    assert!(CATEGORIES.iter().all(|c| listed(*c)));
    let mut checked = 0;
    for category in CATEGORIES {
        for door in DOORS {
            for impact in IMPACTS {
                for level in LEVELS {
                    for rule in RULES {
                        let prefs = preferences(level, category, rule);
                        assert_eq!(
                            assumption(&prefs, category, door, impact),
                            oracle(category, door, impact, level, rule),
                            "{category:?} {door:?} {impact:?} {level:?} {rule:?}"
                        );
                        checked += 1;
                    }
                }
            }
        }
    }
    assert_eq!(checked, 14 * 2 * 2 * 3 * 3);
}

#[test]
fn nothing_lowers_the_one_way_floor() {
    for category in CATEGORIES.into_iter().filter(|c| c.always_one_way()) {
        for claimed in DOORS {
            assert_eq!(door(category, claimed), Door::OneWay, "{category:?}");
            for impact in IMPACTS {
                for level in LEVELS {
                    // Even a rule that says proceed on exactly this category.
                    let prefs = preferences(level, category, Some(CategoryRule::Proceed));
                    assert_eq!(
                        assumption(&prefs, category, claimed, impact),
                        Verdict::Ask(AskReason::OneWayCategory(category))
                    );
                }
            }
        }
    }
}

#[test]
fn the_model_may_only_escalate_a_door() {
    for category in CATEGORIES.into_iter().filter(|c| !c.always_one_way()) {
        assert_eq!(door(category, Door::OneWay), Door::OneWay);
        assert_eq!(door(category, Door::TwoWay), Door::TwoWay);
    }
}

#[test]
fn a_category_rule_overrides_the_autonomy_level_only_on_its_category() {
    let mut categories = BTreeMap::new();
    categories.insert(DecisionCategory::Dependencies, CategoryRule::AlwaysAsk);
    let prefs = EffectivePreferences {
        autonomy: AutonomyLevel::Autonomous,
        categories,
    };
    assert_eq!(
        assumption(
            &prefs,
            DecisionCategory::Dependencies,
            Door::TwoWay,
            Impact::Low
        ),
        Verdict::Ask(AskReason::CategoryRule(DecisionCategory::Dependencies))
    );
    assert_eq!(
        assumption(
            &prefs,
            DecisionCategory::Testing,
            Door::TwoWay,
            Impact::High
        ),
        Verdict::Proceed
    );
}

#[test]
fn project_preferences_override_the_user_default() {
    let user = UserSettings {
        autonomy: AutonomyLevel::GuideMe,
        ..UserSettings::default()
    };
    assert_eq!(
        effective_preferences(None, &user),
        EffectivePreferences {
            autonomy: AutonomyLevel::GuideMe,
            categories: BTreeMap::new(),
        }
    );
    let mut categories = BTreeMap::new();
    categories.insert(DecisionCategory::Testing, CategoryRule::Proceed);
    let inherit = Preferences {
        autonomy: None,
        categories: categories.clone(),
    };
    assert_eq!(
        effective_preferences(Some(&inherit), &user),
        EffectivePreferences {
            autonomy: AutonomyLevel::GuideMe,
            categories: categories.clone(),
        }
    );
    let own = Preferences {
        autonomy: Some(AutonomyLevel::Autonomous),
        categories: categories.clone(),
    };
    assert_eq!(
        effective_preferences(Some(&own), &user),
        EffectivePreferences {
            autonomy: AutonomyLevel::Autonomous,
            categories,
        }
    );
}

#[test]
fn dispatch_and_views_follow_the_autonomy_level() {
    let at = |level| preferences(level, DecisionCategory::Code, None);
    assert!(ask_before_dispatch(&at(AutonomyLevel::GuideMe), false));
    assert!(!ask_before_dispatch(&at(AutonomyLevel::Balanced), false));
    assert!(!ask_before_dispatch(&at(AutonomyLevel::Autonomous), false));
    // A run that spends asks under Balanced too, and a spending rule decides.
    assert!(ask_before_dispatch(&at(AutonomyLevel::GuideMe), true));
    assert!(ask_before_dispatch(&at(AutonomyLevel::Balanced), true));
    assert!(!ask_before_dispatch(&at(AutonomyLevel::Autonomous), true));
    let spending = |level, rule| preferences(level, DecisionCategory::Spending, Some(rule));
    assert!(ask_before_dispatch(
        &spending(AutonomyLevel::Autonomous, CategoryRule::AlwaysAsk),
        true
    ));
    assert!(!ask_before_dispatch(
        &spending(AutonomyLevel::GuideMe, CategoryRule::Proceed),
        true
    ));
    // A spending rule says nothing about a run that spends nothing.
    assert!(ask_before_dispatch(
        &spending(AutonomyLevel::GuideMe, CategoryRule::Proceed),
        false
    ));
    assert_eq!(interaction_door(None, None, Path::new("/w")), Door::OneWay);
}

#[test]
fn a_specialist_that_changes_things_always_goes_to_the_user() {
    for level in LEVELS {
        for rule in RULES {
            let prefs = preferences(level, DecisionCategory::Code, rule);
            let changing = assumption(&prefs, DecisionCategory::Code, Door::TwoWay, Impact::High);
            assert_eq!(
                accept_specialist(&prefs, true),
                changing == Verdict::Proceed,
                "{level:?} {rule:?}"
            );
            let assumed = assumption(&prefs, DecisionCategory::Code, Door::TwoWay, Impact::Low);
            assert_eq!(
                accept_specialist(&prefs, false),
                assumed == Verdict::Proceed,
                "{level:?} {rule:?}"
            );
        }
    }
    let at = |level| preferences(level, DecisionCategory::Code, None);
    assert!(!accept_specialist(&at(AutonomyLevel::GuideMe), false));
    assert!(accept_specialist(&at(AutonomyLevel::Balanced), false));
    assert!(accept_specialist(&at(AutonomyLevel::Autonomous), false));
    // An agent that changes files works in its own copy with undo: a
    // two-way door Autonomous takes, Balanced asks about as high impact.
    assert!(!accept_specialist(&at(AutonomyLevel::GuideMe), true));
    assert!(!accept_specialist(&at(AutonomyLevel::Balanced), true));
    assert!(accept_specialist(&at(AutonomyLevel::Autonomous), true));
}

#[test]
fn reasons_and_categories_read_as_words() {
    let names: Vec<&str> = CATEGORIES.into_iter().map(category_name).collect();
    assert_eq!(
        names,
        [
            "product",
            "design",
            "code",
            "testing",
            "dependencies",
            "architecture",
            "data",
            "destructive",
            "external",
            "spending",
            "security",
            "licensing",
            "environment",
            "other"
        ]
    );
    assert_eq!(
        AskReason::OneWayCategory(DecisionCategory::Data).explain(),
        "data decisions are one-way doors, which always go to the user"
    );
    assert_eq!(
        AskReason::ClaimedOneWay.explain(),
        "you judged this a one-way door, and those always go to the user"
    );
    assert_eq!(
        AskReason::CategoryRule(DecisionCategory::Dependencies).explain(),
        "the user's preferences always ask about dependencies decisions"
    );
    assert_eq!(
        AskReason::GuideMe.explain(),
        "the user chose Guide me, which asks before every decision"
    );
    assert_eq!(
        AskReason::HighImpact.explain(),
        "the user chose Balanced, which asks before high-impact decisions"
    );
}

#[test]
fn preferences_are_described_in_words() {
    let plain = |level| describe(&preferences(level, DecisionCategory::Code, None));
    assert!(plain(AutonomyLevel::GuideMe).starts_with("Autonomy: Guide me."));
    assert!(plain(AutonomyLevel::Balanced).starts_with("Autonomy: Balanced."));
    let autonomous = plain(AutonomyLevel::Autonomous);
    assert!(autonomous.starts_with("Autonomy: Autonomous."));
    assert!(autonomous.contains("One-way doors always go to the user"));
    assert!(!autonomous.contains("Category rules"));

    let mut categories = BTreeMap::new();
    categories.insert(DecisionCategory::Dependencies, CategoryRule::AlwaysAsk);
    categories.insert(DecisionCategory::Testing, CategoryRule::Proceed);
    let ruled = describe(&EffectivePreferences {
        autonomy: AutonomyLevel::Balanced,
        categories,
    });
    assert!(
        ruled.ends_with(
            "\nCategory rules (they override the autonomy level on two-way doors): proceed \
             without asking on testing; always ask about dependencies."
        ),
        "{ruled}"
    );
}

#[test]
fn a_specialist_is_told_the_preferences_in_its_own_words() {
    let plain = |level| for_specialists(&preferences(level, DecisionCategory::Code, None));
    let guide = plain(AutonomyLevel::GuideMe);
    assert!(guide.starts_with("Autonomy: Guide me. Ask the user before every choice"));
    let balanced = plain(AutonomyLevel::Balanced);
    assert!(balanced.contains("Ask the user about high-impact two-way doors"));
    let autonomous = plain(AutonomyLevel::Autonomous);
    assert!(autonomous.contains("keep it easy to revert"));
    // Only Autonomous runs commands unasked, and says which still ask.
    assert!(autonomous.contains("run without asking"));
    for door in [
        "git push",
        "publish",
        "brew, apt",
        "spends money",
        "sudo",
        "outside",
    ] {
        assert!(autonomous.contains(door), "{door}");
    }
    assert!(!guide.contains("run without asking"));
    assert!(!balanced.contains("run without asking"));
    for text in [&guide, &balanced, &autonomous] {
        assert!(text.contains("One-way doors always go to the user"));
        // A specialist has no record_assumption and dispatches nothing.
        assert!(!text.contains("record_assumption"));
        assert!(!text.contains("dispatching"));
    }

    let mut categories = BTreeMap::new();
    categories.insert(DecisionCategory::Design, CategoryRule::AlwaysAsk);
    let ruled = for_specialists(&EffectivePreferences {
        autonomy: AutonomyLevel::Autonomous,
        categories,
    });
    assert!(ruled.ends_with("always ask about design."), "{ruled}");
}

#[test]
fn a_panel_command_follows_its_door_and_the_autonomy_level() {
    use polywright_core::command::CommandCategory;
    for category in CommandCategory::ALL {
        for level in LEVELS {
            for remembered in [false, true] {
                let prefs = preferences(level, DecisionCategory::Code, None);
                let verdict = panel_command(&prefs, category, remembered);
                let want = if category.is_one_way() {
                    Verdict::Ask(AskReason::OneWayCommand(category))
                } else if level == AutonomyLevel::Autonomous || remembered {
                    Verdict::Proceed
                } else {
                    Verdict::Ask(AskReason::EveryRun)
                };
                assert_eq!(verdict, want, "{category:?} {level:?} {remembered}");
            }
        }
    }
    assert_eq!(
        AskReason::OneWayCommand(CommandCategory::External).explain(),
        "external commands are one-way doors, which ask before every run"
    );
    assert!(AskReason::EveryRun.explain().contains("always allowed"));
}

#[test]
fn a_request_s_door_follows_what_its_tool_would_do() {
    let w = Path::new("/w");
    let door = |tool: &str| interaction_door(Some(tool), shell_category(Some(tool), w), w);
    // Reads, and commands that stay in the workspace, are two-way.
    assert_eq!(door("shell: command -v node"), Door::TwoWay);
    assert_eq!(door("bash: npm test"), Door::TwoWay);
    assert_eq!(door("read_file: src/main.rs"), Door::TwoWay);
    assert_eq!(
        door("items__read_item: {\"item\":\"hero/a\"}"),
        Door::TwoWay
    );
    assert_eq!(door("items__check_panel_spec"), Door::TwoWay);
    // The look only draws the run's own panel and judges the picture.
    assert_eq!(door("items__look_panel: {\"panel\":\"p\"}"), Door::TwoWay);
    // What reaches out, writes the store, or can't be told stays one-way.
    assert_eq!(door("shell: git push"), Door::OneWay);
    assert_eq!(door("items__write_panel_spec"), Door::OneWay);
    // A proposal lands with its task and is undone with it.
    assert_eq!(door("items__propose_create: {}"), Door::TwoWay);
    assert_eq!(door("write_file: a.txt"), Door::OneWay);
    assert_eq!(door("find_items"), Door::OneWay);
    assert_eq!(shell_category(Some("read_file: a"), w), None);
}

#[test]
fn a_file_read_is_two_way_inside_the_workspace_and_one_way_past_it() {
    let w = Path::new("/w");
    let door = |tool: &str| interaction_door(Some(tool), None, w);
    for inside in [
        "read_file: src/main.rs",
        "read_file: /w/docs/a.md",
        "list_dir",
        "list_dir: ./src/../lib",
        "read_files: {\"paths\":[\"a.rs\",\"/w/b.rs\"]}",
        "search_files: TODO",
    ] {
        assert_eq!(door(inside), Door::TwoWay, "{inside}");
        assert!(!reads_outside(inside, w), "{inside}");
    }
    for outside in [
        "read_file: /etc/passwd",
        "read_file: ../other/secret",
        "read_file: ~/.ssh/id_rsa",
        "list_dir: src/../../",
        "read_files: {\"paths\":[\"a.rs\",\"/home/me/.zshrc\"]}",
        "read_files: {\"path\": \"/etc\"}",
        "read_files: {\"paths\": [\"a.rs\"...",
    ] {
        assert_eq!(door(outside), Door::OneWay, "{outside}");
        assert!(reads_outside(outside, w), "{outside}");
    }
    // Only a file reader is read by its paths.
    assert!(!reads_outside("write_file: /etc/x", w));
}

#[test]
fn a_question_is_posed_unless_it_recommends_what_the_agent_may_assume() {
    for category in CATEGORIES {
        for door in DOORS {
            for impact in IMPACTS {
                for level in LEVELS {
                    for rule in RULES {
                        let preferences = preferences(level, category, rule);
                        let asks = oracle(category, door, impact, level, rule) != Verdict::Proceed;
                        let case = format!("{category:?} {door:?} {impact:?} {level:?} {rule:?}");
                        // Nothing recommended: nothing to go on with, so ask.
                        assert!(
                            pose_question(&preferences, category, door, impact, false),
                            "{case}"
                        );
                        assert_eq!(
                            pose_question(&preferences, category, door, impact, true),
                            asks,
                            "{case}"
                        );
                    }
                }
            }
        }
    }
    let at = |level, door, impact| {
        let preferences = preferences(level, DecisionCategory::Product, None);
        pose_question(&preferences, DecisionCategory::Product, door, impact, true)
    };
    // Guide me asks everything; Balanced only what matters; Autonomous only
    // one-way doors, which every level asks.
    assert!(at(AutonomyLevel::GuideMe, Door::TwoWay, Impact::Low));
    assert!(!at(AutonomyLevel::Balanced, Door::TwoWay, Impact::Low));
    assert!(at(AutonomyLevel::Balanced, Door::TwoWay, Impact::High));
    assert!(!at(AutonomyLevel::Autonomous, Door::TwoWay, Impact::High));
    for level in LEVELS {
        assert!(at(level, Door::OneWay, Impact::Low), "{level:?}");
    }
}
