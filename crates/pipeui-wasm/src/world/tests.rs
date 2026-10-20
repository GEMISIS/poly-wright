use super::*;

#[test]
fn debug_names_become_kebab_case() {
    assert_eq!(
        kebab("ComponentInstance(ComponentInstanceType { .. })"),
        "component-instance"
    );
    assert_eq!(kebab("U32"), "u32");
    assert_eq!(kebab("module"), "module");
    assert_eq!(kebab(""), "");
}

#[test]
fn the_wit_declares_the_world() {
    assert!(WIT.contains("package pipeui:transform@0.1.0;"));
    for line in [
        "import log: func(level: u8, message: string);",
        "export init: func(config: string) -> result<_, string>;",
        "export run: func(",
    ] {
        assert!(WIT.contains(line), "{line}");
    }
}
