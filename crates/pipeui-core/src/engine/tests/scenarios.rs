//! Real documents: every recipe opens in a preview engine without a
//! runtime problem, and asks only for reads.

use super::*;
use crate::catalog::Catalog;

#[test]
fn every_recipe_opens_in_preview_reading_only() {
    for recipe in crate::recipes::recipes() {
        let compiled =
            crate::compile::compile(&recipe.document(), &Catalog::baseline(), &recipe.reader())
                .unwrap_or_else(|report| panic!("{}: {report}", recipe.name));
        let mut engine = Engine::preview(compiled);
        let effects = engine.input(Input::Open);
        for effect in &effects {
            let read_only = matches!(
                effect,
                Effect::ReadFile { .. }
                    | Effect::ListFiles { .. }
                    | Effect::Watch { .. }
                    | Effect::LoadState { .. }
                    | Effect::PrepareTransform(_)
                    | Effect::SetTimer { .. }
                    | Effect::Present(_)
            );
            assert!(read_only, "{}: {effect:?}", recipe.name);
        }
    }
}
