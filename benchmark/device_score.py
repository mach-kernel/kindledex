"""Score compiled popup headings with the stock Kindling Paperwhite 5 simulator."""

import argparse
from concurrent.futures import ThreadPoolExecutor
import csv
import hashlib
from html import unescape
import json
from pathlib import Path
import re
import shutil
import subprocess

import duckdb

from mobi import mobi_text

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
CONTENT = {"ADJ", "ADV", "NOUN", "VERB"}
POSITION = re.compile(r"resolves .* at text position (\d+)\s*$", re.M)


def popup_heading(body, offset):
    head = re.match(br"<b>(.*?)</b>", body[offset:offset+4096], re.S)
    if not head:
        raise ValueError(f"No visible heading at byte {offset}")
    return " ".join(unescape(head[1].decode()).split())


def lookup_offset(compiler, path, form):
    run = subprocess.run([compiler, "lookup", path, "--", form], capture_output=True, encoding="utf-8")
    output = run.stdout + run.stderr
    if run.returncode == 1 and "does not resolve" in output and (
        "search finds none" in output or "formats it to nothing" in output
    ):
        return None
    hit = POSITION.search(output)
    if run.returncode or not hit:
        raise RuntimeError(f"Simulator error for {form!r}: {output[:500]}")
    return int(hit[1])


def probe(compiler, path, form, body):
    offset = lookup_offset(compiler, path, form)
    return form, None if offset is None else popup_heading(body, offset)


def score(cache, rows, edition, compiler, path, workers):
    digest = hashlib.sha256(path.read_bytes()).hexdigest()
    engine = hashlib.sha256(Path(compiler).read_bytes()).hexdigest()
    known = dict(cache.execute("SELECT form,head FROM probes WHERE mobi=? AND engine=?", [digest, engine]).fetchall())
    forms = sorted({r["form"] for r in rows} - known.keys())
    if forms:
        body = mobi_text(path)
        with ThreadPoolExecutor(workers) as pool:
            for start in range(0, len(forms), 100):
                group = forms[start:start+100]
                hits = list(pool.map(lambda word: probe(compiler, path, word, body), group))
                cache.execute("BEGIN")
                cache.executemany("INSERT INTO probes VALUES (?, ?, ?, ?)",
                                  [(digest, engine, form, head) for form, head in hits])
                cache.execute("COMMIT")
                known.update(hits)
                if start % 1000 == 0:
                    print(f"{edition} simulated {start+len(group)} of {len(forms)} new spellings", flush=True)
    return dict(mobi_sha256=digest, compiler_sha256=engine, results=corpus_results(rows, known))


def corpus_results(rows, known):
    results = []
    for corpus in sorted({r["corpus"] for r in rows}):
        for scope in ("all", "content"):
            subset = [r for r in rows if r["corpus"] == corpus and (scope=="all" or r["pos"] in CONTENT)]
            matched = sum(int(r["n"]) for r in subset if (known[r["form"]] or "").lower()==r["lemma"].lower())
            results.append(dict(corpus=corpus, scope=scope, matched=matched, tokens=sum(int(r["n"]) for r in subset)))
    return results


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", default="kindling-cli")
    parser.add_argument("--dir", type=Path, default=ROOT / "dist/current")
    parser.add_argument("--observations", type=Path, default=HERE / "observations.tsv")
    parser.add_argument("--output", type=Path, default=ROOT / "build/device-score.json")
    parser.add_argument("--workers", type=int, default=2)
    args = parser.parse_args()
    compiler = shutil.which(args.compiler)
    if not compiler or args.workers < 1:
        parser.error("A local kindling-cli and a positive worker count are required")
    release = args.dir.resolve(strict=True)
    with args.observations.open(encoding="utf-8", newline="") as f:
        rows = list(csv.DictReader(f, delimiter="\t"))
    report = dict(model="Kindling Paperwhite 5", observations_sha256=hashlib.sha256(args.observations.read_bytes()).hexdigest())
    with duckdb.connect(str(ROOT / "build/device-probes.duckdb")) as cache:
        cache.execute("""CREATE TABLE IF NOT EXISTS probes(mobi VARCHAR, engine VARCHAR, form VARCHAR,
                        head VARCHAR, PRIMARY KEY(mobi,engine,form))""")
        for edition in ("ro","en"):
            report[edition] = score(cache, rows, edition, compiler, release / f"kindledex-ro-{edition}.mobi", args.workers)
            print(edition, report[edition]["results"], flush=True)
    args.output.write_text(json.dumps(report, indent=2) + "\n")


if __name__ == "__main__":
    main()
