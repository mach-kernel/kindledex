use crate::io::{CACHE, digest, nfc, sources};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    collections::BTreeMap,
    fs::File,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;
pub const CORPORA: [&str; 3] = ["RRT", "Nonstandard", "SiMoNERo"];
pub const CONTENT: [&str; 4] = ["ADJ", "ADV", "NOUN", "VERB"];
pub fn tokens(
    corpus: &str,
    split: &str,
    mut visit: impl FnMut(&str, String, String, &str) -> Result<()>,
) -> Result<()> {
    let name = format!("{corpus}-{split}.conllu");
    let path = Path::new(CACHE).join(&name);
    let (_, _, pin) = sources()
        .find(|(n, _, _)| *n == name)
        .context("unknown treebank split")?;
    ensure!(digest(&path)? == pin, "treebank checksum mismatch: {name}");
    let mut collection = String::new();
    for line in BufReader::new(File::open(path)?).lines() {
        let line = line?;
        if let Some(doc) = line.strip_prefix("# newdoc id = ") {
            collection = doc.split('-').next().unwrap_or("").to_owned();
        }
        let mut fields = line.split('\t');
        let id = fields.next().unwrap_or("");
        if id.is_empty() || !id.bytes().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let form = fields.next().context("missing token")?;
        let lemma = fields.next().context("missing lemma")?;
        let pos = fields.next().context("missing POS")?;
        if lemma != "_" && !matches!(pos, "PUNCT" | "SYM") && form.chars().any(char::is_alphabetic)
        {
            visit(&collection, nfc(form), nfc(lemma), pos)?;
        }
    }
    Ok(())
}

pub fn training(root: &Path) -> Result<()> {
    let mut counts = BTreeMap::<String, BTreeMap<String, [usize; 3]>>::new();
    for (i, corpus) in CORPORA.iter().enumerate() {
        tokens(corpus, "train", |_, form, lemma, _| {
            counts
                .entry(form.to_lowercase())
                .or_default()
                .entry(lemma)
                .or_default()[i] += 1;
            Ok(())
        })?;
    }
    crate::import::save_usage(
        root,
        counts.into_iter().map(|(id, pairs)| {
            let mut rows = Vec::with_capacity(pairs.len());
            for (lemma, [modern, historical, medical]) in pairs {
                rows.push(json!({
                    "lemma": lemma,
                    "modern": modern,
                    "historical": historical,
                    "medical": medical
                }));
            }
            json!({"id":id,"counts":rows})
        }),
    )
}

#[derive(Clone, Copy, clap::ValueEnum, PartialEq, Eq)]
pub enum Split {
    Dev,
    Test,
    MedicalTest,
}

impl Split {
    pub fn observations(self) -> PathBuf {
        PathBuf::from(match self {
            Self::Dev => "benchmark/observations.tsv",
            Self::Test => "build/holdout.tsv",
            Self::MedicalTest => "build/medical-test.tsv",
        })
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Dev => "conformance",
            Self::Test => "holdout",
            Self::MedicalTest => "medical-test",
        }
    }
}

#[derive(Serialize, Deserialize)]
pub struct Observation {
    pub corpus: String,
    pub form: String,
    pub lemma: String,
    pub pos: String,
    pub n: u64,
}

pub fn freeze(split: Split) -> Result<()> {
    let output = split.observations();
    let mut tmp = NamedTempFile::new_in(output.parent().unwrap())?;
    let mut writer = csv::WriterBuilder::new()
        .delimiter(b'\t')
        .from_writer(&mut tmp);
    let mut counts = BTreeMap::new();
    let corpora = if split == Split::MedicalTest {
        &CORPORA[2..]
    } else {
        &CORPORA[..2]
    };
    for &corpus in corpora {
        tokens(
            corpus,
            if split == Split::Dev { "dev" } else { "test" },
            |_, form, lemma, pos| {
                *counts
                    .entry((corpus, form, lemma, pos.to_owned()))
                    .or_insert(0u64) += 1;
                Ok(())
            },
        )?;
    }
    for ((corpus, form, lemma, pos), n) in counts {
        writer.serialize(Observation {
            corpus: corpus.to_owned(),
            form,
            lemma,
            pos,
            n,
        })?;
    }
    writer.flush()?;
    drop(writer);
    tmp.persist(output)?;
    Ok(())
}
