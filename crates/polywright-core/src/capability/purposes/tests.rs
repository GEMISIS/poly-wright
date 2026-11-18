use super::*;
use crate::capability::{ProviderAuth, ProviderInfo};

fn provider(id: &str, auth: ProviderAuth, configured: bool) -> ProviderInfo {
    ProviderInfo {
        id: id.to_string(),
        name: id.to_uppercase(),
        auth,
        configured,
    }
}

#[test]
fn the_bundled_table_parses_and_names_every_family() {
    assert!(PURPOSES.family.len() > 5);
    assert!(PURPOSES.infer.len() > 5);
    // A keyword with no words would match anything.
    assert!(
        PURPOSES
            .infer
            .iter()
            .flat_map(|entry| &entry.keywords)
            .all(|word| !words_of(word).is_empty())
    );
}

#[test]
fn globs_match_prefixes_suffixes_and_the_middle() {
    assert!(glob("lyria*", "lyria-3-pro"));
    assert!(glob("*tts*", "gpt-4o-mini-tts"));
    assert!(glob("*transcribe", "gpt-4o-transcribe"));
    assert!(glob("a*b*c", "a-x-b-y-c"));
    assert!(glob("exact", "exact"));
    assert!(!glob("exact", "exactly"));
    assert!(!glob("lyria*", "not-lyria"));
    assert!(!glob("a*b*c", "a-x-c"));
    assert!(!glob("a*c", "a-x-d"));
}

#[test]
fn a_speech_chat_model_is_unfit_for_music_and_a_lyria_model_is_verified() {
    assert_eq!(fitness("gpt-audio-mini", "music"), Fitness::Unfit);
    assert_eq!(fitness("gpt-audio-mini", "Sound Effect"), Fitness::Unfit);
    assert_eq!(fitness("gpt-audio-mini", "speech"), Fitness::Verified);
    assert_eq!(fitness("lyria-3-pro-preview", "music"), Fitness::Verified);
    assert_eq!(fitness("google/lyria-3", "music"), Fitness::Verified);
    assert_eq!(
        fitness("lyria-3-pro-preview", "sound_effect"),
        Fitness::Unfit
    );
    assert_eq!(fitness("lyria-3-pro-preview", "foley"), Fitness::Unfit);
}

#[test]
fn a_model_in_no_family_or_a_purpose_a_family_says_nothing_of_is_unverified() {
    assert_eq!(fitness("brand-new-audio-1", "music"), Fitness::Unverified);
    assert_eq!(fitness("lyria-3", "speech"), Fitness::Unverified);
}

#[test]
fn purposes_are_matched_however_they_are_spelled() {
    assert_eq!(normalize(" Sound-Effect "), "sound_effect");
    assert_eq!(fitness("muse-image-1.0", "Concept Art"), Fitness::Verified);
}

#[test]
fn makers_lists_each_provider_once_in_the_tables_order() {
    let music = makers("music");
    assert_eq!(music.len(), 1);
    assert_eq!(music[0].provider, "google");
    assert_eq!(music[0].family, "Lyria");
    let sprites: Vec<String> = makers("sprite").into_iter().map(|m| m.provider).collect();
    assert_eq!(sprites, ["meta", "openai", "google"]);
    assert!(makers("yodeling").is_empty());
}

#[test]
fn the_words_of_a_description_say_what_media_is_for() {
    assert_eq!(
        infer("audio/*", "Composes theme music and spell sounds"),
        Some("music".to_string())
    );
    assert_eq!(
        infer("audio/mpeg", "reads lines in a narrator voice"),
        Some("speech".to_string())
    );
    assert_eq!(
        infer("image/png", "Draws a chibi Sprite"),
        Some("sprite".to_string())
    );
    assert_eq!(infer("image/*", "reads the maps"), None);
    assert_eq!(infer("text/plain", "music"), None);
}

#[test]
fn an_offer_names_the_provider_that_makes_the_purpose_and_its_key_page() {
    let providers = [
        provider("openai", ProviderAuth::ApiKey, false),
        provider("google", ProviderAuth::ApiKey, false),
    ];
    let (offer, maker) = offer_for("music", &providers).unwrap();
    assert_eq!(offer.provider.id, "google");
    assert_eq!(maker.family, "Lyria");
    assert!(offer.models.is_empty());
    assert_eq!(
        offer.how,
        ConnectHow::ApiKey {
            provider: "google".to_string(),
            get_key_url: Some("https://aistudio.google.com/apikey".to_string()),
            steps: Vec::new(),
        }
    );
}

#[test]
fn an_offer_keeps_a_sign_in_and_skips_set_up_or_unknown_providers() {
    let sign_in = [provider("google", ProviderAuth::SignIn, false)];
    let (offer, _) = offer_for("music", &sign_in).unwrap();
    assert_eq!(
        offer.how,
        ConnectHow::SignIn {
            provider: "google".to_string()
        }
    );
    let set_up = [provider("google", ProviderAuth::ApiKey, true)];
    assert_eq!(offer_for("music", &set_up), None);
    let keyless = [provider("google", ProviderAuth::None, false)];
    assert_eq!(offer_for("music", &keyless), None);
    assert_eq!(offer_for("music", &[]), None);
}

