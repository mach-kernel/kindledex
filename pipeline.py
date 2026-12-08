"""Materialize the versioned dictionary in DuckDB, then compile its two editions."""

import argparse
from collections import defaultdict
import fcntl
import hashlib
from html import escape, unescape
import json
import os
from pathlib import Path
import re
import shutil
import struct
import subprocess
import sys
import tempfile
from urllib.parse import quote
import xml.etree.ElementTree as ET

import duckdb

ROOT = Path(__file__).resolve().parent
BUILD = ROOT / "build"
CATALOG = ROOT / "catalog"
DB = BUILD / "kindledex.duckdb"
TABLES = {
    "rowikt": "id VARCHAR PRIMARY KEY, revision BIGINT, senses STRUCT(pos VARCHAR,text VARCHAR)[], translations STRUCT(pos VARCHAR,text VARCHAR)[], targets VARCHAR[]",
    "usage": "id VARCHAR PRIMARY KEY, counts STRUCT(lemma VARCHAR,modern INT,historical INT,medical INT)[]",
    "synsets": "id VARCHAR PRIMARY KEY, pos VARCHAR, words VARCHAR[], ro VARCHAR, translations VARCHAR[], en VARCHAR",
    "definitions": "id INTEGER PRIMARY KEY, source INTEGER NOT NULL, contributor VARCHAR, body VARCHAR NOT NULL",
    "entries": "id INTEGER PRIMARY KEY, label VARCHAR, defs INTEGER[] NOT NULL",
    "lexemes": "id INTEGER PRIMARY KEY, word VARCHAR NOT NULL, entries INTEGER[], forms VARCHAR[]",
    "english": "id VARCHAR PRIMARY KEY, senses STRUCT(pos VARCHAR,tags VARCHAR[],gloss VARCHAR[])[], forms VARCHAR[], targets STRUCT(word VARCHAR,pos VARCHAR)[]",
    "english_translations": "id VARCHAR PRIMARY KEY, translations STRUCT(head VARCHAR,pos VARCHAR,sense VARCHAR,tags VARCHAR[])[]",
}


def ingest():
    manifest_path = CATALOG / "data/manifest.json"
    if not manifest_path.exists() and (CATALOG / "manifest.json").is_file():
        manifest_path = CATALOG / "manifest.json"
    manifest = json.loads(manifest_path.read_text())
    paths = sorted((CATALOG / "data").glob("*/*.jsonl"))
    actual = {str(p.relative_to(CATALOG)): hashlib.sha256(p.read_bytes()).hexdigest() for p in paths}
    if actual != manifest:
        raise ValueError("Catalog shards differ from the imported source records")
    with duckdb.connect(str(DB)) as db:
        db.execute("BEGIN")
        for table, schema in TABLES.items():
            db.execute(f"CREATE OR REPLACE TABLE {table} ({schema})")
            columns = db.execute(f"DESCRIBE {table}").fetchall()
            types = "{" + ",".join(f"'{c[0]}':'{c[1]}'" for c in columns) + "}"
            db.execute(f"INSERT INTO {table} SELECT * FROM read_json(?, columns={types}, format='newline_delimited')",
                       [str(CATALOG / "data" / table / "*.jsonl")])
        db.execute("""CREATE OR REPLACE TABLE reviews (
            edition VARCHAR CHECK (edition IN ('ro','en')), word VARCHAR,
            state VARCHAR NOT NULL CHECK (state IN ('approved','needs_review','excluded')),
            note VARCHAR, PRIMARY KEY (word, edition))""")
        db.execute("COPY reviews FROM ? (HEADER, DELIMITER '\t', QUOTE '\"')", [str(CATALOG / "reviews.tsv")])
        db.execute((CATALOG / "views.sql").read_text())
        missing = db.execute("""
            SELECT EXISTS (FROM (SELECT unnest(entries) AS id FROM lexemes)
                           ANTI JOIN entries USING(id))
                OR EXISTS (FROM (SELECT unnest(defs) AS id FROM entries)
                           ANTI JOIN definitions USING(id))
        """).fetchone()[0]
        if missing:
            raise ValueError("Unresolved dexonline entry or definition ID")
        if db.execute("""SELECT count(*) FROM reviews ANTI JOIN word_status USING (word,edition)""").fetchone()[0]:
            raise ValueError("Review decision has no matching word")
        version = {p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in
                   (manifest_path, CATALOG / "reviews.tsv", CATALOG / "views.sql",
                    CATALOG / "WORDNET-LICENSE.txt", Path(__file__))}
        db.execute("CREATE OR REPLACE TABLE catalog_version AS SELECT ? AS inputs",
                   [json.dumps(version, sort_keys=True)])
        db.execute("COMMIT")
        print(db.execute("SELECT edition, count(*) FROM export_words GROUP BY edition ORDER BY edition").fetchall())


