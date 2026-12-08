"""Score the older Kindle 4.1.4 and Paperwhite 5 lookup routines on the same files."""

import argparse
import csv
import hashlib
import json
from pathlib import Path
import subprocess

from device_score import corpus_results, popup_heading, probe
from mobi import mobi_text

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--probe", type=Path, default=ROOT / "build/kindling-probe-target/release/kindledex-probe")
    parser.add_argument("--compiler", default="kindling-cli", help="stock executable used to cross-check a sample")
    parser.add_argument("--dir", type=Path, default=ROOT / "dist/current")
    parser.add_argument("--observations", type=Path, default=HERE / "observations.tsv")
    parser.add_argument("--output", type=Path, default=ROOT / "build/firmware-score.json")
    args = parser.parse_args()
    release = args.dir.resolve(strict=True)
    with args.observations.open(encoding="utf-8", newline="") as f:
        rows = list(csv.DictReader(f, delimiter="\t"))
    forms = sorted({r["form"] for r in rows})
    sample = sorted(forms, key=lambda f: hashlib.sha256(f.encode()).digest())[:32]
    report = dict(probe_sha256=hashlib.sha256(args.probe.read_bytes()).hexdigest(),
                  observations_sha256=hashlib.sha256(args.observations.read_bytes()).hexdigest())
    for edition in ("ro","en"):
        path = release / f"kindledex-ro-{edition}.mobi"
        body = mobi_text(path, edition)
        report[edition] = dict(mobi_sha256=hashlib.sha256(path.read_bytes()).hexdigest())
        for model in ("paperwhite5", "kindle4"):
            proc = subprocess.run([args.probe, model, path], input="\n".join(forms) + "\n",
                                  encoding="utf-8", stdout=subprocess.PIPE, check=True)
            positions = proc.stdout.splitlines()
            if len(positions) != len(forms):
                raise ValueError("Incomplete batch lookup")
            heads = {form: None if pos=="-" else popup_heading(body, int(pos))
                     for form, pos in zip(forms, positions)}
            if model == "paperwhite5":
                for form in sample:
                    _, actual = probe(args.compiler, path, form, body)
                    if actual != heads[form]:
                        raise ValueError(f"Batch lookup differs from stock Kindling for {form!r}")
            report[edition][model] = corpus_results(rows, heads)
            print(edition, model, report[edition][model], flush=True)
    args.output.write_text(json.dumps(report, indent=2) + "\n")


if __name__ == "__main__":
    main()
