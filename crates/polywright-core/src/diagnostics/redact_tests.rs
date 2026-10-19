//! Tests for the redactor: every pattern, and a corpus of near misses that
//! must come through untouched.

use std::path::Path;

use super::*;

/// `text` through a redactor with no home folder.
fn redact(text: &str) -> String {
    Redactor::default().redact(text)
}

/// Assert `text` comes out as `expected`.
#[track_caller]
fn becomes(text: &str, expected: &str) {
    assert_eq!(redact(text), expected, "redacting {text:?}");
}

/// Assert `text` comes out unchanged.
#[track_caller]
fn untouched(text: &str) {
    assert_eq!(redact(text), text, "{text:?} must not be redacted");
}

#[test]
fn provider_keys_by_their_prefix() {
    becomes(
        "key sk-proj-AbCdEfGhIjKlMnOpQrStUv123 in use",
        "key [redacted] in use",
    );
    becomes("sk-ant-api03-Zx9_Yw8-Vu7Ts6Rq5Po4Nm3Lk2", "[redacted]");
    becomes("AKIAIOSFODNN7EXAMPLE", "[redacted]");
    becomes("(ASIAY34FZKBOKMUTVV7A)", "([redacted])");
    becomes("ghp_aBcDeFgHiJkLmNoPqRsTuVwXyZ0123456789", "[redacted]");
    becomes("gho_16C7e42F292c6912E7710c838347Ae178B4a", "[redacted]");
    becomes("ghs_16C7e42F292c6912E7710c838347Ae178B4a", "[redacted]");
    becomes("ghu_16C7e42F292c6912E7710c838347Ae178B4a", "[redacted]");
    becomes("ghr_16C7e42F292c6912E7710c838347Ae178B4a", "[redacted]");
    becomes(
        "github_pat_11ABCDEFG0123456789_abcdefghijklmnop",
        "[redacted]",
    );
    for slack in ["xoxa", "xoxb", "xoxp", "xoxr"] {
        becomes(&format!("{slack}-1234567890-abcdefghij"), "[redacted]");
    }
    becomes("AIzaSyA-1234567890abcdefghijklmnopqrstu", "[redacted]");
}

#[test]
fn bearer_tokens_keep_the_word() {
    becomes(
        "Authorization: Bearer abc.DEF_123-xyz~+/=",
        "Authorization: Bearer [redacted]",
    );
    becomes("bearer   q1w2e3r4t5y6", "bearer   [redacted]");
    becomes("BEARER Zm9vYmFyYmF6", "BEARER [redacted]");
}

#[test]
fn jwt_shaped_strings() {
    becomes(
        "token=eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U done",
        "token=[redacted] done",
    );
    becomes(
        "jwt eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N",
        "jwt [redacted]",
    );
}

#[test]
fn the_sidecar_tokens_shape() {
    let token = "0123456789abcdef".repeat(4);
    becomes(&format!("token {token} ok"), "token [redacted] ok");
    becomes(&token, "[redacted]");
}

#[test]
fn assignments_to_keys_tokens_secrets_and_passwords() {
    becomes("OPENAI_API_KEY=abc123def", "OPENAI_API_KEY=[redacted]");
    becomes(
        "export META_KEY=\"q-w-e\"",
        "export META_KEY=\"[redacted]\"",
    );
    becomes(
        "{\"access_token\": \"tok\", \"n\": 1}",
        "{\"access_token\": \"[redacted]\", \"n\": 1}",
    );
    becomes("password = 'hunter2'", "password = '[redacted]'");
    becomes("db_password: letmein", "db_password: [redacted]");
    becomes("passphrase=open sesame", "passphrase=[redacted] sesame");
    becomes("CLIENT_SECRET=s3cr3t;next", "CLIENT_SECRET=[redacted];next");
    becomes("secret: shh", "secret: [redacted]");
    becomes("token: abcdefg", "token: [redacted]");
    becomes("apiKey: abcdefg", "apiKey: [redacted]");
    becomes("x-api-key: abcdefg", "x-api-key: [redacted]");
    becomes("ApiKey=abcdefg", "ApiKey=[redacted]");
    becomes("authToken=abcdefg", "authToken=[redacted]");
    becomes(
        "--api-key abcdefg --verbose",
        "--api-key [redacted] --verbose",
    );
    becomes("--token=abcdefg", "--token=[redacted]");
    becomes(
        "api_key: Some(\"abcdefg\")",
        "api_key: Some(\"[redacted]\")",
    );
    becomes(
        "https://x.test/cb?access_token=abc&state=1",
        "https://x.test/cb?access_token=[redacted]&state=1",
    );
    becomes("(session_token=abc)", "(session_token=[redacted])");
    becomes(
        "ENV LEVIATH_API_TOKEN=abcdef",
        "ENV LEVIATH_API_TOKEN=[redacted]",
    );
}