def dex_html(body):
    text = escape(body, quote=False)
    text = re.sub(r"▶.*?◀", "", text, flags=re.S)
    for marker, tag in [("@","b"), ("$","i"), ("#","i"), ("%","i")]:
        pattern = re.escape(marker)
        text = re.sub(r"(?<!\\)" + pattern + "(.*?)" + r"(?<!\\)" + pattern, rf"<{tag}>\1</{tag}>", text)
    text = re.sub(r"\^\{([^}]*)\}|\^(\d)", lambda m: "<sup>" + (m[1] or m[2]) + "</sup>", text)
    text = re.sub(r"(?<!\\)'(?=[aăâeiîouyAĂÂEIÎOUY])", "", text)
    text = text.replace("\\'", "’").replace("\n", "<br/>")
    try:
        ET.fromstring(f"<p>{text}</p>")
    except ET.ParseError:
        # Overlapping upstream formatting can cross tag boundaries.
        text = re.sub(r"</?(?:b|i|sup)>", "", text)
    return text


EN_POS = {
    "substantiv": "noun", "adjectiv": "adjective", "verb": "verb", "adverb": "adverb",
    "interjecție": "interjection", "nume propriu": "proper name", "articol": "article",
    "abreviere": "abbreviation", "pronume": "pronoun", "numeral": "numeral",
    "prepoziție": "preposition", "conjuncție": "conjunction", "expresie": "expression",
    "prefix": "prefix", "sufix": "suffix", "locuțiune": "phrase",
    "locuțiune adverbială": "adverbial phrase", "locuțiune adjectivală": "adjectival phrase",
    "numeral colectiv": "collective numeral", "cuvânt compus": "compound",
}
WN_POS = {"en": {"n":"noun", "v":"verb", "a":"adjective", "s":"adjective", "r":"adverb"},
          "ro": {"n":"subst.", "v":"vb.", "a":"adj.", "s":"adj.", "r":"adv."}}


def gloss_key(text):
    return " ".join(re.findall(r"\w+", text.casefold()))


