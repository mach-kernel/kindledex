"""Report held-out content-word accuracy by the source collection named in UD."""

import argparse
from collections import Counter
import csv
import hashlib
from pathlib import Path
import unicodedata

import duckdb

from freeze import TEST

ROOT = Path(__file__).resolve().parents[1]
CONTENT = {"ADJ", "ADV", "NOUN", "VERB"}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cache", type=Path, required=True, help="directory containing the two pinned test files")
    parser.add_argument("--output", type=Path, default=ROOT / "build/holdout-by-source.tsv")
    args = parser.parse_args()
    with duckdb.connect(str(ROOT / "build/holdout.duckdb"), read_only=True) as db:
        hits = {}
        for corpus, form, lemma, pos, edition, matched in db.execute("""
            SELECT corpus, form, lemma, pos, edition, outcome='matched' FROM scored
            WHERE pos IN ('ADJ','ADV','NOUN','VERB')
        """).fetchall():
            hits[corpus, form, lemma, pos, edition] = matched
        expected = db.execute("""
            SELECT corpus, edition, tokens, matched FROM results WHERE scope='content'
        """).fetchall()
    totals = Counter()
    matched = Counter()
    for corpus, checksum in TEST.items():
        data = (args.cache / f"{corpus}-test.conllu").read_bytes()
        if hashlib.sha256(data).hexdigest() != checksum:
            raise ValueError(f"Unexpected {corpus} file")
        group = ""
        for line in data.decode().splitlines():
            if line.startswith("# newdoc id = "):
                group = line.removeprefix("# newdoc id = ").partition("-")[0]
            fields = line.split("\t")
            if not fields[0].isdigit():
                continue
            form, lemma, pos = fields[1:4]
            if pos not in CONTENT or lemma == "_" or not any(c.isalpha() for c in form):
                continue
            if not group:
                raise ValueError(f"Missing document ID in {corpus}")
            key = corpus, group
            totals[key] += 1
            form = unicodedata.normalize("NFC", form)
            lemma = unicodedata.normalize("NFC", lemma)
            for edition in ("ro", "en"):
                matched[key, edition] += hits[corpus, form, lemma, pos, edition]
    for corpus, edition, expected_tokens, expected_matches in expected:
        groups = [key for key in totals if key[0] == corpus]
        measured_tokens = sum(totals[key] for key in groups)
        measured_matches = sum(matched[key, edition] for key in groups)
        if (measured_tokens, measured_matches) != (expected_tokens, expected_matches):
            raise ValueError(f"Source totals differ from the frozen evaluation for {corpus} {edition}")
    with args.output.open("w", encoding="utf-8", newline="") as f:
        out = csv.writer(f, delimiter="\t", lineterminator="\n")
        out.writerow(["corpus", "collection", "tokens", "ro_matched", "en_matched"])
        for key in sorted(totals):
            out.writerow([*key, totals[key], matched[key, "ro"], matched[key, "en"]])


if __name__ == "__main__":
    main()
