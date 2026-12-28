//! The checked voice clips of the setup guide, if the language has any.

use crate::language::Language;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct VoiceClip {
    pub wav: &'static [u8],
    pub duration_ms: u32,
}

include!(concat!(env!("OUT_DIR"), "/voice.rs"));

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voice_lookup_covers_only_released_languages_with_ready_audio() {
        let script: toml::Value =
            toml::from_str(include_str!("../docs/design/ui/voice/script.toml")).unwrap();
        let ready = script["_voice"]["ready"].as_array().unwrap();
        for language in Language::ALL {
            let has_audio =
                language.released() && ready.iter().any(|tag| tag.as_str() == Some(language.tag()));
            for line in VoiceLine::ALL {
                assert_eq!(
                    audio(language, line).is_some(),
                    has_audio,
                    "{language:?} {line:?}"
                );
            }
        }
    }
}
