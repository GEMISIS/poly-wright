//! The libraries PolyWright bundles for web panels, served read-only at
//! `polywright://lib/<name>@<version>/…`, so nothing comes from a CDN and a
//! panel works offline.
//!
//! | Library | Files | Licence |
//! |---|---|---|
//! | three.js 0.186.1 | `build/three.module.js` and `three.core.js`; the addons `GLTFLoader`, `DRACOLoader`, `OBJLoader`, `STLLoader`, `OrbitControls`, `RoomEnvironment`, and the utilities GLTFLoader imports | MIT |
//! | Draco decoder (with three.js) | `examples/jsm/libs/draco/draco_wasm_wrapper.js`, `draco_decoder.wasm` | Apache-2.0 |
//!
//! `assets/THIRD-PARTY-NOTICES.txt` records each licence. Every page gets
//! an import map ([`import_map`]), so `import * as THREE from "three"` and
//! `three/addons/…` just work. Add a library only when a recipe needs it.

use crate::url::{LIB, UrlStyle};

/// three.js, by its folder.
pub const THREE: &str = "three@0.186.1";

/// One bundled file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LibFile {
    /// Its path under `polywright://lib/`.
    pub path: &'static str,
    /// Its bytes.
    pub bytes: &'static [u8],
}

/// Embeds `assets/<path>` as a [`LibFile`].
macro_rules! lib_file {
    ($path:literal) => {
        LibFile {
            path: $path,
            bytes: include_bytes!(concat!("../assets/", $path)),
        }
    };
}

/// Every bundled file.
pub const FILES: &[LibFile] = &[
    lib_file!("three@0.186.1/LICENSE"),
    lib_file!("three@0.186.1/build/three.module.js"),
    lib_file!("three@0.186.1/build/three.core.js"),
    lib_file!("three@0.186.1/examples/jsm/loaders/GLTFLoader.js"),
    lib_file!("three@0.186.1/examples/jsm/loaders/DRACOLoader.js"),
    lib_file!("three@0.186.1/examples/jsm/loaders/OBJLoader.js"),
    lib_file!("three@0.186.1/examples/jsm/loaders/STLLoader.js"),
    lib_file!("three@0.186.1/examples/jsm/controls/OrbitControls.js"),
    lib_file!("three@0.186.1/examples/jsm/environments/RoomEnvironment.js"),
    lib_file!("three@0.186.1/examples/jsm/utils/BufferGeometryUtils.js"),
    lib_file!("three@0.186.1/examples/jsm/utils/SkeletonUtils.js"),
    lib_file!("three@0.186.1/examples/jsm/libs/draco/README.md"),
    lib_file!("three@0.186.1/examples/jsm/libs/draco/draco_wasm_wrapper.js"),
    lib_file!("three@0.186.1/examples/jsm/libs/draco/draco_decoder.wasm"),
    lib_file!("THIRD-PARTY-NOTICES.txt"),
];

/// The bundled file at `path`, if there is one.
pub fn get(path: &str) -> Option<&'static [u8]> {
    FILES
        .iter()
        .find(|file| file.path == path)
        .map(|file| file.bytes)
}

/// The import map every page is given, as compact JSON: `three` and
/// `three/addons/`.
pub fn import_map(style: UrlStyle) -> String {
    let base = format!("{}/{THREE}", style.origin(LIB));
    serde_json::json!({
        "imports": {
            "three": format!("{base}/build/three.module.js"),
            "three/addons/": format!("{base}/examples/jsm/"),
        }
    })
    .to_string()
}

#[cfg(test)]
mod tests;
