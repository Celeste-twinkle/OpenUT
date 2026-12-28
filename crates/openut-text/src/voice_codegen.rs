use std::fmt::Write as _;
use std::path::Path;
use std::{fs, io};

use crate::Catalog;
use crate::generate::variant;
use crate::voice::{Asset, LINE_IDS};

/// Write the voice lookup and exact WAV bytes returned by `voice::check`.
pub fn write_voice(out: &Path, catalog: &Catalog, assets: &[Asset]) -> io::Result<()> {
    let variants: Vec<_> = LINE_IDS.iter().map(|line| line_variant(line)).collect();
    let mut source = format!(
        "/// A line of the spoken setup guide.\n\
         #[derive(Clone, Copy, Debug, Eq, PartialEq)]\n\
         pub enum VoiceLine {{\n    {},\n}}\n\n\
         impl VoiceLine {{\n    \
         pub const ALL: [Self; {}] = [{}];\n}}\n\n",
        variants.join(",\n    "),
        variants.len(),
        variants
            .iter()
            .map(|name| format!("Self::{name}"))
            .collect::<Vec<_>>()
            .join(", "),
    );
    source.push_str("/// Look up the line in the selected language without a fallback.\n");
    if assets.is_empty() {
        source.push_str(
            "pub const fn audio(_language: Language, _line: VoiceLine) -> Option<VoiceClip> {\n    None\n}\n",
        );
    } else {
        source.push_str(
            "pub const fn audio(language: Language, line: VoiceLine) -> Option<VoiceClip> {\n    match (language, line) {\n",
        );
        for asset in assets {
            // The language tag and line name were both validated by voice::check.
            let file = format!("voice-{}-{}.wav", asset.language, asset.line);
            fs::write(out.join(&file), &asset.wav)?;
            writeln!(
                source,
                "        (Language::{}, VoiceLine::{}) => Some(VoiceClip {{ wav: include_bytes!({file:?}), duration_ms: {} }}),",
                variant(&asset.language),
                line_variant(&asset.line),
                asset.duration_ms,
            )
            .expect("writing to a string never fails");
        }
        if assets.len() < catalog.languages.len() * LINE_IDS.len() {
            source.push_str("        _ => None,\n");
        }
        source.push_str("    }\n}\n");
    }
    fs::write(out.join("voice.rs"), source)
}

fn line_variant(line: &str) -> String {
    variant(&line.replace('_', "-"))
}