#[test]
fn harmless_values_are_kept() {
    untouched("max_tokens = 4096");
    untouched("MAX_TOKEN=4096");
    untouched("use_api_key = true");
    untouched("api_key: null");
    untouched("api_key: None");
    untouched("API_KEY=$OPENAI_API_KEY");
    untouched("api_key = \"\"");
    untouched("api_key: ****");
    untouched("api_key = [redacted]");
    untouched("token: {\"kind\": \"none\"}");
    untouched("tokens = [1, 2]");
    untouched("api_key:");
    untouched("password == other");
    untouched("Key::Enter");
}

#[test]
fn long_entropic_strings_after_key_words() {
    becomes(
        "using the key Zq8XvR2mT5pL9wK3nB7cJ4hF6dS1 now",
        "using the key [redacted] now",
    );
    becomes(
        "credential=\"aB3dE5fG7hJ9kL1mN3pQ5rS7tU9\".",
        "credential=\"[redacted]\".",
    );
    becomes(
        "Auth header: Zq8XvR2mT5pL9wK3nB7cJ4hF6dS1, then",
        "Auth header: [redacted], then",
    );
}

#[test]
fn entropy_needs_length_classes_and_spread() {
    assert!(is_entropic("Zq8XvR2mT5pL9wK3nB7cJ4hF6dS1"));
    // Too short.
    assert!(!is_entropic("Zq8XvR2mT5pL"));
    // No digits.
    assert!(!is_entropic("ZqXvRmTpLwKnBcJhFdSaQwErTy"));
    // A path.
    assert!(!is_entropic("Users/Ann9/Projects/Northstar2026"));
    // A hash and a UUID.
    assert!(!is_entropic("a3f70eb81eb59258c0c3e20f74cb29340cf"));
    assert!(!is_entropic("0192f3a4-5b6c-7d8e-9f01-23456789abcd"));
    // Long and mixed, but repetitive.
    assert!(!is_entropic("aA1aA1aA1aA1aA1aA1aA1aA1aA1aA1"));
}

#[test]
fn near_misses_are_left_alone() {
    let corpus = [
        // Ordinary words with secret-ish letters in them.
        "the monkey found the key to the turkey",
        "keyboard shortcuts and keystrokes",
        "she asked about tokens and tokenizers",
        "a secretary kept the password policy short",
        "the bearer of bad news",
        "Bearer",
        "ask-me-anything and task-runner and desk-lamp",
        "sk-learn is a library",
        "sk-tooshort",
        "AKIA alone, AKIAshort, akiaIOSFODNN7EXAMPLE",
        "ghp_ and ghp_short",
        "xoxb-123",
        "AIzaShort",
        "eyJ alone and eyJhbGci.short",
        "theyJumped over it",
        // Counts and limits.
        "input_tokens=1532 output_tokens=211 max_tokens=4096",
        "token budget: 128000",
        // Ids, versions and hashes.
        "task_0192f3a45b6c7d8e9f0123456789abcd started",
        "conversation 0192f3a4-5b6c-7d8e-9f01-23456789abcd opened",
        "run_abc123 finished",
        "lev 0.6.4, PolyWright v0.1.0, rustc 1.97.0",
        "merged a3f70eb81eb59258c0c3e20f74cb29340cf3e2a1 into main",
        "commit a3f70eb, token refresh at a3f70eb81eb59258c0c3e20f74cb29340cf3e2a1",
        "sha256 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcde",
        "x0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        // Settings with key-ish names whose values are not secrets.
        "shortcut_key = \"cmd+k\" is not a secret? it is: see below",
        "key = \"Enter\"",
        "keys: [\"a\", \"b\"]",
        "password_hint = \"your pet\"",
        // Paths and URLs.
        "/Users/Shared/PolyWright/polywright.log",
        "/Users/ and /home/ on their own",
        "https://example.com/home/feed and https://x.test/Users/list",
        "https://github.com/GEMISIS/poly-wright/issues/new",
    ];
    for text in corpus {
        if text.starts_with("shortcut_key") {
            // A key's value is redacted whatever it holds: the cost of
            // never missing `SOME_SERVICE_KEY=…`.
            assert_eq!(
                redact(text),
                "shortcut_key = \"[redacted]\" is not a secret? it is: see below"
            );
            continue;
        }
        untouched(text);
    }
}

