"""Build a Romanian test book and a USB kit from the selected dictionary release."""

import argparse
import hashlib
from pathlib import Path
import shutil
import struct
import subprocess
import tempfile
import zipfile

HERE = Path(__file__).resolve().parent
DIST = HERE.parent / "dist"


def digest(data):
    return hashlib.sha256(data).hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", default="kindling-cli")
    args = parser.parse_args()
    compiler = shutil.which(args.compiler)
    if not compiler or "0.46.3" not in subprocess.check_output([compiler, "--version"], text=True):
        parser.error("A local kindling-cli 0.46.3 executable is required")
    release = (DIST / "current").resolve(strict=True)
    sums = {line.split()[1]: line.split()[0] for line in (release / "SHA256SUMS").read_text().splitlines()}
    names = tuple(f"kindledex-ro-{ed}.mobi" for ed in ("ro", "en"))
    with tempfile.TemporaryDirectory(dir=DIST) as temp:
        stage = Path(temp)
        sample = stage / "kindledex-test.mobi"
        subprocess.run([compiler, "build", str(HERE / "book.opf"), "--legacy-mobi", "--no-embed-source",
                        "--no-validate", "-o", str(sample)], check=True)
        with sample.open("r+b") as stream:
            stream.seek(60)
            if stream.read(8) != b"BOOKMOBI":
                raise ValueError("Expected a MOBI test book")
            stream.seek(36)
            stream.write(struct.pack(">II", 3879273600, 3879273600))
        files = [(f"documents/dictionaries/{name}", (release / name).read_bytes()) for name in names]
        for (key, data), name in zip(files, names):
            if digest(data) != sums[name]:
                raise ValueError(f"Release checksum mismatch: {key}")
        files.append((f"documents/{sample.name}", sample.read_bytes()))
        checksums = "".join(f"{digest(data)}  {name}\n" for name, data in files)
        files.extend([("SHA256SUMS", checksums.encode()), ("README.md", (HERE / "README.md").read_bytes())])
        catalog = HERE.parent / "catalog"
        for name in ("SOURCES.md", "COPYING", "CC-BY-SA-4.0.txt", "CC-BY-4.0.txt", "WORDNET-LICENSE.txt"):
            files.append((f"catalog/{name}", (catalog / name).read_bytes()))
        files.append(("LICENSE", (HERE.parent / "LICENSE").read_bytes()))
        bundle = stage / "kindledex-kindle-test.zip"
        with zipfile.ZipFile(bundle, "w") as archive:
            for name, data in files:
                info = zipfile.ZipInfo(name, date_time=(2026, 12, 5, 0, 0, 0))
                info.compress_type = zipfile.ZIP_DEFLATED
                info.external_attr = 0o100644 << 16
                archive.writestr(info, data)
        with zipfile.ZipFile(bundle) as archive:
            if archive.testzip() is not None:
                raise ValueError("USB kit failed its ZIP integrity check")
        sample.replace(DIST / sample.name)
        bundle.replace(DIST / bundle.name)
        print(checksums, end="")


if __name__ == "__main__":
    main()
