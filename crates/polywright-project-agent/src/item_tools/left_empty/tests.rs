//! The line save_item and keep_attachment say of the fields they leave empty.

use super::*;

fn choice(name: &str, count: usize) -> ChoiceField {
    ChoiceField {
        name: name.to_owned(),
        values: (1..=count).map(|at| format!("v{at}")).collect(),
        several: false,
    }
}

const ASK: &str = "Set any the request already answers with save_item.";

#[test]
fn no_field_left_empty_says_nothing() {
    assert_eq!(line(&[]), None);
}

#[test]
fn the_line_names_each_field_with_its_values_in_order() {
    let several = ChoiceField {
        several: true,
        ..choice("tags", 3)
    };
    assert_eq!(
        line(&[
            choice("mood", 2),
            several,
            choice("role", 3),
            choice("one", 1)
        ])
        .as_deref(),
        Some(
            format!(
                "Left empty: mood (v1 or v2); tags (any of v1, v2, v3); role (v1, v2 or v3); \
                 one (v1). {ASK}"
            )
            .as_str()
        )
    );
}

#[test]
fn a_field_with_many_values_gives_the_first_and_counts_the_rest() {
    assert_eq!(
        line(&[choice("mood", 11)]).as_deref(),
        Some(
            format!("Left empty: mood (v1, v2, v3, v4, v5, v6, v7, v8, and 3 more). {ASK}")
                .as_str()
        )
    );
    // Exactly the most is given whole.
    let line = line(&[choice("mood", 8)]).unwrap();
    assert!(line.contains("or v8)") && !line.contains("more"));
}

#[test]
fn a_kind_with_many_such_fields_names_every_one() {
    let many: Vec<ChoiceField> = (1..=9).map(|at| choice(&format!("f{at}"), 1)).collect();
    let said = line(&many).unwrap();
    for at in 1..=9 {
        assert!(said.contains(&format!("f{at} (v1)")), "{said}");
    }
    assert!(!said.contains("more"), "{said}");
}
