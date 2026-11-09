//! The response cache: `target/bakeoff/cache/<sha256(model, messages,
//! params)>.json`, so a rerun (a new judge, a tweaked score) costs nothing
//! for the answers it already has. Only successful replies are kept.
//!
//! The params include the repeat's index (`--runs`), so the cache only
//! dedups an identical (model, prompt, params, run): repeats within a run
//! are fresh samples, and rerunning with the same `--runs` reuses them.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::openrouter::{Reply, Request};

/// The cache, or a stand-in that keeps nothing (`--no-cache`).
#[derive(Debug, Clone)]
pub struct Cache {
    /// The folder, or `None` when disabled.
    dir: Option<PathBuf>,
}

impl Cache {
    /// A cache in `dir`, or a disabled one.
    pub fn new(dir: &Path, enabled: bool) -> Self {
        Self {
            dir: enabled.then(|| dir.to_owned()),
        }
    }

    /// The cached reply to `request`, marked as cached.
    pub fn get(&self, request: &Request) -> Option<Reply> {
        let path = self.path(request)?;
        let text = std::fs::read_to_string(path).ok()?;
        let mut reply: Reply = serde_json::from_str(&text).ok()?;
        reply.cached = true;
        Some(reply)
    }

    /// Keep `reply` to `request`, when it succeeded.
    pub fn put(&self, request: &Request, reply: &Reply) {
        if reply.failure().is_some() {
            return;
        }
        let Some(path) = self.path(request) else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(text) = serde_json::to_string_pretty(reply) {
            let _ = std::fs::write(path, text);
        }
    }

    /// Where `request`'s reply is kept.
    fn path(&self, request: &Request) -> Option<PathBuf> {
        let dir = self.dir.as_ref()?;
        Some(dir.join(format!(
            "{}.json",
            key(&request.model, &request.messages, &request.params())
        )))
    }
}

/// The cache key: the SHA-256 of the model, messages and params, in hex.
pub fn key(model: &str, messages: &[Value], params: &Value) -> String {
    let canonical = json!([model, messages, params]).to_string();
    let digest = Sha256::digest(canonical.as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(text: &str) -> Request {
        Request {
            model: "a/b".into(),
            messages: vec![json!({"role": "user", "content": text})],
            tools: vec![],
            max_tokens: 100,
            sample: 0,
        }
    }

    #[test]
    fn each_repeat_is_its_own_sample() {
        let dir = tempfile::tempdir().unwrap();
        let cache = Cache::new(dir.path(), true);
        let ok = Reply {
            content: "first".into(),
            ..Reply::default()
        };
        cache.put(&request("x"), &ok);
        let second = Request {
            sample: 1,
            ..request("x")
        };
        assert!(cache.get(&second).is_none());
        assert_eq!(cache.get(&request("x")).unwrap().content, "first");
    }

    #[test]
    fn keys_depend_on_every_input() {
        let m = vec![json!({"role": "user", "content": "hi"})];
        let base = key("a/b", &m, &json!({}));
        assert_eq!(base.len(), 64);
        assert_eq!(base, key("a/b", &m, &json!({})));
        assert_ne!(base, key("a/c", &m, &json!({})));
        assert_ne!(base, key("a/b", &[], &json!({})));
        assert_ne!(base, key("a/b", &m, &json!({"max_tokens": 1})));
    }

    #[test]
    fn successes_are_kept_and_failures_are_not() {
        let dir = tempfile::tempdir().unwrap();
        let cache = Cache::new(dir.path(), true);
        let ok = Reply {
            content: "answer".into(),
            cost: 0.5,
            ..Reply::default()
        };
        assert!(cache.get(&request("x")).is_none());
        cache.put(&request("x"), &ok);
        let back = cache.get(&request("x")).unwrap();
        assert!(back.cached);
        assert_eq!(back.content, "answer");
        assert!(cache.get(&request("y")).is_none());

        cache.put(&request("y"), &Reply::failed("timed out", 1));
        assert!(cache.get(&request("y")).is_none());

        let off = Cache::new(dir.path(), false);
        assert!(off.get(&request("x")).is_none());
        off.put(&request("z"), &ok);
        assert!(cache.get(&request("z")).is_none());
    }
}
