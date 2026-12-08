use super::{Shards, child, elements, value};
use crate::io::{CACHE, list, nfc, string, strings};
use anyhow::{Context, Result};
use bzip2::read::MultiBzDecoder;
use flate2::read::MultiGzDecoder;
use regex::{Captures, Regex};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::{BufRead, BufReader},
    path::Path,
    sync::LazyLock,
};
#[derive(Default)]
struct Word {
    senses: BTreeSet<(String, Vec<String>, Vec<String>)>,
    forms: BTreeSet<String>,
    targets: BTreeSet<(String, String)>,
}

fn kaikki(code: &str, visit: impl FnMut(std::io::Result<String>) -> Result<()>) -> Result<()> {
    let file = File::open(Path::new(CACHE).join(format!("kaikki-{code}.jsonl.gz")))?;
    BufReader::new(MultiGzDecoder::new(file))
        .lines()
        .try_for_each(visit)
}

pub fn english(root: &Path) -> Result<()> {
    let mut words = BTreeMap::<String, Word>::new();
    kaikki("ro", |line| {
        let entry: Value = serde_json::from_str(&line?)?;
        if entry["lang_code"] != "ro" {
            return Ok(());
        }
        let pos = string(&entry, "pos")?;
        let row = words.entry(nfc(string(&entry, "word")?)).or_default();
        for sense in list(&entry, "senses") {
            let mut refs = list(sense, "form_of");
            if refs.is_empty() {
                refs = list(sense, "alt_of");
            }
            if !refs.is_empty() {
                for r in refs {
                    if let Some(word) = r["word"].as_str().filter(|w| !w.is_empty()) {
                        row.targets.insert((word.to_owned(), pos.to_owned()));
                    }
                }
            } else {
                let gloss = strings(sense, "glosses")?;
                let tags = strings(sense, "tags")?;
                if !gloss.is_empty() && !tags.iter().any(|t| t == "no-gloss") {
                    row.senses.insert((pos.to_owned(), tags, gloss));
                }
            }
        }
        for form in list(&entry, "forms") {
            let f = form["form"].as_str().unwrap_or("").trim();
            if !matches!(f, "" | "-" | "—" | "–" | "?")
                && !list(form, "tags").iter().any(|t| {
                    matches!(
                        t.as_str(),
                        Some(
                            "table-tags"
                                | "inflection-template"
                                | "class"
                                | "romanization"
                                | "error-unknown-tag"
                        )
                    )
                })
            {
                row.forms.insert(nfc(f));
            }
        }
        Ok(())
    })?;
    let mut aliases = Vec::new();
    for (word, row) in &words {
        for (target, pos) in &row.targets {
            if words
                .get(target)
                .is_some_and(|w| w.senses.iter().any(|(p, _, _)| p == pos))
            {
                aliases.push((target.clone(), word.clone()));
            }
        }
    }
    for (target, word) in aliases {
        words.get_mut(&target).unwrap().forms.insert(word);
    }
    let mut shards = Shards::default();
    for (id, row) in words {
        let senses: Vec<_> = row
            .senses
            .into_iter()
            .map(|(pos, tags, gloss)| json!({ "pos":pos,"tags":tags,"gloss":gloss}))
            .collect();
        let targets: Vec<_> = row
            .targets
            .into_iter()
            .map(|(word, pos)| json!({"word":word,"pos":pos}))
            .collect();
        shards.add(json!({"id":id,"senses":senses,"forms":row.forms,"targets":targets}))?;
    }
    shards.save(root, "english")
}

pub fn reverse(root: &Path) -> Result<()> {
    let mut words = BTreeMap::<String, BTreeSet<_>>::new();
    kaikki("en", |line| {
        let line = line?;
        if !line.contains("\"Romanian\"") {
            return Ok(());
        }
        let entry: Value = serde_json::from_str(&line)?;
        if entry["lang_code"] != "en" {
            return Ok(());
        }
        let pos = string(&entry, "pos")?;
        let head = string(&entry, "word")?;
        for term in list(&entry, "translations") {
            let Some(sense) = term["sense"].as_str().filter(|s| !s.is_empty()) else {
                continue;
            };
            if term["lang_code"] != "ro" {
                continue;
            }
            let word = nfc(&term["word"]
                .as_str()
                .unwrap_or("")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" "));
            if !word.chars().any(char::is_alphabetic)
                || word.contains(['(', ')', '{', '}', '[', ']', '/', '|'])
            {
                continue;
            }
            let key = if pos == "verb" {
                word.strip_prefix("a ").unwrap_or(&word)
            } else {
                &word
            };
            let mut tags = strings(term, "tags")?;
            tags.sort();
            words.entry(key.to_owned()).or_default().insert((
                head.to_owned(),
                pos.to_owned(),
                sense.to_owned(),
                tags,
            ));
        }
        Ok(())
    })?;
    let mut shards = Shards::default();
    for (id, terms) in words {
        let translations: Vec<_> = terms
            .into_iter()
            .map(
                |(head, pos, sense, tags)| json!({"head":head,"pos":pos,"sense":sense,"tags":tags}),
            )
            .collect();
        shards.add(json!({"id":id,"translations":translations}))?;
    }
    shards.save(root, "english_translations")
}