#[test]
fn a_secret_name_is_a_key_token_secret_or_password() {
    for name in [
        "OPENAI_API_KEY",
        "api_key",
        "apiKey",
        "api-key",
        "apikey",
        "accessToken",
        "access_token",
        "authtoken",
        "token",
        "client.secret",
        "secret",
        "password",
        "db_password",
        "PASSWD",
        "passphrase",
    ] {
        assert!(is_secret_name(name), "{name} names a secret");
    }
    for name in [
        "key",
        "keys",
        "monkey",
        "tokens",
        "max_tokens",
        "secretary",
        "password_hint",
        "",
        "__",
    ] {
        assert!(!is_secret_name(name), "{name} does not name a secret");
    }
}

#[test]
fn harmless_values() {
    for value in [
        "",
        "[redacted]",
        "TRUE",
        "false",
        "Null",
        "nil",
        "4096",
        "$KEY",
        "***",
        "xxxx",
    ] {
        assert!(is_harmless_value(value), "{value:?} is harmless");
    }
    for value in ["hunter2", "1234567", "abc", "Some"] {
        assert!(!is_harmless_value(value), "{value:?} could be a secret");
    }
}

#[test]
fn the_home_folder_is_written_as_a_tilde() {
    let redactor = Redactor::with_home(Path::new("/Users/ann/"));
    assert_eq!(
        redactor.redact("log at /Users/ann/Library/Logs and \"/Users/ann\" and /Users/ann"),
        "log at ~/Library/Logs and \"~\" and ~"
    );
    // Another user whose name starts the same is not this home, but is
    // someone's.
    assert_eq!(
        redactor.redact("/Users/anna/x and /Users/ann.old/y"),
        "/Users/[redacted]/x and /Users/[redacted]/y"
    );
}

#[test]
fn any_other_home_folder_loses_its_account_name() {
    becomes(
        "lev is at /Users/gem/.cargo/bin/lev",
        "lev is at /Users/[redacted]/.cargo/bin/lev",
    );
    becomes("/home/runner/work", "/home/[redacted]/work");
    becomes(r"C:\Users\Ann\AppData", r"C:\Users\[redacted]\AppData");
    becomes(
        r#"{"path": "C:\\Users\\Ann\\x"}"#,
        r#"{"path": "C:\\Users\\[redacted]\\x"}"#,
    );
    becomes("(\"/Users/ann\")", "(\"/Users/[redacted]\")");
}

#[test]
fn a_windows_home_is_found_as_written_and_as_json_escapes_it() {
    let redactor = Redactor::with_home(Path::new(r"C:\Users\Ann"));
    assert_eq!(
        redactor.redact(r#"C:\Users\Ann\AppData and {"p":"C:\\Users\\Ann\\x"}"#),
        r#"~\AppData and {"p":"~\\x"}"#
    );
}

#[test]
fn a_root_or_empty_home_is_ignored() {
    assert_eq!(Redactor::with_home(Path::new("/")), Redactor::default());
    assert_eq!(Redactor::with_home(Path::new("")), Redactor::default());
}

#[test]
fn known_secrets_are_replaced_wherever_they_are() {
    let redactor = Redactor::default()
        .with_secret("plain-secret-text")
        .with_secret("plain-secret")
        .with_secret("short");
    assert_eq!(
        redactor.redact("a plain-secret-text b plain-secret c short"),
        "a [redacted] b [redacted] c short"
    );
}

#[test]
fn overlapping_matches_are_redacted_once() {
    // The assignment and the key's own shape cover the same text.
    becomes(
        "OPENAI_API_KEY=sk-proj-AbCdEfGhIjKlMnOpQrStUv123",
        "OPENAI_API_KEY=[redacted]",
    );
    // A key's shape ends before the assignment's value does.
    becomes(
        "OPENAI_API_KEY=sk-proj-AbCdEfGhIjKlMnOpQrStUv123.extra next",
        "OPENAI_API_KEY=[redacted] next",
    );
    // A bearer token that is also a JWT and follows a key word.
    becomes(
        "auth: Bearer eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N",
        "auth: Bearer [redacted]",
    );
}

#[test]
fn text_around_redactions_keeps_its_characters() {
    becomes(
        "naïve “quote” note: ünïcødé OPENAI_API_KEY=abc → done",
        "naïve “quote” note: ünïcødé OPENAI_API_KEY=[redacted] → done",
    );
    untouched("日本語のログ — keine Geheimnisse");
}
