use crate::{
    corpus::Split,
    import::{TABLES, manifest},
    io::{digest, hash, literal, path_sql, report, rows, sql, string},
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, path::Path};
pub const DB: &str = "build/kindledex.duckdb";
const SCHEMA: &str = include_str!("../catalog/schema.sql");
const VIEWS: &str = include_str!("../catalog/views.sql");
const SCORE: &str = include_str!("../benchmark/score.sql");
pub fn ingest(db: &Path, data: &Path, reviews: &Path) -> Result<()> {
    let actual = manifest(data)?;
    let local = data.join("manifest.json");
    let manifest_file = if local.exists() {
        local
    } else {
        data.parent()
            .context("missing catalog parent")?
            .join("manifest.json")
    };
    let expected: BTreeMap<String, String> = serde_json::from_slice(&fs::read(&manifest_file)?)?;
    ensure!(expected == actual, "catalog shards differ from manifest");
    let mut script = format!("BEGIN;\n{SCHEMA}\n");
    for table in TABLES {
        let pattern = path_sql(&data.join(table).join("*.jsonl"))?;
        script.push_str(&format!("COPY {table} FROM {pattern} (FORMAT JSON);\n"));
    }
    let decisions = path_sql(reviews)?;
    script.push_str(&format!(
        "COPY reviews FROM {decisions} (HEADER, DELIMITER '\\t');\n{VIEWS}\n"
    ));
    script.push_str("
        SELECT CASE WHEN
            EXISTS (FROM (SELECT unnest(entries) AS id FROM lexemes) ANTI JOIN entries USING (id))
            OR EXISTS (FROM (SELECT unnest(defs) AS id FROM entries) ANTI JOIN definitions USING (id))
            THEN error('Unresolved dexonline ID') END;
        SELECT CASE WHEN EXISTS (FROM reviews ANTI JOIN word_status USING (word, edition))
            THEN error('Review decision has no matching word') END;
    ");
    let version = json!({
        "catalog": hash(&serde_json::to_vec(&actual)?),
        "reviews": digest(reviews)?,
        "views": hash(VIEWS.as_bytes()),
        "schema": hash(SCHEMA.as_bytes())
    });
    script.push_str(&format!(
        "CREATE OR REPLACE TABLE catalog_version AS SELECT {} AS inputs; COMMIT;\n",
        literal(&version.to_string())
    ));
    sql(db, &script)
}

pub fn score(split: Split, gate: bool) -> Result<()> {
    let obs = split.observations();
    let db = Path::new("build").join(format!("{}.duckdb", split.name()));
    let catalog = path_sql(&Path::new(DB).canonicalize()?)?;
    let observations = path_sql(&obs)?;
    let script = format!(
        r"
        ATTACH {catalog} AS dict (READ_ONLY);
        BEGIN;
        CREATE OR REPLACE TABLE observations AS SELECT * FROM read_csv(
            {observations}, delim='\t', header=true,
            columns={{'corpus':'VARCHAR','form':'VARCHAR','lemma':'VARCHAR','pos':'VARCHAR','n':'INT'}}
        );
        {SCORE}
        COMMIT;
    "
    );
    sql(&db, &script)?;
    let mut results = Vec::new();
    rows(&db, "FROM results ORDER BY corpus,edition,scope", |r| {
        println!(
            "{:<12} {} {:<8} {:>5}/{:<5}",
            string(&r, "corpus")?,
            string(&r, "edition")?,
            string(&r, "scope")?,
            r["matched"],
            r["tokens"]
        );
        results.push(r);
        Ok(())
    })?;
    let mut version = Value::Null;
    rows(Path::new(DB), "FROM catalog_version", |v| {
        version = serde_json::from_str(string(&v, "inputs")?)?;
        Ok(())
    })?;
    let observations = digest(&obs)?;
    let sql_hash = hash(SCORE.as_bytes());
    if gate {
        ensure!(
            split == Split::Dev
                && observations
                    == "ecb4a2b5589be846d65c78059cb8d86d50df76b3530a4fa22fbc001abb257006"
                && sql_hash == "94e03944f74f8d7b439e3cba495ba845c3e212032c232ccf66645a1413986c13",
            "benchmark inputs changed"
        );
        let mut baseline = csv::ReaderBuilder::new()
            .delimiter(b'\t')
            .from_path("benchmark/baseline.tsv")?;
        let mut slices = std::collections::BTreeSet::new();
        for old in baseline.deserialize::<BTreeMap<String, String>>() {
            let old = old?;
            let row = results
                .iter()
                .find(|r| {
                    ["corpus", "edition", "scope"]
                        .iter()
                        .all(|&k| r[k] == old[k])
                })
                .context("missing benchmark slice")?;
            for key in [
                "tokens",
                "lemmas",
                "matched",
                "available_lemmas",
                "imported_lemmas",
            ] {
                let new = row[key].as_i64().context("invalid benchmark value")?;
                let floor = old[key].parse::<i64>()?;
                ensure!(
                    if matches!(key, "tokens" | "lemmas") {
                        new == floor
                    } else {
                        new >= floor
                    },
                    "regression in {key}: {row}"
                );
            }
            if row["corpus"] == "RRT" && row["scope"] == "content" {
                ensure!(
                    row["matched"].as_i64().unwrap() * 10 >= row["tokens"].as_i64().unwrap() * 9,
                    "standard lookup below 90%"
                );
            }
            let key = (
                old["corpus"].clone(),
                old["edition"].clone(),
                old["scope"].clone(),
            );
            ensure!(slices.insert(key), "duplicate baseline slice");
        }
        ensure!(slices.len() == results.len(), "benchmark slices changed");
    }
    report(
        &db.with_extension("json"),
        &json!({
            "version": 1,
            "observations_sha256": observations,
            "sql_sha256": sql_hash,
            "dictionary": version,
            "results": results
        }),
    )
}

#[cfg(test)]
mod tests;