def article_bodies(db, edition):
    bodies = defaultdict(list)
    seen = defaultdict(set)
    dex_text = {}
    if edition == "ro":
        rows = db.execute("SELECT word,source,body FROM ro_article ORDER BY word,source,id")
        while batch := rows.fetchmany(2000):
            for word, source, body in batch:
                label = "DEX ’98" if source == 1 else "DEX ’96"
                bodies[word].append(f'<p>{dex_html(body)} <i>{label}</i></p>')
        for word, parts in bodies.items():
            dex_text[word] = " " + gloss_key(unescape(re.sub("<[^>]+>", " ", " ".join(parts)))) + " "
    else:
        rows = db.execute("SELECT id,senses FROM english WHERE len(senses)>0 ORDER BY id")
        while batch := rows.fetchmany(2000):
            for word, senses in batch:
                for sense in senses:
                    label = ", ".join([sense["pos"], *sense["tags"]])
                    gloss = " › ".join(sense["gloss"])
                    bodies[word].append(f"<p><i>{escape(label)}</i> {escape(gloss)}</p>")
                    seen[word].add((sense["pos"], gloss_key(gloss)))
                url = "https://en.wiktionary.org/wiki/" + quote(word.replace(" ", "_"), safe="") + "#Romanian"
                bodies[word].append(f'<p><a href="{url}">Wiktionary</a></p>')

    # DEX can put several numbered senses in one definition. Suppress a
    # supplemental sentence already quoted in full inside that definition.
    def new_gloss(word, pos, text):
        key = gloss_key(text)
        item = pos, key
        if item in seen[word] or (key.count(" ") >= 5 and f" {key} " in dex_text.get(word, "")):
            return False
        seen[word].add(item)
        return True

    field = "senses" if edition == "ro" else "translations"
    rows = db.execute(f"SELECT id,revision,{field} FROM rowikt WHERE len({field})>0 ORDER BY id")
    while batch := rows.fetchmany(2000):
        for word, revision, senses in batch:
            groups = defaultdict(list)
            for sense in senses:
                pos = EN_POS[sense["pos"]] if edition == "en" else sense["pos"]
                if new_gloss(word, pos, sense["text"]):
                    groups[pos].append(escape(sense["text"]))
            for pos, glosses in groups.items():
                if edition == "en":
                    glosses = [", ".join(glosses)]
                for gloss in glosses:
                    bodies[word].append(f"<p><i>{escape(pos)}</i> {gloss}</p>")
            if groups:
                bodies[word].append(f'<p><a href="https://ro.wiktionary.org/w/index.php?oldid={revision}">Wikționar</a></p>')

    rows = db.execute(f"SELECT word,pos,translations,{edition} FROM wn_articles WHERE {edition}<>'' ORDER BY word,id")
    while batch := rows.fetchmany(2000):
        for word, pos, translations, gloss in batch:
            label = WN_POS[edition].get(pos, pos)
            equivalent = ", ".join(translations) if edition == "en" else ""
            if new_gloss(word, label, equivalent + " " + gloss):
                prefix = f"<b>{escape(equivalent)}</b> " if equivalent else ""
                bodies[word].append(f"<p><i>{escape(label)}</i> {prefix}{escape(gloss)} <i>WordNet</i></p>")

    if edition == "en":
        rows = db.execute("SELECT id,translations FROM english_translations ORDER BY id")
        while batch := rows.fetchmany(2000):
            for word, translations in batch:
                for term in translations:
                    head = term["head"]
                    label = ", ".join([term["pos"], *term["tags"]])
                    if new_gloss(word, label, head + " " + term["sense"]):
                        url = "https://en.wiktionary.org/wiki/" + quote(head.replace(" ", "_"), safe="") + "#English"
                        bodies[word].append(f'<p><b>{escape(head)}</b> <i>{escape(label)}</i> {escape(term["sense"])} '
                                            f'<a href="{url}">Wiktionary</a></p>')
    return {word: "".join(parts) for word, parts in bodies.items()}


