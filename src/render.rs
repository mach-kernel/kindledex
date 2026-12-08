use crate::io::{list, rows, string, strings};
use anyhow::{Context, Result, ensure};
use indexmap::IndexMap;
use regex::{Captures, Regex};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs::{self, File},
    io::{BufWriter, Write},
    path::Path,
    sync::LazyLock,
};
use unicode_casefold::UnicodeCaseFold;

static TAGS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]+>").unwrap());
static WORDS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\p{L}\p{N}_]+").unwrap());
static HIDDEN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)▶.*?◀").unwrap());
static SUP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\^\{([^}]*)\}|\^(\d)").unwrap());
static STRESS: LazyLock<Regex> = LazyLock::new(|| Regex::new("'([aăâeiîouyAĂÂEIÎOUY])").unwrap());
static FORMAT: LazyLock<Regex> = LazyLock::new(|| Regex::new("</?(?:b|i|sup)>").unwrap());
fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#x27;")
}

pub fn visible(s: &str) -> String {
    html_escape::decode_html_entities(&TAGS.replace_all(s, " "))
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn gloss_key(s: &str) -> String {
    WORDS
        .find_iter(&s.case_fold().collect::<String>())
        .map(|m| m.as_str())
        .collect::<Vec<_>>()
        .join(" ")
}

fn paired(line: &str, marker: char, tag: &str) -> String {
    let mut out = String::new();
    let mut start = 0;
    let mut indices = line
        .match_indices(marker)
        .filter(|(i, _)| !line[..*i].ends_with('\\'))
        .map(|(i, _)| i);
    while let (Some(open), Some(close)) = (indices.next(), indices.next()) {
        out.push_str(&line[start..open]);
        out.push_str(&format!("<{tag}>{}</{tag}>", &line[open + 1..close]));
        start = close + 1;
    }
    out.push_str(&line[start..]);
    out
}

fn dex_html(s: &str) -> String {
    let mut text = HIDDEN
        .replace_all(
            &s.replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;"),
            "",
        )
        .into_owned();
    for (marker, tag) in [('@', "b"), ('$', "i"), ('#', "i"), ('%', "i")] {
        text = text
            .split('\n')
            .map(|line| paired(line, marker, tag))
            .collect::<Vec<_>>()
            .join("\n");
    }
    let text = SUP.replace_all(&text, |c: &Captures| {
        format!("<sup>{}</sup>", c.get(1).or(c.get(2)).unwrap().as_str())
    });
    let text = STRESS
        .replace_all(&text, |c: &Captures| {
            if text[..c.get(0).unwrap().start()].ends_with('\\') {
                c[0].to_string()
            } else {
                c[1].to_string()
            }
        })
        .replace("\\'", "’")
        .replace('\n', "<br/>");
    if roxmltree::Document::parse(&format!("<p>{text}</p>")).is_ok() {
        text
    } else {
        FORMAT.replace_all(&text, "").into_owned()
    }
}

fn wiki(word: &str, language: &str) -> String {
    use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
    const ARTICLE: &percent_encoding::AsciiSet = &NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'.')
        .remove(b'_')
        .remove(b'~');
    format!(
        "https://en.wiktionary.org/wiki/{}#{language}",
        utf8_percent_encode(&word.replace(' ', "_"), ARTICLE)
    )
}

#[derive(Default)]
struct Article {
    body: String,
    seen: HashSet<(String, String)>,
    dex: String,
}

impl Article {
    fn accepts(&mut self, pos: &str, gloss: &str) -> bool {
        let key = gloss_key(gloss);
        !(key.bytes().filter(|&b| b == b' ').count() >= 5 && self.dex.contains(&format!(" {key} ")))
            && self.seen.insert((pos.to_owned(), key))
    }
}

type Articles = HashMap<String, Article>;
fn label(v: &Value) -> Result<String> {
    let mut labels = vec![string(v, "pos")?.to_owned()];
    labels.extend(strings(v, "tags")?);
    Ok(labels.join(", "))
}

