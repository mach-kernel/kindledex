use crate::{
    io::{digest, report, rows, string},
    mobi,
    render::visible,
};
use anyhow::{Context, Result, ensure};
use regex::Regex;
use serde_json::json;
use std::{
    collections::{HashMap, HashSet},
    io::{BufRead, BufReader},
    path::Path,
    process::{Command, Stdio},
    sync::LazyLock,
};
static ENTRY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"= \{ label = ("(?:[^"\\]|\\.)*"), .*tag\[1\] = \[(\d+)\], tag\[2\] = \[(\d+)\]"#)
        .unwrap()
});
static POSITION: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?m)resolves .* at text position (\d+)\s*$").unwrap());
pub fn lookup(engine: &Path, book: &Path, form: &str) -> Result<Option<usize>> {
    let out = Command::new(engine)
        .arg("lookup")
        .arg(book)
        .arg("--")
        .arg(form)
        .output()?;
    let message = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    if out.status.code() == Some(1)
        && message.contains("does not resolve")
        && (message.contains("search finds none") || message.contains("formats it to nothing"))
    {
        return Ok(None);
    }
    ensure!(
        out.status.success(),
        "Kindling lookup failed for {form}: {message}"
    );
    Ok(Some(
        POSITION.captures(&message).context("no lookup position")?[1].parse()?,
    ))
}

fn index(
    engine: &Path,
    book: &Path,
    mut visit: impl FnMut(String, usize, usize) -> Result<()>,
) -> Result<()> {
    let mut child = Command::new(engine)
        .arg("dump")
        .arg(book)
        .stdout(Stdio::piped())
        .spawn()?;
    let result: Result<()> = (|| {
        for line in BufReader::new(child.stdout.take().unwrap()).lines() {
            if let Some(c) = ENTRY.captures(&line?) {
                visit(serde_json::from_str(&c[1])?, c[2].parse()?, c[3].parse()?)?;
            }
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = child.kill();
    }
    let status = child.wait()?;
    result?;
    ensure!(status.success(), "Kindling dump failed");
    Ok(())
}

pub fn both(db: &Path, dir: &Path, engine: &Path, output: &Path) -> Result<()> {
    let mut reports = json!({});
    let mut passed = true;
    for ed in ["ro", "en"] {
        let book = dir.join(format!("kindledex-ro-{ed}.mobi"));
        let body = mobi::text(&book, Some(ed))?;
        let mut expected = HashMap::new();
        rows(
            db,
            &format!("SELECT form,word FROM lookup_routes WHERE edition='{ed}'"),
            |v| {
                expected.insert(
                    string(&v, "form")?.to_owned(),
                    string(&v, "word")?.to_owned(),
                );
                Ok(())
            },
        )?;
        let mut matched = HashSet::new();
        let mut different = HashMap::<String, HashSet<String>>::new();
        let mut headings = HashMap::new();
        let mut count = 0;
        index(engine, &book, |label, start, len| {
            count += 1;
            let bytes = body
                .get(start..start.checked_add(len).context("entry length overflow")?)
                .context("entry outside book")?;
            let head = match headings.entry(start) {
                std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
                std::collections::hash_map::Entry::Vacant(e) => e.insert(mobi::heading(bytes)?),
            };
            if let Some(word) = expected.get(&label) {
                if word == head {
                    matched.insert(label);
                } else {
                    different.entry(label).or_default().insert(head.clone());
                }
            }
            Ok(())
        })?;
        ensure!(count > 0 && !expected.is_empty(), "empty dictionary index");
        let mut errors: Vec<_> = expected
            .keys()
            .filter(|f| !matched.contains(*f) || different.contains_key(*f))
            .collect();
        errors.sort();
        let mut routes = json!({"correct":expected.len()-errors.len()});
        let mut examples = Vec::new();
        for form in &errors {
            let kind = if !different.contains_key(*form) {
                "missing"
            } else if matched.contains(*form) {
                "multiple"
            } else {
                "different"
            };
            routes[kind] = json!(routes[kind].as_u64().unwrap_or(0) + 1);
            if examples.len() < 30 {
                let mut found: Vec<_> = different.get(*form).into_iter().flatten().collect();
                found.sort();
                examples.push(json!([form, expected[*form], found]));
            }
        }
        eprintln!("{ed} {routes}");
        passed &= errors.is_empty();
        reports[ed] = json!({"sha256":digest(&book)?,"index_entries":count,"routes":routes,"examples":examples});
    }
    report(output, &reports)?;
    ensure!(passed, "compiled index differs from DuckDB routes");
    Ok(())
}

const READINGS: [(&str, &str); 12] = [
    ("Copiii", "copil"),
    ("cărțile", "carte"),
    ("școlii", "școală"),
    ("Pot", "putea"),
    ("Văd", "vedea"),
    ("străzile", "stradă"),
    ("are", "avea"),
    ("lac", "lac"),
    ("corn", "corn"),
    ("Lacuri", "lac"),
    ("Lac", "lac"),
    ("şcolii", "școală"),
];
pub fn passage(dir: &Path, engine: &Path, sample: &Path) -> Result<()> {
    let passage = String::from_utf8(mobi::text(sample, None)?)?;
    for (form, _) in &READINGS[..10] {
        ensure!(contains_word(&passage, form)?, "sample lacks {form}");
    }
    for ed in ["ro", "en"] {
        let path = dir.join(format!("kindledex-ro-{ed}.mobi"));
        let body = mobi::text(&path, Some(ed))?;
        let mut senses = HashMap::new();
        for (form, head) in READINGS {
            let head = if ed == "en" && matches!(form, "Lac" | "Lacuri") {
                form
            } else {
                head
            };
            let at =
                lookup(engine, &path, form)?.with_context(|| format!("no lookup for {form}"))?;
            ensure!(
                mobi::heading(body.get(at..).context("invalid lookup position")?)? == head,
                "{ed}: {form} should open {head}"
            );
            let gloss: &[&str] = match (ed, form) {
                ("en", "lac") => &["lake", "varnish"],
                ("en", "corn") => &["horn", "croissant|crescent roll"],
                ("en", "Lacuri") => &["river", "Lowercase reading", "lake", "varnish"],
                ("en", "Lac") => &["village", "Lowercase reading", "lake", "varnish"],
                ("en", "Pot") => &["Other reading", "pot"],
                ("ro", "lac") => &["apă stătătoare", "rășini"],
                ("ro", "corn") => &["panificație"],
                _ => &[],
            };
            if !gloss.is_empty() {
                senses.insert(at, (form, gloss));
            }
        }
        index(engine, &path, |_, at, len| {
            if let Some((form, terms)) = senses.remove(&at) {
                let article = visible(std::str::from_utf8(
                    body.get(at..at + len).context("invalid popup length")?,
                )?);
                for term in terms {
                    let mut found = false;
                    for alt in term.split('|') {
                        found |= contains_word(&article, alt)?;
                    }
                    ensure!(found, "{ed}: {form} lacks {term}");
                }
            }
            Ok(())
        })?;
        ensure!(senses.is_empty(), "missing indexed sample article");
        eprintln!("{ed}: sample passed");
    }
    Ok(())
}

fn contains_word(s: &str, needle: &str) -> Result<bool> {
    Ok(Regex::new(&format!(r"(?i)\b{}\b", regex::escape(needle)))?.is_match(s))
}