def render(db, edition, folder):
    bodies = article_bodies(db, edition)
    eligible = {word for word, in db.execute("SELECT word FROM articles WHERE edition=?", [edition]).fetchall()}
    heads = {word for word, in db.execute("SELECT word FROM export_words WHERE edition=?", [edition]).fetchall()}
    # A surface with an independent sense gets its own entry. Its popup shows
    # the preferred reading first and retains the other definition below it.
    entries = {head: head for head in heads}
    aliases = {}
    for form, target in db.execute("SELECT form,word FROM export_forms WHERE edition=? ORDER BY form", [edition]).fetchall():
        if form in eligible or target not in heads:
            entries[form] = target
        else:
            aliases.setdefault(target, []).append(form)
    # A capital at the start of a sentence can also match a registered name.
    # Keep the name and append the article reached by its lowercase spelling.
    lowercase_readings = dict(db.execute(r"""
        SELECT c.form, l.word FROM lookup_routes c JOIN lookup_routes l
          ON c.edition=l.edition AND lower(c.form)=l.form
        WHERE c.edition=? AND c.form=c.word AND c.word<>l.word AND lower(l.word)=l.word
          AND regexp_full_match(c.form, '\p{Lu}\p{Ll}+')
    """, [edition]).fetchall())
    title = f"Kindledex RO–{edition.upper()}"
    names = []
    header = ('<html xmlns="http://www.w3.org/1999/xhtml" xmlns:idx="http://www.mobipocket.com/idx" '
              'xmlns:mbp="http://www.mobipocket.com"><head><title>Kindledex</title>'
              '<meta http-equiv="Content-Type" content="text/html; charset=utf-8"/></head><body><mbp:frameset>')
    ordered = sorted(entries)
    for start in range(0, len(ordered), 1000):
        name = f"part-{len(names):04}.html"
        names.append(name)
        with (folder / name).open("w", encoding="utf-8") as out:
            out.write(header)
            for form in ordered[start:start + 1000]:
                target = entries[form]
                out.write(f'<idx:entry name="word" scriptable="yes"><idx:orth value="{escape(form)}"><b>{escape(target)}</b>')
                if form in aliases:
                    out.write("<idx:infl>")
                    for alias in aliases[form]:
                        out.write(f'<idx:iform value="{escape(alias)}"/>')
                    out.write("</idx:infl>")
                out.write("</idx:orth>")
                out.write(bodies[target])
                if form != target and form in eligible:
                    label = "Alt sens" if edition == "ro" else "Other reading"
                    out.write(f"<p><i>{label}</i> <b>{escape(form)}</b></p>{bodies[form]}")
                if form in lowercase_readings:
                    lower_word = lowercase_readings[form]
                    label = "Cu literă mică" if edition == "ro" else "Lowercase reading"
                    out.write(f"<p><i>{label}</i> <b>{escape(lower_word)}</b></p>{bodies[lower_word]}")
                out.write("</idx:entry>\n")
            out.write("</mbp:frameset></body></html>")
    if not names:
        raise ValueError(f"Empty edition: {edition}")
    notice = ('Copyright © 2004-2026 <a href="https://dexonline.ro">dexonline</a>. '
              'Romanian word forms from the public export. '
              'DEX 1998 and 1996, Academia Română. '
              '<a href="https://dexonline.ro/licenta">GPL-2.0-or-later</a>. Adapted for Kindle.')
    if edition == "en":
        notice += ('</p><p>English Wiktionary contributors, Romanian entries. Extracted by Wiktextract via Kaikki. '
                   'Adapted under <a href="https://creativecommons.org/licenses/by-sa/4.0/">CC BY-SA 4.0</a>. '
                   'Each entry links to its source article and contributor history via the history tab.')
    notice += ('</p><p>Romanian WordNet 3.0, Dan Tufiș and Verginica Barbu Mititelu, Romanian Academy, RACAI. '
               'Adapted for Kindle. Additional entries and translations from Romanian Wiktionary contributors, linked by revision. '
               'Usage counts from RRT, UAIC-RoDia, and SiMoNERo (Maria Mitrofan and Verginica Barbu Mititelu), UD 2.19. '
               '<a href="https://creativecommons.org/licenses/by-sa/4.0/">CC BY-SA 4.0</a>.')
    if edition == "en":
        notice += "</p><p>" + escape((CATALOG / "WORDNET-LICENSE.txt").read_text()).replace("\n", "<br/>")
    (folder / "credits.html").write_text(f"<html><head><title>Credits</title></head><body><p>{notice}</p></body></html>")
    items = "".join(f'<item id="p{i}" href="{n}" media-type="application/xhtml+xml"/>' for i,n in enumerate(names))
    spine = "".join(f'<itemref idref="p{i}"/>' for i in range(len(names)))
    (folder / "book.opf").write_text(f'''<package version="2.0" xmlns="http://www.idpf.org/2007/opf" unique-identifier="uid">
<metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>{title}</dc:title><dc:language>ro</dc:language>
<dc:creator>Kindledex</dc:creator><dc:identifier id="uid">kindledex-ro-{edition}</dc:identifier>
<x-metadata><DictionaryInLanguage>ro</DictionaryInLanguage><DictionaryOutLanguage>{edition}</DictionaryOutLanguage>
<DefaultLookupIndex>word</DefaultLookupIndex></x-metadata></metadata>
<manifest><item id="credits" href="credits.html" media-type="application/xhtml+xml"/>{items}</manifest>
<spine><itemref idref="credits"/>{spine}</spine><guide><reference type="index" title="Index" href="{names[0]}"/></guide></package>''')


