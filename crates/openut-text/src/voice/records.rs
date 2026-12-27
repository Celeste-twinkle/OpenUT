use std::collections::BTreeMap;
use std::fmt::Write as _;

use sha2::{Digest, Sha256};
use toml::{Table, Value};

use crate::{Catalog, Problem, Problems};

use super::{LINE_IDS, LOCK, parse_table};

const HEADER: &str = "\
# 音声の出どころと、読み上げる文・画面の文・WAV の SHA-256 を記録します。
# cargo run -p openut-text -- voice record --language <言語> --model <名前> --revision <版> --reference <SHA-256>
# cargo run -p openut-text -- voice accept --language <言語> <項目>
";

#[derive(Debug, Default)]
pub(super) struct Records(pub BTreeMap<String, LanguageRecord>);

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Model {
    pub name: String,
    pub revision: String,
    pub reference: String,
}

#[derive(Debug)]
pub(super) struct LanguageRecord {
    pub model: Model,
    pub lines: BTreeMap<String, LineRecord>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct LineRecord {
    pub text: String,
    pub screen: String,
    pub wav: String,
}

impl Records {
    pub fn parse(text: &str, catalog: &Catalog) -> Result<Self, Problems> {
        let document = parse_table(LOCK, text)?;
        let mut problems = Vec::new();
        let mut records = BTreeMap::new();
        for (language, value) in document {
            if catalog.language(&language).is_none() {
                problems.push(Problem::item(LOCK, &language, "知らない言語です"));
                continue;
            }
            let Some(table) = value.as_table() else {
                problems.push(Problem::item(
                    LOCK,
                    &language,
                    "言語の記録を表で指定してください",
                ));
                continue;
            };
            if let Some(record) = parse_language(&language, table, &mut problems) {
                records.insert(language, record);
            }
        }
        if problems.is_empty() {
            Ok(Self(records))
        } else {
            Err(Problems(problems))
        }
    }

    pub fn render(&self) -> String {
        let mut text = HEADER.to_owned();
        for (tag, record) in &self.0 {
            let quote = |x: &str| Value::String(x.to_owned());
            // Writing to String never fails.
            let _ = write!(
                text,
                "\n[{tag}]\nmodel = {}\nrevision = {}\nreference = {}\n",
                quote(&record.model.name),
                quote(&record.model.revision),
                quote(&record.model.reference)
            );
            for (name, line) in &record.lines {
                let _ = write!(
                    text,
                    "\n[{tag}.lines.{name}]\ntext = \"{}\"\nscreen = \"{}\"\nwav = \"{}\"\n",
                    line.text, line.screen, line.wav
                );
            }
        }
        text
    }
}

fn parse_language(tag: &str, table: &Table, problems: &mut Vec<Problem>) -> Option<LanguageRecord> {
    for field in table
        .keys()
        .filter(|x| !matches!(x.as_str(), "model" | "revision" | "reference" | "lines"))
    {
        problems.push(Problem::field(LOCK, tag, field, "知らない欄です"));
    }
    let name = nonempty(table, "model");
    let revision = nonempty(table, "revision");
    let reference = nonempty(table, "reference").filter(|s| is_hash(s, 64));
    for (field, is_missing, error) in [
        ("model", name.is_none(), "モデル名を指定してください"),
        (
            "revision",
            revision.is_none(),
            "モデルの版を指定してください",
        ),
        (
            "reference",
            reference.is_none(),
            "参照音声の SHA-256 を 64 桁で指定してください",
        ),
    ] {
        if is_missing {
            problems.push(Problem::field(LOCK, tag, field, error));
        }
    }
    let mut lines = BTreeMap::new();
    if let Some(value) = table.get("lines") {
        let Some(entries) = value.as_table() else {
            problems.push(Problem::field(
                LOCK,
                tag,
                "lines",
                "項目の記録を表で指定してください",
            ));
            return None;
        };
        for (name, value) in entries {
            if !LINE_IDS.contains(&name.as_str()) {
                problems.push(Problem::field(LOCK, name, tag, "知らない音声の項目です"));
                continue;
            }
            if let Some(record) = parse_line(tag, name, value, problems) {
                lines.insert(name.to_owned(), record);
            }
        }
    }
    Some(LanguageRecord {
        model: Model {
            name: name?.to_owned(),
            revision: revision?.to_owned(),
            reference: reference?.to_ascii_lowercase(),
        },
        lines,
    })
}

fn parse_line(
    tag: &str,
    name: &str,
    value: &Value,
    problems: &mut Vec<Problem>,
) -> Option<LineRecord> {
    let Some(table) = value.as_table() else {
        problems.push(Problem::field(
            LOCK,
            name,
            tag,
            "音声の記録を表で指定してください",
        ));
        return None;
    };
    for field in table
        .keys()
        .filter(|x| !matches!(x.as_str(), "text" | "screen" | "wav"))
    {
        problems.push(Problem::field(
            LOCK,
            name,
            tag,
            format!("知らない欄です: {field}"),
        ));
    }
    let mut digest = |field, len| {
        let value = nonempty(table, field).filter(|s| is_hash(s, len));
        if value.is_none() {
            problems.push(Problem::field(
                LOCK,
                name,
                tag,
                format!("{field} の SHA-256 を {len} 桁で指定してください"),
            ));
        }
        value.map(str::to_ascii_lowercase)
    };
    let text = digest("text", 12);
    let screen = digest("screen", 12);
    let wav = digest("wav", 64);
    Some(LineRecord {
        text: text?,
        screen: screen?,
        wav: wav?,
    })
}

fn nonempty<'a>(table: &'a Table, field: &str) -> Option<&'a str> {
    table
        .get(field)?
        .as_str()
        .filter(|value| !value.trim().is_empty())
}

pub(super) fn is_hash(text: &str, digits: usize) -> bool {
    text.len() == digits && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

pub(super) fn wav_hash(wav: &[u8]) -> String {
    Sha256::digest(wav)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
