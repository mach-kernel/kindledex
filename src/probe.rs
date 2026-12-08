use crate::{
    corpus::{CONTENT, Observation, Split},
    io::{digest, execute, hash, literal, report, rows, sql, string},
    mobi,
    verify::lookup,
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use tempfile::{NamedTempFile, TempDir};
const CACHE: &str = "build/device-probes.duckdb";
pub const DEFAULT_PROBE: &str = "build/kindling-probe-target/release/kindledex-probe";
type Heads = HashMap<String, Option<String>>;
fn copy_source(src: &Path, target: &Path) -> Result<()> {
    fs::create_dir(target)?;
    for item in fs::read_dir(src)? {
        let item = item?;
        let name = item.file_name();
        if name == "target" || name == ".git" {
            continue;
        }
        let dest = target.join(name);
        if item.file_type()?.is_dir() {
            copy_source(&item.path(), &dest)?;
        } else if item.file_type()?.is_file() {
            fs::copy(item.path(), dest)?;
        }
    }
    Ok(())
}

pub fn build(source: &Path) -> Result<()> {
    ensure!(
        digest(source.join("src/lookup.rs"))?
            == "846a51bffabddad00998a43eebe42084409cf9e42680f7115adc5676643d6046",
        "unexpected Kindling lookup implementation"
    );
    let tmp = TempDir::new_in("build")?;
    let src = tmp.path().join("kindling");
    copy_source(source, &src)?;
    fs::write(
        src.join("src/lookup/kindledex_probe.rs"),
        include_str!("../benchmark/legacy_probe.rs"),
    )?;
    writeln!(
        File::options()
            .append(true)
            .open(src.join("src/lookup.rs"))?,
        "\npub mod kindledex_probe;"
    )?;
    fs::create_dir_all(src.join("src/bin"))?;
    fs::write(
        src.join("src/bin/kindledex-probe.rs"),
        "fn main() -> Result<(), Box<dyn std::error::Error>> { kindling::lookup::kindledex_probe::run() }\n",
    )?;
    let target = Path::new("build")
        .canonicalize()?
        .join("kindling-probe-target");
    execute(
        Command::new("cargo")
            .current_dir(src)
            .args(["build", "--release", "--locked", "--target-dir"])
            .arg(target)
            .args(["--bin", "kindledex-probe"]),
    )?;
    println!("{DEFAULT_PROBE}");
    Ok(())
}

fn observed(path: &Path) -> Result<Vec<Observation>> {
    csv::ReaderBuilder::new()
        .delimiter(b'\t')
        .from_path(path)?
        .deserialize()
        .map(|v| v.map_err(Into::into))
        .collect()
}

fn scores(observations: &[Observation], heads: &Heads) -> Result<Value> {
    let mut totals = BTreeMap::<(&str, &str), (u64, u64)>::new();
    for row in observations {
        let matched = heads
            .get(&row.form)
            .context("missing probe result")?
            .as_ref()
            .is_some_and(|s| s.to_lowercase() == row.lemma.to_lowercase());
        for scope in ["all", "content"] {
            if scope == "content" && !CONTENT.contains(&row.pos.as_str()) {
                continue;
            }
            let (hits, n) = totals.entry((&row.corpus, scope)).or_default();
            *n += row.n;
            if matched {
                *hits += row.n;
            }
        }
    }
    let mut results = Vec::with_capacity(totals.len());
    for ((corpus, scope), (matched, tokens)) in totals {
        results.push(json!({
            "corpus": corpus,
            "scope": scope,
            "matched": matched,
            "tokens": tokens
        }));
    }
    Ok(Value::Array(results))
}

fn head_at(text: &[u8], position: Option<usize>) -> Result<Option<String>> {
    position
        .map(|at| mobi::heading(text.get(at..).context("invalid popup position")?))
        .transpose()
}

fn batch(probe: &Path, model: &str, book: &Path, forms: &[&str], text: &[u8]) -> Result<Heads> {
    // A seekable input keeps large batches independent of the stdout pipe capacity.
    let mut input = NamedTempFile::new()?;
    for form in forms {
        writeln!(input, "{form}")?;
    }
    input.flush()?;
    let out = Command::new(probe)
        .arg(model)
        .arg(book)
        .stdin(Stdio::from(File::open(input.path())?))
        .output()?;
    ensure!(
        out.status.success(),
        "batch lookup failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let output = String::from_utf8(out.stdout)?;
    let positions: Vec<_> = output.lines().collect();
    ensure!(positions.len() == forms.len(), "incomplete batch lookup");
    forms
        .iter()
        .zip(positions)
        .map(|(&form, pos)| {
            let at = if pos == "-" { None } else { Some(pos.parse()?) };
            Ok((form.to_owned(), head_at(text, at)?))
        })
        .collect()
}

pub fn firmware(
    observations_file: &Path,
    engine: &Path,
    probe: &Path,
    dir: &Path,
    output: &Path,
) -> Result<()> {
    let observations = observed(observations_file)?;
    let forms: Vec<_> = observations
        .iter()
        .map(|r| r.form.as_str())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let mut sample = forms.clone();
    sample.sort_by_cached_key(|s| hash(s.as_bytes()));
    sample.truncate(32);
    let mut result =
        json!({"probe_sha256":digest(probe)?,"observations_sha256":digest(observations_file)?});
    for ed in ["ro", "en"] {
        let path = dir.join(format!("kindledex-ro-{ed}.mobi"));
        let body = mobi::text(&path, Some(ed))?;
        result[ed] = json!({"mobi_sha256":digest(&path)?});
        for model in ["paperwhite5", "kindle4"] {
            let heads = batch(probe, model, &path, &forms, &body)?;
            if model == "paperwhite5" {
                for &form in &sample {
                    ensure!(
                        head_at(&body, lookup(engine, &path, form)?)? == heads[form],
                        "batch and stock disagree on {form}"
                    );
                }
            }
            result[ed][model] = scores(&observations, &heads)?;
            println!("{ed} {model} {}", result[ed][model]);
        }
    }
    report(output, &result)
}

pub fn device(
    observations_file: &Path,
    engine: &Path,
    dir: &Path,
    workers: usize,
    output: &Path,
) -> Result<()> {
    ensure!(workers > 0, "workers must be positive");
    let observations = observed(observations_file)?;
    let cache = Path::new(CACHE);
    sql(
        cache,
        "CREATE TABLE IF NOT EXISTS probes(mobi VARCHAR,engine VARCHAR,form VARCHAR,head VARCHAR,PRIMARY KEY(mobi,engine,form));",
    )?;
    let engine_sha = digest(engine)?;
    let mut result =
        json!({"model":"Kindling Paperwhite 5","observations_sha256":digest(observations_file)?});
    for ed in ["ro", "en"] {
        let path = dir.join(format!("kindledex-ro-{ed}.mobi"));
        let sha = digest(&path)?;
        let mut heads = Heads::new();
        rows(
            cache,
            &format!("SELECT form,head FROM probes WHERE mobi='{sha}' AND engine='{engine_sha}'"),
            |v| {
                heads.insert(
                    string(&v, "form")?.to_owned(),
                    v["head"].as_str().map(str::to_owned),
                );
                Ok(())
            },
        )?;
        let forms: BTreeSet<_> = observations
            .iter()
            .map(|r| r.form.as_str())
            .filter(|s| !heads.contains_key(*s))
            .collect();
        let forms: Vec<_> = forms.into_iter().collect();
        let body = mobi::text(&path, Some(ed))?;
        for group in forms.chunks(100) {
            let mut insert = String::from("BEGIN;\n");
            for chunk in group.chunks(workers) {
                let hits = std::thread::scope(|scope| -> Result<Vec<_>> {
                    let jobs: Vec<_> = chunk
                        .iter()
                        .map(|&form| scope.spawn(|| head_at(&body, lookup(engine, &path, form)?)))
                        .collect();
                    jobs.into_iter()
                        .map(|job| {
                            job.join()
                                .map_err(|_| anyhow::anyhow!("lookup worker panicked"))?
                        })
                        .collect()
                })?;
                for (&form, head) in chunk.iter().zip(hits) {
                    let value = head
                        .as_deref()
                        .map(literal)
                        .unwrap_or_else(|| "NULL".to_owned());
                    insert.push_str(&format!(
                        "INSERT INTO probes VALUES ('{sha}','{engine_sha}',{},{value});\n",
                        literal(form)
                    ));
                    heads.insert(form.to_owned(), head);
                }
            }
            insert.push_str("COMMIT;");
            sql(cache, &insert)?;
        }
        result[ed] = json!({"mobi_sha256":sha,"compiler_sha256":engine_sha,"results":scores(&observations,&heads)?});
    }
    report(output, &result)
}

pub fn by_source() -> Result<()> {
    let mut hits = HashMap::new();
    let db = PathBuf::from("build/holdout.duckdb");
    crate::corpus::freeze(Split::Test)?;
    crate::db::score(Split::Test, false)?;
    rows(
        &db,
        "SELECT corpus,form,lemma,pos,edition,outcome='matched' AS hit FROM scored WHERE pos IN ('ADJ','ADV','NOUN','VERB')",
        |v| {
            hits.insert(
                (
                    string(&v, "corpus")?.to_owned(),
                    string(&v, "form")?.to_owned(),
                    string(&v, "lemma")?.to_owned(),
                    string(&v, "pos")?.to_owned(),
                    string(&v, "edition")?.to_owned(),
                ),
                v["hit"].as_bool().context("invalid score")?,
            );
            Ok(())
        },
    )?;
    let mut groups = BTreeMap::<(String, String), [u64; 3]>::new();
    for corpus in &crate::corpus::CORPORA[..2] {
        crate::corpus::tokens(corpus, "test", |collection, form, lemma, pos| {
            if !CONTENT.contains(&pos) {
                return Ok(());
            }
            ensure!(!collection.is_empty(), "missing collection in {corpus}");
            let counts = groups
                .entry((corpus.to_string(), collection.to_owned()))
                .or_default();
            counts[0] += 1;
            for (i, ed) in ["ro", "en"].iter().enumerate() {
                let key = (
                    corpus.to_string(),
                    form.clone(),
                    lemma.clone(),
                    pos.to_owned(),
                    ed.to_string(),
                );
                counts[i + 1] += u64::from(
                    *hits
                        .get(&key)
                        .context("observation absent from held-out scores")?,
                );
            }
            Ok(())
        })?;
    }
    rows(
        &db,
        "SELECT corpus,edition,matched,tokens FROM results WHERE scope='content'",
        |v| {
            let i = if v["edition"] == "ro" { 1 } else { 2 };
            let mut n = 0;
            let mut hits = 0;
            for ((corpus, _), counts) in &groups {
                if v["corpus"] == *corpus {
                    n += counts[0];
                    hits += counts[i];
                }
            }
            ensure!(
                v["tokens"] == n && v["matched"] == hits,
                "collection totals differ"
            );
            Ok(())
        },
    )?;
    let mut output = Vec::new();
    let mut w = csv::WriterBuilder::new()
        .delimiter(b'\t')
        .from_writer(&mut output);
    w.write_record(["corpus", "collection", "tokens", "ro_matched", "en_matched"])?;
    for ((corpus, collection), [n, ro, en]) in groups {
        w.serialize((corpus, collection, n, ro, en))?;
    }
    w.flush()?;
    drop(w);
    crate::io::atomic(Path::new("build/holdout-by-source.tsv"), &output)
}
