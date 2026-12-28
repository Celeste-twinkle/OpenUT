//! Independent setup voice preference, separate from scanner configuration.

use std::{fs, io, path::Path};

use toml::Table;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SetupVoiceSettings {
    pub voice_guide: bool,
}

impl Default for SetupVoiceSettings {
    fn default() -> Self {
        Self { voice_guide: true }
    }
}

impl SetupVoiceSettings {
    pub fn parse(text: &str) -> Self {
        let voice_guide = toml::from_str::<Table>(text).ok().and_then(|table| {
            table
                .get("setup")?
                .as_table()?
                .get("voice_guide")?
                .as_bool()
        });
        Self {
            voice_guide: voice_guide.unwrap_or(Self::default().voice_guide),
        }
    }

    pub fn read(path: Option<&Path>) -> Self {
        path.and_then(|path| fs::read_to_string(path).ok())
            .map_or_else(Self::default, |text| Self::parse(&text))
    }

    pub fn set_voice_guide(path: &Path, value: bool) -> io::Result<()> {
        super::set_flag(path, "setup", "voice_guide", value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::RunConfig;
    use crate::paths::TestDirectory;
    use toml::Value;

    #[test]
    fn missing_or_mistyped_voice_flags_default_without_affecting_scanner_settings() {
        assert!(SetupVoiceSettings::parse("").voice_guide);
        let setup = "[setup]\nintro_s = 5\nlost_max_s = 15\n";
        let scanner = RunConfig::parse(setup).unwrap().setup;
        assert_eq!(scanner.intro_ms, 5_000);
        assert_eq!(scanner.lost_max_ms, 15_000);
        for (value, enabled) in [
            ("", true),
            ("voice_guide = false\n", false),
            ("voice_guide = true\n", true),
            ("voice_guide = 'false'\n", true),
            ("voice_guide = 0\n", true),
            ("voice_guide = []\n", true),
            ("voice_guide = {}\n", true),
        ] {
            let source = format!("{setup}{value}");
            assert_eq!(SetupVoiceSettings::parse(&source).voice_guide, enabled);
            assert_eq!(RunConfig::parse(&source).unwrap().setup, scanner);
        }
    }

    #[test]
    fn saving_creates_the_preference_and_keeps_other_toml_values() -> io::Result<()> {
        let directory = TestDirectory::new()?;
        let path = directory.0.join("config.toml");
        assert!(SetupVoiceSettings::read(Some(&path)).voice_guide);
        SetupVoiceSettings::set_voice_guide(&path, false)?;
        assert!(!SetupVoiceSettings::read(Some(&path)).voice_guide);

        let original = "log_dir = 'example'\n[setup]\nintro_s = 5\nfuture = [1, 2]\n[notify]\ndesktop = false\n[unknown]\nstyle = 'keep'\n";
        fs::write(&path, original)?;
        let mut expected: Table = toml::from_str(original).unwrap();
        expected["setup"]
            .as_table_mut()
            .unwrap()
            .insert("voice_guide".into(), Value::Boolean(false));
        SetupVoiceSettings::set_voice_guide(&path, false)?;
        assert_eq!(
            toml::from_str::<Table>(&fs::read_to_string(&path)?).unwrap(),
            expected
        );
        assert!(!SetupVoiceSettings::read(Some(&path)).voice_guide);
        SetupVoiceSettings::set_voice_guide(&path, true)?;
        assert!(SetupVoiceSettings::read(Some(&path)).voice_guide);
        Ok(())
    }

    #[test]
    fn an_invalid_config_is_not_replaced() -> io::Result<()> {
        let directory = TestDirectory::new()?;
        let path = directory.0.join("config.toml");
        for original in ["[setup", "setup = 23\n"] {
            fs::write(&path, original)?;
            assert!(SetupVoiceSettings::read(Some(&path)).voice_guide);
            assert!(SetupVoiceSettings::set_voice_guide(&path, false).is_err());
            assert_eq!(fs::read_to_string(&path)?, original);
        }
        Ok(())
    }
}