static LANGUAGE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^==\s*\{\{limba\|(?:ron|ro)\}\}\s*==$").unwrap());
static LANGUAGE_HEADING: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^==[^=].*?[^=]==$").unwrap());
static SECTION: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\{\{-([^|}\n]+?)-(?:\|(?:ron|ro))?\}\}$").unwrap());
static LINK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[\[([^\]\[|:#]+)(?:\|([^\]\[|]+))?\]\]").unwrap());
static QUOTES: LazyLock<Regex> = LazyLock::new(|| Regex::new("'{2,5}").unwrap());
static TRANSLATION: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\{\{trad\|en\|([^|{}]+)(?:\|[^{}]+)?\}\}").unwrap());
static INFLECTION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:forma (?:auxiliară )?de (?:persoana|genitiv|dativ|vocativ|plural|singular|feminin|masculin|participiu|gerunziu|infinitiv|imperativ)|formă alternativă pentru)\b").unwrap()
});
fn plain(s: &str) -> String {
    let links = LINK.replace_all(s, |c: &Captures| {
        c.get(2).unwrap_or(c.get(1).unwrap()).as_str().to_owned()
    });
    let unquoted = QUOTES.replace_all(&links, "");
    let visible = html_escape::decode_html_entities(&unquoted);
    if visible.contains(['[', ']', '{', '}', '<', '>', '|']) || visible.contains("://") {
        return String::new();
    }
    nfc(&visible.split_whitespace().collect::<Vec<_>>().join(" "))
}

fn article(text: &str) -> (Vec<Value>, Vec<Value>, BTreeSet<String>) {
    let (mut senses, mut translations, mut targets) = (Vec::new(), Vec::new(), BTreeSet::new());
    let (mut active, mut section, mut pos) = (false, "", "");
    for line in text.lines().map(str::trim) {
        if LANGUAGE_HEADING.is_match(line) {
            active = LANGUAGE.is_match(line);
            section = "";
            pos = "";
            continue;
        }
        if !active {
            continue;
        }
        if let Some(c) = SECTION.captures(line) {
            section = c.get(1).unwrap().as_str();
            if english_pos(section).is_some() {
                pos = section;
            }
        } else if line.starts_with("===") {
            section = "";
        } else if let Some(raw) = line
            .strip_prefix('#')
            .filter(|s| !s.starts_with(['#', ':', '*']) && english_pos(section).is_some())
        {
            let gloss = plain(raw);
            let mut links = LINK.captures_iter(line);
            if let Some(c) = links.next()
                && links.next().is_none()
                && INFLECTION.is_match(&gloss)
            {
                targets.insert(nfc(&c[1]));
            } else if gloss.chars().any(char::is_alphabetic) {
                senses.push(json!({"pos":pos,"text":gloss}));
            }
        } else if section == "trans" && !pos.is_empty() && line.starts_with('*') {
            for c in TRANSLATION.captures_iter(line) {
                let target = plain(&c[1]);
                if target.chars().any(char::is_alphabetic) {
                    translations.push(json!({"pos":pos,"text":target}));
                }
            }
        }
    }
    (senses, translations, targets)
}

pub fn romanian(root: &Path) -> Result<()> {
    let src = File::open(Path::new(CACHE).join("rowiktionary-20261201.xml.bz2"))?;
    let mut shards = Shards::default();
    elements(BufReader::new(MultiBzDecoder::new(src)), b"page", |page| {
        if value(page, "ns")? != "0" || child(page, "redirect").is_some() {
            return Ok(());
        }
        let revision = child(page, "revision").context("missing page revision")?;
        let (senses, translations, targets) = article(value(revision, "text")?);
        if !(senses.is_empty() && translations.is_empty() && targets.is_empty()) {
            shards.add(json!({
                "id": nfc(value(page, "title")?),
                "revision": value(revision, "id")?.parse::<i64>()?,
                "senses": senses,
                "translations": translations,
                "targets": targets
            }))?;
        }
        Ok(())
    })?;
    shards.save(root, "rowikt")
}

pub(crate) fn english_pos(s: &str) -> Option<&'static str> {
    Some(match s {
        "substantiv" => "noun",
        "adjectiv" => "adjective",
        "verb" => "verb",
        "adverb" => "adverb",
        "interjecție" => "interjection",
        "nume propriu" => "proper name",
        "articol" => "article",
        "abreviere" => "abbreviation",
        "pronume" => "pronoun",
        "numeral" => "numeral",
        "prepoziție" => "preposition",
        "conjuncție" => "conjunction",
        "expresie" => "expression",
        "prefix" => "prefix",
        "sufix" => "suffix",
        "locuțiune" => "phrase",
        "locuțiune adverbială" => "adverbial phrase",
        "locuțiune adjectivală" => "adjectival phrase",
        "numeral colectiv" => "collective numeral",
        "cuvânt compus" => "compound",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn romanian_section_only() {
        let (s, t, a) = article(
            "=={{limba|ron}}==\n{{-substantiv-|ron}}\n# un [[lac|lac adânc]]\n# forma de plural a [[lac]]\n{{-trans-}}\n* {{trad|en|lake}}\n=={{limba|eng}}==\n{{-verb-}}\n# unrelated",
        );
        assert_eq!(s[0]["text"], "un lac adânc");
        assert_eq!(s.len(), 1);
        assert_eq!(t[0]["text"], "lake");
        assert!(a.contains("lac"));
    }
}
