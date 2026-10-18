use super::*;
use crate::tests::fixtures::decision;

fn summaries(ledger: &Ledger) -> Vec<&str> {
    ledger
        .records
        .iter()
        .map(|record| record.summary.as_str())
        .collect()
}

#[test]
fn the_ledger_folds_by_id_and_sorts_newest_first() {
    let mut ledger = Ledger {
        loading: true,
        ..Ledger::default()
    };
    ledger.loaded(vec![
        decision("a", "A first", 1),
        decision("b", "B", 5),
        decision("a", "A later", 3),
        decision("c", "C", 3),
    ]);
    assert!(!ledger.loading);
    assert_eq!(summaries(&ledger), ["B", "A later", "C"]);

    ledger.recorded(decision("d", "D", 9));
    let mut superseded = decision("c", "C changed", 3);
    superseded.status = DecisionStatus::Superseded;
    ledger.recorded(superseded);
    assert_eq!(summaries(&ledger), ["D", "B", "A later", "C changed"]);
    assert!(ledger.is_superseded(&DecisionId("c".to_string())));
    assert!(!ledger.is_superseded(&DecisionId("b".to_string())));
    assert!(!ledger.is_superseded(&DecisionId("zz".to_string())));
}