#[test]
fn a_family_without_a_key_page_falls_back_to_the_providers_guide() {
    let providers = [provider("meta", ProviderAuth::ApiKey, false)];
    let (offer, _) = offer_for("sprite", &providers).unwrap();
    assert_eq!(
        offer.how,
        ConnectHow::ApiKey {
            provider: "meta".to_string(),
            get_key_url: None,
            steps: Vec::new(),
        }
    );
}

#[test]
fn every_purpose_a_description_says_is_collected_and_sound_alone_says_none() {
    assert_eq!(
        infer_all("audio/*", "Makes the music and sound effects"),
        vec!["music".to_string(), "sound_effect".to_string()]
    );
    assert_eq!(
        infer_all("audio/wav", "foley and SFX"),
        vec!["sound_effect".to_string()]
    );
    assert!(infer_all("audio/*", "plays a sound when it is done").is_empty());
    assert!(infer_all("image/*", "music").is_empty());
}

#[test]
fn keywords_match_whole_words_with_ordinary_endings() {
    // A word that merely starts with a keyword is another word.
    assert_eq!(infer("audio/*", "keeps a scoreboard"), None);
    assert_eq!(infer("image/*", "reads the clipboard"), None);
    assert_eq!(infer("model/*", "proper"), None);
    assert_eq!(
        infer("model/*", "stocks the props"),
        Some("3d_model".to_string())
    );
    // Endings, punctuation and phrases still count.
    assert_eq!(
        infer("audio/*", "Narrates the story (narration)."),
        Some("speech".to_string())
    );
    assert_eq!(
        infer("audio/*", "makes sound effects for spells"),
        Some("sound_effect".to_string())
    );
}

#[test]
fn speech_models_are_not_for_music() {
    for model in [
        "gpt-audio-mini",
        "gpt-4o-audio-preview",
        "gpt-realtime",
        "gpt-realtime-mini",
        "gpt-4o-mini-tts",
        "openai/gpt-realtime",
    ] {
        assert_eq!(fitness(model, "music"), Fitness::Unfit, "{model}");
        assert_eq!(fitness(model, "song"), Fitness::Unfit, "{model}");
        assert_eq!(fitness(model, "speech"), Fitness::Verified, "{model}");
    }
    assert_eq!(fitness("gpt-4o-mini-tts", "sound_effect"), Fitness::Unfit);
    assert_eq!(fitness("gpt-4o-mini-tts", "soundtrack"), Fitness::Unfit);
    assert_eq!(fitness("gpt-4o-mini-tts", "score"), Fitness::Unfit);
}

#[test]
fn muse_spark_is_verified_for_code_and_prose_and_others_are_unverified() {
    for purpose in ["code", "prose", "Code"] {
        assert_eq!(fitness("muse-spark-1.3", purpose), Fitness::Verified);
        assert_eq!(fitness("meta/muse-spark-1.3", purpose), Fitness::Verified);
    }
    assert_eq!(fitness("mystery-model", "code"), Fitness::Unverified);
    assert_eq!(fitness("muse-spark-1.3", "music"), Fitness::Unverified);
    assert_eq!(makers("code")[0].provider, "meta");
    assert_eq!(makers("prose")[0].family, "Muse Spark");
}

#[test]
fn the_words_of_a_text_stage_say_whether_it_writes_code_or_prose() {
    for words in [
        "coder implement the change",
        "Fix the failing test",
        "refactor the parser module",
    ] {
        assert_eq!(
            infer("text/plain", words),
            Some("code".to_string()),
            "{words}"
        );
    }
    for words in [
        "Draft the chapter",
        "writer polishes the article",
        "summarize the docs",
    ] {
        assert_eq!(
            infer("text/plain", words),
            Some("prose".to_string()),
            "{words}"
        );
    }
    // Code outranks prose when a stage says both.
    assert_eq!(
        infer("text/plain", "write the code"),
        Some("code".to_string())
    );
    assert_eq!(infer("text/plain", "ponder the weather"), None);
    // Text words never say what media is for.
    assert_eq!(infer("image/png", "implement the change"), None);
}

#[test]
fn a_model_learned_for_a_purpose_is_verified_unless_its_family_avoids_it() {
    // Ids no other test uses: what is learned stays for the whole process.
    assert_eq!(
        fitness("chimewright-7", "sound_effect"),
        Fitness::Unverified
    );
    let learned = [
        Learned {
            model: "acme/Chimewright-7".to_string(),
            serves: vec!["Sound Effect".to_string()],
        },
        Learned {
            model: "lyria-002".to_string(),
            serves: vec!["sound_effect".to_string()],
        },
    ];
    learn(&learned);
    learn(&learned);
    assert_eq!(fitness("chimewright-7", "sound_effect"), Fitness::Verified);
    assert_eq!(fitness("chimewright-7", "music"), Fitness::Unverified);
    // The bundled table knows Lyria makes music, not sound effects.
    assert_eq!(fitness("lyria-002", "sound_effect"), Fitness::Unfit);
}

