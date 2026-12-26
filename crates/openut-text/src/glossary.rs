//! Terminology checks, separate from rendering and fallback selection.
use std::collections::{BTreeMap, BTreeSet};

use toml::de::{DeTable, DeValue};

use crate::catalog::{Language, TextFile, strings, tables};
use crate::problem::Problem;

const FILE: &str = "glossary.toml";

struct Term {
    name: String,
    ja: Vec<String>,
    names: BTreeMap<String, Vec<String>>,
    avoid: BTreeMap<String, Vec<String>>,
    test: bool,
}

fn word_list(value: DeValue<'_>) -> Option<Vec<String>> {
    let values = strings(value)?;
    (!values.is_empty() && values.iter().all(|value| !value.trim().is_empty())).then_some(values)
}

fn language_lists(
    table: DeTable<'_>,
    languages: &[Language],
    term: &str,
    field: &str,
    problems: &mut Vec<Problem>,
) -> BTreeMap<String, Vec<String>> {
    let mut lists = BTreeMap::new();
    for (tag, value) in table {
        let tag = tag.into_inner().into_owned();
        if tag == "ja" || !languages.iter().any(|language| language.tag == tag) {
            problems.push(Problem::field(
                FILE,
                term,
                field,
                format!("`{tag}` は訳の言語にありません"),
            ));
        } else if let Some(words) = word_list(value.into_inner()) {
            lists.insert(tag, words);
        } else {
            problems.push(Problem::field(
                FILE,
                term,
                field,
                "空でない語の文字列を並べてください",
            ));
        }
    }
    lists
}

fn parse(text: &str, languages: &[Language], problems: &mut Vec<Problem>) -> Vec<Term> {
    let mut terms = Vec::new();
    for (name, table) in tables(FILE, text, problems) {
        if name.starts_with('_') {
            continue;
        }
        let mut term = Term {
            name,
            ja: Vec::new(),
            names: BTreeMap::new(),
            avoid: BTreeMap::new(),
            test: true,
        };
        let mut also = BTreeMap::new();
        for (field, value) in table {
            let field = field.into_inner();
            let value = value.into_inner();
            match field.as_ref() {
                "ja" => match word_list(value) {
                    Some(words) => term.ja = words,
                    None => problems.push(Problem::field(
                        FILE,
                        &term.name,
                        "ja",
                        "空でない日本語の用語を並べてください",
                    )),
                },
                "test" => match value {
                    DeValue::Boolean(value) => term.test = value,
                    _ => problems.push(Problem::field(
                        FILE,
                        &term.name,
                        "test",
                        "`true` か `false` を書いてください",
                    )),
                },
                "also" | "avoid" => match value {
                    DeValue::Table(table) => {
                        let lists = language_lists(table, languages, &term.name, &field, problems);
                        if field == "also" {
                            also = lists;
                        } else {
                            term.avoid = lists;
                        }
                    }
                    _ => problems.push(Problem::field(
                        FILE,
                        &term.name,
                        &field,
                        "言語ごとに語を並べた表で書いてください",
                    )),
                },
                "source" | "note" | "draft" => {}
                tag if languages.iter().any(|language| language.tag == tag) => match value {
                    DeValue::String(value) if !value.trim().is_empty() => {
                        term.names.insert(tag.to_owned(), vec![value.into_owned()]);
                    }
                    _ => problems.push(Problem::field(
                        FILE,
                        &term.name,
                        tag,
                        "空でない文字列で書いてください",
                    )),
                },
                _ => problems.push(Problem::field(
                    FILE,
                    &term.name,
                    &field,
                    "知らない欄か、languages.toml にない言語です",
                )),
            }
        }
        if term.ja.is_empty() {
            problems.push(Problem::field(
                FILE,
                &term.name,
                "ja",
                "日本語の用語がありません",
            ));
        }
        for (language, words) in also {
            term.names.entry(language).or_default().extend(words);
        }
        terms.push(term);
    }
    terms
}

fn normalize(text: &str, language: &str) -> String {
    let text = text.replace('\u{a0}', " ");
    if language == "en" {
        text.to_lowercase()
    } else {
        text
    }
}

fn required(terms: &[Term], japanese: &str) -> BTreeSet<usize> {
    let japanese = japanese.replace(['|', '\n'], "");
    let mut aliases: Vec<_> = terms
        .iter()
        .enumerate()
        .flat_map(|(index, term)| term.ja.iter().map(move |word| (index, word)))
        .collect();
    aliases.sort_by(|(ai, a), (bi, b)| {
        b.chars()
            .count()
            .cmp(&a.chars().count())
            .then(a.cmp(b))
            .then(ai.cmp(bi))
    });
    let mut covered = vec![false; japanese.len()];
    let mut found = BTreeSet::new();
    for (index, word) in aliases {
        for (start, _) in japanese.match_indices(word.as_str()) {
            let range = start..start + word.len();
            if covered[range.clone()].iter().all(|value| !value) {
                covered[range].fill(true);
                found.insert(index);
            }
        }
    }
    found
}

pub(crate) fn check(
    text: &str,
    files: &[TextFile],
    languages: &[Language],
    problems: &mut Vec<Problem>,
) {
    let before = problems.len();
    let terms = parse(text, languages, problems);
    if problems.len() != before {
        return;
    }
    for file in files {
        for item in &file.items {
            let required = required(&terms, &item.texts["ja"]);
            for (language, translation) in item
                .texts
                .iter()
                .filter(|(language, _)| language.as_str() != "ja")
            {
                let translated = normalize(translation, language);
                // Avoided words apply even without a Japanese term, with
                // test=false, or with an explicit context exception.
                for term in &terms {
                    if let Some(word) = term.avoid.get(language).and_then(|words| {
                        words
                            .iter()
                            .find(|word| translated.contains(&normalize(word, language)))
                    }) {
                        problems.push(Problem::field(
                            &format!("{}.toml", file.name),
                            &item.name,
                            language,
                            format!(
                                "用語 `{}` の使わない言い方 `{word}` が入っています",
                                term.name
                            ),
                        ));
                    }
                }
                if item.glossary_skip.is_some() {
                    continue;
                }
                for &index in &required {
                    let term = &terms[index];
                    if term.test
                        && let Some(names) = term.names.get(language)
                        && !names
                            .iter()
                            .any(|word| translated.contains(&normalize(word, language)))
                    {
                        problems.push(Problem::field(
                            &format!("{}.toml", file.name),
                            &item.name,
                            language,
                            format!(
                                "用語 `{}` の呼び名が入っていません（{}）",
                                term.name,
                                names.join(" / ")
                            ),
                        ));
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
