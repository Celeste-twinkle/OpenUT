use std::ffi::OsStr;
use std::fs;
use std::io::{self, BufRead, BufReader};
use std::path::Path;

use crate::lock::hash_bytes;

const GUIDE_DIR: &str = "docs/guide";

/// Report only translations whose recorded source hash no longer matches.
pub(crate) fn report(root: &Path) -> io::Result<String> {
    let mut stale = Vec::new();
    scan(root, Path::new(GUIDE_DIR), &mut stale)?;
    stale.sort_unstable();
    Ok(stale.into_iter().map(|path| path + "\n").collect())
}

fn scan(root: &Path, dir: &Path, stale: &mut Vec<String>) -> io::Result<()> {
    for entry in fs::read_dir(root.join(dir))? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let page = dir.join(entry.file_name());
        if kind.is_dir() {
            scan(root, &page, stale)?;
        } else if kind.is_file() && page.extension() == Some(OsStr::new("md")) {
            let mut head = String::new();
            BufReader::new(fs::File::open(entry.path())?).read_line(&mut head)?;
            let Some((source, recorded)) = source_mark(head.trim_end()) else {
                continue;
            };
            if source != page && changed(&root.join(source), recorded)? {
                stale.push(
                    page.iter()
                        .map(OsStr::to_string_lossy)
                        .collect::<Vec<_>>()
                        .join("/"),
                );
            }
        }
    }
    Ok(())
}

fn source_mark(line: &str) -> Option<(&Path, &str)> {
    let (source, hash) = line
        .strip_prefix("<!-- source: ")?
        .strip_suffix(" -->")?
        .rsplit_once(" sha256:")?;
    if hash.len() != 12
        || !hash
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    {
        return None;
    }

    // The Japanese originals are the top-level guide pages, README and changelog.
    let source = Path::new(source);
    let japanese_guide = source.parent() == Some(Path::new(GUIDE_DIR))
        && source.extension() == Some(OsStr::new("md"))
        && source
            .file_name()
            .and_then(OsStr::to_str)
            .is_some_and(|name| !name.contains(['\\', ':']));
    (japanese_guide || [Path::new("README.md"), Path::new("CHANGELOG.md")].contains(&source))
        .then_some((source, hash))
}

fn changed(source: &Path, recorded: &str) -> io::Result<bool> {
    match fs::symlink_metadata(source) {
        Ok(metadata) if metadata.is_file() => Ok(hash_bytes(&fs::read(source)?) != recorded),
        Ok(_) => Ok(false),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}
