use super::{Shards, child};
use crate::io::{CACHE, nfc};
use anyhow::{Context, Result, ensure};
use flate2::read::GzDecoder;
use roxmltree::{Document, ParsingOptions};
use serde_json::json;
use std::{
    collections::{BTreeSet, HashMap},
    fs::{self, File},
    io::{BufRead, BufReader},
    path::Path,
};
type Glosses = HashMap<String, (Vec<String>, String)>;
fn princeton() -> Result<Glosses> {
    let mut glosses = HashMap::new();
    let file = File::open(Path::new(CACHE).join("WNdb-3.0.tar.gz"))?;
    for entry in tar::Archive::new(GzDecoder::new(file)).entries()? {
        let entry = entry?;
        if !matches!(
            entry.path()?.to_str(),
            Some("dict/data.noun" | "dict/data.verb" | "dict/data.adj" | "dict/data.adv")
        ) {
            continue;
        }
        for line in BufReader::new(entry).lines() {
            let line = line?;
            if !line
                .get(..8)
                .is_some_and(|s| s.bytes().all(|c| c.is_ascii_digit()))
            {
                continue;
            }
            let (data, gloss) = line.split_once(" | ").context("expected WordNet gloss")?;
            let mut fields = data.split_whitespace();
            let offset = fields.next().unwrap();
            let pos = fields.nth(1).context("missing synset POS")?;
            let count = usize::from_str_radix(fields.next().context("missing word count")?, 16)?;
            let mut members = Vec::new();
            for _ in 0..count {
                let word = fields.next().context("missing synset member")?;
                let word = ["(a)", "(p)", "(ip)"]
                    .iter()
                    .find_map(|s| word.strip_suffix(s))
                    .unwrap_or(word);
                members.push(word.replace('_', " "));
                fields.next().context("missing lexical ID")?;
            }
            glosses.insert(
                format!("{offset}-{}", if pos == "s" { "a" } else { pos }),
                (members, gloss.trim().to_owned()),
            );
        }
    }
    Ok(glosses)
}

pub fn import(root: &Path) -> Result<()> {
    let input = fs::read_to_string(Path::new(CACHE).join("rown-3.0.lmf"))?;
    let doc = Document::parse_with_options(
        &input,
        ParsingOptions {
            allow_dtd: true,
            ..Default::default()
        },
    )?;
    let mut members = HashMap::<&str, BTreeSet<String>>::new();
    for entry in doc.descendants().filter(|n| n.has_tag_name("LexicalEntry")) {
        let written = child(entry, "Lemma")
            .and_then(|n| n.attribute("writtenForm"))
            .context("missing lemma")?;
        let word = nfc(&written
            .replace('_', " ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" "));
        for sense in entry.children().filter(|n| n.has_tag_name("Sense")) {
            members
                .entry(sense.attribute("synset").context("missing synset")?)
                .or_default()
                .insert(word.clone());
        }
    }
    let english = princeton()?;
    let mut shards = Shards::default();
    for syn in doc.descendants().filter(|n| n.has_tag_name("Synset")) {
        let id = syn.attribute("id").context("missing synset ID")?;
        let aligned = syn
            .attribute("ili")
            .and_then(|s| s.strip_prefix('i'))
            .is_some_and(|s| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit()));
        let key = id.strip_prefix("rown-").unwrap_or_default();
        let key = key
            .strip_suffix("-s")
            .map(|s| format!("{s}-a"))
            .unwrap_or_else(|| key.to_owned());
        let (translations, en) = if aligned {
            english.get(&key).cloned().unwrap_or_default()
        } else {
            Default::default()
        };
        shards.add(json!({
            "id": id,
            "pos": syn.attribute("partOfSpeech").context("missing POS")?,
            "words": members.remove(id).unwrap_or_default(),
            "ro": child(syn, "Definition").and_then(|n| n.text()).unwrap_or("").trim(),
            "translations": translations,
            "en": en
        }))?;
    }
    ensure!(members.is_empty(), "unresolved Romanian WordNet senses");
    shards.save(root, "synsets")
}
