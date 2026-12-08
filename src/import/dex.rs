use super::{Shards, child, elements, value};
use crate::io::{CACHE, nfc};
use anyhow::{Context, Result, ensure};
use flate2::read::MultiGzDecoder;
use roxmltree::Node;
use serde_json::json;
use std::{
    collections::{BTreeSet, HashMap},
    fs::File,
    io::BufReader,
    path::Path,
};
fn records(name: &str, tag: &[u8], visit: impl FnMut(Node) -> Result<()>) -> Result<()> {
    let path = Path::new(CACHE)
        .join("2026-12-05")
        .join(format!("{name}.xml.gz"));
    elements(
        BufReader::new(MultiGzDecoder::new(File::open(path)?)),
        tag,
        visit,
    )
}

fn id(node: Node, attr: &str) -> Result<i64> {
    Ok(node
        .attribute(attr)
        .context("missing dexonline id")?
        .parse()?)
}

fn links(file: &str, key: &str, target: &str) -> Result<HashMap<i64, BTreeSet<i64>>> {
    let mut links = HashMap::<_, BTreeSet<_>>::new();
    records(file, b"Map", |n| {
        links.entry(id(n, key)?).or_default().insert(id(n, target)?);
        Ok(())
    })?;
    Ok(links)
}

fn form(s: &str) -> String {
    let mut result = String::new();
    for c in s.chars() {
        if c == '\'' {
            if result.ends_with('\\') {
                result.pop();
                result.push(c);
            }
        } else {
            result.push(c);
        }
    }
    nfc(&result)
}

pub fn import(root: &Path) -> Result<()> {
    let mut defs = Shards::default();
    records("definitions", b"Definition", |n| {
        let source: i32 = value(n, "SourceId")?.parse()?;
        ensure!(matches!(source, 1 | 2), "unexpected DEX source {source}");
        defs.add(json!({
            "id": id(n, "id")?,
            "source": source,
            "contributor": child(n, "UserName").map(|v| v.text().unwrap_or("")),
            "body": value(n, "Text")?
        }))
    })?;
    defs.save(root, "definitions")?;
    let mut definitions = links("edm", "entryId", "definitionId")?;
    let mut entries = Shards::default();
    records("entries", b"Entry", |n| {
        let key = id(n, "id")?;
        entries.add(json!({"id":key,"label":value(n,"Description")?,"defs":definitions.remove(&key).unwrap_or_default()}))
    })?;
    entries.save(root, "entries")?;
    let mut entries = links("elm", "lexemId", "entryId")?;
    let mut lexemes = Shards::default();
    records("lexems", b"Lexem", |n| {
        let key = id(n, "id")?;
        let forms: BTreeSet<_> = n
            .children()
            .filter(|n| n.has_tag_name("InflectedForm"))
            .filter_map(|n| child(n, "Form")?.text())
            .map(form)
            .collect();
        lexemes.add(json!({
            "id": key,
            "word": form(value(n, "Form")?),
            "entries": entries.remove(&key).unwrap_or_default(),
            "forms": forms
        }))
    })?;
    lexemes.save(root, "lexemes")
}
