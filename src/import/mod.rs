mod dex;
mod wiktionary;
pub(crate) use wiktionary::english_pos;
mod wordnet;
use crate::io::{CACHE, digest, report, sources};
use anyhow::{Context, Result, ensure};
use quick_xml::{Reader, Writer, events::Event};
use roxmltree::{Document, Node};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{BufRead, BufWriter, Write},
    path::Path,
};
use tempfile::TempDir;
pub const TABLES: [&str; 8] = [
    "definitions",
    "entries",
    "lexemes",
    "english",
    "english_translations",
    "rowikt",
    "usage",
    "synsets",
];
#[derive(Ord, PartialOrd, Eq, PartialEq)]
enum Key {
    Number(i64),
    Word(String),
}

#[derive(Default)]
struct Shards {
    rows: BTreeMap<Key, String>,
}

impl Shards {
    fn add(&mut self, row: Value) -> Result<()> {
        let key = if let Some(n) = row["id"].as_i64() {
            Key::Number(n)
        } else {
            Key::Word(row["id"].as_str().context("missing row id")?.to_owned())
        };
        ensure!(
            self.rows
                .insert(key, serde_json::to_string(&row)?)
                .is_none(),
            "duplicate source id"
        );
        Ok(())
    }
    fn save(self, root: &Path, table: &str) -> Result<()> {
        let dir = root.join(table);
        fs::create_dir(&dir)?;
        let mut files = BTreeMap::new();
        for (key, line) in self.rows {
            let id = match key {
                Key::Number(n) => n.to_string(),
                Key::Word(word) => word,
            };
            let bucket = Sha256::digest(id.as_bytes())[0];
            let writer = match files.entry(bucket) {
                std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
                std::collections::btree_map::Entry::Vacant(e) => e.insert(BufWriter::new(
                    File::create(dir.join(format!("{bucket:02x}.jsonl")))?,
                )),
            };
            writeln!(writer, "{line}")?;
        }
        for writer in files.values_mut() {
            writer.flush()?;
        }
        Ok(())
    }
}

fn elements(
    src: impl BufRead,
    tag: &[u8],
    mut visit: impl FnMut(Node) -> Result<()>,
) -> Result<()> {
    let mut reader = Reader::from_reader(src);
    let mut buf = Vec::new();
    let mut fragment = Writer::new(Vec::new());
    let mut depth = 0;
    loop {
        let event = reader.read_event_into(&mut buf)?;
        if matches!(event, Event::Eof) {
            ensure!(depth == 0, "truncated XML record");
            break;
        }
        let starts = match &event {
            Event::Start(e) | Event::Empty(e) => e.local_name().as_ref() == tag,
            _ => false,
        };
        if depth > 0 || starts {
            match &event {
                Event::Start(_) => depth += 1,
                Event::End(_) => depth -= 1,
                _ => {}
            }
            fragment.write_event(event)?;
            if depth == 0 {
                let xml = std::str::from_utf8(fragment.get_ref())?;
                let doc = Document::parse(xml)?;
                visit(doc.root_element())?;
                fragment.get_mut().clear();
            }
        }
        buf.clear();
    }
    Ok(())
}

fn child<'a, 'i>(node: Node<'a, 'i>, tag: &str) -> Option<Node<'a, 'i>> {
    node.children().find(|n| n.has_tag_name(tag))
}

fn value<'a>(node: Node<'a, '_>, tag: &str) -> Result<&'a str> {
    Ok(child(node, tag)
        .with_context(|| format!("missing {tag}"))?
        .text()
        .unwrap_or(""))
}

pub fn manifest(root: &Path) -> Result<BTreeMap<String, String>> {
    let mut result = BTreeMap::new();
    for table in TABLES {
        for file in fs::read_dir(root.join(table))? {
            let path = file?.path();
            if path.extension().is_some_and(|ext| ext == "jsonl") {
                result.insert(
                    format!(
                        "data/{table}/{}",
                        path.file_name().unwrap().to_string_lossy()
                    ),
                    digest(path)?,
                );
            }
        }
    }
    Ok(result)
}

pub fn normalize(output: &Path) -> Result<()> {
    ensure!(
        !output.exists(),
        "catalog already exists at {}",
        output.display()
    );
    for (name, _, sha) in
        sources().filter(|(n, _, _)| !n.ends_with("-dev.conllu") && !n.ends_with("-test.conllu"))
    {
        ensure!(
            digest(Path::new(CACHE).join(name))? == sha,
            "source checksum mismatch: {name}"
        );
    }
    let parent = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let tmp = TempDir::new_in(parent)?;
    let root = tmp.path();
    dex::import(root)?;
    wiktionary::english(root)?;
    wiktionary::reverse(root)?;
    crate::corpus::training(root)?;
    wordnet::import(root)?;
    wiktionary::romanian(root)?;
    report(&root.join("manifest.json"), &json!(manifest(root)?))?;
    fs::rename(root, output)?;
    Ok(())
}

pub(super) fn save_usage(root: &Path, rows: impl Iterator<Item = Value>) -> Result<()> {
    let mut shards = Shards::default();
    for row in rows {
        shards.add(row)?;
    }
    shards.save(root, "usage")
}
