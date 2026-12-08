use crate::{
    corpus::Split,
    db,
    io::{atomic, binary, digest, execute, hash, report, rows, string},
    mobi, render, verify,
};
use anyhow::{Context, Result, ensure};
use serde_json::json;
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    os::unix::fs::symlink,
    path::{Path, PathBuf},
    process::Command,
};
use tempfile::TempDir;
pub fn compiler(path: &Path) -> Result<PathBuf> {
    let path = binary(path)?;
    let out = Command::new(&path).arg("--version").output()?;
    ensure!(
        out.status.success()
            && String::from_utf8(out.stdout)?
                .split_whitespace()
                .any(|s| s == "0.46.3"),
        "Kindledex requires kindling-cli 0.46.3"
    );
    Ok(path)
}

pub fn export(engine: &Path) -> Result<()> {
    let engine = compiler(engine)?;
    // Linux keeps this handle on the running image if Cargo replaces the binary.
    let exporter = digest("/proc/self/exe")?;
    let compiler_sha = digest(&engine)?;
    db::score(Split::Dev, true)?;
    let dist = Path::new("dist").canonicalize()?;
    let stage = TempDir::new_in(&dist)?;
    let db = Path::new(db::DB);
    let mut sums = String::new();
    for ed in ["ro", "en"] {
        let name = format!("kindledex-ro-{ed}.mobi");
        let path = stage.path().join(&name);
        let src = TempDir::new_in("build")?;
        eprintln!("Rendering RO–{}", ed.to_uppercase());
        render::render(db, ed, src.path())?;
        let log = PathBuf::from(format!("build/compiler-{ed}.log"));
        let file = File::create(&log)?;
        execute(
            Command::new(&engine)
                .current_dir(src.path())
                .env("KINDLING_STRICT_ENTRIES", "1")
                .args(["build", "book.opf", "-o"])
                .arg(&path)
                .arg("--no-embed-source")
                .stderr(file.try_clone()?)
                .stdout(file),
        )
        .with_context(|| format!("see {}", log.display()))?;
        mobi::fix_dates(&path)?;
        sums.push_str(&format!("{}  {name}\n", digest(&path)?));
    }
    fs::write(stage.path().join("SHA256SUMS"), &sums)?;
    verify::both(
        db,
        stage.path(),
        &engine,
        &stage.path().join("readback.json"),
    )?;
    let mut inputs = json!({});
    rows(db, "FROM catalog_version", |v| {
        inputs = serde_json::from_str(string(&v, "inputs")?)?;
        Ok(())
    })?;
    ensure!(
        digest(&engine)? == compiler_sha,
        "compiler changed during export"
    );
    inputs["compiler_sha256"] = json!(compiler_sha);
    inputs["exporter_sha256"] = json!(exporter);
    let version = Command::new("duckdb").arg("--version").output()?;
    ensure!(version.status.success(), "cannot read DuckDB version");
    inputs["duckdb"] = json!(String::from_utf8(version.stdout)?.trim());
    inputs["benchmark"] = json!(digest("benchmark/observations.tsv")?);
    inputs["baseline"] = json!(digest("benchmark/baseline.tsv")?);
    let metadata = stage.path().join("inputs.json");
    report(&metadata, &inputs)?;
    let key = hash(format!("{}{sums}", fs::read_to_string(metadata)?).as_bytes());
    let target = dist.join(&key);
    if target.exists() {
        for file in fs::read_dir(stage.path())? {
            let file = file?;
            ensure!(
                digest(file.path())? == digest(target.join(file.file_name()))?,
                "existing release differs from rebuild"
            );
        }
    } else {
        fs::rename(stage.path(), &target)?;
    }
    let tmp = TempDir::new_in(&dist)?;
    let link = tmp.path().join("current");
    symlink(&key, &link)?;
    fs::rename(link, dist.join("current"))?;
    print!("{sums}");
    Ok(())
}

pub fn kit(engine: &Path) -> Result<()> {
    let engine = compiler(engine)?;
    let dist = Path::new("dist").canonicalize()?;
    let release = dist.join("current").canonicalize()?;
    let stage = TempDir::new_in(&dist)?;
    let sample = stage.path().join("kindledex-test.mobi");
    execute(
        Command::new(&engine)
            .args([
                "build",
                "device-test/book.opf",
                "--legacy-mobi",
                "--no-embed-source",
                "--no-validate",
                "-o",
            ])
            .arg(&sample),
    )?;
    mobi::fix_dates(&sample)?;
    verify::passage(&release, &engine, &sample)?;
    let manifest = fs::read_to_string(release.join("SHA256SUMS"))?;
    let mut files = Vec::new();
    let mut sums = String::new();
    for ed in ["ro", "en"] {
        let name = format!("kindledex-ro-{ed}.mobi");
        let src = release.join(&name);
        let sha = digest(&src)?;
        ensure!(
            manifest.lines().any(|l| l == format!("{sha}  {name}")),
            "checksum mismatch: {name}"
        );
        let path = format!("documents/dictionaries/{name}");
        sums.push_str(&format!("{sha}  {path}\n"));
        files.push((path, src));
    }
    sums.push_str(&format!(
        "{}  documents/kindledex-test.mobi\n",
        digest(&sample)?
    ));
    files.push(("documents/kindledex-test.mobi".into(), sample.clone()));
    let checks = stage.path().join("SHA256SUMS");
    atomic(&checks, sums.as_bytes())?;
    files.push(("SHA256SUMS".into(), checks));
    files.push(("README.md".into(), "device-test/README.md".into()));
    for name in [
        "catalog/SOURCES.md",
        "catalog/COPYING",
        "catalog/CC-BY-SA-4.0.txt",
        "catalog/CC-BY-4.0.txt",
        "catalog/WORDNET-LICENSE.txt",
        "LICENSE",
    ] {
        files.push((name.into(), name.into()));
    }
    let archive = stage.path().join("kindledex-kindle-test.zip");
    let mut zip = zip::ZipWriter::new(File::create(&archive)?);
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .last_modified_time(zip::DateTime::from_date_and_time(2026, 12, 5, 0, 0, 0)?)
        .unix_permissions(0o644);
    for (name, src) in files {
        zip.start_file(name, options)?;
        io::copy(&mut File::open(src)?, &mut zip)?;
    }
    zip.finish()?.flush()?;
    let mut check = zip::ZipArchive::new(File::open(&archive)?)?;
    for i in 0..check.len() {
        let mut file = check.by_index(i)?;
        io::copy(&mut file.by_ref(), &mut io::sink())?;
    }
    fs::rename(sample, dist.join("kindledex-test.mobi"))?;
    fs::rename(archive, dist.join("kindledex-kindle-test.zip"))?;
    Ok(())
}
