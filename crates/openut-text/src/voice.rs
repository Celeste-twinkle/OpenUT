//! Read and validate setup voice assets (docs/design/setup-voice.md, chapters 4 and 5).

mod manifest;
mod records;
mod wav;

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::Path;

use toml::Table;

use crate::lock::hash;
use crate::{Catalog, Problem, Problems};
use manifest::{Line, Manifest};
use records::{LanguageRecord, LineRecord, Model, Records, is_hash, wav_hash};

/// Location of the voice manifest, the lock file and voice assets.
pub const VOICE_DIR: &str = "docs/design/ui/voice";
const SCRIPT: &str = "script.toml";
const LOCK: &str = "lock.toml";

/// IDs of the setup voice lines, in the order given by setup-voice.md §4.
pub const LINE_IDS: &[&str] = &[
    "identify",
    "hold_still",
    "center",
    "center_level",
    "crouch",
    "scan_first",
    "scan_next",
    "swing_up",
    "swing_down",
    "swing_left",
    "swing_right",
    "resume",
    "turn_right",
    "turn_left",
    "turn_computer_left",
    "turn_computer_behind",
    "turn_computer_right",
    "stand_up",
    "scan_finished",
    "tracking_lost",
    "saved",
    "save_unknown",
    "stopped",
];

/// A checked WAV for a released language that is ready to use.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Asset {
    pub language: String,
    pub line: String,
    pub duration_ms: u32,
    pub wav: Vec<u8>,
}

/// Check the voice files. Return only the assets that can be included in a release.
pub fn check(dir: &Path, catalog: &Catalog) -> Result<Vec<Asset>, Problems> {
    let (manifest, lock) = read(dir, catalog)?;
    let mut assets = Vec::new();
    let mut problems = Vec::new();
    for language in &catalog.languages {
        let tag = language.tag.as_str();
        let ready = manifest.ready.contains(tag);
        for (name, line) in &manifest.lines {
            match check_line(dir, &lock, tag, name, line, ready) {
                Ok(Some((wav, duration_ms))) if ready && language.released => assets.push(Asset {
                    language: tag.to_owned(),
                    line: name.to_owned(),
                    duration_ms,
                    wav,
                }),
                Ok(_) => {}
                Err(problem) => problems.push(problem),
            }
        }
    }
    if problems.is_empty() {
        Ok(assets)
    } else {
        Err(Problems(problems))
    }
}

/// The selected language must have valid text and WAVs for the requested lines.
/// With no lines specified, record the whole language.
pub fn record(
    dir: &Path,
    catalog: &Catalog,
    language: &str,
    model: &str,
    revision: &str,
    reference: &str,
    lines: &[&str],
) -> Result<(), Problems> {
    validate_language(catalog, language)?;
    let lines = selected(if lines.is_empty() { LINE_IDS } else { lines }, language)?;
    let model = if !model.trim().is_empty() && !revision.trim().is_empty() && is_hash(reference, 64)
    {
        Model {
            name: model.to_owned(),
            revision: revision.to_owned(),
            reference: reference.to_ascii_lowercase(),
        }
    } else {
        return Err(Problems(vec![Problem::item(
            LOCK,
            language,
            "モデル名、版、参照音声の SHA-256（64 桁）を指定してください",
        )]));
    };
    let (manifest, mut lock) = read(dir, catalog)?;
    let mut updates = Vec::new();
    for name in &lines {
        let line = lookup(&manifest, name, language)?;
        let wav = required_wave(dir, language, name)?;
        wav::duration_ms(&wav, line.max_s).map_err(|error| wave_error(language, name, error))?;
        let next = line_record(line, language, name, &wav)?;
        if lock
            .0
            .get(language)
            .and_then(|record| record.lines.get(*name))
            .is_some_and(|old| old.text != next.text && old.wav == next.wav)
        {
            return Err(wave_error(
                language,
                name,
                "読み上げる文が変わりました。WAV を作り直してから記録してください",
            ));
        }
        updates.push((*name, next));
    }
    let record = lock
        .0
        .entry(language.to_owned())
        .or_insert_with(|| LanguageRecord {
            model: model.clone(),
            lines: Default::default(),
        });
    if model != record.model && record.lines.keys().any(|key| !lines.contains(key.as_str())) {
        return Err(Problems(vec![Problem::item(
            LOCK,
            language,
            "モデルまたは参照音声を変更するときは、記録済みの項目をすべて指定してください",
        )]));
    }
    record.model = model;
    record.lines.extend(
        updates
            .into_iter()
            .map(|(name, record)| (name.to_owned(), record)),
    );
    write_lock(dir, &lock)
}

