use std::collections::{BTreeMap, BTreeSet};

use toml::{Table, Value};

use crate::catalog::{Catalog, SOURCE};
use crate::lock::hash;
use crate::problem::{Problem, Problems};

use super::{LINE_IDS, SCRIPT, parse_table};

#[derive(Debug)]
pub(super) struct Manifest {
    pub ready: BTreeSet<String>,
    pub lines: BTreeMap<String, Line>,
}

#[derive(Debug)]
pub(super) struct Line {
    pub max_s: f64,
    pub screen_hash: String,
    pub texts: BTreeMap<String, String>,
}

impl Manifest {
    pub fn parse(text: &str, catalog: &Catalog) -> Result<Self, Problems> {
        let mut document = parse_table(SCRIPT, text)?;
        let mut problems = Vec::new();
        let mut ready = BTreeSet::new();
        if let Some(Value::Table(settings)) = document.remove("_voice") {
            for field in settings.keys().filter(|field| field.as_str() != "ready") {
                problems.push(Problem::field(SCRIPT, "_voice", field, "知らない欄です"));
            }
            if let Some(languages) = settings.get("ready").and_then(Value::as_array) {
                for entry in languages {
                    match entry.as_str() {
                        Some(tag) if catalog.language(tag).is_some() => {
                            if !ready.insert(tag.to_owned()) {
                                problems.push(Problem::field(
                                    SCRIPT,
                                    "_voice",
                                    tag,
                                    "ready に 2 回以上書いてあります",
                                ));
                            }
                        }
                        Some(tag) => {
                            problems.push(Problem::field(SCRIPT, "_voice", tag, "知らない言語です"))
                        }
                        None => problems.push(Problem::field(
                            SCRIPT,
                            "_voice",
                            "ready",
                            "言語を文字列で指定してください",
                        )),
                    }
                }
            } else {
                problems.push(Problem::field(
                    SCRIPT,
                    "_voice",
                    "ready",
                    "言語の一覧を配列で指定してください",
                ));
            }
        } else {
            problems.push(Problem::item(
                SCRIPT,
                "_voice",
                "音声の設定を表で指定してください",
            ));
        }

        for name in LINE_IDS
            .iter()
            .filter(|name| !document.contains_key(**name))
        {
            problems.push(Problem::item(SCRIPT, name, "音声の項目がありません"));
        }
        let mut lines = BTreeMap::new();
        for (name, value) in document {
            if !LINE_IDS.contains(&name.as_str()) {
                problems.push(Problem::item(SCRIPT, &name, "知らない音声の項目です"));
                continue;
            }
            let Some(table) = value.as_table() else {
                problems.push(Problem::item(
                    SCRIPT,
                    &name,
                    "音声の項目を表で指定してください",
                ));
                continue;
            };
            if let Some(line) = parse_line(&name, table, catalog, &mut problems) {
                lines.insert(name, line);
            }
        }
        if problems.is_empty() {
            Ok(Self { ready, lines })
        } else {
            Err(Problems(problems))
        }
    }
}

fn parse_line(
    line: &str,
    table: &Table,
    catalog: &Catalog,
    problems: &mut Vec<Problem>,
) -> Option<Line> {
    let mut field_error =
        |field, message| problems.push(Problem::field(SCRIPT, line, field, message));
    for field in ["when", "meaning"] {
        if table
            .get(field)
            .and_then(Value::as_str)
            .is_none_or(|text| text.trim().is_empty())
        {
            field_error(field, "空でない文字列を指定してください");
        }
    }
    let max_s = table
        .get("max_s")
        .and_then(|value| {
            value
                .as_float()
                .or_else(|| value.as_integer().map(|n| n as f64))
        })
        .filter(|value| value.is_finite() && *value > 0.0);
    if max_s.is_none() {
        field_error("max_s", "長さの上限を正の秒数で指定してください");
    }
    let mut screen_texts = Vec::new();
    if let Some(sources) = table.get("screen").and_then(Value::as_array) {
        for source in sources {
            let entry = source.as_str().unwrap_or_default();
            let text = entry
                .split_once('.')
                .and_then(|(file, item)| catalog.find(file, item))
                .and_then(|(_, item)| item.texts.get(SOURCE));
            if let Some(text) = text {
                screen_texts.push(text.as_str());
            } else {
                problems.push(Problem::field(
                    SCRIPT,
                    line,
                    "screen",
                    format!("画面の日本語の項目 {source} を確認してください"),
                ));
            }
        }
    } else {
        field_error("screen", "画面の項目を配列で指定してください");
    }
    let mut texts = BTreeMap::new();
    for (field, value) in table {
        if matches!(field.as_str(), "when" | "meaning" | "screen" | "max_s") {
            continue;
        }
        if catalog.language(field).is_none() {
            problems.push(Problem::field(SCRIPT, line, field, "知らない欄です"));
        } else if let Some(text) = value
            .as_str()
            .filter(|text| !text.trim().is_empty() && !text.contains('|'))
        {
            texts.insert(field.to_owned(), text.to_owned());
        } else {
            problems.push(Problem::field(
                SCRIPT,
                line,
                field,
                "読み上げる文を指定してください。縦棒（|）は使えません",
            ));
        }
    }
    Some(Line {
        max_s: max_s?,
        // Hash the Japanese wording in the declared order, with a newline between entries.
        screen_hash: hash(&screen_texts.join("\n")),
        texts,
    })
}
