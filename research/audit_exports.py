#!/usr/bin/env python3
"""Measure one official dexonline XML snapshot without importing its SQL dump."""

import argparse
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
import gzip
import hashlib
import json
from pathlib import Path
import re
import unicodedata
import urllib.request
import xml.etree.ElementTree as ET


PARTS = (
    "sources", "definitions", "entries", "lexems", "edm", "elm",
    "inflections", "abbrevs",
)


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


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--date", required=True)
    args = parser.parse_args()
    directory = Path(__file__).resolve().parent
    cache = directory / "cache" / args.date
    cache.mkdir(parents=True, exist_ok=True)

    def download(part):
        url = (
            "https://dexonline.ro/static/download/xmldump/v5/"
            f"{args.date}-{part}.xml.gz"
        )
        path = cache / f"{part}.xml.gz"
        if not path.exists():
            temporary = path.with_suffix(".tmp")
            with urllib.request.urlopen(url, timeout=60) as response:
                temporary.write_bytes(response.read())
            temporary.rename(path)
        data = path.read_bytes()
        return part, {
            "url": url, "compressed_bytes": len(data),
            "sha256": hashlib.sha256(data).hexdigest(),
        }

    with ThreadPoolExecutor(max_workers=4) as pool:
        files = dict(pool.map(download, PARTS))

    def read(part):
        return records(cache / f"{part}.xml.gz")

    sources = {
        int(e.attrib["id"]): {child.tag: child.text for child in e}
        for e in read("sources")
    }
    definitions = set()
    counts = Counter()
    deleted = 0
    for element in read("definitions"):
        if element.find("Deleted") is not None:
            deleted += 1
            continue
        definitions.add(int(element.attrib["id"]))
        counts[int(element.findtext("SourceId"))] += 1

    entries = {int(e.attrib["id"]) for e in read("entries")}
    defined_entries = set()
    mapped_definitions = set()
    edm_count = 0
    bad_edm = 0
    for element in read("edm"):
        entry = int(element.attrib["entryId"])
        definition = int(element.attrib["definitionId"])
        edm_count += 1
        if entry not in entries or definition not in definitions:
            bad_edm += 1
        else:
            defined_entries.add(entry)
            mapped_definitions.add(definition)

    linked_lexemes = set()
    elm_count = 0
    elm_missing_entry = 0
    all_mapped_lexemes = set()
    for element in read("elm"):
        entry = int(element.attrib["entryId"])
        lexeme = int(element.attrib["lexemId"])
        elm_count += 1
        all_mapped_lexemes.add(lexeme)
        elm_missing_entry += entry not in entries
        if entry in defined_entries:
            linked_lexemes.add(lexeme)

    lexemes = set()
    lemma_forms = set()
    inflected_forms = set()
    inflection_rows = 0
    linked_inflection_rows = 0
    linked_with_inflections = 0
    for element in read("lexems"):
        lexeme = int(element.attrib["id"])
        lexemes.add(lexeme)
        forms = [e.findtext("Form", "") for e in element.findall("InflectedForm")]
        inflection_rows += len(forms)
        if lexeme in linked_lexemes:
            lemma_forms.add(lookup_form(element.findtext("Form", "")))
            inflected_forms.update(lookup_form(f) for f in forms if f)
            linked_inflection_rows += len(forms)
            linked_with_inflections += bool(forms)

    report = {
        "snapshot_date": args.date,
        "files": files,
        "source_catalog_records": len(sources),
        "source_catalog_has_redistribution_flag": False,
        "definition_records": len(definitions),
        "deleted_definition_records": deleted,
        "sources_with_definitions": [
            {"id": source, "definitions": count, **sources[source]}
            for source, count in sorted(counts.items())
        ],
        "entry_records": len(entries),
        "entry_definition_mappings": edm_count,
        "invalid_entry_definition_mappings": bad_edm,
        "definitions_without_entry_mapping": len(definitions - mapped_definitions),
        "entries_with_public_definition": len(defined_entries),
        "entry_lexeme_mappings": elm_count,
        "entry_lexeme_mappings_missing_entry": elm_missing_entry,
        "lexeme_records": len(lexemes),
        "mapped_lexemes_missing_record": len(all_mapped_lexemes - lexemes),
        "inflected_form_rows_all_lexemes": inflection_rows,
        "lexemes_linked_to_public_definitions": len(linked_lexemes),
        "linked_lexemes_with_inflections": linked_with_inflections,
        "distinct_linked_lemma_spellings_nfc_without_stress": len(lemma_forms),
        "inflected_form_rows_linked_to_public_definitions": linked_inflection_rows,
        "distinct_linked_inflected_spellings_nfc_without_stress": len(inflected_forms),
        "distinct_linked_lemma_or_inflected_spellings": len(lemma_forms | inflected_forms),
        "notes": [
            "Counts are source records and spellings, not validated dictionary entries or senses.",
            "Morphology outside the public-definition subset does not imply definition rights.",
            "The XML Source catalog omits canDistribute; definitions are filtered upstream.",
            "Lookup spelling counts remove unescaped stress apostrophes and preserve escaped literal apostrophes.",
        ],
    }
    output = directory / f"dexonline-{args.date}-audit.json"
    output.write_text(json.dumps(report, ensure_ascii=False, indent=2) + "\n")
    print(output)
    print(json.dumps({k: v for k, v in report.items() if k != "files"}, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
