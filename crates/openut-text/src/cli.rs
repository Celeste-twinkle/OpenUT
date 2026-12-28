//! The command for the people who write, translate and review the texts.

use std::fs;
use std::path::Path;

use crate::TEXT_DIR;
use crate::catalog::{Catalog, LOCK, SOURCE};
use crate::guide;
use crate::table::table;
use crate::usage::unused;
use crate::voice;

pub const USAGE: &str = "\
使い方:
  cargo run -p openut-text -- check
      文言と音声のファイルを検査し、コードで使っていない文言を一覧に出します
  cargo run -p openut-text -- table --language <言語> [--blind]
      訳の一覧を出します。--blind を付けると、番号、場所、訳文だけを出します
  cargo run -p openut-text -- accept --language <言語> <ファイル>.<項目>...
      訳が、いまの日本語に合っていることを記録します
  cargo run -p openut-text -- guide
      もとの日本語が変わったページを一覧に出します
  cargo run -p openut-text -- voice record --language <言語> --model <名前> --revision <版> --reference <SHA-256> [項目 ...]
      読み上げる文と WAV を検査し、記録します
  cargo run -p openut-text -- voice accept --language <言語> <項目>...
      画面の文が変わっても音声の意味が合っていることを記録します";

/// Run one command on the repository at `root` and return what to print.
pub fn run(args: &[String], root: &Path) -> Result<String, String> {
    let dir = root.join(TEXT_DIR);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["check"] => check(&dir, root),
        ["table", "--language", language] => {
            let catalog = Catalog::read(&dir).map_err(|error| error.to_string())?;
            table(&catalog, language, false)
        }
        ["table", "--language", language, "--blind"] => {
            let catalog = Catalog::read(&dir).map_err(|error| error.to_string())?;
            table(&catalog, language, true)
        }
        ["accept", "--language", language, items @ ..] => accept(&dir, language, items),
        ["guide"] => {
            guide::report(root).map_err(|error| format!("ガイドを読めませんでした（{error}）"))
        }
        [
            "voice",
            "record",
            "--language",
            language,
            "--model",
            model,
            "--revision",
            revision,
            "--reference",
            reference,
            items @ ..,
        ] => {
            let catalog = Catalog::read(&dir).map_err(|error| error.to_string())?;
            voice::record(
                &root.join(voice::VOICE_DIR),
                &catalog,
                language,
                model,
                revision,
                reference,
                items,
            )
            .map_err(|error| error.to_string())?;
            Ok("音声の記録を更新しました。\n".to_owned())
        }
        ["voice", "accept", "--language", _] => Err(format!(
            "確認した音声の項目を、1 つずつ指定してください。\n{USAGE}"
        )),
        ["voice", "accept", "--language", language, items @ ..] => {
            let catalog = Catalog::read(&dir).map_err(|error| error.to_string())?;
            voice::accept(&root.join(voice::VOICE_DIR), &catalog, language, items)
                .map_err(|error| error.to_string())?;
            Ok("画面の文の記録を更新しました。\n".to_owned())
        }
        _ => Err(USAGE.to_owned()),
    }
}

fn check(dir: &Path, root: &Path) -> Result<String, String> {
    let catalog = Catalog::read_current(dir).map_err(|error| error.to_string())?;
    voice::check(&root.join(voice::VOICE_DIR), &catalog).map_err(|error| error.to_string())?;
    let unused =
        unused(&catalog, root).map_err(|error| format!("コードを読めませんでした（{error}）"))?;
    let mut report = "問題は見つかりませんでした。\n".to_owned();
    if !unused.is_empty() {
        report.push_str("使っていない項目:\n");
        for item in unused {
            report.push_str(&format!("  {item}\n"));
        }
    }
    Ok(report)
}

/// Every item is checked before the file is written, so a mistake changes nothing.
fn accept(dir: &Path, language: &str, items: &[&str]) -> Result<String, String> {
    if items.is_empty() {
        return Err(format!(
            "確認した項目の名前を、1 つずつ指定してください。\n{USAGE}"
        ));
    }
    let mut catalog = Catalog::read(dir).map_err(|error| error.to_string())?;
    if language == SOURCE || catalog.language(language).is_none() {
        return Err(format!("`{language}` の訳はありません"));
    }
    let mut lock = std::mem::take(&mut catalog.lock);
    for name in items {
        let (file, item) = name
            .split_once('.')
            .and_then(|(file, item)| catalog.find(file, item))
            .ok_or_else(|| format!("`{name}` という項目はありません"))?;
        if file.translation(item, language).is_none() {
            return Err(format!("`{name}` に `{language}` の訳がありません"));
        }
        lock.set(language, &file.name, &item.name, &item.texts[SOURCE]);
    }
    lock.prune(&catalog);
    fs::write(dir.join(LOCK), lock.render())
        .map_err(|error| format!("{LOCK} に書けませんでした（{error}）"))?;
    Ok(format!("{LOCK} に {} 件を記録しました。\n", items.len()))
}

#[cfg(test)]
mod tests;