/// Accept new Japanese screen wording without changing the spoken text or WAV record.
pub fn accept(
    dir: &Path,
    catalog: &Catalog,
    language: &str,
    lines: &[&str],
) -> Result<(), Problems> {
    validate_language(catalog, language)?;
    let lines = selected(lines, language)?;
    let (manifest, mut lock) = read(dir, catalog)?;
    let record = lock.0.get_mut(language).ok_or_else(|| {
        Problems(vec![Problem::item(
            LOCK,
            language,
            "音声の記録がありません",
        )])
    })?;
    for name in lines {
        let line = lookup(&manifest, name, language)?;
        let current = line_record(line, language, name, &required_wave(dir, language, name)?)?;
        let stored = record
            .lines
            .get_mut(name)
            .ok_or_else(|| missing_record(language, name))?;
        check_spoken_and_wav(stored, &current, language, name)?;
        stored.screen = current.screen;
    }
    write_lock(dir, &lock)
}

fn check_line(
    dir: &Path,
    lock: &Records,
    language: &str,
    name: &str,
    line: &Line,
    ready: bool,
) -> Result<Option<(Vec<u8>, u32)>, Problem> {
    if ready && !line.texts.contains_key(language) {
        return Err(missing_text(language, name));
    }
    let wav = match fs::read(path(dir, language, name)) {
        Ok(wav) => wav,
        Err(error) if error.kind() == io::ErrorKind::NotFound && !ready => return Ok(None),
        Err(error) => {
            return Err(wave_problem(
                language,
                name,
                format!("WAV を読めませんでした（{error}）"),
            ));
        }
    };
    let duration_ms =
        wav::duration_ms(&wav, line.max_s).map_err(|error| wave_problem(language, name, error))?;
    if ready {
        let stored = lock
            .0
            .get(language)
            .and_then(|record| record.lines.get(name))
            .ok_or_else(|| {
                Problem::field(
                    LOCK,
                    name,
                    language,
                    "音声の記録がありません。voice record で記録してください",
                )
            })?;
        let current = current_record(line, language, name, &wav)?;
        verify_content(stored, &current, language, name)?;
        if stored.screen != current.screen {
            return Err(Problem::field(
                LOCK,
                name,
                language,
                "画面の日本語の記録と一致しません。意味が同じなら voice accept で記録してください",
            ));
        }
    }
    Ok(Some((wav, duration_ms)))
}

fn current_record(
    line: &Line,
    language: &str,
    name: &str,
    wav: &[u8],
) -> Result<LineRecord, Problem> {
    let text = line
        .texts
        .get(language)
        .ok_or_else(|| missing_text(language, name))?;
    Ok(LineRecord {
        text: hash(text),
        screen: line.screen_hash.clone(),
        wav: wav_hash(wav),
    })
}

fn line_record(
    line: &Line,
    language: &str,
    name: &str,
    wav: &[u8],
) -> Result<LineRecord, Problems> {
    current_record(line, language, name, wav).map_err(|problem| Problems(vec![problem]))
}

fn verify_content(
    stored: &LineRecord,
    current: &LineRecord,
    language: &str,
    name: &str,
) -> Result<(), Problem> {
    if stored.text != current.text {
        return Err(Problem::field(
            LOCK,
            name,
            language,
            "読み上げる文の記録と一致しません。WAV を作り直してから voice record で記録してください",
        ));
    }
    if stored.wav != current.wav {
        return Err(Problem::field(
            LOCK,
            name,
            language,
            "WAV の記録と一致しません。voice record で記録してください",
        ));
    }
    Ok(())
}