fn bodies(db: &Path, ed: &str) -> Result<Articles> {
    let mut articles = Articles::new();
    if ed == "ro" {
        rows(
            db,
            "SELECT word,source,body FROM ro_article ORDER BY word,source,id",
            |v| {
                let credit = if v["source"] == 1 {
                    "DEX ’98"
                } else {
                    "DEX ’96"
                };
                let part = format!("<p>{} <i>{credit}</i></p>", dex_html(string(&v, "body")?));
                articles
                    .entry(string(&v, "word")?.to_owned())
                    .or_default()
                    .body
                    .push_str(&part);
                Ok(())
            },
        )?;
        for article in articles.values_mut() {
            article.dex = format!(" {} ", gloss_key(&visible(&article.body)));
        }
    } else {
        rows(
            db,
            "SELECT id,senses FROM english WHERE len(senses)>0 ORDER BY id",
            |v| {
                let word = string(&v, "id")?;
                let article = articles.entry(word.to_owned()).or_default();
                for sense in list(&v, "senses") {
                    let gloss = strings(sense, "gloss")?.join(" › ");
                    article
                        .seen
                        .insert((string(sense, "pos")?.to_owned(), gloss_key(&gloss)));
                    article.body.push_str(&format!(
                        "<p><i>{}</i> {}</p>",
                        esc(&label(sense)?),
                        esc(&gloss)
                    ));
                }
                article.body.push_str(&format!(
                    "<p><a href=\"{}\">Wiktionary</a></p>",
                    wiki(word, "Romanian")
                ));
                Ok(())
            },
        )?;
    }
    let field = if ed == "ro" { "senses" } else { "translations" };
    rows(
        db,
        &format!("SELECT id,revision,{field} FROM rowikt WHERE len({field})>0 ORDER BY id"),
        |v| {
            let article = articles.entry(string(&v, "id")?.to_owned()).or_default();
            let mut groups = IndexMap::<&str, Vec<String>>::new();
            for sense in list(&v, field) {
                let pos = string(sense, "pos")?;
                let pos = if ed == "en" {
                    crate::import::english_pos(pos).context("unknown Romanian POS")?
                } else {
                    pos
                };
                let text = string(sense, "text")?;
                if article.accepts(pos, text) {
                    groups.entry(pos).or_default().push(esc(text));
                }
            }
            if !groups.is_empty() {
                for (pos, glosses) in groups {
                    let lines = if ed == "en" {
                        vec![glosses.join(", ")]
                    } else {
                        glosses
                    };
                    for gloss in lines {
                        article
                            .body
                            .push_str(&format!("<p><i>{}</i> {gloss}</p>", esc(pos)));
                    }
                }
                article.body.push_str(&format!("<p><a href=\"https://ro.wiktionary.org/w/index.php?oldid={}\">Wikționar</a></p>",v["revision"]));
            }
            Ok(())
        },
    )?;
    rows(
        db,
        &format!(
            "SELECT word,pos,translations,{ed} FROM wn_articles WHERE {ed}<>'' ORDER BY word,id"
        ),
        |v| {
            let article = articles.entry(string(&v, "word")?.to_owned()).or_default();
            let pos = match (ed, string(&v, "pos")?) {
                ("ro", "n") => "subst.",
                ("ro", "v") => "vb.",
                ("ro", "a" | "s") => "adj.",
                ("ro", "r") => "adv.",
                ("en", "n") => "noun",
                ("en", "v") => "verb",
                ("en", "a" | "s") => "adjective",
                ("en", "r") => "adverb",
                (_, p) => p,
            };
            let equiv = if ed == "en" {
                strings(&v, "translations")?.join(", ")
            } else {
                String::new()
            };
            let gloss = string(&v, ed)?;
            if article.accepts(pos, &format!("{equiv} {gloss}")) {
                let prefix = if equiv.is_empty() {
                    String::new()
                } else {
                    format!("<b>{}</b> ", esc(&equiv))
                };
                article.body.push_str(&format!(
                    "<p><i>{}</i> {prefix}{} <i>WordNet</i></p>",
                    esc(pos),
                    esc(gloss)
                ));
            }
            Ok(())
        },
    )?;
    if ed == "en" {
        rows(
            db,
            "SELECT id,translations FROM english_translations ORDER BY id",
            |v| {
                let article = articles.entry(string(&v, "id")?.to_owned()).or_default();
                for term in list(&v, "translations") {
                    let head = string(term, "head")?;
                    let sense = string(term, "sense")?;
                    let pos = label(term)?;
                    if article.accepts(&pos, &format!("{head} {sense}")) {
                        article.body.push_str(&format!(
                            "<p><b>{}</b> <i>{}</i> {} <a href=\"{}\">Wiktionary</a></p>",
                            esc(head),
                            esc(&pos),
                            esc(sense),
                            wiki(head, "English")
                        ));
                    }
                }
                Ok(())
            },
        )?;
    }
    Ok(articles)
}

