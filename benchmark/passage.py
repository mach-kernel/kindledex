"""Check the words and selected meanings in the compiled Romanian reading sample."""

import argparse
from html import unescape
from pathlib import Path
import re
import subprocess

from device_score import lookup_offset, popup_heading
from mobi import mobi_text
from readback import ENTRY

ROOT = Path(__file__).resolve().parents[1]
READINGS = {
    "Copiii": "copil", "cărțile": "carte", "școlii": "școală", "Pot": "putea",
    "Văd": "vedea", "străzile": "stradă", "are": "avea", "lac": "lac", "corn": "corn",
}
ENGLISH = {
    "lac": ("lake", "varnish"), "corn": ("horn", "croissant|crescent roll"),
    "Lacuri": ("river", "Lowercase reading", "lake", "varnish"),
    "Lac": ("village", "Lowercase reading", "lake", "varnish"),
    "Pot": ("Other reading", "pot"),
}
ROMANIAN = {"lac": ("apă stătătoare", "rășini"), "corn": ("panificație",)}


def check(compiler, path, edition):
    body = mobi_text(path, edition)
    readings = dict(READINGS, Lacuri="Lacuri" if edition == "en" else "lac",
                    Lac="Lac" if edition == "en" else "lac", şcolii="școală")
    senses = ENGLISH if edition == "en" else ROMANIAN
    offsets = {}
    for form, head in readings.items():
        offset = lookup_offset(compiler, path, form)
        if offset is None or popup_heading(body, offset) != head:
            raise ValueError(f"{path.name}: {form} did not open {head}")
        if form in senses:
            offsets[form] = offset

    needed = set(offsets.values())
    lengths = {}
    with subprocess.Popen([compiler, "dump", path], stdout=subprocess.PIPE, encoding="utf-8") as dump:
        for line in dump.stdout:
            entry = ENTRY.search(line)
            if entry and (offset := int(entry[2])) in needed:
                lengths[offset] = int(entry[3])
        if dump.wait():
            raise RuntimeError(f"Could not read index in {path}")
    for form, offset in offsets.items():
        # Use the indexed length so the next article cannot satisfy an assertion.
        article = body[offset:offset + lengths[offset]].decode()
        visible = " ".join(unescape(re.sub("<[^>]*>", " ", article)).split())
        for alternatives in senses[form]:
            if not any(re.search(r"\b" + re.escape(term) + r"\b", visible, re.I)
                       for term in alternatives.split("|")):
                raise ValueError(f"{path.name}: {form} is missing {alternatives!r}")
    print(f"{path.name}: {len(readings)} headings and {len(senses)} articles passed", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", default="kindling-cli")
    parser.add_argument("--dir", type=Path, default=ROOT / "dist/current")
    parser.add_argument("--book", type=Path, default=ROOT / "dist/kindledex-test.mobi")
    args = parser.parse_args()
    passage = mobi_text(args.book).decode()
    for form in (*READINGS, "Lacuri"):
        if not re.search(r"\b" + re.escape(form) + r"\b", passage):
            raise ValueError(f"Compiled test book is missing {form!r}")
    for edition in ("ro", "en"):
        check(args.compiler, args.dir / f"kindledex-ro-{edition}.mobi", edition)