fn check_spoken_and_wav(
    stored: &LineRecord,
    current: &LineRecord,
    language: &str,
    name: &str,
) -> Result<(), Problems> {
    verify_content(stored, current, language, name).map_err(|problem| Problems(vec![problem]))
}

fn path(dir: &Path, language: &str, name: &str) -> std::path::PathBuf {
    dir.join(language).join(format!("{name}.wav"))
}

fn required_wave(dir: &Path, language: &str, name: &str) -> Result<Vec<u8>, Problems> {
    fs::read(path(dir, language, name))
        .map_err(|error| wave_error(language, name, format!("WAV を読めませんでした（{error}）")))
}

fn missing_text(language: &str, name: &str) -> Problem {
    Problem::field(SCRIPT, name, language, "読み上げる文がありません")
}

fn missing_record(language: &str, name: &str) -> Problems {
    Problems(vec![Problem::field(
        LOCK,
        name,
        language,
        "音声の記録がありません",
    )])
}

fn wave_problem(language: &str, name: &str, error: impl Into<String>) -> Problem {
    Problem::field(&format!("{language}/{name}.wav"), name, language, error)
}

fn wave_error(language: &str, name: &str, error: impl Into<String>) -> Problems {
    Problems(vec![wave_problem(language, name, error)])
}

fn selected<'a>(lines: &[&'a str], language: &str) -> Result<BTreeSet<&'a str>, Problems> {
    if lines.is_empty() {
        return Err(Problems(vec![Problem::item(
            LOCK,
            language,
            "項目の名前を指定してください",
        )]));
    }
    let mut seen = BTreeSet::new();
    for name in lines {
        if !LINE_IDS.contains(name) {
            return Err(Problems(vec![Problem::field(
                SCRIPT,
                name,
                language,
                "知らない音声の項目です",
            )]));
        }
        if !seen.insert(*name) {
            return Err(Problems(vec![Problem::field(
                SCRIPT,
                name,
                language,
                "同じ項目が 2 回以上指定されています",
            )]));
        }
    }
    Ok(seen)
}

fn lookup<'a>(manifest: &'a Manifest, name: &str, language: &str) -> Result<&'a Line, Problems> {
    manifest.lines.get(name).ok_or_else(|| {
        Problems(vec![Problem::field(
            SCRIPT,
            name,
            language,
            "音声の項目がありません",
        )])
    })
}

fn validate_language(catalog: &Catalog, tag: &str) -> Result<(), Problems> {
    if catalog.language(tag).is_some() {
        Ok(())
    } else {
        Err(Problems(vec![Problem::item(
            SCRIPT,
            tag,
            "知らない言語です",
        )]))
    }
}

fn read(dir: &Path, catalog: &Catalog) -> Result<(Manifest, Records), Problems> {
    let manifest = Manifest::parse(&read_file(dir, SCRIPT)?, catalog)?;
    let lock = Records::parse(&read_file(dir, LOCK)?, catalog)?;
    Ok((manifest, lock))
}

fn read_file(dir: &Path, file: &str) -> Result<String, Problems> {
    fs::read_to_string(dir.join(file)).map_err(|error| {
        Problems(vec![Problem::file(
            file,
            format!("読めませんでした（{error}）"),
        )])
    })
}

fn parse_table(file: &str, text: &str) -> Result<Table, Problems> {
    toml::from_str(text).map_err(|error| {
        Problems(vec![Problem::file(
            file,
            format!("TOML として読めませんでした（{error}）"),
        )])
    })
}

fn write_lock(dir: &Path, lock: &Records) -> Result<(), Problems> {
    fs::write(dir.join(LOCK), lock.render()).map_err(|error| {
        Problems(vec![Problem::file(
            LOCK,
            format!("書けませんでした（{error}）"),
        )])
    })
}

#[cfg(test)]
mod tests;
