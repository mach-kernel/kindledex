"""Freeze aggregate evaluation counts from the pinned UD 2.19 splits."""

import argparse
from collections import Counter
import csv
import hashlib
from pathlib import Path
import unicodedata
from urllib.request import urlopen

ROOT = Path(__file__).resolve().parent
SOURCES = {
    "RRT": "b81e3848e9e9fb06afd32867a8795208edc3305df981aedc361c8273dc84a3bf",
    "Nonstandard": "3f44f7f1a4b6f753ddbaa20d689556c5b8cf672c9c702f89106a95f1b11e9382",
}
TEST = {
    "RRT": "32a2f7b9fc82c1e82d9959ce8c5ec7b7840f725177aa06b497b51f6834801989",
    "Nonstandard": "a61f86c887e015be05488c89e9d3f8b1d9b5da482cd4755c5568b3e761a03486",
}


def freeze(split="dev", cache=None):
    counts = Counter()
    if split == "medical-test":
        split = "test"
        sources = {"SiMoNERo": "dfe5c3f752ef3aa6eecfc8013555c6776e6f360d3d341777c7f6e1abd87984f4"}
        output = ROOT.parent / "build/medical-test.tsv"
    elif split == "test":
        sources = TEST
        output = ROOT.parent / "build/holdout.tsv"
    else:
        sources = SOURCES
        output = ROOT / "observations.tsv"
    for corpus, checksum in sources.items():
        url = (f"https://raw.githubusercontent.com/UniversalDependencies/UD_Romanian-{corpus}"
               f"/r2.19/ro_{corpus.lower()}-ud-{split}.conllu")
        if cache:
            name = f"{corpus}-test.conllu" if split == "test" else f"{corpus}.conllu"
            data = (cache / name).read_bytes()
        else:
            with urlopen(url, timeout=60) as response:
                data = response.read()
        if hashlib.sha256(data).hexdigest() != checksum:
            raise ValueError(f"{corpus} checksum differs from the frozen release")
        for line in data.decode("utf-8").splitlines():
            fields = line.split("\t")
            if not fields[0].isdigit():
                continue
            form, lemma, pos = fields[1:4]
            if pos in {"PUNCT", "SYM"} or lemma == "_" or not any(c.isalpha() for c in form):
                continue
            counts[corpus, unicodedata.normalize("NFC", form), unicodedata.normalize("NFC", lemma), pos] += 1
    output.parent.mkdir(exist_ok=True)
    with output.open("w", newline="", encoding="utf-8") as f:
        writer = csv.writer(f, delimiter="\t", lineterminator="\n")
        writer.writerow(["corpus", "form", "lemma", "pos", "n"])
        for key, n in sorted(counts.items()):
            writer.writerow([*key, n])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--split", choices=("dev", "test", "medical-test"), default="dev")
    parser.add_argument("--cache", type=Path, help="read the original files from a local directory")
    args = parser.parse_args()
    freeze(args.split, args.cache)