def export(compiler):
    dist = ROOT / "dist"
    dist.mkdir(exist_ok=True)
    compiler = shutil.which(compiler)
    if not compiler or "0.46.3" not in subprocess.check_output([compiler, "--version"], text=True):
        raise ValueError("Install kindling-cli 0.46.3 or supply its path with --compiler")
    compiler = str(Path(compiler).resolve())
    check_files = [ROOT / "benchmark" / name for name in
                   ("baseline.tsv", "observations.tsv", "score.sql", "score.py", "readback.py", "mobi.py")]
    source_hash = hashlib.sha256(Path(__file__).read_bytes()).hexdigest()
    checks = {p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in check_files}
    subprocess.run([sys.executable, str(ROOT / "benchmark/score.py"), "--release"], check=True)
    with tempfile.TemporaryDirectory(dir=dist) as tmp, duckdb.connect(str(DB), read_only=True) as db:
        stage = Path(tmp)
        checksums = []
        for edition in ("ro", "en"):
            with tempfile.TemporaryDirectory(dir=BUILD) as work:
                folder = Path(work)
                render(db, edition, folder)
                name = f"kindledex-ro-{edition}.mobi"
                path = stage / name
                log = BUILD / f"compiler-{edition}.log"
                with log.open("w") as stream:
                    result = subprocess.run([compiler, "build", "book.opf", "-o", str(path), "--no-embed-source"],
                                            cwd=folder, stdout=stream, stderr=subprocess.STDOUT,
                                            env={**os.environ, "KINDLING_STRICT_ENTRIES":"1"})
                if result.returncode or not path.is_file():
                    raise RuntimeError(f"Compiler failed. See {log}")
                # The compiler writes wall time to the two PalmDB date fields.
                with path.open("r+b") as f:
                    f.seek(60)
                    if f.read(8) != b"BOOKMOBI":
                        raise ValueError("Expected a PalmDB MOBI")
                    f.seek(36)
                    f.write(struct.pack(">II", 3879273600, 3879273600))
                checksums.append(f"{hashlib.sha256(path.read_bytes()).hexdigest()}  {name}\n")
        sums = "".join(checksums)
        (stage / "SHA256SUMS").write_text(sums)
        subprocess.run([sys.executable, str(ROOT / "benchmark/readback.py"), "--check", "--compiler", compiler,
                        "--dir", str(stage), "--output", str(stage / "readback.json")], check=True)
        provenance = json.loads(db.execute("SELECT inputs FROM catalog_version").fetchone()[0])
        if source_hash != hashlib.sha256(Path(__file__).read_bytes()).hexdigest() or any(
            hashlib.sha256(p.read_bytes()).hexdigest() != checks[p.name] for p in check_files
        ):
            raise ValueError("Exporter or verification inputs changed during compilation")
        provenance["exporter"] = source_hash
        provenance["compiler_sha256"] = hashlib.sha256(Path(compiler).read_bytes()).hexdigest()
        provenance["duckdb"] = duckdb.__version__
        provenance["verification"] = checks
        release = json.dumps(provenance, sort_keys=True, indent=2) + "\n"
        (stage / "inputs.json").write_text(release)
        target = dist / hashlib.sha256((release + sums).encode()).hexdigest()
        if not target.exists():
            stage.rename(target)
        else:
            for path in stage.iterdir():
                if hashlib.sha256(path.read_bytes()).digest() != hashlib.sha256((target / path.name).read_bytes()).digest():
                    raise ValueError(f"Existing release differs from rebuild: {path.name}")
        link = dist / ".current-new"
        link.unlink(missing_ok=True)
        link.symlink_to(target.name)
        link.replace(dist / "current")
        print(sums, end="")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=["ingest","export","build"])
    parser.add_argument("--compiler", default="kindling-cli")
    args = parser.parse_args()
    BUILD.mkdir(exist_ok=True)
    with (BUILD / "pipeline.lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        if args.command in ("ingest","build"):
            ingest()
        if args.command in ("export","build"):
            export(args.compiler)
