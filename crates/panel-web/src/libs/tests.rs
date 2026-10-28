use super::*;
use crate::tests::{HTTPS, URLS};

#[test]
fn every_bundled_file_is_there_and_named_once() {
    let mut paths: Vec<&str> = FILES.iter().map(|file| file.path).collect();
    paths.sort_unstable();
    paths.dedup();
    assert_eq!(paths.len(), FILES.len());
    for file in FILES {
        assert!(!file.bytes.is_empty(), "{}", file.path);
        assert_eq!(get(file.path), Some(file.bytes));
    }
    assert_eq!(get("three@0.186.1/build/three.webgpu.js"), None);
    let wasm = get("three@0.186.1/examples/jsm/libs/draco/draco_decoder.wasm").expect("wasm");
    assert_eq!(wasm.get(..4), Some(&b"\0asm"[..]));
}

#[test]
fn the_licences_are_bundled_with_the_code() {
    let license = String::from_utf8_lossy(get("three@0.186.1/LICENSE").expect("license"));
    assert!(license.starts_with("The MIT License"), "{license}");
    let notices = String::from_utf8_lossy(get("THIRD-PARTY-NOTICES.txt").expect("notices"));
    assert!(notices.contains("three.js 0.186.1") && notices.contains("Apache License"));
}

#[test]
fn the_import_map_points_three_at_the_bundle() {
    assert_eq!(
        import_map(URLS),
        r#"{"imports":{"three":"polywright://lib/three@0.186.1/build/three.module.js","three/addons/":"polywright://lib/three@0.186.1/examples/jsm/"}}"#
    );
    assert!(import_map(HTTPS).contains("\"three\":\"https://polywright.lib/three@"));
    let module = String::from_utf8_lossy(get("three@0.186.1/build/three.module.js").expect("js"));
    assert!(module.contains("from './three.core.js'"));
}
