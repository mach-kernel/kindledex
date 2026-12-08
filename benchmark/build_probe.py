"""Build a batch entry point for the two pinned Kindling lookup models."""

import argparse
import hashlib
from pathlib import Path
import shutil
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
BUILD = HERE.parent / "build"
LOOKUP_SHA256 = "846a51bffabddad00998a43eebe42084409cf9e42680f7115adc5676643d6046"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path, help="Kindling 0.46.3 source directory")
    args = parser.parse_args()
    if hashlib.sha256((args.source / "src/lookup.rs").read_bytes()).hexdigest() != LOOKUP_SHA256:
        parser.error("Unexpected lookup implementation")
    BUILD.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=BUILD) as tmp:
        src = Path(tmp) / "kindling"
        shutil.copytree(args.source, src, ignore=shutil.ignore_patterns("target", ".git"))
        shutil.copyfile(HERE / "legacy_probe.rs", src / "src/lookup/kindledex_probe.rs")
        with (src / "src/lookup.rs").open("a") as out:
            out.write("\npub mod kindledex_probe;\n")
        bins = src / "src/bin"
        bins.mkdir(exist_ok=True)
        (bins / "kindledex-probe.rs").write_text(
            "fn main() -> Result<(), Box<dyn std::error::Error>> { kindling::lookup::kindledex_probe::run() }\n")
        target = BUILD / "kindling-probe-target"
        subprocess.run(["cargo", "build", "--offline", "--release", "--locked", "--target-dir", str(target),
                        "--bin", "kindledex-probe"], cwd=src, check=True)
        print(target / "release/kindledex-probe")


if __name__ == "__main__":
    main()
