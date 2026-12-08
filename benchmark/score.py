"""Score the current DuckDB export against the frozen external benchmark."""

import argparse
import csv
import hashlib
import json
from pathlib import Path

import duckdb

HERE = Path(__file__).resolve().parent
BUILD = HERE.parent / "build"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="fail on a regression from a recorded score")
    parser.add_argument("--release", action="store_true", help="check baseline floors and the 90% standard lookup target")
    parser.add_argument("--holdout", action="store_true", help="score the independent test splits in build/holdout.tsv")
    args = parser.parse_args()
    if args.holdout and (args.check or args.release):
        parser.error("The baseline and release checks use the frozen development splits")
    name = "holdout" if args.holdout else "conformance"
    observations = BUILD / "holdout.tsv" if args.holdout else HERE / "observations.tsv"
    sql = HERE / "score.sql"
    report = {"version": 1, "observations_sha256": hashlib.sha256(observations.read_bytes()).hexdigest(),
              "sql_sha256": hashlib.sha256(sql.read_bytes()).hexdigest()}
    with duckdb.connect(str(BUILD / f"{name}.duckdb")) as db:
        db.execute("ATTACH '" + str(BUILD / "kindledex.duckdb").replace("'", "''") + "' AS dict (READ_ONLY)")
        db.execute("BEGIN")
        db.execute("""CREATE OR REPLACE TABLE observations AS SELECT * FROM read_csv(?, delim='\t',
                   header=true, columns={'corpus':'VARCHAR','form':'VARCHAR','lemma':'VARCHAR','pos':'VARCHAR','n':'INT'})""",
                   [str(observations)])
        db.execute(sql.read_text())
        report["dictionary"] = json.loads(db.execute("SELECT inputs FROM dict.catalog_version").fetchone()[0])
        result = db.execute("FROM results ORDER BY corpus, edition, scope")
        report["results"] = [dict(zip([col[0] for col in result.description], row)) for row in result.fetchall()]
        db.execute("COMMIT")
    output = json.dumps(report, indent=2) + "\n"
    (BUILD / f"{name}.json").write_text(output)
    for row in report["results"]:
        print("{corpus:12} {edition} {scope:8} {matched:5}/{tokens:5} {rate:6.2%}  "
              "lemma inventory {available_lemmas}/{lemmas}".format(**row, rate=row["matched"]/row["tokens"]))
    if args.check or args.release:
        if (report["observations_sha256"] != "ecb4a2b5589be846d65c78059cb8d86d50df76b3530a4fa22fbc001abb257006"
                or report["sql_sha256"] != "94e03944f74f8d7b439e3cba495ba845c3e212032c232ccf66645a1413986c13"):
            raise SystemExit("Benchmark changed. Version it before comparing scores.")
        with (HERE / "baseline.tsv").open() as source:
            baseline = list(csv.DictReader(source, delimiter="\t"))
        def key(row):
            return row["corpus"], row["edition"], row["scope"]
        actual = {key(r): r for r in report["results"]}
        if set(actual) != {key(r) for r in baseline}:
            raise SystemExit("Benchmark slices changed")
        for old in baseline:
            new = actual[key(old)]
            if any(new[k] != int(old[k]) for k in ("tokens", "lemmas")) or any(
                new[k] < int(old[k]) for k in ("matched", "available_lemmas", "imported_lemmas")
            ):
                raise SystemExit(f"Regression or denominator change: {key(old)}")
        if args.release:
            for edition in ("ro", "en"):
                row = actual["RRT", edition, "content"]
                if row["matched"] * 10 < row["tokens"] * 9:
                    raise SystemExit(f"Standard Romanian content lookup below 90%: {edition}")


if __name__ == "__main__":
    main()
