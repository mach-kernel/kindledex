"""Download dictionary inputs to build/sources. Reuse verified local copies."""

import shutil
from tempfile import TemporaryDirectory
from pathlib import Path
from urllib.request import urlopen

from import_lookup import PRINCETON, ROWN, TRAIN
from import_rowikt import SNAPSHOT
from import_sources import CACHE, DEX_DATE, DEX_FILES, EN_SHA, EN_TRANSLATIONS_SHA, checked


def sources():
    for name, digest in DEX_FILES.items():
        url = f"https://dexonline.ro/static/download/xmldump/v5/{DEX_DATE}-{name}.xml.gz"
        yield f"{DEX_DATE}/{name}.xml.gz", url, digest
    for corpus, digest in TRAIN.items():
        url = (f"https://raw.githubusercontent.com/UniversalDependencies/UD_Romanian-{corpus}"
               f"/r2.19/ro_{corpus.lower()}-ud-train.conllu")
        yield f"{corpus}-train.conllu", url, digest
    for language, code, digest in (("English", "en", EN_TRANSLATIONS_SHA), ("Romanian", "ro", EN_SHA)):
        url = f"https://kaikki.org/dictionary/{language}/kaikki.org-dictionary-{language}.jsonl.gz"
        yield f"kaikki-{code}.jsonl.gz", url, digest
    yield "rown-3.0.lmf", "https://www.racai.ro/p/llod/resources/rown-3.0.lmf", ROWN
    yield "WNdb-3.0.tar.gz", "https://wordnetcode.princeton.edu/3.0/WNdb-3.0.tar.gz", PRINCETON
    yield "rowiktionary-20261201.xml.bz2", (
        "https://dumps.wikimedia.org/rowiktionary/20261201/"
        "rowiktionary-20261201-pages-articles-multistream.xml.bz2"
    ), SNAPSHOT


if __name__ == "__main__":
    for name, url, digest in sources():
        path = CACHE / name
        if path.is_file():
            checked(path, digest)
            continue
        print(f"Downloading {name}", flush=True)
        path.parent.mkdir(parents=True, exist_ok=True)
        with TemporaryDirectory(dir=path.parent) as tmp:
            download = Path(tmp) / path.name
            with urlopen(url, timeout=120) as response, download.open("wb") as output:
                shutil.copyfileobj(response, output)
            checked(download, digest).replace(path)
