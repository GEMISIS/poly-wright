use super::*;

#[test]
fn live_views_are_equal_only_to_themselves_and_say_how_many_are_open() {
    let registry = Arc::new(SurfaceRegistry::new(Arc::new(|| {})));
    let surfaces = PipeSurfaces(Arc::clone(&registry));
    assert_eq!(surfaces, surfaces.clone());
    assert_ne!(
        surfaces,
        PipeSurfaces(Arc::new(SurfaceRegistry::new(Arc::new(|| {}))))
    );
    assert_eq!(format!("{surfaces:?}"), "PipeSurfaces(0 open)");
}
