"""Normalize the dictionary downloads into a local catalog."""

from collections import defaultdict
import gzip
import hashlib
import json
from pathlib import Path
import re
import tempfile
import unicodedata
import xml.etree.ElementTree as ET


ROOT = Path(__file__).resolve().parent
CACHE = ROOT / "build/sources"
DEX_DATE = "2026-12-05"
DEX_FILES = {
    "definitions": "e2f3f6603d3496faf4b8af43324a561bff409962ca9de6296a4b62ec3fb8d7a5",
    "entries": "fd3638d9581f2b68eae3544be75b91acafb22e80f89f003207ccbbd71106dd66",
    "lexems": "2ba06b1e3e9b0db29806603d32c138fe9ce71586eae03752fc13d4a20bb9cb3a",
    "edm": "3346a6ce3ffaea6f7fe2b7211fc612bbc0895d7abc7c5322802d76ce4a264680",
    "elm": "3f278cf1bcf28615f255a1c525992a5c927a555618d4764e640447103086f3e3",
}
EN_SHA = "820a084160beef8856a268ebdc9488ba2a7f2c1aa62d18fb9484a006f0c0b652"
EN_TRANSLATIONS_SHA = "4d03b6cba283744756c57ff661c2c6cbfe34fcf8ff513a966576cf7d97e91a99"


def checked(path, digest):
    checksum = hashlib.sha256()
    with path.open("rb") as src:
        for chunk in iter(lambda: src.read(1024 * 1024), b""):
            checksum.update(chunk)
    if checksum.hexdigest() != digest:
        raise ValueError(f"Input checksum mismatch: {path}")
    return path


def encode(obj):
    return json.dumps(obj, ensure_ascii=False, separators=(",", ":"))


def manifest(directory):
    return {str(p.relative_to(directory.parent)): hashlib.sha256(p.read_bytes()).hexdigest()
            for p in sorted(directory.glob("*/*.jsonl"))}


def records(path):
    with gzip.open(path, "rb") as stream:
        context = ET.iterparse(stream, events=("start", "end"))
        _, root = next(context)
        depth = 0
        for event, element in context:
            if event == "start":
                depth += 1
            else:
                if depth == 1:
                    yield element
                    root.clear()
                depth -= 1


def lookup_form(value):
    # dexonline uses apostrophes to mark stress in exported morphology.
    value = re.sub(r"(?<!\\)'", "", value).replace("\\'", "'")
    return unicodedata.normalize("NFC", value)


def write_rows(directory, name, rows):
    target = directory / name
    target.mkdir()
    buckets = defaultdict(list)
    for row in rows:
        key = row["id"]
        bucket = hashlib.sha256(str(key).encode()).hexdigest()[:2]
        buckets[bucket].append((key, encode(row)))
    for bucket, items in sorted(buckets.items()):
        with (target / f"{bucket}.jsonl").open("w", encoding="utf-8") as out:
            for _, line in sorted(items):
                out.write(line + "\n")


def import_dex(directory):
    files = {part: checked(CACHE / DEX_DATE / f"{part}.xml.gz", digest)
             for part, digest in DEX_FILES.items()}
    by_entry = defaultdict(set)
    by_lexeme = defaultdict(set)
    for e in records(files["edm"]):
        by_entry[int(e.get("entryId"))].add(int(e.get("definitionId")))
    for e in records(files["elm"]):
        by_lexeme[int(e.get("lexemId"))].add(int(e.get("entryId")))

    def definitions():
        for e in records(files["definitions"]):
            source = int(e.findtext("SourceId"))
            if source not in (1, 2):
                raise ValueError(f"Unexpected source {source}")
            yield dict(id=int(e.get("id")), source=source, contributor=e.findtext("UserName"),
                       body=e.findtext("Text"))

    def lexemes():
        for e in records(files["lexems"]):
            key = int(e.get("id"))
            yield dict(id=key, word=lookup_form(e.findtext("Form")),
                       entries=sorted(by_lexeme[key]), forms=sorted({
                           lookup_form(form.text) for form in e.findall("InflectedForm/Form") if form.text
                       }))

    write_rows(directory, "definitions", definitions())
    write_rows(directory, "entries", (
        dict(id=int(e.get("id")), label=e.findtext("Description"), defs=sorted(by_entry[int(e.get("id"))]))
        for e in records(files["entries"])
    ))
    write_rows(directory, "lexemes", lexemes())


