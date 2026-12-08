"""Extract Romanian senses and explicit English translations from rowiktionary."""

import bz2
from html import unescape
import re
import unicodedata
from xml.etree import ElementTree

from import_sources import CACHE, checked, write_rows

SNAPSHOT = "c769fa0e77d6640daf8fc9361c220e47a71df28b44d57e8b1417786706c5d327"
POS = {"substantiv", "adjectiv", "verb", "adverb", "interjecție", "nume propriu",
       "articol", "abreviere", "pronume", "numeral", "prepoziție", "conjuncție", "expresie",
       "prefix", "sufix", "locuțiune", "locuțiune adverbială", "locuțiune adjectivală",
       "numeral colectiv", "cuvânt compus"}
LANGUAGE = re.compile(r"^==\s*\{\{limba\|(ron|ro)\}\}\s*==$")
SECTION = re.compile(r"^\{\{-([^|}\n]+?)-(?:\|(?:ron|ro))?\}\}$")
LINK = re.compile(r"\[\[([^][|:#]+)(?:\|([^][|]+))?\]\]")
TRANSLATION = re.compile(r"\{\{trad\|en\|([^|{}]+)(?:\|[^{}]+)?\}\}")


def plain(value):
    # Keep visible link text. Withhold lines whose markup needs expansion.
    value = LINK.sub(lambda m: m[2] or m[1], value)
    value = re.sub("'{2,5}", "", value)
    value = unescape(value)
    if any(c in value for c in "[]{}<>|") or "://" in value:
        return ""
    return unicodedata.normalize("NFC", " ".join(value.split()))


def article(text):
    senses, translations = [], []
    targets = set()
    active = False
    section = pos = ""
    for raw in text.splitlines():
        line = raw.strip()
        if re.fullmatch(r"==[^=].*?[^=]==", line):
            active = bool(LANGUAGE.fullmatch(line))
            section = pos = ""
            continue
        if not active:
            continue
        heading = SECTION.fullmatch(line)
        if heading:
            section = heading[1]
            if section in POS:
                pos = section
        elif line.startswith("==="):
            section = ""
        elif section in POS and re.match(r"^#(?![#:*])", line):
            gloss = plain(line[1:])
            links = list(LINK.finditer(line))
            if len(links) == 1 and re.match(
                r"^(?:forma (?:auxiliară )?de (?:persoana|genitiv|dativ|vocativ|plural|singular|feminin|"
                r"masculin|participiu|gerunziu|infinitiv|imperativ)|formă alternativă pentru)\b",
                gloss, flags=re.I,
            ):
                targets.add(unicodedata.normalize("NFC", links[0][1]))
            elif gloss and any(c.isalpha() for c in gloss):
                senses.append(dict(pos=pos, text=gloss))
        elif section == "trans" and pos and line.startswith("*"):
            for match in TRANSLATION.finditer(line):
                target = plain(match[1])
                if target and target != "?" and any(c.isalpha() for c in target):
                    translations.append(dict(pos=pos, text=target))
    return senses, translations, sorted(targets)


def import_rowikt(directory):
    path = checked(CACHE / "rowiktionary-20261201.xml.bz2", SNAPSHOT)

    def rows():
        with bz2.open(path) as stream:
            for _, page in ElementTree.iterparse(stream):
                if not page.tag.endswith("}page"):
                    continue
                if page.findtext("{*}ns") == "0" and page.find("{*}redirect") is None:
                    raw = page.findtext("{*}revision/{*}text") or ""
                    senses, translations, targets = article(raw)
                    if senses or translations or targets:
                        yield dict(id=unicodedata.normalize("NFC", page.findtext("{*}title")),
                                   revision=int(page.findtext("{*}revision/{*}id")),
                                   senses=senses, translations=translations, targets=targets)
                page.clear()
    write_rows(directory, "rowikt", rows())