#[test]
fn grok_imagine_video_models_are_verified_for_video_and_grok_makes_video() {
    for id in [
        "grok-imagine-video",
        "grok-imagine-video-1.5",
        "grok-imagine-video-1.5-lite",
    ] {
        assert_eq!(fitness(id, "video"), Fitness::Verified, "{id}");
        assert_eq!(fitness(id, "cutscene"), Fitness::Verified, "{id}");
    }
    // Its chat models are not video makers.
    assert_eq!(fitness("grok-4.7", "video"), Fitness::Unverified);
    let video: Vec<String> = makers("video").into_iter().map(|m| m.provider).collect();
    assert_eq!(video, ["google", "openai", "grok"]);
}

#[test]
fn the_text_makers_of_the_role_lists_are_verified_for_code_and_prose() {
    for model in [
        "claude-opus-5.5",
        "anthropic/claude-sonnet-5.5",
        "gpt-5.1",
        "gpt-6.1-sol",
        "gemini-4-argon",
        "kimi-k3.1-pro",
        "grok-4.7",
        "deepseek-v4",
        "glm-5",
        "qwen3-max",
    ] {
        for purpose in ["code", "prose"] {
            assert_eq!(fitness(model, purpose), Fitness::Verified, "{model}");
        }
        assert_eq!(fitness(model, "music"), Fitness::Unverified, "{model}");
    }
    // The audio and realtime GPT rows still match first.
    assert_eq!(fitness("gpt-audio-1", "music"), Fitness::Unfit);
    assert_eq!(fitness("gpt-realtime-2", "soundtrack"), Fitness::Unfit);
    // Meta stays the first maker listed for text.
    assert_eq!(makers("prose")[0].provider, "meta");
    let providers: Vec<_> = makers("code").into_iter().map(|m| m.provider).collect();
    for provider in ["anthropic", "openai", "google", "moonshot", "grok"] {
        assert!(providers.contains(&provider.to_string()), "{provider}");
    }
}

#[test]
fn no_media_model_of_the_snapshot_is_verified_for_code_or_prose() {
    let ids = include_str!("../roles/openrouter_ids.txt");
    let media = [
        "image",
        "omni",
        "audio",
        "realtime",
        "banana",
        "transcribe",
        "tts",
        "lyria",
        "veo",
        "imagen",
    ];
    let mut seen = 0;
    for id in ids.lines() {
        let bare = id.rsplit('/').next().unwrap_or(id);
        if media.iter().any(|word| bare.contains(word)) {
            seen += 1;
            for purpose in ["code", "prose"] {
                assert_ne!(fitness(bare, purpose), Fitness::Verified, "{bare}");
            }
        }
    }
    assert!(seen > 10);
    assert_eq!(fitness("gemini-3.1-pro-preview", "code"), Fitness::Verified);
}

#[test]
fn editing_a_file_is_a_purpose_of_its_medium_and_only_known_editors_are_verified() {
    assert_eq!(edit_of("image/png"), "image_edit");
    assert_eq!(edit_of("audio/wav"), "audio_edit");
    assert_eq!(edit_of("Video/MP4"), "video_edit");
    // The picture models Leviath sends an edit for.
    for id in [
        "gpt-image-1",
        "chatgpt-image-latest",
        "gemini-3-pro-image-preview",
        "nano-banana-pro-preview",
        "gemini-nano-banana-2.1",
        "grok-imagine-image",
        "muse-image-1.0",
    ] {
        assert_eq!(fitness(id, "image_edit"), Fitness::Verified, "{id}");
    }
    // Speech and conversation models take and give sound, but never edit it.
    for id in [
        "gpt-audio-mini",
        "gpt-realtime-2",
        "gpt-4o-mini-tts",
        "grok-tts",
    ] {
        assert_eq!(fitness(id, "audio_edit"), Fitness::Unfit, "{id}");
    }
    assert_eq!(
        fitness("grok-imagine-video", "video_edit"),
        Fitness::Verified
    );
    // Nothing else is known either way.
    assert_eq!(fitness("imagen-4", "image_edit"), Fitness::Unverified);
    assert_eq!(fitness("gemini-4-argon", "image_edit"), Fitness::Unverified);
    assert_eq!(fitness("acme-sound-1", "audio_edit"), Fitness::Unverified);
    assert_eq!(fitness("gemini-omni-1", "video_edit"), Fitness::Unverified);
    let editors: Vec<String> = makers("image_edit")
        .into_iter()
        .map(|m| m.provider)
        .collect();
    assert_eq!(editors, ["openai", "google", "grok", "meta"]);
    assert!(makers("audio_edit").is_empty());
}