def import_english(directory):
    path = checked(CACHE / "kaikki-ro.jsonl.gz", EN_SHA)
    words = defaultdict(lambda: {"senses": set(), "forms": set(), "targets": set()})
    with gzip.open(path, "rt", encoding="utf-8") as stream:
        for line in stream:
            item = json.loads(line)
            if item["lang_code"] != "ro":
                continue
            word = unicodedata.normalize("NFC", item["word"])
            row = words[word]
            for sense in item.get("senses", []):
                refs = sense.get("form_of") or sense.get("alt_of")
                if refs:
                    row["targets"].update((x["word"], item["pos"]) for x in refs if x.get("word"))
                elif sense.get("glosses") and "no-gloss" not in sense.get("tags", []):
                    row["senses"].add((item["pos"], tuple(sense.get("tags", [])), tuple(sense["glosses"])))
            for form in item.get("forms", []):
                value = form.get("form", "").strip()
                if value and value not in {"-", "—", "–", "?"} and not (
                    {"table-tags", "inflection-template", "class", "romanization", "error-unknown-tag"}
                    & set(form.get("tags", []))
                ):
                    row["forms"].add(unicodedata.normalize("NFC", value))
    for word, row in words.items():
        for target, pos in row["targets"]:
            if target in words and any(s[0] == pos for s in words[target]["senses"]):
                words[target]["forms"].add(word)
    write_rows(directory, "english", (
        dict(id=word, senses=[dict(pos=p, tags=t, gloss=g) for p,t,g in sorted(row["senses"])],
             forms=sorted(row["forms"]), targets=[dict(word=w, pos=p) for w,p in sorted(row["targets"])])
        for word, row in words.items()
    ))


def import_english_translations(directory):
    by_word = defaultdict(set)
    with gzip.open(checked(CACHE / "kaikki-en.jsonl.gz", EN_TRANSLATIONS_SHA), "rt", encoding="utf-8") as src:
        for line in src:
            if '"Romanian"' not in line:
                continue
            entry = json.loads(line)
            if entry["lang_code"] != "en":
                continue
            for term in entry.get("translations", []):
                if term.get("lang_code") != "ro" or not term.get("sense"):
                    continue
                word = unicodedata.normalize("NFC", " ".join(term.get("word", "").split()))
                if not any(c.isalpha() for c in word) or any(c in word for c in "(){}[]/|"):
                    continue
                if entry["pos"] == "verb":
                    word = word.removeprefix("a ")
                tags = tuple(sorted(term.get("tags", [])))
                by_word[word].add((entry["word"], entry["pos"], term["sense"], tags))
    write_rows(directory, "english_translations", (
        dict(id=word, translations=[dict(head=head, pos=pos, sense=definition, tags=tags)
                                    for head, pos, definition, tags in sorted(terms)])
        for word, terms in by_word.items()
    ))


if __name__ == "__main__":
    # Prepare a new directory so a failed import cannot partially update a baseline.
    import argparse
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    output = parser.parse_args().output.resolve()
    if output.exists():
        parser.error("output must be a fresh directory")
    output.parent.mkdir(exist_ok=True, parents=True)
    with tempfile.TemporaryDirectory(prefix=".import-", dir=output.parent) as stage:
        data = Path(stage) / "data"
        data.mkdir()
        import_dex(data)
        import_english(data)
        import_english_translations(data)
        from import_lookup import training, wordnet
        training(data)
        wordnet(data)
        from import_rowikt import import_rowikt
        import_rowikt(data)
        listing = json.dumps(manifest(data), indent=2) + "\n"
        (data / "manifest.json").write_text(listing)
        data.rename(output)
        print(f"Prepared {output}")
