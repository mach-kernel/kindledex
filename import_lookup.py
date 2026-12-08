"""Normalize the pinned Romanian training and WordNet sources for Git."""

from collections import Counter, defaultdict
import re
import tarfile
import unicodedata
import xml.etree.ElementTree as ET

from import_sources import CACHE, checked, write_rows

TRAIN = {
    "RRT": "15c7a90a45f8a7ae809c09f6ec9cf2250bf4cf323cf0cbfcda7cfc4dbac4ea19",
    "Nonstandard": "f9c93f54a1b76d3203937e419b011999c8a23d097453511b40aadef8c0defaec",
    "SiMoNERo": "63f20bb5b27e35414e1ee9d45aa144a69911d1b9b6246b1d6f65989134216a37",
}
ROWN = "f271f9a1d2a8fd13cf393962b4f06c8cbf38988127b8eaf15ed264d8c4ab7d84"
PRINCETON = "658b1ba191f5f98c2e9bae3e25c186013158f30ef779f191d2a44e5d25046dc8"


def training(directory):
    counts = {}
    for name, digest in TRAIN.items():
        rows = Counter()
        with checked(CACHE / f"{name}-train.conllu", digest).open(encoding="utf-8") as src:
            for line in src:
                fields = line.rstrip("\n").split("\t")
                if not fields[0].isdigit():
                    continue
                form, lemma, pos = fields[1:4]
                if lemma == "_" or pos in {"PUNCT", "SYM"} or not any(c.isalpha() for c in form):
                    continue
                rows[unicodedata.normalize("NFC", form).lower(), unicodedata.normalize("NFC", lemma)] += 1
        counts[name] = rows
    by_form = defaultdict(list)
    for form, lemma in sorted(set().union(*counts.values())):
        pair = form, lemma
        by_form[form].append(dict(lemma=lemma, modern=counts["RRT"][pair],
                                  historical=counts["Nonstandard"][pair], medical=counts["SiMoNERo"][pair]))
    write_rows(directory, "usage", (dict(id=form, counts=rows) for form, rows in by_form.items()))


def princeton():
    english = {}
    with tarfile.open(checked(CACHE / "WNdb-3.0.tar.gz", PRINCETON)) as archive:
        for part in ("noun", "verb", "adj", "adv"):
            for raw in archive.extractfile(f"dict/data.{part}"):
                if not raw[:8].isdigit():
                    continue
                data, gloss = raw.decode("ascii").rstrip().split(" | ", 1)
                offset, _, pos, count, *rest = data.split()
                words = [re.sub(r"\((?:a|p|ip)\)$", "", word).replace("_", " ")
                         for word in rest[:2 * int(count, 16):2]]
                key = (offset, "a" if pos == "s" else pos)
                english[key] = (words, gloss.strip())
    return english


def wordnet(directory):
    tree = ET.parse(checked(CACHE / "rown-3.0.lmf", ROWN))
    members = defaultdict(set)
    for entry in tree.iter("LexicalEntry"):
        word = unicodedata.normalize("NFC", " ".join(entry.find("Lemma").attrib["writtenForm"].replace("_", " ").split()))
        for sense in entry.findall("Sense"):
            members[sense.attrib["synset"]].add(word)
    english = princeton()

    def synsets():
        for synset in tree.iter("Synset"):
            key = synset.attrib["id"]
            gloss = (synset.findtext("Definition") or "").strip()
            match = re.fullmatch(r"rown-(\d{8})-([nvars])", key)
            words, en = [], ""
            if match and re.fullmatch(r"i\d+", synset.get("ili", "")):
                offset, pos = match.groups()
                words, en = english.get((offset, "a" if pos == "s" else pos), ([], ""))
            yield dict(id=key, pos=synset.attrib["partOfSpeech"], words=sorted(members.pop(key, set())),
                       ro=gloss, translations=words, en=en)

    write_rows(directory, "synsets", synsets())
    if members:
        raise ValueError("Romanian WordNet contains unresolved senses")
