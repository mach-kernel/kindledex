"""Compare compiled MOBI index labels and entry text to the DuckDB lookup routes."""

import argparse
from collections import Counter
import hashlib
from html import unescape
import json
from pathlib import Path
import re
import subprocess

import duckdb

from mobi import mobi_text

ROOT = Path(__file__).resolve().parents[1]
ENTRY = re.compile(r'= \{ label = ("(?:[^"\\]|\\.)*"), .*tag\[1\] = \[(\d+)\], tag\[2\] = \[(\d+)\]')
HEAD = re.compile(br'<b>(.*?)</b>', re.S)


def verify(db, edition, path, compiler):
    body = mobi_text(path, edition)
    query = db.execute("SELECT form,word FROM lookup_routes WHERE edition=?", [edition])
    expected = {}
    while batch := query.fetchmany(10000):
        expected.update(batch)
    headings = {}
    matched = set()
    different = {}
    entries = 0
    with subprocess.Popen([compiler, "dump", path], stdout=subprocess.PIPE, encoding="utf-8") as child:
        for line in child.stdout:
            match = ENTRY.search(line)
            if not match:
                continue
            entries += 1
            label = json.loads(match[1])
            offset, length = int(match[2]), int(match[3])
            if offset not in headings:
                head = HEAD.match(body, offset, offset + length)
                if head is None or offset + length > len(body):
                    raise ValueError(f"Invalid entry at byte {offset} for {label!r}")
                headings[offset] = " ".join(unescape(head[1].decode()).split())
            if label in expected:
                if expected[label] == headings[offset]:
                    matched.add(label)
                else:
                    different.setdefault(label, set()).add(headings[offset])
        if child.wait():
            raise RuntimeError(f"Cannot dump {path}")
    if not entries or not expected:
        raise ValueError("Empty dictionary index")
    missing = expected.keys() - matched - different.keys()
    counts = Counter(correct=len(matched - different.keys()))
    if missing:
        counts["missing"] = len(missing)
    for label in different:
        counts["multiple" if label in matched else "different"] += 1
    samples = [(label, expected[label], sorted(different.get(label, ())))
               for label in sorted(missing | different.keys())[:30]]
    return dict(sha256=hashlib.sha256(path.read_bytes()).hexdigest(), index_entries=entries,
                routes=counts, examples=samples)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", default="kindling-cli")
    parser.add_argument("--dir", type=Path, default=ROOT / "dist/current")
    parser.add_argument("--output", type=Path, default=ROOT / "build/readback.json")
    parser.add_argument("--check", action="store_true", help="require every declared route to reach its heading")
    args = parser.parse_args()
    result = {}
    with duckdb.connect(str(ROOT / "build/kindledex.duckdb"), read_only=True) as db:
        for edition in ("ro","en"):
            result[edition] = verify(db, edition, args.dir / f"kindledex-ro-{edition}.mobi", args.compiler)
            print(edition, result[edition]["routes"], flush=True)
    args.output.write_text(json.dumps(result, ensure_ascii=False, indent=2) + "\n")
    if args.check and any(set(r["routes"]) != {"correct"} for r in result.values()):
        raise SystemExit("Compiled index differs from the dictionary routes")