const HEADER: &str = r#"<html xmlns="http://www.w3.org/1999/xhtml" xmlns:idx="http://www.mobipocket.com/idx" xmlns:mbp="http://www.mobipocket.com"><head><title>Kindledex</title><meta http-equiv="Content-Type" content="text/html; charset=utf-8"/></head><body><mbp:frameset>"#;
pub fn render(db: &Path, ed: &str, folder: &Path) -> Result<()> {
    let articles = bodies(db, ed)?;
    let mut eligible = HashSet::new();
    let mut heads = HashSet::new();
    for (table, set) in [("articles", &mut eligible), ("export_words", &mut heads)] {
        rows(
            db,
            &format!("SELECT word FROM {table} WHERE edition='{ed}'"),
            |v| {
                set.insert(string(&v, "word")?.to_owned());
                Ok(())
            },
        )?;
    }
    let mut entries: BTreeMap<String, String> =
        heads.iter().map(|w| (w.clone(), w.clone())).collect();
    let mut aliases = HashMap::<String, Vec<String>>::new();
    rows(
        db,
        &format!("SELECT form,word FROM export_forms WHERE edition='{ed}' ORDER BY form"),
        |v| {
            let form = string(&v, "form")?;
            let word = string(&v, "word")?;
            if eligible.contains(form) || !heads.contains(word) {
                entries.insert(form.to_owned(), word.to_owned());
            } else {
                aliases
                    .entry(word.to_owned())
                    .or_default()
                    .push(form.to_owned());
            }
            Ok(())
        },
    )?;
    let mut lowercase = HashMap::new();
    rows(
        db,
        &format!(
            r"SELECT c.form, l.word FROM lookup_routes c JOIN lookup_routes l ON c.edition=l.edition AND lower(c.form)=l.form
       WHERE c.edition='{ed}' AND c.form=c.word AND c.word<>l.word AND lower(l.word)=l.word AND regexp_full_match(c.form,'\p{{Lu}}\p{{Ll}}+')"
        ),
        |v| {
            lowercase.insert(
                string(&v, "form")?.to_owned(),
                string(&v, "word")?.to_owned(),
            );
            Ok(())
        },
    )?;
    ensure!(!entries.is_empty(), "empty {ed} edition");
    let entries: Vec<_> = entries.into_iter().collect();
    let mut items = String::new();
    let mut spine = String::new();
    for (i, chunk) in entries.chunks(1000).enumerate() {
        let name = format!("part-{i:04}.html");
        items.push_str(&format!(
            r#"<item id="p{i}" href="{name}" media-type="application/xhtml+xml"/>"#
        ));
        spine.push_str(&format!(r#"<itemref idref="p{i}"/>"#));
        let mut out = BufWriter::new(File::create(folder.join(name))?);
        write!(out, "{HEADER}")?;
        for (form, word) in chunk {
            write!(
                out,
                r#"<idx:entry name="word" scriptable="yes"><idx:orth value="{}"><b>{}</b>"#,
                esc(form),
                esc(word)
            )?;
            if let Some(forms) = aliases.get(form) {
                write!(out, "<idx:infl>")?;
                for alias in forms {
                    write!(out, r#"<idx:iform value="{}"/>"#, esc(alias))?;
                }
                write!(out, "</idx:infl>")?;
            }
            write!(
                out,
                "</idx:orth>{}",
                articles.get(word).context("missing target article")?.body
            )?;
            if form != word && eligible.contains(form) {
                let label = if ed == "ro" {
                    "Alt sens"
                } else {
                    "Other reading"
                };
                write!(
                    out,
                    "<p><i>{label}</i> <b>{}</b></p>{}",
                    esc(form),
                    articles[form].body
                )?;
            }
            if let Some(lower) = lowercase.get(form) {
                let label = if ed == "ro" {
                    "Cu literă mică"
                } else {
                    "Lowercase reading"
                };
                write!(
                    out,
                    "<p><i>{label}</i> <b>{}</b></p>{}",
                    esc(lower),
                    articles[lower].body
                )?;
            }
            writeln!(out, "</idx:entry>")?;
        }
        write!(out, "</mbp:frameset></body></html>")?;
        out.flush()?;
    }
    let wiktionary = r#"<p>English Wiktionary contributors, Romanian entries. Extracted by Wiktextract via Kaikki. Adapted under <a href="https://creativecommons.org/licenses/by-sa/4.0/">CC BY-SA 4.0</a>. Each entry links to its source article and contributor history via the history tab.</p>"#;
    let (wiki, license) = if ed == "en" {
        let text = esc(include_str!("../catalog/WORDNET-LICENSE.txt")).replace('\n', "<br/>");
        (wiktionary, format!("<p>{text}</p>"))
    } else {
        ("", String::new())
    };
    let credits = include_str!("../assets/credits.html")
        .replace("{wiktionary}", wiki)
        .replace("{princeton}", &license);
    fs::write(folder.join("credits.html"), credits)?;
    let opf = include_str!("../assets/book.opf")
        .replace("{edition}", ed)
        .replace("{EDITION}", &ed.to_uppercase())
        .replace("{items}", &items)
        .replace("{spine}", &spine);
    fs::write(folder.join("book.opf"), opf)?;
    Ok(())
}
