use anyhow::{Context, Result, ensure};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use tempfile::NamedTempFile;
use unicode_normalization::UnicodeNormalization;

pub fn nfc(s: &str) -> String {
    s.nfc().collect()
}

pub fn digest(path: impl AsRef<Path>) -> Result<String> {
    let mut hash = Sha256::new();
    io::copy(
        &mut File::open(path.as_ref()).with_context(|| path.as_ref().display().to_string())?,
        &mut hash,
    )?;
    Ok(format!("{:x}", hash.finalize()))
}

pub fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub fn literal(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

pub fn path_sql(p: &Path) -> Result<String> {
    Ok(literal(p.to_str().context("non-UTF-8 SQL path")?))
}

pub fn atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut tmp = NamedTempFile::new_in(path.parent().unwrap_or(Path::new(".")))?;
    tmp.write_all(bytes)?;
    tmp.persist(path)?;
    Ok(())
}

pub fn report(path: &Path, value: &Value) -> Result<()> {
    let mut bytes = serde_json::to_vec_pretty(value)?;
    bytes.push(b'\n');
    atomic(path, &bytes)
}

pub fn execute(cmd: &mut Command) -> Result<()> {
    let status = cmd.status().with_context(|| format!("start {cmd:?}"))?;
    ensure!(status.success(), "{cmd:?} exited with {status}");
    Ok(())
}

pub fn sql(db: &Path, script: &str) -> Result<()> {
    let mut child = Command::new("duckdb")
        .arg("-batch")
        .arg("-bail")
        .arg(db)
        .stdout(Stdio::null())
        .stdin(Stdio::piped())
        .spawn()
        .context("start duckdb")?;
    child.stdin.take().unwrap().write_all(script.as_bytes())?;
    ensure!(
        child.wait()?.success(),
        "DuckDB failed for {}",
        db.display()
    );
    Ok(())
}

pub fn rows(db: &Path, query: &str, mut visit: impl FnMut(Value) -> Result<()>) -> Result<()> {
    let mut cmd = Command::new("duckdb");
    let mut child = cmd
        .args(["-readonly", "-batch", "-bail"])
        .arg(db)
        .arg("-c")
        .arg(format!("COPY ({query}) TO '/dev/stdout' (FORMAT JSON)"))
        .stdout(Stdio::piped())
        .spawn()?;
    let result: Result<()> = (|| {
        for line in BufReader::new(child.stdout.take().unwrap()).lines() {
            visit(serde_json::from_str(&line?)?)?;
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = child.kill();
    }
    let status = child.wait()?;
    result?;
    ensure!(status.success(), "DuckDB query failed: {query}");
    Ok(())
}

pub fn string<'a>(v: &'a Value, key: &str) -> Result<&'a str> {
    v[key]
        .as_str()
        .with_context(|| format!("missing string {key}"))
}

pub fn list<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v[key].as_array().map(Vec::as_slice).unwrap_or_default()
}

pub fn strings(v: &Value, key: &str) -> Result<Vec<String>> {
    list(v, key)
        .iter()
        .map(|x| Ok(x.as_str().context("expected string in array")?.to_owned()))
        .collect()
}

pub const CACHE: &str = "build/sources";
pub fn sources() -> impl Iterator<Item = (&'static str, &'static str, &'static str)> {
    include_str!("../catalog/sources.tsv")
        .lines()
        .skip(1)
        .map(|line| {
            let mut parts = line.split('\t');
            (
                parts.next().unwrap(),
                parts.next().unwrap(),
                parts.next().unwrap(),
            )
        })
}

pub fn fetch(include: impl Fn(&str) -> bool) -> Result<()> {
    for (name, url, sha) in sources().filter(|(name, _, _)| include(name)) {
        let path = Path::new(CACHE).join(name);
        if path.exists() {
            ensure!(digest(&path)? == sha, "cached input differs: {name}");
            continue;
        }
        eprintln!("Fetching {name}");
        let parent = path.parent().unwrap();
        fs::create_dir_all(parent)?;
        let tmp = NamedTempFile::new_in(parent)?;
        execute(
            Command::new("curl")
                .args([
                    "--fail",
                    "--location",
                    "--retry",
                    "3",
                    "--silent",
                    "--show-error",
                    "--output",
                ])
                .arg(tmp.path())
                .arg(url),
        )?;
        ensure!(
            digest(tmp.path())? == sha,
            "download differs from pinned {name}"
        );
        tmp.persist(&path)?;
    }
    Ok(())
}

pub fn binary(name: &Path) -> Result<PathBuf> {
    if name.components().count() > 1 {
        return Ok(name.canonicalize()?);
    }
    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .map(|p| p.join(name))
        .find(|p| p.is_file())
        .with_context(|| format!("cannot find {}", name.display()))?
        .canonicalize()
        .map_err(Into::into)
}
