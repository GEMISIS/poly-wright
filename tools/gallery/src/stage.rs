//! The stage a scene plays on: the real app in a wgpu-backed kittest harness,
//! with the fake worker's endpoint for the scene to script.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use anyhow::Result;
use eframe::egui::{self, Theme};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use polywright_core::{Event, Project, WorkerEndpoint, channel};
use polywright_ui::{LaunchConfig, PolyWrightApp};

use crate::scenes::Scene;

/// Where the scripted projects live. Never read: the worker is fake.
pub const ROOT: &str = "/Users/sam/Projects/northstar";

/// eframe storage in memory, so a scene can start with saved preferences.
#[derive(Default)]
pub struct MemoryStorage {
    values: BTreeMap<String, String>,
}

impl eframe::Storage for MemoryStorage {
    fn get_string(&self, key: &str) -> Option<String> {
        self.values.get(key).cloned()
    }
    fn set_string(&mut self, key: &str, value: String) {
        self.values.insert(key.to_string(), value);
    }
    fn remove_string(&mut self, key: &str) {
        self.values.remove(key);
    }
    fn flush(&mut self) {}
}

/// The app under the camera and its fake worker.
pub struct Stage {
    pub harness: Harness<'static, PolyWrightApp>,
    endpoint: WorkerEndpoint,
}

/// The project every scene opens.
pub fn project() -> Project {
    Project {
        root: PathBuf::from(ROOT),
        name: "Northstar".to_string(),
    }
}

impl Stage {
    /// A fresh app for `scene` in a `w`×`h` window in `theme`.
    pub fn new(scene: &Scene, w: f32, h: f32, theme: Theme, scale: f32) -> Self {
        let (link, endpoint) = channel(Arc::new(|| {}));
        let config = LaunchConfig {
            project: project(),
            debug_ui: false,
            exit_after_frames: None,
            launched_at: Instant::now(),
            creator: false,
        };
        let storage = MemoryStorage::default();
        let mut harness = Harness::builder()
            .with_size(egui::vec2(w, h))
            .with_pixels_per_point(scale)
            .with_theme(theme)
            .with_max_steps(64)
            .with_render_cursor(false)
            .wgpu()
            .build_eframe(move |cc| {
                let cues = Box::new(|_, _| {});
                PolyWrightApp::new(&cc.egui_ctx, Some(&storage), config, link, cues)
            });
        harness.input_mut().system_theme = Some(theme);
        harness.step();
        Self { harness, endpoint }
    }

    /// Send `event` as the worker would.
    pub fn emit(&self, event: Event) {
        self.endpoint.emit(event);
    }

    /// Drop every command the app has sent so far.
    pub fn drain_commands(&self) {
        while self.endpoint.try_recv().is_some() {}
    }

    /// Let the app draw a few frames.
    pub fn settle(&mut self) {
        self.harness.run_steps(6);
    }

    /// Click the control named `label`, if there is one.
    pub fn click(&mut self, label: &str) {
        if let Some(node) = self.harness.query_by_label(label) {
            node.click();
        } else {
            eprintln!("    (no control named {label:?})");
        }
        self.settle();
    }

    /// The picture.
    pub fn render(&mut self) -> Result<image::RgbaImage> {
        self.harness.remove_cursor();
        self.settle();
        self.harness.render().map_err(anyhow::Error::msg)
    }
}
